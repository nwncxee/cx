// looks: the look lanes' decode, included first by every slot text that reads them (sway, leaf, wlook). leaf.x holds the
// canopy centre's model-space x and y as two halves; leaf.y its z and a code as two halves. The code: 0 none, -1 a thin
// cut-out card, -2 / -3 refused (a content stage / another reason), -5 painted water, > 0 foliage that sways (its canopy
// radius), <= CX_LEAF_STILL foliage that does not (radius CX_LEAF_STILL - code). Classifier.Lanes writes them.
#ifndef CX_LOOK_DECODE
#define CX_LOOK_DECODE 1
#define CX_LEAF_STILL -10.0
#define CX_WATER_LOOK -5.0

/// The record's look code (see above).
float CxLookCode(vec4 leaf) { return unpackHalf2x16(floatBitsToUint(leaf.y)).y; }

/// A foliage record's canopy, model space: false for anything else.
bool CxLookCanopy(vec4 leaf, out vec3 centre, out float radius, out bool sways)
{
    vec2 w = unpackHalf2x16(floatBitsToUint(leaf.y));
    centre = vec3(unpackHalf2x16(floatBitsToUint(leaf.x)), w.x);
    sways = w.y > 0.0;
    radius = sways ? w.y : CX_LEAF_STILL - w.y;
    return w.y > 0.0 || w.y <= CX_LEAF_STILL;
}
#endif
