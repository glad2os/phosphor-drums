// Loads the finished bundle in a JUCE host: Check SNARE.vst3 [KICK.vst3]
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
static AudioBuffer<float> play(AudioPluginInstance &p, int note = -1, float velocity = 1) {
    AudioBuffer<float> b(2, block);
    MidiBuffer m;
    if (note >= 0)
        m.addEvent(MidiMessage::noteOn(1, 38, velocity), note);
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

static bool testAudio(AudioPluginInstance &p) {
    for (double rate : {44100., 48000., 96000.}) {
        start(p, rate);
        auto b = play(p, 73);
        std::cout << rate << " Hz peak " << b.getMagnitude(0, block) << std::endl;
        REQUIRE(b.getMagnitude(0, 73) == 0 && b.getMagnitude(73, block - 73) > .05f);
        bool stereo = false;
        for (int i = 0; i < block; i++) {
            REQUIRE(std::isfinite(b.getSample(0, i)) && std::isfinite(b.getSample(1, i)));
            stereo |= b.getSample(0, i) != b.getSample(1, i);
        }
        REQUIRE(stereo && b.getMagnitude(0, block) <= 1);
        // The start preset is over in half a second.
        for (int i = 0; i < int(rate / 2 / block) + 1; i++)
            b = play(p);
        REQUIRE(b.getMagnitude(0, block) == 0);
        // All Notes Off stops a hit within a few ms.
        play(p, 0);
        MidiBuffer stop;
        stop.addEvent(MidiMessage::allNotesOff(1), 0);
        p.processBlock(b, stop);
        REQUIRE(b.getMagnitude(0, 8) > 0 && b.getMagnitude(block / 2, block / 2) == 0);
        p.releaseResources();
    }
    return true;
}
static bool testState(AudioPluginInstance &p, VST3PluginFormat &format, const char *path) {
    start(p, 48000);
    struct Change {
        const char *name;
        float value;
    };
    const Change changes[] = {{"Tune", .62f}, {"Rattle", .9f}, {"Room", .5f}, {"Model", 1}};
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
// Both plug-ins in one process must sound exactly as they do alone.
static bool testTogether(VST3PluginFormat &format, const char *snare, const char *kick) {
    constexpr int blocks = 60;
    std::vector<AudioBuffer<float>> alone[2];
    const char *paths[] = {snare, kick};
    auto note = [](int i) { return i % 20 == 0 ? 11 : -1; };
    for (int j = 0; j < 2; j++) {
        auto p = load(format, paths[j]);
        REQUIRE(p);
        start(*p, 48000);
        for (int i = 0; i < blocks; i++)
            alone[j].push_back(play(*p, note(i)));
        REQUIRE(alone[j][0].getMagnitude(0, block) > .05f);
    }
    Plugin both[] = {load(format, snare), load(format, kick)};
    std::unique_ptr<AudioProcessorEditor> editors[2];
    for (int j = 0; j < 2; j++) {
        REQUIRE(both[j]);
        start(*both[j], 48000);
        editors[j].reset(both[j]->createEditorIfNeeded());
        REQUIRE(editors[j] && editors[j]->getWidth() > 0);
    }
    REQUIRE(both[0]->getPluginDescription().createIdentifierString() !=
            both[1]->getPluginDescription().createIdentifierString());
    MemoryBlock foreign;
    both[1]->getStateInformation(foreign);
    for (int i = 0; i < blocks; i++)
        for (int j = 0; j < 2; j++)
            REQUIRE(same(play(*both[j], note(i)), alone[j][(size_t)i]));
    std::cout << both[0]->getName() << " + " << both[1]->getName() << " in one host OK" << std::endl;
    return true;
}
int main(int argc, char **argv) {
    if (argc < 2 || argc > 3)
        return 1;
    ScopedJuceInitialiser_GUI gui;
    VST3PluginFormat format;
    auto p = load(format, argv[1]);
    if (!p)
        return 2;
    std::cout << p->getName() << " params=" << p->getParameters().size() << std::endl;
    if (!testAudio(*p) || !testState(*p, format, argv[1]))
        return 3;
    p.reset();
    if (argc == 3 && !testTogether(format, argv[1], argv[2]))
        return 4;
}
