using System;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The AREA key the lightmap bake names a stored plan by, folded out of the read-aheads' peeks: the
/// tileset, every tile's id, orientation, height and flag word, every static placeable's appearance and place --
/// the area's SHAPE -- plus the settings the bake's look derives from, since nothing the engine holds says which
/// area this is. NO key rather than a wrong one: a fold that saw less than the area names none.</summary>
internal static unsafe partial class ModelLoad
{
    private const ulong FoldSeed = 14695981039346656037UL;
    private static ulong Fold(ulong h, long v) => RustHost.P19AsyncAreaKeyFoldI64(h, v);

    /// <summary>What the tile walk folded (id, orientation, height and the flag word, in loop order) and how
    /// many records it covered; set only by a walk that recognised the whole grid.</summary>
    private static ulong _tileFold;
    private static int _tileFoldN;
    private static bool _tileKeyOk;
    /// <summary>The same for the static-placeable block: appearance and the six floats per record.</summary>
    private static ulong _objFold;
    private static int _objFoldN;
    private static bool _objKeyOk;
    /// <summary>The tileset resref <c>LoadArea</c> asked for, folded at the ask.</summary>
    private static ulong _tilesetFold;
    private static bool _tilesetOk;

    /// <summary>1 cm of position and 1e-3 of orientation: the same quanta the bake key itself uses for a
    /// placement, so an area key can never be finer than the rect keys it stands in front of.</summary>
    private const float PosQuantum = 0.01f;

    /// <summary><c>LoadArea</c> entry: the last area's fold is not this one's.</summary>
    private static void ResetAreaKey()
    {
        _tileFold = _objFold = _tilesetFold = 0;
        _tileFoldN = _objFoldN = 0;
        _tileKeyOk = _objKeyOk = _tilesetOk = false;
    }

    /// <summary>The tileset the load asked for, by name: a <c>CResRef</c>'s 16 characters, case-folded (the
    /// engine compares resrefs case-insensitively, so two spellings are one tileset).</summary>
    private static void AreaKeyTileset(IntPtr resref)
    {
        if (resref == IntPtr.Zero) return;
        _tilesetFold = RustHost.P19AsyncAreaKeyFoldTileset((byte*)resref, ResRefChars);
        _tilesetOk = true;
    }

    /// <summary>The tile grid, from <see cref="WalkTiles"/>' own fold.</summary>
    private static void AreaKeyTiles(ulong fold, int n) { _tileFold = fold; _tileFoldN = n; _tileKeyOk = true; }

    /// <summary>The static-placeable block, from <see cref="FoldPlaceables"/>.</summary>
    private static void AreaKeyObjects(ulong fold, int n) { _objFold = fold; _objFoldN = n; _objKeyOk = true; }

    /// <summary>Zero-allocation streaming SHA-256 fold of every record of the peeked static-placeable block
    /// (appearance + six quantized floats), bounds/overflow-checked and NaN/Inf-sanitized in Rust.</summary>
    private static ulong FoldPlaceables(ReadOnlySpan<byte> b, uint rec0, uint count, uint stride, uint at)
        => RustHost.P19AsyncAreaKeyFoldPlaceables(b, rec0, count, stride, at, out ulong hash) ? hash : 0UL;

    /// <summary><c>LoadArea</c> has returned, so every peek has run and the area object now carries the
    /// grid, the flags and the static-placeable count the fold is proved against. Hands the bake its area key,
    /// or 0 with the reason the fold saw less than the area.</summary>
    internal static void OnLoadAreaEnd(IntPtr area, bool ok)
    {
        if (!_armed) return;
        ReportRefusals();
        var a = new CNWCArea(area);
        SceneInputs.LatchAtten();
        int tileW = area == IntPtr.Zero ? 0 : a.TileWidth;
        int tileH = area == IntPtr.Zero ? 0 : a.TileHeight;
        int spCount = area == IntPtr.Zero ? 0 : a.StaticPlaceableCount;
        byte code = RustHost.P19AsyncAreaKeyValidateEnd(
            ok, area != IntPtr.Zero, _tilesetOk, _tileBlockOff, _tileKeyOk,
            _tileFoldN, tileW, tileH, _blockOff, _objKeyOk, _objFoldN, spCount, AlloyLights.AttenLatched);
        if (code != RustHost.P19AreaKeyOk)
        {
            string no = code switch
            {
                RustHost.P19AreaKeyLoadFailed => "LoadArea failed",
                RustHost.P19AreaKeyNoArea => "the load named no area",
                RustHost.P19AreaKeyNoTileset => "the load never asked for a tileset",
                RustHost.P19AreaKeyTileBlockOff => "the tile read-ahead stood down",
                RustHost.P19AreaKeyNoTileKey => "no tile block was read ahead",
                RustHost.P19AreaKeyTileCountMismatch => $"{_tileFoldN} tile record(s) were read ahead of a {tileW}x{tileH} grid",
                RustHost.P19AreaKeyObjBlockOff => "the static-placeable read-ahead stood down",
                RustHost.P19AreaKeyNoObjKey => $"{spCount} static placeable(s) were loaded that no read-ahead saw",
                RustHost.P19AreaKeyObjCountMismatch => $"{_objFoldN} static placeable record(s) were read ahead of {spCount} loaded",
                _ => "the engine's light attenuation params are not readable yet, and the bake settings fold them",
            };
            _log?.Info($"ModelLoad: this area gets no area key -- {no}; the lightmap bake packs and probes its rects as on a first visit");
            LightmapBake.OnAreaKey(0);
            return;
        }
        ulong settings = LightmapBake.AreaSettingsHash();
        ulong key = RustHost.P19AsyncAreaKeyComputeFinal(
            _tilesetFold, tileW, tileH, _tileFold, _objFold, _objFoldN, a.Flags, settings);
        _log?.Info($"ModelLoad: area key {key:x16} -- tileset {_tilesetFold:x16}, grid {tileW}x{tileH}, tiles {_tileFold:x16}, "
                 + $"{_objFoldN} static placeable(s) {_objFold:x16}, flags {a.Flags:x}, settings {settings:x16}");
        LightmapBake.OnAreaKey(key);
    }

    /// <summary>Off-device: the fold is stable, and every term the area key claims to carry actually moves it.
    /// A key that ignored a term would serve one area's bake to another.</summary>
    internal static bool SelfCheckAreaKey(ExtenderLog log)
    {
        var check = new Checker(log, "ModelLoad.AreaKey.SelfCheck");
        const int Records = 3;
        foreach (bool typed in new[] { false, true })
        {
            int stride = typed ? TypedStride : PlainStride, at = typed ? TypedAppearanceAt : PlainAppearanceAt;
            uint type = (uint)at - PlainAppearanceAt, first = 6 + 2 * type, step = 4 + type;
            int len = Records * stride;
            Span<byte> bs = stackalloc byte[len];
            bs.Clear();
            for (int k = 0; k < Records; k++)
            {
                int rec = k * stride;
                Put(bs, rec + at, (ushort)(100 + k));
                for (uint j = 0; j < 6; j++) Put(bs, rec + first + j * step, k + j * 0.25f);
            }
            ulong h0 = FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at);
            check.Expect(h0 != 0 && h0 == FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at), $"typed={typed}: the placeable fold is deterministic");
            check.Expect(h0 != FoldPlaceables(bs, 0, Records - 1, (uint)stride, (uint)at), $"typed={typed}: a record dropped is a different fold");
            Put(bs, 2 * stride + at, (ushort)7);
            check.Expect(h0 != FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at), $"typed={typed}: an appearance is in the fold");
            Put(bs, 2 * stride + at, (ushort)102);
            Put(bs, stride + first, F32(bs, stride + first) + 1f);
            check.Expect(h0 != FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at), $"typed={typed}: a moved placeable is in the fold");
            Put(bs, stride + first, F32(bs, stride + first) - 1f);
            Put(bs, stride + first + 5 * step, F32(bs, stride + first + 5 * step) + 0.5f);
            check.Expect(h0 != FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at), $"typed={typed}: a turned placeable is in the fold");
            Put(bs, stride + first + 5 * step, F32(bs, stride + first + 5 * step) - 0.5f);
            Put(bs, stride + first, F32(bs, stride + first) + PosQuantum / 4f);
            check.Expect(h0 == FoldPlaceables(bs, 0, Records, (uint)stride, (uint)at), $"typed={typed}: a quarter of the position quantum is the same fold");
            Put(bs, stride + first, F32(bs, stride + first) - PosQuantum / 4f);
            check.Expect(first + 5 * step + 4 == stride, $"typed={typed}: the six floats end exactly at the record's stride");
        }
        ulong t = FoldSeed;
        check.Expect(Fold(t, 1) != Fold(t, 2) && Fold(Fold(t, 1), 2) != Fold(Fold(t, 2), 1), "the fold is order-dependent, so two grids of the same tiles differ");
        log.Info(check.Ok ? "ModelLoad.AreaKey.SelfCheck: passed" : "ModelLoad.AreaKey.SelfCheck: FAILED");
        return check.Ok;
    }
}
