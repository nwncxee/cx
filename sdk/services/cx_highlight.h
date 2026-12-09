/* cx.highlight (version 1): the area's trigger prisms, and the outlines CX tints over the frame.
 *
 *   const CxHighlightService* hl = host->service(self, "cx.highlight", 1);
 *
 * CX keeps a copy of every trigger prism the game creates (AurPartTriggerCreate), with the highlight state the game
 * sets on it: whether it is in the engine's highlight bucket, its colour (alpha 0 unless the cursor is on it) and how
 * far the highlight reaches above and below the outline. CX also tells an area transition from another trigger by
 * the client's own trigger object.
 *
 * Hook point "cx.highlight.frame" (ctx CxHighlightFrameCtx) fires once per world frame on the game thread, before
 * the frame is drawn. Its work is the stock client's choice: every trigger the game lit, in the colour it set. A
 * CX_REPLACE (or a CX_BEFORE returning CX_SKIP) stages the frame's outlines itself with submit()/submit_outline();
 * a CX_AFTER adds to what the work staged. submit and submit_outline work only inside that point.
 *
 * Caps: 32 outlines and 2048 outline points per frame; past either the rest go unlit for the frame.
 */
#ifndef CX_HIGHLIGHT_H
#define CX_HIGHLIGHT_H
#include "../cx_plugin.h"

/* CxHighlightTrigger.flags */
#define CX_HIGHLIGHT_LIT 0x1        /* the game's highlight switch is on for it */
#define CX_HIGHLIGHT_HALF 0x2       /* the game asked for its half-height prism; with LIT: the engine's highlight bucket */
#define CX_HIGHLIGHT_WORLD 0x4      /* it belongs to a world scene (not a portrait or preview) */
#define CX_HIGHLIGHT_TRANSITION 0x8 /* its trigger is an area transition, not a trap */
#define CX_HIGHLIGHT_GENERIC 0x10   /* its trigger is known to be something else; neither flag: not yet known */

/* Context of cx.highlight.frame. */
typedef struct CxHighlightFrameCtx
{
    int32_t triggers; /* prisms listed this frame: valid indices are 0..triggers-1 */
} CxHighlightFrameCtx;

/* One prism, as get() fills it. */
typedef struct CxHighlightTrigger
{
    uint32_t flags;
    int32_t points;      /* outline points; outline() copies them */
    float r, g, b, a;    /* the colour the game set; a is 0 unless the cursor is on it */
    float height;        /* metres the highlight reaches above and below the outline */
    float min_x, min_y, min_z, max_x, max_y, max_z; /* the prism's box, world metres */
} CxHighlightTrigger;

typedef struct CxHighlightService
{
    uint32_t version, size;
    /* Prisms listed now. Game thread. */
    int32_t (*count)(void);
    /* Fills *out for prism index: 0, or -1 when index is out of range. An unknown transition is asked about again at
       most once a second. Game thread. */
    int32_t (*get)(int32_t index, CxHighlightTrigger* out);
    /* Copies up to cap outline points (x, y, z each) into xyz; returns how many the outline has, or -1. */
    int32_t (*outline)(int32_t index, float* xyz, int32_t cap);
    /* Stages prism index's own outline in (r, g, b, a), reaching height metres above and below it. 0 when staged;
       -1 bad index or outside cx.highlight.frame; -2 a cap is full; -3 the outline has under three points. */
    int32_t (*submit)(int32_t index, float r, float g, float b, float a, float height);
    /* Stages an outline of the plugin's own: count points (x, y, z each, world metres). Returns as submit. */
    int32_t (*submit_outline)(const float* xyz, int32_t count, float r, float g, float b, float a, float height);
    /* Outlines staged so far this frame. */
    int32_t (*staged)(void);
} CxHighlightService;

#endif
