/* NWNCX:EE native plugin interface (ABI 1).
 *
 * A native plugin is a library in its own folder under plugins/, named by its plugin.json ("kind": "native",
 * "library": "<name>.dll"). CX loads it only when the signed index vouches for its exact bytes (or in developer
 * mode), and only when the player has switched the plugin on in the Plugins menu. It then calls the one export
 *
 *     CX_EXPORT int cx_plugin_init(const CxHost* host, CxPlugin self);
 *
 * once, at start, before any engine hook is live. Return 0 to stay loaded; anything else unloads the plugin
 * and the Plugins menu says so. Everything a plugin does goes through the CxHost table it is handed; keep the
 * pointer, it lives as long as the process.
 *
 * Threading: init, knob reads and commands run on the main thread. Hook-point and engine-hook callbacks run
 * on whatever thread fires them (frame points: the main/render thread). A callback on a frame or render
 * point must not block and should not allocate.
 */
#ifndef CX_PLUGIN_H
#define CX_PLUGIN_H

#include <stdint.h>

#ifdef _WIN32
#define CX_EXPORT __declspec(dllexport)
#else
#define CX_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* The ABI this header describes. CX refuses a plugin built against a newer major. */
#define CX_PLUGIN_ABI 1

/* Who is calling: the handle CX passed to cx_plugin_init. */
typedef int32_t CxPlugin;
/* A settings row a plugin declared; read it with the matching knob_get_*. Negative means refused. */
typedef int32_t CxKnob;

/* When a hook-point callback runs relative to the work it wraps. */
enum CxPhase
{
    CX_BEFORE = 0,  /* before the work; return CX_SKIP to skip it (and every replace) */
    CX_AFTER = 1,   /* after the work, or after the replace that stood in for it */
    CX_REPLACE = 2, /* instead of the work; one per point, first come */
};

/* What a CX_BEFORE callback returns. CX_REPLACE and CX_AFTER return values are ignored. */
enum CxVerdict
{
    CX_CONTINUE = 0,
    CX_SKIP = 1,
};

/* A hook-point callback: user is what the plugin registered with, ctx is the point's own context struct. */
typedef int (*CxPointFn)(void* user, void* ctx);
/* A chat command: args after the command word; write up to cap-1 bytes of reply (NUL-terminated) or leave it empty. */
typedef void (*CxCommandFn)(void* user, const char* args, char* reply, int32_t cap);
/* Called when a knob changes value, on the main thread. */
typedef void (*CxKnobChangedFn)(void* user, CxKnob knob);

/* A knob tier: 0 user, 1 advanced, 2 chat only; OR in CX_KNOB_PER_SERVER to keep a value per server address,
   swapped in when the player reaches another server (before area.loaded fires). */
#define CX_KNOB_PER_SERVER 0x100
/* OR into a knob tier to let a server hold the row through cx_policy (key plugin_<id>.<key>), as built-in rows can. */
#define CX_KNOB_SERVER 0x200

/* The built-in points: frame.start, frame.prepresent, frame.postpresent (ctx CxFrameCtx), area.loaded (ctx
   CxAreaCtx). Plugins add their own with point_declare. */

/* Context of area.loaded: the server's address ("a.b.c.d:port"), valid for the callback only. */
typedef struct CxAreaCtx
{
    const char* server;
} CxAreaCtx;

/* Context of the frame.* points: the frame's number since start and the seconds since the last one. */
typedef struct CxFrameCtx
{
    uint64_t frame;
    double dt;
} CxFrameCtx;

typedef struct CxHost
{
    uint32_t abi;  /* CX_PLUGIN_ABI of the host */
    uint32_t size; /* sizeof(CxHost) of the host: a member past it is absent */

    /* Writes one line to cx.log under the plugin's id. */
    void (*log)(CxPlugin self, const char* line);

    /* ---- CX hook points: named seams inside CX (see docs/spec/plugins.md for the list and their ctx) ---- */
    /* Registers fn on a point at a phase. 0 when registered; negative when the point is unknown, a replace is
       already taken, the point is full, or it is called after init. */
    int32_t (*on)(CxPlugin self, const char* point, int32_t phase, CxPointFn fn, void* user);
    /* Declares a point of the plugin's own, "<plugin id>.<name>", for other plugins to hook. Returns its id. */
    int32_t (*point_declare)(CxPlugin self, const char* name);
    /* Fires a declared point: the befores, then the replace or nothing, then the afters. Returns 1 when a
       before skipped or a replace ran, so the caller does not do the work itself. */
    int32_t (*point_fire)(int32_t point, void* ctx);
    int32_t (*point_after)(int32_t point, void* ctx);

    /* ---- engine hooks: any nwmain function CX knows, by its Linux mangled name, on Linux and Windows ---- */
    /* The function's address in this client, or NULL when this build or OS has none. */
    void* (*engine_symbol)(const char* linux_mangled);
    /* Chains detour onto the engine function, highest priority outermost. Returns a slot: call *slot (cast to
       the function's type) to run the next layer, the original at the bottom. NULL when refused. Init only. */
    void** (*engine_hook)(CxPlugin self, const char* linux_mangled, void* detour, int32_t priority);

    /* ---- settings rows in the plugin's group of the Plugins menu, saved in cx.cfg as plugin_<id>.<key> ---- */
    /* key: 1-16 lowercase letters/digits, not ending in "srv". help: one sentence for the panel. tier: see
       CX_KNOB_PER_SERVER. Init only. */
    CxKnob (*knob_toggle)(CxPlugin self, const char* key, const char* label, int32_t def, int32_t tier, const char* help);
    CxKnob (*knob_slider)(CxPlugin self, const char* key, const char* label, float min, float max, float step,
                          float def, int32_t tier, const char* help);
    CxKnob (*knob_int)(CxPlugin self, const char* key, const char* label, int32_t min, int32_t max, int32_t def,
                       int32_t tier, const char* help);
    /* A dropdown over values[0..count): stored as the value, shown by labels[i]. */
    CxKnob (*knob_choice)(CxPlugin self, const char* key, const char* label, const int32_t* values,
                          const char* const* labels, int32_t count, int32_t def, int32_t tier, const char* help);
    CxKnob (*knob_text)(CxPlugin self, const char* key, const char* label, const char* def, int32_t tier,
                        const char* help);
    int32_t (*knob_get_bool)(CxKnob knob);
    float (*knob_get_float)(CxKnob knob);
    int32_t (*knob_get_int)(CxKnob knob);
    /* Copies the text (NUL-terminated, cut at cap-1 bytes); returns its full length in bytes. */
    int32_t (*knob_get_text)(CxKnob knob, char* out, int32_t cap);
    /* Registers fn for every change of knob. Init only. */
    int32_t (*knob_on_change)(CxKnob knob, CxKnobChangedFn fn, void* user);

    /* ---- chat commands: "/name args" typed by the player ---- */
    int32_t (*command)(CxPlugin self, const char* name, const char* help, CxCommandFn fn, void* user);

    /* ---- feature services: the table a named CX service hands out (sdk/services/<name>.h), or NULL when this
       host lacks it or is older than `version`. Each service documents its own hook points and members. ---- */
    const void* (*service)(CxPlugin self, const char* name, uint32_t version);
} CxHost;

/* The one export a plugin defines. */
typedef int (*CxPluginInitFn)(const CxHost* host, CxPlugin self);

#ifdef __cplusplus
}
#endif

#endif /* CX_PLUGIN_H */
