using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Alloy;

/// <summary>The engine's debug string layer (<c>AurPostString</c>, NWScript <c>PostString</c>) redrawn by CX's
/// own 2D text. One hook, on the <c>AurPrintString</c> @0x435f30 primitive -- not <c>AurRenderStrings</c>,
/// since expiry lives inside <c>PostedString::Post</c>, which frees its own entry: the call is swallowed, the
/// string captured, and <see cref="TextRig"/> draws it at the present on the engine's 10x14 character grid.</summary>
public sealed unsafe class DebugStringService : IExtenderService
{
    /// <summary>The engine's character cell, in logical px before the GUI scale (<c>AurPrintString</c>:
    /// <c>cols = w / (scale*10)</c>, <c>rows = h / (scale*14)</c>).</summary>
    private const float CellW = 10f, CellH = 14f;
    /// <summary>...and the viewport the engine refuses to draw in at all.</summary>
    private const float MinW = 300f, MinH = 100f;

    /// <summary>Posted strings drawn in one frame. Vanilla has no ceiling (the list is a
    /// <c>CExoArrayList</c>); at 14 logical px a row this is more rows than a 4K screen has.</summary>
    internal const int MaxStrings = 128;
    /// <summary>Bytes kept per string. Vanilla stores 0x3ff; a 1920-wide screen is 192 columns, so a string
    /// past this is already off the right edge.</summary>
    internal const int MaxBytes = 256;

    /// <summary>One captured <c>AurPrintString</c> call. <c>Len</c> is what we stored, <c>Full</c> what
    /// <c>strlen</c> would have said -- the grid clamps against the full length, as vanilla does.</summary>
    private struct Post
    {
        public int Col, Row, Len, Full;
        public float R, G, B, A;
    }

    private static readonly Post[] _cur = new Post[MaxStrings];
    private static readonly byte[] _curText = new byte[MaxStrings * MaxBytes];

    /// <summary>What <see cref="_batch"/> was baked from, so an unchanged layer re-draws the same vertices.</summary>
    private static readonly Post[] _was = new Post[MaxStrings];
    private static readonly byte[] _wasText = new byte[MaxStrings * MaxBytes];
    private static int _wasN = -1;
    private static GlyphAtlas? _wasAtlas;
    private static float _wasW, _wasH, _wasGui, _wasK = 1f;

    private static readonly VertexBatch _batch = new(0f, 0f);
    private static ExtenderLog? _log;
    private static AurPrintStringFn _orig;
    /// <summary>The face px last asked of <see cref="TextRig.Face(string, float, string)"/>: a miss bakes, so it is asked once.</summary>
    private static float _askedPx;
    private const string FaceOwner = "debugconsole";

    private static nint ConsumeThunkPtr => (nint)(delegate* unmanaged[Cdecl]<void>)&ConsumeThunk;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void ConsumeThunk() => Consume();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        SelfCheckGuard.Run("DebugStringService.SelfCheck", log, () => SelfCheck(log));

        _orig = hooks.InstallAurPrintString(&OnAurPrintString);
        if (_orig == null)
        {
            log.Info("DebugStringService: standing down (AurPrintString unresolved) -- the engine keeps drawing "
                   + "its own posted strings over the Alloy frame");
            return;
        }
        new Window(0, 0, 0, 0) { Focusable = false, Layer = UiLayer.AboveNui, AboveScreenFade = true, DrawContent = Draw };
        if (!RustHost.P18SaDebugInit(hooks, ConsumeThunkPtr))
            FrameRegistry.Global.Register(FramePhase.PrePresent, 60, Consume, "Alloy.debugstrings", log);
        RustHost.P18SaDebugSetArmed(true);
        log.Info("DebugStringService: armed -- in Alloy mode AurPrintString is swallowed and the posted-string "
               + "layer is drawn by CX's 2D text");
    }

    // ---- the hook ----------------------------------------------------------------------------

    /// <summary><c>AurPrintString(const char*, int col, int row, float r, float g, float b, float a,
    /// const char* font)</c> -- the debug layer's ONE draw primitive. Vanilla mode hands it straight back;
    /// an Alloy frame captures and returns, so the engine's <c>StringGob</c> is never built.
    /// Zero-alloc: the text is copied as bytes, and never becomes a string.</summary>
    [UnmanagedCallersOnly]
    private static void OnAurPrintString(byte* text, int col, int row, float r, float g, float b, float a, byte* font)
    {
        // The GUI is Alloy's at the menus too, where the world verdict is Idle -- the strings follow the GUI.
        if (!RustHost.P18SaDebugIsArmed() || !(AlloyGate.Alloy || GuiPass.Capturing))
        {
            if (_orig != null) _orig(text, col, row, r, g, b, a, font);
            return;
        }
        Capture(text, col, row, r, g, b, a);
    }

    /// <summary>Store one string for this frame's draw. Engine text is a single-byte codepage, so a byte IS
    /// its codepoint (Latin-1) and no decode is needed.</summary>
    private static void Capture(byte* text, int col, int row, float r, float g, float b, float a)
    {
        if (text == null || *text == 0) return;
        int full = 0;
        while (full < PostedTextCap && text[full] != 0) full++;
        if (full == 0) return;
        if (!RustHost.P18SaDebugCapture(text, full, col, row, r, g, b, a, out RustSaDebugCaptureOutcome cap))
            return;
        if (cap.Status == RustHost.SaDebugCapOverflow)
        {
            if (cap.FirstOverflow != 0)
            {
                _log?.Always($"[debugstrings] more than {MaxStrings} posted strings in one frame -- the rest are "
                           + "DROPPED, not drawn by the engine either");
            }
            return;
        }
        if (cap.Status != RustHost.SaDebugCapAccepted) return;
        int idx = (int)cap.SlotIdx;
        int n = (int)cap.StoredLen;
        int at = idx * MaxBytes;
        for (int i = 0; i < n; i++) _curText[at + i] = text[i];
        _cur[idx] = new Post
        {
            Col = col, Row = row, Len = n, Full = (int)cap.FullLen,
            R = RustHost.P18SaDebugSanitizeChannel(r),
            G = RustHost.P18SaDebugSanitizeChannel(g),
            B = RustHost.P18SaDebugSanitizeChannel(b),
            A = RustHost.P18SaDebugClampAlpha(a),
        };
    }

    /// <summary>Vanilla's own text ceiling: <c>PostedString</c> holds <c>strncpy(.., 0x3ff)</c>.</summary>
    private const int PostedTextCap = 0x3ff;   // not-an-offset: the engine's strncpy length

    // ---- the grid ----------------------------------------------------------------------------

    /// <summary>The engine's character grid, transcribed from <c>AurPrintString</c> @0x435f30: cells of
    /// 10x14 logical px times the game's GUI scale, row 0 at the top, a negative column or row counting back
    /// from the right or bottom edge, and both clamped so the string stays on screen. False is the viewport
    /// the engine itself draws nothing in (under 300x100).</summary>
    internal static bool Place(int col, int row, int len, float vw, float vh, float gui,
                              out float x, out float yTop, out float cellH)
    {
        if (RustHost.P18SaDebugPlace(col, row, len, vw, vh, gui, out RustSaDebugPlaceResult r) && r.Ok != 0)
        {
            x = r.X; yTop = r.YTop; cellH = r.CellH;
            return true;
        }
        x = 0f; yTop = 0f; cellH = float.IsFinite(gui) ? CellH * gui : 0f;
        return false;
    }

    /// <summary>The face the layer is drawn in: vanilla's own, <c>fnt_console</c> remapped to <c>fnt_default 14</c>
    /// times the GUI scale -- the full 14px row pitch, as the engine draws it. 0.8 of it was unreadable.</summary>
    internal static float FacePx(float gui) => RustHost.P18SaDebugFacePx(gui, TextRig.AtlasMaxPx);

    // ---- the draw ----------------------------------------------------------------------------

    /// <summary>The frame's capture is spent once its frame is drawn -- vanilla's layer is re-issued from scratch
    /// every frame too.</summary>
    private static void Consume() => RustHost.P18SaDebugConsumeOnly(out _);

    /// <summary>The posted-string layer as an above-NUI window: every string the engine asked for this frame, over
    /// the panels, NUI and CX's below-NUI windows.</summary>
    private static void Draw()
    {
        int n = (int)RustHost.P18SaDebugCount();
        if (!RustHost.P18SaDebugIsArmed()) return;
        if (n == 0)
        {
            if (_wasN != 0) { _batch.Clear(); _wasN = 0; }
            return;
        }

        float vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        float gui = Metrics.GameUiScale * UiKnobs.ConsoleScale.V;   // the whole grid scales, so rows never overlap
        if (vw <= 0f || vh <= 0f) return;

        float px = FacePx(gui);
        float halo = TextStyle.HaloOf(UiKnobs.ConsoleOutline.V, px);
        GlyphAtlas? atlas = TextRig.BakedFace(FontRegistry.MonospaceName, px);
        if (px != _askedPx)
        {
            if (_askedPx > 0f) TextRig.ReleaseFace(FontRegistry.MonospaceName, _askedPx, FaceOwner);
            _askedPx = px;   // cold: a miss bakes, and a refusal is asked once, not every frame
            atlas = TextRig.Face(FontRegistry.MonospaceName, px, FaceOwner);
            if (atlas == null)
            {
                _log?.Always($"[debugstrings] no {px}px face -- the posted-string layer draws in the UI face, "
                           + "scaled to the engine's 14px row pitch");
            }
        }
        bool exactFace = atlas != null;
        atlas ??= TextRig.Atlas;
        if (atlas == null) return;

        float scale = !exactFace && TextRig.BakedPx > 0f ? px / TextRig.BakedPx : 1f;
        if (Changed(n, atlas, vw, vh, gui, halo, scale)) Bake(n, atlas, vw, vh, gui, halo, scale);
        TextRig.DrawBatch(_batch.AsSpan(), _batch.VertexCount);
    }

    /// <summary>Is this frame's layer different from the one <see cref="_batch"/> holds? A posted string is
    /// static for its whole lifetime in the common case, so the answer is normally no and the frame costs one
    /// comparison walk instead of a glyph walk. The baked halo is the batch's own <see cref="VertexBatch.Outline"/>:
    /// <see cref="Bake"/> is its one writer.</summary>
    private static bool Changed(int n, GlyphAtlas atlas, float vw, float vh, float gui, float halo, float k = 1f)
    {
        if (n != _wasN || !ReferenceEquals(atlas, _wasAtlas) || vw != _wasW || vh != _wasH || gui != _wasGui
            || halo != _batch.Outline || k != _wasK) return true;
        for (int i = 0; i < n; i++)
        {
            ref Post a = ref _cur[i];
            ref Post b = ref _was[i];
            if (a.Col != b.Col || a.Row != b.Row || a.Len != b.Len || a.Full != b.Full
                || a.R != b.R || a.G != b.G || a.B != b.B || a.A != b.A) return true;
            int at = i * MaxBytes;
            for (int kChar = 0; kChar < a.Len; kChar++) if (_curText[at + kChar] != _wasText[at + kChar]) return true;
        }
        return false;
    }

    /// <summary>Rebuild the layer's vertices, centring every glyph in its <c>10*gui</c> engine cell so the console's
    /// <c>_</c> cursor (posted at column <c>len+2</c>) always lands right after the text even in a proportional
    /// fallback face. Cold in the steady state (see <see cref="Changed"/>); allocates nothing after the first frame --
    /// <see cref="VertexBatch.Clear"/> keeps the float list's capacity. <paramref name="halo"/> is the outline radius
    /// in px, 0 for none; <paramref name="k"/> scales glyph quads when <paramref name="atlas"/> is a fallback face.</summary>
    private static void Bake(int n, GlyphAtlas atlas, float vw, float vh, float gui, float halo, float k = 1f)
    {
        _batch.Reset(atlas.SolidU, atlas.SolidV);
        _batch.Outline = halo;
        for (int i = 0; i < n; i++)
        {
            ref Post p = ref _cur[i];
            int at = i * MaxBytes;
            _was[i] = p;
            for (int kChar = 0; kChar < p.Len; kChar++) _wasText[at + kChar] = _curText[at + kChar];
            if (!Place(p.Col, p.Row, p.Full, vw, vh, gui, out float x, out float yTop, out _)) continue;
            float baseline = yTop + atlas.Ascent * k, cellW = CellW * gui;
            for (int kChar = 0; kChar < p.Len && x < vw; kChar++)
            {
                int cp = _curText[at + kChar];
                bool has = atlas.TryGet(cp, out Glyph gl);
                float adv = (has ? gl.Advance : atlas.SpaceAdvance) * k;
                if (has) _batch.Glyph(gl, x + (cellW - adv) * 0.5f, baseline, p.R, p.G, p.B, p.A, k);
                x += cellW;
            }
        }
        _wasN = n; _wasAtlas = atlas; _wasW = vw; _wasH = vh; _wasGui = gui; _wasK = k;
    }

    // ---- off-device proof --------------------------------------------------------------------

    /// <summary>The grid transcription, the capture ring and the outlined bake: where a silent mistake would misplace,
    /// lose or un-outline a posted string. Oracle: hand-written cells, and the halo's eight quads per glyph.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DebugStringService.SelfCheck");

        // 800x448 at scale 1: 80 columns of 10px, 32 rows of 14px.
        const float w = 800f, h = 448f;
        check.Expect(Place(0, 0, 5, w, h, 1f, out float x, out float y, out float ch) && x == 0f && y == 0f && ch == 14f,
                     "(0,0) is the top-left cell and the row pitch is 14px at scale 1");
        check.Expect(Place(3, 2, 5, w, h, 1f, out x, out y, out _) && x == 30f && y == 28f,
                     "a cell is 10x14px: (3,2) lands at (30,28)");
        check.Expect(Place(3, 2, 5, w, h, 2f, out x, out y, out ch) && x == 60f && y == 56f && ch == 28f,
                     "the GUI scale multiplies the cell, not the column");
        // A negative column right-aligns: cols + col - len + 1, then the overflow clamp.
        check.Expect(Place(-1, 0, 5, w, h, 1f, out x, out _, out _) && x == 750f,
                     "col -1 puts a 5-character string against the right edge");
        check.Expect(Place(-1, 0, 1, w, h, 1f, out x, out _, out _) && x == 790f,
                     "col -1 with one character is the last column");
        // A negative row counts back from the bottom; -1 is the last row.
        check.Expect(Place(0, -1, 1, w, h, 1f, out _, out y, out _) && y == 31f * 14f,
                     "row -1 is the bottom row");
        check.Expect(Place(0, -99, 1, w, h, 1f, out _, out y, out _) && y == 0f,
                     "a row past the top clamps to row 0, it does not wrap");
        check.Expect(Place(0, 99, 1, w, h, 1f, out _, out y, out _) && y == 31f * 14f,
                     "a row past the bottom clamps to the last row");
        // An overlong string is pushed left until it fits, then pinned at column 0.
        check.Expect(Place(78, 0, 5, w, h, 1f, out x, out _, out _) && x == 750f,
                     "a string that would run off the right edge is pushed back");
        check.Expect(Place(0, 0, 200, w, h, 1f, out x, out _, out _) && x == 0f,
                     "a string wider than the screen starts at column 0");
        // ...and the viewport the engine itself draws nothing in.
        check.Expect(!Place(0, 0, 1, 299f, 400f, 1f, out _, out _, out _), "a viewport under 300 wide draws nothing");
        check.Expect(!Place(0, 0, 1, 800f, 99f, 1f, out _, out _, out _), "a viewport under 100 tall draws nothing");
        check.Expect(Place(0, 0, 1, MinW, MinH, 1f, out _, out _, out _), "300x100 exactly is the smallest that draws");

        check.Expect(FacePx(1f) >= 8f && FacePx(1f) <= 14f, "the face is sized to fit the 14px row pitch");
        check.Expect(FacePx(2f) > FacePx(1f), "the face follows the GUI scale");

        // The capture ring: truncation, the full length the grid clamps against, and the ceiling.
        RustHost.P18SaDebugReset();
        byte* s = stackalloc byte[4]; s[0] = (byte)'a'; s[1] = 0xC7; s[2] = (byte)'z'; s[3] = 0;
        Capture(s, 2, 3, 1f, 0.5f, 0.25f, 2f);
        check.Expect(RustHost.P18SaDebugCount() == 1 && _cur[0].Len == 3 && _cur[0].Full == 3 && _cur[0].Col == 2 && _cur[0].Row == 3,
                     "a captured string keeps its text, column and row");
        check.Expect(_curText[0] == (byte)'a' && _curText[1] == 0xC7 && _curText[2] == (byte)'z',
                     "codepage bytes are stored verbatim -- a byte is its own codepoint");
        check.Expect(_cur[0].A == 1f, "alpha is clamped to [0,1]");
        byte* empty = stackalloc byte[1]; empty[0] = 0;
        Capture(empty, 0, 0, 1f, 1f, 1f, 1f);
        Capture(null, 0, 0, 1f, 1f, 1f, 1f);
        check.Expect(RustHost.P18SaDebugCount() == 1, "an empty or null string is not captured");
        ExtenderLog? live = _log; _log = null;   // the ceiling says so loudly: not into a headless run's log
        for (int i = (int)RustHost.P18SaDebugCount(); i < MaxStrings + 4; i++) Capture(s, 0, i, 1f, 1f, 1f, 1f);
        _log = live;
        check.Expect(RustHost.P18SaDebugCount() == MaxStrings && RustHost.P18SaDebugOverflowed(), "the ring stops at its ceiling and says so");

        // The outline: a thin halo is 8 black quads under each glyph's body, and a changed outline alone re-bakes.
        var face = new GlyphAtlas();
        face.Store('a', new Glyph { W = 4, H = 4, U1 = 1f, V1 = 1f, Advance = 10f });
        RustHost.P18SaDebugReset();
        Capture(s, 0, 0, 1f, 1f, 1f, 1f);
        Bake(1, face, w, h, 1f, 1f);
        check.Expect(_batch.VertexCount == 6 * (8 + 1), $"a thin outline lays 8 halo quads under the one glyph ({_batch.VertexCount} verts)");
        check.Expect(!Changed(1, face, w, h, 1f, 1f) && Changed(1, face, w, h, 1f, 0f), "the same layer is kept; a new outline re-bakes it");
        Bake(1, face, w, h, 1f, 0f);
        check.Expect(_batch.VertexCount == 6, "outline off: the body alone");

        // Console cursor alignment (#735): even with a narrow proportional fallback face, every glyph sits centred in
        // its 10*gui engine cell so the `_` cursor posted at col len+2 lands directly in the cell after the last char.
        var prop = new GlyphAtlas { SpaceAdvance = 3f };
        foreach (char c in ">DebugMode1_")
            prop.Store(c, new Glyph { W = 4, H = 4, U1 = 1f, V1 = 1f, Advance = c == 'M' ? 8f : 5f });
        RustHost.P18SaDebugReset();
        byte* prompt = stackalloc byte[2]; prompt[0] = (byte)'>'; prompt[1] = 0;
        byte* cmd = stackalloc byte[12];
        ReadOnlySpan<byte> cmdBytes = "DebugMode 1"u8;
        for (int i = 0; i < cmdBytes.Length; i++) cmd[i] = cmdBytes[i];
        cmd[cmdBytes.Length] = 0;
        byte* cursor = stackalloc byte[2]; cursor[0] = (byte)'_'; cursor[1] = 0;
        Capture(prompt, 0, 0, 1f, 1f, 0f, 1f);
        Capture(cmd, 2, 0, 1f, 1f, 0f, 1f);
        Capture(cursor, 13, 0, 1f, 1f, 0f, 1f);
        const float consoleGui = 1.5f, expectedCellW = CellW * consoleGui;
        Bake(3, prop, w, h, consoleGui, 0f);
        ReadOnlySpan<float> v = _batch.AsSpan();
        int qStride = 6 * VertexBatch.Floats;
        // 1 ('>') + 10 visible chars in "DebugMode 1" (space has no glyph) + 1 ('_') = 12 quads.
        int oneQuad = 10 * qStride, curQuad = 11 * qStride;
        float oneMid = 0.5f * (v[oneQuad] + v[oneQuad + VertexBatch.Floats]);
        float curMid = 0.5f * (v[curQuad] + v[curQuad + VertexBatch.Floats]);
        check.Expect(_batch.VertexCount == 12 * 6
                     && MathF.Abs(oneMid - (12.5f * expectedCellW - 0.5f)) < 0.01f
                     && MathF.Abs(curMid - (13.5f * expectedCellW - 0.5f)) < 0.01f
                     && MathF.Abs((curMid - oneMid) - expectedCellW) < 0.01f,
                     $"proportional fallback keeps console '_' one cell past '1' (1 mid={oneMid:F1}, _ mid={curMid:F1}, cellW={expectedCellW:F1})");
        check.Expect(!Changed(3, prop, w, h, consoleGui, 0f, 1f) && Changed(3, prop, w, h, consoleGui, 0f, 1.5f),
                     "a fallback scale change re-bakes the layer");
        _batch.Clear(); _batch.Outline = 0f; _wasN = -1; _wasAtlas = null; _wasK = 1f;
        RustHost.P18SaDebugReset();

        log.Info(check.Ok ? "DebugStringService.SelfCheck: passed" : "DebugStringService.SelfCheck: FAILED");
    }
}
