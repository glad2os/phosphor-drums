#include "Scope.h"
#include <complex>
using namespace juce;

Engine *Scope::Cache::get(const Request &r) {
    if (engine && rate == r.rate && wav == r.wav) {
        // Fade out a cancelled hit, then start like a new engine.
        std::array<float, 1024> l, right;
        pm_reset(engine.get());
        pm_render(engine.get(), l.data(), right.data(), l.size());
        pm_reset(engine.get());
        return engine.get();
    }
    engine = makeEngine(r.rate, r.wav);
    rate = r.rate;
    wav = r.wav;
    return engine.get();
}
Audio renderHit(Engine *engine, const Values &v, const std::atomic<bool> &stop) {
    if (!engine)
        return {};
    const auto settings = makeHit(v);
    const size_t length = pm_hit(engine, &settings, 1, knobHit);
    Audio out;
    for (auto &channel : out)
        channel.resize(length);
    for (size_t at = 0; at < length;) {
        if (stop)
            return {};
        const auto n = jmin(length - at, size_t(4096));
        pm_render(engine, out[0].data() + at, out[1].data() + at, n);
        at += n;
    }
    const auto delay = jmin(length, (size_t)pm_latency(engine, &settings));
    for (auto &channel : out)
        channel.erase(channel.begin(), channel.begin() + (ptrdiff_t)delay);
    return out;
}

/// Radix-2 transform with fixed tables.
struct Fourier {
    using Complex = std::complex<float>;
    size_t n;
    std::vector<Complex> a, turn;
    std::vector<float> window;
    std::vector<size_t> order;
    explicit Fourier(size_t size) : n(size), a(size), turn(size / 2), window(size), order(size) {
        for (size_t i = 0, j = 0; i < n; i++) {
            order[i] = j;
            size_t bit = n >> 1;
            for (; j & bit; bit >>= 1)
                j ^= bit;
            j ^= bit;
            const float angle = MathConstants<float>::twoPi * (float)i / (float)n;
            window[i] = .5f - .5f * std::cos(angle);
            if (i < n / 2)
                turn[i] = std::polar(1.f, -angle);
        }
    }
    /// Spectrum of the samples around `centre`, silence outside of the sound.
    void run(const Audio &x, ptrdiff_t centre) {
        const auto first = centre - (ptrdiff_t)n / 2, size = (ptrdiff_t)x[0].size();
        for (size_t i = 0; i < n; i++) {
            const auto at = first + (ptrdiff_t)i;
            const bool inside = at >= 0 && at < size;
            // Both channels in one transform: left is real, right is imaginary.
            a[order[i]] = inside ? window[i] * Complex(x[0][(size_t)at], x[1][(size_t)at]) : Complex();
        }
        for (size_t half = 1; half < n; half *= 2)
            for (size_t i = 0; i < n; i += 2 * half)
                for (size_t j = 0; j < half; j++) {
                    const auto w = turn[j * (n / (2 * half))], t = a[i + j + half];
                    // The operator of std::complex also checks for infinities.
                    const Complex odd(t.real() * w.real() - t.imag() * w.imag(),
                                      t.real() * w.imag() + t.imag() * w.real());
                    a[i + j + half] = a[i + j] - odd;
                    a[i + j] += odd;
                }
    }
    /// Power of both channels in one bin.
    float power(size_t bin) const { return std::norm(a[bin]) + std::norm(a[(n - bin) % n]); }
};

Scope::Result Scope::compute(const Request &r, const std::atomic<bool> &stop, Cache &cache) {
    auto out = std::make_shared<Picture>();
    const auto audio = renderHit(cache.get(r), r.v, stop);
    if (stop)
        return {};
    const auto size = audio[0].size();
    out->failed = size == 0;
    out->length = 1000.f * (float)size / (float)r.rate;
    out->span = r.span > 0 ? r.span : jmax(10.f, out->length);
    constexpr auto columns = (size_t)Picture::columns, rows = (size_t)Picture::rows;
    for (size_t x = 0; x < columns && size >= columns; x++) {
        const auto from = audio[0].begin() + (ptrdiff_t)(x * size / columns);
        const auto to = audio[0].begin() + (ptrdiff_t)((x + 1) * size / columns);
        const auto ends = std::minmax_element(from, to);
        out->wave[x] = {*ends.first, *ends.second};
    }
    // About 20 ms at every sample rate.
    size_t n = 1024;
    while ((float)n < .016f * (float)r.rate)
        n *= 2;
    Fourier fourier(n);
    std::array<float, rows + 1> edge;
    for (size_t y = 0; y <= rows; y++)
        edge[y] = Picture::freqAt((float)y) * (float)n / (float)r.rate;
    float loudest = 1e-12f;
    for (size_t x = 0; x < columns; x++) {
        if (stop)
            return {};
        const auto ms = Picture::timeAt((float)x + .5f, out->span);
        if (ms > out->length)
            break;
        fourier.run(audio, (ptrdiff_t)(ms * .001f * (float)r.rate));
        for (size_t y = 0; y < rows; y++) {
            // The loudest bin of the row, or a value between two bins.
            const float middle = .5f * (edge[y] + edge[y + 1]);
            const auto low = jmin((size_t)middle, n / 2 - 1);
            const float part = middle - (float)low;
            float power = low + 1 >= n / 2 ? 0
                                           : fourier.power(low) * (1 - part) + fourier.power(low + 1) * part;
            for (auto i = (size_t)std::ceil(edge[y]); (float)i < edge[y + 1] && i < n / 2; i++)
                power = jmax(power, fourier.power(i));
            out->level[x][y] = power;
            loudest = jmax(loudest, power);
        }
    }
    // 60 dB below the loudest cell is dark.
    for (auto &column : out->level)
        for (auto &v : column)
            v = jlimit(0.f, 1.f, 1 + 10 * std::log10(jmax(1e-20f, v / loudest)) / 60);
    return out;
}
void Scope::start(const Request &r) {
    // The module owns the workers, as in Library.
    static ThreadPool workers(2);
    cancel = std::make_shared<std::atomic<bool>>(false);
    running = r;
    started = Time::getMillisecondCounter();
    auto job = std::make_shared<std::packaged_task<Result()>>([r, stop = cancel, cache = cache] { return compute(r, *stop, *cache); });
    pending = job->get_future();
    workers.addJob([job] { (*job)(); });
}
void Scope::dropStale() {
    if (wanted && (wanted->rate != running.rate || Time::getMillisecondCounter() - started > patience))
        *cancel = true;
}
void Scope::ask(const Request &r) {
    if (!pending.valid()) {
        start(r);
        return;
    }
    wanted = r;
    if (r == running && !*cancel)
        wanted.reset();
    dropStale();
}
bool Scope::poll() {
    if (!pending.valid())
        return false;
    if (pending.wait_for(std::chrono::seconds(0)) != std::future_status::ready) {
        dropStale();
        return false;
    }
    auto found = pending.get();
    if (wanted) {
        const auto next = *wanted;
        wanted.reset();
        start(next);
    }
    if (!found)
        return false;
    picture = std::move(found);
    return true;
}
