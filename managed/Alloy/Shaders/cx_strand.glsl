// The highlight of a surface made of parallel strands -- hair, satin, brushed thread: bands across the strands in place
// of the round one. Kajiya & Kay 1989's strand, lit off the half vector, with the second band in the hair's own colour
// that Scheuermann 2004 takes from Marschner et al. 2003. Composed into cx_material where CX_STRANDS_LIT is defined; the
// stage that has strands calls CxStrandSet before its first light, and until it does there are none.

/// The perceptual roughness across the strands a surface gets that names none.
const float CX_STRAND_ROUGH_DEFAULT = 0.35;
/// How far the second band lies from the first, as the tangent of the angle the normal turns between them (14 degrees): the
/// scales of a hair tilt toward its tip, and light that went through it comes out the other way.
const float CX_STRAND_SHIFT = 0.25;
/// The second band's alpha over the first one's: twice as wide (Marschner et al. 2003, table 1).
const float CX_STRAND_WIDE = 2.0;
/// What the second band has over the first before the hair's colour takes its share: light that crossed the strand comes
/// back gathered toward where it came from, where the first band's is spread all around it.
const float CX_STRAND_GLOW = 4.0;

vec3 cxStrandDir = vec3(0.0);    // the way the strands run, unit length, square to the shading normal
float cxStrandScale = 0.0;       // the bands' share of the highlight, with everything in them no light changes; 0 = no strands
float cxStrandRough = 1.0;       // the first band's alpha
vec3 cxStrandTint = vec3(0.0);   // what the second band has of each channel; black = one band

/// The way a surface's strands run: the texture's u axis turned by <paramref name="turn"/> radians toward its v axis, as
/// the surface carries them there. Square to <paramref name="N"/>, the shading normal, so a normal map that tips it along the strands
/// moves the bands. Zero where the surface has no such direction. <paramref name="tangent"/> is the mesh's, w 0 for none;
/// <paramref name="face"/> its own unit normal, unturned on a back face, since the texture runs one way on both sides.
vec3 CxStrandAlong(vec3 N, vec3 face, vec4 tangent, vec3 dp1, vec3 dp2, vec2 du1, vec2 du2, float turn)
{
    vec3 u = tangent.xyz, v;
    if (tangent.w != 0.0 && dot(u, u) > 1e-12)
    {
        u *= inversesqrt(dot(u, u));
        v = cross(face, u) * tangent.w;
    }
    else
    {
        // the steps over the surface that move u alone, and v alone, each of its own length; the sign keeps a mirrored
        // island's strands running the way its texture has them
        float s = du1.x * du2.y - du1.y * du2.x < 0.0 ? -1.0 : 1.0;
        u = dp1 * du2.y - dp2 * du1.y;
        v = dp2 * du1.x - dp1 * du2.x;
        u *= s * inversesqrt(max(dot(u, u), 1e-30));
        v *= s * inversesqrt(max(dot(v, v), 1e-30));
    }
    vec3 d = cos(turn) * u + sin(turn) * v;
    d -= N * dot(N, d);
    float l2 = dot(d, d);
    return l2 > 1e-6 ? d * inversesqrt(l2) : vec3(0.0);
}

/// Gives the surface its strands. Called once its other lobes are set: the bands take <paramref name="strength"/> of the
/// round one's place, and lie under the same clear coat. <paramref name="tint"/> is the second band's colour at its own strength.
void CxStrandSet(vec3 dir, float strength, float rough, vec3 tint, float NoV)
{
    cxStrandDir = dir;
    cxStrandRough = rough;
    cxStrandTint = tint * CX_STRAND_GLOW;
    cxStrandScale = strength * 0.25 * CxCoatT(cxCoat, NoV) / mix(max(NoV, 0.0), 1.0, rough * 0.5);
    cxSpecScale *= 1.0 - strength;
}

/// How much of the strands' surface mirrors along a half vector at cosine <paramref name="ToH"/> to them: a power of the
/// sine, which is a band, at the exponent a GGX alpha stands for and normalised over the hemisphere like the round lobe's
/// (pi-less, as every lobe here is).
float CxStrandBand(float ToH, float a)
{
    return 0.8862269 / a * pow(clamp(1.0 - ToH * ToH, 1e-4, 1.0), 1.0 / (a * a) - 1.0);
}

/// Both bands per unit irradiance. <paramref name="fresnel"/> is the first one's reflectance: the second is light that
/// went through the strand, which takes no rise at grazing. <paramref name="spread"/> is the sphere-light widening.
vec3 CxStrandLobe(float ToH, float NoH, float NoL, vec3 fresnel, float spread)
{
    vec3 s = fresnel * CxStrandBand(ToH, min(cxStrandRough + spread, 1.0));
    if (max(cxStrandTint.r, max(cxStrandTint.g, cxStrandTint.b)) > 0.0)
        s += cxStrandTint * (cxSpec * CxStrandBand((ToH - CX_STRAND_SHIFT * NoH) * inversesqrt(1.0 + CX_STRAND_SHIFT * CX_STRAND_SHIFT),
                                                   min(cxStrandRough * CX_STRAND_WIDE + spread, 1.0)));
    return s * (cxStrandScale / mix(NoL, 1.0, cxStrandRough * 0.5));
}
