#version 460 core
// The sky coverage after FidelityFX Depth of Field: blurs the resolve's sky mask by the same circle of confusion
// that blurred the HDR colour, so Post.SkyRaw's tonemap-vs-raw blend follows a blurred silhouette instead of cutting
// a sharp seam along depth == 0. Sharp foreground pixels keep sky == 0 unconditionally.
in vec2 vUV;
out float frag;

uniform sampler2D uDepth;   // world depth (reversed: 0 = sky, 1 = near), render size, jittered under FSR
uniform sampler2D uHist;    // pre-DoF display-size sky coverage when uCoc.z > 0.5 (FsrSkyVk)
uniform vec2 uSize;         // DoF output size in pixels
uniform vec2 uJitterUv;     // this frame's jitter in UV when uDepth is jittered relative to HDR (FSR); 0 otherwise
uniform vec2 uDepthLin;     // (DepthB, DepthA) for CxDepthViewZ
uniform vec4 uFocus;        // (FocusNear, FocusFar, DepthMin, DepthMax) in metres
uniform vec4 uCoc;          // (CocScale, CocLimit [half-res px], hasCover 0/1, unused)

#include "cx_depthlin.glsl"

// Half-res signed circle of confusion matching FfxDofGetCoc: positive = nearer than sharp band, negative = farther.
float DofCoc(float d)
{
    float z = clamp(CxDepthViewZ(d, uDepthLin), uFocus.z, uFocus.w);
    float delta = clamp(z, uFocus.x, uFocus.y) - z;
    return clamp(uCoc.x * delta, -uCoc.y, uCoc.y);
}

// Sample world depth (filtered identically to FfxDofLoadFullDepth) and pre-DoF sky coverage at full-res UV.
void SampleDepthSky(vec2 uv, vec2 depthSize, vec2 depthInv, bool filterDepth, out float d, out float sky)
{
    vec2 p = clamp(uv + uJitterUv, depthInv * 0.5, vec2(1.0) - depthInv * 0.5);
    if (!filterDepth)
    {
        d = textureLod(uDepth, p, 0.0).r;
        sky = uCoc.z > 0.5 ? textureLod(uHist, clamp(uv, vec2(0.0), vec2(1.0)), 0.0).r : (d <= 0.0 ? 1.0 : 0.0);
        return;
    }
    vec2 tex = p * depthSize - 0.5;
    vec2 fi = floor(tex);
    vec2 f = tex - fi;
    vec4 g = textureGather(uDepth, (fi + 1.0) * depthInv, 0);
    if (uCoc.z > 0.5)
    {
        sky = textureLod(uHist, clamp(uv, vec2(0.0), vec2(1.0)), 0.0).r;
    }
    else
    {
        vec4 s = vec4(lessThanEqual(g, vec4(0.0)));
        sky = mix(mix(s.w, s.z, f.x), mix(s.x, s.y, f.x), f.y);
    }
    // Avoid bilinearly diluting foreground depth with adjacent sky (depth 0), which would invent a fake
    // mid-distance CoC along a sharp silhouette under FSR and cause sub-pixel jitter.
    float gMin = min(min(g.x, g.y), min(g.z, g.w));
    float gMax = max(max(g.x, g.y), max(g.z, g.w));
    if (gMin <= 0.0 && gMax > 0.0)
        d = sky >= 0.5 ? 0.0 : gMax;
    else
        d = mix(mix(g.w, g.z, f.x), mix(g.x, g.y, f.x), f.y);
}

// Fixed 3x3 circle blur matching FfxDofBlur3x3 (ffx_dof_composite.h).
float Blur3x3(vec2 invSize, vec2 depthSize, vec2 depthInv, bool filterDepth, float sky0)
{
    const float CORNER = 0.5453;
    const float SIDE = 0.9717;
    const float WSUM = 1.0 + 4.0 * CORNER + 4.0 * SIDE;
    float sum = sky0;
    float d, s;
    SampleDepthSky(vUV + vec2(-1.0,  0.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += SIDE * s;
    SampleDepthSky(vUV + vec2( 1.0,  0.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += SIDE * s;
    SampleDepthSky(vUV + vec2( 0.0, -1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += SIDE * s;
    SampleDepthSky(vUV + vec2( 0.0,  1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += SIDE * s;
    SampleDepthSky(vUV + vec2(-1.0, -1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += CORNER * s;
    SampleDepthSky(vUV + vec2( 1.0, -1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += CORNER * s;
    SampleDepthSky(vUV + vec2(-1.0,  1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += CORNER * s;
    SampleDepthSky(vUV + vec2( 1.0,  1.0) * invSize, depthSize, depthInv, filterDepth, d, s); sum += CORNER * s;
    return sum / WSUM;
}

void main()
{
    ivec2 depthI = textureSize(uDepth, 0);
    vec2 depthSize = vec2(depthI);
    vec2 depthInv = 1.0 / depthSize;
    vec2 invSize = 1.0 / uSize;
    bool filterDepth = (depthI != ivec2(uSize)) || any(notEqual(uJitterUv, vec2(0.0)));

    float d0, sky0;
    SampleDepthSky(vUV, depthSize, depthInv, filterDepth, d0, sky0);
    float coc0 = DofCoc(d0);

    // Sharp non-sky pixel: DoF keeps full-res colour (and any near-field occluder over it is also non-sky).
    if (sky0 <= 0.0 && coc0 == 0.0)
    {
        frag = 0.0;
        return;
    }

    float c0 = 2.0 * abs(coc0);
    float maxNearR = uFocus.x > uFocus.z && uCoc.x > 0.0
        ? 2.0 * min(uCoc.x * (uFocus.x - uFocus.z), uCoc.y)
        : 0.0;
    bool canNear = maxNearR > 0.25;
    float c1 = clamp(c0 - 0.5, 0.0, 1.0);
    float c2 = clamp(c0 - 1.5, 0.0, 1.0);

    if (c1 <= 0.0 && !canNear)
    {
        frag = sky0;
        return;
    }

    float bgSum = 0.0;
    float bgW = 0.0;
    float fgAcc = 0.0;

    if (c2 > 0.0 || canNear)
    {
        float rad = max(c0, maxNearR);
        if (rad > 0.25)
        {
            float dr = rad / 3.5;
            float invDr = 1.0 / dr;
            float dr2 = dr * dr;
            float minNearR2 = 0.25 * dr2;

            // Center disc contribution (area 0.25 * pi * dr^2).
            if (coc0 < -0.125)
            {
                float w0 = 0.25 / max(1.0, c0 * c0);
                bgSum += sky0 * w0;
                bgW += w0;
            }
            else if (coc0 > 0.125)
            {
                fgAcc += (0.25 * dr2) / max(c0 * c0, minNearR2);
            }

            // Three concentric equal-area rings (6, 12, 18 taps; each tap area = (1/3) * pi * dr^2).
            const float TWO_PI = 6.28318530718;
            for (int ring = 1; ring <= 3; ring++)
            {
                float dist = float(ring) * dr;
                int taps = 6 * ring;
                float stepAngle = TWO_PI / float(taps);
                float baseAngle = float(ring) * 0.25;
                for (int k = 0; k < taps; k++)
                {
                    float ang = baseAngle + float(k) * stepAngle;
                    vec2 off = vec2(cos(ang), sin(ang)) * dist * invSize;
                    float ds, skys;
                    SampleDepthSky(vUV + off, depthSize, depthInv, filterDepth, ds, skys);
                    float cocs = DofCoc(ds);

                    // Far-field gather: reject sharp/near samples when center is far-field so sharp foreground never leaks.
                    if (coc0 <= 0.0)
                    {
                        float farR = -2.0 * cocs;
                        if (cocs < -0.125)
                        {
                            float effFar = coc0 < 0.0 ? min(farR, c0) : farR;
                            float inFar = clamp((effFar - (dist - 0.5 * dr)) * invDr, 0.0, 1.0);
                            if (inFar > 0.0)
                            {
                                float w = (1.0 / 3.0) * inFar / max(1.0, farR * farR);
                                bgSum += skys * w;
                                bgW += w;
                            }
                        }
                    }
                    else if (cocs <= 0.0)
                    {
                        // Background fill behind a blurred near-field object prefers the closest background samples.
                        float w = 1.0 / max(dist * dist, 1.0);
                        bgSum += skys * w;
                        bgW += w;
                    }

                    // Near-field occlusion (near-field geometry always has sky == 0).
                    if (canNear && cocs > 0.125)
                    {
                        float nearR = 2.0 * cocs;
                        float inNear = clamp((nearR - (dist - 0.5 * dr)) * invDr, 0.0, 1.0);
                        if (inNear > 0.0)
                            fgAcc += ((1.0 / 3.0) * dr2 * inNear) / max(nearR * nearR, minNearR2);
                    }
                }
            }
        }
    }

    if (canNear && fgAcc >= 1.0)
    {
        frag = 0.0;
        return;
    }

    float combined = sky0;
    if (c1 > 0.0 && (c2 < 1.0 || bgW <= 0.0))
        combined = mix(combined, Blur3x3(invSize, depthSize, depthInv, filterDepth, sky0), c1);
    if (c2 > 0.0 && bgW > 0.0)
        combined = mix(combined, bgSum / bgW, c2);
    if (canNear && fgAcc > 0.0)
    {
        float fgA = clamp(fgAcc, 0.0, 1.0);
        float fgBlend = fgA * fgA * (3.0 - 2.0 * fgA);
        combined = mix(combined, 0.0, fgBlend);
    }
    frag = clamp(combined, 0.0, 1.0);
}
