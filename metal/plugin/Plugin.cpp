#include "Panel.h"
juce::AudioProcessorEditor *Metal::createEditor() { return new Panel(*this); }
juce::AudioProcessor *JUCE_CALLTYPE createPluginFilter() { return new Metal(); }
