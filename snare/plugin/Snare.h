#pragma once
#include "StateReader.h"
#include <juce_audio_formats/juce_audio_formats.h>
#include <juce_audio_processors/juce_audio_processors.h>
struct Hit;
extern "C" {
struct Engine;
Engine *ps_new(uint32_t rate, const void *crack, size_t crackSize, const void *wires, size_t wiresSize);
void ps_free(Engine *);
void ps_reset(Engine *);
void ps_transfer(Engine *next, const Engine *old);
size_t ps_hit(Engine *, const Hit *, float velocity);
void ps_render(Engine *, float *left, float *right, size_t frames);
void ps_solo(Engine *, uint32_t mask);
}
using Handle = std::unique_ptr<Engine, decltype(&ps_free)>;
struct Spec {
    const char *id, *name, *unit;
    float min, max, step, start;
};
// Host IDs, UI indices and both sides of the Rust ABI share one field list.
namespace param {
enum Index {
#define PS_PARAM(field, ...) field,
#include "Parameters.def"
#undef PS_PARAM
    count
};
} // namespace param
inline constexpr int paramCount = param::count;
// Three pages of eight dials. The model has its own buttons.
inline constexpr int dialCount = 24;
static_assert(param::model == dialCount && paramCount == dialCount + 1);
inline constexpr Spec specs[] = {
#define PS_PARAM(field, ...) {#field, __VA_ARGS__},
#include "Parameters.def"
#undef PS_PARAM
};
using Values = std::array<float, paramCount>;
struct Hit {
#define PS_PARAM(field, ...) float field;
#include "Parameters.def"
#undef PS_PARAM
};
static_assert(sizeof(Hit) == sizeof(float) * paramCount);
inline Hit makeHit(const Values &v) {
    return {
#define PS_PARAM(field, ...) v[param::field],
#include "Parameters.def"
#undef PS_PARAM
    };
}
struct Patch {
    const char *name;
    Values v;
};
inline constexpr Patch presets[] = {
    {"START",
     {
#define PS_PARAM(field, name, unit, min, max, step, start) start,
#include "Parameters.def"
#undef PS_PARAM
     }},
    // Same order as Parameters.def, a line per page. The model comes last.
    {"PARLOUR", {196,  5,   22, 120, .45, .45, .3,  .5,
                 .85,  .3,  .45, 165, 2600, 2.8, .25, .3,
                 5,    .05, 3,  .12, 0,   .15, 1, -2, 0}},
    {"SQUELCH", {178,  2,   14, 105, .35, .62, .25, .75,
                 .95,  .1,  .3, 145, 4300, 2.4, .4,  .15,
                 9,    .12, 6,  0,   0,   .1,  1, -5.5, 2}},
    {"GIRDER", {164,  9,   30, 175, .3,  .55, .5,  .8,
                1.05, .35, .35, 260, 2900, 3.6, .3,  .4,
                13,   .1,  9,  .45, 170, .15, 1, -10.5, 0}},
    {"MEMBRANE", {204, 3,   18, 210, .35, .4,  .45, .7,
                  .75, .75, .5, 180, 3400, 4,   .35, .35,
                  3,   0,   2,  .18, 0,   .3,  1, -1, 1}},
    {"TIN", {262,  6,   16, 130, .25, .7,  .4,  .55,
             .6,   .2,  .6, 110, 5200, 2,   .45, .25,
             8,    -.1, 5,  .1,  0,   .15, 1, -4, 3}}};
inline constexpr int factoryCount = (int)std::size(presets);
inline constexpr const char *modelNames[] = {"909", "SKIN", "808", "FM"};

// Layers in the order of the ps_solo bits.
enum Layer { crackLayer, skinLayer, wiresLayer, layerCount };
inline constexpr const char *layerNames[layerCount] = {"CRACK", "SKIN", "WIRES"};
inline constexpr int layerParams[layerCount] = {
    1 << param::crack,
    (1 << param::tune) | (1 << param::drop) | (1 << param::fall) | (1 << param::ring) | (1 << param::damp) |
        (1 << param::tone) | (1 << param::strike),
    (1 << param::wires) | (1 << param::rattle) | (1 << param::tight) | (1 << param::decay) |
        (1 << param::color) | (1 << param::width) | (1 << param::air) | (1 << param::spread) |
        (1 << param::grit)};

inline juce::String displayValue(int i, float v) {
    if (i == param::model)
        return modelNames[juce::jlimit(0, 3, juce::roundToInt(v))];
    if (i == param::quality)
        return juce::String(1 << juce::jlimit(0, 2, juce::roundToInt(v))) + "X";
    if (i == param::gate && v == 0)
        return "OFF";
    if (std::abs(v) < specs[i].step * .5f)
        v = 0; // never "-0.00"
    return juce::String(v, specs[i].step < .1f ? 2 : specs[i].step < 1 ? 1 : 0) + specs[i].unit;
}
inline juce::NormalisableRange<float> makeRange(int i) {
    const auto s = specs[i];
    if (i == param::gate) {
        // Zero means OFF, so a skew stands in for a logarithmic range.
        juce::NormalisableRange<float> range(s.min, s.max, s.step);
        range.setSkewForCentre(150);
        return range;
    }
    if (i != param::tune && i != param::fall && i != param::ring && i != param::decay && i != param::color)
        return {s.min, s.max, s.step};
    return {s.min, s.max, [](float a, float b, float x) { return a * std::pow(b / a, x); },
            [](float a, float b, float x) { return std::log(x / a) / std::log(b / a); },
            [step = s.step](float a, float b, float x) {
                return juce::jlimit(a, b, a + step * std::round((x - a) / step));
            }};
}

// Optional WAV files that replace the synthetic crack and the wire noise.
enum Slot { crackSlot, wiresSlot, slotCount };
inline constexpr const char *slotKeys[slotCount] = {"crackWav", "wiresWav"};
inline constexpr const char *slotNameKeys[slotCount] = {"crackName", "wiresName"};
struct Slots {
    static constexpr juce::int64 maxSize = 16 * 1024 * 1024;
    juce::MemoryBlock wav[slotCount];
    juce::String name[slotCount];
    Handle make(int rate) const {
        return Handle(ps_new((uint32_t)rate, wav[0].getData(), wav[0].getSize(), wav[1].getData(),
                             wav[1].getSize()),
                      ps_free);
    }
    /// Like `make`, but a WAV that fails at this rate leaves its slot to the synth.
    /// `bad` gets the bits of those slots.
    Handle makePlayable(int rate, int &bad) const {
        bad = 0;
        auto engine = make(rate);
        if (engine)
            return engine;
        Slots good;
        for (int i = 0; i < slotCount; i++) {
            Slots one;
            one.wav[i] = wav[i];
            if (one.make(rate))
                good.wav[i] = wav[i];
            else
                bad |= 1 << i;
        }
        return good.make(rate);
    }
};

struct Snare final : juce::AudioProcessor {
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
    static constexpr const char *stateType = "PhosphorSnare";
    static constexpr int formatVersion = 1;
    static_assert(paramCount < 31);
    static constexpr int defaultLocks =
        (1 << param::output) | (1 << param::quality) | (1 << param::model) | (1 << param::tune);

    juce::AudioProcessorValueTreeState state{*this, nullptr, stateType, layout()};
    std::array<std::atomic<float> *, paramCount> params;
    std::atomic<int> program{0}, hits{0}, failures{0}, revision{0}, rate{48000};
    std::atomic<bool> preview{false}, custom{false};
    // Solo is a listening aid: it is neither saved nor exported.
    std::atomic<int> solo{0};
    std::atomic<int> locks{defaultLocks}, layerLocks{0}, zoom{100};
    // Guards the engine swap, the slots and the preset name, file and reference below.
    juce::CriticalSection patchLock;
    Slots slots;
    Handle engine{nullptr, ps_free};
    juce::String patchName;
    juce::File patchFile;
    Values reference{};

    Snare()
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
    /// Parameters that Randomize must leave alone.
    int lockedParams() const {
        int mask = locks;
        for (int i = 0; i < layerCount; i++)
            if (layerLocks & (1 << i))
                mask |= layerParams[i];
        return mask;
    }
    void prepareToPlay(double sr, int) override {
        const juce::ScopedLock l(patchLock);
        const int requested = juce::jlimit(8000, 384000, juce::roundToInt(sr));
        // A short WAV may fit one rate and not another. Keep it for the next change.
        int bad = 0;
        if (auto next = slots.makePlayable(requested, bad))
            install(std::move(next), requested);
    }
    /// Swap the engine. The old one is freed outside the audio lock.
    void install(Handle next, int sr) {
        {
            const juce::ScopedLock guard(getCallbackLock());
            if (next && engine)
                ps_transfer(next.get(), engine.get());
            engine.swap(next);
        }
        rate = sr;
        revision++;
    }
    /// Build an engine with these slots, `bad` gets the bits of those that do not play.
    /// If one of the `required` slots is bad, everything stays unchanged.
    bool useSlots(Slots next, int required, int &bad);
    /// Load a WAV into a slot; an empty File clears it.
    bool setSlot(int slot, const juce::File &file);
    void releaseResources() override { reset(); }
    void reset() override {
        const juce::ScopedLock guard(getCallbackLock());
        if (engine)
            ps_reset(engine.get());
        preview = false;
    }
    bool isBusesLayoutSupported(const BusesLayout &l) const override {
        return l.getMainInputChannelSet().isDisabled() &&
               (l.getMainOutputChannelSet() == juce::AudioChannelSet::stereo() ||
                l.getMainOutputChannelSet() == juce::AudioChannelSet::mono());
    }
    void render(juce::AudioBuffer<float> &buffer, int from, int to) {
        if (buffer.getNumChannels() > 1) {
            ps_render(engine.get(), buffer.getWritePointer(0, from), buffer.getWritePointer(1, from),
                      size_t(to - from));
            return;
        }
        // Mono output: average the channels in small pieces on the stack.
        float side[256];
        while (from < to) {
            const int n = juce::jmin(256, to - from);
            auto *out = buffer.getWritePointer(0, from);
            ps_render(engine.get(), out, side, (size_t)n);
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
        ps_solo(engine.get(), (uint32_t)solo.load());
        int cursor = 0;
        auto advance = [&](int end) {
            if (end > cursor) {
                render(buffer, cursor, end);
                cursor = end;
            }
        };
        auto hit = [&](float velocity) {
            auto settings = makeHit(values());
            if (ps_hit(engine.get(), &settings, velocity))
                hits++;
            else
                failures++;
        };
        if (preview.exchange(false))
            hit(1);
        for (auto ev : midi) {
            if (ev.numBytes != 3)
                continue;
            const int kind = ev.data[0] & 240;
            if (kind == 144 && ev.data[2]) {
                advance(juce::jlimit(cursor, n, ev.samplePosition));
                hit(ev.data[2] / 127.f);
            }
            if (kind == 176 && (ev.data[1] == 120 || ev.data[1] == 123)) {
                advance(juce::jlimit(cursor, n, ev.samplePosition));
                ps_reset(engine.get());
            }
        }
        advance(n);
        midi.clear();
    }

    void changed();
    bool restore(const juce::ValueTree &t, bool *replaced = nullptr);
    juce::ValueTree snapshot();
    bool savePatch(const juce::File &file);
    /// `replaced` reports that a loaded WAV was changed or removed, or that a new one does not play.
    bool openPatch(const juce::File &file, bool *replaced = nullptr);
    void getStateInformation(juce::MemoryBlock &dest) override;
    void setStateInformation(const void *ptr, int bytes) override;

    const juce::String getName() const override { return "Phosphor Snare"; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    double getTailLengthSeconds() const override { return 4; }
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
