using CX.Alloy.Db;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary><b>The route gate, over Alloy's own scene state.</b> Alloy owns everything it draws with: the
/// world matrix (<see cref="GobXform"/>), the tile fade (<see cref="TileFadeRamp"/>) and the enumeration
/// (<see cref="AreaGrid"/>, Alloy's own index of the area), so the visible set is built off that index rather
/// than scanned. <c>/alloy poll 1</c> bypasses the keyhole cache and audits it.</summary>
public sealed unsafe partial class AlloyRenderer
{

    /// <summary>The part's TileData (part+0x98, spawn-time), so the fade question is answered without
    /// dereferencing the part. A tile GOB part (window, vine) carries no part+0x98; its gob's
    /// <see cref="EngineLayout.GobTileData"/> stands in, which is the owner <c>Gob::ProxyPartDraw</c>
    /// @0x4520c0 fogs it by.</summary>
    private static readonly IntPtr[] _oTile = new IntPtr[MaxOwned];
    /// <summary>...and the tile whose CAMERA-OCCLUSION fade this part takes: its own <c>part+0x98</c>, and
    /// only for a <c>tilefade 1</c> part (<see cref="TileFadeRamp.Fades"/>). Kept apart from
    /// <see cref="_oTile"/> because the populations differ -- a tile GOB's parts take only
    /// <c>Gob::ProxyPartDraw</c> @0x4520c0's fog-of-war ramp, and merging the two would fade a window out.</summary>
    private static readonly IntPtr[] _oFadeTile = new IntPtr[MaxOwned];
    /// <summary>This pass's six frustum planes (<see cref="CullPass.Planes"/>), and whether the pass had a
    /// perspective projection to take them from. Without one every slot routes.</summary>
    private static readonly CullPlane[] _passPlanes = new CullPlane[6];
    private static bool _passFrustumOk;
    /// <summary>World units added to a slot's slack-scaled sphere before the plane test: one frame of camera
    /// motion, so a part entering the view is routed the frame it appears rather than the frame after.</summary>
    private const float RouteSlackUnits = 3f;

    /// <summary><c>/alloy poll 1</c>: bypass the keyhole cache and audit it.</summary>
    private static bool _fullPoll => Renderer.Poll.V;
    /// <summary>Period counters: matrices recomposed vs served from their own record, the keyhole cache's two
    /// halves, and the route gate's two.</summary>
    private static long _disAsked;
    private static long _routeIn, _routeOut, _pollMissAlpha;
    /// <summary>Route verdicts forced open by <see cref="RouteGate.TexStale"/> this period -- the population
    /// that bypasses the frustum gate because a retired owned texture name has to be re-resolved. One per
    /// marked slot per retire event; a still frame must read ~0.</summary>
    private static long _routeStale;
    /// <summary>Why a part was refused the dissolve, per frame. The three gates ahead of the aperture test,
    /// counted apart because "the keyhole stops at that window" is always one of them and the census is the
    /// only thing that says which.</summary>
    private static long _disNoLit, _disNoFeat;

    /// <summary>The part's world box at enrolment (min and max corners), for the dissolve verdict AND for
    /// <see cref="AreaGrid"/>'s filing -- the same box, populated by <c>ComputePartBBox</c> @0x561370 for tile
    /// geometry and six zeros for everything hanging off a gob.</summary>
    internal static readonly Box[] _oBox = StageTable.Pinned<Box>(MaxOwned);
    /// <summary>Off-device: the box verdict against the decompiled rule. A plane z = 5 facing up (0,0,1,-5):
    /// a box below it dissolves (its lowest corner is under the plane), a box above it does not, the height
    /// cut refuses a box whose top is under it, and keyhole-off refuses everything. A verdict that picks the
    /// wrong corner passes the roof through the aperture or dissolves the floor.</summary>
    private static bool KeyholeBoxSelfCheck(ExtenderLog log)
    {
        var pl = new Vector4(0f, 0f, 1f, -5f);
        var below = new Box { Min = new Vector3(-1f, -1f, 0f), Max = new Vector3(1f, 1f, 2f) };
        var above = new Box { Min = new Vector3(-1f, -1f, 6f), Max = new Vector3(1f, 1f, 8f) };
        var straddle = new Box { Min = new Vector3(-1f, -1f, 4f), Max = new Vector3(1f, 1f, 6f) };
        bool ok = PartTable.KeyholeDissolvesBox(in below, 1, pl, -10f)
                  && !PartTable.KeyholeDissolvesBox(in above, 1, pl, -10f)
                  && PartTable.KeyholeDissolvesBox(in straddle, 1, pl, -10f)
                  && !PartTable.KeyholeDissolvesBox(in below, 1, pl, 3f)      // top at 2, cut at 3: refused
                  && !PartTable.KeyholeDissolvesBox(in below, 0, pl, -10f);
        if (!ok) log.Info("AlloyRenderer.KeyholeBoxSelfCheck: FAILED -- the cached-box dissolve verdict disagrees with the decompiled rule");
        return ok;
    }

    // ================= the visible set =================

    /// <summary>A pass walks the visible set of <see cref="RouteTable"/>, not every seat.</summary>
    private static bool _visList => Renderer.VisList.V;
    private const int VisWhyReused = 0, VisWhyIndexed = 1;
    /// <summary>How far any plane may have moved before the set is built again (<c>VIS_DRIFT_UNITS</c>).</summary>
    private const float VisDriftUnits = 8f;

    /// <summary><see cref="_order"/>'s inverse permutation -- where slot i sits in the enrollment order. The
    /// index yields slots in CELL order and the enrollment order is the batch key (class, then texture, then
    /// feature/primitive, then VAO), so the query's output is sorted back into it before the class ranges are
    /// cut. Without that, one visible cell per tile would cut a batch per tile.</summary>
    private static readonly Lent<int> _orderRank = OrderTable.Rank;
    /// <summary>The slots on a gob, in enrollment order. Always in the visible set: they are the movers, and
    /// their exact per-pass verdict is the route's sphere test.</summary>
    private static readonly Lent<int> _dynList = OrderTable.Moving;
    private static int _dynN => OrderTable.Now.Moving;

    /// <summary>Does this slot MOVE -- a non-static object's part, or anything hanging off a gob? A mover is
    /// never filed in <see cref="AreaGrid"/> and never kept out of the visible set by the frustum: its sphere
    /// moves after the set is built, so its only per-pass verdict is the route's sphere test.</summary>
    private static bool IsMover(int i)
        => _oDbPart[i] >= 0
            ? (SceneDb.ObjFlags[SceneDb.PartObj[_oDbPart[i]].Index] & ObjFlag.Static) == 0
            : _oGob[i] != IntPtr.Zero;

    /// <summary>Does this world box carry bounds? The engine zeroes it in the <c>PartTriMesh</c> ctor and only
    /// <c>Scene::SpawnTile</c> fills it, so all-zero is "never filled"; a zero extent on one axis is a flat,
    /// axis-aligned surface (a wall, a floor) and IS a box. Requiring a positive width on x and y left every
    /// axis-aligned wall unboxed -- walked and sphere-tested every pass, whatever the camera saw.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool HasBox(in Box b)
        => b.Max.X >= b.Min.X && b.Max.Y >= b.Min.Y && b.Max.Z >= b.Min.Z
           && (b.Min != Vector3.Zero || b.Max != Vector3.Zero);

    private const int VisLogCap = 6;

    private static int _visLogged;

    /// <summary>In how many passes the audit goes through the whole order.</summary>
    private const int VisAuditSlices = 64;

    /// <summary>Names the first part in view that the visible set does not have: a part that flickers.</summary>
    private static void LogVisMiss(in RouteTable.Audit found)
    {
        _visLogged++;
        ref RouteTable.Books set = ref RouteTable.Now;
        int first = found.First;
        string where = "";
        if (first >= 0)
        {
            ref Box b = ref _oBox[first];
            ref Sphere sp = ref _dSph[first];
            int held = RouteTable.Slots.Slice(0, set.Count).IndexOf(first);
            // The one question the line never asked. A query reaches a slot only through the cell
            // it was FILED under and tests that cell's union box, so a box that moved after the filing
            // (DbWriteWorldBox runs on every record rewrite; the grid is built once per enrolment) is
            // invisible to every query. "filed 123 now 456" or "union no" says that is what happened;
            // "filed 123 now 123 union yes" says it is not, and the loss is downstream of the cell test.
            bool stillFiled = AreaGrid.StillFiled(first, in b, out int cellWas, out int cellNow, out bool covered);
            // dropped here means the set was built for a pass that could not see this slot; kept means
            // the query lost it
            bool setKeeps = AreaGrid.BoxInFrustum(RouteTable.Planes.AsSpan(), in b, RouteSlackUnits + VisDriftUnits);
            where = $" first miss slot {first} cls {_oCls[first]} rank {_orderRank[first]} gob {(_oGob[first] != IntPtr.Zero ? "yes" : "no")} "
                  + $"grid {(stillFiled ? "agrees" : "STALE")} (filed cell {cellWas}, box now in {cellNow}, cell union covers it: {(covered ? "yes" : "NO")}) "
                  + $"the set's own planes {(setKeeps ? "KEEP" : "drop")} the box "
                  + $"{(held >= 0 ? $"IN the set at {held} but outside its class cut" : "absent from the set")} "
                  + $"box ({b.Min.X:F1},{b.Min.Y:F1},{b.Min.Z:F1})-({b.Max.X:F1},{b.Max.Y:F1},{b.Max.Z:F1}) "
                  + $"sphere ({sp.Center.X:F1},{sp.Center.Y:F1},{sp.Center.Z:F1} r{sp.Radius:F1})";
        }
        ref readonly CullPlane was = ref RouteTable.Planes[4];
        _log?.Info($"AlloyRenderer: [vischeck] {(found.Collapsed ? "COLLAPSE (whole table)" : $"miss (slice {found.From}..{found.To} of {_orderCount})")} frame {_frameSeq}: routed {found.Routed} vs mean "
                   + $"{set.Mean}, visible set {set.Count} ({(set.Why == VisWhyReused ? "reused" : set.Why == VisWhyIndexed ? "rebuilt from the index" : "rebuilt full")}, "
                   + $"built at {set.Built}), {_dynN} gob slots, "
                   + $"{AreaGrid.Filed} filed in {AreaGrid.Occupied} cells, {AreaGrid.Unboxed} unboxed, {found.Missed} live slot(s) the set misses;"
                   + where + $" eye ({_eyePos.X:F1},{_eyePos.Y:F1},{_eyePos.Z:F1}) near plane ({_passPlanes[4].Normal.X:F2},{_passPlanes[4].Normal.Y:F2},{_passPlanes[4].Normal.Z:F2},{_passPlanes[4].Offset:F1})"
                   + $" the set's ({was.Normal.X:F2},{was.Normal.Y:F2},{was.Normal.Z:F2},{was.Offset:F1})"
                   + $" far {_passPlanes[5].Offset:F1} vs the set's {RouteTable.Planes[5].Offset:F1}");
    }

    /// <summary>The hunt's clause. Collapses and misses are LIFETIME totals (a miss must read 0 for the
    /// session, not for the period); the slice count and the box-excluded population are this period's, the
    /// latter scaled to one CYCLE. Printed when EITHER a slice or a collapse has happened, since a period made
    /// of nothing but collapse frames does no slices.</summary>
    private static string VisAuditNote()
    {
        ref RouteTable.Books set = ref RouteTable.Now;
        return set.Slices == 0 && set.Collapses == 0 ? "" : $", vischeck {set.Collapses} collapse(s) and {set.Misses} miss(es) lifetime "
                                  + $"(must be 0) over {set.Slices} slice(s) of 1/{VisAuditSlices} of the table "
                                  + $"this period ({set.BoxOnly * VisAuditSlices / Math.Max(1, set.Slices)} box-excluded/cycle)";
    }

    /// <summary>Is the slot's cull sphere inside this pass's six planes, with the route slack?</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool SphereInPass(int i)
    {
        ref Sphere s = ref _dSph[i];
        if (s.Radius >= NeverCull) return true;
        float r = s.Radius * ShadowMath.FrustumCullSlack + RouteSlackUnits;
        CullPlane[] planes = _passPlanes;
        if ((uint)planes.Length < 6) return true;
        Vector3 c = s.Center;
        return planes[0].SignedDistance(c) >= -r && planes[1].SignedDistance(c) >= -r
            && planes[2].SignedDistance(c) >= -r && planes[3].SignedDistance(c) >= -r
            && planes[4].SignedDistance(c) >= -r && planes[5].SignedDistance(c) >= -r;
    }

    private static void SetPassFrustum(in Matrix4x4 vp, bool perspective)
    {
        _passFrustumOk = perspective;
        if (perspective) CullPass.Planes(vp, _passPlanes, _eyePos);
    }

    // ================= BW7: the gate row =================

    /// <summary>The gate row per ownership slot (<see cref="RouteGate"/>). Every field's default is zero, so nothing seeds it.</summary>
    private static readonly Col<RouteGate> _gate = SeatTable.Gate;

    // ================= per-slot state the route reads =================

    /// <summary>Does the camera keyhole dissolve this part this frame -- lit, a feature that keyholes, and the
    /// dissolve column says so? The verdict is a column the dissolve step writes (<c>DbKeyhole</c>), not a
    /// question asked of the engine's camera per part per pass; the feature and lit gates still apply, since a
    /// bit that reaches a stage compiled KEYHOLING 0 does nothing.</summary>
    private static bool Dissolves(int i, IntPtr tri, ref StageCounters c)
        => DissolvesPart(i, _oDbPart[i], ref c);

    private static bool DissolvesPart(int i, int part, ref StageCounters c)
    {
        if (ShaderFeatures.NoKeyholing((int)_oFeat[i * 4])) { c.DisNoFeat++; return false; }
        if (!_oLit[i]) { c.DisNoLit++; return false; }
        c.DisAsked++;
        return SceneDb.PartDissolve[part] < 1f;
    }

    /// <summary>Does water with this world box lie flat, so that it hides nobody? Not a fall or a pane, which is taller than it is
    /// deep. A tile whose one mesh has a pool and the fall into it does: its record has one word for both.</summary>
    private static bool LiesFlat(in Box b)
        => !(b.Max.Z - b.Min.Z > MathF.Min(b.Max.X - b.Min.X, b.Max.Y - b.Min.Y));

    /// <summary>The [alloy] line's clause.</summary>
    private static string ChaseNote()
    {
        long frames = Math.Max(1, Counters._frames);
        ref RouteTable.Books set = ref RouteTable.Now;
        string s = $"route {(float)_routeIn / frames:F0}/frame, {(float)_routeOut / frames:F0} off-frustum untouched"
                 + $" ({(float)_routeStale / frames:F1}/frame forced by a retired texture name)"
                 + $"; texture memo: the registry serial moved on {_texSerialMoves} of {frames} frames"
                 + $", texture retirement {_retireStats.Checks} scans / {_retireStats.Matches} matched"
                 + (_visList ? $", visible set rebuilt {set.Builds} of {frames} frames from "
                             + $"{AreaGrid.Occupied} cells ({AreaGrid.Filed} indexed, {AreaGrid.Unboxed} unboxed ({OrderTable.Now.Boxless} never filled), "
                             + (AreaGrid.Refused > 0 ? $"{AreaGrid.Refused} REFUSED, " : "")
                             + $"{_dynN} on gobs, {set.Indexed / Math.Max(1, set.Builds)}/rebuild, {set.Trimmed / Math.Max(1, set.Builds)} cell-only candidates trimmed/rebuild, {set.Enclosed} enclosed)"
                             : ", visible set OFF") + VisAuditNote()
                 // CX-188: "asked" was the ENGINE ask, from a path that no longer exists. In DB mode the
                 // verdict is a column (SceneDb.PartDissolve, written by the dissolve step), so this counts
                 // the parts whose verdict was READ.
                 + $"; keyhole {(float)_disAsked / frames:F0}/frame read from the dissolve column"
                 // CX-188: the counts below are of the slots this pass ROUTED -- the gate rejects the rest
                 // before any of these questions is asked, and `route N/frame` above is that population.
                 // ("replayed frozen", which this used to point at, went with the static freeze.)
                 + $"; of the routed: dissolve refused {(float)_disNoLit / frames:F0} unlit + "
                 + $"{(float)_disNoFeat / frames:F0} nokeyhole-feature/frame"
                 + (_fullPoll ? $"; POLL AUDIT misses (must be 0): alpha {_pollMissAlpha}" : "");
        return s;
    }

    private static void ResetChasePeriod()
    {
        _disAsked = 0;
        _routeIn = _routeOut = 0; _routeStale = 0; _texSerialMoves = 0;
        _retireStats.Checks = _retireStats.Matches = 0;
        _pollMissAlpha = 0;
        ref RouteTable.Books set = ref RouteTable.Now;
        set.Builds = set.Indexed = set.Trimmed = set.Enclosed = set.BoxOnly = set.Slices = 0;
        _disNoLit = _disNoFeat = 0;
    }

    /// <summary>Off-device: which boxes the area index and the visible set may leave a part out by.</summary>
    internal static bool ChaseSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.ChaseSelfCheck");
        var wall = new Box { Min = new Vector3(10f, 20f, 0f), Max = new Vector3(20f, 20f, 5f) };
        var never = new Box();
        var inverted = new Box { Min = new Vector3(5f, 5f, 0f), Max = new Vector3(1f, 6f, 1f) };
        check.Expect(HasBox(in wall) && !HasBox(in never) && !HasBox(in inverted),
                     "a flat axis-aligned wall is indexed; a never-filled or inverted box is not");

        log.Info(check.Ok ? "AlloyRenderer.ChaseSelfCheck: passed"
                          : "AlloyRenderer.ChaseSelfCheck: FAILED -- the route would leave a part out by a box nobody filled");
        return check.Ok;
    }
}
