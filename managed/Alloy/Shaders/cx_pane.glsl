// Which texels of a material are its pane, and which the frame, lead or wall around it: CxPaneMask. The word is a whole
// number (cx_core alloy::db::glass::mask): three bits of mode, then the low and the high end in 255ths. 0 = no mask, all
// pane. What a glass draw or a clear coat keeps beside it lies above CX_PANE_BITS.
#ifndef CX_PANE_LIB
#define CX_PANE_LIB
const int CX_PANE_MODES = 7, CX_PANE_BITS = 19;
/// The modes that measure an alpha, the diffuse's and texture11's, and the one whose measure runs from -1.
const int CX_PANE_ALPHA = 1, CX_PANE_BLUE = 4, CX_PANE_PAINTED = 5;

/// How much of a texel is pane. The mask is measured on the texture as it is stored, not on the light it stands for, so
/// a threshold is what an image editor shows. A high end below the low one turns the mask round. A mask painted into
/// texture11's alpha is read at the material's own coordinate and footprint; with no such texture all is pane.
float CxPaneOf(int word, vec4 texel, int slots, vec2 uv, vec2 dx, vec2 dy)
{
    int mode = word & CX_PANE_MODES;
    if (mode == 0 || mode == CX_PANE_PAINTED && (slots & CX_SLOT_AO) == 0) return 1.0;
    float most = max(texel.r, max(texel.g, texel.b)), least = min(texel.r, min(texel.g, texel.b));
    float x = mode == CX_PANE_ALPHA ? texel.a
            : mode == 2 ? dot(texel.rgb, vec3(0.2126, 0.7152, 0.0722))
            : mode == 3 ? (most - least) / max(most, 1e-3)
            : mode == CX_PANE_BLUE ? 0.5 * (texel.b - texel.r) + 0.5 : 1.0;
    if (mode == CX_PANE_PAINTED) x = textureGrad(uAoTex, uv, dx, dy).a;
    float lo = float((word >> 3) & 255) / 255.0, hi = float((word >> 11) & 255) / 255.0;
    return lo == hi ? step(lo, x) : smoothstep(0.0, 1.0, (x - lo) / (hi - lo));
}

/// A record's clear coat at a texel: the number itself up to 1, and past it a mask under five bits of coat.
float CxPaneCoat(float coat, vec4 texel, int slots, vec2 uv, vec2 dx, vec2 dy)
{
    if (coat <= 1.0) return max(coat, 0.0);
    int word = int(coat);
    return float(word >> CX_PANE_BITS) / 31.0 * CxPaneOf(word, texel, slots, uv, dx, dy);
}
#endif
