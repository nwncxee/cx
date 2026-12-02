using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>Mouse-look &amp; action camera thin wrapper backed by <c>cx_host::services::mouse_look</c>.</summary>
public sealed unsafe partial class MouseLookService : IExtenderService
{
    private sealed class LogHolder { public ExtenderLog? Log; }
    private static readonly LogHolder S = new();

    internal const uint SdlWindowEvent = 0x200, SdlMouseMotion = 0x400, SdlMouseDown = 0x401, SdlMouseUp = 0x402;  // not-an-offset: SDL key/event code
    internal const uint SdlKeyDown = 0x300, SdlKeyUp = 0x301;  // not-an-offset: SDL key/event code
    internal const uint SdlkLAlt = 0x400000E2, SdlkRAlt = 0x400000E6;  // not-an-offset: SDL key/event code

    internal const float TurnPerPx = -288f, TiltPerPx = -121.5f;

    internal static bool ActionHeld => RustHost.MouseLookActionHeld;
    internal static bool PicksHooked => RustHost.MouseLookPicksHooked;
    private static int ToggleCode => ToggleCodeIn(CameraService.Mode);
    internal static int ToggleCodeIn(int mode) => RustHost.MouseLookToggleCodeIn(mode);
    internal static bool ActionAllowedIn(int mode) => RustHost.MouseLookActionAllowedIn(mode);

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        CameraKnobs.Declare();
        CameraBridge.Configure();
        CursorKeysChanged();
        Crosshair.Register();
        ActionKeyChanged();
        UiHost.AddChordConsumer(new ActionToggle());
        RustHost.MouseLookInit(hooks);
    }

    internal static int WalkPastActionCamera(CClientExoApp app, float x, float y, float z, int flags, uint obj, int extra)
        => RustHost.MouseLookWalkPast(app.Ptr, x, y, z, flags, obj, extra);

    internal static void ActionKeyChanged() => RustHost.MouseLookSetToggleCode(ParseKey(ActionCam.Key.V));

    internal static void CursorKeysChanged()
    {
        for (int i = 0; i < CameraModes.ByMode.Length; i++)
        {
            string name = CameraModes.ByMode[i].CursorKey.V;
            if (name.Trim().Equals("Alt", StringComparison.OrdinalIgnoreCase))
                RustHost.MouseLookSetCursorKeys(i, (int)SdlkLAlt, (int)SdlkRAlt);
            else
                RustHost.MouseLookSetCursorKeys(i, KeyNames.Code(name), 0);
        }
        RustHost.MouseLookResetCursorKeys();
    }

    private static bool KeyboardFree() => !UiHost.AnyKeyboardOwner && !UiHost.AnySuppressChords;

    private sealed class CursorAdapter
    {
        internal bool Feed(SdlEvent* ev, bool gateOpen, int mode) => RustHost.TestMouseLookFeedCursor((IntPtr)ev, gateOpen, mode);
        internal bool Freed(int mode) => RustHost.TestMouseLookCursorFreed(mode);
        internal void Reset() => RustHost.MouseLookResetCursorKeys();
    }

    private static readonly CursorAdapter _cursor = new();

    private static int ParseKey(string? name)
    {
        int code = KeyNames.Code(name);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"MouseLook: actioncam.key '{name}' is not an SDL key name; nothing bound");
        return code;
    }

    private sealed class ActionToggle : IChordConsumer
    {
        public int Priority => 1;
        public bool WantsKey(int key) => Wants(ToggleCode, key);
        internal static bool Wants(int toggle, int key) => RustHost.MouseLookActionToggleWants(toggle, key);
        public void Fire(uint key, int sdlMods) { if (ToggleCode > 0 && (int)key == ToggleCode) Flip(); }
        public void FireMouse(int button, int sdlMods) { if (ToggleCode < 0 && -button == ToggleCode) Flip(); }
        private static void Flip() => MouseLook.Action.Set(!MouseLook.Action.V);
    }

    internal static void ActionChanged() => RustHost.MouseLookActionChanged();
    internal static void MasterChanged() => RustHost.MouseLookMasterChanged();
    internal static void SyncAction() => RustHost.MouseLookSyncAction();
    internal static void Centre(out int x, out int y) => RustHost.MouseLookCentre(out x, out y);

    internal static void ViewportCentre(out int x, out int y)
    {
        ViewportSize(out int w, out int h);
        x = w / 2; y = h / 2;
    }

    internal static float ViewportWidth()
    {
        ViewportSize(out int w, out _);
        return w;
    }

    private const int FallbackWidth = 1920, FallbackHeight = 1080;

    internal static void ViewportSize(out int w, out int h)
    {
        IntPtr slot = Native.Sym(SymbolMap.GuiMan);
        var gm = new CGuiMan(slot != IntPtr.Zero ? *(IntPtr*)slot : IntPtr.Zero);
        w = !gm.IsNull ? gm.VpWidth : 0;
        h = !gm.IsNull ? gm.VpHeight : 0;
        if (w <= 0 || h <= 0) { w = FallbackWidth; h = FallbackHeight; }
    }

    internal static string Report()
    {
        RustMouseLookReportStats r = RustHost.MouseLookReport();
        string dragName = r.DragState switch { 1 => "Pending", 2 => "Looking", _ => "Idle" };
        string assist = r.AssistReady == 0 ? "assist off (stood down)"
            : FormattableString.Invariant($"assist {(r.AssistOn != 0 ? $"{r.AssistPx}px" : "off")}, {r.Hits} hit(s) over {r.Scanned} object(s); auto-target {(r.AutoTarget != 0 ? "on" : "off")}, {r.Fires} fire(s)");
        string age = r.FbAgeMs < 0 ? "(none)" : $"{r.FbAgeMs}ms ago";
        string fb = r.FeedbackReady == 0 ? "feedback off (stood down)"
            : FormattableString.Invariant($"feedback {(r.FeedbackOn != 0 ? "on" : "off")}, {r.FbSent} order(s), last {ActionFeedback.Name(r.FbKind)} on 0x{r.FbTarget:x} {age}; {r.FbQueued} pending, {(r.FbAttacking != 0 ? $"attacking 0x{r.FbAiTarget:x}" : "not attacking")}");
        return FormattableString.Invariant(
            $"{(r.MouselookOn != 0 ? "on" : "OFF (the stock middle-drag)")}; right-drag {(r.RightDrag != 0 ? "on" : "off")}, middle-drag {(r.MouselookOn != 0 ? "captured" : "stock")}; sensitivity {r.Sens:0.##} invert {r.Invert} threshold {r.Threshold}px | {r.Looks} look(s), {r.Clicks} replayed click(s), state {dragName}, {PointerCapture.Report()}; action camera {(r.ActionAllowed != 0 ? (r.Action != 0 ? "on" : "paused") : "off")}, {r.Actions} capture(s), {r.WalksRefused} walk(s) refused, {r.SelfHidden} self-pick(s) hidden | {assist} | {fb} | {HeadTrackService.Fragment}");
    }
}

/// <summary>The action camera's crosshair: draws using Rust action/assist/feedback state with 0 mutable static fields.</summary>
internal static class Crosshair
{
    private sealed class DrawState { public Window? Window; public VertexBatch? Batch; }
    private static readonly DrawState S = new();

    internal static bool Visible => RustHost.MouseLookCrosshairVisible;

    private const float Arm = 8f, Gap = 3f, Thick = 2f;
    private const float Bracket = 14f, BracketTick = 5f;
    private const byte FamPlain = 0, FamAttack = 1, FamTalk = 2, FamUse = 3, FamMagic = 4, FamHeal = 5, FamRefused = 6;
    private static readonly byte[] Family = BuildFamilies();
    private static readonly float[] Tint =
    {
        1f,    1f,    1f,    1f,
        1f,    0.28f, 0.22f, 1.35f,
        0.38f, 0.82f, 1f,    1f,
        1f,    0.85f, 0.28f, 1f,
        0.76f, 0.48f, 1f,    1f,
        0.42f, 1f,    0.55f, 1f,
        0.58f, 0.58f, 0.58f, 0.8f,
    };

    private static byte[] BuildFamilies()
    {
        byte[] f = new byte[93];
        void P(int odd, byte fam) { f[odd] = fam; f[odd + 1] = fam; }
        P(7, FamAttack); P(51, FamAttack);
        P(11, FamTalk); P(15, FamTalk); P(17, FamTalk);
        P(21, FamUse); P(23, FamUse); P(25, FamUse); P(33, FamUse);
        P(37, FamUse); P(41, FamUse); P(45, FamUse); P(47, FamUse); P(91, FamUse);
        P(29, FamMagic);
        P(55, FamHeal);
        P(9, FamRefused); P(13, FamRefused); P(19, FamRefused); P(27, FamRefused); P(31, FamRefused);
        P(35, FamRefused); P(39, FamRefused); P(43, FamRefused); P(49, FamRefused);
        P(53, FamRefused); P(57, FamRefused);
        return f;
    }

    internal static void Register()
    {
        S.Window ??= new Window(0, 0, 0, 0) { Focusable = false, DrawContent = Draw, HitTestOverride = (_, _) => false };
    }

    private static void Draw()
    {
        if (!Visible) return;
        GlyphAtlas? sheet = TextRig.Atlas;
        if (sheet == null) return;
        int id = AimAssist.CursorId();
        byte fam = (uint)id < (uint)Family.Length ? Family[id] : FamPlain;
        int k = fam * 4;
        float r = Tint[k], gr = Tint[k + 1], bl = Tint[k + 2], arms = Tint[k + 3];
        float s = Metrics.GameUiScale < 1f ? 1f : Metrics.GameUiScale;
        float cx = TextRig.ViewportW * 0.5f, cy = TextRig.ViewportH * 0.5f, a = Arm * s * arms, g = Gap * s, t = Thick * s * 0.5f;
        VertexBatch b = S.Batch ??= new VertexBatch(sheet.SolidU, sheet.SolidV);
        b.Reset(sheet.SolidU, sheet.SolidV);
        Emit(b, cx, cy, a + 1f, g - 1f, t + 1f, 0f, 0f, 0f, 0.6f);
        Emit(b, cx, cy, a, g, t, r, gr, bl, 0.9f);
        if (fam == FamRefused) b.Rect(cx - t, cy - t, cx + t, cy + t, r, gr, bl, 0.9f);
        if (AimAssist.AssistTarget != 0) Corners(b, cx, cy, Bracket * s, BracketTick * s, t, r, gr, bl, 0.75f);
        ActionFeedback.Draw(b, cx, cy, s, t);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void Emit(VertexBatch b, float cx, float cy, float a, float g, float t, float r, float gr, float bl, float al)
    {
        b.Rect(cx - a, cy - t, cx - g, cy + t, r, gr, bl, al);
        b.Rect(cx + g, cy - t, cx + a, cy + t, r, gr, bl, al);
        b.Rect(cx - t, cy - a, cx + t, cy - g, r, gr, bl, al);
        b.Rect(cx - t, cy + g, cx + t, cy + a, r, gr, bl, al);
    }

    private static void Corners(VertexBatch b, float cx, float cy, float k, float len, float t,
                                float r, float gr, float bl, float al)
    {
        for (int i = 0; i < 4; i++)
        {
            float sx = (i & 1) == 0 ? -1f : 1f, sy = (i & 2) == 0 ? -1f : 1f;
            float x = cx + sx * k, y = cy + sy * k;
            float x2 = x - sx * len, y2 = y - sy * len;
            b.Rect(MathF.Min(x, x2), y - t, MathF.Max(x, x2), y + t, r, gr, bl, al);
            b.Rect(x - t, MathF.Min(y, y2), x + t, MathF.Max(y, y2), r, gr, bl, al);
        }
    }
}
