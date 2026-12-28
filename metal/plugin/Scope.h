#pragma once
#include "Metal.h"
#include <future>
#include <optional>
/// One hit at full velocity with the fixed seed and without the delay of the
/// engine. Empty after an error or a stop.
using Audio = std::array<std::vector<float>, 2>;
Audio renderHit(Engine *engine, const Values &v, const std::atomic<bool> &stop);

/// Everything that the graph shows about one hit.
struct Picture {
    static constexpr int columns = 320, rows = 84;
    /// Time axis: logarithmic behind the first `bend` ms, to show the attack of
    /// a sound that lasts for seconds. Frequency axis: 100 Hz .. 20 kHz.
    static constexpr float bend = 20, bottom = 100, top = 20000;
    static float timeAt(float column, float span) {
        return bend * std::expm1(column / columns * std::log1p(span / bend));
    }
    static float columnAt(float ms, float span) {
        return columns * std::log1p(ms / bend) / std::log1p(span / bend);
    }
    static float freqAt(float row) { return bottom * std::pow(top / bottom, row / rows); }
    static float rowAt(float hz) { return rows * std::log(hz / bottom) / std::log(top / bottom); }

    bool failed = false;
    /// Length of the sound and of the time axis in ms.
    float length = 0, span = 0;
    /// Lowest and highest sample of every column, linear time up to `length`.
    std::array<juce::Range<float>, columns> wave;
    /// Level 0..1 of every cell, rows from low to high frequencies.
    std::array<std::array<float, rows>, columns> level{};
};

/// Computes pictures on a worker thread and drops outdated ones.
struct Scope {
    struct Request {
        Values v{};
        int rate = 0;
        /// Fixed time axis in ms during a drag, 0 takes the length of the sound.
        float span = 0;
        Recording wav;
        bool operator==(const Request &o) const {
            return v == o.v && rate == o.rate && span == o.span && wav == o.wav;
        }
    };
    using Result = std::shared_ptr<const Picture>;
    /// The engine of the last picture. Preparing a WAV takes longer than a hit.
    struct Cache {
        Handle engine{nullptr, pm_free};
        int rate = 0;
        Recording wav;
        Engine *get(const Request &r);
    };
    /// An outdated picture may finish in this time, so that a drag stays alive.
    static constexpr juce::uint32 patience = 200;
    Result picture;
    ~Scope() {
        if (cancel)
            *cancel = true;
    }
    static Result compute(const Request &r, const std::atomic<bool> &stop, Cache &cache);
    void ask(const Request &r);
    /// True when a new picture has arrived.
    bool poll();
    bool busy() const { return pending.valid(); }

  private:
    void start(const Request &r);
    void dropStale();
    Request running;
    std::optional<Request> wanted;
    std::future<Result> pending;
    /// Only the one running job uses it.
    std::shared_ptr<Cache> cache = std::make_shared<Cache>();
    std::shared_ptr<std::atomic<bool>> cancel;
    juce::uint32 started = 0;
};
