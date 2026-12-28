// Loads the finished bundle in a JUCE host: Check METAL.vst3 [OTHER.vst3 ...]
#include <iostream>
#include <juce_audio_processors/juce_audio_processors.h>
using namespace juce;
#define REQUIRE(x)                                                                                           \
    if (!(x)) {                                                                                              \
        std::cerr << "Check failed: " #x << " at " << __LINE__ << std::endl;                                 \
        return false;                                                                                        \
    }
using Plugin = std::unique_ptr<AudioPluginInstance>;
constexpr int block = 512;

static Plugin load(VST3PluginFormat &format, const char *path) {
    OwnedArray<PluginDescription> found;
    format.findAllTypesForFile(found, File::getCurrentWorkingDirectory().getChildFile(path).getFullPathName());
    if (found.size() != 1 || !found[0]->isInstrument)
        return {};
    String error;
    auto p = format.createInstanceFromDescription(*found[0], 48000, block, error);
    if (!p)
        std::cerr << error << std::endl;
    return p;
}
static void start(AudioPluginInstance &p, double rate) {
    p.setRateAndBufferSizeDetails(rate, block);
    p.prepareToPlay(rate, block);
}
/// One block, with a note at the sample `at`. Note 38 takes its openness from the pedal.
static AudioBuffer<float> play(AudioPluginInstance &p, int at = -1, float velocity = 1, int note = 38) {
    AudioBuffer<float> b(2, block);
    MidiBuffer m;
    if (at >= 0)
        m.addEvent(MidiMessage::noteOn(1, note, velocity), at);
    p.processBlock(b, m);
    return b;
}
static bool same(const AudioBuffer<float> &a, const AudioBuffer<float> &b) {
    for (int c = 0; c < 2; c++)
        if (memcmp(a.getReadPointer(c), b.getReadPointer(c), block * sizeof(float)))
            return false;
    return true;
}
static AudioProcessorParameter *find(AudioPluginInstance &p, const String &name) {
    for (auto *x : p.getParameters())
        if (x->getName(64) == name)
            return x;
    return nullptr;
}

static void set(AudioPluginInstance &p, const String &name, float value) {
    find(p, name)->setValueNotifyingHost(value);
}
static int firstSound(const AudioBuffer<float> &b) {
    for (int i = 0; i < block; i++)
        if (b.getSample(0, i) != 0 || b.getSample(1, i) != 0)
            return i;
    return -1;
}

static bool testAudio(AudioPluginInstance &p) {
    REQUIRE(p.getTailLengthSeconds() >= 12);
    for (double rate : {44100., 48000., 96000.}) {
        start(p, rate);
        const int latency = p.getLatencySamples();
        auto b = play(p, 73);
        std::cout << rate << " Hz peak " << b.getMagnitude(0, block);
        REQUIRE(b.getMagnitude(0, 73) == 0 && b.getMagnitude(73, block - 73) > .05f);
        bool stereo = false;
        for (int i = 0; i < block; i++) {
            REQUIRE(std::isfinite(b.getSample(0, i)) && std::isfinite(b.getSample(1, i)));
            stereo |= b.getSample(0, i) != b.getSample(1, i);
        }
        REQUIRE(stereo && b.getMagnitude(0, block) <= 1);
        // The start preset is a closed hat: over in a third of a second.
        for (int i = 0; i < int(rate / 3 / block) + 1; i++)
            b = play(p);
        REQUIRE(b.getMagnitude(0, block) == 0);
        // Without drive the plate is a pure delay: its first sample shows the
        // real latency.
        const float drive = find(p, "Drive")->getValue();
        set(p, "Drive", 0);
        set(p, "Model", 2 / 3.f);
        play(p);
        const int measured = firstSound(play(p, 73)) - 73;
        std::cout << ", latency " << latency << " reported, " << measured << " measured" << std::endl;
        REQUIRE(latency > 0 && measured == latency);
        set(p, "Drive", drive);
        set(p, "Model", 0);
        p.reset();
        play(p);
        // All Notes Off stops a hit within a few ms.
        play(p, 0, 1, 46);
        MidiBuffer stop;
        stop.addEvent(MidiMessage::allNotesOff(1), 0);
        p.processBlock(b, stop);
        REQUIRE(b.getMagnitude(0, 8) > 0 && b.getMagnitude(block / 2, block / 2) == 0);
        p.releaseResources();
    }
    return true;
}
/// Notes and CC4 as a host delivers them.
static bool testPedal(AudioPluginInstance &p) {
    start(p, 48000);
    auto level = [&](int blocks) {
        float top = 0;
        while (blocks-- > 0)
            top = play(p).getMagnitude(0, block);
        return top;
    };
    auto ringing = [&](int note) {
        p.reset();
        play(p);
        play(p, 0, 1, note);
        return level(9); // 100 ms later
    };
    const float open = ringing(46);
    REQUIRE(open > .005f && ringing(42) < open / 30 && ringing(44) < open / 30);
    // A knob hit is closed in the start preset, a bell hit follows the pedal too.
    REQUIRE(ringing(38) < open / 30);
    for (int note : {42, 44}) {
        REQUIRE(ringing(46) == open);
        play(p, 0, .1f, note);
        REQUIRE(level(9) < open / 30);
    }
    auto foot = [&](int value) {
        AudioBuffer<float> b(2, block);
        MidiBuffer m;
        m.addEvent(MidiMessage::controllerEvent(1, 4, value), 0);
        p.processBlock(b, m);
    };
    REQUIRE(ringing(46) == open);
    foot(127);
    REQUIRE(level(9) < open / 30);
    // The foot stays down for the next hit, and lets it ring after a release.
    play(p, 0, 1, 46);
    REQUIRE(level(9) < open / 30);
    foot(0);
    play(p, 0, 1, 46);
    REQUIRE(level(9) > open / 2);
    p.reset();
    std::cout << "Notes 42, 44, 46 and CC4 OK" << std::endl;
    return true;
}
static bool testState(AudioPluginInstance &p, VST3PluginFormat &format, const char *path) {
    start(p, 48000);
    struct Change {
        const char *name;
        float value;
    };
    const Change changes[] = {{"Tune", .62f}, {"Pedal", .9f}, {"Room", .5f}, {"Own", .5f}, {"Ring", .7f}, {"Model", 1 / 3.f}};
    for (auto c : changes) {
        REQUIRE(find(p, c.name));
        find(p, c.name)->setValueNotifyingHost(c.value);
    }
    play(p); // the host delivers parameter changes with a block
    std::vector<float> wanted;
    for (auto *x : p.getParameters())
        wanted.push_back(x->getValue());
    MemoryBlock data;
    p.getStateInformation(data);
    for (auto c : changes)
        find(p, c.name)->setValueNotifyingHost(.1f);
    play(p);
    p.setStateInformation(data.getData(), (int)data.getSize());
    // A new instance must come up with the same values and the same sound.
    auto other = load(format, path);
    REQUIRE(other);
    start(*other, 48000);
    other->setStateInformation(data.getData(), (int)data.getSize());
    for (int i = 0; i < p.getParameters().size(); i++) {
        REQUIRE(std::abs(p.getParameters()[i]->getValue() - wanted[(size_t)i]) < .001f);
        REQUIRE(std::abs(other->getParameters()[i]->getValue() - wanted[(size_t)i]) < .001f);
    }
    p.reset();
    for (int i = 0; i < 4; i++) {
        play(p);
        play(*other);
    }
    REQUIRE(same(play(p, 0), play(*other, 0)));
    std::cout << "State recall OK" << std::endl;
    return true;
}
// All plug-ins in one process must sound exactly as they do alone.
static bool testTogether(VST3PluginFormat &format, const std::vector<const char *> &paths) {
    constexpr int blocks = 60;
    std::vector<std::vector<AudioBuffer<float>>> alone(paths.size());
    auto note = [](int i) { return i % 20 == 0 ? 11 : -1; };
    for (size_t j = 0; j < paths.size(); j++) {
        auto p = load(format, paths[j]);
        REQUIRE(p);
        start(*p, 48000);
        for (int i = 0; i < blocks; i++)
            alone[j].push_back(play(*p, note(i)));
        REQUIRE(alone[j][0].getMagnitude(0, block) > .05f);
    }
    std::vector<Plugin> all;
    std::vector<std::unique_ptr<AudioProcessorEditor>> editors;
    StringArray names, identifiers;
    for (auto *path : paths) {
        all.push_back(load(format, path));
        REQUIRE(all.back());
        start(*all.back(), 48000);
        editors.emplace_back(all.back()->createEditorIfNeeded());
        REQUIRE(editors.back() && editors.back()->getWidth() > 0);
        names.add(all.back()->getName());
        identifiers.addIfNotAlreadyThere(all.back()->getPluginDescription().createIdentifierString());
    }
    REQUIRE(identifiers.size() == (int)paths.size());
    for (int i = 0; i < blocks; i++)
        for (size_t j = 0; j < paths.size(); j++)
            REQUIRE(same(play(*all[j], note(i)), alone[j][(size_t)i]));
    std::cout << names.joinIntoString(" + ") << " in one host OK" << std::endl;
    return true;
}
int main(int argc, char **argv) {
    if (argc < 2)
        return 1;
    ScopedJuceInitialiser_GUI gui;
    VST3PluginFormat format;
    auto p = load(format, argv[1]);
    if (!p)
        return 2;
    std::cout << p->getName() << " params=" << p->getParameters().size() << std::endl;
    if (!testAudio(*p) || !testPedal(*p) || !testState(*p, format, argv[1]))
        return 3;
    p.reset();
    if (argc > 2 && !testTogether(format, {argv + 1, argv + argc}))
        return 4;
}
