/* cx.pass (version 2): a Vulkan pass of the plugin's own, drawn into the scene at a named point of the frame, and (v2)
 * a compute step of its own over storage images it owns, one of which it may publish for CX's stages to sample.
 *
 *   const CxPassService* ps = host->service(self, "cx.pass", 1);   // draw passes only
 *   const CxPassService* ps = host->service(self, "cx.pass", 2);   // ...and the compute step
 *
 * declare() (init only) names the pass, its insertion point, its program as GLSL text and what of the scene it reads.
 * The text is compiled by CX as its own world stages are: CX libraries are #included by name ("cx_wx_lib.glsl",
 * "cx_pass.glsl", ...), and the program is translated for Vulkan with CX's sampler units. A program that does not
 * build is said once in cx.log and the pass sits the session out.
 *
 * Each frame, at its point, CX calls record(user, rec). Inside it (and only there) the plugin may set its uniforms
 * and issue draws: set(rec, i, x, y, z, w) stages vec4 uniform i (the i-th name in desc->uniforms) for the draws that
 * follow, and draw(rec, n) draws n vertices with no vertex input (a stage builds its geometry from gl_VertexIndex).
 * A record that issues no draw costs nothing more. record runs on the render thread: it must not block and should
 * not allocate. image() hands CX the pass's one data image: CX copies the texels when gen differs from the image it
 * holds and sends them to the device at the next draw, so the plugin may call it every frame with an unchanged gen.
 *
 * Insertion points:
 *   frame.compute          (v2, compute steps only) after the light clusters, before the depth prepass.
 *   after.deferred_lights  after the deferred lights, the sky fog and the coverage layer, ahead of the grass: the
 *                          pass draws into the lit scene colour (RGBA16F) testing and writing the scene depth.
 *
 * Limits of version 1: one pass per plugin per point; triangles, no culling, no blending; up to 16 vec4 uniforms
 * and one 2D data image (on its own sampler, linear, clamped); no G-buffer or normals as sampled inputs.
 */
#ifndef CX_PASS_H
#define CX_PASS_H
#include "../cx_plugin.h"

/* Version 2: the compute step.
 *
 * compute() (init only) declares a step at point "frame.compute": its compute GLSL (CX includes by name, translated as
 * CX's own compute stages are), 1..4 storage images it owns (width, height, format each; created zeroed, or holding
 * what upload() handed for them), up to 16 vec4 uniforms and one vec4 array uniform of up to 64 elements. Each frame,
 * after the light clusters and before the depth prepass (and never in a capture), CX calls the step's record(user, rec);
 * inside it the plugin may set() uniforms, set_array() the array, bind() images to storage slots and dispatch() groups.
 * The stage declares its images as `layout(<format>, binding = <slot>) uniform image2D name;`, slot 0..count-1, with the
 * format qualifier matching the image's (r32f, rg32f, rgba32f); slot i holds image i until bind() says otherwise. A
 * dispatch after one that wrote an image waits on it, so ping-pong steps chain within one record. record runs on the
 * render thread: it must not block or allocate.
 *
 * publish() (init only) names the step's shown image for CX's stages: CX then generates cx_plug_images.glsl with
 *     layout(binding = 28) uniform sampler2D uCxPlugImg_<name>;   #define CX_PLUG_IMAGE_<NAME> uCxPlugImg_<name>
 * which a cx.shader slot (for instance "wake" in the owned water stage) includes and samples, linear and clamped. show()
 * picks which of the step's images that is from this frame on (image 0 until it is called). Before the step first runs,
 * or when its program did not build, the sampler reads zero. Unit 28 is also a draw pass's data image: a pass with an
 * image sampler must not include cx_plug_images.glsl.
 *
 * Limits of version 2: one compute step per plugin, one published image in the whole host, formats R32F, RG32F and
 * RGBA32F, sides up to 2048, up to 4096 groups per axis, no sampled inputs (a sampler in the stage reads zero).
 */
#define CX_PASS_FRAME_COMPUTE "frame.compute"

/* CxPassDesc.inputs */
#define CX_PASS_LIT 0x1 /* CX's lit world terms (camera, sun and shadows, sky, fog, weather, cover, footprint field) and,
                           while lighting is on, the cluster light SSBOs, as CX's own lit stages read them */

/* image() formats */
#define CX_PASS_R32F 1
#define CX_PASS_RG32F 2
#define CX_PASS_RGBA32F 3

/* What record() is handed: the pass and the frame it draws in. */
typedef struct CxPassRec
{
    int32_t pass;           /* the id declare() returned */
    int32_t lit;            /* 1 when the scene is lit this frame (the cluster SSBOs are bound) */
    int32_t width, height;  /* the scene target, pixels */
    float near_z, far_z;    /* the frame's clip planes */
} CxPassRec;

typedef void (*CxPassRecordFn)(void* user, CxPassRec* rec);

typedef struct CxPassDesc
{
    uint32_t size;              /* sizeof(CxPassDesc) */
    const char* name;           /* 1-24 lowercase letters, digits and underscores: the pass's label */
    const char* point;          /* an insertion point above */
    const char* vs;             /* vertex stage GLSL, #version line first */
    const char* fs;             /* fragment stage GLSL */
    int32_t inputs;             /* CX_PASS_* */
    const char* image_sampler;  /* the sampler2D name the stages read the data image through, or NULL */
    const char* const* uniforms;/* vec4 uniform names the plugin sets, index = set()'s i */
    int32_t uniform_count;      /* 0..16 */
    CxPassRecordFn record;
    void* user;
} CxPassDesc;

/* A compute step's storage image (v2). */
typedef struct CxPassImage
{
    int32_t width, height, format; /* format: CX_PASS_R32F, CX_PASS_RG32F or CX_PASS_RGBA32F */
} CxPassImage;

typedef struct CxComputeDesc
{
    uint32_t size;               /* sizeof(CxComputeDesc) */
    const char* name;            /* 1-24 lowercase letters, digits and underscores: the step's label */
    const char* point;           /* CX_PASS_FRAME_COMPUTE */
    const char* cs;              /* compute stage GLSL, #version line first */
    const CxPassImage* images;   /* the step's storage images, index = image id */
    int32_t image_count;         /* 1..4 */
    const char* const* uniforms; /* vec4 uniform names, index = set()'s i */
    int32_t uniform_count;       /* 0..16 */
    const char* array;           /* a `uniform vec4 name[array_len];` set_array() fills, or NULL */
    int32_t array_len;           /* 1..64 when array is set */
    CxPassRecordFn record;       /* called once a frame at the point; rec->pass is the step's id */
    void* user;
} CxComputeDesc;

typedef struct CxPassService
{
    uint32_t version, size;
    /* The pass's id, or negative: -1 bad desc, -2 unknown point, -3 a pass of this plugin already there, -5 after init. */
    int32_t (*declare)(CxPlugin self, const CxPassDesc* desc);
    /* w x h texels of format at texels (tightly packed rows), copied when gen differs from the image CX holds. */
    void (*image)(int32_t pass, int32_t w, int32_t h, int32_t format, const void* texels, int64_t gen);
    void (*set)(CxPassRec* rec, int32_t uniform, float x, float y, float z, float w);
    /* 0 when drawn; negative when outside record, the program is not built, or the frame's uniform room is full. */
    int32_t (*draw)(CxPassRec* rec, int32_t vertices);

    /* ---- version 2: the compute step ---- */
    /* The step's id (in the same space as declare()'s), or negative: -1 bad desc, -2 not frame.compute, -3 a step of
       this plugin already there or the host full, -5 after init. */
    int32_t (*compute)(CxPlugin self, const CxComputeDesc* desc);
    /* image's texels (tightly packed rows, its own size and format), copied when gen differs from the one held and sent
       to the device ahead of the next frame's step. Cold. 0, or -1 for an unknown step, image or NULL texels. */
    int32_t (*upload)(int32_t step, int32_t image, const void* texels, int64_t gen);
    /* Stages count vec4s (4 floats each) of the array uniform for the dispatches that follow; past array_len is cut. */
    int32_t (*set_array)(CxPassRec* rec, const float* vec4s, int32_t count);
    /* Storage slot `slot` holds image `image` for the dispatches that follow. */
    int32_t (*bind)(CxPassRec* rec, int32_t slot, int32_t image);
    /* x by y by z groups of the stage. 0 when recorded; negative outside record, before the program is built, or when
       the frame's uniform room is full. */
    int32_t (*dispatch)(CxPassRec* rec, int32_t x, int32_t y, int32_t z);
    /* Publishes the step's shown image as `name` (1-16 lowercase letters and digits). Init only. 0, or -1 bad name or not
       the plugin's step, -3 another name holds the one place, -5 after init. */
    int32_t (*publish)(CxPlugin self, int32_t step, const char* name);
    /* The image the published name reads from this frame on. */
    int32_t (*show)(CxPassRec* rec, int32_t image);
} CxPassService;

#endif
