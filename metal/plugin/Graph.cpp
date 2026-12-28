#include "Panel.h"
using namespace juce;

Rectangle<int> Panel::viewTab(int i) {
    const int x[] = {152, 193}, w[] = {40, 54};
    return {x[i], 48, w[i], 16};
}
/// Peak of the bloom: time of the swell and amount.
Point<int> Panel::bloomAt() const {
    const int x = left + roundToInt(Picture::columnAt(v[param::swell], span));
    return {jmin(right, x), base - roundToInt((tall - 4) * v[param::bloom])};
}
/// Lower border of the sound.
int Panel::cutAt() const { return jmin(base, base - roundToInt(Picture::rowAt(v[param::lowcut]))); }
std::vector<int> Panel::gripParams(int grip) {
    switch (grip) {
    case bloomGrip:
        return {param::swell, param::bloom};
    case cutGrip:
        return {param::lowcut};
    case decayGrip:
        return {param::decay};
    case pedalGrip:
        return {param::pedal};
    default:
        return {};
    }
}
void Panel::gestures(bool begin) {
    for (int i : gripParams(grip)) {
        auto *p = k.state.getParameter(specs[i].id);
        begin ? p->beginChangeGesture() : p->endChangeGesture();
    }
}
bool Panel::startGrip(int x, int y) {
    const Point<int> at{x, y};
    if (pedalStrip.contains(at))
        grip = pedalGrip;
    else if (!Rectangle<int>(151, 65, 339, 92).contains(at))
        return false;
    else if (view != spectroView)
        return true;
    else if (bloomAt().getDistanceSquaredFrom(at) < 82) {
        grip = bloomGrip;
        grab = bloomAt() - at;
    } else if (std::abs(cutAt() - y) < 5) {
        grip = cutGrip;
        grab = {0, cutAt() - y};
    } else {
        grip = decayGrip;
        grab = at;
        from = k.state.getParameter("decay")->getValue();
    }
    gestures(true);
    if (grip == pedalGrip)
        moveGrip(x, y);
    return true;
}
void Panel::moveGrip(int x, int y) {
    switch (grip) {
    case bloomGrip:
        setActual(param::swell, Picture::timeAt((float)jmax(0, x + grab.x - left), span));
        setActual(param::bloom, float(base - y - grab.y) / (tall - 4));
        break;
    case cutGrip:
        setActual(param::lowcut, Picture::freqAt(float(base - y - grab.y)));
        break;
    case decayGrip: // the width of the graph is the whole range
        k.state.getParameter("decay")->setValueNotifyingHost(
            jlimit(0.f, 1.f, from + float(x - grab.x) / Picture::columns));
        break;
    case pedalGrip:
        setActual(param::pedal, float(x - pedalLeft) / pedalWidth);
        break;
    }
    timerCallback();
}

void Panel::drawGraph(Graphics &g) {
    g.setColour(ink);
    g.drawRect(151, 47, 339, 109);
    const char *names[] = {"WAVE", "SPECTRO"};
    for (int i = 0; i < viewCount; i++) {
        auto r = viewTab(i);
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), names[i], view == i);
    }
    String info;
    if (grip != noGrip)
        for (int i : gripParams(grip))
            info << String(specs[i].name).toUpperCase() << " " << displayValue(i, v[i]) << "  ";
    else {
        info << (scope.picture ? String(roundToInt(scope.picture->length)) + "MS  " : String())
             << String(rate / 1000., 1) << "KHZ  " << displayValue(param::quality, v[param::quality]);
        if (scope.busy())
            info << "  ...";
    }
    label(g, 256, 50, notice.isNotEmpty() ? notice : info);
    g.setColour(ink);
    g.fillRect(151, 64, 339, 1);
    view == spectroView ? drawSpectro(g) : drawWave(g);
}
/// Ordered dithering: a cell is lit when its level passes a 4 x 4 threshold.
void Panel::drawSpectrogram() {
    static constexpr int order[4][4] = {{0, 8, 2, 10}, {12, 4, 14, 6}, {3, 11, 1, 9}, {15, 7, 13, 5}};
    spectrogram = Image(Image::ARGB, Picture::columns, Picture::rows, true);
    Image::BitmapData pixels(spectrogram, Image::BitmapData::writeOnly);
    for (int x = 0; x < Picture::columns; x++)
        for (int y = 0; y < Picture::rows; y++)
            if (scope.picture->level[(size_t)x][(size_t)y] * 16 > (float)order[y & 3][x & 3] + 1)
                pixels.setPixelColour(x, Picture::rows - 1 - y, ink);
}
void Panel::drawSpectro(Graphics &g) {
    g.drawImageAt(spectrogram, left, base - tall);
    g.setColour(ink);
    g.fillRect(left, base, Picture::columns, 1);
    // Ticks of 1, 10, 100 and 1000 ms under the axis, 1 and 10 kHz beside it.
    for (float ms : {1.f, 10.f, 100.f, 1000.f})
        if (ms < span)
            g.fillRect(left + roundToInt(Picture::columnAt(ms, span)), base + 1, 1, 3);
    for (float hz : {1000.f, 10000.f})
        g.fillRect(left - 5, base - roundToInt(Picture::rowAt(hz)), 4, 1);
    // The low cut: a dashed line with a paper edge, readable over the picture.
    const int cut = cutAt();
    if (cut < base) {
        g.setColour(paper);
        g.fillRect(left, cut - 1, Picture::columns, 3);
        g.setColour(ink);
        for (int x = left; x < right; x += 8)
            g.fillRect(x, cut, 5, 1);
    }
    const auto p = bloomAt();
    g.setColour(paper);
    g.fillRect(p.x - 4, p.y - 4, 9, 9);
    g.setColour(ink);
    g.drawRect(p.x - 3, p.y - 3, 7, 7);
    if (grip == bloomGrip)
        g.fillRect(p.x - 1, p.y - 1, 3, 3);
}
void Panel::drawWave(Graphics &g) {
    constexpr int middle = base - tall / 2;
    g.setColour(ink);
    for (int x = left; x <= right; x += 40)
        for (int y = base - tall + 4; y < base; y += 8)
            g.fillRect(x, y, 1, 1);
    for (int x = 0; scope.picture && x < Picture::columns; x++) {
        const auto range = scope.picture->wave[(size_t)x];
        const int top = middle - roundToInt(range.getEnd() * (tall / 2)),
                  bottom = middle - roundToInt(range.getStart() * (tall / 2));
        g.fillRect(left + x, top, 1, bottom - top + 1);
    }
    drawWavBox(g);
}
void Panel::drawWavBox(Graphics &g) {
    const auto r = wavBox, c = wavCross();
    const bool loaded = hasWav;
    g.setColour(paper);
    g.fillRect(r);
    g.setColour(ink);
    g.drawRect(r);
    label(g, r.getX() + 5, r.getY() + 2,
          "WAV: " + (loaded ? wavName.substring(0, 22).toUpperCase() : String("LOAD A FILE")));
    if (loaded)
        label(g, c.getX() + 5, c.getY() + 2, "X");
}
void Panel::drawPedal(Graphics &g) {
    const auto r = pedalStrip;
    const int y = r.getY(), h = r.getHeight(), text = y + (h - 11) / 2;
    label(g, r.getX(), text, "PEDAL");
    if (k.locks & bit(param::pedal))
        padlock(g, 43, y + 5, true);
    g.setColour(ink);
    g.drawRect(pedalLeft, y, pedalWidth, h);
    const int open = roundToInt(v[param::pedal] * (pedalWidth - 6));
    for (int x = pedalLeft + 2; x < pedalLeft + open; x++)
        for (int j = y + 2; j < y + h - 2; j++)
            if (((x + j) & 1) == 0 && (j & 1) == 0)
                g.fillRect(x, j, 1, 1);
    // Both ends keep their names, also over the filled part.
    const int openText = pedalLeft + pedalWidth - 34;
    g.setColour(paper);
    g.fillRect(pedalLeft + 8, y + 2, 42, h - 4);
    g.fillRect(openText - 3, y + 2, 30, h - 4);
    label(g, pedalLeft + 11, text, "CLOSED");
    label(g, openText, text, "OPEN");
    g.setColour(ink);
    g.fillRect(pedalLeft + open, y - 1, 6, h + 2);
    centered(g, 464, text, displayValue(param::pedal, v[param::pedal]));
}
