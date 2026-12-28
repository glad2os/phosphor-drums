// Editor and preset tests without a host: Inspect [--screenshots | --bank NEW_DIR]
#include "Bank.h"
#include <iostream>
#include <numeric>
using namespace juce;
#define REQUIRE(x)                                                                                           \
    if (!(x)) {                                                                                              \
        std::cerr << "Test failed: " #x << " at " << __LINE__ << std::endl;                                  \
        return false;                                                                                        \
    }
static File work(const String &path) { return File::getCurrentWorkingDirectory().getChildFile(path); }

static bool testStorage() {
    Metal a;
    MemoryBlock bytes;
    a.getStateInformation(bytes);
    auto t = StateReader::read(bytes.getData(), bytes.getSize());
    REQUIRE(t.hasType("PhosphorMetal") && int(t["formatVersion"]) == Metal::formatVersion);
    REQUIRE(t["locks"].isInt64() && Mask(t["locks"]) == Metal::defaultLocks && !t.hasProperty("zoom"));
    REQUIRE(!StateReader::read(bytes.getData(), bytes.getSize() - 1).isValid());

    // A missing control takes its start value, an unknown one is ignored.
    t.removeChild(t.getChildWithProperty("id", "decay"), nullptr);
    t.appendChild(ValueTree("PARAM", {{"id", "future"}, {"value", 123}}), nullptr);
    t.getChildWithProperty("id", "ringhz").setProperty("value", 220.f, nullptr);
    a.state.getParameter("decay")->setValueNotifyingHost(1);
    REQUIRE(a.restore(t));
    const auto before = a.values();
    REQUIRE(before[param::decay] == specs[param::decay].start && std::abs(before[param::ringhz] - 220) < .01f);
    // The highest lock survives, unknown bits do not.
    t.setProperty("locks", bit(param::model) | bit(param::ringown) | bit(paramCount), nullptr);
    MemoryOutputStream stream;
    t.writeToStream(stream);
    a.setStateInformation(stream.getData(), (int)stream.getDataSize());
    REQUIRE(a.locks == (bit(param::model) | bit(param::ringown)));
    // Bad values and states of the other plug-ins leave everything unchanged.
    t.getChildWithProperty("id", "ringhz").setProperty("value", 9000.f, nullptr);
    REQUIRE(!a.restore(t) && a.values() == before);
    for (auto type : {"PhosphorKick", "PhosphorSnare"})
        REQUIRE(!a.restore(ValueTree(type)) && a.values() == before);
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
/// Events of the raw processor, where every sample is visible.
static bool testMidi() {
    Metal p;
    p.prepareToPlay(48000, 512);
    REQUIRE(p.getLatencySamples() == 44 && p.getTailLengthSeconds() >= 12);
    auto run = [&](std::initializer_list<std::pair<int, MidiMessage>> events, int n) {
        AudioBuffer<float> b(2, n);
        MidiBuffer m;
        for (auto &e : events)
            m.addEvent(e.second, e.first);
        p.processBlock(b, m);
        return b;
    };
    auto note = [](int number, float velocity = 1) { return MidiMessage::noteOn(1, number, velocity); };
    auto cc = [](int number, int value) { return MidiMessage::controllerEvent(1, number, value); };
    auto fresh = [&] {
        p.reset();
        run({}, 512);
    };
    // Every articulation of the engine, then the same with events in the middle of a block.
    std::vector<AudioBuffer<float>> sounds;
    for (int number : {60, 42, 44, 46, 53}) {
        fresh();
        sounds.push_back(run({{0, note(number)}}, 9600));
    }
    auto tail = [](const AudioBuffer<float> &b) { return b.getRMSLevel(0, 7200, 2400); };
    REQUIRE(tail(sounds[3]) > 30 * tail(sounds[0]) && tail(sounds[3]) > 30 * tail(sounds[1]));
    REQUIRE(tail(sounds[3]) > 30 * tail(sounds[2]));
    // The bell follows the pedal control too, but it is another sound.
    REQUIRE(memcmp(sounds[4].getReadPointer(0), sounds[0].getReadPointer(0), 2400 * sizeof(float)));
    REQUIRE(sounds[2].getMagnitude(0, 9600) < .6f * sounds[1].getMagnitude(0, 9600));
    // A note inside a block sounds as at the start of the next one.
    fresh();
    const auto inside = run({{1000, note(46)}, {1500, MidiMessage::noteOff(1, 46)}}, 9600);
    fresh();
    run({}, 1000);
    const auto after = run({{0, note(46)}}, 8600);
    REQUIRE(inside.getMagnitude(0, 1000) == 0);
    REQUIRE(!memcmp(inside.getReadPointer(0, 1000), after.getReadPointer(0), 8600 * sizeof(float)));
    // CC4 acts at its own sample and closes the tail.
    fresh();
    auto pressed = run({{0, note(46)}, {2400, cc(4, 127)}}, 9600);
    for (int i = 0; i < 2400; i++)
        REQUIRE(pressed.getSample(0, i) == sounds[3].getSample(0, i));
    REQUIRE(tail(pressed) < tail(sounds[3]) / 30 && p.foot == 127);
    // It also holds down the next hit, until a reset lifts the foot.
    REQUIRE(tail(run({{0, note(46)}}, 9600)) < tail(sounds[3]) / 30);
    for (int number : {120, 121, 123}) {
        run({{0, cc(4, 100)}}, 64);
        REQUIRE(p.foot == 100);
        run({{0, cc(number, 0)}}, 64);
        REQUIRE(p.foot == 0);
    }
    run({{0, cc(4, 64)}}, 64);
    fresh();
    REQUIRE(p.foot == 0);
    // The pedal control moves the tail of a knob hit, block by block.
    auto *pedal = p.state.getParameter("pedal");
    pedal->setValueNotifyingHost(1);
    fresh();
    run({{0, note(60)}}, 4800);
    const float ringing = run({}, 512).getRMSLevel(0, 0, 512);
    pedal->setValueNotifyingHost(0);
    run({}, 4800);
    REQUIRE(run({}, 512).getRMSLevel(0, 0, 512) < ringing / 30);
    // The WAV model without a file: a hit fails and nothing crashes.
    p.state.getParameter("model")->setValueNotifyingHost(1);
    run({{0, note(60)}}, 512);
    REQUIRE(p.failures == 1);
    std::cout << "Notes, CC4 and the live pedal OK\n";
    return true;
}
static bool testScope() {
    const std::atomic<bool> never{false}, always{true};
    Scope::Cache cache;
    Metal p;
    auto crash = p.values();
    for (const auto &c : kits)
        crash[(size_t)c.index] = c.v[2];
    crash[param::bloom] = 1;
    crash[param::decay] = 8000;
    crash[param::size] = 1;
    crash[param::quality] = 2;
    const auto start = Time::getMillisecondCounterHiRes();
    const auto longest = Scope::compute({crash, 96000, 0, {}}, never, cache);
    std::cout << "Longest crash at 96 kHz: " << roundToInt(longest->length) << " ms of sound in "
              << roundToInt(Time::getMillisecondCounterHiRes() - start) << " ms\n";
    REQUIRE(longest && !longest->failed && longest->length > 5000 && longest->length <= 12000);
    REQUIRE(!Scope::compute({crash, 48000, 0, {}}, always, cache));
    // The bloom opens the top later than the hit.
    const auto now = Scope::compute({crash, 48000, 0, {}}, never, cache);
    // A used engine draws the same picture as a new one.
    Scope::Cache fresh;
    REQUIRE(now->level == Scope::compute({crash, 48000, 0, {}}, never, fresh)->level);
    auto top = [&](float ms) {
        const auto &column = now->level[(size_t)Picture::columnAt(ms, now->span)];
        return std::accumulate(column.begin() + 64, column.end(), 0.f);
    };
    REQUIRE(top(120) > top(3));
    // Both axes and their inverses agree.
    for (float hz : {100.f, 1000.f, 20000.f})
        REQUIRE(std::abs(Picture::freqAt(Picture::rowAt(hz)) / hz - 1) < 1e-4f);
    for (float ms : {1.f, 100.f, 5000.f})
        REQUIRE(std::abs(Picture::timeAt(Picture::columnAt(ms, 7000), 7000) / ms - 1) < 1e-2f);

    // Many requests in a row: the last one wins, and an old one never comes later.
    Scope scope;
    for (int i = 0; i < 40; i++) {
        crash[param::decay] = 8000.f - 150.f * (float)i;
        scope.ask({crash, 48000, 0, {}});
        scope.poll();
        Thread::sleep(5);
    }
    const auto deadline = Time::getMillisecondCounter() + 20000;
    while (scope.busy() && Time::getMillisecondCounter() < deadline) {
        scope.poll();
        Thread::sleep(2);
    }
    REQUIRE(!scope.busy() && scope.picture);
    REQUIRE(scope.picture->length == Scope::compute({crash, 48000, 0, {}}, never, cache)->length);
    std::cout << "Spectrogram and its worker OK\n";
    return true;
}
/// The file of the WAV model in the editor, projects and presets.
template <class Settle, class Picture>
static bool testWav(Metal &p, Panel &ui, const File &root, Settle settle, Picture picture) {
    // Two different recordings made by the plug-in itself.
    const auto x = root.getChildFile("Ride.wav"), y = root.getChildFile("Hat.wav");
    const auto plain = root.getChildFile("B/Example.pmetal"), preset = root.getChildFile("With WAV.pmetal");
    p.setCurrentProgram(0);
    REQUIRE(ui.writeWav(y));
    ui.useKit(1);
    REQUIRE(ui.writeWav(x));
    auto sound = [&](Metal &m) {
        const std::atomic<bool> never{false};
        return renderHit(Metal::makePlayable(m.rate, m.wav).get(), m.values(), never);
    };
    auto drop = [&](const File &f) {
        ui.filesDropped({f.getFullPathName()}, 0, 0);
        settle();
    };
    auto isModel = [&](int m) { return p.values()[param::model] == (float)m; };
    p.setCurrentProgram(0);
    ui.view = Panel::waveView;
    ui.setActual(param::pedal, 1);
    ui.setActual(param::decay, 3000);
    REQUIRE(!p.wav && isModel(model808) && ui.isInterestedInFileDrag({x.getFullPathName()}));
    drop(x);
    REQUIRE(p.wav && p.wav->getSize() == (size_t)x.getSize() && isModel(modelWav));
    REQUIRE(ui.notice.isEmpty() && !ui.scope.picture->failed && ui.wavName == "Ride");
    const auto ride = sound(p);
    REQUIRE(!ride[0].empty() && picture("target/MetalWav.png"));
    drop(y);
    REQUIRE(!sound(p)[0].empty() && sound(p) != ride);
    drop(x);
    REQUIRE(sound(p) == ride);

    // The running plug-in plays the file, and the pedal closes it.
    auto tail = [&](int cc4) {
        AudioBuffer<float> b(2, 14400);
        MidiBuffer m;
        p.reset();
        m.addEvent(MidiMessage::noteOn(1, 46, 1.f), 0);
        m.addEvent(MidiMessage::controllerEvent(1, 4, cc4), 4800);
        p.processBlock(b, m);
        return b.getRMSLevel(0, 12000, 2400);
    };
    REQUIRE(tail(0) > 1e-3f && tail(127) < tail(0) / 30);

    // Bad files change nothing.
    const auto bad = root.getChildFile("Bad.wav"), big = root.getChildFile("Big.wav");
    REQUIRE(bad.replaceWithText("not a wav"));
    {
        FileOutputStream out(big);
        REQUIRE(out.setPosition(0) && out.writeRepeatedByte(0, (size_t)Metal::maxWav + 1));
    }
    for (auto &f : {bad, big, root.getChildFile("missing.wav")}) {
        drop(f);
        REQUIRE(ui.notice == "BAD WAV" && sound(p) == ride);
    }
    // Projects and presets carry the file.
    MemoryBlock bytes;
    p.getStateInformation(bytes);
    Metal other;
    other.prepareToPlay(48000, 512);
    other.setStateInformation(bytes.getData(), (int)bytes.getSize());
    REQUIRE(sound(other) == ride && other.wavName == "Ride");
    REQUIRE(p.savePatch(preset));
    // Factory sounds keep the file, a preset brings its own.
    p.setCurrentProgram(0);
    REQUIRE(p.wav);
    REQUIRE(ui.loadPreset(plain) && ui.notice == "WAV REPLACED" && !p.wav);
    REQUIRE(ui.loadPreset(preset) && ui.notice.isEmpty() && sound(p) == ride);
    // A file that does not play leaves the other settings alone, and the other
    // models go on.
    auto t = p.snapshot();
    t.setProperty("wav", MemoryBlock("RIFF", 4), nullptr);
    t.getChildWithProperty("id", "tune").setProperty("value", 5.f, nullptr);
    REQUIRE(p.restore(t) && std::abs(p.values()[param::tune] - 5) < .01f && p.engine);
    settle();
    REQUIRE(ui.notice == "BAD WAV" && ui.scope.picture->failed);
    p.setCurrentProgram(0);
    settle();
    REQUIRE(ui.notice.isEmpty() && !sound(p)[0].empty());
    // A file of one sample.
    const auto tiny = root.getChildFile("Tiny.wav");
    {
        WavAudioFormat format;
        auto *stream = new FileOutputStream(tiny);
        std::unique_ptr<AudioFormatWriter> writer(format.createWriterFor(stream, 48000, 1, 16, {}, 0));
        const float sample = .5f, *channels[] = {&sample, nullptr};
        REQUIRE(writer && writer->writeFromFloatArrays(channels, 1, 1));
    }
    drop(tiny);
    REQUIRE(ui.notice == "BAD WAV" && isModel(model808));
    // A WAV dragged out of this window does not come back.
    REQUIRE(ui.loadPreset(preset));
    ui.draggingOut = true;
    REQUIRE(!ui.isInterestedInFileDrag({y.getFullPathName()}));
    drop(y);
    REQUIRE(sound(p) == ride);
    ui.draggingOut = false;
    // The cross removes the file.
    ui.view = Panel::waveView;
    const auto at = Panel::wavCross().getCentre().toFloat() * ((float)ui.getWidth() / Panel::W);
    ui.mouseDown(MouseEvent(Desktop::getInstance().getMainMouseSource(), at,
                            ModifierKeys(ModifierKeys::leftButtonModifier), 1, 0, 0, 0, 0, &ui, &ui, Time(), at,
                            Time(), 1, false));
    settle();
    REQUIRE(!p.wav && ui.notice.startsWith("NO WAV"));
    std::cout << "WAV model OK\n";
    return true;
}
static bool testPanel(bool screenshots) {
    Metal p;
    p.prepareToPlay(48000, 512);
    Panel ui(p);
    auto settle = [&] {
        ui.timerCallback();
        while (ui.scope.busy()) {
            Thread::sleep(2);
            ui.timerCallback();
        }
    };
    auto picture = [&](const String &path) {
        settle();
        FileOutputStream out(work(path));
        out.setPosition(0);
        out.truncate();
        return PNGImageFormat().writeImageToStream(ui.createComponentSnapshot(ui.getLocalBounds()), out);
    };
    auto mouse = [&](int x, int y, int flags = ModifierKeys::leftButtonModifier, int clicks = 1) {
        auto pos = Point<float>((float)x * ui.getWidth() / Panel::W, (float)y * ui.getHeight() / Panel::H);
        return MouseEvent(Desktop::getInstance().getMainMouseSource(), pos, ModifierKeys(flags), 1, 0, 0, 0,
                          0, &ui, &ui, Time(), pos, Time(), clicks, false);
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
    TemporaryFile temp(work("target").getChildFile("metal-test"));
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
    const String pictures = screenshots ? "metal/plugin/" : "target/Metal";
    REQUIRE(picture("target/MetalHat.png"));

    // The kit buttons set their table, whatever Randomize must leave alone.
    REQUIRE(p.locks == Metal::defaultLocks);
    for (int kit : {1, 0, 2}) {
        click(Panel::kitButton(kit).getCentre());
        for (const auto &c : kits)
            REQUIRE(std::abs(value(c.index) - c.v[kit]) < 1e-3f * jmax(1.f, c.v[kit]));
        REQUIRE(value(param::output) == specs[param::output].start && std::abs(value(param::tune)) < 1e-3f);
        if (kit == 1)
            REQUIRE(picture("target/MetalRide.png"));
    }
    REQUIRE(picture(pictures + "Preview.png"));
    // Other locks hold against them.
    p.locks.fetch_or(bit(param::decay));
    click(Panel::kitButton(0).getCentre());
    REQUIRE(std::abs(value(param::decay) - 4500) < 1 && std::abs(value(param::size) - .1f) < 1e-3f);
    REQUIRE(value(param::model) == model808);
    p.locks = Metal::defaultLocks;
    click(Panel::kitButton(2).getCentre());
    settle();

    // SPECTRO: the marker, the lower border and the open field.
    auto was = p.values();
    drag(ui.bloomAt(), 30, 20);
    REQUIRE(value(param::swell) > was[param::swell] && value(param::bloom) < was[param::bloom] - .1f);
    was = p.values();
    const float span = ui.span;
    ui.mouseDown(mouse(400, ui.cutAt()));
    ui.mouseDrag(mouse(400, ui.cutAt() - 30));
    REQUIRE(ui.grip == Panel::cutGrip && ui.span == span);
    ui.mouseUp(mouse(400, 100));
    REQUIRE(value(param::lowcut) > 1000 && value(param::decay) == was[param::decay]);
    // Under the graph the line reaches the end of the range.
    drag({400, ui.cutAt()}, 0, 200);
    REQUIRE(value(param::lowcut) == 20 && ui.cutAt() == Panel::base);
    drag({300, 100}, -60, 0);
    REQUIRE(value(param::decay) < was[param::decay] / 2 && value(param::bloom) == was[param::bloom]);
    settle();
    REQUIRE(ui.span < span);
    click(Panel::viewTab(Panel::waveView).getCentre());
    was = p.values();
    drag({300, 100}, -60, 30);
    REQUIRE(ui.view == Panel::waveView && p.values() == was);
    REQUIRE(picture(screenshots ? "metal/plugin/Wave.png" : "target/MetalWave.png"));
    click(Panel::viewTab(Panel::spectroView).getCentre());

    // The pedal is on every page: absolute position, lock and numeric entry.
    for (int page = 0; page < pageCount; page++) {
        click({20 + page * 121, 190});
        REQUIRE(ui.page == page);
        click({Panel::pedalLeft + Panel::pedalWidth / 4, 168});
        REQUIRE(std::abs(value(param::pedal) - .25f) < .011f);
        drag({200, 168}, 400, 0);
        REQUIRE(value(param::pedal) == 1);
        REQUIRE(picture("target/MetalPage" + String(page + 1) + ".png"));
    }
    // The last page ends after five dials.
    click({400, 245});
    click({400, 272});
    REQUIRE(ui.active == -1 && ui.editing == -1);
    click({100, 168}, ModifierKeys::rightButtonModifier);
    REQUIRE(!(p.locks & bit(param::pedal)) && value(param::pedal) == 1);
    click({100, 168}, ModifierKeys::rightButtonModifier);
    click({464, 168});
    REQUIRE(ui.editing == param::pedal && ui.page == 1);
    ui.input.setText("0.4", false);
    key(KeyPress::returnKey);
    REQUIRE(ui.editing == -1 && std::abs(value(param::pedal) - .4f) < .001f);

    // Model buttons. WAV without a file only says so, here from the host.
    for (int m = modelPlate; m >= 0; m--) {
        click(Panel::modelButton(m).getCentre());
        REQUIRE(value(param::model) == (float)m);
    }
    p.state.getParameter("model")->setValueNotifyingHost(1);
    settle();
    REQUIRE(ui.notice.startsWith("NO WAV") && ui.scope.picture->failed);
    p.state.getParameter("model")->setValueNotifyingHost(0);
    settle();
    REQUIRE(ui.notice.isEmpty());
    p.setCurrentProgram(0);
    settle();

    // Randomize.
    ui.setActual(param::ringhz, 3000);
    click({20, 190});
    click({100, 245}, ModifierKeys::rightButtonModifier); // tune
    const auto base = p.values();
    for (int round = 0; round < 20; round++)
        ui.mutate();
    const auto mixed = p.values();
    const Mask still = Metal::defaultLocks | bit(param::tune) | bit(param::crush) | bit(param::room) |
                       bit(param::ring) | bit(param::highcut);
    for (int i = 0; i < paramCount; i++) {
        if (still & bit(i))
            REQUIRE(mixed[(size_t)i] == base[(size_t)i]);
        REQUIRE(mixed[(size_t)i] >= specs[i].min && mixed[(size_t)i] <= specs[i].max);
    }
    REQUIRE(mixed[param::decay] != base[param::decay] && mixed[param::ringhz] != base[param::ringhz]);
    p.locks = 0;
    for (int round = 0; round < 40; round++) {
        ui.mutate();
        REQUIRE(value(param::model) != modelWav);
    }
    p.locks = Metal::defaultLocks;

    // Zoom and numeric entry.
    for (int z : {75, 125, 150, 100}) {
        p.zoom = z;
        ui.timerCallback();
        REQUIRE(ui.getWidth() == z * 10);
        click({440, 190});
        click({100, 272});
        REQUIRE(ui.editing == param::ringhz);
        ui.input.setText("440 Hz", false);
        key(KeyPress::returnKey);
        REQUIRE(ui.editing == -1 && std::abs(value(param::ringhz) - 440) < .01f);
        click({100, 272});
        ui.input.setText("9000", false);
        key(KeyPress::returnKey);
        REQUIRE(ui.invalid && ui.editing == param::ringhz);
        key(KeyPress::escapeKey);
        REQUIRE(ui.editing == -1 && std::abs(value(param::ringhz) - 440) < .01f);
    }
    ui.startEntry(param::highcut);
    ui.input.setText("7000", false);
    REQUIRE(picture("target/MetalEntry.png"));
    key(KeyPress::tabKey);
    REQUIRE(ui.editing == param::room && value(param::highcut) == 7000);
    key(KeyPress::tabKey, ModifierKeys::shiftModifier);
    ui.input.setText("off", false);
    key(KeyPress::returnKey);
    REQUIRE(value(param::highcut) == 20000);
    for (int i = 0; i < dialCount; i++) {
        const auto old = value(i);
        ui.startEntry(i);
        key(KeyPress::returnKey);
        REQUIRE(ui.editing == -1 && std::abs(value(i) - old) <= specs[i].step);
    }
    std::cout << "Graph, pedal, kits, locks, zoom and keyboard OK\n";

    // Presets: folders, equal names, bad files, recall with locks.
    const auto a = root.getChildFile("A/Example.pmetal"), b = root.getChildFile("B/Example.pmetal");
    REQUIRE(a.getParentDirectory().createDirectory().wasOk());
    REQUIRE(b.getParentDirectory().createDirectory().wasOk());
    p.locks = bit(param::ringown);
    REQUIRE(p.savePatch(a));
    MemoryBlock raw;
    REQUIRE(a.loadFileAsData(raw) && !memcmp(raw.getData(), "PM10", 4));
    const auto saved = p.values();
    p.setCurrentProgram(0);
    p.locks = Metal::defaultLocks;
    REQUIRE(p.savePatch(b));
    REQUIRE(root.getChildFile("Kick.pkick").replaceWithText("PK11 not a metal"));
    REQUIRE(root.getChildFile("Bad.pmetal").replaceWithText("PS10 not a metal"));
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
    REQUIRE(p.values() == saved && p.locks == bit(param::ringown) && p.patchName == "Example");
    REQUIRE(!ui.selectPatch(index(root.getChildFile("Bad.pmetal")), files) && p.values() == saved);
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

    // The exported WAV is the first hit after a reset, sample for sample and
    // without the delay of the engine.
    const int delay = p.getLatencySamples();
    for (int m = 0; m < modelWav; m++) {
        p.setCurrentProgram(0);
        ui.setActual(param::model, (float)m);
        ui.setActual(param::pedal, .6f);
        ui.setActual(param::ring, m == modelPlate ? .5f : 0);
        const auto f = root.getChildFile("export.wav");
        REQUIRE(ui.writeWav(f));
        std::unique_ptr<AudioFormatReader> reader(
            WavAudioFormat().createReaderFor(f.createInputStream().release(), true));
        REQUIRE(reader && reader->sampleRate == 48000 && reader->numChannels == 2 &&
                reader->bitsPerSample == 32 && reader->usesFloatingPointData);
        const int n = (int)reader->lengthInSamples;
        AudioBuffer<float> file(2, n), midi(2, n + delay);
        REQUIRE(n > 0 && reader->read(&file, 0, n, 0, true, true));
        MidiBuffer none, note;
        p.reset();
        AudioBuffer<float> rest(2, 512);
        p.processBlock(rest, none);
        note.addEvent(MidiMessage::noteOn(1, 60, 1.f), 0);
        p.processBlock(midi, note);
        for (int c = 0; c < 2; c++)
            REQUIRE(!memcmp(file.getReadPointer(c), midi.getReadPointer(c, delay), (size_t)n * sizeof(float)));
    }
    REQUIRE(testWav(p, ui, root, settle, picture));
    // Mono hosts get the average of both channels.
    p.setCurrentProgram(0);
    auto hit = [&](int channels) {
        AudioBuffer<float> rest(channels, 512), b(channels, 2048);
        MidiBuffer none, note;
        p.reset();
        p.processBlock(rest, none);
        note.addEvent(MidiMessage::noteOn(1, 46, 1.f), 0);
        p.processBlock(b, note);
        return b;
    };
    const auto stereo = hit(2), mono = hit(1);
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
    return testStorage() && testMidi() && testScope() && testPanel(screenshots) &&
                   testBank(work("metal/presets/Vol1"))
               ? 0
               : 1;
}
