/* cx.texture (version 1): textures rebuilt as they load -- a model's colour texture replaced by the plugin's pixels (an
 * upscale), and companion maps the plugin derives from a colour texture that has none (normal, height, roughness).
 *
 *   const CxTextureService* tex = host->service(self, "cx.texture", 1);
 *
 * CX decodes, caches and encodes; the plugin only ever sees and writes plain pixels. Three hook points:
 *
 *   cx.texture.offer    (ctx CxTexOffer)  a loader thread, once per load of a texture CX could rebuild: a model's colour
 *                       texture, one cell, not data, not a screen or portrait texture, not a head's PLT. Nothing is
 *                       decoded yet. Hook with CX_BEFORE and set variant nonzero to want an upscale. variant names every
 *                       setting the result depends on: CX keys its disk cache with it, so a cached image answers at once.
 *   cx.texture.upscale  (ctx CxTexWork)   CX's background rebuild thread (never the render or a loader thread), where the
 *                       cache held no image for the offer's variant. Hook with CX_REPLACE: call out(ctx, 0, w, h) for the
 *                       result (2, 3 or 4 times the source each side, in the source's layout) and fill it; set variant
 *                       to what was made if it is not what the offer said (it keys the cache file).
 *   cx.texture.maps     (ctx CxTexWork)   the same thread, for a colour texture a draw wants derived maps of (RGBA8, at
 *                       most 1024 px a side). Hook with CX_REPLACE: out(ctx, CX_TEX_MAP_*, w, h) for each map in maps.
 *
 * A work callback that writes no result fails that texture: set why (static or plugin-owned text, read before the
 * callback's next call) and it is said once in cx.log; the texture keeps its original or a flat map.
 * A draw that binds a derived normal map carries a flag the lit shader reads (leaf.z, cx_plug_ai.glsl's `derived`).
 */
#ifndef CX_TEXTURE_H
#define CX_TEXTURE_H
#include "../cx_plugin.h"

/* A texture's texel layout, in src and in an upscale's result. */
#define CX_TEX_RGBA8 0 /* 4 bytes a texel: r, g, b, a */
#define CX_TEX_PLT 1   /* 2 bytes a texel: intensity, palette layer (armour and clothing); a layer never blends */

/* What CX knows of the texture. */
#define CX_TEX_WRAP 0x1   /* the sampler repeats: a rebuild should tile seamlessly */
#define CX_TEX_CUTOUT 0x2 /* hard coverage: alpha is read as in (>= 128) or out */
#define CX_TEX_ENVMAP 0x4 /* alpha is reflectivity, not coverage */
#define CX_TEX_TGA 0x8    /* read from a TGA (else a DDS, or a PLT) */

/* The derived maps, RGBA8. */
#define CX_TEX_MAP_NORMAL 0x1 /* tangent-space normal, x y z in r g b (0..255 for -1..1), green down the image */
#define CX_TEX_MAP_HEIGHT 0x2 /* height in r, g and b, white at the top */
#define CX_TEX_MAP_ROUGH 0x4  /* roughness in r, g and b */

typedef struct CxTexOffer
{
    const char* resref;
    int32_t kind; /* CX_TEX_RGBA8 or CX_TEX_PLT */
    int32_t width, height;
    uint32_t flags;   /* CX_TEX_WRAP ... */
    uint64_t variant; /* out: 0 leaves the texture as it is */
} CxTexOffer;

typedef struct CxTexWork
{
    const char* resref;
    int32_t kind, width, height;
    uint32_t flags;
    uint32_t maps;        /* cx.texture.maps: the maps wanted (those provide_maps named); 0 on cx.texture.upscale */
    const uint8_t* src;   /* level 0, width x height texels of kind's layout; valid for the callback */
    uint64_t variant;     /* in: the offer's (or provide_maps'); out: what was made */
    const char* note;     /* out: a few words for cx.log, e.g. "AI 4x" */
    const char* why;      /* out: why nothing was made */
    void* host;           /* CX's own; leave it */
} CxTexWork;

typedef struct CxTextureService
{
    uint32_t version, size;
    /* The buffer a work callback writes one result into, owned by CX and valid for the callback: which 0 the upscale
       (width and height the same 2..4 multiple of the source's), or one CX_TEX_MAP_* (1..4096 a side). NULL when
       refused; a second call for the same which replaces the first. */
    uint8_t* (*out)(void* ctx, int32_t which, int32_t width, int32_t height);
    /* The maps this plugin derives (CX_TEX_MAP_*; draws acquire only these) and the variant that keys their cache.
       One plugin. Init only. */
    int32_t (*provide_maps)(CxPlugin self, uint32_t maps, uint64_t variant);
    /* Reads every upscaled texture again on the next game tick, under the plugin's settings as they now are. Any thread. */
    void (*reload)(void);
} CxTextureService;

#endif
