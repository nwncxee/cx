/* cx.bake (version 1): one plugin's say in the lightmap bake.
 *
 *   const CxBakeService* bk = host->service(self, "cx.bake", 1);
 *
 * claim() makes the caller the bake's one owner (inside cx_plugin_init only; another plugin then gets -4). The owner
 * sets a vec4 the bake's fragment stage reads as uBakePlug, handed to the cx_plug_bake.glsl slot's functions (spliced
 * through cx.shader; the bake draws through its own uniforms, not uCxPlug), and a 64-bit look value, for anything
 * else its bake output depends on (its GLSL's version, say). Both fold into the bake cache key: a change re-bakes the
 * area. With no owner nothing folds, and the keys are CX's own. Setters are cheap (no allocation) and return 0, or
 * -4 when the caller is not the owner.
 */
#ifndef CX_BAKE_H
#define CX_BAKE_H
#include "../cx_plugin.h"

typedef struct CxBakeService
{
    uint32_t version, size;
    int32_t (*claim)(CxPlugin self);
    int32_t (*set_param)(CxPlugin self, float x, float y, float z, float w);
    int32_t (*set_key)(CxPlugin self, uint64_t key);
} CxBakeService;

#endif
