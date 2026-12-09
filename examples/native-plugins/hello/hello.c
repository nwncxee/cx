/* The smallest native plugin: a settings row, a chat command, a frame hook and an engine hook.
 * Build (Windows, from the repo root, clang-cl):
 *   clang-cl -LD -O2 -Isdk examples/native-plugins/hello/hello.c -Fe:hello.dll
 */
#include <stdio.h>
#include "cx_plugin.h"

static const CxHost* host;
static CxPlugin me;
static CxKnob greet;
static unsigned long long frames;
static void** gain_focus_next;

/* frame.postpresent: count frames, cheaply */
static int on_frame(void* user, void* ctx)
{
    (void)user;
    frames = ((const CxFrameCtx*)ctx)->frame;
    return CX_CONTINUE;
}

/* area.loaded: say hello on each area when the row is on */
static int on_area(void* user, void* ctx)
{
    (void)user;
    if (host->knob_get_bool(greet))
    {
        char line[160];
        snprintf(line, sizeof line, "area loaded on %s after %llu frames", ((const CxAreaCtx*)ctx)->server, frames);
        host->log(me, line);
    }
    return CX_CONTINUE;
}

/* /hello: reply with the frame count */
static void on_hello(void* user, const char* args, char* reply, int32_t cap)
{
    (void)user;
    snprintf(reply, (size_t)cap, "hello from a native plugin (frame %llu, args '%s')", frames, args);
}

/* CClientExoApp::OnGainFocus: a before-hook on the engine, then the next layer */
static void on_gain_focus(void* app)
{
    host->log(me, "the game window gained focus");
    ((void (*)(void*))*gain_focus_next)(app);
}

CX_EXPORT int cx_plugin_init(const CxHost* h, CxPlugin self)
{
    if (h->abi < CX_PLUGIN_ABI) return 1;
    host = h;
    me = self;
    greet = h->knob_toggle(self, "greet", "Log each area load", 1, 0, "Writes a line to cx.log each time an area loads.");
    h->on(self, "frame.postpresent", CX_AFTER, on_frame, 0);
    h->on(self, "area.loaded", CX_AFTER, on_area, 0);
    h->command(self, "hello", "Answers from the hello plugin.", on_hello, 0);
    /* Windows has no anchor for this symbol (it skips there); NULL is not an error */
    gain_focus_next = h->engine_hook(self, "_ZN13CClientExoApp11OnGainFocusEv", (void*)on_gain_focus, 0);
    h->log(self, gain_focus_next ? "loaded, focus hook live" : "loaded, no focus hook on this build");
    return 0;
}
