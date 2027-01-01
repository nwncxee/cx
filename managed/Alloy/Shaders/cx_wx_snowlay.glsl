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
/// Supply past a point's need over which the snow stands up to its depth, a good deal less than it takes to close: the lip it
/// ends in is a step that catches the light, where a slope metres wide is not seen at all.
const float CX_SNOW_LIP = 0.045;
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

/// Metres of snow where `full` metres lie at full cover on even ground: deeper in the hollows, out to nothing where the cover
/// ends, and heaped into a low bank on the way down to a swept road. `px` is the metres a pixel takes, 0 where none is asked:
/// the lip is never so narrow that a pixel steps over it, or its slope would come out as stripes.
float CxSnowMetres(float full, float amount, float lie, float holds, float heat, float px)
{
    float margin = CxSnowMargin(CxSnowSupply(amount, holds, heat), lie, 0.0);
    float bank = holds + CX_SNOW_BANK * holds * holds * (1.0 - holds);
    return full * clamp(amount, 0.0, 1.0) * mix(0.35, 1.65, lie) * bank * (1.0 - heat) * smoothstep(0.0, CX_SNOW_LIP + 6.0 * min(px, 0.05), margin);
}
#endif
