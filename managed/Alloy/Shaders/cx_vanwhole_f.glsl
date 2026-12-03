#ifndef CX_INC_STANDARD
#define CX_INC_STANDARD
#include "inc_scriptable"
#include "inc_noir"
vec4 MainTextureColor;
// inc_standard.shd's own two entry points, for a stage Alloy runs whole: setup takes the display-space texel into
// WORKING space and multiplies it in (`MainTextureColor = ApplyColorSpace(...)`, `FragmentColor *=
// MainTextureColor`), and the apply call's whole body under LIGHTING 0 / FOG 0 / KEYHOLING 0 is the revert.
void SetupStandardShaderInputs() {
#if NO_TEXTURE != 1
    MainTextureColor = ApplyColorSpace(CxWholeTexel);
    FragmentColor *= MainTextureColor;
#endif
}
void ApplyStandardShader() { FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb); }
#endif
