#ifndef CX_WX_SNOWLAY
#define CX_WX_SNOWLAY
// How much snow lies at a point, the one answer the lit ground, the near snow surface and the grass share. Snow fills the
// hollows first and the wind-scoured crests last, so every point has a supply it needs before any stays, and cover is that
// need measured against what fell there. Pure functions: the caller brings the map's values, the noise and the cover.

/// The supply at which the most scoured point on open, level ground goes under. Below 1, so full cover leaves none bare.
const float CX_SNOW_LAST = 0.8;
/// Supply past a point's need over which its snow closes from the first lumps to a whole cover.
const float CX_SNOW_EDGE = 0.09;
/// Supply past a point's need up to which the snow is thin enough to lie as lumps.
const float CX_SNOW_FRINGE = 0.18;
/// Snow stands up off the ground only where the ground is already white all over: it rises to its depth between these shares
/// of the supply that closes its cover.
const vec2 CX_SNOW_RISE = vec2(1.0, 2.2);
/// How much faster than what the ground holds the snow left on it goes: a swept road keeps some in its ruts and no more.
const float CX_SNOW_ROAD_CLEARS = 1.5;
/// How high the swept-up bank beside a road stands over the snow behind it, as its cubic's weight: about a quarter more.
const float CX_SNOW_BANK = 3.6;

/// How deep snow lies for its surroundings, 0 scoured .. 1 a full hollow: the drift pattern, broken up by the broad and the
/// medium noise. `vary` 0..1 is how much the noise does.
float CxSnowLie(float drift, float nBroad, float nMed, float vary)
{
    return clamp(drift + ((nBroad - 0.5) * 0.8 + (nMed - 0.5) * 0.45) * mix(0.4, 1.6, vary), 0.0, 1.0);
}

/// What is left of cover `amount` (shelter and slope already taken off) on ground that holds it so well and melts it so much.
float CxSnowSupply(float amount, float holds, float heat)
{
    return clamp(amount, 0.0, 1.0) * pow(clamp(holds, 0.0, 1.0), CX_SNOW_ROAD_CLEARS) * (1.0 - heat);
}

/// The supply past what the point needs: over 0 snow stays. `rough` raises the need of what stands proud of the surface.
float CxSnowMargin(float supply, float lie, float rough)
{
    return supply - CX_SNOW_LAST * pow(clamp(1.0 - lie + rough, 0.0, 1.0), 1.2);
}

/// Share of its depth the snow stands at `margin`. What draws it flat and what gives it a height both go by this one, so that the
/// light falls on the slope that is there.
float CxSnowRise(float margin) { return smoothstep(CX_SNOW_RISE.x, CX_SNOW_RISE.y, margin / CX_SNOW_EDGE); }

/// Metres of snow where `full` metres lie at full cover on even ground: deeper in the hollows, out to nothing where the cover
/// ends, and heaped into a low bank on the way down to a swept road.
float CxSnowMetres(float full, float amount, float lie, float holds, float heat)
{
    float margin = CxSnowMargin(CxSnowSupply(amount, holds, heat), lie, 0.0);
    float bank = holds + CX_SNOW_BANK * holds * holds * (1.0 - holds);
    return full * clamp(amount, 0.0, 1.0) * mix(0.35, 1.65, lie) * bank * (1.0 - heat) * CxSnowRise(margin);
}
#endif
