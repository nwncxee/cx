using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>The frame boundary: a <c>PrePresent</c> participant one priority ahead of
/// <see cref="FramePump"/>'s deferred work (deliberately last), so the order is latch the window state,
/// fold, publish, draw, UI, present. <see cref="DbFeed.Present"/> is NOT used -- the fold must run inside
/// <see cref="RenderSnapshot.Publish"/>, ahead of <c>TakeDirty</c>, or it sees an empty dirty list.</summary>
internal static class SeamDraw
{
    private static ExtenderLog? _log;
    private static bool _saidNoPass, _registered;
    private static long _frames, _views;
    private static Action<DbId, DbId>? _perView;
    private static bool _saidReasserted, _saidOrder;

    /// <summary>The renderer's per-view draw: Alloy's pass chain for one view of one scene, with the frame's
    /// hoisted engine terms. A delegate TYPE rather than <c>Action</c> because the hoist crosses by <c>in</c>
    /// reference -- a boxing copy per view would be a per-frame allocation on a hot path.</summary>
    internal static DbViewPass? Pass;

    /// <summary><see cref="Pass"/>'s signature.</summary>
    internal delegate void DbViewPass(DbId scene, DbId camera, in FrameHoist hoist);

    /// <summary>Register the boundary. Called from the seam's boot, after the knobs are declared.</summary>
    internal static void Install(ExtenderLog log)
    {
        _log = log;
        if (_registered || !Renderer.On) return;
        _registered = true;
        _perView = PerView;
        DbFeed.Draw = _perView;
        // THE fold, and the one place it happens. RenderSnapshot.Publish invokes this before it takes the
        // dirty lists, which is the only order that works: a fold after TakeDirty sees an empty list and
        // writes nothing, so the frame would publish and draw records nobody rebuilt.
        // The trigger highlight's snapshot too: it reads the engine's PartTriggers, which only the game thread may.
        // CX-188: SceneFeed.FoldWind with them -- it READS the engine scene's WindManager and WRITES the
        // engine's own shader block, and a write to engine memory is the one thing a render thread may never do.
        RenderSnapshot.Fold = f =>
        {
            long t = FrameZones.Now;
            DbAnim.Settle(); DbFeed.FoldFrame(); TriggerHighlight.Enroll(); SceneFeed.FoldWind(f);
            FrameZones.Add(FrameZones.Zone.DbFold, t);
        };
        FrameRegistry.Global.Register(FramePhase.PrePresent, 9, OnBoundary, "SeamDraw.frame", log);
        log.Info("SeamDraw: DB-mode frame boundary armed -- the CX scene database's frame runs at the present, "
               + "one priority ahead of the frame's deferred work");
    }

    /// <summary>The frame, on the game thread: fold, publish, draw every view, then the GUI. Hot; allocates nothing.</summary>
    private static void OnBoundary()
    {
        if (!Renderer.On) return;
        long t = FrameZones.Now, top0 = FrameZones.TopLevelTicks();
        try { Boundary(); }
        finally { FrameZones.Add(FrameZones.Zone.Seam, t, FrameZones.TopLevelTicks() - top0); }
    }

    /// <summary>One frame boundary. Re-asserts <c>DbFeed.Draw</c> (the feed's self-check clears it); the UI is recorded and
    /// replayed after every view, split around NUI's layers.</summary>
    private static void Boundary()
    {
        _frames++;
        if (!ReferenceEquals(DbFeed.Draw, _perView))
        {
            DbFeed.Draw = _perView;
            if (!_saidReasserted)
            {
                _saidReasserted = true;
                _log?.Always("SeamDraw: DbFeed.Draw had been cleared by something else (the feed's own "
                           + "self-check nulls it and does not restore it) -- re-asserted. Nothing was lost "
                           + "this frame, but the boot order is deciding whether the frame draws at all.");
            }
        }
        // Once a frame, as the engine's own latch is: it is per run of GUI views, not per view.
        DbGui.NewFrame();
        DbCamera.NewFrame();   // latch every camera's previous position, once, as the engine does
        CX.Ui.UiHostService.RefreshGateForDbFrame();
        long tPub = FrameZones.Now, fold0 = FrameZones.Ticks(FrameZones.Zone.DbFold);
        RenderSnapshot.Frame f = RenderSnapshot.Publish();   // Fold runs inside, ahead of TakeDirty
        FrameZones.Add(FrameZones.Zone.Publish, tPub, FrameZones.Ticks(FrameZones.Zone.DbFold) - fold0);
        DbFeed.CloseViews();
        // try/finally: Publish waits on a held frame, so a throw that skipped Release would freeze the game thread on the next present.
        int nui = 0;
        try { nui = DrawViews(f); }
        finally
        {
            try { DrawGuiLayers(nui); }
            finally { RenderSnapshot.Release(); }
        }
    }

    /// <summary>The views of a frame, no GUI flush. Returns how many layers NUI had already recorded: they sit ahead
    /// of the panels the views just captured, and <see cref="GuiCapture.Partition(int, out int)"/> needs the count.</summary>
    private static int DrawViews(RenderSnapshot.Frame f)
    {
        // Once: whether the world view leads the list or trails it decides nothing here any more (the GUI
        // flush is at the end either way), but it is the fact every "my panel is behind the world" question
        // starts from, and nothing else prints it.
        if (!_saidOrder && f.ViewCount > 1)
        {
            _saidOrder = true;
            Span<char> order = stackalloc char[RenderSnapshot.MaxViews];
            for (int k = 0; k < f.ViewCount; k++) order[k] = f.Views[k].World ? 'W' : 'g';
            _log?.Info($"SeamDraw: view list order (W = world, g = GUI panel): {new string(order[..f.ViewCount])}");
        }
        int nui = GuiCapture.LayerN;
        bool say = Renderer.HitCheck.Boot && _orderSaid < OrderBudget;
        Span<uint> orderScenes = stackalloc uint[RenderSnapshot.MaxViews];
        Span<byte> orderWhys = stackalloc byte[RenderSnapshot.MaxViews];
        int sigN = 0;
        for (int k = 0; k < f.ViewCount; k++)
        {
            ref RenderSnapshot.ViewRec v = ref f.Views[k];
            DbGui.LastWhy = 'W'; DbGui.LastIssued = 0;
            PerViewWithState(v.Scene, v.Camera, in v, in f.Hoist);
            if (!say || k >= RenderSnapshot.MaxViews) continue;
            _why[k] = DbGui.LastWhy; _issued[k] = DbGui.LastIssued;
            orderScenes[sigN] = v.Scene.Value;
            orderWhys[sigN] = (byte)DbGui.LastWhy;
            sigN++;
        }
        RustHost.NativePanelsSceneBoundsCommit();
        if (say)
        {
            ulong sig = RustHost.P19TailsSeamDrawOrderSig(orderScenes[..sigN], orderWhys[..sigN]);
            if (sig != _orderSig) { _orderSig = sig; SayOrder(f); }
        }
        SayWorldViews(f);
        return nui;
    }

    /// <summary>Issue the frame's 2D layers after the view list, in the engine's order with Alloy on as off: the
    /// panels, the below-NUI windows, NUI, the above-NUI windows, then the overlay scenes with the cursor last, in one
    /// GUI bracket. GuiPass's own flush sites run before this boundary, so a panel captured here would be issued a
    /// frame late. Hot; allocates nothing.</summary>
    private static void FlushGui(int nui)
    {
        long tFlush = FrameZones.Now;
        int panels = GuiCapture.Partition(nui, out int front);
        GuiPass.FlushWithWindows(panels, front);
        FrameZones.Add(FrameZones.Zone.GuiFlush, tFlush);
    }

    /// <summary><see cref="FlushGui"/> on the game thread, recording the windows first.</summary>
    private static void DrawGuiLayers(int nui)
    {
        CX.Ui.UiHostService.RecordWindowsForDbFrame();
        FlushGui(nui);
    }

    /// <summary>One view, as <see cref="DbFeed.Draw"/>. Reached on the single-threaded path, where the
    /// snapshot's record for this view is the one just published.</summary>
    private static void PerView(DbId scene, DbId camera)
    {
        RenderSnapshot.Frame? f = RenderSnapshot.Drain();
        if (f != null && f.ViewCount > 0)
        {
            int vc = Math.Min(f.ViewCount, RenderSnapshot.MaxViews);
            Span<uint> scenes = stackalloc uint[vc];
            Span<uint> cams = stackalloc uint[vc];
            for (int i = 0; i < vc; i++)
            {
                scenes[i] = f.Views[i].Scene.Value;
                cams[i] = f.Views[i].Camera.Value;
            }
            int k = RustHost.P19TailsSeamDrawFindView(scenes, cams, scene.Value, camera.Value);
            if (k >= 0)
            {
                PerViewWithState(scene, camera, in f.Views[k], in f.Hoist);
                return;
            }
        }
        // The feed asked for a view the snapshot does not carry, which can only mean the camera's own view
        // did not build (a degenerate rect -- the engine skips such a view too) or the two lists drifted.
        // Its own cause, not Pass's: a refusal that names the wrong reason is worse than none.
        _unmatched++;
        if (!_saidUnmatched)
        {
            _saidUnmatched = true;
            _log?.Always("SeamDraw: the feed asked to draw a view the frame's snapshot does not carry -- "
                       + "that view is NOT DRAWN. Either its camera's rect was degenerate (which the engine "
                       + "skips too) or the feed's view list and the snapshot's have drifted apart.");
        }
    }

    private static long _unmatched;
    private static bool _saidUnmatched;

    /// <summary>Fill the frame inputs this view's passes read, then run the pass chain. The inputs come from
    /// the SNAPSHOT's matrices, not from a fresh read of the camera record: the game thread may already have
    /// moved the camera for frame N+1, and a pass that re-derived its own view would then draw frame N's
    /// geometry through frame N+1's camera.</summary>
    private static void PerViewWithState(DbId scene, DbId camera, in RenderSnapshot.ViewRec v,
                                         in FrameHoist h)
    {
        _views++;
        SceneFeed.TickFromView(scene, camera, in v, in h);
        // THE view for this pass: the snapshot's, not AlloyCamera.WorldView (which is measured at an engine
        // hook that does not run in DB mode, and is one camera for the whole frame regardless). Set around
        // the pass and cleared in a finally, so a throw cannot leave a GUI panel's ortho camera latched for
        // the next frame's world.
        AlloyRenderer.DbView = new AlloyView
        {
            View = v.View, Proj = v.Proj, X = v.X, Y = v.Y, W = v.W, H = v.H,
            Aspect = v.Aspect, Near = v.Near, Far = v.Far, Fovy = v.Fovy,
            DepthNear = v.DepthNear, DepthFar = v.DepthFar,
            Perspective = v.Perspective, Valid = true,
        };
        AlloyRenderer.DbViewValid = true;
        try { DrawView(scene, camera, in v, in h); }
        finally { AlloyRenderer.DbViewValid = false; }
    }

    /// <summary>One view's draw, with <see cref="AlloyRenderer.DbView"/> already latched.</summary>
    private static void DrawView(DbId scene, DbId camera, in RenderSnapshot.ViewRec v, in FrameHoist h)
    {
        if (!v.World)
        {
            // A GUI panel view draws itself out of the database (seam-feed's DbGui): its controls are model
            // objects in its own scene and its text is CX-119's glyph runs, so there is no pass chain to run
            // and no world verdict to wait for. The view's own view*proj is what the quads sit on.
            _guiViews++;
            // CX-120 (gui): panel geometry AND text, both on the GuiPass/GuiCapture path, which already
            // owns the per-rect viewport and the GUI depth convention. Not the owned pass chain: that is not
            // re-entrant per view -- every BeginOwnedFrame clears the HDR target and ends by compositing the
            // WHOLE display -- so running it once per panel made the last panel's empty composite overwrite
            // the world (the black frames in .scratch/live/gui2 and gui3).
            long tGui = FrameZones.Now;
            _guiText += DbGui.Draw(scene, in v, (uint)Environment.TickCount);
            FrameZones.Add(FrameZones.Zone.DbGuiDraw, tGui);
            return;
        }
        if (Pass == null) { Refuse(); return; }
        Pass(scene, camera, in h);
    }

    private static long _guiViews, _guiText;

    /// <summary>The world-view tripwire's memory: the set last said, and the lines left to say.</summary>
    private sealed class WorldViewState { public ulong Sig; public int Left = 40; }
    private static WorldViewState _worldViews = new();

    /// <summary>A frame that draws the world through more than one view, or through a camera with a viewport of its
    /// own, said whenever that set changes: each such view clears its rect and paints the area from its camera.
    /// Silent, and allocation-free, on the ordinary frame of one world view through the world camera.</summary>
    private static void SayWorldViews(RenderSnapshot.Frame f)
    {
        WorldViewState st = _worldViews;
        int vc = Math.Min(f.ViewCount, RenderSnapshot.MaxViews);
        Span<byte> worldFlags = stackalloc byte[vc];
        Span<uint> scenes = stackalloc uint[vc];
        Span<uint> cams = stackalloc uint[vc];
        Span<byte> camHasRect = stackalloc byte[vc];
        for (int k = 0; k < vc; k++)
        {
            ref RenderSnapshot.ViewRec v = ref f.Views[k];
            worldFlags[k] = v.World ? (byte)1 : (byte)0;
            scenes[k] = v.Scene.Value;
            cams[k] = v.Camera.Value;
            int c = v.Camera.Index;
            camHasRect[k] = (uint)c < SceneDb.MaxCameras && SceneDb.CamViewW[c] > 0f ? (byte)1 : (byte)0;
        }
        RustTailsSeamWorldViewSigOut wv = RustHost.P19TailsSeamDrawWorldViewsSig(worldFlags, scenes, cams, camHasRect);
        int n = wv.WorldCount;
        bool odd = wv.Odd != 0;
        ulong sig = wv.Sig;
        if (sig == st.Sig || st.Left <= 0) return;
        st.Sig = sig;
        st.Left--;
        if (!odd) { _log?.Info($"SeamDraw: [worldviews] frame {f.Index}: back to one world view through the world camera"); return; }
        var sb = new System.Text.StringBuilder();
        for (int k = 0; k < f.ViewCount; k++)
        {
            ref RenderSnapshot.ViewRec v = ref f.Views[k];
            if (!v.World) continue;
            int c = v.Camera.Index, s = v.Scene.Index;
            bool cam = (uint)c < SceneDb.MaxCameras;
            DbId camScene = cam ? SceneDb.CamScene[c] : default;
            sb.Append(" | view ").Append(k).Append(" scene=").Append(s).Append(" \"")
              .Append((uint)s < SceneDb.MaxScenes ? SceneDb.SceneName[s] ?? "?" : "?").Append("\" cam=").Append(c)
              .Append(v.Camera == SceneInputs.DbWorldCamera ? " (THE world camera)" : "")
              .Append(" camScene=").Append(camScene.Index)
              .Append(cam ? $" camRect={SceneDb.CamViewX[c]:F0},{SceneDb.CamViewY[c]:F0} {SceneDb.CamViewW[c]:F0}x{SceneDb.CamViewH[c]:F0}" : "")
              .Append($" drawRect={v.X},{v.Y} {v.W}x{v.H} camPos=({v.CamPos.X:F1},{v.CamPos.Y:F1},{v.CamPos.Z:F1}) persp={v.Perspective}");
        }
        _log?.Info($"SeamDraw: [worldviews] frame {f.Index}: {n} world view(s) of {f.ViewCount}{sb}");
    }

    private const int OrderBudget = 80;
    private static int _orderSaid;
    private static ulong _orderSig;
    private static readonly char[] _why = new char[RenderSnapshot.MaxViews];
    private static readonly int[] _issued = new int[RenderSnapshot.MaxViews];

    /// <summary><c>alloy.hitcheck=1</c>: the frame's views in paint order, each with its outcome
    /// (<see cref="DbGui.LastWhy"/>) and draw count, said whenever that list changes.</summary>
    private static void SayOrder(RenderSnapshot.Frame f)
    {
        _orderSaid++;
        var sb = new System.Text.StringBuilder();
        for (int k = 0; k < f.ViewCount && k < RenderSnapshot.MaxViews; k++)
        {
            ref RenderSnapshot.ViewRec v = ref f.Views[k];
            int s = v.Scene.Index;
            string name = (uint)s < SceneDb.MaxScenes ? SceneDb.SceneName[s] ?? "?" : "?";
            if (name.StartsWith("sceneGUI_", StringComparison.Ordinal)) name = name[9..];
            sb.Append(k == 0 ? "" : " > ").Append(name).Append('#').Append(s).Append('[').Append(_why[k])
              .Append(_issued[k]).Append(' ').Append(v.X).Append(',').Append(v.Y).Append(' ').Append(v.W)
              .Append('x').Append(v.H).Append(']');
        }
        _log?.Info($"[dbviews] frame {f.Index}: {sb}");
    }

    private static void Refuse()
    {
        if (_saidNoPass) return;
        _saidNoPass = true;
        _log?.Always("SeamDraw: no renderer pass is registered for a DB-mode view (SeamDraw.Pass is unset) -- "
                   + "the scene database is being fed and published, and NOTHING IS DRAWN this session. "
                   + "This is the draw side of CX-120, not a fault in the database.");
    }

    internal static string Stats(int _)
        // "gui draws" was a lie that cost an investigation: DbGui.Draw RETURNS its text-run count, not its
        // draw count, so this line read "0 gui draws" while DbGui had walked 366498 controls and refused no
        // layer. Two numbers now, named for what they actually are -- a counter you have to read the callee's
        // source to interpret is worse than no counter.
        => $"seamdraw: {_frames} frames, {_views} views, {_guiViews} gui views ({_guiText} text runs)"
         + (_unmatched > 0 ? $", {_unmatched} views UNMATCHED" : "")
         + (Pass == null ? ", NO WORLD PASS REGISTERED" : "");
}
