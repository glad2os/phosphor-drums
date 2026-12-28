#include "Panel.h"
using namespace juce;
void Panel::useTool(int i) {
    switch (i) {
    case randomTool:
        return mutate();
    case saveTool:
        return fileDialog(true);
    case loadTool:
        return fileDialog(false);
    case folderTool:
        return chooseFolder();
    case dragTool:
        draggingWav = true;
        return;
    case exportTool:
        return fileDialog(true, true);
    case zoomTool:
        return zoomMenu();
    }
}
void Panel::resizePanel() {
    scale = k.zoom.load();
    setSize(W * scale / 50, H * scale / 50);
}
void Panel::zoomMenu() {
    PopupMenu menu;
    for (int z : {75, 100, 125, 150})
        menu.addItem(z, String(z) + "%", true, z == scale);
    menu.showMenuAsync(PopupMenu::Options().withTargetComponent(this).withTargetScreenArea(
                           localAreaToGlobal(Rectangle<int>(getWidth() - 100, getHeight() - 60, 100, 40))),
                       [safe = Component::SafePointer<Panel>(this)](int id) {
                           if (safe && id) {
                               safe->k.zoom = id;
                               safe->resizePanel();
                           }
                       });
}
void Panel::mutate() {
    Random rng;
    const auto start = k.values();
    const Mask locked = k.locks;
    for (int i = 0; i < paramCount; i++) {
        if (locked & bit(i))
            continue;
        if (i == param::model || i == param::quality) {
            setOnce(i, (float)rng.nextInt(i == param::model ? modelWav : 3));
            continue;
        }
        // Effects that are off stay off, and loudness moves less than timbre.
        const float now = start[(size_t)i];
        if ((now == 0 && (i == param::crush || i == param::room || i == param::ring)) ||
            (now == specs[i].max && i == param::highcut))
            continue;
        const float range = i == param::vary || i == param::output                          ? .05f
                            : i == param::drive || i == param::crush || i == param::room ||
                                    i == param::ring
                                ? .12f
                                : .2f;
        auto *p = k.state.getParameter(specs[i].id);
        const float to = p->convertTo0to1(now) + (rng.nextFloat() * 2 - 1) * range;
        setOnce(i, p->convertFrom0to1(jlimit(0.f, 1.f, to)));
    }
    timerCallback();
}
/// HAT, RIDE and CRASH. Locks hold, except for the three controls that make
/// the kind of cymbal.
void Panel::useKit(int kit) {
    for (const auto &c : kits)
        if ((Metal::kitCore & bit(c.index)) || !(k.locks & bit(c.index)))
            setOnce(c.index, c.v[kit]);
    timerCallback();
}
bool Panel::writeWav(const File &file) {
    const std::atomic<bool> never{false};
    Recording wav;
    {
        const ScopedLock l(k.patchLock);
        wav = k.wav;
    }
    const auto engine = Metal::makePlayable(k.rate, wav);
    const auto wave = renderHit(engine.get(), k.values(), never);
    if (wave[0].empty())
        return false;
    MemoryBlock data;
    auto stream = std::make_unique<MemoryOutputStream>(data, false);
    std::unique_ptr<AudioFormatWriter> writer(
        WavAudioFormat().createWriterFor(stream.get(), k.rate, 2, 32, {}, 0));
    if (!writer)
        return false;
    stream.release();
    const float *chans[] = {wave[0].data(), wave[1].data(), nullptr};
    if (!writer->writeFromFloatArrays(chans, 2, (int)wave[0].size()))
        return false;
    writer.reset();
    return file.replaceWithData(data.getData(), data.getSize());
}
String Panel::fileStem() const {
    return File::createLegalFileName("Phosphor Metal " +
                                     (custom ? userName : String(presets[current].name)) + " " +
                                     displayValue(param::model, v[param::model]));
}
void Panel::fileDialog(bool save, bool audio) {
    const File dir = audio ? home("Renders") : library.folder;
    if (dir.createDirectory().failed()) {
        notice = "FOLDER ERROR";
        return;
    }
    const String ext = audio ? ".wav" : ".pmetal";
    picker = std::make_unique<FileChooser>(audio ? "Export WAV" : save ? "Save preset" : "Load preset",
                                           save ? dir.getNonexistentChildFile(fileStem(), ext) : dir,
                                           "*" + ext);
    const int flags = FileBrowserComponent::canSelectFiles |
                      (save ? FileBrowserComponent::saveMode | FileBrowserComponent::warnAboutOverwriting
                            : FileBrowserComponent::openMode);
    picker->launchAsync(
        flags, [safe = Component::SafePointer<Panel>(this), save, audio, ext](const FileChooser &fc) {
            if (!safe || fc.getResult() == File())
                return;
            safe->repaint();
            auto f = fc.getResult();
            if (save && !f.hasFileExtension(ext)) {
                f = File(f.getFullPathName() + ext);
                if (f.exists()) {
                    safe->notice = "FILE EXISTS";
                    return;
                }
            }
            const bool ok = audio ? safe->writeWav(f) : save ? safe->k.savePatch(f) : safe->loadPreset(f);
            if (save)
                safe->notice = ok ? String() : "FILE ERROR";
            if (ok && save && !audio)
                safe->library.refresh();
            safe->timerCallback();
        });
}
void Panel::loadWav(const File &file) {
    if (k.setWav(file)) {
        setOnce(param::model, modelWav);
        notice = String();
    } else
        notice = "BAD WAV";
    timerCallback();
    repaint();
}
void Panel::chooseWav() {
    picker = std::make_unique<FileChooser>(
        "Load a WAV, up to 16 MiB", File::getSpecialLocation(File::userMusicDirectory), "*.wav");
    picker->launchAsync(FileBrowserComponent::openMode | FileBrowserComponent::canSelectFiles,
                        [safe = Component::SafePointer<Panel>(this)](const FileChooser &fc) {
                            if (safe && fc.getResult() != File())
                                safe->loadWav(fc.getResult());
                        });
}
void Panel::dragOut() {
    const auto dir = home("Renders");
    const auto f = dir.getNonexistentChildFile(fileStem(), ".wav", false);
    if (dir.createDirectory().failed() || !writeWav(f))
        notice = "WAV ERROR";
    else {
        // The drag goes on after this call, the callback runs when it ends.
        draggingOut = true;
        if (!DragAndDropContainer::performExternalDragDropOfFiles(
                {f.getFullPathName()}, false, this, [safe = Component::SafePointer<Panel>(this)] {
                    if (safe)
                        safe->draggingOut = false;
                })) {
            draggingOut = false;
            notice = "DRAG FAILED";
        }
    }
    repaint();
}
