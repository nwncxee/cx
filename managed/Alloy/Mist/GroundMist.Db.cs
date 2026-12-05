using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;

namespace CX.Alloy;

internal static partial class GroundMist
{
    /// <summary>A column with no floor, as the fog stage reads it: far below anything, so nothing stands over it.</summary>
    private const float NoFloor = -1e9f;

    /// <summary>Frame <paramref name="frame"/> of the live field in <paramref name="scene"/>: the tile walkmeshes seated
    /// since the last, area border eligibility for <paramref name="interior"/>, the field recentred on
    /// <paramref name="feet"/>, the area's fog, then <paramref name="dt"/> seconds of it. A new scene starts a fresh
    /// field that keeps the sources queued before its first frame. Once per frame: a second view of the same frame
    /// changes nothing.</summary>
    internal static void Frame(DbId scene, int frame, Vector3 feet, bool fogOn, float fogAmount, float dt, Vector2 wind,
                               bool interior = false)
    {
        GroundMistState s = _s;
        if (s.Scene != scene.Value)
        {
            if (s.Scene != 0)
            {
                GroundMistState old = s;
                Reset();
                s = _s;
                (s.Source, s.Sources) = (old.Source, old.Sources);
            }
            s.Scene = scene.Value;
        }
        if (s.Seq == frame) return;
        s.Seq = frame;
        int high = SceneDb.Parts.High;
        for (int p = s.Walked; p < high; p++)
        {
            if (!SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p]) continue;
            if (WalkMeshHas(p, scene)) TakeWalk(SceneDb.PartMeshDef[p]!, SceneDb.PartWorld[p]);
            else if (VisualMeshHas(p, scene)) TakeVisual(SceneDb.PartMeshDef[p]!, SceneDb.PartWorld[p]);
        }
        s.Walked = high;
        if (frame - s.WaterSeq >= WaterEvery || frame < s.WaterSeq) { s.WaterSeq = frame; TakeLiveWater(scene, high); }
        SyncArea(s, scene, interior);
        Follow(feet);
        SetFogAmount(fogOn, fogAmount);
        Step(dt, wind);
    }

    /// <summary>True when part <paramref name="p"/> carries an AABB walkmesh belonging to <paramref name="scene"/>
    /// (either embedded in a tile model or spawned separately from a <c>.wok</c> file).</summary>
    private static bool WalkMeshHas(int p, DbId scene)
    {
        MeshDef? m = SceneDb.PartMeshDef[p];
        if (m == null || m.Faces.Length == 0 || m.Positions.Length == 0) return false;
        if (SceneDb.PartKindOf[p] != PartKind.Aabb) return false;
        DbId obj = SceneDb.PartObj[p];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        return (SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Static)) != 0 && SceneDb.ObjScene[o].Value == scene.Value;
    }

    /// <summary>True when part <paramref name="p"/> carries a rendered visual mesh belonging to a tile or static
    /// object in <paramref name="scene"/> (excluding skyboxes, merged stubs, non-rendering helpers, and beams).</summary>
    private static bool VisualMeshHas(int p, DbId scene)
    {
        if (SceneDb.PartMerged[p]) return false;
        PartKind k = SceneDb.PartKindOf[p];
        if (k != PartKind.Mesh && k != PartKind.AnimMesh) return false;
        if (!SceneDb.PartMtl[p].Render || SceneDb.PartMtl[p].Beaming) return false;
        MeshDef? m = SceneDb.PartMeshDef[p];
        if (m == null || m.Positions.Length == 0 || (m.Indices.Length < 3 && m.Faces.Length == 0)) return false;
        DbId obj = SceneDb.PartObj[p];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        if (!SceneDb.ObjVisible[o] || SceneDb.ObjScene[o].Value != scene.Value) return false;
        ObjFlag flags = SceneDb.ObjFlags[o];
        return (flags & (ObjFlag.Tile | ObjFlag.Static)) != 0 && (flags & ObjFlag.Sky) == 0;
    }

    /// <summary>Update border-continuation bounds and immediate blank-ring masks whenever the scene's tile table or
    /// interior flag changes, marking the floor grid stale when border eligibility changes.</summary>
    private static void SyncArea(GroundMistState s, DbId scene, bool interior)
    {
        int high = SceneDb.Tiles.High;
        if (s.BorderTilesHigh == high && s.BorderInterior == interior) return;
        s.BorderTilesHigh = high;
        s.BorderInterior = interior;
        int prevW = s.AreaW, prevH = s.AreaH;
        Span<ulong> nextBlank = stackalloc ulong[FogVolume.MaskEdge + 2];
        nextBlank.Clear();
        int nextW = 0, nextH = 0;
        if (!scene.IsNull && !FogVolume.OutsideDark(scene, interior, out int gw, out int gh) && gw > 0 && gh > 0)
        {
            nextW = gw * (int)TileBuild.TileSize;
            nextH = gh * (int)TileBuild.TileSize;
            for (int t = 1; t < high; t++)
            {
                if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileScene[t] != scene || !SceneDb.TileIsBorder[t] || !SceneDb.TileBlank[t]) continue;
                int gx = SceneDb.TileGridX[t], gy = SceneDb.TileGridY[t];
                if (gx >= -1 && gx <= gw && gy >= -1 && gy <= gh
                    && (uint)(gy + 1) < (uint)nextBlank.Length && (uint)(gx + 1) < 64u)
                    nextBlank[gy + 1] |= 1UL << (gx + 1);
            }
        }
        bool blankChanged = false;
        for (int i = 0; i < s.BlankRing.Length; i++)
        {
            if (s.BlankRing[i] == nextBlank[i]) continue;
            s.BlankRing[i] = nextBlank[i];
            blankChanged = true;
        }
        s.AreaW = nextW;
        s.AreaH = nextH;
        if (s.AreaW != prevW || s.AreaH != prevH || blankChanged) s.Stale = true;
    }

    /// <summary>Frames between looks over the scene's parts for water: a part's class is known only once its textures
    /// land, so a tile's water is taken in on the first look after it.</summary>
    private const int WaterEvery = 30;

    /// <summary>Take in each live tile part of <paramref name="scene"/> below <paramref name="high"/> that draws as water
    /// and was not taken in yet; skipped when neither parts nor recipe classifications moved since the last check.</summary>
    private static void TakeLiveWater(DbId scene, int high)
    {
        GroundMistState s = _s;
        int live = SceneDb.Parts.Live;
        int cov = TexRegistry.CoverageSerial;
        int mtr = DrawRecipe.MtrSerial;
        int content = DrawRecipe.ContentSerial;
        int recipes = DrawRecipe.High;
        int reclass = DrawRecipe.Reclassified;
        bool bumpy = PartTable.BumpyWaterOn;
        if (high == s.WaterHigh && live == s.WaterLive && cov == s.WaterCovSerial && mtr == s.WaterMtrSerial
            && content == s.WaterContentSerial && recipes == s.WaterRecipeHigh && reclass == s.WaterReclassified
            && bumpy == s.WaterBumpyWater)
            return;
        s.WaterHigh = high;
        s.WaterLive = live;
        s.WaterCovSerial = cov;
        s.WaterMtrSerial = mtr;
        s.WaterContentSerial = content;
        s.WaterRecipeHigh = recipes;
        s.WaterReclassified = reclass;
        s.WaterBumpyWater = bumpy;
        for (int p = 0; p < high; p++)
        {
            if (s.Watered[p] || !SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p]) continue;
            CX.Alloy.Mdl.MeshDef? m = SceneDb.PartMeshDef[p];
            int r = SceneDb.PartRecipe[p];
            if (m == null || m.Indices.Length == 0 || r < 0 || DrawRecipe.Cls(r) != (int)AlloyClass.Water) continue;
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            if ((SceneDb.ObjFlags[o] & ObjFlag.Tile) == 0 || SceneDb.ObjScene[o].Value != scene.Value) continue;
            s.Watered[p] = true;
            TakeWater(m, SceneDb.PartWorld[p]);
        }
    }

    /// <summary>Tracks floor-lay and active-velocity generations so <c>Planes</c> are re-packed and uploaded only when
    /// <see cref="GroundMistState.Lays"/> moves or per-column velocities are active (plus their final zeroing frame).</summary>
    private sealed class PackPlaneState
    {
        public int PlanesGen;
        public int LastLays = -1;
        public bool HadAir;
        public int PrevAx0 = Side, PrevAx1 = -1, PrevAy0 = Side, PrevAy1 = -1;
        public float SlabLo, SlabHi;
        public bool HasSlab;
        public Vector4 BoundsXY = new(0f, 0f, -1f, -1f);
    }

    private static readonly PackPlaneState _packPlane = new();

    /// <summary>Conservative world-space XY bounds <c>(minX, minY, maxX, maxY)</c> of active floored cells with
    /// dust or mist from the last Vulkan pack (<c>z &lt; x</c> when no cells are active).</summary>
    internal static Vector4 ActiveBoundsXY => _packPlane.BoundsXY;

    /// <summary>Contiguous byte slice within a packed field upload.</summary>
    internal readonly record struct AirSlice(int Offset, int Length);

    /// <summary>Maximum dirty row-band slices emitted per array (`Cells` or `Planes`) before coalescing.</summary>
    internal const int AirBandMax = 4;
    private const int AirBandGapBytes = 8 * 1024;

    /// <summary>Write the field and the air's dust and mist for the fog stage into <paramref name="into"/>: a head (corner,
    /// side, 1 while either shows; the slab; <see cref="PackWind"/>), then a <see cref="Cell"/> and a floor plane per
    /// column. Returns the bytes written, 0 when <paramref name="gen"/> says the stage already has them; with nothing
    /// showing, the head alone.</summary>
    internal static int Pack(ref int gen, Span<byte> into)
    {
        GroundMistState s = _s;
        bool mist = Shows() && s.Laid, dust = AirScene.Lies && s.Laid, shows = mist || dust;
        int now = NextPackGen(ref s.LastGroundLegacyGen, ref s.LastAirLegacyGen, ref s.LastDustLegacy, ref s.LegacyGen,
                              s.Gen, AirScene.Gen, dust, shows);
        if (now == gen) return 0;
        gen = now;
        WriteHead(into, s, shows);
        if (!shows) return Head;
        PackBody(s, dust, fullCells: true, fullPlanes: true, px0: 0, px1: Side - 1, py0: 0, py1: Side - 1,
                 planesDirty: true, scanCells: true, into, pp: null, default, out _, default, out _);
        return PackedBytes;
    }

    /// <summary>Legacy single-span Vulkan pack entrypoint, forwarding to the slice-aware overload without throttling.</summary>
    internal static bool Pack(ref int cellsGen, ref int planesGen, Span<byte> into,
                              out int cellByteOffset, out int cellByteLength,
                              out int planeByteOffset, out int planeByteLength)
    {
        Span<AirSlice> cellSlices = stackalloc AirSlice[AirBandMax];
        Span<AirSlice> planeSlices = stackalloc AirSlice[AirBandMax];
        bool ok = Pack(ref cellsGen, ref planesGen, into, throttle: false,
                       cellSlices, out int cellCount, planeSlices, out int planeCount);
        if (cellCount > 0)
        {
            cellByteOffset = cellSlices[0].Offset;
            cellByteLength = (cellSlices[cellCount - 1].Offset + cellSlices[cellCount - 1].Length) - cellByteOffset;
        }
        else { cellByteOffset = Head; cellByteLength = 0; }
        if (planeCount > 0)
        {
            planeByteOffset = planeSlices[0].Offset;
            planeByteLength = (planeSlices[planeCount - 1].Offset + planeSlices[planeCount - 1].Length) - planeByteOffset;
        }
        else { planeByteOffset = PlanesAt; planeByteLength = 0; }
        return ok;
    }

    /// <summary>Split cell/plane pack for Vulkan: tracks <paramref name="cellsGen"/> apart from
    /// <paramref name="planesGen"/>, optionally throttles slow decay repacks when <paramref name="throttle"/> is true
    /// (bypassed on layout/area/visibility edges), and returns up to <see cref="AirBandMax"/> contiguous dirty byte
    /// slices per buffer.</summary>
    internal static bool Pack(ref int cellsGen, ref int planesGen, Span<byte> into, bool throttle,
                              Span<AirSlice> cellSlices, out int cellSliceCount,
                              Span<AirSlice> planeSlices, out int planeSliceCount)
    {
        cellSliceCount = 0;
        planeSliceCount = 0;
        GroundMistState s = _s;
        bool mist = Shows() && s.Laid, dust = AirScene.Lies && s.Laid, shows = mist || dust;
        PackPlaneState pp = _packPlane;
        bool layDirty = planesGen < 0 || cellsGen < 0 || s.Lays != pp.LastLays;
        bool urgent = !shows || layDirty || s.LastDustCol != dust;
        if (throttle && !urgent) return false;

        int now = NextPackGen(ref s.LastGroundColGen, ref s.LastAirColGen, ref s.LastDustCol, ref s.ColGen,
                              s.Gen, AirScene.ColumnGen, dust, shows);
        if (!shows)
        {
            pp.BoundsXY = new Vector4(0f, 0f, -1f, -1f);
            if (now == cellsGen) return false;
            cellsGen = -1;
            WriteHead(into, s, shows: false);
            return true;
        }
        bool airDirty = !layDirty && (s.Air || pp.HadAir);
        int py0 = 0, py1 = -1, px0 = 0, px1 = Side - 1;
        bool fullPlanes = false;
        if (layDirty || airDirty)
        {
            if (layDirty || pp.PlanesGen != planesGen)
            {
                fullPlanes = true;
                py0 = 0;
                py1 = Side - 1;
            }
            else
            {
                int loY = Side, hiY = -1;
                if (s.Air) { loY = Math.Min(loY, s.Ay0); hiY = Math.Max(hiY, s.Ay1); }
                if (pp.HadAir) { loY = Math.Min(loY, pp.PrevAy0); hiY = Math.Max(hiY, pp.PrevAy1); }
                py0 = Math.Clamp(loY, 0, Side - 1);
                py1 = Math.Clamp(hiY, -1, Side - 1);
                if (py0 == py1)
                {
                    int loX = Side, hiX = -1;
                    if (s.Air) { loX = Math.Min(loX, s.Ax0); hiX = Math.Max(hiX, s.Ax1); }
                    if (pp.HadAir) { loX = Math.Min(loX, pp.PrevAx0); hiX = Math.Max(hiX, pp.PrevAx1); }
                    px0 = Math.Clamp(loX, 0, Side - 1);
                    px1 = Math.Clamp(hiX, -1, Side - 1);
                }
            }
            pp.LastLays = s.Lays;
            pp.HadAir = s.Air;
            pp.PrevAx0 = s.Air ? s.Ax0 : Side;
            pp.PrevAx1 = s.Air ? s.Ax1 : -1;
            pp.PrevAy0 = s.Air ? s.Ay0 : Side;
            pp.PrevAy1 = s.Air ? s.Ay1 : -1;
            pp.PlanesGen++;
        }
        bool cellsDirty = now != cellsGen;
        bool planesDirty = pp.PlanesGen != planesGen;
        if (!cellsDirty && !planesDirty) return false;

        bool fullCells = cellsGen < 0 || layDirty;
        bool scanCells = fullCells || cellsDirty;
        if (!fullPlanes && planesDirty && py1 < py0 && layDirty) { fullPlanes = true; py0 = 0; py1 = Side - 1; }
        cellsGen = now;
        planesGen = pp.PlanesGen;
        WriteHead(into, s, shows: true);
        PackBody(s, dust, fullCells, fullPlanes, px0, px1, py0, py1, planesDirty, scanCells,
                 into, pp, cellSlices, out cellSliceCount, planeSlices, out planeSliceCount);
        return true;
    }

    private static int NextPackGen(ref int lastGroundGen, ref int lastAirGen, ref bool lastDust, ref int packGen,
                                   int curGroundGen, int curAirGen, bool dust, bool shows)
    {
        if (lastGroundGen != curGroundGen || (dust && lastAirGen != curAirGen) || lastDust != dust)
        {
            lastGroundGen = curGroundGen;
            if (dust) lastAirGen = curAirGen;
            lastDust = dust;
            packGen++;
        }
        return shows ? packGen : -1;
    }

    private static void AddDirtySlice(int offset, int length, Span<AirSlice> slices, ref int count)
    {
        if (length <= 0 || slices.IsEmpty) return;
        if (count > 0)
        {
            ref AirSlice last = ref slices[count - 1];
            int end = last.Offset + last.Length;
            if (offset - end <= AirBandGapBytes)
            {
                last = new AirSlice(last.Offset, (offset + length) - last.Offset);
                return;
            }
        }
        if (count < slices.Length)
        {
            slices[count++] = new AirSlice(offset, length);
            return;
        }
        int bestIdx = count - 1;
        int bestGap = offset - (slices[count - 1].Offset + slices[count - 1].Length);
        for (int i = 0; i < count - 1; i++)
        {
            int gap = slices[i + 1].Offset - (slices[i].Offset + slices[i].Length);
            if (gap < bestGap) { bestGap = gap; bestIdx = i; }
        }
        if (bestIdx == count - 1)
        {
            ref AirSlice tail = ref slices[count - 1];
            tail = new AirSlice(tail.Offset, (offset + length) - tail.Offset);
        }
        else
        {
            slices[bestIdx] = new AirSlice(slices[bestIdx].Offset, (slices[bestIdx + 1].Offset + slices[bestIdx + 1].Length) - slices[bestIdx].Offset);
            for (int i = bestIdx + 1; i < count - 1; i++) slices[i] = slices[i + 1];
            slices[count - 1] = new AirSlice(offset, length);
        }
    }

    private static void CollapseIfWide(int baseOff, int fullLen, Span<AirSlice> slices, ref int count)
    {
        if (count <= 1) return;
        long total = 0;
        for (int i = 0; i < count; i++) total += slices[i].Length;
        if (total > (long)fullLen * 60 / 100)
        {
            slices[0] = new AirSlice(baseOff, fullLen);
            count = 1;
        }
    }

    private static void PackBody(GroundMistState s, bool dust, bool fullCells, bool fullPlanes,
                                 int px0, int px1, int py0, int py1,
                                 bool planesDirty, bool scanCells, Span<byte> into, PackPlaneState? pp,
                                 Span<AirSlice> cellSlices, out int cellSliceCount,
                                 Span<AirSlice> planeSlices, out int planeSliceCount)
    {
        cellSliceCount = 0;
        planeSliceCount = 0;
        const int PlaneBytes = 16;
        Span<Vector4> planes = planesDirty ? MemoryMarshal.Cast<byte, Vector4>(into[PlanesAt..PackedBytes]) : default;
        if (scanCells)
        {
            Span<Cell> cells = MemoryMarshal.Cast<byte, Cell>(into[Head..PlanesAt]);
            float lo = float.MaxValue, hi = float.MinValue;
            int ax0 = Side, ax1 = -1, ay0 = Side, ay1 = -1;
            AirScene.BeginPack(s.Ox, s.Oy, out AirSceneState air, out bool sameGrid, out float restHeight);
            bool hasOver = s.Over;
            float area = s.AreaLevel;
            for (int y = 0; y < Side; y++)
            {
                int row = y * Side;
                float wy = s.Oy + y + 0.5f;
                int rowFirst = -1, rowLast = -1;
                for (int x = 0; x < Side; x++)
                {
                    int c = row + x;
                    float floor = s.Floor[c];
                    if (float.IsNaN(floor))
                    {
                        var emptyCell = new Cell(NoFloor, 0f, 0f, 0f);
                        if (fullCells) cells[c] = emptyCell;
                        else if (cells[c] != emptyCell)
                        {
                            cells[c] = emptyCell;
                            if (rowFirst < 0) rowFirst = c;
                            rowLast = c;
                        }
                        if (fullPlanes) planes[c] = Unfloored;
                        continue;
                    }
                    float lies = 0f, top = 0f, wet = 0f;
                    if (dust)
                    {
                        float laid = hasOver ? s.Depth[c] - area : 0f;
                        AirScene.PackColumn(air, sameGrid, c, s.Ox + x + 0.5f, wy, restHeight, laid > Trace ? laid : 0f,
                                            out lies, out top, out wet);
                    }
                    float lift = s.Lift[c] > 0f ? s.Lift[c] : 0f;
                    if (lies > 0f) top += lift;
                    var nc = new Cell(floor, wet, lies, top);
                    if (fullCells) cells[c] = nc;
                    else if (cells[c] != nc)
                    {
                        cells[c] = nc;
                        if (rowFirst < 0) rowFirst = c;
                        rowLast = c;
                    }
                    if (fullPlanes) planes[c] = PackFlowPlane(s, c);
                    if (lies <= 0f && wet <= 0f) continue;
                    if (x < ax0) ax0 = x;
                    if (x > ax1) ax1 = x;
                    if (y < ay0) ay0 = y;
                    if (y > ay1) ay1 = y;
                    float rise = 0.5f * (MathF.Abs(s.Gx[c]) + MathF.Abs(s.Gy[c]));
                    lo = MathF.Min(lo, floor - rise);
                    hi = MathF.Max(hi, floor + rise + Math.Max(lies > 0f ? top : 0f, wet > 0f ? AirScene.MistTop + lift : 0f));
                }
                if (!fullCells && rowFirst >= 0 && !cellSlices.IsEmpty)
                    AddDirtySlice(Head + rowFirst * CellBytes, (rowLast - rowFirst + 1) * CellBytes, cellSlices, ref cellSliceCount);
            }
            bool hasSlab = lo <= hi;
            if (hasSlab) MemoryMarshal.Write(into[SlabAt..], new Vector4(lo, hi, AirScene.Indoors ? 1f : 0f, AirScene.MistTop));
            if (pp != null)
            {
                pp.HasSlab = hasSlab; pp.SlabLo = lo; pp.SlabHi = hi;
                pp.BoundsXY = hasSlab
                    ? new Vector4(s.Ox + ax0 - 1f, s.Oy + ay0 - 1f, s.Ox + ax1 + 2f, s.Oy + ay1 + 2f)
                    : new Vector4(0f, 0f, -1f, -1f);
            }
            if (fullCells && !cellSlices.IsEmpty)
            {
                cellSlices[0] = new AirSlice(Head, PlanesAt - Head);
                cellSliceCount = 1;
            }
            else if (!fullCells && !cellSlices.IsEmpty)
            {
                CollapseIfWide(Head, PlanesAt - Head, cellSlices, ref cellSliceCount);
            }
        }
        else if (pp != null && pp.HasSlab)
        {
            MemoryMarshal.Write(into[SlabAt..], new Vector4(pp.SlabLo, pp.SlabHi, AirScene.Indoors ? 1f : 0f, AirScene.MistTop));
        }

        if (!planesDirty) return;
        if (fullPlanes)
        {
            if (!scanCells)
            {
                for (int c = 0; c < Side * Side; c++)
                    planes[c] = float.IsNaN(s.Floor[c]) ? Unfloored : PackFlowPlane(s, c);
            }
            if (!planeSlices.IsEmpty)
            {
                planeSlices[0] = new AirSlice(PlanesAt, PackedBytes - PlanesAt);
                planeSliceCount = 1;
            }
            return;
        }
        if (py1 < py0 || px1 < px0) return;
        int x0 = py0 == py1 ? px0 : 0, x1 = py0 == py1 ? px1 : Side - 1;
        for (int y = py0; y <= py1; y++)
        {
            int row = y * Side;
            int rowFirst = -1, rowLast = -1;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                Vector4 np = float.IsNaN(s.Floor[c]) ? Unfloored : PackFlowPlane(s, c);
                if (planes[c] == np) continue;
                planes[c] = np;
                if (rowFirst < 0) rowFirst = c;
                rowLast = c;
            }
            if (rowFirst >= 0 && !planeSlices.IsEmpty)
                AddDirtySlice(PlanesAt + rowFirst * PlaneBytes, (rowLast - rowFirst + 1) * PlaneBytes, planeSlices, ref planeSliceCount);
        }
        if (!planeSlices.IsEmpty)
            CollapseIfWide(PlanesAt, PackedBytes - PlanesAt, planeSlices, ref planeSliceCount);
    }

    private static Vector4 PackFlowPlane(GroundMistState s, int c)
    {
        uint flowBits = (uint)BitConverter.HalfToUInt16Bits((Half)s.Vx[c]) | ((uint)BitConverter.HalfToUInt16Bits((Half)s.Vy[c]) << 16);
        return new Vector4(s.Gx[c], s.Gy[c], s.Edge[c], BitConverter.UInt32BitsToSingle(flowBits));
    }

    private static void WriteHead(Span<byte> into, GroundMistState s, bool shows)
    {
        MemoryMarshal.Write(into, new Vector4(s.Ox, s.Oy, Side, shows ? 1f : 0f));
        MemoryMarshal.Write(into[SlabAt..], new Vector4(0f, -1f, 0f, AirScene.MistTop));
        PackWind(into);
    }

    /// <summary>One column as the fog stage reads it: its floor, its mist's depth, and its dust's depth and the height
    /// that dust reaches over the floor, metres.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal readonly record struct Cell(float Floor, float Mist, float Dust, float Top);

    /// <summary>Where the head's slab (the lowest floor and the highest top the air reaches, whether the area is indoors
    /// and the mist's height) starts, bytes.</summary>
    internal const int SlabAt = sizeof(float) * 4;

    /// <summary>Write the air's travel across the ground, its noise's turn, and its continuous stir clock, which move
    /// every frame the air steps even when no column changed, into the head of <paramref name="into"/> at <see cref="WindAt"/>.</summary>
    internal static void PackWind(Span<byte> into)
        => MemoryMarshal.Write(into[WindAt..], new Vector4(AirScene.Travel.X, AirScene.Travel.Y, AirScene.Evolve, AirScene.Clock));

    /// <summary>The plane of a column with no floor: level, and half a column past the edge of the floor beside it.</summary>
    private static readonly Vector4 Unfloored = new(0f, 0f, -0.5f, 0f);

    /// <summary>Where the head's wind (the air's travel across the ground, metres, and its noise's turn) starts, bytes.</summary>
    internal const int WindAt = sizeof(float) * 8;

    /// <summary>The bytes of the field's head and of one <see cref="Cell"/>; where the columns' planes start (per column
    /// its floor's climb along x and y, metres a metre, and its centre's distance from its floor's edge, metres); and
    /// the whole field as <see cref="Pack"/> writes it.</summary>
    internal const int Head = sizeof(float) * 12, CellBytes = sizeof(float) * 4, PlanesAt = Head + Side * Side * CellBytes,
                       PackedBytes = PlanesAt + Side * Side * sizeof(float) * 4;
}
