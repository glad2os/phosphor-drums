#pragma once
#include "BinaryData.h"
#include "Font.h"
#include "Library.h"
#include "Snare.h"
// The LCD is drawn on a 500 x 344 pixel grid; only changes invalidate the display.
struct Panel final : juce::AudioProcessorEditor, private juce::Timer, juce::FileDragAndDropTarget {
    static constexpr int W = 500, H = 344;
    Snare &k;
    const juce::Colour ink{0xff5fe37a}, paper{0xff0b1a10};
    juce::Image plate{juce::ImageFileFormat::loadFrom(BinaryData::Plate_png, BinaryData::Plate_pngSize)};
    juce::Image screen{juce::Image::RGB, W, H, true};

    // What is on screen now.
    Values v{}, defaults{};
    int page = 0, active = -1, current = -1, rev = -1, rate = 48000, hit = -1, flash = 0, scale = 0;
    int failures = 0;
    uint32_t lastLocks = 0;
    bool custom = false, invalid = false, draggingWav = false;
    bool draggingOut = false; // an external drag of our own WAV is under way
    float from = 0;
    juce::String userName, notice, slotNames[slotCount];
    std::unique_ptr<juce::FileChooser> picker;

    // A private engine draws the graphs and exports WAVs with the fixed seed.
    Handle scope{nullptr, ps_free};
    std::vector<float> wave[2];
    std::vector<float> body; // skin layer only, for the spectrum
    std::array<float, 320> peaks{};

    Panel(Snare &processor);
    ~Panel() override;
    void timerCallback() override;
    void refreshWave();
    void refreshPeaks();

    // Drawing.
    void label(juce::Graphics &g, int x, int y, juce::String str, int size = 1, bool invert = false);
    void centered(juce::Graphics &g, int cx, int y, const juce::String &str, bool invert = false);
    void box(juce::Graphics &g, int x, int y, int w, int h, const juce::String &str, bool on = false);
    void padlock(juce::Graphics &g, int x, int y, bool closed, bool invert = false);
    void dial(juce::Graphics &g, int i, int cx);
    void drawLayers(juce::Graphics &g);
    void drawTools(juce::Graphics &g);
    void drawEntryHelp(juce::Graphics &g);
    void paint(juce::Graphics &dest) override;

    // Graph with three tabs. A grip drags one parameter per axis.
    enum View { envView, spectrumView, waveView, viewCount };
    struct Grip {
        juce::Point<int> at;
        int px, py; // parameter of each axis, -1 for none
        int edge;   // -1 and 1 are the ends of the wires band
    };
    static constexpr int left = 160, right = 480, base = 160, tall = 84;
    int view = envView;
    int grip = -1;
    juce::Point<int> grab;
    float span = 220;
    float spanNow() const;
    int timeX(float ms) const;
    static int freqX(float hz);
    static float freqAt(int x);
    static int levelY(float level);
    std::vector<Grip> grips() const;
    void drawGraph(juce::Graphics &g);
    void drawEnvelopes(juce::Graphics &g);
    void drawSpectrum(juce::Graphics &g);
    void drawWave(juce::Graphics &g);
    bool startGrip(int x, int y);
    void moveGrip(int x, int y);
    void gestures(bool begin);

    // Mouse.
    static juce::Rectangle<int> viewTab(int i);
    static juce::Rectangle<int> modelButton(int i);
    static juce::Rectangle<int> soloButton(int layer);
    static juce::Rectangle<int> lockButton(int layer);
    /// WAV slots on the WAVE tab, with a cross to clear a loaded file.
    static juce::Rectangle<int> slotBox(int slot);
    static juce::Rectangle<int> slotCross(int slot);
    void chooseWav(int slot);
    void loadWav(int slot, const juce::File &file);
    int gx(int x) const;
    int gy(int y) const;
    int knob(int x, int y) const;
    void mouseDown(const juce::MouseEvent &e) override;
    void mouseDrag(const juce::MouseEvent &e) override;
    void mouseUp(const juce::MouseEvent &) override { finish(); }
    void finish();
    void setActual(int i, float value);
    void setOnce(int i, float value);

    // Take keyboard focus only during a numeric edit. The parameter stays unchanged
    // until the entire input has passed validation.
    struct Entry final : juce::TextEditor {
        std::function<bool(const juce::KeyPress &)> special;
        bool keyPressed(const juce::KeyPress &key) override {
            return (special && special(key)) || juce::TextEditor::keyPressed(key);
        }
    } input;
    int editing = -1;
    void initEntry();
    void cancelEntry();
    void startEntry(int i);
    bool parseEntry(int i, const juce::String &raw, float &value);
    bool commit();

    // Presets.
    Library library;
    juce::File home(const juce::String &name) const;
    juce::File libraryPref() const { return home("PresetFolder.txt"); }
    void chooseFolder();
    void useFolder(const juce::File &dir);
    int selectedIndex(const Library::List &files) const;
    bool loadPreset(const juce::File &file);
    bool selectPatch(int index, const Library::List &files);
    void stepPatch(int direction);
    juce::PopupMenu presetMenu(const Library::List &files);
    void showPresets();
    bool isInterestedInFileDrag(const juce::StringArray &a) override;
    void filesDropped(const juce::StringArray &a, int x, int y) override;

    // Tool row.
    enum Tool { randomTool, saveTool, loadTool, folderTool, dragTool, exportTool, zoomTool, toolCount };
    inline static const juce::Rectangle<int> tools[toolCount] = {
        {10, 316, 77, 19},  {92, 316, 45, 19},  {142, 316, 45, 19}, {192, 316, 71, 19},
        {268, 316, 83, 19}, {356, 316, 77, 19}, {438, 316, 52, 19}};
    void useTool(int i);
    void resizePanel();
    void zoomMenu();
    void mutate();
    bool writeWav(const juce::File &file);
    juce::String fileStem() const;
    void fileDialog(bool save, bool audio = false);
    void dragOut();
};
