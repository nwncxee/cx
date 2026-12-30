using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The bake itself, page-major and light-major: a page opens, each static light renders the static set
/// into the one scratch cube and draws every rect it reaches, and the finish stage folds the scratch pair into the
/// resident one.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>Bytes this thread allocated inside <see cref="Run"/> this period, for the period line: the
    /// frame line's GC total said gigabytes a period and nothing said whose.</summary>
    private static long _allocRun;

    private static void RunInner(int frame)
    {
        if (!VkEnsure()) return;
        _frame = frame;
        TrackWindow();
        long t = Stopwatch.GetTimestamp();
        if (!VkPool()) return;
        LampStep();
        t = Phase(Ph.Pool, t);
        InstallAreaCache();   // CX-56: before the sweep -- the plan's set is what arms Enrol at all
        t = Phase(Ph.Area, t);
        if (_rekeyPending) Rekey();
        t = Phase(Ph.Rekey, t);
        Sweep();
        t = Phase(Ph.Sweep, t);
        RefineSweep();
        t = Phase(Ph.Refine, t);
        Adopt();
        t = Phase(Ph.Adopt, t);
        AreaUpload();
        t = Phase(Ph.Upload, t);
        Pack();
        t = Phase(Ph.Pack, t);
        CollectReadback();
        IssueStashed();
        t = Phase(Ph.Collect, t);
        AreaSnap();
        t = Phase(Ph.Snap, t);
        VkSteps();
        t = Phase(Ph.Steps, t);
        ShowStep();
        UploadRecords();
        Phase(Ph.Records, t);
        PhaseFrameEnd();
    }

    /// <summary>Every owned slot the bake has not seen is offered from the frame, in view or not: the bake is
    /// over the area, not over what the camera happened to show, so a part seen for the first time is already
    /// baked. Round-robin: a chart arrives from the worker whenever it does.</summary>
    private const int SweepPerFrame = 1024;
    private static int _sweepAt;
    private static void Sweep()
    {
        if (SetHash == 0 || AreaAwaited) return;
        int per = Hold ? HoldSweepPerFrame : SweepPerFrame;
        // CX-102 measured this walk and left it alone: an enrolled slot costs one int read (the _slotRect test
        // short-circuits ahead of SlotPlacement) and an empty one two (_slotRect then _oTri), so a steady-state
        // pass over 1024 of them is ~3 us -- a matrix is only copied for a slot that actually enrols. A
        // dirty gate over it could not close either -- a mesh MeshChart permanently refuses leaves its slot
        // at -1 for ever (168 "no rect" charted draws a frame, live), which is indistinguishable from a chart
        // that has not landed yet, so every pass would count as having found something.
        for (int k = 0; k < per; k++)
        {
            int i = _sweepAt; if (++_sweepAt >= _slotRect.Length) _sweepAt = 0;
            if (_slotRect[i] != -1 || !AlloyRenderer.SlotPlacement(i, out int vao, out int item, out Matrix4x4 m)) continue;
            if (m.M44 == 0f) continue;   // never staged yet: the record's matrix is unwritten, the staging loop enrols it
            Enrol(i, vao, item);
        }
        StampSweep(per);
    }

    /// <summary>The static set moved under a page in flight: its light indices name other lights now. The
    /// page's rects stay queued and start over against the new set (or re-key away from it).</summary>
    private static void AbortBake()
    {
        _bakePage = -1; _bakeRects.Clear(); _bakeLights.Clear(); _bakePicks.Clear(); _enc.Row = 0;
    }

    /// <summary>The page finish in flight: texel rows of its union encoded so far.</summary>
    private sealed class EncodeState { public int Row; }
    private static readonly EncodeState _enc = new();
    /// <summary>Frames the next page has waited for the static caster set, and the most casters it waited on.</summary>
    private sealed class HeldWaitState { public int Frames, Peak; }
    private static readonly HeldWaitState _held = new();
    /// <summary>Texel rows of a union one encode dispatch covers: about 3 ms of a full-width union on a
    /// mid-range card. The background takes one band a frame, the hold as many as its steps allow.</summary>
    private const int EncodeRows = 128;

    /// <summary>Every caster of the set can be drawn as it is: none waits for the texture it is cut by, or for a pipeline. The page
    /// keeps the shadows it is made with, in the cache too, and one that joins while it is open is in the next light's.</summary>
    private static bool CastersIn => !CasterPass.StillUncut && CasterPass.VkCastersMade;

    /// <summary>What was packed is all queued or in: nothing more is on its way to the page that opens next.</summary>
    private static bool PassQueued => Shown && _toPack.Count == 0 && Queued().Probing == 0;

    /// <summary>Open the lowest page holding queued rects: the band of its rects the scratch's columns hold, from the
    /// leftmost cell on, the static lights reaching any of them, the scratch cleared and their coverage laid down.</summary>
    private static bool BeginPage()
    {
        // a queued rect is a pending one: with none pending there is no page to open.
        // Under the hold, Pack() already settled enrolments, so open the page immediately without a second settle wait.
        if (_pending == 0 || !Hold && _frame - _queuedAt < SettleFrames && !PassQueued) return false;
        // the bake renders the STATIC caster set: a caster still waiting out the mover hold (every one on a fresh load)
        // or a freshly admitted caster generation awaiting re-collect is not in the static set yet; cap wait frames so animated props cannot deadlock
        if (RustHost.P18PassLightLmHeldWaitContinues(CasterPass.HeldStill, CasterPass.CollectDue, _held.Frames, CasterPass.DynHoldFrames))
        {
            _held.Frames++;
            _held.Peak = Math.Max(_held.Peak, CasterPass.HeldStill);
            return false;
        }
        int page = Queued().Lowest;
        // the lowest page first, so every resident one is baked before a page that waits for room holds the bake up
        if (page == int.MaxValue || page >= Layers && !VkEnsurePages(page + 1, exact: false)) return false;
        if (!CastersIn) return false;
        _bakeRects.Clear(); _bakeLights.Clear(); _bakePicks.Clear();
        // the detail and the baseline have rows of their own on it: baked one after the other, neither has the rows between
        // encoded and read back
        bool? fine = null;
        for (int ri = 0; ri < _rectN; ri++)
        {
            if (_rects[ri].State != RState.Queued || _rects[ri].Page != page) continue;
            bool detail = _rects[ri].Tier < Baseline;
            if ((fine ??= detail) != detail) continue;
            // no live owner, or the chart range moved out from under it (a VDO slot re-pointed): the rect
            // cannot draw, so it is dropped and its readers re-enrol into a fresh one rather than land black
            ref Rect r = ref _rects[ri];
            if (r.Slot < 0 || !MeshChart.Range(r.Vao, r.Item, 0, out _, out _, out _, out _)) { Drop(ri); continue; }
            _bakeRects.Add(ri); _bakePicks.Add(PickOf(r.C, r.R));
        }
        if (_bakeRects.Count == 0) return false;
        if (!VkScratch()) return false;
        Band();
        float near = CasterPass.CubeNearPlane;
        for (int l = 0; l < _setN; l++)
        {
            // a reach inside the cube's near plane can never be baked: the cube bake refuses it every frame and the page wedges
            if (!(_setPosR[l].W > near)) continue;
            for (int k = 0; k < _bakeRects.Count; k++)
            {
                ref Rect r = ref _rects[_bakeRects[k]];
                if (Touches(l, r.C, r.R)) { _bakeLights.Add(l); break; }
            }
        }
        _bakePage = page; _bakeLight = 0;
        _pageT0 = Stopwatch.GetTimestamp();
        // the scratch planes: A' = sum rgb + coverage alpha, B' = sum luminance * direction, C' = per channel the mover's luminance
        if (!VkCoverage()) { AbortBake(); return false; }
        if (_logLeft > 0) LogNearest(page);
        int crowded = 0;
        if (_logLeft > 0)
            for (int k = 0; k < _bakeRects.Count; k++)
            {
                ref Rect r = ref _rects[_bakeRects[k]];
                int n = 0;
                for (int l = 0; l < _setN && n <= Channels; l++) if (Touches(l, r.C, r.R)) n++;
                if (n > Channels) crowded++;
            }
        if (_logLeft > 0) _log?.Info($"LightmapBake: page {page} bake begins -- {_bakeRects.Count} rects, {_bakeLights.Count} static lights, "
                                     + $"{crowded} rects touched by more than {Channels} (their weaker lights' creature shadows are the live estimate)"
                                     + (_held.Frames > 0 ? $", after {_held.Frames} frame(s) waiting for up to {_held.Peak} casters to join the static set" : "")
                                     + (_knownLogged ? "" : "; known differences on baked surfaces: no static specular beyond the one directional lobe, non-Static placeables cast no shadow from static lights, a fixed-disc penumbra where the live loop runs PCSS"));
        _knownLogged = true;
        _held.Frames = 0; _held.Peak = 0;
        return true;
    }

    /// <summary>The page's rects cut to the band the scratch holds: its column 0 at the leftmost cell, and only the
    /// rects whose cells end inside it. The rest stay queued for a later band of the same page.</summary>
    private static void Band()
    {
        BakeVkState s = _vkb;
        s.BandX = 0;
        if (s.Cols >= PageSize) return;
        int left = PageSize;
        foreach (int ri in _bakeRects) { CellOf(_rects[ri], out int cx, out _, out _, out _); left = Math.Min(left, cx); }
        s.BandX = left;
        int kept = 0;
        for (int k = 0; k < _bakeRects.Count; k++)
        {
            CellOf(_rects[_bakeRects[k]], out int cx, out _, out int cw, out _);
            if (cx + cw > left + s.Cols) continue;
            _bakeRects[kept] = _bakeRects[k]; _bakePicks[kept] = _bakePicks[k]; kept++;
        }
        _bakeRects.RemoveRange(kept, _bakeRects.Count - kept);
        _bakePicks.RemoveRange(kept, _bakePicks.Count - kept);
    }

    /// <summary>Diag for a surface baked wrong: the page's rect nearest the camera, its sphere, and the
    /// static lights that reach it (with the nearest one's distance against its reach when none does).</summary>
    private static void LogNearest(int page)
    {
        Vector3 cam = FrameInputs.CameraPos;
        int best = -1; float bd = float.MaxValue;
        for (int k = 0; k < _bakeRects.Count; k++)
        {
            float d = (_rects[_bakeRects[k]].C - cam).LengthSquared();
            if (d < bd) { bd = d; best = _bakeRects[k]; }
        }
        if (best < 0) return;
        ref Rect r = ref _rects[best];
        int n = 0, nl = -1; float nd = float.MaxValue;
        for (int l = 0; l < _setN; l++)
        {
            if (Touches(l, r.C, r.R)) n++;
            float d = (new Vector3(_setPosR[l].X, _setPosR[l].Y, _setPosR[l].Z) - r.C).Length();
            if (d < nd) { nd = d; nl = l; }
        }
        _log?.Info($"LightmapBake: [diag] page {page} nearest rect {r.W}x{r.H} at ({r.C.X:F1},{r.C.Y:F1},{r.C.Z:F1}) r={r.R:F1} slot {r.Slot}: "
                   + $"{n} static lights reach it" + (nl >= 0 ? $", nearest light {nd:F1}u away with reach {_setPosR[nl].W:F1}" : "")
                   + $", {(cam - r.C).Length():F1}u from the camera");
    }

    /// <summary>One light over the page: the bake program takes the light and its scratch cube exactly the
    /// way the lit stage takes a cube slot (slot 0 of a one-cube array), and every rect it reaches adds.</summary>
    /// <summary>The cube bake's near plane: the self-shadow skip radius, so a brazier's bowl does not block
    /// every steep ray from its own light node.</summary>
    private static float BakeNear => AlloyLights.ShadowNearWorld;

    /// <summary>The page's final pass, a band of <see cref="EncodeRows"/> a call: the scratch planes encode to
    /// BC6H/BC7 blocks for A and B, C goes straight into the layer; after the last band each baked rect's cell
    /// is copied in (cells only: cache-hit rects on the page stay untouched), then the readback and the
    /// records. Returns <see cref="Step"/>'s answer.</summary>
    private static bool FinishPage()
    {
        int page = _bakePage;
        // the encode and the readback cover the union of what landed (its cells: whole blocks), never the page
        int x0 = PageSize, y0 = PageSize, x1 = 0, y1 = 0;
        for (int k = 0; k < _bakeRects.Count; k++)
        {
            CellOf(_rects[_bakeRects[k]], out int cx, out int cy, out int cw, out int ch);
            x0 = Math.Min(x0, cx); y0 = Math.Min(y0, cy);
            x1 = Math.Max(x1, cx + cw); y1 = Math.Max(y1, cy + ch);
        }
        int y = y0 + _enc.Row, bw = (x1 - x0) / Block, bh = Math.Min(EncodeRows, y1 - y) / Block;
        // a rect of the page in flight was evicted or dropped between bands and the union shrank under the
        // rows already encoded: the page starts over rather than dispatch a negative region
        if (bw <= 0 || bh <= 0) { AbortBake(); return true; }
        if (!VkEncode(page, x0 / Block, y / Block, bw, bh)) return false;
        _enc.Row += bh * Block;
        if (y0 + _enc.Row < y1) return Hold;
        for (int k = 0; k < _bakeRects.Count; k++)
        {
            CellOf(_rects[_bakeRects[k]], out int cx, out int cy, out int cw, out int ch);
            VkCopyCell(page, cx, cy, cw, ch);
        }
        VkCopyCells();
        FinishLanding(page, x0, y0, x1, y1);
        return true;
    }

    /// <summary>The page's cells are in: queue (or stash) its readback, land its rects, close the page.</summary>
    private static void FinishLanding(int page, int x0, int y0, int x1, int y1)
    {
        // the readback: the union's raw bits into one PBO, fenced; CollectReadback writes the files. A previous
        // page's readback still in flight is never waited on: the render thread does not stall for a cache
        // file, and a page landing that close behind another goes uncached (a miss next session, nothing else).
        if (!ReadbackIdle) { CollectReadback(); IssueStashed(); }
        if (ReadbackIdle) QueueReadback(page, x0, y0, x1 - x0, y1 - y0, _bakeRects);
        // CX-102: a copy still draining must not turn this landing into a cache miss -- its region waits and is
        // queued the moment the PBO is free, with the rects that have kept their place until then.
        else StashReadback(page, x0, y0, x1 - x0, y1 - y0, _bakeRects);
        for (int k = 0; k < _bakeRects.Count; k++) { Land(_bakeRects[k], false); _pending--; }
        double ms = (Stopwatch.GetTimestamp() - _pageT0) * 1000.0 / Stopwatch.Frequency;
        _pageMs += ms; _pageMsN++;
        if (_logLeft-- > 0) _log?.Info($"LightmapBake: page {page} landed -- {_bakeRects.Count} rects over {_bakeLights.Count} lights in {ms:F0} ms wall");
        AbortBake();
    }
}
