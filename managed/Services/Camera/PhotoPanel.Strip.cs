using System;
using System.Globalization;
using System.Text;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The animation strip: a timeline along the bottom of the screen, left of the toolset, while Animate is on.
/// The keys, the transport and every rule about them are Rust's (<c>cx_core::alloy::sky::photo::animate</c>); this draws
/// them and sends one command per press or drag. Its controls flow left to right and wrap, so a narrow screen or a
/// large UI scale costs it height, never a control. It is part of the toolset's window: the same key hides both, and
/// what plays goes on.</summary>
internal static unsafe partial class PhotoPanel
{
    private const uint DoOn = 0, DoPlay = 1, DoStop = 2, DoScrub = 3, DoMode = 4, DoLength = 5, DoSpeed = 6, DoRun = 7, DoMotion = 8,
                       DoSelect = 9, DoMove = 10, DoSetKey = 11, DoDuplicate = 12, DoDelete = 13, DoEase = 14, DoDays = 15, DoClear = 16,
                       DoDayPasses = 17, DoStorm = 18, DoLook = 19, DoLane = 20, DoCamNext = 21, DoCamPace = 22, DoCamFlags = 23,
                       DoCamHere = 24, DoCamShake = 25, DoPic = 27, DoOrbit = 28, DoPushIn = 29, DoRise = 30, DoFit = 31, DoFocusMe = 32, DoReplace = 33, DoUndo = 34, DoRedo = 35;
    private const uint AnimStopped = 0, AnimPlaying = 1, AnimPaused = 2, EaseHold = 2, EaseCurve = 3;
    private const uint LaneSky = 0, LaneCamera = 1;
    private const int Lanes = Tabs;
    private const int MaxKeys = 64;
    private const int IdTrack = 3 << 24, IdKey = 4 << 24;

    private sealed class PhotoStripState
    {
        public RustHost.PhotoAnimView V;
        /// <summary>Each track's keys: <see cref="MaxKeys"/> places to a track, <see cref="Counts"/> of them used.</summary>
        public readonly double[] Times = new double[Lanes * MaxKeys];
        public readonly byte[] Eases = new byte[Lanes * MaxKeys];
        public readonly int[] Counts = new int[Lanes];
        public readonly string[] LaneTips =
            ["The sky's keys: the look, the hour, Selune and the weather.",
             "The camera's keys: where it is, where it looks, its roll, field of view and shake.",
             "The picture's keys: focus, blur, how much color grading, black bars and the fade.",
             "The color's keys: every slider and curve of the look, and the LUT it starts from."];
        public float X, Y, W, H;
        public bool Drawn;
        /// <summary>No room for every control at once: the keys and the starting points take turns.</summary>
        public bool Tight, Starts;

        // The flow: where the next control goes, and whether this pass draws or only measures.
        public float Fx, Fy, Fx0, Fx1;
        public bool Paint;

        /// <summary>The look "Into look" goes to, and a press that would drop keys waiting for its second.</summary>
        public int Look;
        public uint Ask;
        public long AskUntil;

        public readonly double[] Runs = [-2.4, -0.8, -0.4, -0.08, 1.0 / 3600.0, 1.0 / 60.0, 0.08, 0.4, 0.8, 2.4];
        public readonly string[] RunNames =
            ["back 24 h in 10 s", "back 24 h in 30 s", "back 24 h in 1 min", "back 24 h in 5 min", "real time", "1 min a second",
             "24 h in 5 min", "24 h in 1 min", "24 h in 30 s", "24 h in 10 s"];
        public readonly double[] Motions = [0, 0.25, 0.5, 1, 2, 5, 10, 30, 60, 120];
        public readonly double[] Speeds = [0.25, 0.5, 1, 1.5, 2, 4];
        public readonly double[] Lengths = [5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 300, 600];
        public readonly double[] Ticks = [1, 2, 5, 10, 20, 30, 60, 120, 300];
        public readonly string[] ModeNames = ["Loop", "There and back", "Once"];
        public readonly string[] EaseNames = ["Smooth", "Linear", "Hold", "Curve"];
        public readonly char[] Fmt = new char[128];
        public string PlayKey = "\0", PlayLabel = "", PauseLabel = "", ReplaceKey = "\0", ReplaceLabel = "";
        /// <summary>What was last seen of Rust's counts: moments kept, steps to undo and to redo.</summary>
        public uint LastStored = uint.MaxValue, LastUndo, LastRedo;
        public readonly StringBuilder Aim = new();
        public float LogY = -1f, LogW;
        public bool Aiming;
    }

    private static bool InsideStrip(float px, float py)
    {
        PhotoStripState t = S.Strip;
        return t.Drawn && (px >= t.X && px < t.X + t.W && py >= t.Y && py < t.Y + t.H || S.Film.InsideCurve(px, py));
    }

    /// <summary>The strip's rect: along the bottom from the left margin to the toolset at <paramref name="panelX"/>,
    /// <paramref name="contentH"/> tall inside its padding.</summary>
    internal static void StripRect(int vh, float s, float panelX, float contentH, out float x, out float y, out float w, out float h)
    {
        float margin = MathF.Round(12f * s), pad = MathF.Round(10f * s);
        x = margin;
        w = MathF.Max(0f, panelX - 2f * margin);
        h = MathF.Min(MathF.Round(contentH + 2f * pad), vh - 2f * margin);
        y = vh - margin - h;
    }

    /// <summary>The step after <paramref name="v"/> in <paramref name="steps"/> (<paramref name="dir"/> above 0), or before it;
    /// the end one when there is no more.</summary>
    internal static double Step(double[] steps, double v, int dir)
    {
        if (dir > 0)
        {
            foreach (double s in steps)
                if (s > v + 1e-6) return s;
            return steps[^1];
        }
        for (int i = steps.Length - 1; i >= 0; i--)
            if (steps[i] < v - 1e-6) return steps[i];
        return steps[0];
    }

    private static string Named(double[] steps, string[] names, double v)
    {
        int best = 0;
        for (int i = 1; i < steps.Length; i++)
            if (Math.Abs(steps[i] - v) < Math.Abs(steps[best] - v)) best = i;
        return names[best];
    }

    private static bool Anim(uint cmd, int arg = 0, double v = 0) => RustHost.cxrs_photo_anim_do(cmd, arg, v) == 1;

    private const string AnimateTip = "Set the scene in motion: a timeline along the bottom of the screen. Run the time of day, or set keys for " +
                                      "the sky, the camera and the picture, and play from one to the next.";

    /// <summary>Rust's state of the animation, into the preallocated copy.</summary>
    private static void RefreshStrip()
    {
        PhotoStripState t = S.Strip;
        fixed (RustHost.PhotoAnimView* v = &t.V) RustHost.cxrs_photo_anim_view(v);
        // keys go from look to look by themselves, and letting them go brings the player's own back
        S.LookIdx = RustHost.cxrs_photo_base_index();
        if (t.V.Undo != t.LastUndo || t.V.Redo != t.LastRedo)
        {
            Changed();
            // taken back all the way the look is the game's again, and the LUT in play may have changed since
            if (t.V.Redo > t.LastRedo)
            {
                S.Color.Follows = false;
                S.StatusUntil = 0; // what it said was about what is gone now
            }
            (t.LastUndo, t.LastRedo) = (t.V.Undo, t.V.Redo);
        }
        if (t.V.Stored != t.LastStored)
        {
            if (t.LastStored != uint.MaxValue && t.V.Sel >= 0 && t.V.Lane < Lanes)
                Say($"Key {t.V.Sel + 1} of {t.V.Keys} on the {S.TabNames[t.V.Lane]} track has this moment.");
            t.LastStored = t.V.Stored;
        }
        if (t.V.On == 0) return;
        for (int track = 0; track < Lanes; track++)
            fixed (double* p = &t.Times[Slot(track, 0)])
            fixed (byte* e = &t.Eases[Slot(track, 0)]) t.Counts[track] = (int)RustHost.cxrs_photo_anim_keys((uint)track, p, e, MaxKeys);
        string r = PhotoMode.ReplaceKey.V;
        if (!ReferenceEquals(r, t.ReplaceKey))
        {
            t.ReplaceKey = r;
            t.ReplaceLabel = string.IsNullOrWhiteSpace(r) ? "Replace key" : "Replace key (" + r + ")";
        }
        string k = PhotoMode.PlayKey.V;
        if (ReferenceEquals(k, t.PlayKey)) return;
        t.PlayKey = k;
        string key = string.IsNullOrWhiteSpace(k) ? "" : " (" + k + ")";
        t.PlayLabel = "Play" + key;
        t.PauseLabel = "Pause" + key;
    }

    private static void DrawStrip(VertexBatch b, Skin? skin, GlyphAtlas small, int vh, float panelX)
    {
        PhotoStripState t = S.Strip;
        t.Drawn = false;
        S.Film.CurveShown = false;
        if (t.V.On == 0) return;
        StripRect(vh, S.Sc, panelX, 0f, out float x, out _, out float w, out _);
        if (w < 120f * S.Sc) return;
        // once to measure (the controls wrap), once to draw
        t.Fx0 = x + S.Pad;
        t.Fx1 = x + w - S.Pad;
        t.Paint = false;
        t.Tight = false;
        float contentH = Strip(b, small, 0f);
        if (contentH > vh * 0.45f)
        {
            t.Tight = true;
            contentH = Strip(b, small, 0f);
        }
        StripRect(vh, S.Sc, panelX, contentH, out t.X, out t.Y, out t.W, out t.H);
        t.Drawn = true;
        t.Aiming = t.Y != t.LogY || t.W != t.LogW;
        if (t.Aiming) t.Aim.Clear();
        UiChrome.Frame(b, skin, t.X, t.Y, t.X + t.W, t.Y + t.H, 0.94f);
        t.Paint = true;
        Strip(b, small, t.Y + S.Pad);
        CurveBox(b, skin, small);
        if (!t.Aiming) return;
        t.LogY = t.Y;
        t.LogW = t.W;
        S.Log?.Info(FormattableString.Invariant($"PhotoStrip: at {t.X:0},{t.Y:0} size {t.W:0}x{t.H:0};{t.Aim}"));
    }

    /// <summary>The strip's controls from <paramref name="top"/> down; how tall they come out.</summary>
    private static float Strip(VertexBatch b, GlyphAtlas small, float top)
    {
        PhotoStripState t = S.Strip;
        ref RustHost.PhotoAnimView v = ref t.V;
        t.Fx = t.Fx0;
        t.Fy = top;
        bool keyed = v.Keys > 0, sel = v.Sel >= 0, any = v.SkyKeys + v.CamKeys + v.PicKeys + v.LookKeys > 0, sky = v.Lane == LaneSky;

        if (FlowButton(b, small, v.State == AnimPlaying ? t.PauseLabel : t.PlayLabel, MathF.Max(UiText.Measure(small, t.PauseLabel), UiText.Measure(small, t.PlayLabel)),
                       v.State == AnimPlaying, true, "photo:play",
                       "Play the timeline, or with no keys run the time of day. Pause holds the camera and the whole sky still, clouds and stars too."))
            Play();
        if (FlowButton(b, small, "Stop", 0f, false, v.State != AnimStopped || v.Head > 0 || v.Running != 0, "photo:stop",
                       "Back to the start; run time gives the hour back."))
            Anim(DoStop);
        FlowTime(b, small);
        if (t.Tight && sky && FlowButton(b, small, t.Starts ? "Keys" : "More", MathF.Max(UiText.Measure(small, "Keys"), UiText.Measure(small, "More")), false, true, "photo:page",
                                  "The strip is narrow here: the keys' controls, or run time, sky motion and the starting points."))
            t.Starts = !t.Starts;
        if (FlowButton(b, small, t.ModeNames[Math.Min(v.Mode, 2u)], UiText.Measure(small, t.ModeNames[1]), false, true, "photo:mode",
                       "What happens at the end. Loop goes on from the last key round to the first; There and back turns round; Once stops."))
            Anim(DoMode, (int)((v.Mode + 1) % 3));
        int d = FlowSteps(b, small, "Length", Number(v.Length, " s"), 52f, true, "photo:length",
                          "How long the timeline runs. Keys keep their times, so it cannot end before the last one: Speed stretches them.",
                          StripLength, v.Length, 1f, 600f);
        if (d != 0)
        {
            double was = v.Length;
            Anim(DoLength, 0, Step(t.Lengths, was, d));
            if (d < 0 && LastKey() >= was - 1e-6) Say("The last key is there: move it first.");
        }
        if (FlowButton(b, small, "Fit", 0f, false, any && LastKey() < v.Length - 1e-6, "photo:fit", "End the timeline at its last key.")) Anim(DoFit);
        d = FlowSteps(b, small, "Speed", Times(v.Speed), 44f, true, "photo:speed", "How fast the timeline plays.", StripSpeed, v.Speed, 0.1f, 8f);
        if (d != 0) Anim(DoSpeed, 0, Step(t.Speeds, v.Speed, d));

        TimeTrack(b, small, any);
        if (!t.Tight || !t.Starts || !sky) KeyControls(b, small, sel, keyed);
        if (sky && (!t.Tight || t.Starts)) StartControls(b, small, v.SkyKeys > 0);
        return t.Fy + S.RowH - top;
    }

    /// <summary>Where <see cref="PhotoStripState.Times"/> has key <paramref name="i"/> of <paramref name="track"/>.</summary>
    private static int Slot(int track, int i) => track * MaxKeys + i;

    /// <summary>The time of the last key on any track, 0 with none.</summary>
    private static double LastKey()
    {
        PhotoStripState t = S.Strip;
        double last = 0;
        for (int track = 0; track < Lanes; track++)
            if (t.Counts[track] > 0) last = Math.Max(last, t.Times[Slot(track, t.Counts[track] - 1)]);
        return last;
    }

    private static void KeyControls(VertexBatch b, GlyphAtlas small, bool sel, bool keyed)
    {
        PhotoStripState t = S.Strip;
        ref RustHost.PhotoAnimView v = ref t.V;
        if (v.Lane == LaneCamera && FlowButton(b, small, "Add point", 0f, false, v.State != AnimPlaying, "photo:addpoint", AddPointTip)) AddPoint();
        bool cam = v.Lane == LaneCamera, there = v.Target >= 0 && v.State != AnimPlaying;
        // lit while the camera has flown off the key: what you see is not in it yet
        if (FlowButton(b, small, there ? t.ReplaceLabel : "Add key", MathF.Max(UiText.Measure(small, t.ReplaceLabel), UiText.Measure(small, "Add key")),
                       there && cam && v.CamHeld == 0, !cam || v.State != AnimPlaying, there ? cam ? "photo:replacecamera" : "photo:replace" : "photo:setkey",
                       !there ? "A new key here, at the playhead, with what you see now."
                       : cam ? "The camera as it is now goes into this key, in place of what it had: fly to where it should be, then press. The key keeps its time. " +
                               "Flying never changes a key by itself."
                       : "What you see now goes into this key, in place of what it had. Moving any control on the tab does this by itself.")
            && !Anim(there ? DoReplace : DoSetKey))
            Say(v.Lane == LaneSky && RustHost.cxrs_photo_sky() == 0 ? "The CX sky is off: switch it on in the Sky tab first." : "The track is full: delete a key first.");
        if (FlowButton(b, small, "Duplicate", 0f, false, sel, "photo:duplicate", "The selected key again, a little later.")) Anim(DoDuplicate);
        if (FlowButton(b, small, "Delete", 0f, false, sel, "photo:delete", "Remove the selected key.")) Anim(DoDelete);
        FlowKeyName(b, small);
        for (int e = 0; e <= EaseCurve; e++)
            if (FlowButton(b, small, t.EaseNames[e], 0f, sel && v.SelEase == e, sel, "photo:ease",
                           "On to the next key. Smooth runs through the keys on one curve; Linear keeps one speed; Hold stands still, then cuts; Curve is yours to draw."))
                Anim(DoEase, e);
        int d = v.Lane != LaneSky ? 0 : FlowSteps(b, small, "Days", Number(v.SelDays, ""), 30f, sel, "photo:days",
                      "Whole days that pass on the way to the next key, besides the hours between them. The hour only ever runs forward.", StripDays, v.SelDays, 0f, 30f);
        if (d != 0) Anim(DoDays, (int)v.SelDays + d);
        if (FlowButton(b, small, Asking(DoClear, "Clear"), AskW(small, "Clear"), false, keyed, "photo:clear",
                       "Every key off this track, and what it moved goes back to what it was before the first. The other tracks keep theirs."))
            Preset(DoClear, 0, v.Keys);
    }

    private static void StartControls(VertexBatch b, GlyphAtlas small, bool keyed)
    {
        PhotoStripState t = S.Strip;
        ref RustHost.PhotoAnimView v = ref t.V;
        int d = FlowSteps(b, small, "Run time", Named(t.Runs, t.RunNames, v.Run), 116f, !keyed, "photo:run",
                      "How fast the time of day runs when you press Play with no keys, forward or back. With keys, the keys set the hour.");
        if (d != 0) Anim(DoRun, 0, Step(t.Runs, v.Run, d));
        d = FlowSteps(b, small, "Sky motion", v.Motion == 0 ? "still" : Times(v.Motion), 44f, true, "photo:motion",
                      "How fast the sky itself moves: drifting clouds, the aurora, twinkling stars. Turn it up for a time-lapse, or to still for " +
                      "a photograph.", StripMotion, v.Motion, 0f, 120f);
        if (d != 0) Anim(DoMotion, 0, Step(t.Motions, v.Motion, d));

        if (FlowButton(b, small, Asking(DoDayPasses, "Day passes"), AskW(small, "Day passes"), false, true, "photo:day",
                       "A start: once round the clock in a minute, Selune and her Tears by night. It makes ordinary keys; change them as you like."))
            Preset(DoDayPasses, 0, v.SkyKeys);
        if (FlowButton(b, small, Asking(DoStorm, "Storm rolls in"), AskW(small, "Storm rolls in"), false, true, "photo:storm",
                       "A start: a clear sky clouds over, storms and clears. It makes ordinary keys; change them as you like."))
            Preset(DoStorm, 0, v.SkyKeys);
        int n = S.LookIds.Length;
        if (n > 0)
        {
            t.Look = Math.Clamp(t.Look, 0, n - 1);
            Together(MathF.Max(AskW(small, "Into look:"), UiText.Measure(small, "Into look:")) + 1.6f * S.Pad + S.Gap + 1.6f * S.RowH + 88f * S.Sc);
            if (FlowButton(b, small, Asking(DoLook, "Into look:"), AskW(small, "Into look:"), false, true, "photo:into",
                           "A start: from the sky you see into the look beside this button, and back."))
                Preset(DoLook, t.Look, v.SkyKeys);
            d = FlowSteps(b, small, "", S.LookIds[t.Look], 88f, true, "photo:intolook", S.LookTips[t.Look]);
            if (d != 0) t.Look = (t.Look + d + n) % n;
        }
    }

    private static void Play()
    {
        byte r = RustHost.cxrs_photo_anim_do(DoPlay, 0, 0);
        if (r == 2) Say("Free placement holds the sun still: pick By hour.");
        else if (r == 0) Say("Nothing to play yet: add a camera point or set a key first.");
    }

    /// <summary>A press that replaces <paramref name="keys"/> keys: at once when there are none, else on the second press.</summary>
    private static void Preset(uint cmd, int arg, uint keys)
    {
        PhotoStripState t = S.Strip;
        if (keys > 0 && !(t.Ask == cmd && Environment.TickCount64 < t.AskUntil))
        {
            t.Ask = cmd;
            t.AskUntil = Environment.TickCount64 + 4000;
            Say("That drops the keys you have: press it again.");
            return;
        }
        if (t.Ask == cmd) S.StatusUntil = 0;
        t.Ask = 0;
        Anim(cmd, arg);
    }

    private static string Asking(uint cmd, string label)
        => S.Strip.Ask == cmd && Environment.TickCount64 < S.Strip.AskUntil ? Sure : label;

    private const string Sure = "Sure?";

    /// <summary>The width of a button that may ask: the same either way, so what is pressed twice stays under the pointer.</summary>
    private static float AskW(GlyphAtlas small, string label) => MathF.Max(UiText.Measure(small, label), UiText.Measure(small, Sure));

    // ---- the flow ----

    /// <summary>Room for a control <paramref name="w"/> wide: here, or at the start of the next line.</summary>
    private static float Flow(float w)
    {
        PhotoStripState t = S.Strip;
        if (t.Fx > t.Fx0 && t.Fx + w > t.Fx1)
        {
            t.Fx = t.Fx0;
            t.Fy += S.RowH + S.Gap;
        }
        float x = t.Fx;
        t.Fx += w + S.Gap;
        return x;
    }

    /// <summary>The next controls, <paramref name="w"/> wide in all, stay on one line where a line has room for them.</summary>
    private static void Together(float w)
    {
        if (S.Strip.Fx + w > S.Strip.Fx1) NextLine();
    }

    private static void NextLine()
    {
        PhotoStripState t = S.Strip;
        if (t.Fx <= t.Fx0) return;
        t.Fx = t.Fx0;
        t.Fy += S.RowH + S.Gap;
    }

    private static void Aimed(string label, float x, float y)
    {
        if (S.Strip.Aiming) S.Strip.Aim.Append(CultureInfo.InvariantCulture, $" {label} {x:0},{y:0};");
    }

    private static bool FlowButton(VertexBatch b, GlyphAtlas small, string label, float labelW, bool active, bool enabled, string key, string tip)
    {
        float w = MathF.Round(MathF.Max(labelW, UiText.Measure(small, label)) + 1.6f * S.Pad), x = Flow(w), y = S.Strip.Fy;
        if (!S.Strip.Paint) return false;
        Aimed(label, x + w * 0.5f, y + S.RowH * 0.5f);
        if (Hot(x, y, x + w, y + S.RowH)) Hover(key, tip, x, y, y + S.RowH);
        return PlainButton(b, UiChrome.FlatOnly, small, label, x, y, x + w, y + S.RowH, active, enabled);
    }

    /// <summary>A name, two arrows and the value between them; -1 or 1 on an arrow's press. A <paramref name="typed"/> value
    /// (<c>Strip*</c>) can be typed too, from <paramref name="lo"/> to <paramref name="hi"/>.</summary>
    private static int FlowSteps(VertexBatch b, GlyphAtlas small, string name, ReadOnlySpan<char> value, float valueW, bool enabled, string key, string tip,
                                 int typed = -1, double v = 0, float lo = 0f, float hi = 0f)
    {
        float nameW = name.Length > 0 ? MathF.Round(UiText.Measure(small, name) + S.Gap) : 0f;
        float bw = MathF.Round(S.RowH * 0.8f), vw = MathF.Round(valueW * S.Sc), w = nameW + 2f * bw + vw, x = Flow(w), y = S.Strip.Fy, y1 = y + S.RowH;
        if (!S.Strip.Paint) return 0;
        if (name.Length > 0) UiText.Draw(b, small, name, x, Baseline(small, y, S.RowH), enabled ? Tx2 : Tx3, x + nameW);
        float a0 = x + nameW, a1 = a0 + bw + vw;
        Aimed(name + ">", a1 + bw * 0.5f, y + S.RowH * 0.5f);
        float tw = UiText.Measure(small, value);
        if (Hot(x, y, x + w, y1)) Hover(key, tip, x, y, y1);
        if (typed >= 0 && enabled) ValueBox(b, small, IdStrip | typed, value, (float)v, lo, hi, typed == StripSpeed ? 0.1f : 1f, a0 + bw + 2f, y, a1 - 2f, y1, scrolled: false);
        else UiText.DrawTyped(b, small, value, MathF.Round(a0 + bw + MathF.Max(0f, (vw - tw) * 0.5f)), Baseline(small, y, S.RowH), enabled ? Hi : Tx3, a1);
        if (!enabled) return 0;
        if (TextButton(b, UiChrome.FlatOnly, small, "<", a0, y, a0 + bw, y1, false, scrolled: false)) return -1;
        return TextButton(b, UiChrome.FlatOnly, small, ">", a1, y, a1 + bw, y1, false, scrolled: false) ? 1 : 0;
    }

    /// <summary><paramref name="v"/> with <paramref name="unit"/>, in the strip's own buffer: read before the next call.</summary>
    private static ReadOnlySpan<char> Number(double v, string unit)
    {
        char[] f = S.Strip.Fmt;
        if (!v.TryFormat(f, out int n, "0.#", CultureInfo.InvariantCulture)) return "";
        unit.CopyTo(0, f, n, unit.Length);
        return f.AsSpan(0, n + unit.Length);
    }

    /// <summary>"x1.5", in the strip's own buffer.</summary>
    private static ReadOnlySpan<char> Times(double v)
        => S.Strip.Fmt.AsSpan().TryWrite(CultureInfo.InvariantCulture, $"x{v:0.##}", out int n) ? S.Strip.Fmt.AsSpan(0, n) : "";

    /// <summary>What was typed into one of the strip's boxes.</summary>
    private static void PutStrip(int which, float v)
    {
        switch (which)
        {
            case StripLength:
                Anim(DoLength, 0, v);
                if (LastKey() > v) Say("It ends at the last key: move that first.");
                break;
            case StripKeyTime:
                Anim(DoMove, 0, v);
                break;
            case StripDays:
                Anim(DoDays, (int)v);
                break;
            case StripHead:
                Anim(DoScrub, 0, v);
                break;
            case StripSpeed:
                Anim(DoSpeed, 0, v);
                break;
            case StripMotion:
                Anim(DoMotion, 0, v);
                break;
        }
    }

    /// <summary>"12.3 s": where the playhead stands, which can be typed, or the running hour.</summary>
    private static void FlowTime(VertexBatch b, GlyphAtlas small)
    {
        PhotoStripState t = S.Strip;
        float w = MathF.Round(64f * S.Sc), x = Flow(w);
        if (!t.Paint) return;
        ReadOnlySpan<char> s;
        if (t.V.Running != 0)
        {
            int min = (int)(S.Scene[SceneHour] * 60f) % 1440;
            t.Fmt[0] = (char)('0' + min / 600);
            t.Fmt[1] = (char)('0' + min / 60 % 10);
            t.Fmt[2] = ':';
            t.Fmt[3] = (char)('0' + min % 60 / 10);
            t.Fmt[4] = (char)('0' + min % 10);
            s = t.Fmt.AsSpan(0, 5);
        }
        else
        {
            if (!t.V.Head.TryFormat(t.Fmt, out int n, "0.0", CultureInfo.InvariantCulture)) return;
            " s".CopyTo(0, t.Fmt, n, 2);
            ValueBox(b, small, IdStrip | StripHead, t.Fmt.AsSpan(0, n + 2), (float)t.V.Head, 0f, (float)t.V.Length, 1f, x, t.Fy, x + w - S.Gap, t.Fy + S.RowH, scrolled: false);
            return;
        }
        UiText.DrawTyped(b, small, s, x + w - S.Gap - UiText.Measure(small, s), Baseline(small, t.Fy, S.RowH), Hi, x + w);
    }

    /// <summary>"Key 2 of 4" and its time, which can be typed, or that none is selected.</summary>
    private static void FlowKeyName(VertexBatch b, GlyphAtlas small)
    {
        PhotoStripState t = S.Strip;
        float w = MathF.Round(76f * S.Sc), x = Flow(w), bw = MathF.Round(54f * S.Sc);
        if (t.Paint) KeyName(b, small, x, w);
        // its place stays when nothing is selected, so the buttons after it do not move
        x = Flow(bw);
        if (t.Paint && t.V.Sel >= 0) ValueBox(b, small, IdStrip | StripKeyTime, Number(t.V.SelTime, " s"), (float)t.V.SelTime, 0f, (float)t.V.Length, 0.5f, x, t.Fy, x + bw, t.Fy + S.RowH, scrolled: false);
    }

    private static void KeyName(VertexBatch b, GlyphAtlas small, float x, float w)
    {
        PhotoStripState t = S.Strip;
        ReadOnlySpan<char> s = "No key";
        if (t.V.Sel >= 0)
        {
            "Key ".CopyTo(0, t.Fmt, 0, 4);
            int at = 4;
            (t.V.Sel + 1).TryFormat(t.Fmt.AsSpan(at), out int n, default, CultureInfo.InvariantCulture);
            at += n;
            " of ".CopyTo(0, t.Fmt, at, 4);
            at += 4;
            t.V.Keys.TryFormat(t.Fmt.AsSpan(at), out n, default, CultureInfo.InvariantCulture);
            s = t.Fmt.AsSpan(0, at + n);
        }
        UiText.DrawTyped(b, small, s, x, Baseline(small, t.Fy, S.RowH), t.V.Sel >= 0 ? Tx : Tx3, x + w);
    }

    // ---- the track ----

    /// <summary>The timeline: a track for each tab, seconds under them, a marker per key
    /// (hollow where it holds), the playhead. A press on a marker takes the key and drags it in time; anywhere else it drags
    /// the playhead, which settles on a key of that track it comes near. Either makes the track the controls' own.</summary>
    private static void TimeTrack(VertexBatch b, GlyphAtlas small, bool keyed)
    {
        PhotoStripState t = S.Strip;
        ref RustHost.PhotoAnimView v = ref t.V;
        NextLine();
        float nameW = 0f;
        foreach (string name in S.TabNames) nameW = MathF.Max(nameW, UiText.Measure(small, name));
        nameW = MathF.Round(nameW + 2f * S.Gap);
        float x0 = t.Fx0 + nameW + 8f * S.Sc, x1 = t.Fx1 - 8f * S.Sc, y = t.Fy, lane = MathF.Round(S.RowH * 0.8f), h = lane * Lanes, ty = y + h, numH = small.LineHeight;
        t.Fy = ty + numH + S.Gap;
        if (!t.Paint) return;
        if (t.Aiming) t.Aim.Append(CultureInfo.InvariantCulture, $" tracks {x0:0}..{x1:0},{y + lane * 0.5f:0}+{lane:0};");
        float px = (x1 - x0) / (float)Math.Max(v.Length, 1e-3);
        for (int row = 0; row < Lanes; row++)
        {
            int l = S.Order[row];
            float ly = y + row * lane;
            bool active = l == v.Lane, hot = Hot(t.Fx0, ly, x0, ly + lane);
            if (active) Fill(b, t.Fx0, ly, t.Fx1, ly + lane, CatBg, 0.9f);
            UiText.Draw(b, small, S.TabNames[l], t.Fx0 + S.Gap, Baseline(small, ly, lane), active || hot ? Hi : Tx3, x0);
            Fill(b, x0, ly + lane * 0.5f - S.Sc, x1, ly + lane * 0.5f + S.Sc, Tx3, active ? 0.6f : 0.35f);
            if (hot) Hover(t.LaneTips[l], t.LaneTips[l], t.Fx0, ly, ly + lane);
            if (Clicked(t.Fx0, ly, x0 - 8f * S.Sc, ly + lane))
            {
                S.StatusUntil = 0;
                Anim(DoLane, l);
            }
        }
        double tick = t.Ticks[^1];
        foreach (double s in t.Ticks)
            if (s * px >= 46f * S.Sc) { tick = s; break; }
        for (double s = 0; s <= v.Length + 1e-6; s += tick)
        {
            float x = MathF.Round(x0 + (float)s * px);
            Fill(b, x, y, x + 1f, ty, Tx3, 0.35f);
            ReadOnlySpan<char> num = Number(s, "");
            float nw = UiText.Measure(small, num);
            UiText.DrawTyped(b, small, num, MathF.Round(Math.Clamp(x - nw * 0.5f, t.Fx0, t.Fx1 - nw)), MathF.Round(ty + small.Ascent), Tx3, t.Fx1);
        }
        if (!keyed && v.State == AnimStopped)
        {
            string hint = v.Lane == LaneCamera ? "No keys yet. Fly somewhere and press Add point, fly on and press it again, then Play."
                : v.Lane != LaneSky ? "No keys yet. Add key keeps what you see here; go on in time, change something, and it moves from one to the other."
                : t.Tight ? "No keys yet: see More." : "No keys yet. Play runs the time of day; Add key keeps this sky here; or start from one of the buttons below.";
            float hy = y + Array.IndexOf(S.Order, (int)v.Lane) * lane;
            Fill(b, x0 + 10f * S.Sc, hy + 1f, MathF.Min(x1, x0 + 22f * S.Sc + UiText.Measure(small, hint)), hy + lane - 1f, CatBg);
            UiText.Draw(b, small, hint, x0 + 16f * S.Sc, Baseline(small, hy, lane), Tx2, x1);
        }
        float kw = MathF.Round(4f * S.Sc), grab = 7f * S.Sc;
        int near = -1, over = S.Order[(int)Math.Clamp((S.My - y) / lane, 0f, Lanes - 1f)];
        for (int row = 0; row < Lanes; row++)
        {
            int l = S.Order[row];
            float ly0 = y + row * lane + lane * 0.14f, ly1 = y + (row + 1) * lane - lane * 0.14f;
            for (int i = 0; i < t.Counts[l]; i++)
            {
                float x = x0 + (float)t.Times[Slot(l, i)] * px;
                bool sel = l == v.Lane && i == v.Sel;
                if (l == over && MathF.Abs(S.Mx - x) <= grab && S.My >= y && S.My < ty
                    && (near < 0 || sel || MathF.Abs(S.Mx - x) < MathF.Abs(S.Mx - x0 - (float)t.Times[Slot(l, near)] * px)))
                    near = i;
                ChromeCol col = sel ? Accent : l == v.Lane ? Tx : Tx2;
                if (t.Eases[Slot(l, i)] == EaseHold) Outline(b, x - kw, ly0, x + kw, ly1, col);
                else Fill(b, x - kw, ly0, x + kw, ly1, col);
            }
        }
        float hx = x0 + (float)v.Head * px;
        Fill(b, hx - S.Sc, y, hx + S.Sc, ty, Hi);
        Fill(b, hx - 4f * S.Sc, y - 2f * S.Sc, hx + 4f * S.Sc, y + 2f * S.Sc, Hi);

        if (Hot(x0, y, x1, ty))
            Hover("photo:track", near >= 0 ? "A key: press to stand on it, drag it in time." : "Drag to look at any moment. Near a key you stand on it, and the controls edit it.", hx, y, ty);
        if (Clicked(x0 - 8f * S.Sc, y, t.Fx1, ty + numH))
        {
            if (S.PressY < ty) Anim(DoLane, over);
            if (near >= 0)
            {
                Anim(DoSelect, near);
                S.Drag = IdKey;
            }
            else S.Drag = IdTrack;
        }
        double at = Math.Clamp((S.Mx - x0) / px, 0.0, v.Length);
        if (S.Drag == IdTrack) Anim(DoScrub, (int)(5f * S.Sc / px * 1000f), at);
        // a press that has not moved is only a press: the key keeps its time to the millisecond
        else if (S.Drag == IdKey && MathF.Abs(S.Mx - S.PressX) > 3f * S.Sc) Anim(DoMove, 0, Math.Round(at, 1));
    }

    /// <summary>Off-device proof of the strip: its struct is Rust's size, its rect clears the toolset at every size it is
    /// checked at, its steps walk their lists, and a day made, played and dropped through the C ABI allocates nothing
    /// managed per frame and leaves the session as it was.</summary>
    private static void CheckStrip(Checker check)
    {
        check.Expect(sizeof(RustHost.PhotoAnimView) == 176, $"PhotoAnimView is Rust's AnimView, 176 bytes ({sizeof(RustHost.PhotoAnimView)})");
        CheckFilm(check);
        foreach ((int vw, int vh, float s) in new[] { (1280, 720, 1f), (1280, 720, 1.5f), (1280, 720, 2f), (1920, 1080, 1f), (3840, 2160, 2f) })
        {
            Rect(vw, vh, s, 26f * s, WidthDefault, HeightDefault, full: true, 0, out float px, out _, out _, out _);
            StripRect(vh, s, px, 200f * s, out float x, out float y, out float w, out float h);
            check.Expect(x >= 0f && x + w < px && w >= 300f * MathF.Min(s, 1.5f) && y >= 0f && y + h <= vh,
                         $"the strip fits left of the toolset at {vw}x{vh} scale {s} ({x},{y} {w}x{h}, toolset at {px})");
        }
        PhotoStripState t = S.Strip;
        check.Expect(Step(t.Lengths, 60, 1) == 90 && Step(t.Lengths, 50, -1) == 45 && Step(t.Lengths, 600, 1) == 600 && Step(t.Motions, 0, -1) == 0,
                     "an arrow goes to the next step in its list, from between two as well, and stays at the ends");
        check.Expect(t.Runs.Length == t.RunNames.Length && Named(t.Runs, t.RunNames, 0.4) == "24 h in 1 min" && Times(1.5).SequenceEqual("x1.5"), "every step has its name");
        if (RustHost.FreeCamActive || RustHost.cxrs_photo_sky() != 0) return;
        RustHost.PhotoAnimView v = default;
        RustHost.cxrs_photo_enter();
        RustHost.cxrs_photo_set_sky(1);
        bool made = Anim(DoOn, 1) && Anim(DoDayPasses);
        double now = 1000.0;
        for (int i = 0; i < 100; i++)
        {
            RustHost.cxrs_photo_flush(now += 0.05);
            RustHost.cxrs_photo_anim_view(&v); // the runtime makes each import's stub on its first call
        }
        AllocMark mark = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            RustHost.cxrs_photo_flush(now += 0.05);
            RustHost.cxrs_photo_anim_view(&v);
        }
        long bytes = mark.Delta();
        check.Expect(made && v.Keys == 4 && v.State == AnimPlaying && Math.Abs(v.Head - 10.0) < 0.1, $"Day passes makes four keys and plays ({v.Keys} keys, at {v.Head:0.##} s)");
        check.Expect(bytes == 0, $"a playing frame allocates nothing managed ({bytes} bytes in 100)");
        Anim(DoClear);
        Anim(DoMotion, 0, 1);
        Anim(DoOn);
        RustHost.cxrs_photo_leave(now);
        RustHost.cxrs_photo_set_sky(0);
        RustHost.cxrs_photo_anim_view(&v);
        check.Expect(v.On == 0 && v.Keys == 0 && v.State == AnimStopped && SkyEngine.Status().EndsWith("local: none", StringComparison.Ordinal),
                     "cleared and left, no key, no line and no animation stays behind");
    }
}
