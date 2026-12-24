using System;
using System.Globalization;
using System.IO;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>Photo mode's toolset: a panel docked bottom-right while photo mode is on, with a tab strip: Sky, Camera
/// (<c>PhotoPanel.Camera.cs</c>), with the lens, the camera's path and the picture, and Color (<c>PhotoPanel.Color.cs</c>),
/// where the player builds a LUT. The Sky tab turns the CX sky on for this player alone and tunes it: a look, the scene (the hour or
/// the sun, moon and stars by hand), the weather, the sky's events, and every field a look sets, in sections drawn
/// from the schema's generated table (<c>cxrs_photo_ui_row</c>), so a new field shows up with no change here. The
/// edits live in Rust (<c>cx_core::alloy::sky::photo</c>) and reach the sky through the local lines <c>/sky</c> uses.
/// The panel is not drawn while hidden, so it is never in a screenshot then, and it takes the pointer only over its
/// own rect: the camera keeps the keys and the rest of the screen.</summary>
internal static unsafe partial class PhotoPanel
{
    private const int ButtonLeft = 1;
    private const uint KindAmount = 0, KindColour = 2, KindVector = 3;
    private const int SceneHour = 0, SceneSunAz = 1, ScenePhase = 5, SceneStars = 6, SceneCover = 7, SceneStorm = 8, SceneTintR = 9;
    private const int SceneSlots = 12;
    private const byte EventFlash = 0, EventComet = 1, EventBolt = 2, EventSheet = 3, EventHold = 4;
    /// <summary>The Moon row's hint codes (<c>cx_core::alloy::sky::photo::HINT_*</c>): 0 none, up to 5.</summary>
    private const int HintCodes = 6;
    /// <summary>"Copy as 2DA row" writes here, beside cx.cfg, when there is no clipboard.</summary>
    internal const string ExportFile = "cx_photosky.2da";

    // What a press or a drag is on: the kind in the top byte, the row or slot below it.
    private const int IdFieldSlider = 1 << 24, IdSceneSlider = 2 << 24;
    /// <summary>A field slider's id under its kind: the row, then this many bits for the element of it.</summary>
    private const int ElementBits = 12;

    private const int TabSky = 0, TabColor = 1, TabCamera = 2;

    private sealed class PhotoPanelState
    {
        public ExtenderLog? Log;
        public Window? Win;
        public readonly QuantityPrompt.FacePair Faces = new("photo");
        public readonly ThemedSkin Skin = new();
        public readonly Tooltip Tip = new();
        public readonly ScrollColumn Scroll = new() { BarWidthPx = 8f };
        public VertexBatch? Batch;
        public bool Ready, WasOn, TableRead;
        /// <summary>The tab shown: <see cref="TabSky"/>, <see cref="TabCamera"/> or <see cref="TabColor"/>.</summary>
        public int Tab;

        // The generated table, read once: its rows in drawing order, their labels and tooltips, and its sections.
        public RustHost.PhotoUiRow[] Rows = [];
        public string[] Labels = [], Tips = [];
        public int[] GroupStart = [], GroupEnd = [], GroupChanged = [];
        public string[] GroupTitles = [];
        public bool[] GroupOpen = [];

        // What the tab shows, read each drawn frame into these (no allocation).
        public readonly float[] Vals = new float[SkyEngine.BlockFloats];
        public byte[] Touched = [];
        public readonly float[] Scene = new float[SceneSlots];
        public readonly byte[] SceneTouched = new byte[SceneSlots];
        public readonly float[] SceneLo = new float[SceneSlots], SceneHi = new float[SceneSlots];
        public readonly string[] SceneLabels =
            ["Hour", "Sun azimuth", "Sun elevation", "Selune azimuth", "Selune elevation", "Selune phase", "Star rotation",
             "Cloud cover", "Storm", "red", "green", "blue"];
        public readonly string[] SceneTips =
            ["The hour of the day the sun, Selune and the stars are placed by (0 to 24).",
             "The sun's compass bearing in degrees.", "The sun's height above the horizon in degrees.",
             "Selune's compass bearing in degrees.", "Selune's height above the horizon in degrees.",
             "Selune's phase: 0 new, 0.25 first quarter, 0.5 full, 0.75 last quarter. Her face shows it wherever she stands.",
             "How far the night sky has turned, in degrees.",
             "How much of the sky the clouds cover.", "How stormy the weather is: darker, heavier clouds and lightning.",
             "The clouds' tint, red.", "The clouds' tint, green.", "The clouds' tint, blue."];
        /// <summary>The Moon row's hint lines by code, read from Rust the first time each shows.</summary>
        public readonly string?[] Hints = new string?[HintCodes];
        public byte Hint;
        public readonly string[] Rgb = ["red", "green", "blue"];
        public readonly string[] Xyzw = ["x", "y", "z", "w"];
        /// <summary>An array's component labels, "1" on, grown once to the widest array.</summary>
        public string[] Index = [];

        // The looks in the loaded cx_skylooks.2da; -1 is the server's sky.
        public string[] LookIds = [], LookTips = [];
        public int LookIdx = -1;

        // Input: the pointer, a press the next draw pass takes, and what a held button drags.
        public float Mx = -1f, My = -1f, PressX, PressY;
        public bool Press;
        public int Drag;
        public float ViewTop, ViewBottom;
        public object? TipKey;
        public string TipText = "";
        public float TipX, TipTop, TipBottom;

        // The status line: a passing message, Rust's last refusal and the changed count, each made only on change.
        public string Status = "";
        public long StatusUntil;
        public string Error = "";
        public nuint ErrorLen;
        public uint Changed = uint.MaxValue;
        public int ChangedLook = int.MinValue;
        public string ChangedText = "";
        public string HideKey = "\0", HideLabel = "", HideTip = "";
        public readonly char[] Fmt = new char[32];

        // This frame's measures.
        public float Sc, Pad, RowH, Gap;
        public readonly PhotoStripState Strip = new();
        public readonly PhotoSavedState SkySaved = new(40), ColorSaved = new(16);
        public readonly PhotoColorState Color = new();
        public readonly PhotoFilmState Film = new();
        /// <summary>The rect last written to the log, so a move or resize is logged once.</summary>
        public float LogX = -1f, LogY, LogW, LogH;
    }

    private static readonly PhotoPanelState S = new();

    /// <summary>Where "Copy as 2DA row" writes when the clipboard is missing: the CX user folder, beside cx.cfg.</summary>
    internal static string ExportPath => EngineLink.ConfigPath(ExportFile);

    /// <summary>Builds the panel's window and its frame tick. Called once from <see cref="PhotoModeService"/>.</summary>
    internal static void Attach(ExtenderLog log)
    {
        S.Log = log;
        S.Faces.DeferInitial(FontRegistry.DefaultName);
        S.Win = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.BelowNui,
            Focusable = false,
            CapturesPointer = true,
            DrawContent = Draw,
            OnMouseButton = OnMouseButton,
            OnMouseMotion = OnMouseMotion,
            OnMouseWheel = OnMouseWheel,
            OnKey = OnKey,
            OnText = OnText,
            OnFocusLost = StopTyping,
            HitTestOverride = HitTest,
        };
        FrameRegistry.Global.Register(FramePhase.Start, 53, Tick, "PhotoPanel.tick", log);
        S.Ready = true;
    }

    /// <summary>Photo mode is on, its toolset is not hidden, and the player is in the world.</summary>
    private static bool Shown() => S.Ready && RustHost.PhotoPanelShown && GameGate.InWorld;

    private static bool Inside(float px, float py)
        => S.Win is { } w && px >= w.X && px < w.X + w.W && py >= w.Y && py < w.Y + w.H || InsideStrip(px, py);

    private static bool HitTest(float px, float py) => Shown() && Inside(px, py);

    // ---- the session ----

    /// <summary>Photo mode's edges: entry puts the player's sky edits back, leaving lets the lines go and keeps the
    /// edits. While photo mode is off this is one read of a flag.</summary>
    private static void Tick()
    {
        bool on = RustHost.FreeCamActive;
        if (on != S.WasOn)
        {
            S.WasOn = on;
            if (on) Enter();
            else Leave();
        }
        if (Saved.Typing && !Shown()) StopTyping();
        if (!on) return;
        RustHost.cxrs_photo_flush(SkyEngine.NowSec);
        TickColor();
    }

    private static void Enter()
    {
        RustHost.cxrs_photo_enter();
        ReadTable();
        ReadLooks();
        if (S.SkySaved.Open) ReadSkies();
        if (S.Tab == TabColor) EnterColor();
        S.Press = false;
        S.Drag = 0;
        S.Status = "";
    }

    private static void Leave()
    {
        RustHost.cxrs_photo_leave(SkyEngine.NowSec);
        S.Press = false;
        LetGo();
        LutPass.ShowLook(LutPass.LookShown.Off);
        S.Tip.Cut();
    }

    /// <summary>The generated table, once: the rows, their labels and tooltips, the sections.</summary>
    private static void ReadTable()
    {
        if (S.TableRead) return;
        uint n = RustHost.cxrs_photo_ui_count();
        var rows = new RustHost.PhotoUiRow[n];
        var labels = new string[n];
        var tips = new string[n];
        int groups = 0;
        uint lastGroup = uint.MaxValue;
        for (uint i = 0; i < n; i++)
        {
            RustHost.PhotoUiRow r;
            if (RustHost.cxrs_photo_ui_row(i, &r) == 0) return;
            rows[i] = r;
            string name = RustHost.PhotoUiText(i, 0);
            labels[i] = Humanize(name);
            tips[i] = name + ": " + RustHost.PhotoUiText(i, 1);
            if (r.Group != lastGroup) { groups++; lastGroup = r.Group; }
        }
        var start = new int[groups];
        var end = new int[groups];
        var titles = new string[groups];
        int g = -1;
        lastGroup = uint.MaxValue;
        for (int i = 0; i < n; i++)
        {
            if (rows[i].Group != lastGroup)
            {
                g++;
                lastGroup = rows[i].Group;
                start[g] = i;
                titles[g] = RustHost.PhotoUiText((uint)i, 2);
            }
            end[g] = i + 1;
        }
        S.Rows = rows;
        S.Labels = labels;
        S.Tips = tips;
        S.GroupStart = start;
        S.GroupEnd = end;
        S.GroupTitles = titles;
        S.GroupOpen = new bool[groups];
        S.GroupChanged = new int[groups];
        S.Touched = new byte[RustHost.cxrs_photo_field_count()];
        ReadSceneRanges();
        S.TableRead = true;
    }

    private static void ReadSceneRanges()
    {
        float* r3 = stackalloc float[3];
        for (uint slot = 0; slot < SceneSlots; slot++)
        {
            if (RustHost.cxrs_photo_scene_range(slot, r3) == 0) continue;
            S.SceneLo[slot] = r3[0];
            S.SceneHi[slot] = r3[1];
        }
    }

    /// <summary>The looks in the loaded file, and which one the tab draws over. On entry, and again when the file's
    /// look count moves (a module brought its own).</summary>
    private static void ReadLooks()
    {
        uint n = RustHost.cxrs_photo_look_count();
        var ids = new string[n];
        var tips = new string[n];
        for (uint i = 0; i < n; i++)
        {
            ids[i] = RustHost.PhotoLookText(i, 0);
            string desc = RustHost.PhotoLookText(i, 1);
            tips[i] = desc.Length > 0 ? desc : ids[i];
        }
        S.LookIds = ids;
        S.LookTips = tips;
        S.LookIdx = Array.IndexOf(ids, RustHost.PhotoBase());
    }

    /// <summary>A schema name as a label: <c>SKY_NIGHT_ELEV</c> reads "Sky night elev", and the moon goes by her
    /// name: <c>MOON_TINT</c> reads "Selune tint". The 2DA columns keep their own names.</summary>
    private static readonly (string Field, string Body)[] Bodies =
    [
        ("SUN2", "Sun 2"), ("SUN3", "Sun 3"), ("SUN4", "Sun 4"),
        ("MOON2", "Selune 2"), ("MOON3", "Selune 3"), ("MOON4", "Selune 4"),
        ("GALLEON", "Galleon"), ("COLORSPRAY", "Color Spray"), ("ANADIA", "Anadia"), ("COLIAR", "Coliar"),
        ("TORIL", "Toril"), ("KARPRI", "Karpri"), ("CHANDOS", "Chandos"), ("GLYTH", "Glyth"), ("GARDEN", "Garden"),
        ("HCATHA", "H'Catha"),
    ];

    internal static string Humanize(string name)
    {
        if (name.Length == 0) return name;
        if (name == "MOONDISC") return "Selune disc";
        // a body's rows start with its name, which no rule of case spells
        foreach (var (field, body) in Bodies)
            if (name.StartsWith(field, StringComparison.Ordinal) && (name.Length == field.Length || name[field.Length] == '_'))
                return body + name[field.Length..].Replace('_', ' ').ToLowerInvariant();
        var c = new char[name.Length];
        for (int i = 0; i < name.Length; i++)
        {
            char ch = name[i] == '_' ? ' ' : name[i];
            c[i] = i == 0 ? char.ToUpperInvariant(ch) : char.ToLowerInvariant(ch);
        }
        string label = new(c);
        return label.StartsWith("Moon ", StringComparison.Ordinal) ? "Selune" + label[4..]
            : label.Replace(" moon ", " Selune ", StringComparison.Ordinal);
    }

    /// <summary>Why the Sky tab cannot draw here, or null when it can.</summary>
    private static string? Blocked()
    {
        if (!Renderer.On) return "The CX sky needs the Alloy renderer (alloy.enabled).";
        if (SkyEngine.Failed) return "The CX sky failed to start this session; see cx.log.";
        if (SkyEngine.ModeOf(SkyEngine.Engine.V) == 2) return "The sky engine is off in your settings (sky.engine).";
        if (!AlloyRenderer.SceneHasSky) return "This area has no sky (an interior). Step outside to set it.";
        return null;
    }

    // ---- input ----

    private static bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (!Shown())
        {
            S.Press = false;
            LetGo();
            return false;
        }
        S.Mx = x;
        S.My = y;
        if (!down)
        {
            bool had = S.Drag != 0;
            had |= Column.MouseUp();
            LetGo();
            Saved.Name.MouseUp();
            return had || Inside(x, y);
        }
        if (!InNameBox(x, y)) StopTyping();
        if (!Inside(x, y)) return false;
        if (button == ButtonLeft && !Column.MouseDown(x, y))
        {
            S.Press = true;
            S.PressX = x;
            S.PressY = y;
        }
        return true;
    }

    private static bool OnMouseMotion(int x, int y)
    {
        S.Mx = x;
        S.My = y;
        if (!Shown()) return false;
        if (Saved.Typing && Saved.Name.Dragging && S.Faces.Small is { } face)
            return Saved.Name.MouseMove(face, Saved.Bx0 + S.Gap, Saved.Bx1 - S.Gap, x);
        if (Column.MouseMove(x, y)) return true;
        return S.Drag != 0;
    }

    private static bool OnMouseWheel(int dy)
    {
        if (!Shown() || !Inside(S.Mx, S.My)) return false;
        if (InsideStrip(S.Mx, S.My)) return true;
        Column.MouseWheel(dy, S.RowH * 2f);
        return true;
    }

    /// <summary>The press, taken by the first control under it this pass.</summary>
    private static bool Clicked(float x0, float y0, float x1, float y1)
    {
        if (!S.Press || S.PressX < x0 || S.PressX >= x1 || S.PressY < y0 || S.PressY >= y1) return false;
        S.Press = false;
        return true;
    }

    /// <summary>As <see cref="Clicked"/>, for a control in the scrolled column: only its visible part takes it.</summary>
    private static bool ClickedIn(float x0, float y0, float x1, float y1)
        => Clicked(x0, MathF.Max(y0, S.ViewTop), x1, MathF.Min(y1, S.ViewBottom));

    private static bool Hot(float x0, float y0, float x1, float y1)
        => S.Drag == 0 && S.Mx >= x0 && S.Mx < x1 && S.My >= y0 && S.My < y1;

    private static bool HotIn(float x0, float y0, float x1, float y1)
        => Hot(x0, MathF.Max(y0, S.ViewTop), x1, MathF.Min(y1, S.ViewBottom));

    private static void Hover(object key, string text, float x, float top, float bottom)
    {
        S.TipKey = key;
        S.TipText = text;
        S.TipX = x;
        S.TipTop = top;
        S.TipBottom = bottom;
    }

    private static void Say(string text)
    {
        S.Status = text;
        S.StatusUntil = Environment.TickCount64 + 6000;
    }

    // ---- layout ----

    /// <summary>The panel's rect on a <paramref name="vw"/> x <paramref name="vh"/> screen at UI scale
    /// <paramref name="s"/>: docked bottom-right, at most 45% of the width, tall enough for the controls when
    /// <paramref name="full"/>, else just its header and a message.</summary>
    internal static void Rect(int vw, int vh, float s, float rowH, bool full, out float x, out float y, out float w, out float h)
    {
        float margin = MathF.Round(12f * s);
        w = MathF.Round(MathF.Min(400f * s, vw * 0.45f));
        float compact = MathF.Round(rowH * 4.6f + 20f * s);
        h = full ? MathF.Round(MathF.Min(620f * s, vh * 0.86f)) : compact;
        h = MathF.Min(h, vh - 2f * margin);
        x = vw - margin - w;
        y = vh - margin - h;
    }

    // ---- draw ----

    private static void Draw()
    {
        if (!Shown())
        {
            S.Press = false;
            LetGo();
            S.Tip.Cut();
            DrawPictureAlone();
            return;
        }
        if (!S.TableRead || S.Win == null || !S.Faces.Ensure(FontRegistry.DefaultName)) return;
        GlyphAtlas text = S.Faces.Text!, small = S.Faces.Small!;
        VertexBatch b = S.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        b.Reset(text.SolidU, text.SolidV);
        Skin? skin = S.Skin.Begin(S.Log, "");
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0 || vh <= 0) return;

        S.Sc = MathF.Max(0.5f, Metrics.Scale);
        S.Pad = MathF.Round(10f * S.Sc);
        S.Gap = MathF.Round(6f * S.Sc);
        S.RowH = MathF.Round(text.LineHeight + 8f * S.Sc);
        S.TipKey = null;
        bool color = S.Tab == TabColor, camera = S.Tab == TabCamera;
        if (color) RefreshColor();
        else Refresh();
        // in a batch of their own: the toolset's skin is flushed ahead of the panel's
        DrawPicture(b, vw, vh);
        DrawGuides(b, vw, vh);
        if (b.VertexCount > 0) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        b.Reset(text.SolidU, text.SolidV);

        // the Camera tab's switch is the timeline's: its lens and picture work with it off
        bool on = color ? Lut.Enabled.V : camera ? S.Strip.V.On != 0 : RustHost.cxrs_photo_sky() != 0;
        string? blocked = color ? ColorBlocked() : camera ? null : Blocked();
        bool full = camera || on && blocked == null;
        Rect(vw, vh, S.Sc, S.RowH, full, out float x, out float y, out float w, out float h);
        S.Win.X = x;
        S.Win.Y = y;
        S.Win.W = w;
        S.Win.H = h;
        if (x != S.LogX || y != S.LogY || w != S.LogW || h != S.LogH)
        {
            S.LogX = x; S.LogY = y; S.LogW = w; S.LogH = h;
            S.Log?.Info($"PhotoPanel: at {x:0},{y:0} size {w:0}x{h:0}, row {S.RowH:0}, gap {S.Gap:0}, pad {S.Pad:0}, scale {S.Sc:0.##} on {vw}x{vh}");
        }

        UiChrome.Frame(b, skin, x, y, x + w, y + h, 0.94f);
        float x0 = x + S.Pad, x1 = x + w - S.Pad;
        float cy = y + S.Pad * 0.8f;

        // The tab strip: the tabs, what the one shown adds, and the hide button.
        float tx = Tab(b, skin, text, "Sky", TabSky, full, x0, cy);
        tx = Tab(b, skin, text, "Camera", TabCamera, full, tx + 2f * S.Sc, cy);
        tx = Tab(b, skin, text, "Color", TabColor, full, tx + 2f * S.Sc, cy);
        string hide = HideLabel();
        float hideW = MathF.Round(UiText.Measure(small, hide) + 2f * S.Pad);
        float hx0 = x1 - hideW;
        if (full) SavedButton(b, skin, small, tx + S.Gap, cy, hx0 - S.Gap);
        bool hideHot = Hot(hx0, cy, x1, cy + S.RowH);
        UiChrome.Button(b, skin, hx0, cy, x1, cy + S.RowH, active: false, hideHot);
        UiText.Draw(b, small, hide, hx0 + S.Pad, Baseline(small, cy, S.RowH), hideHot ? Hi : Tx2, x1);
        if (hideHot) Hover(S.HideTip, S.HideTip, hx0, cy, cy + S.RowH);
        if (Clicked(hx0, cy, x1, cy + S.RowH))
        {
            RustHost.PhotoSetPanelHidden(true);
            S.Log?.Info("PhotoMode: toolset hidden by its button");
        }
        cy += S.RowH;
        Fill(b, x0, cy, x1, cy + 1f, Border);
        cy += S.Gap;

        // The switch.
        float sy1 = cy + S.RowH, swx0 = x1 - MathF.Round(44f * S.Sc);
        bool animHot = false;
        if (full && !color && !camera) animHot = AnimateButton(b, skin, small, swx0 - S.Gap * 2f, cy);
        bool swHot = !animHot && Hot(x0, cy, x1, sy1);
        string title = color ? "Color grading" : camera ? "Animate" : "CX sky";
        UiText.Draw(b, text, title, x0, Baseline(text, cy, S.RowH), Tx, x1);
        UiText.Draw(b, small, on ? "on" : color || camera ? "off" : "off, the server's sky",
                    x0 + UiText.Measure(text, title) + S.Gap * 2f, Baseline(small, cy, S.RowH), Tx3, x1 - 60f * S.Sc);
        Switch(b, swx0, cy + S.RowH * 0.18f, x1, sy1 - S.RowH * 0.18f, on, swHot);
        if (swHot && color)
            Hover("photo:grading", "Color grading, here and while you play: the same switch as Color grading (LUT) in the settings. " +
                  "What you change on this tab is kept until the game closes; Saved keeps it for good.", x0, cy, sy1);
        else if (swHot && camera) Hover("photo:animate", AnimateTip, x0, cy, sy1);
        else if (swHot)
            Hover("photo:cxsky", "Draw the CX sky engine here, for you alone: your edits sit over the look you pick and " +
                  "are kept until the game closes (Saved keeps them for good). Off lets everything go back to the server's sky.", x0, cy, sy1);
        if (Clicked(x0, cy, x1, sy1))
        {
            if (color) SwitchGrading(!on);
            else if (camera) Anim(DoOn, on ? 0 : 1);
            else RustHost.cxrs_photo_set_sky(on ? (byte)0 : (byte)1);
        }
        cy = sy1 + S.Gap * 0.5f;

        if (!full)
        {
            string off = color ? "Switch it on to make a look of your own." : "Switch it on to pick a look and set the scene.";
            UiText.Draw(b, small, blocked ?? off, x0,
                        Baseline(small, cy, S.RowH), blocked != null ? Warn : Tx3, x1);
            S.Scroll.ContentH = S.Color.Scroll.ContentH = Saved.Scroll.ContentH = 0f;
            StopTyping();
        }
        else
        {
            float footH = color ? StatusH() + S.RowH * 2f + S.Gap * 3f : camera ? StatusH() + S.Gap : S.RowH * 2f + S.Gap * 2f;
            float vy0 = cy, vy1 = y + h - S.Pad - footH;
            if (Saved.Open) SavedContent(b, small, x0, vy0, x1, vy1);
            else if (color) ColorContent(b, small, x0, vy0, x1, vy1);
            else if (camera) CameraContent(b, small, x0, vy0, x1, vy1);
            else Content(b, text, small, x0, vy0, x1, vy1);
            if (color) ColorFooter(b, skin, small, x0, vy1 + S.Gap, x1);
            else if (camera) CameraFooter(b, small, x0, vy1 + S.Gap, x1);
            else Footer(b, skin, small, x0, vy1 + S.Gap, x1);
        }

        if (full && !color) DrawStrip(b, skin, small, vh, x);
        else S.Strip.Drawn = false;
        S.Press = false;
        if (S.TipKey != null) S.Tip.Hover(S.TipKey, S.TipText, S.TipX, S.TipTop, S.TipBottom);
        else S.Tip.Leave();
        S.Tip.Tick();
        S.Tip.DrawThemed(b, small, UiChrome.FlatOnly, vw, vh);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>One tab's button at <paramref name="x0"/>; where it ends. The one shown leads back from its Saved list.</summary>
    private static float Tab(VertexBatch b, Skin? skin, GlyphAtlas text, string label, int tab, bool full, float x0, float cy)
    {
        float x1 = x0 + MathF.Round(UiText.Measure(text, label) + 2.4f * S.Pad), y1 = cy + S.RowH;
        bool shown = S.Tab == tab, hot = Hot(x0, cy, x1, y1);
        UiChrome.Tab(b, skin, x0, cy, x1, y1, active: shown && !(full && Saved.Open), hot);
        UiText.Draw(b, text, label, x0 + 1.2f * S.Pad, Baseline(text, cy, S.RowH), shown || hot ? Hi : Tx2, x1);
        if (Clicked(x0, cy, x1, y1)) PickTab(tab);
        return x1;
    }

    private static void PickTab(int tab)
    {
        if (S.Tab == tab)
        {
            if (Saved.Open) ShowSaved(false);
            return;
        }
        StopTyping();
        LetGo();
        S.Color.UseOnSave = false;
        S.Tab = tab;
        S.Status = "";
        // the strip's controls act on the tab's own track; the picture's belongs to the Camera tab
        if (tab == TabSky) Anim(DoLane, (int)LaneSky);
        else if (tab == TabCamera && S.Strip.V.Lane == LaneSky) Anim(DoLane, (int)LaneCamera);
        if (tab == TabColor && RustHost.FreeCamActive) EnterColor();
    }

    /// <summary>Whatever a held button dragged is let go of.</summary>
    private static void LetGo()
    {
        if (S.Drag != 0)
        {
            ColorLetGo();
            CameraLetGo();
        }
        S.Drag = 0;
    }

    private static float Baseline(GlyphAtlas a, float top, float h) => MathF.Round(top + (h - a.LineHeight) * 0.5f + a.Ascent);

    /// <summary>What Rust holds, into the preallocated arrays; the strings only when they change.</summary>
    private static void Refresh()
    {
        fixed (float* v = S.Vals)
        fixed (byte* t = S.Touched)
            RustHost.cxrs_photo_view(v, (nuint)S.Vals.Length, t, (nuint)S.Touched.Length);
        fixed (float* v = S.Scene)
        fixed (byte* t = S.SceneTouched)
            RustHost.cxrs_photo_scene_view(v, t, SceneSlots);
        RefreshStrip();
        RefreshFilm();
        byte hint = RustHost.cxrs_photo_moon_hint();
        S.Hint = hint < HintCodes ? hint : (byte)0;
        if (S.Hint != 0) S.Hints[S.Hint] ??= RustHost.PhotoMoonHintText(S.Hint);
        if (RustHost.cxrs_photo_look_count() != S.LookIds.Length) ReadLooks();
        nuint el = RustHost.cxrs_photo_error(null, 0);
        if (el != S.ErrorLen)
        {
            S.ErrorLen = el;
            S.Error = RustHost.PhotoError();
        }
        uint changed = RustHost.cxrs_photo_touched_count();
        if (changed != S.Changed || S.LookIdx != S.ChangedLook)
        {
            S.Changed = changed;
            S.ChangedLook = S.LookIdx;
            string over = S.LookIdx < 0 ? "the server's sky" : S.LookIds[S.LookIdx];
            S.ChangedText = changed == 0 ? "No changes over " + over
                : changed == 1 ? "1 field changed over " + over
                : changed.ToString(CultureInfo.InvariantCulture) + " fields changed over " + over;
        }
    }

    private static string HideLabel()
    {
        string k = PhotoMode.PanelKey.V;
        if (!ReferenceEquals(k, S.HideKey))
        {
            S.HideKey = k;
            bool unbound = string.IsNullOrWhiteSpace(k);
            S.HideLabel = unbound ? "Hide" : "Hide (" + k + ")";
            S.HideTip = "Hide the toolset; " + (unbound ? "bind photo.panelkey to bring it back, or enter photo mode again."
                                                         : k + " shows it again.");
        }
        return S.HideLabel;
    }

    private static void Switch(VertexBatch b, float x0, float y0, float x1, float y1, bool on, bool hot)
    {
        Fill(b, x0, y0, x1, y1, on ? Accent : Track);
        Outline(b, x0, y0, x1, y1, hot ? Accent2 : PanelChrome.Frame);
        float k = y1 - y0 - 4f;
        float kx = on ? x1 - 2f - k : x0 + 2f;
        Fill(b, kx, y0 + 2f, kx + k, y1 - 2f, hot ? Hi : Tx);
    }

    // ---- the scrolled column ----

    private static void Content(VertexBatch b, GlyphAtlas text, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        S.Scroll.Scale = S.Sc;
        S.Scroll.SetRect(x0, vy0, x1 - x0 + S.Pad * 0.5f, vy1 - vy0);
        S.ViewTop = vy0;
        S.ViewBottom = vy1;
        float cx1 = x1 - S.Scroll.Width - S.Gap;
        b.ClipY(vy0, vy1);
        float top = S.Scroll.ToScreen(0f), cy = top;

        cy = LookRow(b, text, small, x0, cy, cx1);
        cy = Section(b, small, "Scene", -1, x0, cy, cx1);
        cy = PlaceRow(b, small, x0, cy, cx1);
        if (RustHost.cxrs_photo_place() == 0) cy = SceneSlider(b, small, SceneHour, x0, cy, cx1);
        else
            for (int slot = SceneSunAz; slot <= SceneStars; slot++)
                if (slot != ScenePhase) cy = SceneSlider(b, small, slot, x0, cy, cx1);
        cy = Section(b, small, "Selune", -1, x0, cy, cx1);
        cy = MoonRow(b, small, x0, cy, cx1);
        cy = SceneSlider(b, small, ScenePhase, x0, cy, cx1);
        cy = HintRow(b, small, x0, cy, cx1);
        cy = Section(b, small, "Weather", -1, x0, cy, cx1);
        cy = SceneSlider(b, small, SceneCover, x0, cy, cx1);
        cy = SceneSlider(b, small, SceneStorm, x0, cy, cx1);
        cy = TintRow(b, small, x0, cy, cx1);
        for (int c = 0; c < 3; c++) cy = SceneSlider(b, small, SceneTintR + c, x0, cy, cx1, indent: true);
        cy = Section(b, small, "Events", -1, x0, cy, cx1);
        cy = EventRow(b, small, x0, cy, cx1);

        for (int g = 0; g < S.GroupTitles.Length; g++)
        {
            int changed = 0;
            for (int i = S.GroupStart[g]; i < S.GroupEnd[g]; i++)
                if (S.Rows[i].Field < S.Touched.Length && S.Touched[S.Rows[i].Field] != 0) changed++;
            S.GroupChanged[g] = changed;
            cy = Section(b, small, S.GroupTitles[g], g, x0, cy, cx1);
            if (!S.GroupOpen[g]) continue;
            for (int i = S.GroupStart[g]; i < S.GroupEnd[g]; i++) cy = FieldRows(b, small, i, x0, cy, cx1);
        }
        cy += S.Gap;
        b.ClearClip();
        S.Scroll.ContentH = cy - top;
        S.Scroll.Clamp();
        S.Scroll.Draw(b, C(Grip), null, S.Scroll.Contains(S.Mx, S.My));
    }

    private static bool Visible(float y0, float y1) => y1 > S.ViewTop && y0 < S.ViewBottom;

    /// <summary>A section's title bar; <paramref name="g"/> >= 0 folds a generated section open and shut.</summary>
    private static float Section(VertexBatch b, GlyphAtlas small, string title, int g, float x0, float cy, float x1)
    {
        cy += S.Gap * 0.5f;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            bool hot = g >= 0 && HotIn(x0, cy, x1, y1);
            Fill(b, x0, cy, x1, y1, CatBg, hot ? 1f : 0.85f);
            float tx = x0 + S.Gap;
            if (g >= 0)
            {
                UiText.Draw(b, small, S.GroupOpen[g] ? "-" : "+", tx, Baseline(small, cy, S.RowH), Accent2, x1);
                tx += UiText.Measure(small, "+") + S.Gap;
            }
            float end = UiText.Draw(b, small, title, tx, Baseline(small, cy, S.RowH), hot ? Hi : Tx, x1);
            if (g >= 0 && S.GroupChanged[g] > 0)
            {
                int n = 0;
                S.GroupChanged[g].TryFormat(S.Fmt, out n, default, CultureInfo.InvariantCulture);
                if (n + 9 <= S.Fmt.Length)
                {
                    " changed".CopyTo(0, S.Fmt, n, 8);
                    n += 8;
                }
                UiText.DrawTyped(b, small, S.Fmt.AsSpan(0, n), end + S.Gap * 2f, Baseline(small, cy, S.RowH), Accent, x1);
            }
            if (g >= 0 && ClickedIn(x0, cy, x1, y1)) S.GroupOpen[g] = !S.GroupOpen[g];
        }
        return y1 + S.Gap * 0.5f;
    }

    private static float LookRow(VertexBatch b, GlyphAtlas text, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        float labelW = (x1 - x0) * 0.3f;
        UiText.Draw(b, small, "Look", x0, Baseline(small, cy, S.RowH), Tx2, x0 + labelW);
        float bw = S.RowH, ax0 = x0 + labelW, ax1 = x1;
        int n = S.LookIds.Length;
        if (Arrow(b, small, "<", ax0, cy, ax0 + bw, y1)) PickLook(S.LookIdx <= -1 ? n - 1 : S.LookIdx - 1);
        if (Arrow(b, small, ">", ax1 - bw, cy, ax1, y1)) PickLook(S.LookIdx >= n - 1 ? -1 : S.LookIdx + 1);
        string name = S.LookIdx < 0 ? "Server's sky" : S.LookIds[S.LookIdx];
        float nw = UiText.Measure(text, name), mid = (ax0 + bw + ax1 - bw) * 0.5f;
        UiText.Draw(b, text, name, MathF.Round(MathF.Max(ax0 + bw + S.Gap, mid - nw * 0.5f)), Baseline(text, cy, S.RowH), Hi, ax1 - bw);
        if (HotIn(ax0 + bw, cy, ax1 - bw, y1))
        {
            string tip = S.LookIdx < 0 ? "The sky the server sends; your edits draw over it." : S.LookTips[S.LookIdx];
            Hover(tip, tip, ax0 + bw, cy, y1);
        }
        return y1 + S.Gap * 0.5f;
    }

    private static void PickLook(int idx)
    {
        string id = idx < 0 ? "" : S.LookIds[idx];
        if (RustHost.PhotoSetBase(id)) S.LookIdx = idx;
        else Say("That look is not in the loaded file.");
    }

    private static bool Arrow(VertexBatch b, GlyphAtlas small, string glyph, float x0, float y0, float x1, float y1)
    {
        bool hot = HotIn(x0, y0, x1, y1);
        UiChrome.Button(b, UiChrome.FlatOnly, x0, y0, x1, y1, active: false, hot);
        float gw = UiText.Measure(small, glyph);
        UiText.Draw(b, small, glyph, MathF.Round((x0 + x1 - gw) * 0.5f), Baseline(small, y0, y1 - y0), hot ? Hi : Tx, x1);
        return ClickedIn(x0, y0, x1, y1);
    }

    private static bool TextButton(VertexBatch b, Skin? skin, GlyphAtlas small, string label, float x0, float y0, float x1, float y1,
                                   bool active, bool scrolled)
    {
        bool hot = scrolled ? HotIn(x0, y0, x1, y1) : Hot(x0, y0, x1, y1);
        UiChrome.Button(b, skin, x0, y0, x1, y1, active, hot);
        float lw = UiText.Measure(small, label);
        UiText.Draw(b, small, label, MathF.Round(MathF.Max(x0 + 4f, (x0 + x1 - lw) * 0.5f)), Baseline(small, y0, y1 - y0),
                    active || hot ? Hi : Tx, x1 - 2f);
        return scrolled ? ClickedIn(x0, y0, x1, y1) : Clicked(x0, y0, x1, y1);
    }

    private static float PlaceRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        bool place = RustHost.cxrs_photo_place() != 0;
        float mid = MathF.Round((x0 + x1) * 0.5f);
        if (TextButton(b, UiChrome.FlatOnly, small, "By hour", x0, cy, mid - S.Gap * 0.5f, y1, !place, scrolled: true))
            RustHost.cxrs_photo_set_place(0);
        if (TextButton(b, UiChrome.FlatOnly, small, "Free placement", mid + S.Gap * 0.5f, cy, x1, y1, place, scrolled: true))
            RustHost.cxrs_photo_set_place(1);
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:place", "By hour places the sun, Selune and the stars as the clock would; free placement puts each " +
                  "where you want it.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>The one-shot events: the storm's lightning (a strike of its choosing, a bolt, a sheet, and Hold, which
    /// freezes the strike at its brightest), then a comet.</summary>
    private static float EventRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            float q = (x1 - x0 - 3f * S.Gap) / 4f;
            float e1 = MathF.Round(x0 + q), e2 = MathF.Round(x0 + 2f * q + S.Gap), e3 = MathF.Round(x0 + 3f * q + 2f * S.Gap);
            bool hold = RustHost.cxrs_photo_hold() != 0;
            if (TextButton(b, UiChrome.FlatOnly, small, "Strike", x0, cy, e1, y1, false, scrolled: true)) Event(EventFlash);
            if (TextButton(b, UiChrome.FlatOnly, small, "Bolt", e1 + S.Gap, cy, e2, y1, false, scrolled: true)) Event(EventBolt);
            if (TextButton(b, UiChrome.FlatOnly, small, "Sheet", e2 + S.Gap, cy, e3, y1, false, scrolled: true)) Event(EventSheet);
            if (TextButton(b, UiChrome.FlatOnly, small, "Hold", e3 + S.Gap, cy, x1, y1, hold, scrolled: true)) Event(EventHold);
            if (HotIn(x0, cy, x1, y1))
                Hover("photo:lightning", "Lightning from the storm, in the clouds in view (heat lightning on the horizon " +
                      "with no cloud). Strike: the storm's choice. Bolt: to the ground. Sheet: inside the deck. Hold: the " +
                      "strike stays at its brightest, and the storm waits, until Hold again.", x0, cy, y1);
        }
        cy = y1 + S.Gap * 0.5f;
        y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        if (TextButton(b, UiChrome.FlatOnly, small, "Comet", x0, cy, x1, y1, false, scrolled: true)) Event(EventComet);
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:events", "Comet: a comet crosses the sky.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>Selune's switches: the Moon on and off, her Tears on and off, and Shuffle for another scatter of
    /// Tears. Shown by the hour and by hand alike; each shows what draws now, the server's or the default when
    /// untouched.</summary>
    private static float MoonRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        float third = (x1 - x0 - 2f * S.Gap) / 3f;
        float a1 = MathF.Round(x0 + third), b0 = a1 + S.Gap, b1 = MathF.Round(b0 + third), c0 = b1 + S.Gap;
        bool moon = RustHost.cxrs_photo_moon() != 0, tears = RustHost.cxrs_photo_tears() != 0;
        if (TextButton(b, UiChrome.FlatOnly, small, moon ? "Selune on" : "Selune off", x0, cy, a1, y1, moon, scrolled: true))
            RustHost.cxrs_photo_set_moon(moon ? (byte)0 : (byte)1);
        if (TextButton(b, UiChrome.FlatOnly, small, tears ? "Tears on" : "Tears off", b0, cy, b1, y1, tears, scrolled: true))
            RustHost.cxrs_photo_set_tears(tears ? (byte)0 : (byte)1);
        if (TextButton(b, UiChrome.FlatOnly, small, "Shuffle", c0, cy, x1, y1, false, scrolled: true))
            RustHost.cxrs_photo_shuffle_tears();
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:moon", "Selune: the moon, at the phase below. Tears: the shards that trail her, shown by night " +
                  "while she is up. Shuffle: the Tears scattered anew.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>One line under the Moon row saying why Selune, switched on, does not show; no row when she shows.</summary>
    private static float HintRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        if (S.Hint == 0 || S.Hints[S.Hint] is not { } line) return cy;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1)) UiText.Draw(b, small, line, x0, Baseline(small, cy, S.RowH), Warn, x1);
        return y1;
    }

    private static void Event(byte kind)
    {
        if (RustHost.cxrs_photo_event(kind) == 0) Say("The sky did not take that event: is the CX sky drawing?");
    }

    /// <summary>The tint's label row: its swatch and a reset for all three channels.</summary>
    private static float TintRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        bool touched = S.SceneTouched[SceneTintR] != 0 || S.SceneTouched[SceneTintR + 1] != 0 || S.SceneTouched[SceneTintR + 2] != 0;
        Label(b, small, "Cloud tint", "photo:tint", "The clouds' colour, multiplied in; 1 1 1 is untinted.", touched, x0, cy, x1);
        float rb = ResetW(), sw1 = x1 - rb - S.Gap, sw0 = sw1 - MathF.Round(36f * S.Sc);
        Swatch(b, S.Scene[SceneTintR] * 0.5f, S.Scene[SceneTintR + 1] * 0.5f, S.Scene[SceneTintR + 2] * 0.5f, sw0, cy + 4f * S.Sc, sw1, y1 - 4f * S.Sc);
        if (touched && ResetButton(b, small, x1 - rb, cy, x1, y1))
            for (int c = 0; c < 3; c++) RustHost.cxrs_photo_reset_scene((uint)(SceneTintR + c));
        return y1;
    }

    private static float SceneSlider(VertexBatch b, GlyphAtlas small, int slot, float x0, float cy, float x1, bool indent = false)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        bool touched = S.SceneTouched[slot] != 0;
        float lx = indent ? x0 + 2f * S.Gap : x0;
        Label(b, small, S.SceneLabels[slot], S.SceneTips[slot], S.SceneTips[slot], touched, lx, cy, x1);
        int id = IdSceneSlider | slot;
        if (Slider(b, small, id, S.Scene[slot], S.SceneLo[slot], S.SceneHi[slot], x0, cy, x1, out float v))
            RustHost.cxrs_photo_set_scene((uint)slot, v);
        if (touched && ResetButton(b, small, x1 - ResetW(), cy, x1, y1)) RustHost.cxrs_photo_reset_scene((uint)slot);
        return y1;
    }

    /// <summary>One generated row: a slider for a number, a label with a swatch and a slider per channel for a
    /// colour, a label and a slider per component for a vector.</summary>
    private static float FieldRows(VertexBatch b, GlyphAtlas small, int i, float x0, float cy, float x1)
    {
        RustHost.PhotoUiRow r = S.Rows[i];
        bool touched = r.Field < S.Touched.Length && S.Touched[r.Field] != 0;
        int width = (int)r.Width;
        if (width == 1)
        {
            float y1 = cy + S.RowH;
            if (Visible(cy, y1))
            {
                Label(b, small, S.Labels[i], S.Tips[i], S.Tips[i], touched, x0, cy, x1, strong: r.Kind == KindAmount);
                if (Slider(b, small, IdFieldSlider | (i << ElementBits), S.Vals[r.Offset], r.Lo, r.Hi, x0, cy, x1, out float v, r.Tapered != 0))
                    RustHost.cxrs_photo_set(r.Field, 0, v);
                if (touched && ResetButton(b, small, x1 - ResetW(), cy, x1, y1)) RustHost.cxrs_photo_reset(r.Field);
            }
            return y1;
        }
        float hy1 = cy + S.RowH;
        if (Visible(cy, hy1))
        {
            Label(b, small, S.Labels[i], S.Tips[i], S.Tips[i], touched, x0, cy, x1);
            float rb = ResetW();
            if (r.Kind == KindColour)
            {
                float sw1 = x1 - rb - S.Gap, sw0 = sw1 - MathF.Round(36f * S.Sc);
                Swatch(b, S.Vals[r.Offset], S.Vals[r.Offset + 1], S.Vals[r.Offset + 2], sw0, cy + 4f * S.Sc, sw1, hy1 - 4f * S.Sc);
            }
            if (touched && ResetButton(b, small, x1 - rb, cy, x1, hy1)) RustHost.cxrs_photo_reset(r.Field);
        }
        cy = hy1;
        string[] comps = r.Kind == KindColour ? S.Rgb : r.Kind == KindVector ? S.Xyzw : Indices(width);
        for (int c = 0; c < width; c++)
        {
            float y1 = cy + S.RowH;
            if (Visible(cy, y1))
            {
                Label(b, small, comps[c], S.Tips[i], S.Tips[i], false, x0 + 2f * S.Gap, cy, x1);
                if (Slider(b, small, IdFieldSlider | (i << ElementBits) | c, S.Vals[r.Offset + c], r.Lo, r.Hi, x0, cy, x1, out float v, r.Tapered != 0))
                    RustHost.cxrs_photo_set(r.Field, (uint)c, v);
            }
            cy = y1;
        }
        return cy;
    }

    private static string[] Indices(int n)
    {
        if (S.Index.Length < n)
        {
            var idx = new string[n];
            for (int i = 0; i < n; i++) idx[i] = (i + 1).ToString(CultureInfo.InvariantCulture);
            S.Index = idx;
        }
        return S.Index;
    }

    private static float ResetW() => MathF.Round(S.RowH * 0.8f);

    private static float LabelW(float x0, float x1) => MathF.Round((x1 - x0) * 0.42f);

    /// <summary>A row's label, marked when the player changed it, with its tooltip.</summary>
    private static void Label(VertexBatch b, GlyphAtlas small, string label, object tipKey, string tip, bool touched,
                              float lx, float cy, float x1, bool strong = false)
    {
        float lw = LabelW(lx, x1);
        if (touched) Fill(b, lx - 6f * S.Sc, cy + S.RowH * 0.3f, lx - 3f * S.Sc, cy + S.RowH * 0.7f, Accent);
        UiText.Draw(b, small, label, lx, Baseline(small, cy, S.RowH), touched ? Hi : strong ? Tx : Tx2, lx + lw - S.Gap);
        if (HotIn(lx, cy, lx + lw, cy + S.RowH)) Hover(tipKey, tip, lx, cy, cy + S.RowH);
    }

    private static bool ResetButton(VertexBatch b, GlyphAtlas small, float x0, float y0, float x1, float y1,
                                    string tip = "Back to the look's value.")
    {
        float inset = MathF.Round(S.RowH * 0.12f);
        bool hot = HotIn(x0, y0, x1, y1);
        UiChrome.Button(b, UiChrome.FlatOnly, x0, y0 + inset, x1, y1 - inset, active: false, hot);
        float gw = UiText.Measure(small, "x");
        UiText.Draw(b, small, "x", MathF.Round((x0 + x1 - gw) * 0.5f), Baseline(small, y0, y1 - y0), hot ? Hi : Tx2, x1);
        if (hot) Hover(tip, tip, x0, y0, y1);
        return ClickedIn(x0, y0, x1, y1);
    }

    private static void Swatch(VertexBatch b, float r, float g, float bl, float x0, float y0, float x1, float y1)
    {
        b.Rect(x0, y0, x1, y1, Math.Clamp(r, 0f, 1f), Math.Clamp(g, 0f, 1f), Math.Clamp(bl, 0f, 1f), 1f);
        Outline(b, x0, y0, x1, y1, PanelChrome.Frame);
    }

    /// <summary>A slider from the label column to the value, over <paramref name="lo"/>..<paramref name="hi"/>. True,
    /// with the new value, while a drag moves it. <paramref name="tapered"/>: the low end takes more of the track.
    /// <paramref name="step"/>: the value lands on multiples of it. <paramref name="centered"/>: the bar runs from the
    /// middle, for a value that goes both ways from none.</summary>
    private static bool Slider(VertexBatch b, GlyphAtlas small, int id, float v, float lo, float hi, float x0, float cy, float x1,
                               out float next, bool tapered = false, float step = 0f, bool centered = false)
    {
        next = v;
        float rb = ResetW(), valW = MathF.Round(52f * S.Sc);
        float tx0 = x0 + LabelW(x0, x1), tx1 = x1 - rb - S.Gap - valW - S.Gap;
        float vx1 = x1 - rb - S.Gap;
        float my = cy + S.RowH * 0.5f, th = MathF.Max(3f, MathF.Round(4f * S.Sc));
        float span = hi - lo;
        float f = Math.Clamp(RustHost.KpSliderNormF32(v, lo, hi, tapered), 0f, 1f);
        bool hot = HotIn(tx0, cy, tx1, cy + S.RowH) || S.Drag == id;
        // the theme's Track is near the panel's own fill: the groove takes the faint text colour so its length shows
        Fill(b, tx0, my - th * 0.5f, tx1, my + th * 0.5f, Tx3, 0.35f);
        float from = centered ? 0.5f : 0f;
        Fill(b, tx0 + (tx1 - tx0) * MathF.Min(from, f), my - th * 0.5f, tx0 + (tx1 - tx0) * MathF.Max(from, f), my + th * 0.5f, Accent, hot ? 1f : 0.8f);
        float kw = MathF.Round(6f * S.Sc), kx = tx0 + (tx1 - tx0) * f;
        Fill(b, kx - kw * 0.5f, cy + S.RowH * 0.22f, kx + kw * 0.5f, cy + S.RowH * 0.78f, hot ? Hi : Tx);

        float shown = S.Drag == id ? ValueAt(S.Mx, lo, hi, tx0, tx1, tapered, step) : v;
        if (shown.TryFormat(S.Fmt, out int n, ValueFormat(shown), CultureInfo.InvariantCulture))
        {
            ReadOnlySpan<char> s = S.Fmt.AsSpan(0, n);
            float w = UiText.Measure(small, s);
            UiText.DrawTyped(b, small, s, vx1 - w, Baseline(small, cy, S.RowH), Tx2, vx1 + 1f);
        }

        if (ClickedIn(tx0 - kw, cy, tx1 + kw, cy + S.RowH)) S.Drag = id;
        if (S.Drag != id || span <= 0f) return false;
        next = ValueAt(S.Mx, lo, hi, tx0, tx1, tapered, step);
        return next != v;
    }

    /// <summary>The digits a value shows: about three that count, so a drag on a small one (a haze density) is seen.</summary>
    private static string ValueFormat(float v) => MathF.Abs(v) switch
    {
        >= 100f => "0.#",
        >= 10f => "0.##",
        >= 0.1f => "0.###",
        >= 0.01f => "0.####",
        _ => "0.#####",
    };

    private static float ValueAt(float mx, float lo, float hi, float tx0, float tx1, bool tapered, float step = 0f)
        => RustHost.KpSliderSnapF32(RustHost.KpSliderXToNorm(mx, tx0, tx1), lo, hi, step, tapered);

    // ---- the footer ----

    private static void Footer(VertexBatch b, Skin? skin, GlyphAtlas small, float x0, float cy, float x1)
    {
        string line = Environment.TickCount64 < S.StatusUntil ? S.Status : S.Error.Length > 0 ? S.Error : S.ChangedText;
        bool warn = Environment.TickCount64 >= S.StatusUntil && S.Error.Length > 0;
        UiText.Draw(b, small, line, x0, Baseline(small, cy, S.RowH), warn ? Warn : Tx3, x1);
        cy += S.RowH;
        float mid = MathF.Round((x0 + x1) * 0.5f);
        if (TextButton(b, skin, small, "Reset all", x0, cy, mid - S.Gap * 0.5f, cy + S.RowH, false, scrolled: false))
        {
            RustHost.cxrs_photo_reset_all();
            for (uint slot = 0; slot < SceneSlots; slot++) RustHost.cxrs_photo_reset_scene(slot);
            Say("Back to the look.");
        }
        if (Hot(x0, cy, mid, cy + S.RowH))
            Hover("photo:resetall", "Every field and the scene back to the look you picked.", x0, cy, cy + S.RowH);
        if (TextButton(b, skin, small, "Copy as 2DA row", mid + S.Gap * 0.5f, cy, x1, cy + S.RowH, false, scrolled: false))
            CopyRow();
        if (Hot(mid, cy, x1, cy + S.RowH))
            Hover("photo:copy", "A cx_skylooks.2da header and one row of every column off its default, the look's and yours, to " +
                  "paste into the server's file.", mid, cy, cy + S.RowH);
    }

    /// <summary>"Copy as 2DA row": the clipboard, else cx.log and <see cref="ExportPath"/>, saying where.</summary>
    private static void CopyRow()
    {
        string text = RustHost.PhotoExport();
        if (text.Length == 0)
        {
            Say("Nothing to copy: change a field first.");
            return;
        }
        if (SelectableText.Copy(text))
        {
            S.Log?.Info("PhotoMode: copied the sky row to the clipboard:\n" + text);
            Say("Copied: a cx_skylooks.2da header and row.");
            return;
        }
        string path = ExportPath;
        S.Log?.Info("PhotoMode: no clipboard; the sky row is here and in " + path + ":\n" + text);
        try
        {
            File.WriteAllText(path, text);
            Say("No clipboard: saved to " + path);
            Notice.Show(S.Log, "[camera] the sky row is in " + path + " (and cx.log)");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            S.Log?.Info("PhotoMode: writing " + path + " failed: " + e.Message);
            Say("No clipboard and the file failed: the row is in cx.log.");
        }
    }
}
