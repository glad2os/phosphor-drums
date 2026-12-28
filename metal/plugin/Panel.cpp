#include "Panel.h"
using namespace juce;

Panel::Panel(Metal &processor) : AudioProcessorEditor(processor), k(processor) {
    setOpaque(true);
    initEntry();
    library.extension = "pmetal";
    library.init(libraryPref(), home("Presets"));
    resizePanel();
    timerCallback();
    startTimerHz(20);
}
Panel::~Panel() {
    input.onFocusLost = nullptr;
    finish();
}
void Panel::timerCallback() {
    bool dirty = false;
    if (failures != k.failures) {
        failures = k.failures;
        notice = problem();
        dirty = true;
    }
    if (library.poll()) {
        if (notice == "SCANNING...")
            notice = library.files.empty() ? "NO PRESETS" : String();
        dirty = true;
    }
    if (scale != k.zoom) {
        resizePanel();
        dirty = true;
    }
    {
        const ScopedLock l(k.patchLock);
        const auto &reference = k.custom ? k.reference : presets[k.program].v;
        dirty |= current != k.program || custom != k.custom || userName != k.patchName ||
                 defaults != reference;
        current = k.program;
        custom = k.custom;
        userName = k.patchName;
        defaults = reference;
    }
    dirty |= lastLocks != k.locks;
    lastLocks = k.locks;
    bool sound = false;
    if (rev != k.revision) {
        rev = k.revision;
        rate = k.rate;
        const ScopedLock l(k.patchLock);
        hasWav = k.wav != nullptr;
        wavName = k.wavName;
        sound = true;
    }
    auto next = k.values();
    if (sound || v != next) {
        v = next;
        refreshScope();
        dirty = true;
    }
    if (scope.poll()) {
        span = scope.picture->span;
        if (scope.picture->failed)
            notice = problem();
        else if (silent)
            notice = String();
        silent = scope.picture->failed;
        drawSpectrogram();
        dirty = true;
    }
    if (hit != k.hits) {
        flash = hit == -1 ? 0 : 3;
        hit = k.hits;
        dirty = true;
    } else if (flash > 0 && --flash == 0)
        dirty = true;
    if (dirty)
        repaint();
}
void Panel::refreshScope() {
    Recording wav;
    if (roundToInt(v[param::model]) == modelWav) {
        const ScopedLock l(k.patchLock);
        wav = k.wav;
    }
    scope.ask({v, rate, grip == noGrip ? 0 : span, wav});
}
String Panel::problem() const {
    if (roundToInt(k.values()[param::model]) != modelWav)
        return "HIT FAILED";
    const ScopedLock l(k.patchLock);
    return k.wav ? "BAD WAV" : "NO WAV: CLICK THE WAV BUTTON";
}

void Panel::label(Graphics &g, int x, int y, String str, int size, bool invert) {
    g.setColour(invert ? paper : ink);
    for (auto c : str) {
        if (c < 32 || c > 126) {
            g.setFont(FontOptions(11.f * size));
            g.drawFittedText(String::charToString(c), x, y, 6 * size, 11 * size, Justification::centred, 1);
        } else {
            auto &rows = font6[c - 32];
            for (int r = 0; r < 11; r++)
                for (int col = 0; col < 6; col++)
                    if (rows[r] & (32 >> col))
                        g.fillRect(x + col * size, y + r * size, size, size);
        }
        x += size * 6;
    }
}
void Panel::centered(Graphics &g, int cx, int y, const String &str, bool invert) {
    label(g, cx - str.length() * 3, y, str, 1, invert);
}
void Panel::box(Graphics &g, int x, int y, int w, int h, const String &str, bool on) {
    g.setColour(ink);
    if (on)
        g.fillRect(x, y, w, h);
    else
        g.drawRect(x, y, w, h);
    centered(g, x + w / 2, y + (h - 11) / 2, str, on);
}
void Panel::padlock(Graphics &g, int x, int y, bool closed, bool invert) {
    g.setColour(invert ? paper : ink);
    g.fillRect(x, y + 3, 6, 5);
    if (closed)
        g.drawRect(x + 1, y, 4, 5);
    else {
        // The open shackle stands on one leg.
        g.fillRect(x + 1, y - 1, 1, 4);
        g.fillRect(x + 1, y - 1, 4, 1);
        g.fillRect(x + 4, y - 1, 1, 2);
    }
}
void Panel::dial(Graphics &g, int i, int cx) {
    const int cy = 245;
    centered(g, cx, 208, String(specs[i].name).toUpperCase());
    if (k.locks & bit(i))
        padlock(g, cx + 23, 210, true);
    const float value = k.state.getParameter(specs[i].id)->convertTo0to1(v[i]);
    auto point = [&](float a, float r) {
        const float angle = (a - .5f) * 4.71f;
        return Point<int>(cx + roundToInt(r * std::sin(angle)), cy - roundToInt(r * std::cos(angle)));
    };
    g.setColour(ink);
    for (int j = 0; j <= 32; j++)
        for (int r = 22; r <= (j % 4 ? 22 : 23); r++) {
            auto p = point(j / 32.f, (float)r);
            g.fillRect(p.x, p.y, 1, 1);
        }
    for (int j = 0; j <= 180; j++) {
        const float a = j / 180.f;
        for (int r = 16; r <= (a <= value ? 19 : 16); r++) {
            auto p = point(a, (float)r);
            g.fillRect(p.x, p.y, 1, 1);
        }
    }
    for (int r = 4; r < 14; r++) {
        auto p = point(value, (float)r);
        g.fillRect(p.x - 1, p.y - 1, 2, 2);
    }
    g.fillRect(cx - 1, cy - 1, 3, 3);
    const bool invert = i == active;
    if (invert)
        g.fillRect(cx - 26, 266, 52, 14);
    centered(g, cx, 267, displayValue(i, v[i]), invert);
}

Rectangle<int> Panel::modelButton(int i) { return {10 + i * 58, 292, 54, 19}; }
Rectangle<int> Panel::kitButton(int i) { return {262 + i * 77, 292, 74, 19}; }
void Panel::drawSource(Graphics &g) {
    for (int i = 0; i < modelCount; i++) {
        auto r = modelButton(i);
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), modelNames[i], roundToInt(v[param::model]) == i);
    }
    if (k.locks & bit(param::model))
        padlock(g, 245, 298, true);
    for (int i = 0; i < kitCount; i++) {
        auto r = kitButton(i);
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), kitNames[i]);
    }
}
void Panel::drawTools(Graphics &g) {
    const String labels[toolCount] = {"RANDOMIZE",
                                      "SAVE",
                                      "LOAD",
                                      library.pending.valid() ? String("SCAN...")
                                                              : "FOLDER " + String((int)library.files.size()),
                                      "DRAG WAV >>",
                                      "EXPORT WAV",
                                      String(scale) + "%"};
    for (int i = 0; i < toolCount; i++) {
        auto r = tools[i];
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), labels[i], i == dragTool);
    }
}
void Panel::paint(Graphics &dest) {
    Graphics g(screen);
    g.fillAll(paper);
    label(g, 10, 7, "PHOSPHOR METAL", 2);
    // Closed, foot, open and bell. Other notes follow the pedal.
    label(g, 11, 28, "GLAD2OS / NOTES 42 44 46 53");
    bool edited = false;
    for (int i = 0; i < paramCount; i++)
        edited |= std::abs(v[i] - defaults[i]) > specs[i].step * .51f;
    box(g, 202, 12, 22, 22, "<");
    box(g, 227, 12, 132, 22,
        (custom ? userName.substring(0, 16).toUpperCase()
                : String(current + 1).paddedLeft('0', 2) + " / " + presets[current].name) +
            (edited ? " *" : ""));
    g.setColour(ink);
    for (int i = 0; i < 3; i++)
        g.fillRect(350 + i, 22 + i, 5 - 2 * i, 1);
    box(g, 362, 12, 22, 22, ">");
    box(g, 398, 12, 92, 22, flash ? "*  HIT  *" : "> TRIGGER", !flash);
    g.setColour(ink);
    g.fillRect(10, 41, 480, 1);
    // Left-hand botanical plate from the Phosphor LCD gallery.
    g.setImageResamplingQuality(Graphics::mediumResamplingQuality);
    g.drawImage(plate, 19, 47, 111, 108, 18, 168, 690, 690);
    drawGraph(g);
    drawPedal(g);
    const char *tabs[] = {"01 / METAL", "02 / MOTION", "03 / DRIVE + ROOM", "04 / RING"};
    for (int j = 0; j < pageCount; j++)
        box(g, 10 + j * 121, 180, 117, 20, tabs[j], page == j);
    for (int j = 0; j < 8 && page * 8 + j < dialCount; j++)
        dial(g, page * 8 + j, 40 + j * 60);
    g.setColour(ink);
    g.fillRect(10, 284, 480, 1);
    drawSource(g);
    if (editing >= 0)
        drawEntryHelp(g);
    else
        drawTools(g);
    // Subtle 4-neighbour phosphor spill. Use a copy so bright strokes stay sharp.
    Image lit = screen.createCopy();
    {
        Image::BitmapData src(screen, Image::BitmapData::readOnly);
        Image::BitmapData dst(lit, Image::BitmapData::readWrite);
        for (int y = 1; y < H - 1; y++)
            for (int x = 1; x < W - 1; x++) {
                if (src.getPixelColour(x, y).getGreen() > 40)
                    continue;
                const int light = src.getPixelColour(x - 1, y).getGreen() +
                                  src.getPixelColour(x + 1, y).getGreen() +
                                  src.getPixelColour(x, y - 1).getGreen() +
                                  src.getPixelColour(x, y + 1).getGreen() - 104;
                if (light > 0)
                    dst.setPixelColour(x, y, paper.interpolatedWith(ink, light * .00032f));
            }
    }
    dest.setImageResamplingQuality(Graphics::lowResamplingQuality);
    dest.drawImage(lit, getLocalBounds().toFloat(), RectanglePlacement::stretchToFit);
    dest.setColour(Colours::black.withAlpha(.13f));
    for (int y = 1; y < getHeight(); y += 2)
        dest.fillRect(0, y, getWidth(), 1);
}

int Panel::gx(int x) const { return roundToInt(float(W) * x / getWidth()); }
int Panel::gy(int y) const { return roundToInt(float(H) * y / getHeight()); }
int Panel::knob(int x, int y) const {
    if (y < 204 || y > 282 || x < 10 || x >= 490)
        return -1;
    const int i = page * 8 + (x - 10) / 60;
    return i < dialCount ? i : -1;
}
void Panel::setActual(int i, float value) {
    auto *p = k.state.getParameter(specs[i].id);
    p->setValueNotifyingHost(p->convertTo0to1(jlimit(specs[i].min, specs[i].max, value)));
}
void Panel::setOnce(int i, float value) {
    auto *p = k.state.getParameter(specs[i].id);
    p->beginChangeGesture();
    setActual(i, value);
    p->endChangeGesture();
}
void Panel::mouseDown(const MouseEvent &e) {
    if (editing >= 0 && !commit())
        cancelEntry();
    const int x = gx(e.x), y = gy(e.y);
    const bool second = e.mods.isPopupMenu() || e.mods.isAltDown();
    notice = String();
    repaint();
    for (int i = 0; i < toolCount; i++)
        if (tools[i].contains(x, y)) {
            useTool(i);
            return;
        }
    for (int i = 0; i < viewCount; i++)
        if (viewTab(i).contains(x, y)) {
            view = i;
            return;
        }
    for (int i = 0; i < modelCount; i++)
        if (modelButton(i).contains(x, y)) {
            if (second) {
                k.locks.fetch_xor(bit(param::model));
                k.changed();
            } else if (i == modelWav && !hasWav)
                chooseWav();
            else
                setOnce(param::model, (float)i);
            timerCallback();
            return;
        }
    if (view == waveView && wavBox.contains(x, y)) {
        if (hasWav && wavCross().contains(x, y))
            k.setWav(File());
        else
            chooseWav();
        timerCallback();
        return;
    }
    for (int i = 0; i < kitCount; i++)
        if (kitButton(i).contains(x, y)) {
            useKit(i);
            return;
        }
    if (pedalStrip.contains(x, y) && (second || x >= pedalLeft + pedalWidth)) {
        if (second) {
            k.locks.fetch_xor(bit(param::pedal));
            k.changed();
        } else
            startEntry(param::pedal);
        return;
    }
    if (startGrip(x, y))
        return;
    if (y >= 12 && y < 34) {
        if (x >= 398 && x < 490)
            k.preview = true;
        else if (x >= 227 && x < 359)
            showPresets();
        else if (x >= 202 && x < 384)
            stepPatch(x < 225 ? -1 : 1);
        return;
    }
    if (y >= 180 && y < 200 && x >= 10 && x < 490) {
        page = jmin(pageCount - 1, (x - 10) / 121);
        return;
    }
    const int i = knob(x, y);
    if (i < 0)
        return;
    if (second) {
        k.locks.fetch_xor(bit(i));
        k.changed();
        return;
    }
    if (y >= 264) {
        startEntry(i);
        return;
    }
    active = i;
    auto *p = k.state.getParameter(specs[i].id);
    from = p->getValue();
    p->beginChangeGesture();
    if (e.getNumberOfClicks() > 1)
        p->setValueNotifyingHost(p->convertTo0to1(defaults[i]));
    else if (i == param::quality)
        p->setValueNotifyingHost(from >= .99f ? 0.f : from + .5f);
    timerCallback();
}
void Panel::mouseDrag(const MouseEvent &e) {
    if (draggingWav && e.getDistanceFromDragStart() > 5) {
        draggingWav = false;
        dragOut();
        return;
    }
    if (grip != noGrip) {
        moveGrip(gx(e.x), gy(e.y));
        return;
    }
    if (active < 0 || active == param::quality)
        return;
    k.state.getParameter(specs[active].id)
        ->setValueNotifyingHost(jlimit(
            0.f, 1.f, from - e.getDistanceFromDragStartY() / (e.mods.isShiftDown() ? 1600.f : 190.f)));
}
void Panel::finish() {
    draggingWav = false;
    if (grip != noGrip) {
        gestures(false);
        grip = noGrip;
        refreshScope(); // with its own time axis again
        repaint();
    }
    if (active >= 0) {
        k.state.getParameter(specs[active].id)->endChangeGesture();
        active = -1;
        repaint();
    }
}
