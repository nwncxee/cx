/* cx.weather (version 1): CX's weather as it stands, read-only, and the server's shader uniform slots.
 *
 *   const CxWeatherService* wx = host->service(self, "cx.weather", 1);
 *
 * state() copies the weather CX draws now: the precipitation kind and density, the lying amounts shown on the ground,
 * the area wind and the area flags. It is cheap (no allocation, no lock) and may be called on a hot point.
 * Temperature and season are not offered: CX reads no such engine value.
 *
 * scriptable_int(n) / scriptable_float(n) read NWScript's SetShaderUniformInt / SetShaderUniformFloat slot n (1..16)
 * as the client table holds it now; 1 with *out written, 0 when the table is not resolved or n is out of range.
 *
 * Hook points:
 *   cx.weather.surface  ctx CxWeatherSurfaceCtx  once a frame, as CX integrates the lying weather. An AFTER callback
 *                                                 may raise ctx->snow (the cover, 0..1): CX keeps what it leaves there.
 *   cx.weather.edge     ctx CxWeatherEdgeCtx     the lying weather cleared (area edge) or the player placed in an area.
 */
#ifndef CX_WEATHER_H
#define CX_WEATHER_H
#include "../cx_plugin.h"

/* CxWeatherState.kind */
#define CX_WEATHER_NONE 0
#define CX_WEATHER_RAIN 1
#define CX_WEATHER_SNOW 2

/* CxWeatherState.flags */
#define CX_WEATHER_ON 0x1              /* CX draws the weather (weather.enabled and the hooks armed) */
#define CX_WEATHER_INTERIOR 0x2        /* the area is an interior: nothing falls or lies */
#define CX_WEATHER_TILESET_OWN_SNOW 0x4 /* the area's tileset is on weather.snowskip: its tiles carry their own snow, CX lays no cover */

typedef struct CxWeatherState
{
    int32_t kind;       /* CX_WEATHER_* of the area's row */
    int32_t row;        /* the weathertypes.2da row, 0 for none */
    float density;      /* 0..1 as the area set it */
    float wet;          /* the wetness shown on the ground, 0..1 (0 while the weather is off) */
    float snow;         /* the snow cover shown, 0..1 (cover times weather.snow) */
    float ice;          /* how frozen the water shown is, 0..1 */
    float snow_strength;/* weather.snow, the cover knob, 0..1 */
    float wind_x, wind_y; /* the area wind the engine holds */
    int32_t flags;      /* CX_WEATHER_ON | CX_WEATHER_INTERIOR | CX_WEATHER_TILESET_OWN_SNOW */
} CxWeatherState;

/* CxWeatherSurfaceCtx.flags */
#define CX_WEATHER_SURFACE_CLEARED 0x1 /* the weather is off, interior or loading: everything lying was cleared */
#define CX_WEATHER_SURFACE_SNOWING 0x2
#define CX_WEATHER_SURFACE_RAINING 0x4
#define CX_WEATHER_SURFACE_SETTLED 0x8 /* the player arrived into falling snow: what lies there is settled at once */

typedef struct CxWeatherSurfaceCtx
{
    float dt;           /* seconds integrated this frame (capped at 0.25) */
    int32_t flags;      /* CX_WEATHER_SURFACE_* */
    float density;      /* the falling density, 0..1 */
    float melt_per_sec; /* the cover's melt rate now (share a second; faster in rain) */
    float snow;         /* in/out: the cover integrated so far, 0..1; raise it to keep the ground white */
} CxWeatherSurfaceCtx;

/* CxWeatherEdgeCtx.what */
#define CX_WEATHER_EDGE_CLEARED 0 /* the lying weather was cleared at an area edge */
#define CX_WEATHER_EDGE_ARRIVED 1 /* an area load returned, or the player was placed */

typedef struct CxWeatherEdgeCtx
{
    int32_t what;
} CxWeatherEdgeCtx;

typedef struct CxWeatherService
{
    uint32_t version, size;
    void (*state)(CxWeatherState* out);
    int32_t (*scriptable_int)(int32_t slot, int32_t* out);
    int32_t (*scriptable_float)(int32_t slot, float* out);
} CxWeatherService;

#endif
