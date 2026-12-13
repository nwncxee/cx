// Wrappers for engine functions that throw C++ exceptions (DirectPInvoke "cxthunk", linked into cx_managed on both
// OSes). A managed hook may never call such a function itself: the unwind would cross a NativeAOT frame. So funchook
// points the engine here instead, the managed callbacks run and return on either side, and the original is called
// from this C frame, which the unwinder passes through (it has unwind tables and no handler).
// Also the crash report's stamp, which runs where managed code cannot: inside the engine's crash handler.

#define _CRT_SECURE_NO_WARNINGS
#include <stdio.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

/// kiwi::impl::SolverImpl::optimize(Row const&) throws InternalSolverError("The objective is unbounded.").
/// before: NuiSolver on Windows, where optimize inlines substitute. after: NuiLayoutErrors, which reads a failed
/// artificial objective. Either may be null.
typedef void (*cx_optimize_fn)(void *solver, const void *objective);
static cx_optimize_fn cx_optimize_before, cx_optimize_after, cx_optimize_orig;

static void cx_optimize(void *solver, const void *objective)
{
    if (cx_optimize_before) cx_optimize_before(solver, objective);
    cx_optimize_orig(solver, objective);
    if (cx_optimize_after) cx_optimize_after(solver, objective);
}

/// Stores the callbacks and returns the function to hook optimize with.
void *cx_optimize_thunk(cx_optimize_fn before, cx_optimize_fn after)
{
    cx_optimize_before = before;
    cx_optimize_after = after;
    return (void *)cx_optimize;
}

/// Stores the trampoline funchook returned; set before the hooks commit.
void cx_optimize_set_orig(cx_optimize_fn orig)
{
    cx_optimize_orig = orig;
}

/// Pure-Rust NUI Cassowary solver C++ exception-safe thunks for kiwi::impl::SolverImpl's five throwing entry points.
/// Each Rust handler returns one of:
///   0 (HANDLED):         Rust solved and wrote VariableData::m_value; return immediately.
///   1 (CALL_ORIG):       Forward straight to stock C++ SolverImpl.
///   2 (REPLAY_AND_ORIG): Replay active edits, constraints, and suggestions into stock, then run the triggering call
///                        so stock C++ throws natively (preserving NuiLayoutErrors and zero cross-FFI unwinding).
///   3 (CHECK_ORIG):      nui.solvecheck dual-run: call stock and invoke post_check to verify exact numeric parity.
#define CX_KIWI_HANDLED 0
#define CX_KIWI_CALL_ORIG 1
#define CX_KIWI_REPLAY_AND_ORIG 2
#define CX_KIWI_CHECK_ORIG 3

typedef struct {
    const void *var_data;
    double val;
} cx_kiwi_var_val;

typedef struct {
    const cx_kiwi_var_val *edits;
    size_t edit_count;
    const void *const *cns;
    size_t cn_count;
    const cx_kiwi_var_val *sugs;
    size_t sug_count;
} cx_kiwi_replay;

typedef void (*cx_kiwi_ptr_fn)(void *solver, const void *arg);
typedef void (*cx_kiwi_ptr_f64_fn)(void *solver, const void *arg, double val);
typedef int (*cx_kiwi_ptr_cb)(void *solver, const void *arg, cx_kiwi_replay *replay);
typedef int (*cx_kiwi_ptr_f64_cb)(void *solver, const void *arg, double val, cx_kiwi_replay *replay);
typedef void (*cx_kiwi_post_check_cb)(void *solver);

static cx_kiwi_ptr_fn cx_kiwi_add_cn_orig, cx_kiwi_rem_cn_orig, cx_kiwi_rem_edit_orig;
static cx_kiwi_ptr_f64_fn cx_kiwi_add_edit_orig, cx_kiwi_suggest_orig;
static cx_kiwi_ptr_cb cx_kiwi_add_cn_cb, cx_kiwi_rem_cn_cb, cx_kiwi_rem_edit_cb;
static cx_kiwi_ptr_f64_cb cx_kiwi_add_edit_cb, cx_kiwi_suggest_cb;
static cx_kiwi_post_check_cb cx_kiwi_post_check;
/// The solver whose stock addEditVariable/removeEditVariable is running for a CHECK_ORIG (nui.solvecheck) call, so
/// the addConstraint/removeConstraint it issues skip the Rust shadow. A stock throw leaves it set; all it can then do
/// is pass that solver's add/removeConstraint to stock, and the next edit or suggest thunk on the thread clears it.
#ifdef _MSC_VER
static __declspec(thread) void *cx_kiwi_edit_orig_solver = NULL;
#else
static _Thread_local void *cx_kiwi_edit_orig_solver = NULL;
#endif

/// Stock may throw on any replayed item, and then nothing below runs: this frame is unwound without a handler. So
/// the replay keeps no state of its own. Rust dropped the solver into its bypass set before returning
/// REPLAY_AND_ORIG, which is what makes the addConstraint that stock's addEditVariable issues pass straight through
/// (the callback answers CALL_ORIG); the re-entrancy mark is not used here and cannot be left set by a throw.
static void cx_kiwi_run_replay(void *solver, const cx_kiwi_replay *r)
{
    if (!r) return;
    if (cx_kiwi_add_edit_orig)
    {
        for (size_t i = 0; i < r->edit_count; i++)
            cx_kiwi_add_edit_orig(solver, &r->edits[i].var_data, r->edits[i].val);
    }
    if (cx_kiwi_add_cn_orig)
    {
        for (size_t i = 0; i < r->cn_count; i++)
            cx_kiwi_add_cn_orig(solver, &r->cns[i]);
    }
    if (cx_kiwi_suggest_orig)
    {
        for (size_t i = 0; i < r->sug_count; i++)
            cx_kiwi_suggest_orig(solver, &r->sugs[i].var_data, r->sugs[i].val);
    }
}

static void cx_kiwi_add_cn(void *solver, const void *cn)
{
    if ((solver && cx_kiwi_edit_orig_solver == solver) || !cx_kiwi_add_cn_cb)
    {
        if (cx_kiwi_add_cn_orig) cx_kiwi_add_cn_orig(solver, cn);
        return;
    }
    cx_kiwi_replay r = { 0 };
    int rc = cx_kiwi_add_cn_cb(solver, cn, &r);
    if (rc == CX_KIWI_HANDLED) return;
    if (rc == CX_KIWI_REPLAY_AND_ORIG) cx_kiwi_run_replay(solver, &r);
    if (cx_kiwi_add_cn_orig) cx_kiwi_add_cn_orig(solver, cn);
    if (rc == CX_KIWI_CHECK_ORIG && cx_kiwi_post_check) cx_kiwi_post_check(solver);
}

static void cx_kiwi_rem_cn(void *solver, const void *cn)
{
    if ((solver && cx_kiwi_edit_orig_solver == solver) || !cx_kiwi_rem_cn_cb)
    {
        if (cx_kiwi_rem_cn_orig) cx_kiwi_rem_cn_orig(solver, cn);
        return;
    }
    cx_kiwi_replay r = { 0 };
    int rc = cx_kiwi_rem_cn_cb(solver, cn, &r);
    if (rc == CX_KIWI_HANDLED) return;
    if (rc == CX_KIWI_REPLAY_AND_ORIG) cx_kiwi_run_replay(solver, &r);
    if (cx_kiwi_rem_cn_orig) cx_kiwi_rem_cn_orig(solver, cn);
    if (rc == CX_KIWI_CHECK_ORIG && cx_kiwi_post_check) cx_kiwi_post_check(solver);
}

static void cx_kiwi_add_edit(void *solver, const void *var, double strength)
{
    // Clear any stale re-entrancy mark left by a prior C++ exception unwind.
    cx_kiwi_edit_orig_solver = NULL;
    if (!cx_kiwi_add_edit_cb)
    {
        if (cx_kiwi_add_edit_orig) cx_kiwi_add_edit_orig(solver, var, strength);
        return;
    }
    cx_kiwi_replay r = { 0 };
    int rc = cx_kiwi_add_edit_cb(solver, var, strength, &r);
    if (rc == CX_KIWI_HANDLED) return;
    if (rc == CX_KIWI_REPLAY_AND_ORIG) cx_kiwi_run_replay(solver, &r);
    if (rc == CX_KIWI_CHECK_ORIG)
    {
        if (cx_kiwi_add_edit_orig)
        {
            cx_kiwi_edit_orig_solver = solver;
            cx_kiwi_add_edit_orig(solver, var, strength);
            cx_kiwi_edit_orig_solver = NULL;
        }
        if (cx_kiwi_post_check) cx_kiwi_post_check(solver);
        return;
    }
    if (cx_kiwi_add_edit_orig) cx_kiwi_add_edit_orig(solver, var, strength);
}

static void cx_kiwi_rem_edit(void *solver, const void *var)
{
    cx_kiwi_edit_orig_solver = NULL;
    if (!cx_kiwi_rem_edit_cb)
    {
        if (cx_kiwi_rem_edit_orig) cx_kiwi_rem_edit_orig(solver, var);
        return;
    }
    cx_kiwi_replay r = { 0 };
    int rc = cx_kiwi_rem_edit_cb(solver, var, &r);
    if (rc == CX_KIWI_HANDLED) return;
    if (rc == CX_KIWI_REPLAY_AND_ORIG) cx_kiwi_run_replay(solver, &r);
    if (rc == CX_KIWI_CHECK_ORIG)
    {
        if (cx_kiwi_rem_edit_orig)
        {
            cx_kiwi_edit_orig_solver = solver;
            cx_kiwi_rem_edit_orig(solver, var);
            cx_kiwi_edit_orig_solver = NULL;
        }
        if (cx_kiwi_post_check) cx_kiwi_post_check(solver);
        return;
    }
    if (cx_kiwi_rem_edit_orig) cx_kiwi_rem_edit_orig(solver, var);
}

static void cx_kiwi_suggest(void *solver, const void *var, double val)
{
    cx_kiwi_edit_orig_solver = NULL;
    if (!cx_kiwi_suggest_cb)
    {
        if (cx_kiwi_suggest_orig) cx_kiwi_suggest_orig(solver, var, val);
        return;
    }
    cx_kiwi_replay r = { 0 };
    int rc = cx_kiwi_suggest_cb(solver, var, val, &r);
    if (rc == CX_KIWI_HANDLED) return;
    if (rc == CX_KIWI_REPLAY_AND_ORIG) cx_kiwi_run_replay(solver, &r);
    if (cx_kiwi_suggest_orig) cx_kiwi_suggest_orig(solver, var, val);
    if (rc == CX_KIWI_CHECK_ORIG && cx_kiwi_post_check) cx_kiwi_post_check(solver);
}

/// Registers the Rust callbacks; call it after cx_kiwi_set_origs and only when every hook installed. A callback may
/// answer HANDLED or ask for a replay, which needs all five originals, so with any of them missing the callbacks are
/// cleared and 0 is returned: each thunk that was hooked then only forwards to its trampoline.
int cx_kiwi_set_cbs(
    cx_kiwi_ptr_cb add_cn,
    cx_kiwi_ptr_cb rem_cn,
    cx_kiwi_ptr_f64_cb add_edit,
    cx_kiwi_ptr_cb rem_edit,
    cx_kiwi_ptr_f64_cb suggest,
    cx_kiwi_post_check_cb post_check)
{
    if (!cx_kiwi_add_cn_orig || !cx_kiwi_rem_cn_orig || !cx_kiwi_add_edit_orig || !cx_kiwi_rem_edit_orig
        || !cx_kiwi_suggest_orig || !add_cn || !rem_cn || !add_edit || !rem_edit || !suggest)
    {
        cx_kiwi_add_cn_cb = cx_kiwi_rem_cn_cb = cx_kiwi_rem_edit_cb = NULL;
        cx_kiwi_add_edit_cb = cx_kiwi_suggest_cb = NULL;
        cx_kiwi_post_check = NULL;
        return 0;
    }
    cx_kiwi_add_cn_cb = add_cn;
    cx_kiwi_rem_cn_cb = rem_cn;
    cx_kiwi_add_edit_cb = add_edit;
    cx_kiwi_rem_edit_cb = rem_edit;
    cx_kiwi_suggest_cb = suggest;
    cx_kiwi_post_check = post_check;
    return 1;
}

void cx_kiwi_get_thunks(void *out_five[5])
{
    if (!out_five) return;
    out_five[0] = (void *)cx_kiwi_add_cn;
    out_five[1] = (void *)cx_kiwi_rem_cn;
    out_five[2] = (void *)cx_kiwi_add_edit;
    out_five[3] = (void *)cx_kiwi_rem_edit;
    out_five[4] = (void *)cx_kiwi_suggest;
}

/// Stores the trampolines funchook returned, for every thunk that was prepared (null for one that was not), before
/// the hooks commit. Always called, also when the install failed part-way: a hooked thunk without its trampoline
/// would drop the engine's call.
void cx_kiwi_set_origs(void *const orig_five[5])
{
    if (!orig_five) return;
    cx_kiwi_add_cn_orig = (cx_kiwi_ptr_fn)orig_five[0];
    cx_kiwi_rem_cn_orig = (cx_kiwi_ptr_fn)orig_five[1];
    cx_kiwi_add_edit_orig = (cx_kiwi_ptr_f64_fn)orig_five[2];
    cx_kiwi_rem_edit_orig = (cx_kiwi_ptr_fn)orig_five[3];
    cx_kiwi_suggest_orig = (cx_kiwi_ptr_f64_fn)orig_five[4];
}

/// CrashReporter_{Linux,Windows}::ReportCrashToUser(title, text): the engine's crash handler calls it last, after the
/// report file is closed, with text that ends "- The error report file at <path>.nwcrash.txt.". The crashed thread may
/// be a managed one, which cannot re-enter managed code, so the extender's notice is stamped here in C: on top of the
/// report file, and in place of the dialog's Beamdog paragraph.
typedef void (*cx_report_fn)(void *self, const char *title, const char *text);
static cx_report_fn cx_report_orig;
static char cx_report_banner[1024];
static char cx_report_text[0x2000];
static char cx_report_buf[0x10000];

/// Rewrites the report file as the banner followed by the engine's report. Gives up, leaving the file as it was,
/// on anything unexpected: the engine's report matters more than the stamp.
#ifndef _WIN32
static int cx_write_all_fd(int fd, const char *buf, size_t len)
{
    size_t off = 0;
    while (off < len)
    {
        ssize_t n = write(fd, buf + off, len - off);
        if (n < 0)
        {
            if (errno == EINTR) continue;
            return 0;
        }
        if (n == 0) return 0;
        off += (size_t)n;
    }
    return 1;
}
#endif

static void cx_report_stamp(const char *text)
{
    static const char at[] = "- The error report file at ", ext[] = ".nwcrash.txt";
    const char *p = strstr(text, at);
    if (!p) return;
    p += sizeof at - 1;
    const char *end = strstr(p, ext);
    if (!end) return;
    size_t n = (size_t)(end - p) + sizeof ext - 1;
    char path[4096], tmp[4096 + 16];
    if (n >= sizeof path) return;
    memcpy(path, p, n);
    path[n] = 0;
    static const char suffix[] = ".cxtmp";
    if (n + sizeof suffix > sizeof tmp) return;
    memcpy(tmp, path, n);
    memcpy(tmp + n, suffix, sizeof suffix);
#ifdef _WIN32
    HANDLE in = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (in == INVALID_HANDLE_VALUE) return;
    if (GetFileType(in) != FILE_TYPE_DISK) { CloseHandle(in); return; }
    HANDLE out = CreateFileA(tmp, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (out == INVALID_HANDLE_VALUE) { CloseHandle(in); return; }
    static const char hdr[] = "=== NWNCX:EE\n";
    static const char sep[] = "\n\n";
    DWORD written = 0, got = 0;
    BOOL ok = WriteFile(out, hdr, (DWORD)(sizeof hdr - 1), &written, NULL)
           && WriteFile(out, cx_report_banner, (DWORD)strlen(cx_report_banner), &written, NULL)
           && WriteFile(out, sep, (DWORD)(sizeof sep - 1), &written, NULL);
    while (ok && ReadFile(in, cx_report_buf, (DWORD)sizeof cx_report_buf, &got, NULL) && got > 0)
        ok = WriteFile(out, cx_report_buf, got, &written, NULL) && written == got;
    CloseHandle(in);
    CloseHandle(out);
    if (!ok || !MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING)) DeleteFileA(tmp);
#else
    // Async-signal-safe POSIX rewrite: O_NOFOLLOW on source and O_CREAT|O_EXCL|O_NOFOLLOW (0600) on temp file.
    int in = open(path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    if (in < 0) return;
    struct stat st;
    if (fstat(in, &st) != 0 || !S_ISREG(st.st_mode)) { close(in); return; }
    int out = open(tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (out < 0) { close(in); return; }
    static const char hdr[] = "=== NWNCX:EE\n";
    static const char sep[] = "\n\n";
    int ok = cx_write_all_fd(out, hdr, sizeof hdr - 1)
          && cx_write_all_fd(out, cx_report_banner, strlen(cx_report_banner))
          && cx_write_all_fd(out, sep, sizeof sep - 1);
    while (ok)
    {
        ssize_t k = read(in, cx_report_buf, sizeof cx_report_buf);
        if (k < 0) { if (errno == EINTR) continue; ok = 0; break; }
        if (k == 0) break;
        ok = cx_write_all_fd(out, cx_report_buf, (size_t)k);
    }
    close(in);
    if (close(out) != 0) ok = 0;
    if (!ok || rename(tmp, path) != 0) unlink(tmp);
#endif
}

static void cx_report(void *self, const char *title, const char *text)
{
    if (!text) { cx_report_orig(self, title, text); return; }
    cx_report_stamp(text);
    const char *files = strstr(text, "Attach the following files:");
    snprintf(cx_report_text, sizeof cx_report_text, "%s\n\n%s", cx_report_banner, files ? files : text);
    cx_report_orig(self, "NWN:EE crashed with NWNCX:EE loaded", cx_report_text);
}

/// Stores the notice (copied) and returns the function to hook ReportCrashToUser with.
void *cx_report_thunk(const char *banner)
{
    snprintf(cx_report_banner, sizeof cx_report_banner, "%s", banner);
    return (void *)cx_report;
}

/// Stores the trampoline funchook returned; set before the hooks commit.
void cx_report_set_orig(cx_report_fn orig)
{
    cx_report_orig = orig;
}

/// /crashplease: a real access violation in a C frame, so the engine's own handler (SIGSEGV on Linux, its unhandled
/// exception filter on Windows) takes it exactly as it would a genuine crash. Volatile, so the store is not folded
/// into a trap instruction the handler does not catch.
void cx_crash(void)
{
    volatile int *volatile p = 0;
    *p = 0;
}

#ifndef _WIN32
#include <signal.h>
#include <unistd.h>

/// CrashReporter_Linux::InternalCrashHandler(int): the engine's signal handler. It writes the report with stdio and
/// shows a dialog, so a crash during the client's exit (display closed, stdio half torn down) crashes inside it again,
/// and the process then spins or wedges instead of ending. Here a second entry, or any entry once the client is
/// quitting, says so on stderr and ends the process; the first crash of a running client still gets its report.
typedef void (*cx_crash_handler_fn)(int sig);
static cx_crash_handler_fn cx_crash_handler_orig;
static volatile sig_atomic_t cx_crash_depth, cx_quitting;

static void cx_crash_say(const char *what, int sig)
{
    static const char head[] = "NWNCX:EE: signal ", tail[] = " -- the process exits here instead of re-entering the "
                                                            "engine's crash handler\n";
    char num[4] = { (char)('0' + sig / 10 % 10), (char)('0' + sig % 10), ' ', 0 };
    (void)!write(2, head, sizeof head - 1);
    (void)!write(2, sig >= 10 ? num : num + 1, sig >= 10 ? 3 : 2);
    (void)!write(2, what, strlen(what));
    (void)!write(2, tail, sizeof tail - 1);
}

static void cx_crash_handler(int sig)
{
    if (cx_crash_depth++ > 0) { cx_crash_say("inside the crash handler", sig); _exit(128 + sig); }
    if (cx_quitting) { cx_crash_say("while the client was quitting", sig); _exit(128 + sig); }
    cx_crash_handler_orig(sig);
}

void *cx_crash_handler_thunk(void) { return (void *)cx_crash_handler; }

void cx_crash_handler_set_orig(cx_crash_handler_fn orig) { cx_crash_handler_orig = orig; }

/// The client has begun quitting (its window is going): from here a crash ends the process at once.
void cx_crash_quitting(void) { cx_quitting = 1; }
#else
// Windows: the engine crashes through its unhandled-exception filter, not this handler; the managed side never calls these.
void *cx_crash_handler_thunk(void) { return 0; }
void cx_crash_handler_set_orig(void (*orig)(int)) { (void)orig; }
void cx_crash_quitting(void) { }
#endif
