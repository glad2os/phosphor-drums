#pragma once
#include "Panel.h"
#include <iostream>

// Vol. 1: six groups of four. Values follow Parameters.def, a line per page,
// with the model last. Everything is synthetic, no preset uses a WAV slot.
struct Group {
    const char *name;
    Patch patches[4];
};
constexpr Group bank[] = {
    {"01 House",
     {{"01 Corner Store", {192, 6, 24, 130, .45, .5, .3, .55, .9, .25, .45, 180, 2900, 3, .3, .25,
                           5, .05, 3, .1, 0, .15, 1, -3, 0}},
      {"02 Warm Tape", {174, 4, 28, 155, .55, .35, .2, .35, .8, .3, .4, 210, 1900, 2.6, .1, .3,
                        8, .2, 5, .14, 0, .2, 1, -5, 0}},
      {"03 Garage Door", {226, 7, 18, 95, .5, .6, .4, .8, .85, .15, .6, 120, 3800, 2.5, .4, .2,
                          6, 0, 4, .2, 120, .15, 1, -2, 0}},
      {"04 Sunday Clap", {208, 2, 15, 70, .7, .4, .15, .9, 1.15, .1, .5, 240, 2300, 2, .35, .55,
                          4, .05, 6, .25, 0, .25, 1, -5.5, 0}}}},
    {"02 Acid",
     {{"05 Silver Box", {182, 1.5, 12, 110, .35, .6, .2, .7, .9, 0, .3, 150, 4200, 2.4, .4, .1,
                         6, 0, 4, 0, 0, .08, 1, -3.5, 2}},
      {"06 Resin", {169, 3, 16, 140, .3, .75, .3, .5, 1, .1, .35, 200, 3100, 1.6, .25, .2,
                    14, .25, 9, 0, 0, .1, 1, -9.5, 2}},
      {"07 Bassline Bite", {238, 5, 10, 85, .4, .8, .45, 1.1, .8, .05, .5, 95, 5200, 2.2, .5, .1,
                            11, -.15, 7, .06, 0, .1, 1, -4.5, 2}},
      {"08 Tweaker", {214, 11, 34, 160, .25, .65, .5, .6, .95, .2, .3, 170, 3600, 1.2, .3, .35,
                      17, .3, 12, .1, 0, .2, 1, -10.5, 3}}}},
    {"03 Techno",
     {{"09 Loading Bay", {166, 9, 30, 180, .3, .55, .5, .8, 1, .35, .35, 260, 2800, 3.6, .3, .4,
                          12, .1, 8, .5, 190, .15, 1, -10, 0}},
      {"10 Concrete", {148, 12, 38, 210, .4, .45, .6, .7, 1.1, .25, .3, 310, 2100, 3.2, .15, .3,
                       19, .2, 14, .3, 0, .12, 1, -14.5, 0}},
      {"11 Strobe", {246, 8, 14, 75, .55, .6, .4, 1.2, .9, .1, .65, 90, 5600, 2.8, .5, .3,
                     15, 0, 10, .35, 90, .1, 1, -7.5, 0}},
      {"12 Foundry", {187, 14, 26, 240, .15, .8, .6, .6, .85, .4, .3, 230, 3300, 2, .25, .45,
                      22, .35, 12, .4, 260, .15, 1, -13.5, 3}}}},
    {"04 Deep and Minimal",
     {{"13 Paper Cut", {284, 3, 8, 45, .7, .5, .2, 1, .55, 0, .8, 48, 6400, 2, .5, .15,
                        2, 0, 1, 0, 0, .2, 1, -1, 0}},
      {"14 Low Ceiling", {143, 5, 32, 190, .5, .3, .25, .3, .6, .55, .4, 220, 1500, 2.4, 0, .4,
                          4, .1, 2, .4, 0, .25, 1, -1, 1}},
      {"15 Pebble", {334, 4, 9, 60, .5, .45, .3, .5, .35, .1, .7, 60, 4500, 1.4, .2, .1,
                     3, 0, 2, .08, 0, .3, 1, -1, 1}},
      {"16 Fog Lamp", {176, 2, 20, 125, .6, .35, .1, .2, .9, .2, .3, 420, 2500, 4.2, .15, .8,
                       3, .05, 2, .55, 0, .3, 1, -6, 2}}}},
    {"05 Electro and Breaks",
     {{"17 Short Circuit", {202, 6, 12, 65, .5, .75, .3, 1, 1.05, 0, .6, 105, 4800, 2.6, .55, .2,
                            9, 0, 8, 0, 0, .08, 1, -5.5, 2}},
      {"18 Crate Break", {218, 2.5, 14, 230, .25, .5, .6, .9, .8, .85, .35, 200, 3700, 4.4, .4, .3,
                          8, .15, 5, .22, 0, .4, 1, -5.5, 1}},
      {"19 Rim Runner", {312, 3, 7, 110, .2, .65, .7, 1.1, .45, .7, .7, 90, 5400, 3, .45, .2,
                         7, .1, 4, .1, 0, .3, 1, -1, 1}},
      {"20 Subway Roll", {195, 1.5, 10, 160, .4, .45, .35, .6, 1, .9, .15, 260, 3000, 4, .3, .45,
                          5, .05, 6, .3, 0, .45, 1, -5.5, 1}}}},
    {"06 Experimental",
     {{"21 Glass Jaw", {398, 5, 40, 380, .05, .9, .5, .7, .4, .3, .4, 130, 7800, 1.5, .6, .6,
                        6, -.2, 3, .3, 0, .2, 1, -8, 3}},
      {"22 Static Bloom", {120, 19, 95, 280, .3, .5, .4, .2, 1.3, .15, .2, 720, 6000, .8, .7, .85,
                           10, .1, 18, .6, 0, .5, 1, -17, 0}},
      {"23 Tin Rain", {276, 9, 60, 420, .1, 1, .45, .4, .7, .6, .1, 380, 8200, 1, .8, .9,
                       5, 0, 6, .45, 0, .6, 1, -10.5, 3}},
      {"24 Trap Door", {96, 24, 75, 520, .2, .4, .8, 1.3, .9, .45, .25, 340, 1400, 5, .2, .5,
                        24, .4, 10, .7, 320, .2, 1, -15, 1}}}}};

inline bool inRange(const Values &v) {
    for (int i = 0; i < paramCount; i++)
        if (v[(size_t)i] < specs[i].min || v[(size_t)i] > specs[i].max)
            return false;
    return true;
}
/// A full hit is audible, within limits and over after its own length.
static bool soundsRight(Snare &k) {
    juce::AudioBuffer<float> b(2, 512);
    juce::MidiBuffer none, note;
    note.addEvent(juce::MidiMessage::noteOn(1, 38, 1.f), 0);
    float peak = 0;
    k.reset();
    k.processBlock(b, none);
    k.processBlock(b, note);
    for (int i = 0; i < 48000 * 4 / 512; i++) {
        for (int c = 0; c < 2; c++)
            for (int j = 0; j < 512; j++)
                if (!std::isfinite(b.getSample(c, j)))
                    return false;
        peak = juce::jmax(peak, b.getMagnitude(0, 512));
        k.processBlock(b, none);
    }
    return peak > .1f && peak < .95f && b.getMagnitude(0, 512) == 0;
}
/// Every committed file must load and hold the values above.
static bool testBank(const juce::File &root) {
    Snare k;
    k.prepareToPlay(48000, 512);
    for (int i = 0; i < factoryCount; i++) {
        k.setCurrentProgram(i);
        if (!inRange(presets[i].v) || !soundsRight(k)) {
            std::cerr << "Bad factory sound: " << presets[i].name << std::endl;
            return false;
        }
    }
    int count = 0;
    for (const auto &group : bank)
        for (const auto &patch : group.patches) {
            const auto file = root.getChildFile(group.name).getChildFile(juce::String(patch.name) + ".psnare");
            k.setCurrentProgram(0);
            const bool ok = inRange(patch.v) && k.openPatch(file) && !k.slots.wav[0].getSize() &&
                            !k.slots.wav[1].getSize() && soundsRight(k) && k.locks == Snare::defaultLocks && !k.layerLocks;
            const auto loaded = k.values();
            for (int i = 0; i < paramCount; i++)
                if (!ok || std::abs(loaded[(size_t)i] - patch.v[(size_t)i]) > specs[i].step * .01f + 1e-3f) {
                    std::cerr << "Preset does not match Bank.h: " << patch.name << std::endl;
                    return false;
                }
            count++;
        }
    if (count != root.findChildFiles(juce::File::findFiles, true, "*.psnare").size())
        return false;
    std::cout << "Vol. 1: " << count << " presets match Bank.h\n";
    return true;
}
/// Write presets and one-shots, the factory sounds included, to a new folder.
static bool makeBank(const juce::File &dir) {
    using namespace juce;
    if (dir.exists())
        return false;
    Snare k;
    k.prepareToPlay(48000, 512);
    Panel panel(k);
    auto wav = [&](const String &path) {
        const auto file = dir.getChildFile("WAV").getChildFile(path + ".wav");
        return file.getParentDirectory().createDirectory().wasOk() && panel.writeWav(file);
    };
    for (int i = 0; i < factoryCount; i++) {
        k.setCurrentProgram(i);
        if (!wav("00 Factory/" + String(i + 1).paddedLeft('0', 2) + " " + presets[i].name))
            return false;
    }
    for (const auto &group : bank)
        for (const auto &patch : group.patches) {
            const auto folder = dir.getChildFile("Presets").getChildFile(group.name);
            k.setCurrentProgram(0);
            for (int i = 0; i < paramCount; i++)
                panel.setActual(i, patch.v[(size_t)i]);
            if (!inRange(patch.v) || folder.createDirectory().failed() ||
                !k.savePatch(folder.getChildFile(String(patch.name) + ".psnare")) ||
                !wav(String(group.name) + "/" + patch.name))
                return false;
        }
    return true;
}
