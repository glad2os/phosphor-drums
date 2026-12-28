#include "Panel.h"
#include <complex>
using namespace juce;

// Shared geometry: 320 columns, levels 0..2 over 84 rows.
Rectangle<int> Panel::viewTab(int i) {
    const int x[] = {152, 187, 252}, w[] = {34, 64, 40};
    return {x[i], 48, w[i], 16};
}
float Panel::spanNow() const { return jmax(60.f, 1.2f * jmax(v[param::ring], v[param::decay])); }
int Panel::timeX(float ms) const { return left + roundToInt((right - left) * ms / span); }
int Panel::freqX(float hz) {
    return left + roundToInt((right - left) * std::log(hz / 50.f) / std::log(400.f));
}
float Panel::freqAt(int x) { return 50.f * std::pow(400.f, float(x - left) / (right - left)); }
int Panel::levelY(float level) { return base - roundToInt(tall * level / 2); }

// Place of the WIRES level grip on its slope, clear of the CRACK grip.
static constexpr float wiresGrip = .2f;
std::vector<Panel::Grip> Panel::grips() const {
    if (view == envView)
        return {{{timeX(v[param::ring]), base}, param::ring, -1, 0},
                {{timeX(v[param::decay]), base - 10}, param::decay, -1, 0},
                {{timeX(v[param::decay] * wiresGrip), levelY(v[param::wires] * (1 - wiresGrip))},
                 -1,
                 param::wires,
                 0},
                {{left, levelY(v[param::crack])}, -1, param::crack, 0}};
    if (view == spectrumView) {
        const float half = std::exp2(v[param::width] / 2);
        const int top = levelY(v[param::wires]);
        auto edge = [&](float hz) {
            return Point<int>(jlimit(left, right, freqX(hz)), (top + base) / 2);
        };
        return {{{freqX(v[param::color]), top}, param::color, param::wires, 0},
                {edge(v[param::color] / half), param::width, -1, -1},
                {edge(v[param::color] * half), param::width, -1, 1}};
    }
    return {};
}
void Panel::gestures(bool begin) {
    const auto g = grips()[(size_t)grip];
    for (int i : {g.px, g.py})
        if (i >= 0) {
            auto *p = k.state.getParameter(specs[i].id);
            begin ? p->beginChangeGesture() : p->endChangeGesture();
        }
}
bool Panel::startGrip(int x, int y) {
    if (!Rectangle<int>(151, 65, 339, 106).contains(x, y))
        return false;
    const auto all = grips();
    int best = 121;
    for (size_t i = 0; i < all.size(); i++) {
        const int d = all[i].at.getDistanceSquaredFrom({x, y});
        if (d < best) {
            best = d;
            grip = (int)i;
        }
    }
    // The whole band is a handle of its centre.
    if (grip < 0 && view == spectrumView && x > all[1].at.x && x < all[2].at.x && y >= all[0].at.y)
        grip = 0;
    if (grip < 0)
        return true;
    grab = all[(size_t)grip].at - Point<int>(x, y);
    gestures(true);
    return true;
}
void Panel::moveGrip(int x, int y) {
    const auto g = grips()[(size_t)grip];
    x += grab.x;
    y += grab.y;
    if (g.edge)
        setActual(param::width, 2 * g.edge * std::log2(freqAt(x) / v[param::color]));
    else if (g.px == param::color)
        setActual(g.px, freqAt(x));
    else if (g.px >= 0)
        setActual(g.px, span * float(x - left) / (right - left));
    if (g.py >= 0)
        setActual(g.py, 2.f * (base - y) / tall / (view == envView && g.py == param::wires ? 1 - wiresGrip : 1));
    timerCallback();
}

void Panel::drawGraph(Graphics &g) {
    g.setColour(ink);
    g.drawRect(151, 47, 339, 124);
    const char *names[] = {"ENV", "SPECTRUM", "WAVE"};
    for (int i = 0; i < viewCount; i++) {
        auto r = viewTab(i);
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), names[i], view == i);
    }
    String info = String(roundToInt(1000. * (double)wave[0].size() / rate)) + "MS  " +
                  String(rate / 1000., 1) + "KHZ  " + displayValue(param::quality, v[param::quality]);
    if (grip >= 0) {
        const auto now = grips()[(size_t)grip];
        info = String();
        for (int i : {now.px, now.py})
            if (i >= 0)
                info << String(specs[i].name).toUpperCase() << " " << displayValue(i, v[i]) << "  ";
    }
    label(g, 300, 50, notice.isNotEmpty() ? notice : info);
    g.setColour(ink);
    g.fillRect(151, 64, 339, 1);
    if (view == spectrumView) {
        for (int hz : {100, 200, 500, 1000, 2000, 5000, 10000})
            for (int y = 76; y < base; y += 8)
                g.fillRect(freqX((float)hz), y, 1, 1);
        drawSpectrum(g);
    } else {
        for (int x = left; x <= right; x += 40)
            for (int y = view == waveView ? 92 : 76; y < base; y += 8)
                g.fillRect(x, y, 1, 1);
        view == envView ? drawEnvelopes(g) : drawWave(g);
    }
    for (auto &h : grips()) {
        const auto p = h.at;
        g.setColour(paper);
        g.fillRect(p.x - 3, p.y - 3, 7, 7);
        g.setColour(ink);
        g.drawRect(p.x - 3, p.y - 3, 7, 7);
        if (grip >= 0 && grips()[(size_t)grip].at == p)
            g.fillRect(p.x - 1, p.y - 1, 3, 3);
    }
}
// The decays are exponential, so on this dB scale they are straight lines that
// reach the axis at -60 dB, exactly at the RING and DECAY times.
void Panel::drawEnvelopes(Graphics &g) {
    g.setColour(ink);
    g.fillRect(left, base, right - left + 1, 1);
    auto slope = [&](float level, float ms, int x) {
        return levelY(level * jmax(0.f, 1 - span * float(x - left) / (right - left) / ms));
    };
    const float burst = slotNames[crackSlot].isEmpty() ? 12.f : 24.f;
    int skin = slope(1, v[param::ring], left), crack = slope(v[param::crack], burst, left);
    for (int x = left; x <= right; x++) {
        // WIRES: dithered area.
        for (int y = slope(v[param::wires], v[param::decay], x); y < base; y++)
            if (((x + y) & 1) == 0 && (y & 1) == 0)
                g.fillRect(x, y, 1, 1);
        // SKIN: solid line.
        const int y = slope(1, v[param::ring], x);
        g.fillRect(x, jmin(skin, y), 1, std::abs(y - skin) + 1);
        skin = y;
        // CRACK: dots down to the end of its burst.
        for (const int to = slope(v[param::crack], burst, x); crack + 4 <= to; crack += 4)
            g.fillRect(x, crack, 2, 2);
    }
    // Drop line of the WIRES end.
    for (int y = base - 6; y < base; y += 2)
        g.fillRect(timeX(v[param::decay]), y, 1, 1);
}
void Panel::drawSpectrum(Graphics &g) {
    g.setColour(ink);
    g.fillRect(left, base, right - left + 1, 1);
    const float half = std::exp2(v[param::width] / 2);
    const float low = v[param::color] / half, high = v[param::color] * half;
    for (int x = left; x <= right; x++) {
        const float f = freqAt(x);
        // Two second-order Butterworth slopes, as in the engine.
        const float h = std::pow(f / low, 4.f), l = std::pow(f / high, 4.f);
        const int top = levelY(v[param::wires] * std::sqrt(h / ((1 + h) * (1 + l))));
        for (int y = top; y < base; y++)
            if (((x + y) & 1) == 0 && (y & 1) == 0)
                g.fillRect(x, y, 1, 1);
        if (top < base)
            g.fillRect(x, top, 1, 1);
    }
    int old = base;
    for (int i = 0; i < (int)peaks.size(); i++) {
        const int y = base - roundToInt(tall * peaks[(size_t)i]);
        if (y < base || old < base)
            g.fillRect(left + i, jmin(old, y), 1, std::abs(y - old) + 1);
        old = y;
    }
}
Rectangle<int> Panel::slotBox(int slot) { return {left + slot * 163, 68, 158, 15}; }
Rectangle<int> Panel::slotCross(int slot) { return slotBox(slot).removeFromRight(15); }
void Panel::drawWave(Graphics &g) {
    const char *titles[] = {"CRACK: ", "WIRES: "}, *own[] = {"SYNTH", "NOISE"};
    for (int i = 0; i < slotCount; i++) {
        const auto r = slotBox(i), c = slotCross(i);
        const bool loaded = slotNames[i].isNotEmpty();
        box(g, r.getX(), r.getY(), r.getWidth(), r.getHeight(), "");
        label(g, r.getX() + 5, r.getY() + 2,
              titles[i] + (loaded ? slotNames[i].substring(0, 15).toUpperCase() : own[i]));
        label(g, c.getX() + 4, c.getY() + 2, loaded ? "X" : "+");
    }
    g.setColour(ink);
    const auto &w = wave[0];
    for (int x = 0; x < 320 && w.size() >= 320; x++) {
        const auto start = w.begin() + (ptrdiff_t)((size_t)x * w.size() / 320);
        const auto end = w.begin() + (ptrdiff_t)((size_t)(x + 1) * w.size() / 320);
        auto mm = std::minmax_element(start, end);
        const int top = 126 - roundToInt(*mm.second * 36), bottom = 126 - roundToInt(*mm.first * 36);
        g.fillRect(x + left, top, 1, bottom - top + 1);
    }
}
// Magnitude spectrum of the skin after its pitch drop, 60 dB over the full height.
void Panel::refreshPeaks() {
    constexpr size_t n = 8192;
    std::vector<std::complex<float>> a(n);
    const auto skip = jmin(body.size() / 4, (size_t)(rate * v[param::fall] / 1000));
    const auto count = jmin(n, body.size() - skip);
    for (size_t i = 0; i < count; i++)
        a[i] = body[skip + i] * (.5f + .5f * std::cos(MathConstants<float>::pi * float(i) / float(count)));
    for (size_t i = 1, j = 0; i < n; i++) {
        size_t bit = n >> 1;
        for (; j & bit; bit >>= 1)
            j ^= bit;
        j ^= bit;
        if (i < j)
            std::swap(a[i], a[j]);
    }
    for (size_t len = 2; len <= n; len <<= 1) {
        const auto step = std::polar(1.f, -MathConstants<float>::twoPi / float(len));
        for (size_t i = 0; i < n; i += len) {
            std::complex<float> w = 1;
            for (size_t j = 0; j < len / 2; j++, w *= step) {
                const auto u = a[i + j], t = a[i + j + len / 2] * w;
                a[i + j] = u + t;
                a[i + j + len / 2] = u - t;
            }
        }
    }
    float top = 1e-9f;
    for (size_t x = 0; x < peaks.size(); x++) {
        auto bin = [&](float column) {
            const float hz = 50.f * std::pow(400.f, column / 320);
            return jlimit(size_t(1), n / 2 - 1, (size_t)std::lround(hz * float(n) / float(rate)));
        };
        float level = 0;
        for (size_t i = bin((float)x); i <= bin(float(x) + 1); i++)
            level = jmax(level, std::abs(a[i]));
        peaks[x] = level;
        top = jmax(top, level);
    }
    for (auto &p : peaks)
        p = jlimit(0.f, 1.f, 1 + std::log10(jmax(1e-9f, p / top)) / 3);
}
