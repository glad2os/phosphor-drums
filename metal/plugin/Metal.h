#pragma once
#include "StateReader.h"
#include <juce_audio_formats/juce_audio_formats.h>
#include <juce_audio_processors/juce_audio_processors.h>
struct Hit;
extern "C" {
struct Engine;
Engine *pm_new(uint32_t rate, const void *wav, size_t bytes); // no WAV: null, 0
void pm_free(Engine *);
void pm_reset(Engine *);
void pm_transfer(Engine *next, const Engine *old);
size_t pm_hit(Engine *, const Hit *, float velocity, uint32_t articulation);
void pm_control(Engine *, const Hit *, float cc4);
void pm_render(Engine *, float *left, float *right, size_t frames);
uint32_t pm_latency(const Engine *, const Hit *);
}
using Handle = std::unique_ptr<Engine, decltype(&pm_free)>;
/// Contents of the file for the WAV model. Threads share it and never change it.
using Recording = std::shared_ptr<const juce::MemoryBlock>;
inline Handle makeEngine(int rate, const Recording &wav) {
    return Handle(pm_new((uint32_t)rate, wav ? wav->getData() : nullptr, wav ? wav->getSize() : 0), pm_free);
}
enum Articulation : uint32_t { knobHit, closedHit, openHit, pedalHit, bellHit };
/// General MIDI numbers. Every other note takes its openness from the pedal control.
inline uint32_t articulationOf(int note) {
    switch (note) {
    case 42:
        return closedHit;
    case 44:
        return pedalHit;
    case 46:
        return openHit;
    case 53:
        return bellHit;
    default:
        return knobHit;
    }
}

struct Spec {
    const char *id, *name, *unit;
    float min, max, step, start;
};
// Host IDs, UI indices and both sides of the Rust ABI share one field list.
namespace param {
enum Index {
#define PM_PARAM(field, ...) field,
#include "Parameters.def"
#undef PM_PARAM
    count
};
} // namespace param
inline constexpr int paramCount = param::count;
// Three pages of eight dials and one of five. The model has its own buttons.
inline constexpr int dialCount = 29, pageCount = 4;
static_assert(param::model == dialCount && paramCount == dialCount + 1);
inline constexpr Spec specs[] = {
#define PM_PARAM(field, ...) {#field, __VA_ARGS__},
#include "Parameters.def"
#undef PM_PARAM
};
using Values = std::array<float, paramCount>;
struct Hit {
#define PM_PARAM(field, ...) float field;
#include "Parameters.def"
#undef PM_PARAM
};
static_assert(sizeof(Hit) == sizeof(float) * paramCount);
inline Hit makeHit(const Values &v) {
    return {
#define PM_PARAM(field, ...) v[param::field],
#include "Parameters.def"
#undef PM_PARAM
    };
}
struct Patch {
    const char *name;
    Values v;
};
inline constexpr Patch presets[] = {
    {"START",
     {
#define PM_PARAM(field, name, unit, min, max, step, start) start,
#include "Parameters.def"
#undef PM_PARAM
     }},
    // Same order as Parameters.def, a line per page. The model comes last.
    {"CELLAR",
     {.15, -2, .7, .7, .1, .1, .5, 0,
      0, 620, .25, 0, 30, .6, .6, .2,
      9, 0, 4200, 20000, 0, .35, 1, -13,
      0, 1370, 0, 60, 0, 1}},
    {"PLATTER",
     {.6, 1, .6, .8, .04, .2, 1.2, .15,
      1, 3600, .45, .3, 35, .7, .6, .2,
      3, 0, 600, 20000, .08, .45, 1, -8.5,
      0, 1370, 0, 60, 0, 2}},
    {"SURGE",
     {.85, 0, 1, 1, .12, .1, .5, 0,
      1, 5200, .35, .9, 60, .7, .6, .2,
      4, 0, 280, 20000, .1, .6, 1, -11,
      0, 1370, 0, 60, 0, 2}},
    {"FILAMENT",
     {.05, 3, 1, 1, .08, .3, .4, 0,
      0, 700, .3, 0, 30, .7, .6, .2,
      5, 0, 3600, 20000, 0, .3, 1, -8,
      .7, 1370, 0, 50, 0, 0}},
    {"SPLINTER",
     {.5, 3, .35, 1, .1, .2, .5, 0,
      1, 1500, .2, .7, 14, .7, .6, .2,
      11, 0, 700, 20000, 0, .5, 1, -10,
      0, 1370, 0, 60, 0, 2}}};
inline constexpr int factoryCount = (int)std::size(presets);

inline constexpr const char *modelNames[] = {"808", "CROSS", "PLATE", "WAV"};
enum Model { model808, modelCross, modelPlate, modelWav, modelCount };
// The buttons HAT, RIDE and CRASH set these controls.
inline constexpr const char *kitNames[] = {"HAT", "RIDE", "CRASH"};
inline constexpr int kitCount = 3;
struct KitValue {
    int index;
    float v[kitCount];
};
inline constexpr KitValue kits[] = {
#define PM_KIT(field, ...) {param::field, {__VA_ARGS__}},
#include "Kits.def"
#undef PM_KIT
};

/// Sets of parameters, one bit each.
using Mask = juce::int64;
constexpr Mask bit(int i) { return Mask(1) << i; }
static_assert(paramCount < 63);

inline juce::String displayValue(int i, float v) {
    if (i == param::model)
        return modelNames[juce::jlimit(0, modelCount - 1, juce::roundToInt(v))];
    if (i == param::quality)
        return juce::String(1 << juce::jlimit(0, 2, juce::roundToInt(v))) + "X";
    if (i == param::highcut && v >= specs[i].max)
        return "OFF";
    if (std::abs(v) < specs[i].step * .5f)
        v = 0; // never "-0.00"
    return juce::String(v, specs[i].step < .1f ? 2 : specs[i].step < 1 ? 1 : 0) + specs[i].unit;
}
inline bool isLogarithmic(int i) {
    return i == param::decay || i == param::swell || i == param::lowcut || i == param::highcut ||
           i == param::ringhz || i == param::ringfall;
}
inline juce::NormalisableRange<float> makeRange(int i) {
    const auto s = specs[i];
    if (!isLogarithmic(i))
        return {s.min, s.max, s.step};
    return {s.min, s.max, [](float a, float b, float x) { return a * std::pow(b / a, x); },
            [](float a, float b, float x) { return std::log(x / a) / std::log(b / a); },
            [step = s.step](float a, float b, float x) {
                return juce::jlimit(a, b, a + step * std::round((x - a) / step));
            }};
}

struct Metal final : juce::AudioProcessor {
    static juce::AudioProcessorValueTreeState::ParameterLayout layout() {
        juce::AudioProcessorValueTreeState::ParameterLayout l;
        for (int i = 0; i < paramCount; i++) {
            auto attr = juce::AudioParameterFloatAttributes().withStringFromValueFunction(
                [i](float x, int) { return displayValue(i, x); });
            l.add(std::make_unique<juce::AudioParameterFloat>(juce::ParameterID{specs[i].id, 1},
                                                              specs[i].name, makeRange(i), specs[i].start,
                                                              attr));
        }
        return l;
    }
    static constexpr const char *stateType = "PhosphorMetal";
    static constexpr juce::int64 maxWav = 16 * 1024 * 1024;
    static constexpr int formatVersion = 1;
    /// Closed to Randomize at first, so that a hat does not turn into a crash.
    static constexpr Mask defaultLocks = bit(param::output) | bit(param::quality) | bit(param::model) |
                                         bit(param::pedal) | bit(param::size);
    /// Without these three a HAT, RIDE or CRASH button would mean nothing: it
    /// sets them even when they are locked.
    static constexpr Mask kitCore = bit(param::model) | bit(param::pedal) | bit(param::size);

    juce::AudioProcessorValueTreeState state{*this, nullptr, stateType, layout()};
    std::array<std::atomic<float> *, paramCount> params;
    std::atomic<int> program{0}, hits{0}, failures{0}, revision{0}, rate{48000};
    std::atomic<bool> preview{false}, custom{false};
    std::atomic<Mask> locks{defaultLocks};
    std::atomic<int> zoom{100};
    // Guards the engine swap, the recording and the preset name, file and reference below.
    juce::CriticalSection patchLock;
    Handle engine{nullptr, pm_free};
    Recording wav;
    juce::String wavName;
    /// Foot controller, 0..127. Only the audio thread uses it.
    float foot = 0;
    juce::String patchName;
    juce::File patchFile;
    Values reference{};

    Metal()
        : juce::AudioProcessor(BusesProperties().withOutput("Out", juce::AudioChannelSet::stereo(), true)) {
        for (int i = 0; i < paramCount; i++)
            params[i] = state.getRawParameterValue(specs[i].id);
    }
    Values values() const {
        Values v;
        for (int i = 0; i < paramCount; i++)
            v[i] = params[i]->load();
        return v;
    }
    void prepareToPlay(double sr, int) override {
        const juce::ScopedLock l(patchLock);
        const int requested = juce::jlimit(32000, 384000, juce::roundToInt(sr));
        // A short WAV may fit one rate and not another. Keep it for the next change.
        auto next = makePlayable(requested, wav);
        const auto settings = makeHit(values());
        if (next)
            setLatencySamples((int)pm_latency(next.get(), &settings));
        install(std::move(next), requested);
    }
    /// An unfit WAV silences only the WAV model.
    static Handle makePlayable(int sr, const Recording &file) {
        auto next = makeEngine(sr, file);
        return next || !file ? std::move(next) : makeEngine(sr, {});
    }
    /// Load a WAV; an empty File removes it. On an error nothing changes.
    bool setWav(const juce::File &file);
    /// Swap the engine. The old one is freed outside the audio lock.
    void install(Handle next, int sr) {
        {
            const juce::ScopedLock guard(getCallbackLock());
            if (next && engine)
                pm_transfer(next.get(), engine.get());
            engine.swap(next);
        }
        rate = sr;
        revision++;
    }
    void releaseResources() override { reset(); }
    /// Fade out and lift the foot off the pedal.
    void stop() {
        if (engine)
            pm_reset(engine.get());
        foot = 0;
    }
    void reset() override {
        const juce::ScopedLock guard(getCallbackLock());
        stop();
        preview = false;
    }
    bool isBusesLayoutSupported(const BusesLayout &l) const override {
        return l.getMainInputChannelSet().isDisabled() &&
               (l.getMainOutputChannelSet() == juce::AudioChannelSet::stereo() ||
                l.getMainOutputChannelSet() == juce::AudioChannelSet::mono());
    }
    void render(juce::AudioBuffer<float> &buffer, int from, int to) {
        if (buffer.getNumChannels() > 1) {
            pm_render(engine.get(), buffer.getWritePointer(0, from), buffer.getWritePointer(1, from),
                      size_t(to - from));
            return;
        }
        // Mono output: average the channels in small pieces on the stack.
        float side[256];
        while (from < to) {
            const int n = juce::jmin(256, to - from);
            auto *out = buffer.getWritePointer(0, from);
            pm_render(engine.get(), out, side, (size_t)n);
            for (int i = 0; i < n; i++)
                out[i] = .5f * (out[i] + side[i]);
            from += n;
        }
    }
    void processBlock(juce::AudioBuffer<float> &buffer, juce::MidiBuffer &midi) override {
        juce::ScopedNoDenormals noDenormals;
        buffer.clear();
        const int n = buffer.getNumSamples();
        if (!engine || !n || buffer.getNumChannels() == 0) {
            midi.clear();
            return;
        }
        const auto settings = makeHit(values());
        int cursor = 0;
        auto advance = [&](int end) {
            end = juce::jlimit(cursor, n, end);
            if (end > cursor)
                render(buffer, cursor, end);
            cursor = end;
        };
        auto press = [&](float position) {
            foot = position;
            pm_control(engine.get(), &settings, foot);
        };
        auto hit = [&](float velocity, uint32_t articulation) {
            if (pm_hit(engine.get(), &settings, velocity, articulation))
                hits++;
            else
                failures++;
        };
        press(foot);
        if (preview.exchange(false))
            hit(1, knobHit);
        for (auto ev : midi) {
            if (ev.numBytes != 3)
                continue;
            const int kind = ev.data[0] & 240, number = ev.data[1], value = ev.data[2];
            if (kind == 144 && value) {
                advance(ev.samplePosition);
                hit((float)value / 127.f, articulationOf(number));
            }
            if (kind != 176)
                continue;
            if (number == 4 || number == 121) { // foot controller, reset all controllers
                advance(ev.samplePosition);
                press(number == 4 ? (float)value : 0.f);
            }
            if (number == 120 || number == 123) {
                advance(ev.samplePosition);
                stop();
            }
        }
        advance(n);
        midi.clear();
    }

    void changed();
    /// `replaced` reports that a loaded WAV was changed or removed.
    bool restore(const juce::ValueTree &t, bool *replaced = nullptr);
    juce::ValueTree snapshot();
    bool savePatch(const juce::File &file);
    bool openPatch(const juce::File &file, bool *replaced = nullptr);
    void getStateInformation(juce::MemoryBlock &dest) override;
    void setStateInformation(const void *ptr, int bytes) override;

    const juce::String getName() const override { return "Phosphor Metal"; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    /// A voice stops 12 s after its last hit.
    double getTailLengthSeconds() const override { return 12; }
    bool hasEditor() const override { return true; }
    juce::AudioProcessorEditor *createEditor() override;
    int getNumPrograms() override { return factoryCount; }
    int getCurrentProgram() override { return program; }
    void setCurrentProgram(int i) override;
    const juce::String getProgramName(int i) override {
        return juce::isPositiveAndBelow(i, factoryCount) ? presets[i].name : "";
    }
    void changeProgramName(int, const juce::String &) override {}
};
