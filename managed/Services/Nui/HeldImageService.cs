using System;
using CX.Engine;
using CX.Framework;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>
/// The held image: while the server's <see cref="Key"/> policy line names an image, it follows the pointer over every
/// NUI window and the engine cursor swaps to <see cref="HeldCursor"/>. The rules live in <see cref="HeldImageModel"/>;
/// this draws what it decides, on the game thread, as one non-interactive above-NUI window.
/// </summary>
public sealed unsafe class HeldImageService : IExtenderService
{
    /// <summary>The policy key. An empty value releases it.</summary>
    internal const string Key = "held.image";
    /// <summary>The policy key for how long a pick waits for the server's answer, in milliseconds.</summary>
    internal const string ConfirmKey = "held.confirm";
    internal const int ConfirmDefaultMs = 1000, ConfirmMinMs = 50, ConfirmMaxMs = 10_000;
    /// <summary>The engine cursor shown while something is held unless <c>held.cursor</c> names another or <c>none</c>: the <c>Use</c> row
    /// of <c>cursors.2da</c>, whose <c>CursorID</c> column is 25.</summary>
    internal const int DefaultCursorId = 25;
    /// <summary>The highest cursor id the engine takes: its cursor setter ignores a larger one and leaves the cursor as it was.</summary>
    internal const int MaxCursorId = 293;
    /// <summary>The look keys: the image's size a cell, the cursor, and how long a hold outlives a NUI that draws nothing.</summary>
    private const string SizeKey = "held.size", CursorKey = "held.cursor", GraceKey = "held.grace";
    /// <summary>The opacity keys: a confirmed hold, and a pick still waiting for the server (0-1); and the image's offset from the pointer in px.</summary>
    private const string OpacityKey = "held.opacity", PickOpacityKey = "held.pickopacity", DxKey = "held.dx", DyKey = "held.dy";
    private const float MaxOffsetPx = 256f;
    private const int MinSizePx = 8, MaxSizePx = 128, MaxGraceMs = 60_000;
    private const float DefaultSizePx = 32f, DefaultOpacity = 0.9f, DefaultPickOpacity = 0.55f;

    internal sealed class HeldState
    {
        public readonly HeldImageModel Model = new();
        /// <summary>The throwaway item behind a held <c>@look:</c>; ours until the hold ends.</summary>
        public IntPtr Minted;
        public bool Ready, ProbeDone;
        /// <summary>Set each frame to whether a hold is up; the input thread reads it.</summary>
        public volatile bool Cursor;
        public long SeenDrawn;
        public readonly long Born = Environment.TickCount64;
        public int Notices, LookEpoch = -1, CursorId = DefaultCursorId;
        /// <summary>The held resref as a texture of ours when it is a PNG, else 0; ours until the hold ends.</summary>
        public uint Png;
        public int PngW, PngH;
        /// <summary>The hold's item drew nothing, and the log says why once.</summary>
        public bool MissTold;
        public float SizePx = DefaultSizePx, Opacity = DefaultOpacity, PickOpacity = DefaultPickOpacity, Dx, Dy;
        /// <summary>A pick the input thread saw, for the next frame to show.</summary>
        public volatile string? PickReq;
        /// <summary>A drag's image to carry, and a drag that ended, both from the input thread for the next frame.</summary>
        public volatile string? CarryReq;
        public volatile bool PutDownReq;
        /// <summary>Which elements, by id and window id, a running drag owns: their pick waits for the drag to travel.</summary>
        public Func<string, string, bool>? DragOwns;
        public ExtenderLog? Log;
    }

    private static HeldState _s = new();

    /// <summary>Is a hold up with a cursor of its own, so the pointer shows <see cref="HeldCursor"/> wherever it is? Needs the cursor fold.</summary>
    internal static bool HoldsCursor => RustHost.HeldHoldsCursor(_s.Cursor, _s.CursorId);
    internal static int HeldCursor => _s.CursorId;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        HeldPicks.Init();
        SelfCheckGuard.Run("HeldImageService", log, () =>
        {
            HeldImageModel.SelfCheck(log);
            HeldPickSelfCheck.Run(log);
        });
        if (!RadialIcons.Init(log) || EngineFn.SdlGetMouseState == null)
        {
            log.Always("HeldImage: the item icons or the pointer read did not resolve -- no held image");
            return;
        }
        new Window(0, 0, 0, 0) { Focusable = false, Layer = UiLayer.AboveNui, AboveScreenFade = true, DrawContent = Frame };
        _s.Ready = true;
        Capabilities.Register("heldpick", 3, static () => _s.Ready && NuiKnobs.Enabled.V && NuiKnobs.HeldImage.V && NuiHitTest.Armed);
        Capabilities.Register("heldimage", static () => !_s.Ready || !NuiKnobs.Enabled.V || !NuiKnobs.HeldImage.V ? 0 : NuiModelView.DrawsPng ? 4 : 3);
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
        NuiKnobs.HeldImage.Changed += Capabilities.Refresh;
    }

    /// <summary>Per frame, from the window roll-call: read the key when it moved, end a hold NUI no longer backs, draw.</summary>
    private static void Frame()
    {
        HeldState s = _s;
        long now = Environment.TickCount64;
        TryProbe(s);
        bool on = NuiKnobs.Enabled.V && NuiKnobs.HeldImage.V;
        int epoch = ServerPolicy.Epoch;
        if (epoch != s.LookEpoch) ReadLook(s, epoch);
        string? value = s.Model.Stale(epoch, on) ? ServerPolicy.Str(Key, "") : null;
        var activity = NuiService.Activity;
        int stamp = s.Model.Pending ? ServerPolicy.Stamp(Key) : 0;
        if (s.Model.Update(epoch, on, value, activity.Drawn, activity.Counting, now, stamp)) Changed(s);
        if (s.Model.Active && NuiHitTest.TakeWindowGone() && s.Model.Release()) Changed(s);
        string? pick = s.PickReq;
        if (pick != null)
        {
            s.PickReq = null;
            int confirm = ServerPolicy.Int(ConfirmKey, ConfirmDefaultMs, ConfirmMinMs, ConfirmMaxMs);
            if (on && s.Model.Pick(pick, now, confirm, ServerPolicy.Stamp(Key), activity.Drawn)) Changed(s);
        }
        string? carry = s.CarryReq;
        if (carry != null)
        {
            s.CarryReq = null;
            if (on && s.Model.Carry(carry)) Changed(s);
        }
        if (s.PutDownReq)
        {
            s.PutDownReq = false;
            if (s.Model.Carried && s.Model.Release()) Changed(s);
        }
        s.Cursor = s.Model.Active;
        if (!s.Model.Active) return;
        if (s.Png != 0 && NuiModelView.PngLost) ShowPng(s);

        int mx = 0, my = 0;
        EngineFn.SdlGetMouseState(&mx, &my);
        float px = s.SizePx * Metrics.Scale;
        float alpha = s.Model.Pending ? s.PickOpacity : s.Opacity;
        mx += (int)(s.Dx * Metrics.Scale); my += (int)(s.Dy * Metrics.Scale);
        switch (s.Model.Kind)
        {
            case HeldKind.Resref when s.Png != 0:
                DrawFitted(s.Png, s.PngW, s.PngH, mx, my, px, alpha, topFirst: false);
                break;
            case HeldKind.Resref:
                TextRig.DrawIcon(s.Model.Name, mx - px / 2, my - px / 2, px, px, alpha);
                break;
            case HeldKind.Item:
                IntPtr item = RadialIcons.Item((IntPtr)(s.Model.Oid | ImageNames.ServerIdBit));
                if (!DrawItem(item, mx, my, px, alpha) && !s.MissTold)
                {
                    s.MissTold = true;
                    Notice(s, item == IntPtr.Zero
                        ? $"@item:{s.Model.Oid:x} is not an item this client knows -- nothing follows the pointer"
                        : $"item {s.Model.Oid:x} has no inventory icon yet -- nothing follows the pointer");
                }
                break;
            case HeldKind.Look:
                _ = DrawItem(s.Minted, mx, my, px, alpha);
                break;
            case HeldKind.Model:
                DrawModel(s.Model.ModelKey, mx, my, px, alpha);
                break;
        }
    }

    /// <summary>The image a press on element <paramref name="id"/> shows at once, or null. An element a running drag owns
    /// (<paramref name="dragOwns"/>) shows its image only once the drag travels, so a click on it stays a plain click.</summary>
    internal static string? PickOnPress(string id, Func<string, bool>? dragOwns)
        => dragOwns != null && dragOwns(id) ? null : HeldPicks.Find(id);

    /// <summary>The drag's say over which elements it owns, set once it starts.</summary>
    internal static void DragOwns(Func<string, string, bool> owns) => _s.DragOwns = owns;

    /// <summary>
    /// A left press landed on NUI (called from the input hook). When the element under the pointer declared a <c>held.pick</c>, the next
    /// frame shows its image as a pending hold. Reads the last published hit, which is the element the pointer was on a frame ago.
    /// </summary>
    internal static void OnPress()
    {
        HeldState s = _s;
        if (RustHost.NuiItemsRoutePress(s.Ready, HeldPicks.Count, NuiKnobs.Enabled.V, NuiKnobs.HeldImage.V, dragOwns: false, hasPick: true) != RustHost.NuiPressEmitPick)
            return;
        if (!NuiHitTest.TryGet(out NuiHit hit)) return;
        Span<char> id = stackalloc char[NuiHit.TokenCap];
        int n = System.Text.Encoding.UTF8.GetChars(hit.Token(), id);
        if (n == 0) return;
        string tok = new string(id[..n]);
        Span<byte> win = stackalloc byte[NuiHit.TokenCap];
        string window = System.Text.Encoding.UTF8.GetString(NuiOverlayKeys<string>.WindowOf(in hit, win));
        bool dragOwns = s.DragOwns != null && s.DragOwns(tok, window);
        string? image = dragOwns ? null : HeldPicks.Find(tok, window);
        if (RustHost.NuiItemsRoutePress(s.Ready, HeldPicks.Count, NuiKnobs.Enabled.V, NuiKnobs.HeldImage.V, dragOwns, image != null) == RustHost.NuiPressEmitPick)
            s.PickReq = image;
    }

    /// <summary>A drag started (called from the input hook): from the next frame, <paramref name="image"/> follows the pointer at full
    /// strength until <see cref="PutDown"/>, whatever the confirm window or the policy says meanwhile.</summary>
    internal static void Carry(string image)
    {
        if (_s.Ready) _s.CarryReq = image;
    }

    /// <summary>The drag ended, in a drop or a cancel: the next frame puts its image down.</summary>
    internal static void PutDown()
    {
        if (_s.Ready) _s.PutDownReq = true;
    }

    /// <summary>The gesture that showed a pick was abandoned: put the image down now instead of at the end of its confirm window.
    /// A hold the server itself sent is left alone -- only the server ends that one.</summary>
    internal static void CancelPick()
    {
        HeldState s = _s;
        if (s.Model.Pending && s.Model.Release()) Changed(s);
    }

    /// <summary>A hold started, changed or ended: free the old minted item and make the new one outside any draw batch.</summary>
    private static void Changed(HeldState s)
    {
        s.MissTold = false;
        if (s.Minted != IntPtr.Zero) { NuiItemIcons.Destroy(s.Minted); s.Minted = IntPtr.Zero; }
        if (s.Png != 0) { NuiModelView.DropPng(); s.Png = 0; }
        HeldImageModel m = s.Model;
        if (m.Active) NuiHitTest.WatchTopWindow(); else NuiHitTest.StopWatching();
        s.Log?.Info($"HeldImage: {(m.Active ? "holding " + m.Kind + " " + m.Name : "released")}");
        if (m.Kind == HeldKind.Look)
        {
            s.Minted = NuiItemIcons.MintLook(m.Name);
            if (s.Minted == IntPtr.Zero) Notice(s, "an @look: image made no item -- nothing follows the pointer");
        }
        else if (m.Kind == HeldKind.Resref)
        {
            ShowPng(s);
        }
        else if (m.Kind == HeldKind.Other)
        {
            Notice(s, $"'{m.Name}' is not an image this client draws -- only the cursor changes");
            List(m);
        }
    }

    /// <summary>The held resref as a PNG's texture, if it is one: made when the hold starts, and again when the device or the server that had it is gone.</summary>
    private static void ShowPng(HeldState s)
    {
        s.Png = NuiModelView.ShowPng(s.Model.Name, (int)(s.SizePx * Metrics.Scale), out s.PngW, out s.PngH, out string? why);
        if (why != null) Notice(s, $"{s.Model.Name}.png was not read -- {why}; nothing follows the pointer");
    }

    /// <summary>The server's look for a hold, read when the policy moves: size, cursor, opacity, pick opacity, offset and grace, each back to its default when released.</summary>
    internal static void ReadLook(HeldState s, int epoch)
    {
        s.LookEpoch = epoch;
        s.SizePx = ServerPolicy.Int(SizeKey, (int)DefaultSizePx, MinSizePx, MaxSizePx);
        string cursor = ServerPolicy.Str(CursorKey, "");
        int parsedCursor = RustHost.HeldParseCursor(cursor, out bool badCursor);
        s.CursorId = badCursor ? Bad(cursor) : parsedCursor;
        s.Opacity = ServerPolicy.Float(OpacityKey, DefaultOpacity, 0f, 1f);
        s.PickOpacity = ServerPolicy.Float(PickOpacityKey, DefaultPickOpacity, 0f, 1f);
        s.Dx = ServerPolicy.Float(DxKey, 0f, -MaxOffsetPx, MaxOffsetPx);
        s.Dy = ServerPolicy.Float(DyKey, 0f, -MaxOffsetPx, MaxOffsetPx);
        s.Model.GraceMs = ServerPolicy.Int(GraceKey, HeldImageModel.DefaultGraceMs, 0, MaxGraceMs);
    }

    /// <summary>A hold that draws nothing because its value is no image: listed by <c>/policy</c> under <c>held.image</c>.</summary>
    internal static void List(HeldImageModel m) => PolicyRefusals.Add(RefusalKind.Held, Key, m.Name, HeldImageModel.WhyOther(m.Name));

    /// <summary>A <c>held.cursor</c> value that is not <c>none</c> or an id from 0 to <see cref="MaxCursorId"/>: listed by <c>/policy</c>, and the default shows.
    /// An empty value is a key never sent.</summary>
    private static int Bad(string cursor)
    {
        if (cursor.Length > 0) PolicyRefusals.Add(RefusalKind.Held, CursorKey, cursor, $"not none or a cursor id from 0 to {MaxCursorId}");
        return DefaultCursorId;
    }

    private static void Notice(HeldState s, string text)
    {
        if (s.Notices++ < 5) s.Log?.Always("HeldImage: " + text);
    }

    /// <summary>The model view centred on the pointer, as large as fits a square of <paramref name="px"/> at the view's own proportions.
    /// Nothing until the doll has been built and drawn once.</summary>
    private static void DrawModel(string key, int mx, int my, float px, float alpha)
    {
        uint tex = NuiModelView.Show(key, out int tw, out int th);
        DrawFitted(tex, tw, th, mx, my, px, alpha, topFirst: true);
    }

    /// <summary>A texture centred on the pointer, as large as fits a square of <paramref name="px"/> at its own proportions.</summary>
    private static void DrawFitted(uint tex, int tw, int th, int mx, int my, float px, float alpha, bool topFirst)
    {
        if (tex == 0 || tw <= 0 || th <= 0) return;
        float w = tw >= th ? px : px * tw / th, h = tw >= th ? px * th / tw : px;
        TextRig.DrawIconTid((int)tex, mx - w / 2, my - h / 2, w, h, alpha, flipV: topFirst);
    }

    /// <summary>The item's icon centred on the pointer, as many cells as its art's own frame fills, or its base item's cells
    /// when the frame is unknown.</summary>
    private static bool DrawItem(IntPtr item, int mx, int my, float px, float alpha)
    {
        if (item == IntPtr.Zero) return false;
        IntPtr icon = new CNWCItem(item).GuiIcon;
        if (icon == IntPtr.Zero) return false;
        NuiItemIcons.Cells(item, out int cw, out int ch);
        IconFrames.Size(icon, px, cw, ch, out float w, out float h);
        RadialIcons.DrawGuiIcon(icon, mx - w / 2, my - h / 2, w, h, alpha, cw, ch);
        return true;
    }

    /// <summary>The live harness has no server: <c>nui.heldprobe</c> sends this client the line, once, at the first NUI draw 50 s after boot.</summary>
    private static void TryProbe(HeldState s)
    {
        long drawn = NuiService.Activity.Drawn;
        long prevSeen = s.SeenDrawn;
        s.SeenDrawn = drawn;
        if (!RustHost.HeldShouldProbe(s.ProbeDone, drawn, prevSeen, Environment.TickCount64, s.Born)) return;
        s.ProbeDone = true;
        string probe = NuiKnobs.HeldProbe.Boot;
        if (probe.Length > 0) ServerPolicy.Set(Key, probe);
    }
}
