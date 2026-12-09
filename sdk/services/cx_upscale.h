/* cx.upscale (version 1): a temporal upscaler of the plugin's own, offered beside CX's built-in FSR 3.1.
 *
 *   const CxUpscaleService* up = host->service(self, "cx.upscale", 1);
 *   up->register_upscaler(self, "dlss", "DLSS", ready, record, user);
 *
 * Inside cx_plugin_init only. The id (1-16 lowercase letters and digits; not fsr, smaa, off or taa) joins the
 * Anti-aliasing choice (post.aa) under its label. When the player picks it, the world renders at the render scale and
 * the plugin rebuilds it at the display size where FSR would; anywhere the plugin refuses, or is not loaded, FSR 3.1
 * draws instead for the session and the panel says why. Needs the Alloy renderer; use cx.vulkan for the device.
 *
 * ready(user, max_w, max_h, display_w, display_h, why, cap): the sizes the next records use, called on the render
 * thread before the first record and again when they change (CX lets a new size hold for a few frames first). Make
 * or schedule what those sizes need; free what the old sizes used through retire(), since earlier frames may still
 * be on the GPU. Return 0 when ready, CX_UPSCALE_REFUSE (with a reason in why) to stand down for the session.
 *
 * record(user, r, why, cap): records the upscale into r->cmd. HOT PATH, once per frame: no allocation, no lock, no
 * blocking, no submit. The command buffer is recording, outside any render pass, on the graphics queue. color, depth
 * and motion are in VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, output (a storage image) in VK_IMAGE_LAYOUT_GENERAL;
 * leave them in those layouts. The plugin may bind its own pipelines and descriptor sets: CX rebinds its own after.
 * Return 0 when recorded; CX_UPSCALE_REFUSE to stand down for the session (this frame keeps the unscaled colour, the
 * next draws FSR); any other non-zero value is a fault this frame, logged by CX with why.
 *
 * retire(fn, user): fn(user) runs on the render thread once the GPU has finished every frame recorded so far.
 * Render thread only (inside ready or record); it allocates, so call it when sizes change, never every frame.
 */
#ifndef CX_UPSCALE_H
#define CX_UPSCALE_H
#include "../cx_plugin.h"

/* What ready and record return to stand the upscaler down for the session. */
#define CX_UPSCALE_REFUSE (-1)

typedef struct CxUpscaleImage
{
    uint64_t image;  /* VkImage */
    uint64_t view;   /* VkImageView */
    int32_t format;  /* VkFormat */
    uint32_t width, height;
} CxUpscaleImage;

typedef struct CxUpscaleRecord
{
    uint32_t version, size;
    void* cmd;                 /* VkCommandBuffer */
    CxUpscaleImage color;      /* HDR scene colour at render size (the image may be larger: read render_w x render_h) */
    CxUpscaleImage depth;      /* reversed depth (1 near, 0 far) at render size */
    CxUpscaleImage motion;     /* RG16F, render pixels, previous minus current, not jittered */
    CxUpscaleImage output;     /* display size, storage */
    float jitter_x, jitter_y;  /* this frame's sub-pixel jitter in render pixels, FSR 3.1's sign */
    float mv_scale_x, mv_scale_y; /* multiply motion by these for render pixels (1, 1 today) */
    uint32_t render_w, render_h;  /* this frame's render size, within ready's max */
    uint32_t output_w, output_h;  /* the display size */
    float frame_ms;            /* the game's frame delta, at most 100 */
    float near_z, far_z, fov_y;   /* the camera's near and far planes and vertical field of view, as FSR takes them */
    uint32_t reset;            /* 1: a cut or a new area, start the history over */
} CxUpscaleRecord;

typedef int32_t (*CxUpscaleReadyFn)(void* user, int32_t max_w, int32_t max_h, int32_t display_w, int32_t display_h,
                                    char* why, int32_t cap);
typedef int32_t (*CxUpscaleRecordFn)(void* user, const CxUpscaleRecord* r, char* why, int32_t cap);

typedef struct CxUpscaleService
{
    uint32_t version, size;
    /* 0 when registered; negative when the id is malformed, reserved or taken, the host is full, or after init. */
    int32_t (*register_upscaler)(CxPlugin self, const char* id, const char* label, CxUpscaleReadyFn ready,
                                 CxUpscaleRecordFn record, void* user);
    /* 0 when queued; negative off the render thread or with no device. */
    int32_t (*retire)(void (*fn)(void* user), void* user);
} CxUpscaleService;

#endif
