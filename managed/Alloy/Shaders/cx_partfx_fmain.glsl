// The hue of a glowing body at `kelvin`, linear, its strongest channel near 1: a fit to the black body's colour in
// display space. How bright it is at that heat is the caller's.
vec3 CxFxHeatHue(float kelvin)
{
    float t = max(kelvin, 1.0), cool = pow(t, -1.5);
    vec3 c = vec3(56100000.0 * cool + 148.0,
                  t > 6500.0 ? 35200000.0 * cool + 184.0 : 100.04 * log(t) - 623.6,
                  194.18 * log(t) - 1448.6);
    return CxLinear(clamp(c / 255.0, 0.0, 1.0));
}

// Three octaves, 0..1.
float CxFxGrain(vec3 p)
{
    float n = CxNoise3D(p) + 0.5 * CxNoise3D(p * 2.03 + 11.7) + 0.25 * CxNoise3D(p * 4.01 + 29.3);
    return clamp(n / 3.5 + 0.5, 0.0, 1.0);
}

// Air of another heat: what stands behind, shifted. The haze layer's draw, over which everything else then goes.
void CxFxBend(vec2 at, vec3 seed)
{
    vec2 screen = gl_FragCoord.xy / vec2(textureSize(uFbColor, 0));
    vec2 c = at * 2.0 - 1.0;
    float share = (1.0 - smoothstep(0.2, 1.0, dot(c, c))) * vColor.a * min(1.0, (1.0 - vFx.x) * 3.0);
    vec3 p = vec3(at * 3.0, vFx.y * 1.5) + seed;
    vec2 turn = vec2(CxNoise3D(p), CxNoise3D(p + vec3(31.7, 11.3, 5.9)));
    vec2 off = turn * share * uFxBody.w * 0.5 * vec2(uProj[0][0], uProj[1][1]) / max(vViewZ, 0.1);
    // a shimmer however near: unbounded, air at the eye's feet would swing the whole view
    off *= smoothstep(1.0, 6.0, vViewZ) / (1.0 + length(off) * 60.0);
    // what stands nearer than the air is not behind it
    if (uSoftOn != 0 && CxSceneViewZ(screen + off) < vViewZ) off = vec2(0.0);
    float a = smoothstep(0.0, 0.05, share);
    frag = vec4(textureLod(uFbColor, screen + off, 0.0).rgb * a, a);
    fragReact = CxReactive(share * 0.1);
}

// What a body at `kelvin` gives off, against 1 at the heat of birth: its hue, dimmer by the fourth power.
vec3 CxFxFire(float kelvin)
{
    float fall = kelvin / uFxHeat.x;
    return CxFxHeatHue(kelvin) * (fall * fall * fall * fall);
}

// The gas at `q`, in radii from the centre: x = how dense, y = how deep in a crease between two lumps, where it is hottest,
// z = how far inside its surface, or below 0 how far outside, about. `swell` is how much of its size it has, `fine` whether
// the small lumps count.
vec3 CxFxGas(vec3 q, float swell, float share, bool fine)
{
    float r = length(q);
    if (r > swell * 1.15) return vec3(0.0, 0.0, swell * 1.08 - r);
    // it rolls as a ring of smoke does: up through the middle, out over the top and down the sides
    float rho = max(length(q.xy), 1e-4);
    vec2 core = vec2(0.55, 0.05) * swell, d = vec2(rho, q.z) - core;
    float turn = 6.2832 * uFxVolume.z * (1.0 - exp(-2.5 * share)) * exp(-dot(d, d) / (0.45 * swell * swell));
    float s = sin(turn), c = cos(turn);
    vec2 from = core + vec2(c * d.x - s * d.y, s * d.x + c * d.y);
    vec3 p = vec3(q.xy / rho * from.x, from.y) * (uFxVolume.y / max(swell, 0.2)) * 0.125;
    p += vFx.z * vec3(0.37, 0.71, 0.13) - vec3(0.0, 0.0, uFxChurn.z * vFx.y * 0.06);

    vec2 wide = textureLod(uFxNoise, p, 0.0).rg * 2.0 - 1.0;
    p += vec3(wide.yx, wide.x) * 0.035;
    vec2 mid = textureLod(uFxNoise, p * 2.3 + 0.31, 0.0).rg * 2.0 - 1.0;
    float lump = min(abs(wide.x) * 1.9, 1.0) * 0.62 + min(abs(mid.x) * 1.9, 1.0) * 0.38, tear = wide.y * 0.6 + mid.y * 0.4;
    if (fine)
    {
        vec2 small = textureLod(uFxNoise, p * 6.1 + 0.77, 0.0).rg * 2.0 - 1.0;
        lump = lump * 0.84 + min(abs(small.x) * 1.9, 1.0) * 0.16;
        tear += small.y * 0.35;
    }
    float within = swell * (0.56 + 0.52 * lump) - r;
    float dense = smoothstep(0.0, 0.10 * swell + 0.01, within);
    if (uFxErode.x > 0.0)
    {
        // it comes apart from the outside in
        float gone = smoothstep(0.3, 1.0, share) * uFxErode.x;
        dense *= smoothstep(gone * 1.5 - 0.25, gone * 1.5 + 0.05, 0.5 + 0.5 * tear + 0.25 * (1.0 - r / swell)) * (1.0 - smoothstep(0.85, 1.0, share) * uFxErode.x);
    }
    return vec3(dense, 1.0 - lump, within);
}

// A particle that is a ball of gas: the way of this pixel through it, step by step, each lit by the sun through what is above
// it, by the room, and by the fire in the middle.
void CxFxBall()
{
    vec3 dir = normalize(vWorld - uEyePos), to = uEyePos - vBall.xyz;
    float b = dot(to, dir), disc = b * b - dot(to, to) + vBall.w * vBall.w;
    if (disc <= 0.0) discard;
    disc = sqrt(disc);
    float near = max(-b - disc, 0.05), far = -b + disc;
    vec2 size = vec2(textureSize(uSceneDepth, 0));
    float along = max(vViewZ / max(distance(vWorld, uEyePos), 1e-4), 1e-3);     // view depth a metre of the way
    // it ends where the scene stands in it: the ball is in the room, not a picture in front of it
    if (uSoftOn != 0) far = min(far, CxSceneViewZ(gl_FragCoord.xy / size) / along);
    if (far <= near) discard;

    float share = vFx.x, swell = uFxVolume.w > 0.0 ? max((1.0 - exp(-uFxVolume.w * share)) / (1.0 - exp(-uFxVolume.w)), 0.12) : 1.0;
    float wide = vBall.w / max(-b, vBall.w) * uProj[1][1] * size.y * 0.5;       // pixels across the radius
    int steps = int(clamp(wide * 0.16, 10.0, 32.0));
    bool fine = wide > 48.0;
    float stride = 2.0 / float(steps), step_ = stride * vBall.w;
    float jitter = fract(52.9829189 * fract(dot(floor(gl_FragCoord.xy), vec2(0.06711056, 0.00583715))));

    bool burns = uFxHeat.x > 0.0 && uFxBody.x > 0.0;
    float kelvin = mix(uFxHeat.x, uFxHeat.y, share), cool = 1.08 - 1.15 * pow(share, 0.6);
    vec3 ember = burns ? CxFxFire(kelvin * mix(0.5, 1.0, clamp(cool, 0.0, 1.0))) * uFxBody.x * smoothstep(1.0, 0.5, share) : vec3(0.0);

    vec3 glow = vec3(0.0), body = vec3(0.0);
    float through = 1.0;
    bool sunlit = dot(vSun, vSun) > 1e-6;
    // far from the surface it strides, along it it creeps: a ray that only grazes a lump would else find it or miss it by chance
    float t = near + step_ * 0.25 * jitter;
    for (int i = 0; i < 2 * steps && t < far && through > 0.02; i++)
    {
        vec3 q = (to + dir * t) / vBall.w;
        vec3 gas = CxFxGas(q, swell, share, fine);
        gas.x *= smoothstep(0.5, 6.0, t);       // thin before the eye, or one who stands in it sees nothing
        float ds = min(clamp(abs(gas.z) * 0.7, 0.3 * stride, gas.z > 0.0 ? stride : 1.0), (far - t) / vBall.w + 1e-4);
        t += ds * vBall.w;
        if (gas.x < 0.004) continue;
        float a = 1.0 - exp(-uFxVolume.x * gas.x * ds), w = through * a;
        through *= 1.0 - a;
        if (w < 0.004) continue;
        // what the sun has to come through, in two steps
        float above = 0.0;
        if (sunlit)
            above = CxFxGas(q + uAreaDir * 0.15, swell, share, false).x * 0.2 + CxFxGas(q + uAreaDir * 0.5, swell, share, false).x * 0.55;
        float open = CxFxGas(q + vec3(0.0, 0.0, 0.22), swell, share, false).x;
        vec3 light = vSun * (0.06 + 0.94 * exp(-uFxVolume.x * 0.28 * above))
                   + vRoom * mix(1.0, 0.35, open) * (0.7 + 0.3 * clamp(q.z / swell, -1.0, 1.0)) * mix(1.15, 0.4, gas.y);
        float r = length(q) / swell;
        if (burns)
        {
            float heat = clamp(cool + 1.05 * (gas.y - 0.45) * (0.7 + 0.8 * share) + 0.12 * (1.0 - gas.x) - 0.15 * share * r, 0.0, 1.0);
            heat *= 1.0 - smoothstep(0.6, 0.97, share);
            glow += w * CxFxFire(kelvin * mix(0.38, 1.0, heat)) * smoothstep(0.02, 0.30, heat);
            light += ember * 0.35 * exp(-2.2 * r) * (1.0 - 0.5 * gas.x);
        }
        body += w * light;
    }

    float held = vColor.a * uFxBody.y;
    vec3 centre = vBall.xyz;
    float mid = max(-b, 0.1) * along;
    glow *= uFxBody.x * vColor.a * (1.0 - CxFogFactor(centre, mid));
    float cover = clamp((1.0 - through) * held, 0.0, 1.0);
    vec3 of = body * uFxSoot.rgb / max(1.0 - through, 1e-3);
    frag = vec4(glow + CxFog(of, centre, mid) * cover, cover);
    fragReact = CxReactive(max(CxReactiveShare(glow, 1.0, true), cover));
}

// Premultiplied into the linear scene: light on top of what covers, so one draw both glows and hides, and the groups go
// back to front with the smoke of every other emitter.
void main()
{
    fragReact = 0.0;
    vec3 seed = vFx.z * vec3(61.7, 113.3, 37.9);
    vec2 cell = vec2(vCell.y - vCell.x, vCell.w - vCell.z);
    vec2 at = (vUv - vCell.xz) / cell;
    if (uFxHaze != 0)
    {
        CxFxBend(at, seed);
        return;
    }
    if (uViz != 0)
    {
        frag = vec4(vec3(0.6, 0.3, 0.1) * 0.35, 0.35);
        return;
    }
    if (uFxVolume.x > 0.0)
    {
        CxFxBall();
        return;
    }

    if (uFxChurn.x > 0.0)
    {
        vec3 p = vec3(at * uFxChurn.y, vFx.y * uFxChurn.z) + seed;
        vec2 stir = vec2(CxNoise3D(p), CxNoise3D(p + vec3(17.3, 41.1, 7.7)));
        // still at the rim, or it would pull in what the frame ends at
        vec2 rim = min(at, 1.0 - at) * 4.0;
        at = clamp(at + stir * uFxChurn.x * clamp(min(rim.x, rim.y), 0.0, 1.0), 0.0, 1.0);
    }
    vec4 texel = texture(uTex, vCell.xz + at * cell);
    if (vFx.w > 0.0) texel = mix(texel, texture(uTex, vNext + at * cell), vFx.w);

    vec3 tone = texel.rgb * vColor.rgb;
    float bright = max(max(tone.r, tone.g), tone.b);
    float over = texel.a * vColor.a;
    float mass = over * (uFxBody.z == 1.0 ? bright : 1.0);

    float keep = 1.0;
    if (uFxErode.x > 0.0)
    {
        float grain = CxFxGrain(vec3(at * uFxErode.y, vFx.y * uFxErode.z) + seed);
        // the thin parts go first
        float stand = 0.65 * grain + 0.35 * clamp(mass, 0.0, 1.0);
        float gone = vFx.x * uFxErode.x * (1.0 + uFxErode.w) - uFxErode.w;
        keep = smoothstep(gone, gone + uFxErode.w, stand);
    }
    if (uSoftOn != 0 && vSoft > 0.0)
    {
        float gap = CxSceneViewZ(gl_FragCoord.xy / vec2(textureSize(uSceneDepth, 0))) - vViewZ;
        float k = clamp(gap * vSoft, 0.0, 1.0);
        keep *= k * k;
    }

    vec3 hue = CxLinear(tone);
    vec3 glow = hue;
    if (uFxHeat.x > 0.0)
    {
        // cooler as it ages and towards its thin parts, and dimmer by the fourth power of that, as a black body is
        float heat = mix(uFxHeat.x, uFxHeat.y, vFx.x) * mix(0.55, 1.0, sqrt(clamp(bright, 0.0, 1.0)));
        glow = CxFxFire(heat) * CxLinear(vec3(bright)).r;
    }
    glow *= over * keep * uFxBody.x;

    float cover = clamp(mass * keep * uFxBody.y, 0.0, 1.0);
    vec3 body = mix(hue, uFxSoot.rgb, uFxSoot.w) * vLight;

    // the fog takes light away and lies over what covers, each by its own share of the pixel
    glow *= 1.0 - CxFogFactor(vWorld, vViewZ);
    frag = vec4(glow + CxFog(body, vWorld, vViewZ) * cover, cover);
    fragReact = CxReactive(max(CxReactiveShare(glow, 1.0, true), cover));
}
