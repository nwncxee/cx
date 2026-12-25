using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Examine;

/// <summary>
/// The examine windows. The host (<c>cx_host::services::hud::examine</c>) reads each stock examine, spell and feat panel
/// the moment the server's answer has filled it, closes it, and hands the text here; this service gives every subject a
/// window and compares the two item windows.
/// </summary>
public sealed unsafe class ExamineService : IExtenderService
{
    private const int FramePriority = 60;   // after the host's own sweep

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        /// <summary>The windows and everything in them.</summary>
        public readonly object Gate = new();
        public readonly ExamineWindow[] Wins = new ExamineWindow[RustHost.ExamineWindows];
        public readonly ThemedSkin Skin = new();
        /// <summary>Read by the host's callback, applied by the next <see cref="Tick"/>.</summary>
        public readonly Queue<ExamineDoc> Inbox = new();
        /// <summary>What a change of scale keeps in place: the pointer after a wheel notch, else the screen's middle.</summary>
        public (float X, float Y)? Pivot;
        public ulong Stamp;
        public bool Live, WasInModule;
        public int ViewW, ViewH;
        public long Faults;
    }

    private static readonly ServiceState _s = new();

    private static bool Visible => GameGate.InGame;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = ExamineKnobs.G;
        ServerPolicy.AllowKnobs(ExamineKnobs.G.Name + ".");
        SelfCheckGuard.Run("ExamineService", log, () => ExamineSelfCheck.Run(log));
        for (int i = 0; i < _s.Wins.Length; i++) _s.Wins[i] = Create(i);
        if (!EngineLink.InClient()) return;
        RadialIcons.Init(log);
        _s.Live = RustHost.ExamineInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte>)&CanTake,
                                       (nuint)(delegate* unmanaged[Cdecl]<RustExamineSnap*, void>)&OnSnap);
        log.Info(_s.Live ? "ExamineService: examine, spell and feat panels open as CX windows"
                         : "ExamineService: a hook or symbol did not resolve -- the game's own panels stay");
        if (_s.Live) FrameRegistry.Global.Register(FramePhase.Start, FramePriority, Tick, "Examine.tick", log);
    }

    private static ExamineWindow Create(int index)
    {
        var ex = new ExamineWindow(index, static () => Visible) { Placed = Save, Fitted = static w => SizedOf(w).Set(false) };
        Window w = ex.Win;
        w.OnPanelDisabled = () => { lock (_s.Gate) CloseLocked(ex); };
        w.OnEscape = () =>
        {
            lock (_s.Gate)
            {
                if (!ex.Open || !Visible || ex.Pinned) return false;
                CloseLocked(ex);
                return true;
            }
        };
        w.OnShortcut = (key, mods) => { lock (_s.Gate) return Visible && ex.Key(key, mods); };
        w.OnMouseWheel = dy => { lock (_s.Gate) return Visible && Wheel(ex, dy); };
        w.OnMouseMotion = (x, y) => { lock (_s.Gate) return ex.Open && Visible && ex.Move(x, y); };
        w.OnFocusLost = () => { lock (_s.Gate) ex.PointerLost(); };
        w.OnMouseButton = (down, button, x, y) =>
        {
            lock (_s.Gate)
            {
                if (!ex.Open || !Visible) return false;
                if (down) return ex.Down(button, x, y, UiHost.Clicks, EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0);
                if (button != 1) return w.Contains(x, y);
                uint oid = ex.Doc!.Oid;
                bool ours = ex.Up(x, y, out bool close, out bool identify);
                if (close) CloseLocked(ex);
                else if (identify) _ = RustHost.ExamineIdentify(oid);
                return ours;
            }
        };
        w.DrawContent = () => Draw(ex);
        return ex;
    }

    /// <summary>The wheel scrolls the window under the pointer, and with Ctrl scales all of them.</summary>
    private static bool Wheel(ExamineWindow w, int dy)
    {
        if (!RustHost.UiMouseState(out int x, out int y)) return false;
        int mods = EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;
        if ((mods & SdlKeymod.Ctrl) == 0) return w.Wheel(dy, x, y);
        if (!w.Open || !w.Win.Contains(x, y)) return false;
        float size = ExamineKnobs.Size.V + Math.Sign(dy) * ExamineKnobs.SizeStep;
        ExamineKnobs.Size.Set(Math.Clamp(MathF.Round(size, 2), ExamineKnobs.MinSize, ExamineKnobs.MaxSize));
        _s.Pivot = (x, y);
        return true;
    }

    /// <summary>The scale was set, not wheeled: the windows grow about the middle of the screen.</summary>
    internal static void Rescaled()
    {
        lock (_s.Gate) _s.Pivot = null;
    }

    private static bool Fit(ExamineWindow w)
        => ExamineFaces.Now(out GlyphAtlas body, out GlyphAtlas name)
           && w.Fit(body, name, _s.Pivot ?? (TextRig.ViewportW * 0.5f, TextRig.ViewportH * 0.5f));

    // ---- from the host ----

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CanTake()
    {
        try { return _s.Live && GameGate.InModule && TextRig.Ready ? (byte)1 : (byte)0; }
        catch { return 0; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnSnap(RustExamineSnap* snap)
    {
        try
        {
            ExamineDoc doc = Read(snap);
            lock (_s.Gate) _s.Inbox.Enqueue(doc);
        }
        catch (Exception ex)
        {
            if (_s.Faults++ == 0)
                try { _s.Log?.Info($"ExamineService: snapshot fault ({ex.GetType().Name})"); } catch { }
        }
    }

    /// <summary>The snapshot as text of our own.</summary>
    private static ExamineDoc Read(RustExamineSnap* s)
    {
        var rows = new List<ExamineDoc.Source>((int)s->RowCount);
        for (uint i = 0; i < s->RowCount; i++)
        {
            RustExamineRow* r = &s->Rows[i];
            if ((ulong)r->Start + r->Len > s->TextLen) continue;
            rows.Add(new ExamineDoc.Source(Decode(&s->Text[r->Start], r->Len), r->Section, Resref(r->Icon)));
        }
        return new ExamineDoc(s->Kind, s->Oid, Decode(s->Name, s->NameLen), Resref(s->Icon), rows, s->CanIdentify != 0);
    }

    private static string Decode(byte* p, uint len) => p == null || len == 0 ? "" : ColorTokens.DecodeEngineText(RustHost.ReadLatin1Bytes(p, len));

    private static string Resref(byte* p)
    {
        int n = 0;
        while (n < 16 && p[n] != 0) n++;
        return Encoding.ASCII.GetString(p, n);
    }

    // ---- per frame ----

    private static void Tick()
    {
        bool inModule = GameGate.InModule;
        lock (_s.Gate)
        {
            if (!inModule)
            {
                if (_s.WasInModule) Clear();
                _s.WasInModule = false;
                return;
            }
            _s.WasInModule = true;
            while (_s.Inbox.TryDequeue(out ExamineDoc? doc)) Open(doc);
        }
    }

    private static void Clear()
    {
        _s.Inbox.Clear();
        foreach (ExamineWindow w in _s.Wins) w.Close(sound: false);
    }

    /// <summary>What a window is about: an object by its id, and a spell, a feat or an item the client was never sent (the
    /// panel then has no id) by its text.</summary>
    internal static ulong Subject(ExamineDoc doc)
    {
        if (doc.Kind is not (RustHost.ExamineSpell or RustHost.ExamineFeat) && doc.Oid is not (0 or GuiPanels.AnyTarget))
            return (doc.Kind == RustHost.ExamineItem ? 1ul : 2ul) << 48 | doc.Oid;
        uint h = 2166136261;   // not-an-offset: FNV-1a
        foreach (char c in doc.AllText()) h = (h ^ c) * 16777619;   // not-an-offset: FNV-1a
        return (8ul + doc.Kind) << 32 | h;
    }

    private static void Open(ExamineDoc doc)
    {
        bool item = doc.Kind == RustHost.ExamineItem;
        ulong subject = Subject(doc);
        Span<RustExamineSlot> slots = stackalloc RustExamineSlot[RustHost.ExamineWindows];
        for (int i = 0; i < slots.Length; i++)
        {
            ExamineWindow w = _s.Wins[i];
            slots[i] = new RustExamineSlot { Subject = w.Subject, Stamp = w.Stamp, Open = w.Open ? (byte)1 : (byte)0, Pinned = w.Pinned ? (byte)1 : (byte)0 };
        }
        int at = RustHost.ExaminePlace(slots, item, subject, ExamineKnobs.Multiple.V, ExamineKnobs.Max.V);
        if ((uint)at >= (uint)_s.Wins.Length) return;
        // Set to one window at a time, those opened before that go with the next examine unless pinned.
        if (!ExamineKnobs.Multiple.V)
            foreach (ExamineWindow w in _s.Wins)
                if (w.Index != at && IsItem(w) == item && !w.Pinned) w.Close(sound: false);
        ExamineWindow win = _s.Wins[at];
        bool fresh = !win.Open;
        win.Show(doc, subject, ++_s.Stamp);
        if (fresh) Place(win);
        Recompare();
        UiHost.BringToFront(win.Win);
    }

    private static void CloseLocked(ExamineWindow w)
    {
        if (!w.Open) return;
        w.Close();
        if (IsItem(w)) Recompare();
    }

    /// <summary>Mark the two item windows against each other, or clear the marks when there is only one.</summary>
    internal static void Recompare()
    {
        lock (_s.Gate)
        {
            if (_s.Wins[0] is not { } a || _s.Wins[1] is not { } b) return;   // the settings load before the windows exist
            bool both = ExamineKnobs.Compare.V && a.Open && b.Open;
            Mark(a, both ? b.Doc : null);
            Mark(b, both ? a.Doc : null);
        }
    }

    private static void Mark(ExamineWindow w, ExamineDoc? other)
    {
        if (w.Doc is not { } doc) return;
        if (other == null) doc.ClearMarks(); else doc.CompareTo(other);
        w.Remarked(other?.Name ?? "");
    }

    internal static void EnabledChanged()
    {
        if (ExamineKnobs.Enabled is not { V: false }) return;
        lock (_s.Gate)
            if (_s.Wins[0] != null) Clear();
    }

    // ---- placement ----

    private static bool IsItem(ExamineWindow w) => w.Index < RustHost.ExamineItemWindows;
    private static WindowPlacement PlacementOf(ExamineWindow w) => IsItem(w) ? ExamineKnobs.Items[w.Index] : ExamineKnobs.Other;
    private static Knob<bool> SizedOf(ExamineWindow w) => IsItem(w) ? ExamineKnobs.ItemSized[w.Index] : ExamineKnobs.OtherSized;

    /// <summary>Where a window opens: where the player last left it, else the first item left of the middle and the
    /// second beside it, everything else in the middle, each further window a title bar down and right.</summary>
    private static void Place(ExamineWindow w)
    {
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0 || vh <= 0 || !Fit(w)) return;
        WindowPlacement p = PlacementOf(w);
        Window r = w.Win;
        w.Sized = SizedOf(w).V;
        r.W = MathF.Min(w.DefaultW, vw);
        if (w.Sized)
        {
            (float minW, float minH) = w.MinSize();
            p.ResolveSize(vw, vh, minW, minH, 16f, out float sw, out float sh);
            r.W = sw; r.H = sh;
        }
        w.Relayout(vh, TextRig.AtlasEpoch);
        float dx = MathF.Round((vw - r.W) * 0.5f), dy = MathF.Round((vh - r.H) * 0.3f), step = 0f;
        if (IsItem(w))
        {
            const float gap = 6f;
            ExamineWindow other = _s.Wins[1 - w.Index];
            dx = MathF.Round(vw * 0.5f - r.W - gap * 0.5f);
            if (other.Open)
            {
                dx = other.Win.X + other.Win.W + gap;
                if (dx + r.W > vw) dx = other.Win.X - gap - r.W;
                dy = other.Win.Y;
            }
        }
        else
            for (int i = RustHost.ExamineItemWindows; i < _s.Wins.Length; i++)
                if (_s.Wins[i].Open && i != w.Index) step += MathF.Round(26f * Metrics.Scale);
        p.ResolvePosition(vw, vh, r.W, r.H, dx, dy, out float x, out float y);
        r.X = Window.ClampAxis(x + step, r.W, vw);
        r.Y = Window.ClampAxis(y + step, r.H, vh);
    }

    private static void Save(ExamineWindow w, bool resized)
    {
        WindowPlacement p = PlacementOf(w);
        Window r = w.Win;
        if (!resized) { p.SavePosition(r.X, r.Y, r.W, r.H, TextRig.ViewportW, TextRig.ViewportH); return; }
        SizedOf(w).Set(true);
        p.SaveBounds(r.X, r.Y, r.W, r.H, TextRig.ViewportW, TextRig.ViewportH);
    }

    internal static void ResetPositions()
    {
        lock (_s.Gate)
        {
            foreach (WindowPlacement p in ExamineKnobs.Items) p.Reset();
            ExamineKnobs.Other.Reset();
            foreach (Knob<bool> k in ExamineKnobs.ItemSized) k.Set(false);
            ExamineKnobs.OtherSized.Set(false);
            foreach (ExamineWindow w in _s.Wins)
                if (w is { Open: true }) Place(w);
        }
    }

    // ---- drawing ----

    private static void Draw(ExamineWindow w)
    {
        if (!w.Open || _s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready || !Visible) return;
        lock (_s.Gate)
        {
            if (!w.Open || !Fit(w)) return;
            int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
            if (vw != _s.ViewW || vh != _s.ViewH)
            {
                _s.ViewW = vw; _s.ViewH = vh;
                foreach (ExamineWindow each in _s.Wins)
                    if (each.Open) Place(each);
            }
            w.Win.Layer = ExamineKnobs.AboveNui.V ? UiLayer.AboveNui : UiLayer.BelowNui;
            if (RustHost.UiMouseState(out int mx, out int my)) w.NotePointer(mx, my);
            w.Relayout(vh, TextRig.AtlasEpoch);
            if (!w.Frame.Active)
            {
                w.Win.W = MathF.Min(w.Win.W, vw);
                w.Win.X = Window.ClampAxis(w.Win.X, w.Win.W, vw);
                w.Win.Y = Window.ClampAxis(w.Win.Y, w.Win.H, vh);
                w.Relayout(vh, TextRig.AtlasEpoch);
            }
            w.Draw(_s.Skin, _s.Log, Stopwatch.GetTimestamp(), vw, vh);
        }
    }
}
