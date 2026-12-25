//=============================================================================
//
// cx_skyengine.glsl
//
// The CX sky engine's dome: a native sky stage the host runs in place of the sky
// (docs/shader-overrides.md, "Native stages, images and passes"), its text embedded
// rather than read from the resource chain. Every value it draws with is the CxSky
// block's (cx_se_block.glsl): the blended sky profile, and the state the engine
// resolves each frame -- where the sun, Selune and the stars stand, the weather,
// the lightning, the comet and the Tears. Drawn with what GL 4.6 gives the host:
//
//   - the air as a real atmosphere (Rayleigh, Mie, ozone; Hillaire's LUTs),
//     so dawn, dusk and the blue hour come from the sun's light through it;
//   - clouds as a volume over a curved planet, marched at half resolution and
//     carried over from frame to frame, lit by the sun or Selune;
//   - HDR: the sun blooms, the moon glows, and both are coloured by the air.
//
// The declarations below are the host's contract: the images this sky keeps on
// the GPU, the compute passes that fill them, in run order, the texel holding
// the colour of its horizon, which the area's fog meets, and the sun's flare,
// the overlay the host adds over the whole frame.
//=============================================================================

#pragma cx_image skyShape   tex3d 128 128 128 rgba8 mips
#pragma cx_image skyDetail  tex3d 128 128 128 rgba8 mips
#pragma cx_image skyGas     tex3d 128 128 128 rgba8 mips
#pragma cx_image skyWeather tex2d 1024 1024 rgba8 mips
#pragma cx_image skyTrans   tex2d 256 64 rgba16f clamp
#pragma cx_image skyMulti   tex2d 32 32 rgba16f clamp
#pragma cx_image skyView    tex2d 256 128 rgba16f
#pragma cx_image skyConst   tex2d 16 1 rgba16f clamp
#pragma cx_image skyPano    tex2d 512 128 rgba16f
#pragma cx_image skyCloudFresh view 4 rgba16f
#pragma cx_image skyCloudFar view 4 r16f
#pragma cx_image skyCloudClock tex2d 1 1 rgba32f clamp
#pragma cx_image skyCloud   view 2 rgba16f history
#pragma cx_image skyLens    view 2 rgba16f
#pragma cx_image skyFlash   view 4 rgba16f
#pragma cx_image skyGround  tex2d 32 33 r32f
#pragma cx_image skyShade   tex2d 256 256 r16f mips clamp
#pragma cx_image skyShafts  view 4 rgba16f
#pragma cx_image skyNebula  view 2 rgba16f clamp
#pragma cx_image skySunSeen tex2d 8 32 rgba32f clamp
#pragma cx_pass once  cx_se_noise   skyShape
#pragma cx_pass once  cx_se_gas     skyGas
#pragma cx_pass once  cx_se_weather skyWeather
#pragma cx_pass frame cx_se_trans   skyTrans
#pragma cx_pass frame cx_se_multi   skyMulti
#pragma cx_pass frame cx_se_view    skyView
#pragma cx_pass frame cx_se_const   skyConst
#pragma cx_pass probe cx_se_pano    skyPano
#pragma cx_pass frame cx_se_cloud   skyCloudFresh
#pragma cx_pass frame cx_se_cloudsun skyCloudFresh
#pragma cx_pass frame cx_se_cloudr  skyCloud
#pragma cx_pass frame cx_se_flash  skyFlash
#pragma cx_pass frame cx_se_ground  skyGround
#pragma cx_pass frame cx_se_shade   skyShade
#pragma cx_pass frame cx_se_shafts  skyShafts
#pragma cx_pass frame cx_se_gasview skyNebula
#pragma cx_pass frame cx_se_lens    skyLens
#pragma cx_fog  skyConst 8 0
#pragma cx_overlay skyLens
#pragma cx_shade skyGround

#include "cx_se_cloudlib.glsl"
#include "cx_se_night.glsl"
#include "cx_se_bodies.glsl"
#include "cx_se_horiz.glsl"
#include "cx_se_motes.glsl"
#include "cx_se_planets.glsl"
#include "cx_se_aurora.glsl"
#include "cx_se_optics.glsl"
#include "cx_se_bank.glsl"

layout(rgba32f) uniform writeonly image2D skySunSeen;   // what of the sun each grid cell shows (cx_se_bodies)

// The depth test BEFORE this stage runs: only a pixel the scene leaves to the sky may stamp skySunSeen, so a cell
// behind a roof, a tree or the player keeps an old stamp and the flare reads it as hidden.
layout(early_fragment_tests) in;
uniform sampler2D skyCloud;     // this frame's view clouds, half resolution
uniform sampler2D skyPano;      // the cloud panorama: probe faces
uniform sampler2D skyNebula;    // the nebulae the camera sees, half resolution (cx_se_gasview)
uniform sampler2D skyFlash;     // the strike's light in this frame's clouds, quarter resolution (cx_se_flash)

// The strike's light, linear: SKY_STRIKE_COL x SKY_FLASH_POWER x LIGHTNING x this (the clouds' lit share is a
// fraction, cx_se_flash); a probe face, which has no skyFlash, sees a glow of the same light round the strike's bearing
// on the cloud it shows, and heat lightning (no cloud to light) is a glow on the horizon at the strike's bearing.
const float LIGHTNING_GAIN = 12.0;
const float LIGHTNING_PROBE = 0.1;
const float LIGHTNING_HEAT = 0.12;

const int NEBULA_PROBE_STEPS = 6;   // the nebula's march in a probe face, which has no skyNebula of its own

/// The strike's light per unit of cloud in the view at `uv`: skyFlash's light over its cover, both averaged over four
/// of its texels each way. Sixteen taps a texel apart weigh every step of its 4 x 4 dither the same, so none of it shows.
float StrikeInCloud(vec2 uv)
{
    vec2 px = 1.0 / vec2(textureSize(skyFlash, 0));
    vec2 sum = vec2(0.0);
    for (int j = 0; j < 4; j++)
    for (int i = 0; i < 4; i++)
        sum += textureLod(skyFlash, uv + (vec2(i, j) - 1.5) * px, 0.0).rg;
    return sum.x / max(sum.y, 0.02 * 16.0);
}

/// `air` (display-linear) with the shafts of light under the clouds (cx_se_shafts) in front of it: four taps over the
/// texels about this pixel, as each marched from its own offset. What a cloud's shadow takes dims the air and keeps its
/// hue, and never puts it out. The main view's only.
uniform sampler2D skyShafts;
vec3 Shafts(vec3 air, float K)
{
    if (SHAFTS <= 0.0 || cxMain != 1)
        return air;
    vec2 uv = gl_FragCoord.xy / vec2(cxView), px = 1.0 / vec2(textureSize(skyShafts, 0));
    vec3 s = K * 0.25 * (textureLod(skyShafts, uv + vec2(-px.x, -px.y), 0.0).rgb + textureLod(skyShafts, uv + vec2(px.x, -px.y), 0.0).rgb
                 + textureLod(skyShafts, uv + vec2(-px.x, px.y), 0.0).rgb + textureLod(skyShafts, uv + px, 0.0).rgb);
    float take = max(-SkyLuma(s), 0.0), has = max(SkyLuma(air), 1e-4);
    return take > 0.0 ? air * (has / (has + take)) : air + s;
}

vec3 StrikeLight(vec3 dir, float clA)
{
    if (SKY_FLASH_POWER <= 0.0 || LIGHTNING <= 0.0)
        return vec3(0.0);
    vec3 lcol = SKY_STRIKE_COL.rgb * (SKY_FLASH_POWER * LIGHTNING * LIGHTNING_GAIN);
    float az = radians(SKY_FLASH_AZIMUTH);
    float bearing = dot(normalize(dir.xy + 1e-5), vec2(sin(az), cos(az)));
    if (SKY_STRIKE.z > 1.5)
    {
        float low = smoothstep(-0.02, 0.01, dir.z) * (1.0 - smoothstep(0.0, 0.12, dir.z));
        return lcol * (LIGHTNING_HEAT * low * pow(max(bearing, 0.0), 40.0));
    }
    if (cxMain == 1)
        return lcol * (StrikeInCloud(gl_FragCoord.xy / vec2(cxView)) * (1.0 - clA));
    return lcol * (LIGHTNING_PROBE * (1.0 - clA) * pow(max(bearing, 0.0), 4.0));
}

// The horizon silhouette's exposure: BORDER_DAY, BORDER_NIGHT, and BORDER_RAIN on a rain-dark day.
// The night's own glow -- airglow and the stars too faint to resolve -- is a night gradient,
// NIGHT_GLOW at half strength on the horizon, with its faint purple wisps (NIGHT_WISP), strongest
// overhead. A night cloud is seen by the stars it puts out, not by its own light: it is the night air in front of
// it, NIGHT_CLOUD_AIR of it, and keeps NIGHT_CLOUD_LIGHT of the light the march gave it -- all of it within
// NIGHT_CLOUD_RIM (rad) of Selune, where her light scatters forward through the cloud into a silver lining.

/// The night's own glow toward `dir`, display space: the gradient, and the wisps drifting with the
/// stars (sampled in the star frame `ds`, a 3D noise -- no pole for them to converge on).
vec3 NightGlow(vec3 dir, vec3 ds)
{
    float up = max(dir.z, 0.0);
    float wisp = textureLod(skyShape, ds * NIGHT_WISP_HDR.x + vec3(0.33, 0.71, 0.19), 0.0).r * 2.0 - 1.0;
    return NIGHT_GLOW * (NIGHT_GLOW_HDR.x / (1.0 + NIGHT_GLOW_HDR.y * up)) + NIGHT_WISP * wisp * (NIGHT_WISP_HDR.y * up);
}

/// Stamp the cell of skySunSeen's grid `grid` whose centre this pixel holds with `seen`, what it lets through of the sun
/// at `S`, `R` rad in radius, and the frame. On screen only: a probe face's sun is not the one in the camera.
void NoteSunSeen(SkyPixel px, vec3 S, float R, int grid, float seen)
{
    if (cxMain != 1 || dot(px.dir, S) < cos(R * 1.2))
        return;
    vec3 side, up;
    SunAxes(S, side, up);
    vec3 d = px.dir / dot(px.dir, S);
    vec2 t = vec2(dot(d, side), dot(d, up)) / tan(R);
    ivec2 ij = ivec2(floor((t * 0.5 + 0.5) * float(SUN_SEEN_GRID)));
    if (any(lessThan(ij, ivec2(0))) || any(greaterThanEqual(ij, ivec2(SUN_SEEN_GRID))))
        return;
    // the pixel nearest the centre, give or take: a cell stamped twice is stamped with the same thing
    if (length(px.dir - SunSeenDir(S, R, side, up, SunSeenCell(ij))) > 0.75 * px.pix)
        return;
    imageStore(skySunSeen, ij + ivec2(0, grid * SUN_SEEN_GRID), vec4(seen, float(cxFrame & 0xFFFF), 0.0, 0.0));
}

/// A silhouette's display colour `albedo` lit by exposure `ex`, warmed by the low sun's
/// `hue` through twilight and faded `airShare` toward `air`.
vec3 SilhouetteLight(vec3 albedo, float ex, vec3 hue, vec3 air, float airShare)
{
    vec3 grey = vec3(SkyLuma(albedo));
    vec3 sil = ApplyColorSpace(max(ex * mix(grey, albedo, ex), 0.0));
    sil *= mix(vec3(1.0), hue, SILHOUETTE_WARM_HDR * SkyTwilight());
    return mix(sil, air, airShare);
}

/// The bank (cx_se_bank) over `col`, thick and thin as it churns by (FOGBANK_CHURN), driven grit streaking it
/// (FOGBANK_GRIT), and the sun a pale glow in it. `a` is how much of what lies behind it hides.
vec3 FogBank(vec3 col, SkyPixel px, vec3 S, vec3 sunEye, float night, out float a)
{
    vec3 dir = px.dir;
    vec2 wind = -CloudFieldToWorld(SKY_CLOUD_LEAN.xy);     // the lean points where the wind comes from
    float along = dot(dir.xy, wind), across = dot(dir.xy, vec2(-wind.y, wind.x));
    float slow = SkyLoopCycles(px.time, 1.0 / 90.0), depth = SkyBankDepth(max(dir.z, 0.0));
    float n = textureLod(skyGas, vec3(0.55 * along - slow, 0.55 * across, 0.8 * dir.z + 0.3 * slow), 1.0).r;
    float n2 = textureLod(skyGas, vec3(1.7 * along - 2.0 * slow, 1.7 * across, 2.1 * dir.z + 0.41), 1.0).b;
    float roll = 0.65 * n + 0.35 * n2;
    depth *= mix(1.0, 0.25 + 2.2 * roll * roll + 0.4 * roll, SkySat(FOGBANK_CHURN));
    float bright = mix(1.0, 0.72 + 0.56 * roll, SkySat(FOGBANK_CHURN));
    if (FOGBANK_GRIT > 0.0)
    {
        // sheets of sand and dust go by on the wind, fast and nearly level
        float gust = fract(SkyLoopCycles(px.time, 0.45));     // it goes in whole turns below, so the wrap never shows
        float s = textureLod(skyGas, vec3(0.35 * along - gust, 2.3 * across, 5.5 * dir.z + 0.7 * n), 0.0).g;
        float s2 = textureLod(skyGas, vec3(0.8 * along - 2.0 * gust, 4.1 * across, 11.0 * dir.z + 0.9 * n), 0.0).g;
        float streak = 0.6 * s + 0.4 * s2;
        depth *= 1.0 + FOGBANK_GRIT * (1.8 * streak - 0.6);
        bright *= 1.0 + 0.7 * FOGBANK_GRIT * (streak - 0.45);
    }
    a = 1.0 - exp(-max(depth, 0.0));
    vec3 lit = SkyBankLight(SkyConst(SKYC_AMBIENT).rgb, sunEye, S.z, px.K) * bright;
    lit += ApplyColorSpace(NIGHT_GLOW * 0.35) * (SkyLuma(ApplyColorSpace(FOGBANK_COL)) * night * bright);
    if (SkySunSent())
        lit += ApplyColorSpace(FOGBANK_COL) * sunEye * (px.K * 0.25 * SkyMiePhase(dot(dir, S), 0.72) * exp(-0.35 * min(depth, 6.0)));
    return mix(col, Shoulder(lit), a);
}

/// The clouds toward `dir`: rgb = their light (exposed), a = what they let through.
vec4 Clouds(vec3 dir)
{
    if (cxMain == 1)
        return SkyCubic(skyCloud, gl_FragCoord.xy / vec2(cxView));
    vec2 uv = SkyPanoUv(dir);
    float h = float(textureSize(skyPano, 0).y);
    uv.y = clamp(uv.y, 0.5 / h, 1.0 - 0.5 / h);
    return textureLod(skyPano, uv, 0.0);
}

void main()
{
    vec4 frame = SkyConst(SKYC_FRAME);
    float dayness = frame.y, starNight = frame.z;
    SkyPixel px;
    px.dir = normalize(vPosWorld.xyz - m_view_inv[3].xyz);
    px.pix = max(length(fwidth(px.dir)), 1e-5);
    px.K = frame.x;
    px.time = SKY_TIME;
    vec3 dir = px.dir;
    float K = px.K;
    vec3 S = SkySunDir();
    float above = smoothstep(0.0, STARS_HORIZON_FADE, dir.z);
    // the night's art comes out in a total eclipse's darkness too (ECLIPSE_DIM)
    float artNight = ECLIPSE > 0.0 ? max(starNight, SkyEclipseNight()) : starNight;

    // the clear air, and the night's own faint glow
    vec3 ds = SkyStarFrame(dir);
    vec3 sky = SkyUnderDeck(SkyViewRadiance(dir)) * K;
    if (starNight > 0.0)
    {
        StarTintsLoad();
        sky += ApplyColorSpace(max(NightGlow(dir, ds), 0.0)) * starNight;
    }
    // the air under clouds with light of their own takes some of it (the fog does too: cx_se_const)
    if (CloudLit())
        sky += SkyLitAir(dir.z) * CLOUDS;
    // and the air low in the sky takes a little of the aurora's light (the fog too)
    if (AURORA > 0.0)
        sky += SkyAuroraAir(dir.z, starNight);

    // a layer the profile leaves out draws nothing: its switch (CLOUDS, STARS, SUNDISC, MOONDISC, BORDERTEXTURE) is 0,
    // and Selune's Tears go with her disc
    vec4 cl = mix(vec4(0.0, 0.0, 0.0, 1.0), Clouds(dir), CLOUDS);
    // night art dies behind cloud faster than the cloud's alpha says (SkyNightArtShow)
    float show = SkyNightArtShow(1.0 - cl.a);

    // the night's point art, behind everything: dimmed by the air near the horizon, in grey -- a night
    // sky reddens nothing, as Selune keeps her silver -- and drowned by a bright sky, faint stars first
    vec3 art = vec3(0.0);
    vec3 extGrey = vec3(SkyLuma(SkyTransmittance(SkyEyeR(), max(dir.z, 0.0))));
    // the nebulae's gas behind them (cx_se_wonders): its dust hides the stars behind it, and it holds more of them
    vec4 neb = vec4(0.0);
    if (NEBULA + GALLEON + COLORSPRAY > 0.0 && dir.z > 0.0)
        neb = cxMain == 1 ? textureLod(skyNebula, gl_FragCoord.xy / vec2(cxView), 0.0)
                          : SkyGas(dir, px.pix, px.time, starNight, NEBULA_PROBE_STEPS);
    float dim = 1.0;    // the starlight a stray's dark leaves
    if (artNight > 0.0)
    {
        if (starNight <= 0.0)
            StarTintsLoad();
        float contrast = 1.0 / (1.0 + STAR_CONTRAST_HDR * SkyLuma(sky));
        float twinkle = mix(STAR_TWINKLE_HDR.x, STAR_TWINKLE_HDR.y, 1.0 - smoothstep(0.0, STAR_TWINKLE_HDR.z, dir.z));
        art += StarField(ds, px, twinkle, 1.0 + NEBULA_STARS * SkySat(1.6 * SkyLuma(neb.rgb))) * (contrast * (1.0 - neb.a));
        // and young ones, big and blue-white, where its hearts burn
        if (NEBULA_HEARTS > 0.0 && neb.b > 0.05)
            art += StarLayer(ds, px, 46.0, 0.7 * SkySat(1.8 * SkyLuma(neb.rgb) - 0.2), 7.0, twinkle, 53u) * (1.0 - neb.a);
        art += Constellations(ds, px);
        if (STRAYS > 0.0)
        {
            vec3 strays = Strays(ds, px, dim);
            art = art * dim + strays;
            dim = mix(1.0, dim, artNight);  // the gas may show by day: the dark comes over it as the stars come out
        }
        art += Comet(ds, px);
        art += Meteors(ds, px);
        art *= extGrey * (above * artNight * STARS);
        // the far-side Tears lie among the stars but are Selune's, a feature of their own (TEARS): a look with no
        // stars keeps them, and one with no moon disc has none
        float tears = TEARS * MOONDISC;
        if (tears > 0.0)
            art += TearsOfSelune(px, false) * extGrey * (above * artNight * tears);
    }
    art += neb.rgb * (extGrey * (above * dim));
    // the comet with its tail among them (cx_se_wonders)
    if (HAIRSTAR > 0.0)
    {
        float hairShow = SkyArtShow(starNight, NEBULAE_DAY) * (1.0 - 0.6 * SkyMoonWash());
        if (hairShow > 0.0)
            art += Hairstar(dir, SkySunSent() ? S : vec3(0.0, 0.0, -1.0), px.pix, px.time) * (extGrey * (above * hairShow));
    }
    // the aurora's curtains in front of them, still behind the clouds (cx_se_aurora)
    if (AURORA > 0.0)
    {
        float auroraShow = mix(artNight, 1.0, SkySat(AURORA_DAY));
        if (auroraShow > 0.0)
            art += Aurora(px) * (extGrey * (above * auroraShow));
    }

    vec3 sun = vec3(0.0);
    float sunHide = 0.0;
    if (SkySunSent())
    {
        if (ECLIPSE > 0.0)
        {
            // an eclipse (cx_se_bodies): the sun's face keeps its own brightness where it still shows (the
            // dimming is the sky's, SkySunIllum), the disc hides it and what lies behind, the corona rings it
            float cover = SkySunCover();
            vec3 face = SkyConst(SKYC_SUN_EYE).rgb * exp2(ECLIPSE_DIM_STOPS * SkyEclipseDark());
            vec4 e = EclipseSun(px, S, face);
            sun = (SunDisc(px, S, face, 1.0 - cover) * (1.0 - e.a) + e.rgb) * SUNDISC;
            sunHide = e.a * SUNDISC;
        }
        else
            sun = SunDisc(px, S, SkyConst(SKYC_SUN_EYE).rgb, 1.0) * SUNDISC;
    }
    vec3 suns = SunMoreAny() ? SunsMore(px) : vec3(0.0);
    // the sun burns through thin cloud, but its wide aureole must not glow through a deck: T^2 keeps the
    // first and kills the second (cl.a is the half-resolution texel's MEAN transmittance)
    float storm = SkyStorm();
    // (a lit cloud's march graded its own scattered light already: CloudMarch)
    vec3 cloud = (CloudLit() ? cl.rgb : ScudGrade(cl.rgb, SkyCover(), storm, starNight)) * CLOUDS;
    if (starNight > 0.0)
        cloud = mix(cloud, cloud * CloudNightKeep(dir) + sky * ((1.0 - cl.a) * NIGHT_CLOUD_AIR), starNight);
    // the storm's strike lighting the clouds (cx_se_flash), or heat lightning on the horizon, under the shoulder
    vec3 col = Shoulder(Shafts(sky * cl.a + cloud, K) + StrikeLight(dir, cl.a)) + (sun + suns) * (cl.a * cl.a) + art * (show * (1.0 - sunHide));

    // rings and mock lights in high ice and thin cloud (cx_se_optics)
    if (HALO + HALO_DOGS + HALO_PILLAR + CORONA > 0.0)
        col += SkyOptics(dir, S, SkyConst(SKYC_SUN_EYE).rgb, cl.a, starNight);

    float planetHide = 0.0;
    if (PlanetsAny())
        col = Planets(col, px, S, sky, show, 1.0 - starNight, sun + suns, planetHide);
    if (MOON2 + MOON3 + MOON4 > 0.0)
        col = MoonsMore(col, px, S, sky, show, 1.0 - starNight, suns);
    // Selune: opaque, so she occults the stars and, in an eclipse, the sun
    if (MOONDISC > 0.0)
        col = mix(col, Moon(col, px, S, sky, show, 1.0 - starNight, suns), MOONDISC);

    // the near-side Tears cross in front of her disc
    if (starNight > 0.0 && TEARS * MOONDISC > 0.0)
        col += TearsOfSelune(px, true) * starNight * above * show * extGrey * (TEARS * MOONDISC);

    // the horizon over everything, exposed by the hour and the weather, lit by the hour: the painted silhouette
    // (cx_se_horiz), its foot misted toward the clear air
    float ex = mix(BORDER_NIGHT, mix(BORDER_DAY, BORDER_RAIN, SkyCover()), dayness);
    vec3 sunEye = SkyConst(SKYC_SUN_EYE).rgb;
    vec3 hue = sunEye / max(max(sunEye.r, max(sunEye.g, sunEye.b)), 1e-4);
    vec3 horizonAir = SkyUnderDeck(SkyConst(SKYC_HORIZON).rgb) * K;
    float horizonShare = HORIZON_MIST_HDR.x * SkySat(SkyMieScale() - 1.0) + HORIZON_MIST_HDR.y;
    float paintA = 0.0;
    for (int i = HORIZON_ROWS - 1; i >= 0; i--)
    {
        SkyHorizonLook row = SkyHorizonRowAt(i);
        if (row.kind == HORIZON_KIND_NONE)
            continue;
        vec2 painted = SkyHorizonRow(dir, row, i);
        float a = painted.x * BORDERTEXTURE;
        vec3 lit = SilhouetteLight(row.colour, ex, hue, horizonAir, horizonShare);
        col = mix(col, mix(lit, Shoulder(sky), painted.y), a);
        paintA = 1.0 - (1.0 - paintA) * (1.0 - a);
    }
    // the bow stands in the rain, nearer than any of it
    col = SkyRainbow(col, dir, S, sunEye, dayness);
    // and a bank of fog or dust nearer still
    if (FOGBANK > 0.0)
    {
        float bankA;
        col = FogBank(col, px, S, sunEye, starNight, bankA);
        paintA = 1.0 - (1.0 - paintA) * (1.0 - bankA);
    }
    NoteSunSeen(px, S, SUN_ANG_RADIUS, 0, (1.0 - paintA) * cl.a * cl.a * (SkySunSent() ? SUNDISC : 0.0) * (1.0 - sunHide) * (1.0 - planetHide));
    if (SunMoreAny())
        for (int i = 0; i < SUN_MORE; i++)
            if (SunMoreGain(i) > 0.0)
                NoteSunSeen(px, SunMoreDir(i), SunMoreRadius(i), i + 1, (1.0 - paintA) * cl.a * cl.a * (1.0 - planetHide));

    // motes drifting in the air in front of it all (cx_se_motes): the main view's only, nothing at MOTES 0
    if (MOTES > 0.0 && cxMain == 1)
        col = Motes(px, col, S, starNight);

    // linear HDR out (CX_NATIVE). Write gl_FragColor so the host routes it to CxVanOut; writing FragmentColor
    // alone leaves CxVanOut black.
    gl_FragColor = vec4(col, 1.0);
}