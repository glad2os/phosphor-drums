// Editor and preset tests without a host: Inspect [--screenshots]
// Write the Vol. 1 presets and one-shots: Inspect --bank NEW_DIR
#include "Bank.h"
#include <iostream>
using namespace juce;
#define REQUIRE(x)                                                                                           \
    if (!(x)) {                                                                                              \
        std::cerr << "Test failed: " #x << " at " << __LINE__ << std::endl;                                  \
        return false;                                                                                        \
    }
static File work(const String &path) { return File::getCurrentWorkingDirectory().getChildFile(path); }

static bool testStorage() {
    Snare a;
    MemoryBlock bytes;
    a.getStateInformation(bytes);
    auto t = StateReader::read(bytes.getData(), bytes.getSize());
    REQUIRE(t.hasType("PhosphorSnare") && int(t["formatVersion"]) == Snare::formatVersion);
    REQUIRE(!t.hasProperty("solo") && !t.hasProperty("zoom"));
    REQUIRE(int(t["locks"]) == Snare::defaultLocks);
    REQUIRE(!StateReader::read(bytes.getData(), bytes.getSize() - 1).isValid());

    // A missing control takes its start value, an unknown one is ignored.
    t.removeChild(t.getChildWithProperty("id", "decay"), nullptr);
    t.appendChild(ValueTree("PARAM", {{"id", "future"}, {"value", 123}}), nullptr);
    t.getChildWithProperty("id", "tune").setProperty("value", 220.f, nullptr);
    a.state.getParameter("decay")->setValueNotifyingHost(1);
    REQUIRE(a.restore(t));
    const auto before = a.values();
    REQUIRE(before[param::decay] == specs[param::decay].start && std::abs(before[param::tune] - 220) < .01f);
    // Bad values and states of the kick leave everything unchanged.
    t.getChildWithProperty("id", "tune").setProperty("value", 5000.f, nullptr);
    REQUIRE(!a.restore(t) && a.values() == before);
    REQUIRE(!a.restore(ValueTree("PhosphorKick")) && a.values() == before);
    a.setStateInformation("garbage", 7);
    REQUIRE(a.values() == before);

    // Every start value and range end survives the host's 0..1 values.
    for (int i = 0; i < paramCount; i++) {
        auto *p = a.state.getParameter(specs[i].id);
        for (float x : {specs[i].min, specs[i].start, specs[i].max}) {
            p->setValueNotifyingHost(p->convertTo0to1(x));
            REQUIRE(std::abs(a.values()[(size_t)i] - x) < specs[i].step * .01f + 1e-3f);
        }
    }
    std::cout << "State, ranges and foreign data OK\n";
    return true;
}
static std::vector<float> renderHit(Snare &p) {
    std::vector<float> out(2 * 9600);
    AudioBuffer<float> rest(2, 512);
    float *channels[] = {out.data(), out.data() + 9600};
    AudioBuffer<float> b(channels, 2, 9600);
    MidiBuffer none, note;
    p.reset();
    p.processBlock(rest, none);
    note.addEvent(MidiMessage::noteOn(1, 38, 1.f), 0);
    p.processBlock(b, note);
    return out;
}
static bool testSlots(Snare &p, Panel &ui, const File &root) {
    // Two different recordings made by the plug-in itself, and bad files.
    const auto x = root.getChildFile("Stick.wav"), y = root.getChildFile("Brush.wav");
    p.setCurrentProgram(0);
    REQUIRE(ui.writeWav(x));
    ui.setActual(param::model, 3);
    REQUIRE(ui.writeWav(y));
    p.setCurrentProgram(0);
    const auto dry = renderHit(p);
    auto drop = [&](const File &f, Point<int> at) {
        ui.filesDropped({f.getFullPathName()}, at.x * ui.getWidth() / Panel::W, at.y * ui.getHeight() / Panel::H);
    };
    auto size = [&](int slot) { return (int64)p.slots.wav[slot].getSize(); };
    REQUIRE(ui.isInterestedInFileDrag({x.getFullPathName()}));
    drop(x, Panel::soloButton(crackLayer).getCentre());
    REQUIRE(size(crackSlot) == x.getSize() && size(wiresSlot) == 0 && ui.view == Panel::waveView);
    const auto stick = renderHit(p);
    REQUIRE(stick != dry);
    drop(y, {300, 120});
    REQUIRE(size(wiresSlot) == y.getSize() && ui.notice.isEmpty());
    const auto both = renderHit(p);
    REQUIRE(both != stick);
    FileOutputStream picture(work("target/SnareSlots.png"));
    picture.setPosition(0);
    picture.truncate();
    REQUIRE(PNGImageFormat().writeImageToStream(ui.createComponentSnapshot(ui.getLocalBounds()), picture));

    // Bad files change nothing.
    const auto bad = root.getChildFile("Bad.wav"), big = root.getChildFile("Big.wav");
    REQUIRE(bad.replaceWithText("not a wav"));
    {
        FileOutputStream out(big);
        REQUIRE(out.setPosition(0) && out.writeRepeatedByte(0, (size_t)Slots::maxSize + 1));
    }
    for (auto &f : {bad, big, root.getChildFile("missing.wav")}) {
        drop(f, {300, 120});
        REQUIRE(ui.notice == "BAD WAV" && renderHit(p) == both);
    }
    // Project state and presets carry the files.
    MemoryBlock bytes;
    p.getStateInformation(bytes);
    Snare other;
    other.prepareToPlay(48000, 512);
    other.setStateInformation(bytes.getData(), (int)bytes.getSize());
    REQUIRE(renderHit(other) == both && other.slots.name[crackSlot] == "Stick");
    const auto preset = root.getChildFile("With WAV.psnare"), plain = root.getChildFile("B/Example.psnare");
    REQUIRE(p.savePatch(preset));
    // Factory sounds keep the files, a preset brings its own.
    p.setCurrentProgram(1);
    REQUIRE(size(crackSlot) && size(wiresSlot));
    REQUIRE(ui.loadPreset(plain) && ui.notice == "WAV REPLACED" && !size(crackSlot) && !size(wiresSlot));
    REQUIRE(ui.loadPreset(preset) && ui.notice.isEmpty() && renderHit(p) == both);
    // A broken file inside a state only silences its own slot.
    auto t = p.snapshot();
    t.setProperty(slotKeys[wiresSlot], MemoryBlock("RIFF", 4), nullptr);
    t.getChildWithProperty("id", "tune").setProperty("value", 220.f, nullptr);
    bool replaced = false;
    REQUIRE(p.restore(t, &replaced) && replaced && std::abs(p.values()[param::tune] - 220) < .01f);
    ui.timerCallback();
    REQUIRE(ui.notice == "BAD WAV" && !ui.wave[0].empty());
    p.setCurrentProgram(0);
    REQUIRE(renderHit(p) == stick);
    // A WAV dragged out of this window does not come back into a slot.
    REQUIRE(ui.loadPreset(preset));
    ui.draggingOut = true;
    REQUIRE(!ui.isInterestedInFileDrag({x.getFullPathName()}));
    drop(x, {300, 120});
    REQUIRE(size(wiresSlot) == y.getSize());
    ui.draggingOut = false;
    // The crosses clear the slots.
    for (int i = 0; i < slotCount; i++) {
        ui.timerCallback();
        const auto at = Panel::slotCross(i).getCentre();
        const auto pos = at.toFloat() * ((float)ui.getWidth() / Panel::W);
        ui.mouseDown(MouseEvent(Desktop::getInstance().getMainMouseSource(), pos,
                                ModifierKeys(ModifierKeys::leftButtonModifier), 1, 0, 0, 0, 0, &ui, &ui, Time(),
                                pos, Time(), 1, false));
        REQUIRE(!size(i));
    }
    p.setCurrentProgram(0);
    REQUIRE(renderHit(p) == dry);
    std::cout << "WAV slots OK\n";
    return true;
}
// Two samples at 96 kHz are too short for a slot at lower rates.
static bool testShortWav(Snare &p, Panel &ui, const File &root) {
    const auto click = root.getChildFile("Click.wav"), stick = root.getChildFile("Stick.wav");
    {
        std::unique_ptr<AudioFormatWriter> writer(
            WavAudioFormat().createWriterFor(new FileOutputStream(click), 96000, 1, 32, {}, 0));
        const float samples[] = {1, -.5f};
        const float *chans[] = {samples, nullptr};
        REQUIRE(writer && writer->writeFromFloatArrays(chans, 1, 2));
    }
    p.setCurrentProgram(0);
    p.prepareToPlay(44100, 512);
    REQUIRE(!p.setSlot(crackSlot, click) && p.setSlot(wiresSlot, stick));
    const auto low = renderHit(p);
    p.prepareToPlay(96000, 512);
    REQUIRE(p.setSlot(crackSlot, click));
    const auto high = renderHit(p);

    // The slot falls back to the synthetic crack, WIRES go on, the file stays.
    p.prepareToPlay(44100, 512);
    REQUIRE(renderHit(p) == low);
    ui.timerCallback();
    REQUIRE(ui.notice == "BAD WAV" && !ui.wave[0].empty());
    p.prepareToPlay(96000, 512);
    REQUIRE(renderHit(p) == high);

    // Hosts may load the state before they set the rate.
    MemoryBlock bytes;
    p.getStateInformation(bytes);
    Snare other;
    other.setStateInformation(bytes.getData(), (int)bytes.getSize());
    other.prepareToPlay(96000, 512);
    REQUIRE(renderHit(other) == high);

    // Two files that do not play can still be cleared one by one.
    REQUIRE(p.setSlot(wiresSlot, click));
    p.prepareToPlay(48000, 512);
    REQUIRE(p.setSlot(crackSlot, File()) && p.setSlot(wiresSlot, File()));
    ui.notice = String();
    ui.timerCallback();
    REQUIRE(ui.notice.isEmpty());
    std::cout << "WAV slots after a rate change OK\n";
    return true;
}
static bool testPanel(bool screenshots) {
    Snare p;
    p.prepareToPlay(48000, 512);
    Panel ui(p);
    auto picture = [&](const String &path) {
        FileOutputStream out(work(path));
        out.setPosition(0);
        out.truncate();
        return PNGImageFormat().writeImageToStream(ui.createComponentSnapshot(ui.getLocalBounds()), out);
    };
    auto mouse = [&](int x, int y, int flags = ModifierKeys::leftButtonModifier) {
        auto pos = Point<float>((float)x * ui.getWidth() / Panel::W, (float)y * ui.getHeight() / Panel::H);
        return MouseEvent(Desktop::getInstance().getMainMouseSource(), pos, ModifierKeys(flags), 1, 0, 0, 0,
                          0, &ui, &ui, Time(), pos, Time(), 1, false);
    };
    auto click = [&](Point<int> at, int flags = ModifierKeys::leftButtonModifier) {
        ui.mouseDown(mouse(at.x, at.y, flags));
        ui.mouseUp(mouse(at.x, at.y, flags));
    };
    auto drag = [&](Point<int> at, int dx, int dy) {
        ui.mouseDown(mouse(at.x, at.y));
        ui.mouseDrag(mouse(at.x + dx, at.y + dy));
        ui.mouseUp(mouse(at.x + dx, at.y + dy));
    };
    auto key = [&](int code, int modifiers = 0) {
        ui.input.keyPressed(KeyPress(code, ModifierKeys(modifiers), 0));
    };
    auto value = [&](int i) { return p.values()[(size_t)i]; };
    // No OS dialogs or writes to the user's folders in these tests.
    TemporaryFile temp(work("target").getChildFile("snare-test"));
    const auto root = temp.getFile();
    REQUIRE(root.createDirectory().wasOk());
    struct Cleanup {
        File f;
        ~Cleanup() { f.deleteRecursively(); }
    } cleanup{root};
    auto waitScan = [&] {
        while (ui.library.pending.valid()) {
            ui.library.pending.wait();
            ui.timerCallback();
        }
    };
    ui.library.use(root);
    waitScan();
    ui.notice = String();
    const String pictures = screenshots ? "snare/plugin/" : "target/Snare";
    REQUIRE(picture(pictures + "Preview.png"));

    // ENV: the ends and levels follow the mouse.
    auto at = [&](int i) { return ui.grips()[(size_t)i].at; };
    drag(at(0), 40, 0);
    REQUIRE(value(param::ring) > 160 && value(param::decay) == 190);
    drag(at(1), 30, 0);
    REQUIRE(value(param::decay) > 200);
    drag(at(2), 0, -10);
    REQUIRE(value(param::wires) > 1 && std::abs(value(param::crack) - .6f) < .001f);
    drag(at(3), 0, 10);
    REQUIRE(value(param::crack) < .5f);
    // SPECTRUM: the band moves in both directions, its edges set the width.
    click(Panel::viewTab(Panel::spectrumView).getCentre());
    REQUIRE(ui.view == Panel::spectrumView && *std::max_element(ui.peaks.begin(), ui.peaks.end()) == 1);
    const auto was = p.values();
    drag(at(0), -20, 10);
    REQUIRE(value(param::color) < was[param::color] && value(param::wires) < was[param::wires]);
    drag(at(1), -20, 0);
    REQUIRE(value(param::width) > was[param::width]);
    drag(at(2), -30, 0);
    REQUIRE(value(param::width) < 4 && value(param::color) < was[param::color]);
    p.setCurrentProgram(0);
    ui.timerCallback();
    REQUIRE(picture(pictures + "Spectrum.png"));
    click(Panel::viewTab(Panel::waveView).getCentre());
    REQUIRE(picture("target/SnareWave.png"));
    click(Panel::viewTab(Panel::envView).getCentre());

    // Model buttons and solo.
    for (int m = 3; m >= 0; m--) {
        click(Panel::modelButton(m).getCentre());
        REQUIRE(value(param::model) == (float)m);
    }
    auto hit = [&] {
        AudioBuffer<float> b(2, 2048);
        MidiBuffer none, note;
        p.reset();
        p.processBlock(b, none);
        note.addEvent(MidiMessage::noteOn(1, 38, 1.f), 0);
        p.processBlock(b, note);
        return b;
    };
    ui.refreshWave();
    const auto exported = ui.wave[0];
    const auto full = hit().getMagnitude(0, 2048);
    click(Panel::soloButton(crackLayer).getCentre());
    REQUIRE(p.solo == 1);
    auto alone = hit();
    REQUIRE(alone.getMagnitude(0, 480) > 0 && alone.getMagnitude(0, 2048) <= full);
    REQUIRE(alone.getMagnitude(1200, 848) < .01f);
    ui.refreshWave();
    REQUIRE(ui.wave[0] == exported);
    click(Panel::soloButton(crackLayer).getCentre());
    REQUIRE(p.solo == 0);

    // Locks: a layer protects its controls and keeps the single locks.
    REQUIRE(p.locks == Snare::defaultLocks);
    click(Panel::lockButton(wiresLayer).getCentre());
    REQUIRE(p.layerLocks == 1 << wiresLayer && p.locks == Snare::defaultLocks);
    click({100, 245}, ModifierKeys::rightButtonModifier); // drop
    const auto base = p.values();
    for (int round = 0; round < 20; round++)
        ui.mutate();
    const auto mixed = p.values();
    const int locked = Snare::defaultLocks | layerParams[wiresLayer] | 1 << param::drop | 1 << param::gate;
    for (int i = 0; i < paramCount; i++)
        REQUIRE((mixed[(size_t)i] == base[(size_t)i]) == bool(locked & (1 << i)));
    ui.page = 1;
    REQUIRE(picture("target/SnareLocks.png"));

    // Zoom and numeric entry.
    for (int z : {75, 125, 150, 100}) {
        p.zoom = z;
        ui.timerCallback();
        REQUIRE(ui.getWidth() == z * 10);
        click({45, 190});
        click({40, 272});
        REQUIRE(ui.editing == param::tune);
        ui.input.setText("200,5 Hz", false);
        key(KeyPress::returnKey);
        REQUIRE(ui.editing == -1 && std::abs(value(param::tune) - 200.5f) < .01f);
        click({40, 272});
        ui.input.setText("5000", false);
        key(KeyPress::returnKey);
        REQUIRE(ui.invalid && ui.editing == param::tune);
        key(KeyPress::escapeKey);
        REQUIRE(ui.editing == -1 && std::abs(value(param::tune) - 200.5f) < .01f);
    }
    for (auto raw : {"M57", "A2", "220"}) {
        ui.startEntry(param::tune);
        ui.input.setText(raw, false);
        key(KeyPress::returnKey);
        REQUIRE(ui.editing == -1 && std::abs(value(param::tune) - 220.f) < .01f);
    }
    ui.startEntry(param::gate);
    ui.input.setText("80", false);
    REQUIRE(picture("target/SnareEntry.png"));
    key(KeyPress::tabKey);
    REQUIRE(ui.editing == param::vary && value(param::gate) == 80);
    key(KeyPress::tabKey, ModifierKeys::shiftModifier);
    ui.input.setText("off", false);
    key(KeyPress::returnKey);
    REQUIRE(value(param::gate) == 0);
    for (int i = 0; i < dialCount; i++) {
        const auto old = value(i);
        ui.startEntry(i);
        key(KeyPress::returnKey);
        REQUIRE(ui.editing == -1 && std::abs(value(i) - old) <= specs[i].step);
    }
    std::cout << "Graph, solo, locks, zoom and keyboard OK\n";

    // Presets: folders, equal names, bad files, recall with locks.
    const auto a = root.getChildFile("A/Example.psnare"), b = root.getChildFile("B/Example.psnare");
    REQUIRE(a.getParentDirectory().createDirectory().wasOk());
    REQUIRE(b.getParentDirectory().createDirectory().wasOk());
    REQUIRE(p.savePatch(a));
    const auto saved = p.values();
    const int savedLayers = p.layerLocks;
    p.setCurrentProgram(0);
    p.layerLocks = 0;
    REQUIRE(p.savePatch(b));
    REQUIRE(root.getChildFile("Kick.pkick").replaceWithText("PK11 not a snare"));
    REQUIRE(root.getChildFile("Bad.psnare").replaceWithText("PK11 not a snare"));
    ui.library.refresh();
    waitScan();
    const auto files = ui.library.files;
    REQUIRE(files.size() == 3);
    REQUIRE(ui.isInterestedInFileDrag({a.getFullPathName()}));
    REQUIRE(!ui.isInterestedInFileDrag({root.getChildFile("Kick.pkick").getFullPathName()}));
    auto index = [&](const File &f) {
        return factoryCount + int(std::find(files.begin(), files.end(), f) - files.begin());
    };
    REQUIRE(ui.selectedIndex(files) == index(b));
    REQUIRE(ui.selectPatch(index(a), files) && ui.selectedIndex(files) == index(a));
    REQUIRE(p.values() == saved && p.layerLocks == savedLayers && p.patchName == "Example");
    REQUIRE(!ui.selectPatch(index(root.getChildFile("Bad.psnare")), files) && p.values() == saved);
    for (int i = 0; i < 2 * (factoryCount + 2); i++)
        click({372, 22}); // the bad file is skipped
    REQUIRE(p.values() == saved);
    int entries = 0, ticks = 0;
    auto menu = ui.presetMenu(files);
    for (PopupMenu::MenuItemIterator it(menu); it.next();)
        if (it.getItem().itemID >= 10) {
            entries++;
            ticks += it.getItem().isTicked;
        }
    REQUIRE(entries == factoryCount + 3 && ticks == 1);
    std::cout << "Preset library OK\n";

    // The exported WAV is the first hit after a reset, sample for sample.
    for (int m = 0; m < 4; m++) {
        ui.setActual(param::model, (float)m);
        const auto f = root.getChildFile("export.wav");
        REQUIRE(ui.writeWav(f));
        std::unique_ptr<AudioFormatReader> reader(
            WavAudioFormat().createReaderFor(f.createInputStream().release(), true));
        REQUIRE(reader && reader->sampleRate == 48000 && reader->numChannels == 2 &&
                reader->bitsPerSample == 32 && reader->usesFloatingPointData);
        const int n = (int)reader->lengthInSamples;
        AudioBuffer<float> file(2, n), midi(2, n);
        REQUIRE(n > 0 && reader->read(&file, 0, n, 0, true, true));
        MidiBuffer none, note;
        p.reset();
        AudioBuffer<float> rest(2, 512);
        p.processBlock(rest, none);
        note.addEvent(MidiMessage::noteOn(1, 38, 1.f), 0);
        p.processBlock(midi, note);
        for (int c = 0; c < 2; c++)
            REQUIRE(!memcmp(file.getReadPointer(c), midi.getReadPointer(c), (size_t)n * sizeof(float)));
    }
    REQUIRE(testSlots(p, ui, root) && testShortWav(p, ui, root));
    // Mono hosts get the average of both channels.
    AudioBuffer<float> mono(1, 2048);
    MidiBuffer note;
    auto stereo = hit();
    p.reset();
    MidiBuffer none;
    p.processBlock(mono, none);
    note.addEvent(MidiMessage::noteOn(1, 38, 1.f), 0);
    p.processBlock(mono, note);
    for (int i = 0; i < 2048; i++)
        REQUIRE(mono.getSample(0, i) == .5f * (stereo.getSample(0, i) + stereo.getSample(1, i)));
    std::cout << "WAV export and mono output OK\n";
    return true;
}
int main(int argc, char **argv) {
    ScopedJuceInitialiser_GUI gui;
    if (argc == 3 && String(argv[1]) == "--bank")
        return makeBank(work(argv[2])) ? 0 : 2;
    const bool screenshots = argc == 2 && String(argv[1]) == "--screenshots";
    return testStorage() && testPanel(screenshots) && testBank(work("snare/presets/Vol1")) ? 0 : 1;
}
