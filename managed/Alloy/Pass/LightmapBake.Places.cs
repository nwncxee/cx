using System;
using System.Buffers;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>Where the rects lie on the pages. <c>cx_core</c>'s <c>lightmap_rows</c> packs them into open rows, the baseline and
/// the detail into rows of their own on the same pages. When those are full it opens others, and the rects that had a part
/// of them lose their place.</summary>
internal static unsafe partial class LightmapBake
{
    [StructLayout(LayoutKind.Sequential)]
    private struct PlaceOutcome { public byte Placed; public int Page, X, Y; }

    /// <summary>What a rect on a page is to the surfaces, <c>lightmap_rows</c>'s <c>USE_*</c>.</summary>
    private enum Use { None, Read, Kept }

    /// <summary>Who asks for room, <c>lightmap_rows</c>'s <c>ASK_*</c>: detail farther off, detail that the player stands close
    /// to, the baseline of a few surfaces of an area that is shown, and that of a whole area or of a surface that has waited
    /// while the player walked on.</summary>
    private enum Ask { Far, Close, Few, Base }

    /// <summary>A rect on a page as the search for room sees it, <c>lightmap_rows::HeldRect</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct HeldRect { public int Page, X, Y, W, H, Tier; public Use Used; public Vector3 At; public float R; }

    /// <summary>Where the player and the window are, and how far things reach, <c>lightmap_rows::Reach</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Reach { public Vector3 Player, Window; public float Keep, Near; public int Baseline; }

    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_lm_cell(int n);
    [DllImport("cxrs")] private static extern IntPtr cxrs_lm_pages_new();
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_free(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_clear(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_pass(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_place(IntPtr p, int w, int h, byte kind, int pages, PlaceOutcome* outRes);
    [DllImport("cxrs")] private static extern byte cxrs_lm_pages_refuses(IntPtr p, int w, int h, Ask ask);
    [DllImport("cxrs")] private static extern int cxrs_lm_pages_open(IntPtr p, HeldRect* held, nuint n, Reach* reach, int w, int h, Ask ask, int pages, int* gone);
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_hold(IntPtr p, int page);
    [DllImport("cxrs")] private static extern void cxrs_lm_pages_forget(IntPtr p, int page);
    [DllImport("cxrs")] private static extern int cxrs_lm_pages_used(IntPtr p);
    [DllImport("cxrs")] private static extern long cxrs_lm_kept_texels(HeldRect* held, nuint n, Reach* reach);

    /// <summary>The packer; a self-check that packs pages of its own has one of its own.</summary>
    private sealed class PagesState
    {
        public readonly IntPtr Native = cxrs_lm_pages_new();
        ~PagesState() => cxrs_lm_pages_free(Native);
    }
    private static PagesState _pages = new();

    /// <summary>Pages up to the last one that holds a rect.</summary>
    private static int PagesUsed => cxrs_lm_pages_used(_pages.Native);

    /// <summary>Pure: the side of a rect's cell -- the rect and a gutter each side, rounded up to whole
    /// blocks, so no compressed block of a page ever holds two rects.</summary>
    internal static int Cell(int n) => cxrs_lm_cell(n);

    /// <summary>A rect's cell on its page: block-aligned, the rect <see cref="Gutter"/> texels in.</summary>
    private static void CellOf(in Rect r, out int x, out int y, out int w, out int h)
    {
        x = r.X - Gutter; y = r.Y - Gutter; w = Cell(r.W); h = Cell(r.H);
    }

    /// <summary>Pure: may a rect of <paramref name="n"/> texels begin at <paramref name="at"/> along a side of a page? Its cell is whole
    /// blocks of it.</summary>
    internal static bool IsPlace(int at, int n) => at >= Gutter && (at - Gutter) % Block == 0 && (long)at - Gutter + Cell(n) <= PageSize;

    /// <summary>Texel area a rect takes on a page: its cell.</summary>
    private static long Area(in Rect r) => (long)Cell(r.W) * Cell(r.H);

    /// <summary>A baseline rect gives its place up only once its sphere is this far past <c>lightmap.window</c>: the hysteresis that
    /// keeps those at the window's edge from baking and going as the player paces. An area that is not shown yet loses nothing
    /// with them.</summary>
    private const float WindowMargin = 1.25f;

    private static Reach ReachNow => new()
    {
        Player = AlloyRenderer.PlayerPos, Window = _win.C, Near = Lightmap.Near.V, Baseline = Baseline,
        Keep = _win.On ? Lightmap.Window.V * (Shown ? WindowMargin : 1f) : 0f,
    };

    /// <summary>No surface reads <paramref name="r"/> or draws with it still: detail that is no one's now, or a baseline rect that
    /// is no one's fallback either. One off the area's plan may still be claimed until the area is shown.</summary>
    private static bool Unread(in Rect r)
        => r.Slot < 0 && r.Records == 0 && (Shown || !r.Adopted || r.Claimed) && (r.Tier < Baseline || !r.Refined);

    /// <summary>The surfaces of detail <paramref name="r"/> have no baseline in: a lamp that reached few of them went, and they were
    /// baked anew at the density they had. They would turn to real-time light if the place of it were another's.</summary>
    private static bool StandsAlone(ref Rect r)
        => r.Alone && (r.Alone = BaseOf(r) is not (>= 0 and int own) || _rects[own].State != RState.Landed);

    /// <summary>The place of <paramref name="r"/> is nobody else's yet: its page is being baked, or it stands alone where a surface can
    /// have a baseline.</summary>
    private static bool Kept(ref Rect r)
        => r.State == RState.Queued && r.Page == _bakePage
           || !Unread(r) && StandsAlone(ref r) && (!_win.On || InWindow(r.C, r.R, _win.C, Lightmap.Window.V));

    /// <summary>The rects that are on a page, and the entry each of them has: how many.</summary>
    private static int HeldRects(HeldRect[] held, int[] entry)
    {
        int n = 0;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Page < 0) continue;
            CellOf(r, out int x, out int y, out int w, out int h);
            Use used = Kept(ref r) ? Use.Kept : Unread(r) ? Use.None : Use.Read;
            entry[n] = ri;
            held[n++] = new HeldRect { Page = r.Page, X = x, Y = y, W = w, H = h, Tier = r.Tier, Used = used, At = r.C, R = r.R };
        }
        return n;
    }

    /// <summary>Texel area of the baseline that stays on the pages, whoever asks for its place.</summary>
    private static long KeptTexels()
    {
        HeldRect[] held = ArrayPool<HeldRect>.Shared.Rent(Math.Max(_rectN, 1));
        int[] entry = ArrayPool<int>.Shared.Rent(Math.Max(_rectN, 1));
        int n = HeldRects(held, entry);
        Reach reach = ReachNow;
        long kept;
        fixed (HeldRect* h = held) kept = cxrs_lm_kept_texels(h, (nuint)n, &reach);
        ArrayPool<HeldRect>.Shared.Return(held);
        ArrayPool<int>.Shared.Return(entry);
        return kept;
    }

    /// <summary>Puts rect <paramref name="ri"/> on a page, in the rows that are open or in rows opened for it. False = everything
    /// there stays, for one that asks like that.</summary>
    private static bool Place(int ri, Ask ask)
    {
        do if (!Fits(ri) && !(OpenRows(ri, ask) && Fits(ri))) return false;
        while (!PageThere(ri));
        return true;
    }

    /// <summary>The pages that a rect may be on. Detail does not wait for a page that the device has just had no room for: what
    /// lies farther off makes room for it.</summary>
    private static int PagesFor(bool fine) => fine && _vkb.PoolWaits && !PoolAsksAgain ? Layers : PoolLimit;

    /// <summary>The page of the detail in rect <paramref name="ri"/> is there, or is made now. If not, the rect is off it again.</summary>
    private static bool PageThere(int ri)
    {
        ref Rect r = ref _rects[ri];
        if (r.Tier >= Baseline || r.Page < Layers || VkEnsurePages(r.Page + 1, exact: false) || !_vkb.PoolWaits) return true;
        Unplace(ref r);
        return false;
    }

    /// <summary>Puts rect <paramref name="ri"/> in the open rows of its kind, if they have room for it.</summary>
    private static bool Fits(int ri)
    {
        ref Rect r = ref _rects[ri];
        bool fine = r.Tier < Baseline;
        PlaceOutcome at;
        cxrs_lm_pages_place(_pages.Native, r.W, r.H, fine ? (byte)1 : (byte)0, PagesFor(fine), &at);
        if (at.Placed == 0) return false;
        (r.Page, r.X, r.Y) = (at.Page, at.X, at.Y);
        _placedArea += Area(r);
        return true;
    }

    /// <summary>The place of <paramref name="r"/> is anybody's.</summary>
    private static void Unplace(ref Rect r)
    {
        if (r.Page < 0) return;
        _placedArea -= Area(r);
        cxrs_lm_pages_forget(_pages.Native, r.Page);
        r.Page = -1;
    }

    /// <summary>Opens rows for rect <paramref name="ri"/>; what had a part of them is gone.</summary>
    private static bool OpenRows(int ri, Ask ask)
    {
        (int w, int h) = (_rects[ri].W, _rects[ri].H);
        if (cxrs_lm_pages_refuses(_pages.Native, w, h, ask) != 0) return false;
        HeldRect[] held = ArrayPool<HeldRect>.Shared.Rent(_rectN);
        int[] entry = ArrayPool<int>.Shared.Rent(_rectN), gone = ArrayPool<int>.Shared.Rent(_rectN);
        int n = HeldRects(held, entry), lost;
        Reach reach = ReachNow;
        fixed (HeldRect* p = held)
        fixed (int* g = gone)
            lost = cxrs_lm_pages_open(_pages.Native, p, (nuint)n, &reach, w, h, ask, PagesFor(_rects[ri].Tier < Baseline), g);
        for (int k = 0; k < lost; k++) gone[k] = entry[gone[k]];
        if (lost > 0) GiveUp(gone.AsSpan(0, lost));
        ArrayPool<HeldRect>.Shared.Return(held);
        ArrayPool<int>.Shared.Return(entry);
        ArrayPool<int>.Shared.Return(gone);
        return lost >= 0;
    }

    /// <summary>The rects <paramref name="gone"/> are no more, nor is the detail over a baseline rect among them: the player is far from
    /// it, and when they come back it would have nothing to fall back on. A surface that read one takes the light of the baseline,
    /// which may have to be baked for it. One that still drew with it, its newer rect on the way, takes the finest light that is in
    /// for it. No record names their places after.</summary>
    private static void GiveUp(ReadOnlySpan<int> gone)
    {
        static void Leave(int ri)
        {
            if (_rects[ri].Page < 0) return;
            if (_rects[ri].State != RState.Landed) _pending--;
            if (_owners[ri] is { Count: > 0 } o)
            {
                _evicted++;
                foreach (int i in o) { _slotRect[i] = -1; _readers.Add(i); }
                o.Clear();
            }
            Kill(ri);
        }
        _readers.Clear();
        foreach (int ri in gone)
        {
            if (_rects[ri].Tier >= Baseline)
                for (int h = _rects[ri].Halved - 1; h >= 0; h--)
                    if (_byKey.TryGetValue(Halve(_rects[ri].Key0, h), out int finer) && !Kept(ref _rects[finer])) Leave(finer);
            Leave(ri);
        }
        // before any of the entries is another rect's
        for (int i = 0; i < _recRect.Length; i++)
        {
            if (_recRect[i] < 0 || _rects[_recRect[i]].Page >= 0) continue;
            int had = _slotRect[i] >= 0 ? InFor(_rects[_slotRect[i]]) : -1;
            if (had >= 0) WriteRecord(i, had); else SetRecord(i, -1f, 0f, 0f, 0f, Pick.None);
        }
        foreach (int i in _readers)
            if (AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) Enrol(i, vao, item, Baseline);
        TouchEnrolEpoch();
    }

    /// <summary>The rect there is at <paramref name="tier"/> for the surfaces of <paramref name="key0"/>; -1 = none. One of the baseline
    /// may have found room at a part of its density alone (<see cref="PlaceHalved"/>).</summary>
    private static int RectOf(ulong key0, int tier)
    {
        for (int h = tier + _areaHalve; h <= (tier < Baseline ? tier + _areaHalve : Baseline + Math.Max(_areaHalve, MostHalved)); h++)
            if (_byKey.TryGetValue(Halve(key0, h), out int ri)) return ri;
        return -1;
    }

    /// <summary>The baseline rect of the surfaces of <paramref name="r"/>; -1 = none.</summary>
    private static int BaseOf(in Rect r) => RectOf(r.Key0, Baseline);

    /// <summary>The finest light that is in for the surfaces of <paramref name="r"/>, coarser than its own; -1 = none.</summary>
    private static int InFor(in Rect r)
    {
        for (int h = r.Halved + 1; h <= Baseline + Math.Max(_areaHalve, MostHalved); h++)
            if (_byKey.TryGetValue(Halve(r.Key0, h), out int ri) && _rects[ri].State == RState.Landed) return ri;
        return -1;
    }
}
