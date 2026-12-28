#include "Panel.h"
using namespace juce;
void Panel::initEntry() {
    addChildComponent(input);
    input.setMultiLine(false);
    input.setSelectAllWhenFocused(true);
    input.setJustification(Justification::centred);
    input.setBorder({0, 1, 0, 1});
    input.setIndents(0, 0);
    input.setInputRestrictions(16);
    input.setColour(TextEditor::backgroundColourId, paper);
    input.setColour(TextEditor::textColourId, ink);
    input.setColour(TextEditor::outlineColourId, ink);
    input.setColour(TextEditor::focusedOutlineColourId, ink);
    input.setColour(TextEditor::highlightColourId, ink);
    input.setColour(TextEditor::highlightedTextColourId, paper);
    input.setColour(CaretComponent::caretColourId, ink);
    input.onFocusLost = [this] {
        if (editing >= 0 && !commit())
            cancelEntry();
    };
    input.special = [this](const KeyPress &key) {
        if (editing < 0)
            return false;
        const int code = key.getKeyCode();
        if (code == KeyPress::escapeKey) {
            cancelEntry();
            return true;
        }
        if (code == KeyPress::returnKey) {
            commit();
            return true;
        }
        if (code == KeyPress::tabKey) {
            const int next = (editing + (key.getModifiers().isShiftDown() ? dialCount - 1 : 1)) % dialCount;
            if (commit())
                startEntry(next);
            return true;
        }
        return false;
    };
}
void Panel::cancelEntry() {
    editing = -1;
    invalid = false;
    input.setVisible(false);
    repaint();
}
void Panel::startEntry(int i) {
    if (!isPositiveAndBelow(i, dialCount))
        return;
    page = i / 8;
    editing = i;
    invalid = false;
    const float z = scale / 50.f;
    input.setBounds(roundToInt((13 + 60 * (i % 8)) * z), roundToInt(264 * z), roundToInt(54 * z),
                    roundToInt(18 * z));
    input.setFont(Font(FontOptions(Font::getDefaultMonospacedFontName(), 10.f * z, Font::bold)));
    auto text = displayValue(i, k.values()[(size_t)i]);
    if (i != param::quality && text != "OFF")
        text = text.dropLastCharacters(String(specs[i].unit).length());
    input.setText(text, false);
    input.setVisible(true);
    if (isShowing() && getPeer())
        input.grabKeyboardFocus();
    input.selectAll();
    repaint();
}
bool Panel::parseEntry(int i, const String &raw, float &value) {
    auto s = raw.trim().toUpperCase().replaceCharacter(',', '.');
    auto inRange = [&] { return std::isfinite(value) && value >= specs[i].min && value <= specs[i].max; };
    // Live octave names: middle C is C3 / MIDI 60.
    if (i == param::tune && (s.startsWithChar('M') || String("ABCDEFG").containsChar(s[0]))) {
        int midi = -1;
        if (s.startsWithChar('M')) {
            auto num = s.substring(1);
            if (num.isEmpty() || num.length() > 3 || !num.containsOnly("0123456789"))
                return false;
            midi = num.getIntValue();
        } else
            for (int n = 0; n < 128 && midi < 0; n++)
                if (s == MidiMessage::getMidiNoteName(n, true, true, 3).toUpperCase() ||
                    s == MidiMessage::getMidiNoteName(n, false, true, 3).toUpperCase())
                    midi = n;
        if (!isPositiveAndBelow(midi, 128))
            return false;
        value = (float)MidiMessage::getMidiNoteInHertz(midi);
        return inRange();
    }
    if (i == param::quality) {
        if (s.endsWithChar('X'))
            s = s.dropLastCharacters(1);
        if (s != "1" && s != "2" && s != "4")
            return false;
        value = s == "1" ? 0.f : s == "2" ? 1.f : 2.f;
        return true;
    }
    if (i == param::gate && s == "OFF")
        s = "0";
    const String suffix = specs[i].unit;
    if (suffix.isNotEmpty() && s.endsWith(suffix))
        s = s.dropLastCharacters(suffix.length()).trim();
    const auto digits = s.substring(s.startsWithChar('-') || s.startsWithChar('+') ? 1 : 0);
    if (!digits.containsOnly("0123456789.") || !digits.containsAnyOf("0123456789") ||
        digits.indexOfChar('.') != digits.lastIndexOfChar('.'))
        return false;
    value = s.getFloatValue();
    return inRange();
}
bool Panel::commit() {
    if (editing < 0)
        return true;
    float value = 0;
    if (!parseEntry(editing, input.getText(), value)) {
        invalid = true;
        input.selectAll();
        repaint();
        return false;
    }
    setOnce(editing, value);
    cancelEntry();
    timerCallback();
    return true;
}
void Panel::drawEntryHelp(Graphics &g) {
    const int i = editing;
    const String hint = i == param::quality ? "1X / 2X / 4X"
                        : i == param::tune
                            ? "80-450 HZ / F#2 / M54"
                            : displayValue(i, specs[i].min) + " .. " + displayValue(i, specs[i].max);
    box(g, 10, 316, 480, 19,
        (invalid ? "INVALID   " : "") + String(specs[i].name).toUpperCase() + "   " + hint +
            "     ENTER APPLY   ESC CANCEL   TAB NEXT",
        invalid);
}
