using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

[InlineArray(NuiHit.TokenCap)]
internal struct NuiTokenBuf { private byte _e; }

[InlineArray(NuiHit.ImageCap)]
internal struct NuiImageBuf { private byte _e; }

/// <summary>
/// The NUI element under the pointer: which one (<see cref="Element"/>, with its server <see cref="Token"/> when it
/// declared a JSON <c>id</c>), which list row (<see cref="Row"/>, -1 outside a list), where it is on screen, and the
/// <see cref="Image"/> name when it drew one. Layout matches Rust <c>cx_core::nui_hit::NuiHit</c> (208 bytes).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct NuiHit
{
    internal const int TokenCap = 64, ImageCap = 96;

    public IntPtr Window, Element;
    public int Row;
    public float X, Y, W, H;
    internal int TokenLen, ImageLen;
    internal NuiTokenBuf TokenBytes;
    internal NuiImageBuf ImageBytes;

    public readonly bool Contains(float px, float py) => NuiHitTest.Contains(X, Y, W, H, px, py);
}

internal static class NuiHitSpans
{
    public static ReadOnlySpan<byte> Token(this in NuiHit h) => ((ReadOnlySpan<byte>)h.TokenBytes)[..h.TokenLen];
    public static ReadOnlySpan<byte> Image(this in NuiHit h) => ((ReadOnlySpan<byte>)h.ImageBytes)[..h.ImageLen];
    internal static Span<byte> TokenBuffer(this ref NuiHit h) => h.TokenBytes;
    internal static Span<byte> ImageBuffer(this ref NuiHit h) => h.ImageBytes;
}

/// <summary>
/// NUI pointer hit-test facade backed by <c>cx_host::services::nui_hit_test</c>.
/// </summary>
internal static unsafe class NuiHitTest
{
    private const int NkWindowNameBytes = 64;

    internal static bool Armed => RustHost.NuiHitArmed;

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _ = (log, NuiKnobs.HitDebug);
        RustHost.NuiHitInit(hooks);
    }

    internal static int ResrefLength(ReadOnlySpan<byte> key)
    {
        fixed (byte* kp = key)
            return RustHost.NuiHitResrefLength(kp, key.Length);
    }

    internal static void Begin() => RustHost.NuiHitBegin();
    internal static void WatchTopWindow() => RustHost.NuiHitWatchTopWindow();
    internal static void StopWatching() => RustHost.NuiHitStopWatching();
    internal static bool TakeWindowGone() => RustHost.NuiHitTakeWindowGone();

    /// <summary>Starts or stops noting, each frame, which server window the pointer is over.</summary>
    internal static void FollowPointer(bool on) => RustHost.NuiHitFollowPointer(on);

    /// <summary>The id of the server window the pointer is over, empty over none; null while no frame was drawn since
    /// <see cref="FollowPointer"/> started. An id over 51 bytes is cut there, as nuklear holds no more of it.</summary>
    internal static string? PointedWindow()
    {
        Span<byte> id = stackalloc byte[NuiHit.TokenCap];
        int n = RustHost.NuiHitPointedWindow(id);
        return n < 0 ? null : Encoding.UTF8.GetString(id[..n]);
    }

    internal static bool TryGet(out NuiHit hit)
    {
        NuiHit tmp = default;
        bool ok = RustHost.NuiHitTryGet(&tmp);
        hit = tmp;
        return ok;
    }

    internal static bool TryGetCurrent(out NuiHit hit)
    {
        NuiHit tmp = default;
        bool ok = RustHost.NuiHitTryGetCurrent(&tmp);
        hit = tmp;
        return ok;
    }

    internal static bool Contains(float x, float y, float w, float h, float px, float py) => RustHost.NuiHitContains(x, y, w, h, px, py);
    internal static bool OverCurrent(IntPtr ctx) => RustHost.NuiHitOverCurrent(ctx);

    internal static bool Inside(IntPtr ctx, in NuiNuklear.Box b)
    {
        RustNuiWidgetBox rb = NuiNuklear.FromBox(in b);
        return RustHost.NuiHitInside(ctx, in rb);
    }

    internal static bool CoveredAbove(IntPtr ctx, float mx, float my) => RustHost.NuiHitCoveredAbove(ctx, mx, my);

    internal static void Record(IntPtr element, in NuiNuklear.Box b)
    {
        RustNuiWidgetBox rb = NuiNuklear.FromBox(in b);
        RustHost.NuiHitRecord(element, in rb);
    }

    internal static int ResolveId(IntPtr window, IntPtr element, Span<byte> dst)
    {
        fixed (byte* dp = dst)
            return RustHost.NuiHitResolveId(window, element, dp, dst.Length);
    }

    internal static string Status()
    {
        if (!Armed) return "The pointer's NUI element is not tracked (see cx.log).";
        string now = TryGet(out NuiHit h) ? $"\"{Encoding.UTF8.GetString(h.Token())}\" row {h.Row} at {h.X:0.#},{h.Y:0.#} {h.W:0.#}x{h.H:0.#}" : "none";
        return $"Under the pointer: {now}.";
    }

    /// <summary>Off-device verification exercising Rust <c>nui_widget</c> and <c>nui_hit_test</c> directly.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        if (EngineLayout.NuiIdsHead == 0 || EngineLayout.NuiIdNodeElement == 0 || EngineLayout.NuiLayoutableNoPush == 0)
        {
            check.Skip("no NUI layout rows for this build");
            return;
        }
        const int Size = 0x8000;  // not-an-offset: the fake nuklear/NUI memory is this big
        using var scratch = new NuiScratch();
        byte* mem = (byte*)scratch.Block(Size);
        IntPtr ctx = (IntPtr)mem, win = scratch.Block(0x400), panel = scratch.Block(0x400), above = scratch.Block(0x400);
        IntPtr widget = scratch.Block(0x400), map = scratch.Block(0x800);
        int row = 7;
        nint ctxCell = ctx;
        nint snap = RustHost.NuiHitScBegin(map, &row, &ctxCell);
        try
        {
            uint* scrollX = (uint*)scratch.Block(8), scrollY = (uint*)scratch.Block(8);
            var pn = new NkPanel(panel);
            *scrollX = 3; *scrollY = 4;
            new NkContext(ctx).Current = win;
            new NkWindow(win).Layout = panel;
            new NkWindow(win).Next = above;
            pn.OffsetX = (IntPtr)scrollX;
            pn.OffsetY = (IntPtr)scrollY;
            pn.AtX = 10; pn.AtY = 20;
            pn.RowType = 6;
            Span<float> clip = pn.Clip;
            clip[0] = 0; clip[1] = 0; clip[2] = 200; clip[3] = 300;
            Span<float> item = pn.RowItem;
            item[0] = 5; item[1] = 6; item[2] = 100; item[3] = 20;

            bool got = NuiNuklear.TryBox(widget, ctx, out var box);
            check.Expect(got && box.X == 12 && box.Y == 22 && box.W == 100 && box.H == 20 && box.Left == 15, "a panel at 10,20, item 5,6 100x20, scrolled 3,4 is the rectangle 12,22 100x20");
            new Nui__Layout__Layoutable(widget).NoPush = 1;
            check.Expect(!NuiNuklear.TryBox(widget, ctx, out _), "a child the parent did not push has no rectangle");
            new Nui__Layout__Layoutable(widget).NoPush = 0;
            pn.RowType = 0;
            check.Expect(!NuiNuklear.TryBox(widget, ctx, out _), "a panel outside a free-space row has no rectangle");
            pn.RowType = 6;

            void Mouse(float x, float y) { Span<float> m = new NkContext(ctx).MousePos; m[0] = x; m[1] = y; }
            Span<float> wb = new NkWindow(win).Bounds;
            wb[0] = 0; wb[1] = 0; wb[2] = 220; wb[3] = 320;
            Mouse(50, 30);
            check.Expect(Inside(ctx, in box), "a point inside the rectangle and the clip hits");
            Mouse(112, 30);
            check.Expect(!Inside(ctx, in box), "the right edge is exclusive");
            Mouse(11.9f, 30);
            check.Expect(!Inside(ctx, in box), "left of the rectangle misses");
            var scrolledOut = box;
            scrolledOut.X = 250;
            Mouse(260, 30);
            check.Expect(!Inside(ctx, in scrolledOut), "a rectangle the panel clips away never hits");
            Mouse(230, 30);
            check.Expect(!OverCurrent(ctx), "a point outside the current window is not over it");

            Mouse(50, 30);
            Span<float> r = new NkWindow(above).Bounds;
            r[0] = 40; r[1] = 20; r[2] = 30; r[3] = 30;
            check.Expect(CoveredAbove(ctx, 50, 30) && !OverCurrent(ctx), "a window stacked above that holds the point covers it");
            new NkWindow(above).Flags = 0x400;
            check.Expect(!CoveredAbove(ctx, 50, 30) && OverCurrent(ctx), "a hidden or closed window above covers nothing");
            new NkWindow(above).Flags = 0;
            Mouse(80, 30);
            check.Expect(!CoveredAbove(ctx, 80, 30), "a point outside the upper window is not covered");

            pn.RowIndex = 2; pn.RowColumns = 2; pn.RowHeight = 24; pn.RowItemOffset = 9;
            var rowSave = NuiNuklear.StartRow((byte*)panel);
            check.Expect(rowSave.Moved && pn.RowIndex == 0 && pn.AtY == 44 && pn.RowItemOffset == 0,
                "a full row starts the next one: index 0, at_y 20 + height 24, offset 0");
            NuiNuklear.EndRow((byte*)panel, in rowSave);
            check.Expect(pn.RowIndex == 2 && pn.AtY == 20 && pn.RowItemOffset == 9, "and the panel is put back as it was");
            pn.RowIndex = 1;
            rowSave = NuiNuklear.StartRow((byte*)panel);
            check.Expect(!rowSave.Moved && pn.RowIndex == 1 && pn.AtY == 20, "a row with a column left is not advanced");

            BuildMap(scratch.Block(0x100), scratch.Block(0x100), scratch.Block(0x100), map, widget, "slot_head", (IntPtr)0x2222, "x");
            Span<byte> id = stackalloc byte[NuiHit.TokenCap];
            int n = ResolveId(map, widget, id);
            check.Expect(n == 9 && Encoding.UTF8.GetString(id[..n]) == "slot_head", "the id map names the first element slot_head");
            n = ResolveId(map, (IntPtr)0x2222, id);
            check.Expect(n == 1 && id[0] == (byte)'x', "and the second x");
            check.Expect(ResolveId(map, (IntPtr)0x3333, id) == 0, "an element with no id has no token");
            check.Expect(ResolveId(map, widget, id[..4]) == -1, "an id that does not fit is refused, not cut");

            check.Expect(ResrefLength("@item:7f001234.7"u8) == 14 && ResrefLength("cxicon"u8) == 6 && ResrefLength("@look:0003.0"u8) == 10,
                "an image-cache key loses its type suffix and a bare resref keeps all of it");

            Begin();
            Record(widget, in box);
            check.Expect(!TryGet(out _), "a hit is not visible before the frame's flush");
            RustHost.NuiHitPublish();
            check.Expect(TryGet(out NuiHit h) && h.Element == widget && h.Row == 7 && h.Token().SequenceEqual("slot_head"u8) && h.X == 12 && h.Y == 22 && h.W == 100 && h.H == 20,
                "the flush publishes the element, row, token and rectangle");
            check.Expect(h.Contains(50, 30) && !h.Contains(112, 30), "the hit's rectangle is half-open");
            RustHost.NuiHitPublish();
            check.Expect(!TryGet(out _), "a frame with no hit publishes none");

            var cell = box;
            cell.X = 20; cell.W = 30;
            Begin();
            Begin();
            Record((IntPtr)0x2222, in cell);
            Record(widget, in box);
            RustHost.NuiHitPublish();
            check.Expect(TryGet(out h) && h.Element == 0x2222 && h.Token().SequenceEqual("x"u8) && h.Row == 7 && h.X == 20,
                "a widget that renders others finishes after them and does not displace the innermost one");
            Begin();
            Record(widget, in box);
            Begin();
            Record((IntPtr)0x2222, in cell);
            RustHost.NuiHitPublish();
            check.Expect(TryGet(out h) && h.Element == 0x2222, "of two siblings at one depth the later one wins");

            new NkContext(ctx).WindowBegin = win;
            new NkContext(ctx).Seq = 5;
            new NkWindow(win).Seq = 5; new NkWindow(above).Seq = 5;
            "JsonWindow::a"u8.CopyTo(new NkWindow(win).Name);
            "JsonWindow::b"u8.CopyTo(new NkWindow(above).Name);
            Mouse(50, 30);
            FollowPointer(true);
            check.Expect(PointedWindow() == null, "the window under the pointer is not known before a frame is drawn");
            RustHost.NuiHitTrackWindow();
            check.Expect(PointedWindow() == "b", "the pointer is over the window stacked on top, named by its id");
            Mouse(300, 300);
            RustHost.NuiHitTrackWindow();
            check.Expect(PointedWindow() == "", "a pointer over no window names none");
            FollowPointer(false);
            check.Expect(PointedWindow() == null, "nothing is known once the follow ends");
            Mouse(50, 30);
            WatchTopWindow();
            RustHost.NuiHitTrackWindow();
            byte* wname = stackalloc byte[NkWindowNameBytes];
            byte watching = 0;
            RustHost.NuiHitScWatchState(&watching, wname, NkWindowNameBytes);
            check.Expect(watching != 0 && new ReadOnlySpan<byte>(wname, 13).SequenceEqual("JsonWindow::b"u8),
                "the window stacked on top at the pointer is the one followed");
            RustHost.NuiHitTrackWindow();
            check.Expect(!TakeWindowGone(), "a window begun this frame is not gone");
            new NkWindow(win).Seq = 4;
            RustHost.NuiHitTrackWindow();
            check.Expect(!TakeWindowGone(), "another window dropping out does not end the follow");
            new NkWindow(above).Seq = 4;
            RustHost.NuiHitTrackWindow();
            RustHost.NuiHitScWatchState(&watching, wname, NkWindowNameBytes);
            check.Expect(TakeWindowGone() && watching == 0 && !TakeWindowGone(), "a window not begun this frame is gone, once");
            new NkWindow(win).Seq = 5;
            Mouse(300, 300);
            WatchTopWindow();
            RustHost.NuiHitTrackWindow();
            RustHost.NuiHitScWatchState(&watching, wname, NkWindowNameBytes);
            check.Expect(watching == 0, "a pointer over no window follows none");
        }
        finally
        {
            RustHost.NuiHitScEnd(snap);
        }
        if (check.Ok) log.Info("NuiHitTest.SelfCheck: passed");
    }

    private static void BuildMap(IntPtr nodeA, IntPtr nodeB, IntPtr nodeSentinel, IntPtr window, IntPtr elementA, string idA, IntPtr elementB, string idB)
    {
        bool win = OperatingSystem.IsWindows();
        byte* a = (byte*)nodeA, b = (byte*)nodeB, sentinel = (byte*)nodeSentinel;
        void Node(byte* node, IntPtr next, IntPtr element, string id)
        {
            *(IntPtr*)node = next;
            var view = new Nui__JSON__IdNode((IntPtr)node);
            view.Element = element;
            var key = new NuiStdString((byte*)Unsafe.AsPointer(ref view.Key));
            byte* chars = key.Inline;
            for (int i = 0; i < id.Length; i++) chars[i] = (byte)id[i];
            key.Set(chars, (ulong)id.Length);
        }
        Node(a, (IntPtr)b, elementA, idA);
        Node(b, win ? (IntPtr)sentinel : IntPtr.Zero, elementB, idB);
        *(IntPtr*)sentinel = (IntPtr)a;
        new Nui__JSON__JsonWindow(window).IdsHead = win ? (IntPtr)sentinel : (IntPtr)a;
    }
}
