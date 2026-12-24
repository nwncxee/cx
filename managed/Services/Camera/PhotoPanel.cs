using System;
using System.Globalization;
using System.IO;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>Photo mode's toolset: a panel docked bottom-right while photo mode is on. Its header has what works everywhere
/// (Animate, Undo, Redo, the saved scenes); under it are four tabs, one for each track of the timeline and in the same order:
/// Camera (<c>PhotoPanel.Camera.cs</c>), Picture (<c>PhotoPanel.Picture.cs</c>), Color (<c>PhotoPanel.Color.cs</c>) and Sky
/// (<c>PhotoPanel.Sky.cs</c>). The rows they share are <c>PhotoPanel.Controls.cs</c>, the timeline along the bottom of the screen
/// <c>PhotoPanel.Strip.cs</c>. The edits live in Rust (<c>cx_core::alloy::sky::photo</c>) and reach the sky through the local lines
/// <c>/sky</c> uses. The panel is not drawn while hidden, so it is never in a screenshot then, and it takes the pointer only over
/// its own rect: the camera keeps the keys and the rest of the screen.</summary>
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

    /// <summary>The tabs: each is its track's number on the timeline (<c>LANE_*</c>).</summary>
    private const int TabSky = 0, TabCamera = 1, TabPicture = 2, TabColor = 3, Tabs = 4;

    /// <summary>The panel's size before the UI scale, and how far its edges can be dragged.</summary>
    internal const float WidthMin = 320f, WidthMax = 800f, WidthDefault = 400f, HeightMin = 360f, HeightMax = 1600f, HeightDefault = 660f;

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
        public int Tab = TabCamera;
        /// <summary>The tabs and the timeline's tracks, in the order they are drawn.</summary>
        public readonly int[] Order = [TabCamera, TabPicture, TabColor, TabSky];
        public readonly string[] TabNames = ["Sky", "Camera", "Picture", "Color"];
        public readonly string[] TabTips =
            ["The sky: its look, the hour, Selune, the weather and every setting of the sky engine.",
             "The camera: the lens, its path, and what helps while you film.",
             "The picture: focus and blur, black bars and the fade.",
             "Color grading: a look of your own, made from sliders, curves and LUTs."];
        /// <summary>Which sections stand open (<c>Sec*</c>); the sky's own are <see cref="GroupOpen"/>.</summary>
        public readonly bool[] Open = OpenSections();
        /// <summary>The Sky tab shows only what was changed.</summary>
        public bool OnlyChanged;
        public readonly PhotoTypingState Type = new();

        // The generated table, read once: its rows in drawing order, their labels and tooltips, and its sections.
        public RustHost.PhotoUiRow[] Rows = [];
        public string[] Labels = [], Tips = [];
        public int[] GroupStart = [], GroupEnd = [];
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
             "The compass bearing of Selune, the moon, in degrees.", "How high Selune, the moon, stands above the horizon, in degrees.",
             "The phase of Selune, the moon: 0 new, 0.25 first quarter, 0.5 full, 0.75 last quarter. Her face shows it wherever she stands.",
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
        public readonly char[] Fmt = new char[128];

        // This frame's measures.
        public float Sc, Pad, RowH, Gap;
        public readonly PhotoStripState Strip = new();
        public readonly PhotoSavedState SkySaved = new(40), ColorSaved = new(16);
        public readonly PhotoColorState Color = new();
        public readonly PhotoFilmState Film = new();
        public readonly PhotoPictureState Picture = new();
        /// <summary>The rect last written to the log, so a move or resize is logged once.</summary>
        public float LogX = -1f, LogY, LogW, LogH;
    }

    private static readonly PhotoPanelState S = new();

    /// <summary>The Color tab begins with its long sections folded: their titles say what there is, and what was changed.</summary>
    private static bool[] OpenSections()
    {
        var open = new bool[SecCount];
        Array.Fill(open, true);
        foreach (uint group in new[] { RustHost.ColorTones, RustHost.ColorHues }) open[SecColor + group] = false;
        open[SecCurves] = false;
        return open;
    }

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
        if (S.Type.Kind != TypeNone && !Shown()) StopTyping();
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
            S.Type.Into?.MouseUp();
            return had || Inside(x, y);
        }
        if (!InTypingBox(x, y)) StopTyping();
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
        if (S.Type is { Into: { Dragging: true } into } t && S.Faces.Small is { } face)
            return into.MouseMove(face, t.X0 + S.Gap, t.X1 - S.Gap, x);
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
    /// <paramref name="s"/>: docked bottom-right, as large as the player made it (<paramref name="wide"/>, <paramref name="tall"/>) up
    /// to 45% of the width, or when not <paramref name="full"/> just <paramref name="rows"/> rows high.</summary>
    internal static void Rect(int vw, int vh, float s, float rowH, float wide, float tall, bool full, int rows, out float x, out float y, out float w, out float h)
    {
        float margin = MathF.Round(12f * s);
        w = MathF.Round(MathF.Min(wide * s, vw * 0.45f));
        h = full ? MathF.Round(MathF.Min(tall * s, vh * 0.86f)) : MathF.Round(rowH * (rows + 1f) + 24f * s);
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
        Refresh();
        if (S.Tab == TabColor) RefreshColor();
        // in a batch of their own: the toolset's skin is flushed ahead of the panel's
        DrawPicture(b, vw, vh);
        DrawGuides(b, vw, vh);
        if (b.VertexCount > 0) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        b.Reset(text.SolidU, text.SolidV);

        // the camera and the picture are always there; color grading and the CX sky each have a switch
        bool color = S.Tab == TabColor, switched = color || S.Tab == TabSky, animated = S.Strip.V.On != 0;
        bool on = color ? Lut.Enabled.V : S.Tab != TabSky || RustHost.cxrs_photo_sky() != 0;
        string? blocked = color ? ColorBlocked() : switched ? Blocked() : null;
        bool full = Saved.Open || on && blocked == null;
        Rect(vw, vh, S.Sc, S.RowH, PhotoMode.PanelWidth.V, PhotoMode.PanelHeight.V, full: true, 0, out float x, out float y, out float w, out float h);
        float x0 = x + S.Pad, x1 = x + w - S.Pad;
        bool wraps = HeaderWraps(small, x1 - x0);
        if (!full)
            Rect(vw, vh, S.Sc, S.RowH, PhotoMode.PanelWidth.V, PhotoMode.PanelHeight.V, full, 4 + (animated ? 1 : 0) + (wraps ? 1 : 0), out x, out y, out w, out h);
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
        if (full) SizeEdges(b, x, y, w, h);
        float cy = Header(b, skin, small, x0, y + S.Pad * 0.8f, x1, wraps) + S.Gap;
        cy = TabRow(b, skin, text, x0, cy, x1);
        Fill(b, x0, cy, x1, cy + 1f, Border);
        cy += S.Gap;
        if (animated) cy = KeyLine(b, small, x0, cy, x1);
        if (switched && !(Saved.Open && Saved == S.SkySaved)) cy = SwitchRow(b, skin, text, small, on, x0, cy, x1);

        if (!full)
        {
            string off = color ? "Switch it on to make a look of your own." : "Switch it on to pick a look and set the scene.";
            UiText.Draw(b, small, blocked ?? off, x0, Baseline(small, cy, S.RowH), blocked != null ? Warn : Tx3, x1);
            Column.ContentH = 0f;
            StopTyping();
        }
        else Body(b, skin, text, small, x0, cy, x1, y + h - S.Pad);

        DrawStrip(b, skin, small, vh, x);
        EndPass();
        S.Press = false;
        if (S.TipKey != null) S.Tip.Hover(S.TipKey, S.TipText, S.TipX, S.TipTop, S.TipBottom);
        else S.Tip.Leave();
        S.Tip.Tick();
        S.Tip.DrawThemed(b, small, UiChrome.FlatOnly, vw, vh);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>The shown tab's rows, or a saved list in their place, over the status line and the tab's own buttons.</summary>
    private static void Body(VertexBatch b, Skin? skin, GlyphAtlas text, GlyphAtlas small, float x0, float cy, float x1, float bottom)
    {
        bool list = Saved.Open;
        int buttons = list ? 0 : S.Tab switch { TabColor => 2, TabSky => 1, _ => 0 };
        float vy1 = bottom - StatusH() - buttons * (S.RowH + S.Gap) - S.Gap;
        if (!list && S.Tab == TabSky) cy = SkyTop(b, text, small, x0, cy, x1);
        if (list) SavedContent(b, small, x0, cy, x1, vy1);
        else if (S.Tab == TabColor) ColorContent(b, small, x0, cy, x1, vy1);
        else if (S.Tab == TabCamera) CameraContent(b, small, x0, cy, x1, vy1);
        else if (S.Tab == TabPicture) PictureContent(b, small, x0, cy, x1, vy1);
        else SkyContent(b, small, x0, cy, x1, vy1);

        cy = vy1 + S.Gap;
        bool passing = Environment.TickCount64 < S.StatusUntil, refused = !passing && S.Tab == TabSky && S.Error.Length > 0;
        string line = passing ? S.Status : list ? "" : refused ? S.Error
            : S.Tab switch { TabColor => ColorLine(), TabCamera => CameraLine(), TabSky => S.ChangedText, _ => "" };
        TwoLines(b, small, line, x0, cy, x1, passing ? Tx : refused ? Warn : Tx3);
        cy += StatusH() + S.Gap;
        if (list) return;
        if (S.Tab == TabColor) ColorFooter(b, skin, small, x0, cy, x1);
        else if (S.Tab == TabSky) SkyFooter(b, skin, small, x0, cy, x1);
    }

    // ---- the header ----

    private static float HeadW(GlyphAtlas small, string label) => MathF.Round(UiText.Measure(small, label) + 1.6f * S.Pad);

    /// <summary>The header's two halves do not fit on one line: a narrow panel, or a large UI scale.</summary>
    private static bool HeaderWraps(GlyphAtlas small, float w)
        => HeadW(small, "Animate") + HeadW(small, "Undo") + HeadW(small, "Redo") + HeadW(small, "Scenes") + HeadW(small, HideLabel()) + 4f * S.Gap > w;

    /// <summary>What works on every tab: the timeline's switch, undo and redo, the saved scenes, and the button that hides it all.</summary>
    private static float Header(VertexBatch b, Skin? skin, GlyphAtlas small, float x0, float cy, float x1, bool wraps)
    {
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        float x = x0;
        if (HeadButton(b, skin, small, "Animate", ref x, cy, v.On != 0, true, "photo:animate", AnimateTip)) Animate(v.On == 0);
        if (HeadButton(b, skin, small, "Undo", ref x, cy, false, v.Undo > 0, "photo:undo", "Take back the last change, on any tab or on the timeline (Ctrl+Z)."))
            Anim(DoUndo);
        if (HeadButton(b, skin, small, "Redo", ref x, cy, false, v.Redo > 0, "photo:redo", "Do again what Undo took back (Ctrl+Y).")) Anim(DoRedo);
        string hide = HideLabel();
        if (wraps) (x, cy) = (x0, cy + S.RowH + S.Gap * 0.5f);
        else x = x1 - HeadW(small, "Scenes") - S.Gap - HeadW(small, hide);
        if (HeadButton(b, skin, small, "Scenes", ref x, cy, S.SkySaved.Open, true, "photo:saved",
                       "Save this scene to a file, or load one: the camera's path, the picture, the color, the sky, and every key."))
            ShowSaved(S.SkySaved, !S.SkySaved.Open);
        if (HeadButton(b, skin, small, hide, ref x, cy, false, true, S.HideTip, S.HideTip))
        {
            RustHost.PhotoSetPanelHidden(true);
            S.Log?.Info("PhotoMode: toolset hidden by its button");
        }
        return cy + S.RowH;
    }

    private static bool HeadButton(VertexBatch b, Skin? skin, GlyphAtlas small, string label, ref float x, float cy, bool active, bool enabled,
                                   string key, string tip)
    {
        float x0 = x, x1 = x + HeadW(small, label), y1 = cy + S.RowH;
        x = x1 + S.Gap;
        if (Hot(x0, cy, x1, y1)) Hover(key, tip, x0, cy, y1);
        return PlainButton(b, skin, small, label, x0, cy, x1, y1, active, enabled);
    }

    /// <summary>The timeline on, on the track of the tab shown, or off.</summary>
    private static void Animate(bool on)
    {
        Anim(DoOn, on ? 1 : 0);
        if (on) Anim(DoLane, S.Tab);
    }

    /// <summary>The four tabs across the panel; a mark over one whose track has keys.</summary>
    private static float TabRow(VertexBatch b, Skin? skin, GlyphAtlas text, float x0, float cy, float x1)
    {
        float w = (x1 - x0) / Tabs, y1 = cy + S.RowH;
        for (int i = 0; i < Tabs; i++)
        {
            int tab = S.Order[i];
            float a = MathF.Round(x0 + i * w), e = MathF.Round(x0 + (i + 1) * w);
            bool shown = S.Tab == tab, hot = Hot(a, cy, e, y1);
            string name = S.TabNames[tab];
            UiChrome.Tab(b, skin, a, cy, e, y1, active: shown && !Saved.Open, hot);
            UiText.Draw(b, text, name, MathF.Round((a + e - UiText.Measure(text, name)) * 0.5f), Baseline(text, cy, S.RowH), shown || hot ? Hi : Tx2, e);
            if (S.Strip.V.On != 0 && S.Strip.Counts[tab] > 0) PartMark(b, a, cy, e);
            if (hot) Hover(S.TabTips[tab], S.TabTips[tab], a, cy, y1);
            if (Clicked(a, cy, e, y1)) PickTab(tab);
        }
        return y1;
    }

    /// <summary>While the timeline is on: which key a change on this tab goes into.</summary>
    private static float KeyLine(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        bool cam = S.Tab == TabCamera, there = v.Target >= 0;
        Span<char> f = S.Fmt;
        int n;
        if (v.Keys == 0) f.TryWrite($"No keys on this track: it holds for the whole shot.", out n);
        else if (v.State == AnimPlaying) f.TryWrite($"Playing: a change here stops it and goes into a key.", out n);
        else if (there && cam) f.TryWrite($"On key {v.Target + 1} of {v.Keys}: lens changes go into it.", out n);
        else if (there) f.TryWrite($"On key {v.Target + 1} of {v.Keys}: what you change goes into it.", out n);
        else if (cam) f.TryWrite(CultureInfo.InvariantCulture, $"Between keys at {v.Head:0.0} s: Add key keeps the camera.", out n);
        else f.TryWrite(CultureInfo.InvariantCulture, $"Between keys at {v.Head:0.0} s: a change makes a new key.", out n);
        Fill(b, x0, cy + S.RowH * 0.25f, x0 + MathF.Max(2f, 3f * S.Sc), cy + S.RowH * 0.75f, there ? Accent : Tx3);
        UiText.DrawTyped(b, small, f[..n], x0 + 2f * S.Gap, Baseline(small, cy, S.RowH), there ? Tx : Tx2, x1);
        return cy + S.RowH + S.Gap * 0.5f;
    }

    /// <summary>Color grading's and the CX sky's own switch, and the Color tab's saved looks.</summary>
    private static float SwitchRow(VertexBatch b, Skin? skin, GlyphAtlas text, GlyphAtlas small, bool on, float x0, float cy, float x1)
    {
        bool color = S.Tab == TabColor;
        float y1 = cy + S.RowH, sx0 = x1 - MathF.Round(44f * S.Sc), end = x1;
        if (color)
        {
            float w = HeadW(small, "Looks"), lx0 = sx0 - 2f * S.Gap - w;
            end = lx0 - S.Gap;
            if (Hot(lx0, cy, lx0 + w, y1)) Hover("photo:savedlooks", "Save this look to a file, or open one: yours, or any LUT in the game's override folder.", lx0, cy, y1);
            if (TextButton(b, skin, small, "Looks", lx0, cy, lx0 + w, y1, S.ColorSaved.Open, scrolled: false)) ShowSaved(S.ColorSaved, !S.ColorSaved.Open);
        }
        bool hot = Hot(x0, cy, end, y1) || Hot(sx0, cy, x1, y1);
        string title = color ? "Color grading" : "CX sky";
        UiText.Draw(b, text, title, x0, Baseline(text, cy, S.RowH), Tx, end);
        UiText.Draw(b, small, on ? "on" : color ? "off" : "off, the game's own sky", x0 + UiText.Measure(text, title) + S.Gap * 2f, Baseline(small, cy, S.RowH), Tx3, end);
        Switch(b, sx0, cy + S.RowH * 0.18f, x1, y1 - S.RowH * 0.18f, on, hot);
        if (hot && color)
            Hover("photo:grading", "Color grading, here and while you play: the same switch as Color grading (LUT) in the settings. " +
                  "What you change on this tab is kept until the game closes; Looks keeps it for good.", x0, cy, y1);
        else if (hot)
            Hover("photo:cxsky", "Draw the CX sky here, for you alone: your edits sit over the look you pick and are kept until the game closes " +
                  "(Scenes keeps them for good). It begins on where the server draws the CX sky. Off shows the game's own sky.", x0, cy, y1);
        if (!Clicked(x0, cy, end, y1) && !Clicked(sx0, cy, x1, y1)) return y1 + S.Gap * 0.5f;
        if (color) SwitchGrading(!on);
        else RustHost.cxrs_photo_set_sky(on ? (byte)0 : (byte)1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>The left and the top edge, which a drag moves: the panel stays docked in its corner.</summary>
    private static void SizeEdges(VertexBatch b, float x, float y, float w, float h)
    {
        float e = MathF.Round(6f * S.Sc);
        int edge = (S.Drag & KindMask) == IdSize ? S.Drag & 3 : 0;
        if (S.Drag == 0 && Hot(x, y, x + w, y + h))
        {
            edge = (S.Mx < x + e ? 1 : 0) | (S.My < y + e ? 2 : 0);
            if (edge != 0) Hover("photo:size", "Drag to make the toolset larger or smaller.", S.Mx, S.My - e, S.My + e);
            if (edge != 0 && Clicked(x, y, x + w, y + h)) S.Drag = IdSize | edge;
        }
        if ((edge & 1) != 0) Fill(b, x, y, x + 2f * S.Sc, y + h, Accent);
        if ((edge & 2) != 0) Fill(b, x, y, x + w, y + 2f * S.Sc, Accent);
        if ((S.Drag & KindMask) != IdSize) return;
        if ((edge & 1) != 0) PhotoMode.PanelWidth.SetTransient(Math.Clamp(MathF.Round((x + w - S.Mx) / S.Sc), WidthMin, WidthMax));
        if ((edge & 2) != 0) PhotoMode.PanelHeight.SetTransient(Math.Clamp(MathF.Round((y + h - S.My) / S.Sc), HeightMin, HeightMax));
    }

    private static void PickTab(int tab)
    {
        bool same = S.Tab == tab;
        if (Saved.Open) ShowSaved(Saved, false);
        if (same) return;
        StopTyping();
        LetGo();
        S.StatusUntil = 0; // what the last tab said is about the last tab
        ShowTab(tab);
        Anim(DoLane, tab);
    }

    /// <summary>The tab of a track; the timeline's own press on one keeps what it drags.</summary>
    private static void ShowTab(int tab)
    {
        StopTyping();
        S.SkySaved.Open = S.ColorSaved.Open = false;
        S.Color.UseOnSave = false;
        S.Tab = tab;
        if (tab == TabColor && RustHost.FreeCamActive) EnterColor();
    }

    /// <summary>Whatever a held button dragged is let go of: the change is made, one step to undo.</summary>
    private static void LetGo()
    {
        if (S.Drag == 0) return;
        ColorLetGo();
        CameraLetGo();
        if ((S.Drag & KindMask) == IdSize)
        {
            PhotoMode.PanelWidth.Set(PhotoMode.PanelWidth.Own);
            PhotoMode.PanelHeight.Set(PhotoMode.PanelHeight.Own);
        }
        else RustHost.cxrs_photo_settle();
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
        // the timeline's track and the tab are one choice, also when a key press or Undo made it
        if (S.Strip.V.On != 0 && S.Strip.V.Lane < Tabs && S.Strip.V.Lane != (uint)S.Tab) ShowTab((int)S.Strip.V.Lane);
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
            if (S.Error.Length > 0) Say(S.Error);
        }
        uint changed = RustHost.cxrs_photo_touched_count();
        if (changed != S.Changed || S.LookIdx != S.ChangedLook)
        {
            S.Changed = changed;
            S.ChangedLook = S.LookIdx;
            string over = S.LookIdx < 0 ? "the server's sky" : S.LookIds[S.LookIdx];
            S.ChangedText = changed == 0 ? "No changes over " + over
                : changed == 1 ? "1 setting changed over " + over
                : changed.ToString(CultureInfo.InvariantCulture) + " settings changed over " + over;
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
}
