// The record's look lanes (CxDraw.leaf): x and y are what the cx.look classifier returned for the part's recipe
// (DrawRecipe.ClassifyLook), written on lit scenery records only (AlloyRenderer.DbWriteLeaf); z is the AI-map flag. CX
// reads none of x/y itself: the cx.shader slots a look plugin fills (cx_plug_sway, cx_plug_leaf, cx_plug_wlook) do.
// CxLeafSway is the model-space offset every stage that draws a record's vertices applies through ClipExpr; zero
// unless a plugin fills the sway slot. Needs cx_drawbuf (CxDraw) and cx_featdecl (CxClock, uAreaWind) first.
#include "cx_plug_sway.glsl"

/// The model-space offset a vertex at <p> of record <d> sways by now.
vec3 CxLeafSway(CxDraw d, vec3 p) { return CxPlugSway(d, p); }
