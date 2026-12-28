#include "Snare.h"
using namespace juce;
// Preset file: this header, then the same ValueTree as the host state.
static constexpr char header[] = "PS10";

bool Snare::useSlots(Slots next, int required, int &bad) {
    const ScopedLock guard(patchLock);
    auto fresh = next.makePlayable(rate, bad);
    if (!fresh || (bad & required))
        return false;
    slots = std::move(next);
    install(std::move(fresh), rate);
    return true;
}
bool Snare::setSlot(int slot, const File &file) {
    const ScopedLock guard(patchLock);
    Slots next = slots;
    next.wav[slot].reset();
    next.name[slot] = String();
    if (file != File()) {
        if (file.getSize() <= 0 || file.getSize() > Slots::maxSize || !file.loadFileAsData(next.wav[slot]))
            return false;
        next.name[slot] = file.getFileNameWithoutExtension().substring(0, 128);
    }
    int bad = 0;
    if (!useSlots(std::move(next), 1 << slot, bad))
        return false;
    changed();
    return true;
}
void Snare::changed() { updateHostDisplay(ChangeDetails().withNonParameterStateChanged(true)); }
void Snare::setCurrentProgram(int i) {
    if (!isPositiveAndBelow(i, factoryCount))
        return;
    custom = false;
    program = i;
    for (int j = 0; j < paramCount; j++) {
        auto *p = state.getParameter(specs[j].id);
        p->setValueNotifyingHost(p->convertTo0to1(presets[i].v[j]));
    }
}
ValueTree Snare::snapshot() {
    auto t = state.copyState();
    const ScopedLock guard(patchLock);
    t.setProperty("formatVersion", formatVersion, nullptr);
    t.setProperty("patch", program.load(), nullptr);
    t.setProperty("locks", locks.load(), nullptr);
    t.setProperty("layerLocks", layerLocks.load(), nullptr);
    for (int i = 0; i < slotCount; i++)
        if (slots.wav[i].getSize()) {
            t.setProperty(slotKeys[i], slots.wav[i], nullptr);
            t.setProperty(slotNameKeys[i], slots.name[i], nullptr);
        }
    if (custom) {
        t.setProperty("custom", patchName, nullptr);
        for (int i = 0; i < paramCount; i++)
            t.setProperty("base_" + String(specs[i].id), reference[i], nullptr);
    }
    return t;
}
void Snare::getStateInformation(MemoryBlock &dest) {
    MemoryOutputStream stream(dest, false);
    snapshot().writeToStream(stream);
}
void Snare::setStateInformation(const void *ptr, int bytes) {
    if (bytes > 0)
        restore(StateReader::read(ptr, (size_t)bytes));
}
// Reads a number inside the range of parameter i.
static bool readValue(const var &value, int i, float &out) {
    if (!(value.isDouble() || value.isInt() || value.isInt64()))
        return false;
    float x = value;
    if (!std::isfinite(x) || x < specs[i].min - .001f || x > specs[i].max + .001f)
        return false;
    out = x;
    return true;
}
bool Snare::restore(const ValueTree &t, bool *replaced) {
    if (!t.hasType(stateType))
        return false;
    // Rebuild by stable host ID. Unknown fields never reach APVTS.
    Values known = presets[0].v;
    std::array<bool, paramCount> seen{};
    for (auto child : t) {
        if (!child.hasType("PARAM") || !child["id"].isString())
            return false;
        for (int i = 0; i < paramCount; ++i) {
            if (child["id"].toString() != specs[i].id)
                continue;
            if (seen[i] || !readValue(child["value"], i, known[i]))
                return false;
            seen[i] = true;
            break;
        }
    }
    if (std::none_of(seen.begin(), seen.end(), [](bool b) { return b; }))
        return false;
    Slots next;
    for (int i = 0; i < slotCount; i++) {
        const auto &data = t[slotKeys[i]];
        if (data.isVoid())
            continue;
        const auto *block = data.getBinaryData();
        if (!block || (int64)block->getSize() > Slots::maxSize)
            return false;
        next.wav[i] = *block;
        next.name[i] = t[slotNameKeys[i]].toString().substring(0, 128);
    }
    ValueTree clean(stateType);
    for (int i = 0; i < paramCount; ++i)
        clean.appendChild(ValueTree("PARAM", {{"id", specs[i].id}, {"value", known[i]}}), nullptr);
    {
        const ScopedLock guard(patchLock);
        bool swapped = false, same = true;
        for (int i = 0; i < slotCount; i++) {
            const bool equal = slots.wav[i] == next.wav[i];
            same &= equal;
            swapped |= slots.wav[i].getSize() && !equal;
        }
        // A bad WAV must not take the other settings down. It stays in its slot: the host
        // may load the state first and set the rate that suits the file later.
        int bad = 0;
        if (!same && !useSlots(std::move(next), 0, bad))
            return false;
        if (replaced)
            *replaced = swapped || bad;
        program = jlimit(0, factoryCount - 1, int(t["patch"]));
        locks = int(t.getProperty("locks", defaultLocks)) & ((1 << paramCount) - 1);
        layerLocks = int(t["layerLocks"]) & ((1 << layerCount) - 1);
        patchFile = File();
        patchName = t["custom"].toString().substring(0, 128);
        reference = presets[program.load()].v;
        for (int i = 0; i < paramCount; i++)
            readValue(t["base_" + String(specs[i].id)], i, reference[i]);
        custom = patchName.isNotEmpty();
    }
    state.replaceState(clean);
    return true;
}
bool Snare::savePatch(const File &file) {
    auto t = snapshot();
    auto name = file.getFileNameWithoutExtension().substring(0, 128);
    t.setProperty("custom", name, nullptr);
    auto snap = values();
    for (int i = 0; i < paramCount; i++)
        t.setProperty("base_" + String(specs[i].id), snap[i], nullptr);
    MemoryOutputStream buf;
    buf.write(header, 4);
    t.writeToStream(buf);
    if (!file.replaceWithData(buf.getData(), buf.getDataSize()))
        return false;
    {
        const ScopedLock guard(patchLock);
        patchName = name;
        patchFile = file;
        reference = snap;
        custom = true;
    }
    changed();
    return true;
}
bool Snare::openPatch(const File &file, bool *replaced) {
    MemoryBlock bytes;
    if (file.getSize() < 8 || file.getSize() > 34 * 1024 * 1024 || !file.loadFileAsData(bytes) ||
        bytes.getSize() < 8 || memcmp(bytes.getData(), header, 4))
        return false;
    auto t = StateReader::read((const char *)bytes.getData() + 4, bytes.getSize() - 4);
    if (!t.isValid())
        return false;
    t.setProperty("custom", file.getFileNameWithoutExtension(), nullptr);
    if (!restore(t, replaced))
        return false;
    {
        const ScopedLock guard(patchLock);
        patchFile = file;
    }
    changed();
    return true;
}
