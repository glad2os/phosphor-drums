#pragma once
#include "Panel.h"
#include <iostream>

// Vol. 1: six groups of four. Values follow Parameters.def, a line per page,
// with the model last. Everything is synthetic, no preset uses a WAV.
struct Group {
    const char *name;
    Patch patches[4];
};
constexpr Group bank[] = {
    {"01 House",
     {{"01 Back Room",
       {.12, 0, 1, 1, .25, .25, .4, 0,
        0, 420, .3, 0, 30, .7, .6, .25,
        3, 0, 6500, 20000, 0, .3, 1, -6,
        0, 1370, 0, 60, 0, 0}},
      {"02 Offbeat Dust",
       {.2, -1, 1, 1, .35, .1, .4, 0,
        .85, 520, .35, 0, 30, .6, .6, .3,
        5, .12, 5200, 20000, 0, .4, 1, -8.5,
        0, 1370, 0, 60, 0, 0}},
      {"03 Velvet Ride",
       {.65, -1, .5, 1, .05, -.1, .8, .15,
        1, 3200, .5, .25, 35, .7, .6, .3,
        2, 0, 600, 20000, .12, .4, 1, -11,
        0, 1370, 0, 60, 0, 2}},
      {"04 Sunday Crash",
       {.8, 0, .9, 1, .2, .05, .4, 0,
        1, 4200, .3, .7, 40, .7, .6, .25,
        3, 0, 350, 20000, .15, .55, 1, -10,
        0, 1370, 0, 60, 0, 2}}}},
    {"02 Acid",
     {{"05 Silver Tick",
       {0, 4, 1, 1, .05, .3, .6, 0,
        0, 240, .4, 0, 30, .9, .6, .05,
        6, 0, 7800, 20000, 0, .1, 1, -4.5,
        0, 1370, 0, 60, 0, 0}},
      {"06 Squelch Hat",
       {.1, 2, .5, 1, .08, .2, .4, 0,
        .5, 480, .3, 0, 30, .75, .6, .2,
        12, 0, 3800, 20000, 0, .25, 1, -11,
        .6, 900, 24, 60, 0, 1}},
      {"07 Rubber Ride",
       {.4, 3, .3, .5, .02, .2, .9, .35,
        1, 1700, .4, .2, 25, .7, .6, .2,
        10, 0, 1200, 20000, 0, .3, 1, -9,
        0, 1370, 0, 60, 0, 2}},
      {"08 Acetone",
       {.6, 2, .7, 1, .25, .3, .5, 0,
        1, 2400, .25, .85, 22, .7, .6, .2,
        14, 0, 900, 20000, 0, .5, 1, -10.5,
        0, 1370, 0, 60, 0, 2}}}},
    {"03 Techno",
     {{"09 Relay",
       {.2, 0, .8, 1, .12, .1, .5, 0,
        0, 360, .3, 0, 30, .85, .6, .1,
        14, 0, 4500, 20000, 0, .2, 1, -8.5,
        0, 1370, 0, 60, 0, 0}},
      {"10 Tunnel Open",
       {.3, -2, 1, 1, .2, 0, .3, 0,
        1, 650, .35, 0, 30, .7, .6, .2,
        16, 0, 3600, 20000, .2, .5, 1, -9,
        0, 1370, 0, 60, 0, 0}},
      {"11 Rolling Steel",
       {.55, 0, .75, 1, .08, .3, .7, .1,
        1, 2000, .35, .4, 20, .7, .6, .2,
        13, 0, 2400, 20000, 0, .4, 1, -7,
        0, 1370, 0, 60, 0, 2}},
      {"12 Blast Door",
       {1, -3, 1, 1, .15, -.1, .5, 0,
        1, 5000, .4, .8, 55, .7, .6, .2,
        15, 0, 300, 20000, .25, .6, 1, -11,
        0, 1370, 0, 60, 0, 2}}}},
    {"04 Deep and Minimal",
     {{"13 Pin Drop",
       {0, 7, .4, .6, .03, .2, .9, 0,
        0, 180, .5, 0, 30, 1, .6, .2,
        0, 0, 8500, 20000, 0, .15, 1, -2.5,
        0, 1370, 0, 60, 0, 0}},
      {"14 Soft Pedal",
       {.25, -3, 1, 1, .4, -.25, .2, 0,
        .35, 700, .5, 0, 30, .35, .6, .35,
        1, 0, 4200, 12000, .1, .5, 1, -8.5,
        0, 1370, 0, 60, 0, 0}},
      {"15 Low Orbit",
       {.9, -4, .6, 1, .03, -.4, .5, .2,
        1, 5200, .55, .3, 80, .7, .6, .2,
        1, 0, 220, 9000, .3, .6, 1, -14,
        0, 1370, 0, 60, 0, 2}},
      {"16 Mist",
       {.95, -2, .9, 1, .1, -.3, .1, 0,
        1, 7000, .5, .6, 140, .7, .8, .2,
        0, 0, 250, 20000, .45, .8, 1, -13.5,
        0, 1370, 0, 60, 0, 2}}}},
    {"05 Electro and Breaks",
     {{"17 Zapper",
       {.05, 2, 1, 1, .05, .2, .4, 0,
        0, 340, .3, 0, 30, .8, .6, .05,
        8, 0, 2600, 20000, 0, .25, 1, -9,
        .9, 900, 30, 60, 0, 0}},
      {"18 Loose Lid",
       {.3, -1, 1, 1, .3, .05, .6, 0,
        .6, 900, .3, 0, 30, .25, .6, .45,
        6, .18, 3000, 20000, 0, .45, 1, -14.5,
        0, 1370, 0, 60, 0, 1}},
      {"19 Bell Runner",
       {.35, 4, .25, 1, .03, .4, 1.4, .6,
        1, 2200, .4, .15, 25, .7, .6, .3,
        4, 0, 900, 20000, 0, .35, 1, -8,
        0, 1370, 0, 60, 0, 2}},
      {"20 Trash Lid",
       {.45, 1, .3, 1, .1, .15, .7, 0,
        1, 1300, .15, .5, 10, .7, .6, .35,
        12, .15, 600, 20000, 0, .5, 1, -10,
        0, 1370, 0, 60, 0, 2}}}},
    {"06 Experimental",
     {{"21 Growler",
       {.4, -5, 1, 1, .1, 0, .4, 0,
        .7, 1100, .2, 0, 30, .7, .6, .2,
        10, 0, 2400, 20000, 0, .6, 1, -10,
        1, 140, -12, 120, 0, 0}},
      {"22 Bit Rain",
       {.15, 8, .6, .3, .15, .2, .4, 0,
        1, 1600, .1, 0, 30, .5, .6, .8,
        5, .6, 2000, 20000, .35, .9, 1, -16,
        0, 1370, 0, 60, 0, 1}},
      {"23 Falling Gong",
       {1, -9, .45, .7, .02, -.2, .2, .5,
        1, 8000, .5, .5, 120, .7, .6, .2,
        3, 0, 60, 20000, .4, .8, 1, -10,
        .45, 300, 36, 700, 0, 2}},
      {"24 Self Portrait",
       {.7, -2, .8, 1, .05, .2, .6, .25,
        1, 4000, .3, .6, 60, .7, .6, .2,
        9, 0, 700, 20000, .2, .7, 1, -5,
        .9, 520, -24, 500, .8, 2}}}}};

inline bool inRange(const Values &v) {
    for (int i = 0; i < paramCount; i++)
        if (v[(size_t)i] < specs[i].min || v[(size_t)i] > specs[i].max)
            return false;
    return true;
}
/// A full hit is audible, within limits and over after its own length.
static bool soundsRight(Metal &k) {
    juce::AudioBuffer<float> b(2, 512);
    juce::MidiBuffer none, note;
    note.addEvent(juce::MidiMessage::noteOn(1, 60, 1.f), 0);
    float peak = 0;
    k.reset();
    k.processBlock(b, none);
    k.processBlock(b, note);
    for (int i = 0; i < 48000 * 12 / 512 + 1; i++) {
        for (int c = 0; c < 2; c++)
            for (int j = 0; j < 512; j++)
                if (!std::isfinite(b.getSample(c, j)))
                    return false;
        peak = juce::jmax(peak, b.getMagnitude(0, 512));
        k.processBlock(b, none);
    }
    return peak > .03f && peak < .95f && b.getMagnitude(0, 512) == 0;
}
/// Every committed file must load and hold the values above.
static bool testBank(const juce::File &root) {
    Metal k;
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
            const auto file = root.getChildFile(group.name).getChildFile(juce::String(patch.name) + ".pmetal");
            k.setCurrentProgram(0);
            const bool ok = inRange(patch.v) && k.openPatch(file) && !k.wav && soundsRight(k) &&
                            k.locks == Metal::defaultLocks;
            const auto loaded = k.values();
            for (int i = 0; i < paramCount; i++)
                if (!ok || std::abs(loaded[(size_t)i] - patch.v[(size_t)i]) > specs[i].step * .01f + 1e-3f) {
                    std::cerr << "Preset does not match Bank.h: " << patch.name << std::endl;
                    return false;
                }
            count++;
        }
    if (count != root.findChildFiles(juce::File::findFiles, true, "*.pmetal").size())
        return false;
    std::cout << "Vol. 1: " << count << " presets match Bank.h\n";
    return true;
}
/// Write presets and one-shots, the factory sounds included, to a new folder.
/// Sounds with a closed pedal also get an open hit.
static bool makeBank(const juce::File &dir) {
    using namespace juce;
    if (dir.exists())
        return false;
    Metal k;
    k.prepareToPlay(48000, 512);
    Panel panel(k);
    auto wav = [&](const String &path) {
        const auto file = dir.getChildFile("WAV").getChildFile(path + ".wav");
        if (file.getParentDirectory().createDirectory().failed() || !panel.writeWav(file))
            return false;
        if (k.values()[param::pedal] == 1)
            return true;
        panel.setActual(param::pedal, 1);
        return panel.writeWav(dir.getChildFile("WAV").getChildFile(path + " (open).wav"));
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
                !k.savePatch(folder.getChildFile(String(patch.name) + ".pmetal")) ||
                !wav(String(group.name) + "/" + patch.name))
                return false;
        }
    return true;
}
