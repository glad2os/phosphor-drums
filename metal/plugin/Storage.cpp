#include "Metal.h"
using namespace juce;
// Preset file: this header, then the same ValueTree as the host state.
static constexpr char header[] = "PM10";

bool Metal::setWav(const File &file) {
    const ScopedLock guard(patchLock);
    Recording next;
    if (file != File()) {
        auto bytes = std::make_shared<MemoryBlock>();
        if (file.getSize() <= 0 || file.getSize() > maxWav || !file.loadFileAsData(*bytes))
            return false;
        next = std::move(bytes);
    }
    auto fresh = makeEngine(rate, next);
    if (!fresh)
        return false;
    wav = std::move(next);
    wavName = file.getFileNameWithoutExtension().substring(0, 128);
    install(std::move(fresh), rate);
    changed();
    return true;
}
void Metal::changed() { updateHostDisplay(ChangeDetails().withNonParameterStateChanged(true)); }
void Metal::setCurrentProgram(int i) {
    if (!isPositiveAndBelow(i, factoryCount))
        return;
    custom = false;
    program = i;
    for (int j = 0; j < paramCount; j++) {
        auto *p = state.getParameter(specs[j].id);
        p->setValueNotifyingHost(p->convertTo0to1(presets[i].v[j]));
    }
}
ValueTree Metal::snapshot() {
    auto t = state.copyState();
    const ScopedLock guard(patchLock);
    t.setProperty("formatVersion", formatVersion, nullptr);
    t.setProperty("patch", program.load(), nullptr);
    t.setProperty("locks", locks.load(), nullptr);
    if (wav) {
        t.setProperty("wav", *wav, nullptr);
        t.setProperty("wavName", wavName, nullptr);
    }
    if (custom) {
        t.setProperty("custom", patchName, nullptr);
        for (int i = 0; i < paramCount; i++)
            t.setProperty("base_" + String(specs[i].id), reference[i], nullptr);
    }
    return t;
}
void Metal::getStateInformation(MemoryBlock &dest) {
    MemoryOutputStream stream(dest, false);
    snapshot().writeToStream(stream);
}
void Metal::setStateInformation(const void *ptr, int bytes) {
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
bool Metal::restore(const ValueTree &t, bool *replaced) {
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
    Recording next;
    if (const auto &data = t["wav"]; !data.isVoid()) {
        const auto *block = data.getBinaryData();
        if (!block || block->isEmpty() || (int64)block->getSize() > maxWav)
            return false;
        next = std::make_shared<MemoryBlock>(*block);
    }
    ValueTree clean(stateType);
    for (int i = 0; i < paramCount; ++i)
        clean.appendChild(ValueTree("PARAM", {{"id", specs[i].id}, {"value", known[i]}}), nullptr);
    {
        const ScopedLock guard(patchLock);
        const bool same = wav && next ? *wav == *next : wav == next;
        if (replaced)
            *replaced = wav && !same;
        if (!same) {
            // An unfit WAV must not take the other settings down. It stays: the
            // host may set a rate that suits the file later.
            wav = std::move(next);
            install(makePlayable(rate, wav), rate);
        }
        wavName = t["wavName"].toString().substring(0, 128);
        program = jlimit(0, factoryCount - 1, int(t["patch"]));
        locks = Mask(t.getProperty("locks", defaultLocks)) & (bit(paramCount) - 1);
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
bool Metal::savePatch(const File &file) {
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
bool Metal::openPatch(const File &file, bool *replaced) {
    MemoryBlock bytes;
    if (file.getSize() < 8 || file.getSize() > maxWav + 1024 * 1024 || !file.loadFileAsData(bytes) ||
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
