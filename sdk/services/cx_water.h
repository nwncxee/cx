/* cx.water (version 1): the weather the area's standing water answers to, and the ice a plugin settles on.
 *
 *   const CxWaterService* w = host->service(self, "cx.water", 1);
 *
 * Hook points (register with host->on during init):
 *   cx.water.tick   ctx CxWaterTick*  once per frame, after CX integrates its surface weather (wet, snow, puddles);
 *                                     main/render thread: do not block, do not allocate.
 *   cx.water.reset  ctx NULL          the area's lying weather was cleared (area change, weather reset).
 *
 * A tick without CX_WATER_ACTIVE means surface weather is off here (weather off, an interior, or the player not yet
 * placed in the area): CX holds wet and snow at 0 then, and so should anything frozen. CX_WATER_SETTLED marks the
 * tick the player arrived into weather already running (weather.arrive): cover snaps to settled rather than growing.
 *
 * The look is the plugin's own GLSL through cx.shader: slot "ice" (the water stage, cx_plug_ice.glsl) and slot
 * "icepaint" (painted water in the lit stage, cx_plug_icepaint.glsl); each file's head comment has their functions.
 * set_ice() only tells CX the amount, for its weather stats line.
 */
#ifndef CX_WATER_H
#define CX_WATER_H
#include "../cx_plugin.h"

#define CX_WATER_ACTIVE 1  /* surface weather runs here */
#define CX_WATER_RAIN 2    /* it is raining */
#define CX_WATER_SNOW 4    /* it is snowing */
#define CX_WATER_SETTLED 8 /* arrived into settled weather this tick */

typedef struct CxWaterTick
{
    float dt;       /* seconds this tick integrates, at most 0.25 */
    int32_t flags;  /* CX_WATER_* */
    float density;  /* the precipitation's density, 0..1 */
    float snow;     /* lying snow cover, 0..1 (a server-held depth folded in), before the player's snow-cover row */
    float melt_sec; /* weather.melt: seconds for lying snow to melt once the fall stops */
    int32_t frame;  /* the render frame */
} CxWaterTick;

typedef struct CxWaterService
{
    uint32_t version, size;
    /* Copies the last tick's weather into out. */
    void (*state)(CxWaterTick* out);
    /* How frozen the area's water is now, 0..1 (clamped); CX reports it, the shader reads the plugin's own param. */
    void (*set_ice)(CxPlugin self, float amount);
    /* The amount last set; 0 after a reset. */
    float (*ice)(void);
} CxWaterService;

#endif
