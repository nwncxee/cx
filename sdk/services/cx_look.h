/* cx.look (version 1): per-recipe look lanes a plugin's shader slots read.
 *
 *   const CxLookService* look = host->service(self, "cx.look", 1);
 *
 * Every draw record carries two 32-bit look lanes (CxDraw.leaf.x and .y in the GLSL, as float bits). CX fills them
 * from the part's recipe, a recipe being one model node drawn one way: the classifier the plugin registers is asked
 * once per recipe when its class settles (and again when its diffuse lands), never per draw, and returns the two lanes.
 * CX writes them on lit scenery records only (a creature's, an effect's or an unlit part's record carries 0, 0) and
 * reads nothing in them: the plugin's cx.shader slots (sway, leaf, wlook) decode them. leaf.z is CX's own (the
 * AI-map flag); leaf.w is unused.
 *
 * classifier(): one plugin; only inside cx_plugin_init. 0 on success.
 * reclassify(): asks the classifier again for every recipe and rewrites the records -- call it when a setting the
 *               classifier reads changes. Cold (walks every recipe); call from the game thread (a knob's on_change).
 * up_share(), surface_share(): mesh facts for the recipe being classified (or any live recipe), on demand because they
 *               walk the mesh: the share of its normals within cos_min of +Z, and the share of its faces whose
 *               surfacemat.2da row is a set bit of rows (rows 0..63). 0 for a recipe with no mesh.
 */
#ifndef CX_LOOK_H
#define CX_LOOK_H
#include "../cx_plugin.h"

/* CxLookRecipe.flags */
#define CX_LOOK_LIT          0x0001u /* lit by the scene (no decal/additive txi) */
#define CX_LOOK_WASH         0x0002u /* a wash (blended overlay) part */
#define CX_LOOK_ANIMMESH     0x0004u /* an animated mesh */
#define CX_LOOK_SKINNED      0x0008u /* skinned (also set on a rigged dangly node) */
#define CX_LOOK_DANGLY       0x0010u /* a dangly mesh */
#define CX_LOOK_CONTENT      0x0020u /* drawn by a content pair's own shader */
#define CX_LOOK_EFFECT       0x0040u /* the model is classified as an effect */
#define CX_LOOK_CUTOUT       0x0080u /* Alloy draws it in the alpha-tested cutout class */
#define CX_LOOK_WATER        0x0100u /* Alloy's water stage draws it */
#define CX_LOOK_COV_CUTOUT   0x0200u /* the diffuse measured as a binary cutout */
#define CX_LOOK_COV_BLENDED  0x0400u /* the diffuse measured as graded alpha */
#define CX_LOOK_RIPPLE_TXI   0x0800u /* the diffuse's .txi animates it as arturo ripple water */
#define CX_LOOK_MEAN         0x1000u /* mean[] holds the diffuse's mean colour */

typedef struct CxLookRecipe
{
    uint32_t size;          /* sizeof(CxLookRecipe) as CX built it */
    int32_t recipe;         /* the recipe's index, for up_share / surface_share */
    uint32_t flags;         /* CX_LOOK_* */
    float mean[3];          /* the diffuse's mean linear colour, holes included (CX_LOOK_MEAN) */
    float centre[3];        /* the part's bounding centre, model space */
    float radius;           /* ...and radius */
    float rise;             /* the mesh's height extent (max z - min z), metres */
    const char* texture;    /* the diffuse's resref, UTF-8, never null (valid during the call) */
    const char* node;       /* the model node's name */
    const char* model;      /* the model's resref */
} CxLookRecipe;

typedef void (*CxLookClassify)(void* user, const CxLookRecipe* recipe, uint32_t lanes[2]);

typedef struct CxLookService
{
    uint32_t version, size;
    int32_t (*classifier)(CxPlugin self, CxLookClassify fn, void* user);
    void (*reclassify)(void);
    float (*up_share)(int32_t recipe, float cos_min);
    float (*surface_share)(int32_t recipe, uint64_t rows);
} CxLookService;

#endif
