#include "Panel.h"
juce::AudioProcessorEditor *Snare::createEditor() { return new Panel(*this); }
juce::AudioProcessor *JUCE_CALLTYPE createPluginFilter() { return new Snare(); }
