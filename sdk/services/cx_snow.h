/* cx.snow (version 1): the seams lying snow with real depth reaches inside CX, and the ground it stands on.
 *
 *   const CxSnowService* sn = host->service(self, "cx.snow", 1);
 *
 * What the plugin sets, and CX systems read (any thread, cheap, no allocation):
 *   set_depth(m)            the depth the layer draws at now, metres (0 = none)
 *   set_grass_buried(share) the share of the grass the layer has buried, 0..1: the grass culls that share by rank
 *   provide(fn, user)       answers depth_at(x, y) for any reader: snow standing over a world point, metres. Init only.
 *   depth(), depth_at(x, y) the reads (0 until a plugin sets or provides them)
 *
 * The ground (cold: call when ground_serial() moves, never per frame):
 *   ground_serial()         bumped whenever the area's walkmesh cells change or a new scene starts filing
 *   ground_scene()          the scene filing last, the one the player's area is in
 *   ground_cell()           a walkmesh cell's side, metres (one tile)
 *   ground_cells(out, cap)  every live walkmesh cell of that scene (tile column and row); writes up to cap, returns the count
 *   walk_faces(user, fn)    every face the engine tests a step against, cell by cell, in world space: the cell's
 *                           own walkmesh only, with its surfacemat.2da row; returns the count
 *   tile_tris(user, fn)     every drawn triangle of the scene's tiles, in world space (surface and cell are -1)
 *   focus(xy)               where a view-centred effect centres: the camera's follow target, else the player
 *
 * The footprint field (cold, per footfall):
 *   cx.snow.stride (ctx CxSnowStrideCtx) fires after each new footfall a creature makes.
 *   track_press(gx, gy, depth, now, fx, fy) presses one texel of the footprint field (texel coordinates at
 *     ctx->texels_per_m) to depth 0..1 under the field's own rules, as a print does; 1 when the texel took it.
 *   track_bounds(ax, ay, bx, by, pad, now) widens the field's drawn box over a stamp from a to b.
 */
#ifndef CX_SNOW_H
#define CX_SNOW_H
#include "../cx_plugin.h"

/* One world-space triangle of the ground. */
typedef struct CxSnowTri
{
    float ax, ay, az, bx, by, bz, cx, cy, cz;
    int32_t surface;          /* surfacemat.2da row of a walkmesh face; -1 for a drawn tile triangle */
    int32_t cell_x, cell_y;   /* the walkmesh cell (tile column and row) the face is tested in; -1 for a tile triangle */
} CxSnowTri;

/* One walkmesh cell: its tile column and row. */
typedef struct CxSnowCell
{
    int32_t x, y;
} CxSnowCell;

typedef void (*CxSnowTriFn)(void* user, const CxSnowTri* tri);
typedef float (*CxSnowDepthFn)(void* user, float x, float y);

/* Context of cx.snow.stride: a creature's new footfall. */
typedef struct CxSnowStrideCtx
{
    uint32_t id;          /* the creature */
    int32_t open;         /* 1 under open sky: a print may be pressed */
    int32_t printable;    /* 1 when the footprint field is on and this footfall is in its range of the focus */
    float x, y;           /* the body's position */
    float now;            /* the footprint field's clock, seconds */
    float wide;           /* half-width of the widest foot lobe that came down, metres */
    float span;           /* how far out from the body the widest-set foot reaches, metres (0 for a stand-in stamp) */
    float focus_x, focus_y;
    float texels_per_m;   /* the footprint field's texels per metre */
} CxSnowStrideCtx;

typedef struct CxSnowService
{
    uint32_t version, size;
    void (*set_depth)(float metres);
    void (*set_grass_buried)(float share);
    int32_t (*provide)(CxPlugin self, CxSnowDepthFn fn, void* user);
    float (*depth)(void);
    float (*depth_at)(float x, float y);
    int64_t (*ground_serial)(void);
    uint32_t (*ground_scene)(void);
    float (*ground_cell)(void);
    int32_t (*ground_cells)(CxSnowCell* out, int32_t cap);
    int32_t (*walk_faces)(void* user, CxSnowTriFn fn);
    int32_t (*tile_tris)(void* user, CxSnowTriFn fn);
    void (*focus)(float* xy);
    int32_t (*track_press)(int32_t gx, int32_t gy, float depth, float now, float fx, float fy);
    void (*track_bounds)(float ax, float ay, float bx, float by, float pad, float now);
} CxSnowService;

#endif
