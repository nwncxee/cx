using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The door fade: a behaviour port of <c>Scene::FadeDoors</c> @0x467990 -- integrator, clamp,
/// face test and per-frame world walk -- driven by <c>SceneSlots.Animate</c> through <see cref="Tick"/>
/// and <see cref="StepDb"/>. Not cosmetic: <c>HitTest.Admits</c> refuses a door at or below
/// <c>mindooralpha</c>. GL-free, allocation-free.</summary>
internal static unsafe class DoorFade
{
    /// <summary>Seconds a door needs to cross the whole alpha range: the engine divides <c>DeltaT</c> by this
    /// (the 0.3f at 0x12ee9f0) and adds or subtracts the quotient.</summary>
    private const float FadeSeconds = 0.3f;
    /// <summary>How far the entered face's outward normal must lean toward the scene focus before the door is
    /// driven opaque -- the 0.1f at 0x12eeeac, compared as <c>0.1 &lt; dot</c>.</summary>
    private const float OpaqueDot = 0.1f;

    private struct DoorCacheEntry
    {
        public Matrix4x4 ObjWorld;
        public Vector3 ObjPos;
        public Quaternion ObjRot;
        public Vector3 Lo, Hi, Pos;
        public Quaternion Rot;
        public long ObjMark, PartsMaxMark, PartsClockSeen;
        public int PartFirst, PartCount;
        public byte LodShown;
        public bool HasBounds, Valid;
    }

    /// <summary>Live engine symbol cache and dense door table / cached local bounds for the per-frame door fade.</summary>
    private sealed class DoorFadeState
    {
        public float* MinAlpha;
        public bool Resolved;
        public uint SceneVal;
        public DbList? Members;
        public int MemberCount;
        public long ObjClock = -1, SceneClock = -1;
        public DbId[] DoorIds = new DbId[32];
        public int DoorCount;
        public DoorCacheEntry[] Cache = new DoorCacheEntry[32];
        public int CacheCount;
    }

    private static readonly DoorFadeState _s = new();

    /// <summary>Live <c>mindooralpha</c> floor from the engine symbol when resolved, keeping
    /// <see cref="HitTest.MinDoorAlpha"/> synced so draw fade and pick gate share one floor.</summary>
    internal static float Floor()
    {
        if (!_s.Resolved)
        {
            _s.Resolved = true;
            _s.MinAlpha = (float*)Native.Sym(SymbolMap.MinDoorAlpha);
        }
        if (_s.MinAlpha != null)
        {
            float floor = *_s.MinAlpha;
            HitTest.MinDoorAlpha = floor;
            return floor;
        }
        return HitTest.MinDoorAlpha;
    }

    /// <summary>Step every visible door's fade in world <paramref name="scene"/> for one frame, matching
    /// <c>Scene::FadeDoors</c> @0x467990: fades doors between camera and focus to <c>mindooralpha</c> and
    /// drives others back to opaque.</summary>
    internal static void Tick(DbId scene, Vector3 camPos, Vector3 focus, float dt)
        => Tick(scene, camPos, focus, dt, Floor());

    /// <inheritdoc cref="Tick(DbId, Vector3, Vector3, float)"/>
    internal static void Tick(DbId scene, Vector3 camPos, Vector3 focus, float dt, float floor)
    {
        if (!SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index] || !(dt > 0f)) return;
        DbList? members = SceneDb.SceneObjects[scene.Index];
        if (members == null) return;
        DoorFadeState st = _s;
        long objClock = SceneDb.Objects.MarkClock, sceneClock = SceneDb.Scenes.MarkClock;
        if (!ReferenceEquals(st.Members, members) || st.SceneVal != scene.Value
            || st.MemberCount != members.Count || st.ObjClock != objClock || st.SceneClock != sceneClock)
            RebuildDoorList(st, scene, members, objClock, sceneClock);
        float step = dt / FadeSeconds;
        long partsClockNow = SceneDb.Parts.MarkClock;
        for (int k = 0; k < st.DoorCount; k++)
        {
            DbId id = st.DoorIds[k];
            if (!SceneDb.Objects.Valid(id)) continue;
            int o = id.Index;
            if (!SceneDb.ObjVisible[o] || (SceneDb.HitObjClass[o] & HitTest.ClassDoor) == 0) continue;
            // Scene::FadeDoors walks dynamic gobbucket gobs only; tiles/static placeables live in BSP TileData (tno01_m50_11 carries ClassDoor).
            if (SceneDb.HitObjStatic[o] || (SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Static)) != 0) continue;
            if (!CachedLocalBounds(st, o, partsClockNow, out Vector3 bmin, out Vector3 bmax, out Vector3 pos, out Quaternion rot, out long oMark))
                continue;
            bool opaque = Opaque(bmin, bmax, pos, rot, camPos, focus);
            StepDb(id, step, opaque, floor);
            long afterMark = SceneDb.Objects.MarkAt(o);
            if (afterMark != oMark)
            {
                int ci = RustHost.P17DbDoorCacheLookup(o);
                if ((uint)ci < (uint)st.CacheCount)
                {
                    st.Cache[ci].ObjMark = afterMark;
                    st.Cache[ci].PartsMaxMark = MaxPartMark(st.Cache[ci].PartFirst, st.Cache[ci].PartCount);
                    st.Cache[ci].PartsClockSeen = SceneDb.Parts.MarkClock;
                }
            }
        }
    }

    private static void RebuildDoorList(DoorFadeState st, DbId scene, DbList members, long objClock, long sceneClock)
    {
        if (st.SceneVal != scene.Value)
        {
            RustHost.P17DbDoorCacheReset(scene.Value);
            st.CacheCount = 0;
        }
        else
        {
            for (int k = 0; k < st.DoorCount; k++)
            {
                DbId prevId = st.DoorIds[k];
                if (!SceneDb.Objects.Valid(prevId))
                {
                    int ci = RustHost.P17DbDoorCacheLookup(prevId.Index);
                    int last = RustHost.P17DbDoorCacheActiveCount() - 1;
                    if (ci >= 0 && RustHost.P17DbDoorCacheUntrack(prevId.Index))
                    {
                        if (ci < last && (uint)last < (uint)st.CacheCount)
                            st.Cache[ci] = st.Cache[last];
                        if ((uint)last < (uint)st.CacheCount)
                            st.Cache[last] = default;
                        st.CacheCount = RustHost.P17DbDoorCacheActiveCount();
                    }
                }
            }
        }
        int n = 0, mc = members.Count;
        for (int k = 0; k < mc; k++)
        {
            DbId id = members[k];
            if (!SceneDb.Objects.Valid(id)) continue;
            int o = id.Index;
            if ((SceneDb.HitObjClass[o] & HitTest.ClassDoor) == 0) continue;
            if (SceneDb.HitObjStatic[o] || (SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Static)) != 0) continue;
            if (n == st.DoorIds.Length) Array.Resize(ref st.DoorIds, st.DoorIds.Length * 2);
            st.DoorIds[n++] = id;
        }
        st.DoorCount = n;
        st.SceneVal = scene.Value;
        st.Members = members;
        st.MemberCount = mc;
        st.ObjClock = objClock;
        st.SceneClock = sceneClock;
    }

    private static long MaxPartMark(int first, int count)
    {
        long max = 0;
        for (int p = first; p < first + count; p++)
        {
            long pm = SceneDb.Parts.MarkAt(p);
            if (pm > max) max = pm;
        }
        return max;
    }

    private static bool CachedLocalBounds(DoorFadeState st, int o, long partsClockNow,
                                          out Vector3 lo, out Vector3 hi, out Vector3 pos, out Quaternion rot, out long oMark)
    {
        int ci = RustHost.P17DbDoorCacheLookup(o);
        if (ci < 0)
        {
            ci = RustHost.P17DbDoorCacheTrack(o);
            if (ci < 0)
            {
                oMark = SceneDb.Objects.MarkAt(o);
                return LocalBounds(o, out lo, out hi, out pos, out rot);
            }
            if (ci >= st.Cache.Length) Array.Resize(ref st.Cache, Math.Max(ci + 1, st.Cache.Length * 2));
            if (ci >= st.CacheCount) st.CacheCount = ci + 1;
            st.Cache[ci] = default;
        }
        ref DoorCacheEntry c = ref st.Cache[ci];
        oMark = SceneDb.Objects.MarkAt(o);
        int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
        byte lod = SceneDb.ObjLodShown[o];
        bool partsSame = c.Valid && c.PartFirst == first && c.PartCount == count;
        if (partsSame && c.PartsClockSeen != partsClockNow)
        {
            long pMax = MaxPartMark(first, count);
            if (pMax <= c.PartsMaxMark) c.PartsClockSeen = partsClockNow;
            else partsSame = false;
        }
        if (partsSame && c.ObjMark == oMark && c.LodShown == lod
            && c.ObjWorld == SceneDb.ObjWorld[o] && c.ObjPos == SceneDb.ObjPos[o] && c.ObjRot == SceneDb.ObjRot[o])
        {
            lo = c.Lo; hi = c.Hi; pos = c.Pos; rot = c.Rot;
            return c.HasBounds;
        }
        bool has = LocalBounds(o, out lo, out hi, out pos, out rot);
        c.ObjWorld = SceneDb.ObjWorld[o];
        c.ObjPos = SceneDb.ObjPos[o];
        c.ObjRot = SceneDb.ObjRot[o];
        c.Lo = lo; c.Hi = hi; c.Pos = pos; c.Rot = rot;
        c.ObjMark = oMark;
        c.PartsMaxMark = MaxPartMark(first, count);
        c.PartsClockSeen = partsClockNow;
        c.PartFirst = first;
        c.PartCount = count;
        c.LodShown = lod;
        c.HasBounds = has;
        c.Valid = true;
        return has;
    }

    /// <summary>Object <paramref name="o"/>'s bounding box in its own unrotated frame (scaled, as
    /// <c>Part::GetMinimumBoundingBox</c> computes <c>Gob+0x160..0x174</c>), plus its raw position and unit
    /// orientation (<c>ObjPos</c>/<c>ObjRot</c>). <c>Scene::FadeDoors</c> @0x567990 reads raw <c>Gob+0xa8</c>
    /// and <c>Gob+0xb4</c>, never <c>GetAdjustedPosition</c>/<c>GetAdjustedOrientation</c>: feeding a visual
    /// transform's pitch/roll and translation into the vertical-door fade test permanently fades horizontal
    /// trapdoors and ceiling hatches to <c>mindooralpha</c>, making them unclickable.</summary>
    internal static bool LocalBounds(int o, out Vector3 lo, out Vector3 hi, out Vector3 pos, out Quaternion rot)
    {
        lo = new Vector3(float.MaxValue);
        hi = new Vector3(float.MinValue);
        pos = SceneDb.ObjPos[o];
        Quaternion q = SceneDb.ObjRot[o];
        rot = q.LengthSquared() > 0f ? Quaternion.Normalize(q) : Quaternion.Identity;
        int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
        if (count <= 0) return false;
        Matrix4x4 objWorld = SceneDb.ObjWorld[o];
        Matrix4x4 worldToLocal;
        if (Matrix4x4.Invert(objWorld, out Matrix4x4 invObj))
        {
            float s = DbAnim.ScaleOf(objWorld);
            worldToLocal = s > 0f ? invObj * Matrix4x4.CreateScale(s) : invObj;
        }
        else
        {
            worldToLocal = Matrix4x4.CreateTranslation(-pos)
                         * Matrix4x4.CreateFromQuaternion(Quaternion.Conjugate(rot));
        }
        byte lod = SceneDb.ObjLodShown[o];
        for (int p = first; p < first + count; p++)
        {
            if (!SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) continue;
            if (SceneDb.LodHidden(SceneDb.PartLodTree[p], lod)) continue;
            Vector3 a = SceneDb.HitPartBMin[p], b = SceneDb.HitPartBMax[p];
            if (a.X > b.X) continue;
            Matrix4x4 toGob = SceneDb.PartWorld[p] * worldToLocal;
            Vector3 c = (a + b) * 0.5f, e = (b - a) * 0.5f;
            Vector3 tc = Vector3.Transform(c, toGob);
            var ext = new Vector3(
                MathF.Abs(toGob.M11) * e.X + MathF.Abs(toGob.M21) * e.Y + MathF.Abs(toGob.M31) * e.Z,
                MathF.Abs(toGob.M12) * e.X + MathF.Abs(toGob.M22) * e.Y + MathF.Abs(toGob.M32) * e.Z,
                MathF.Abs(toGob.M13) * e.X + MathF.Abs(toGob.M23) * e.Y + MathF.Abs(toGob.M33) * e.Z);
            lo = Vector3.Min(lo, tc - ext);
            hi = Vector3.Max(hi, tc + ext);
        }
        return lo.X <= hi.X;
    }

    /// <summary>The engine's clamp, in its order: ceiling at 1 first, then the <c>mindooralpha</c> floor, so a
    /// floor above 1 wins (NaN-safe in Rust).</summary>
    internal static float Clamp(float alpha, float floor) => RustHost.P17DbDoorClamp(alpha, floor);

    /// <summary>One door object's new fade, into the two columns that carry it. The single writer on purpose:
    /// <see cref="SceneDb.HitObjFadeAlpha"/> is what the hit test gates a click on (<c>Gob::HitCheck</c>'s
    /// <c>mindooralpha</c> test), <c>SceneDb.PartFade</c> is what the draw multiplies in, and a door faded out
    /// of the picture but not the pick is the bug one writer prevents.</summary>
    internal static void StepDb(DbId obj, float step, bool opaque, float floor)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index;
        float a = Clamp(SceneDb.HitObjFadeAlpha[o] + (opaque ? step : -step), floor);
        bool moved = SceneDb.HitObjFadeAlpha[o] != a;
        if (moved) SceneDb.HitObjFadeAlpha[o] = a;
        int first = SceneDb.ObjPartFirst[o];
        for (int i = first; i < first + SceneDb.ObjPartCount[o]; i++)
        {
            if (SceneDb.PartFade[i] == a) continue;
            SceneDb.PartFade[i] = a;
            SceneDb.TouchPart(i, Dirty.Material);
            moved = true;
        }
        if (moved) SceneDb.Touch(obj, Dirty.Material);
    }

    /// <summary>Should this door be driven toward opaque? The engine's test from <c>Scene::FadeDoors</c>
    /// @0x467a6e..0x467d5b: a segment through the door's box, from the camera in the gob's frame to its mirror
    /// about the ROTATED centre; the entered face's outward normal must lean toward the scene focus, and a
    /// camera inside the box fades out. The mixed frames are parity: xy inverse-rotated, z the rotated centre's.</summary>
    internal static bool Opaque(Vector3 bmin, Vector3 bmax, Vector3 pos, Quaternion rot,
                               Vector3 camPos, Vector3 focus)
    {
        Vector3 centre = (bmin + bmax) * 0.5f;
        Vector3 rc = Vector3.Transform(centre, rot);
        Vector3 world = pos + rc;
        // `operator-(Quaternion const&)` @0x4b5d50 negates the STORED w and nothing else; for a rotation that
        // is the inverse, and Numerics reads the same four floats as (x, y, z, w).
        Vector3 local = Vector3.Transform(camPos - world, new Quaternion(rot.X, rot.Y, rot.Z, -rot.W));
        var a = new Vector3(local.X, local.Y, rc.Z);
        var b = new Vector3(2f * rc.X - local.X, 2f * rc.Y - local.Y, rc.Z);
        int face = BoxEnterFace(a, b, bmin, bmax);
        if (face < 0) return false;
        Vector3 n = default;
        // face 1..6 = -x, +x, -y, +y, -z, +z; face 0 (segment misses) takes the engine's own fallthrough,
        // axis 0 with a positive sign, and lets the dot decide.
        int axis = (face - 1) / 2;
        float sign = ((face - 1) & 1) != 0 ? 1f : -1f;
        if (axis == 0) n.X = sign; else if (axis == 1) n.Y = sign; else n.Z = sign;
        return Vector3.Dot(Vector3.Transform(n, rot), Normalize(focus - world)) > OpaqueDot;
    }

    /// <summary><c>normalize(Vector const&amp;)</c> @0x4b37d0: a zero vector comes back as (1, 0, 0).</summary>
    private static Vector3 Normalize(Vector3 v)
    {
        float len2 = v.LengthSquared();
        return len2 == 0f ? new Vector3(1f, 0f, 0f) : v * (1f / MathF.Sqrt(len2));
    }

    /// <summary><c>BoxIntersect(A, B, min, max)</c> @0x4b7f20: delegated to NaN-safe Rust <c>door_box_enter_face</c>.</summary>
    internal static int BoxEnterFace(Vector3 a, Vector3 b, Vector3 min, Vector3 max)
        => RustHost.P17DbDoorBoxEnterFace(a, b, min, max);

    /// <summary>Off-device (run-demo.sh): the fade integrator, the clamp and the face test. All three fail
    /// SILENTLY on the screen -- a wrong face normal picks the wrong side of the door, a wrong clamp order
    /// pins the alpha at the floor, and both read as "doors do not fade" or, worse, as doors that no longer
    /// take a click. False = do not arm the Alloy path, so the engine keeps its own FadeDoors.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DoorFade.SelfCheck");

        check.Expect(Clamp(1.5f, 0.25f) == 1f, "the ceiling is 1");
        check.Expect(Clamp(-1f, 0.25f) == 0.25f, "the floor is mindooralpha");
        check.Expect(Clamp(0.5f, 0.25f) == 0.5f, "an alpha inside the range is untouched");
        check.Expect(Clamp(0.5f, 1.5f) == 1.5f, "the floor is applied AFTER the ceiling, so a floor above 1 wins");
        // 0.3s edge to edge: a 60Hz frame moves one twentieth of the range
        check.Expect(MathF.Abs((1f / 60f) / FadeSeconds - 0.05555f) < 1e-4f, "a 60Hz frame steps 1/18 of the range");

        // A door leaf in the xz plane, thin across y, centred on its gob: the shape every NWN door has.
        var bmin = new Vector3(-1f, -0.1f, -1f);
        var bmax = new Vector3(1f, 0.1f, 1f);
        check.Expect(BoxEnterFace(new Vector3(0f, 5f, 0f), new Vector3(0f, -5f, 0f), bmin, bmax) == 4,
                     "a segment from +y enters the +y face");
        check.Expect(BoxEnterFace(new Vector3(0f, -5f, 0f), new Vector3(0f, 5f, 0f), bmin, bmax) == 3,
                     "...and from -y the -y face");
        check.Expect(BoxEnterFace(new Vector3(5f, 0f, 0f), new Vector3(-5f, 0f, 0f), bmin, bmax) == 2,
                     "+x enters the +x face");
        check.Expect(BoxEnterFace(new Vector3(-5f, 0f, 0f), new Vector3(5f, 0f, 0f), bmin, bmax) == 1,
                     "-x enters the -x face");
        check.Expect(BoxEnterFace(new Vector3(0f, 0f, 5f), new Vector3(0f, 0f, -5f), bmin, bmax) == 6,
                     "+z enters the +z face");
        check.Expect(BoxEnterFace(new Vector3(0f, 0f, -5f), new Vector3(0f, 0f, 5f), bmin, bmax) == 5,
                     "-z enters the -z face");
        check.Expect(BoxEnterFace(default, new Vector3(0f, 5f, 0f), bmin, bmax) == -1,
                     "a start point inside the box is the engine's -1, which fades the door out");
        check.Expect(BoxEnterFace(new Vector3(9f, 5f, 0f), new Vector3(9f, -5f, 0f), bmin, bmax) == 0,
                     "a segment that misses the box is 0");
        check.Expect(BoxEnterFace(new Vector3(5f, 5f, 0f), new Vector3(9f, 9f, 0f), bmin, bmax) == 0,
                     "both endpoints outside the same faces is the trivial reject");

        // The target rule: opaque when camera and focus are on the SAME side of the leaf, faded when the
        // door stands between them. This is the whole feature -- get the sign wrong and doors go solid
        // exactly when they should clear.
        check.Expect(Opaque(bmin, bmax, default, Quaternion.Identity, new Vector3(0f, 5f, 0f), new Vector3(0f, 9f, 0f)),
                     "camera and focus on the same side: opaque");
        check.Expect(!Opaque(bmin, bmax, default, Quaternion.Identity, new Vector3(0f, 5f, 0f), new Vector3(0f, -9f, 0f)),
                     "the door between camera and focus: faded");
        check.Expect(Opaque(bmin, bmax, default, Quaternion.Identity, new Vector3(0f, -5f, 0f), new Vector3(0f, -9f, 0f)),
                     "...and the same from the other side");
        check.Expect(!Opaque(bmin, bmax, default, Quaternion.Identity, default, new Vector3(0f, 9f, 0f)),
                     "a camera inside the door's box fades it");
        // ...and with the leaf hinged 90 degrees about z, so the rotation and its inverse both have to be right
        Quaternion yaw = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2f);
        check.Expect(Opaque(bmin, bmax, default, yaw, new Vector3(5f, 0f, 0f), new Vector3(9f, 0f, 0f)),
                     "a yawed door is opaque with camera and focus on its same face");
        check.Expect(!Opaque(bmin, bmax, default, yaw, new Vector3(5f, 0f, 0f), new Vector3(-9f, 0f, 0f)),
                     "a yawed door between camera and focus fades");
        // the gob's own position has to move the box with it
        var away = new Vector3(100f, 0f, 0f);
        check.Expect(!Opaque(bmin, bmax, away, Quaternion.Identity, away + new Vector3(0f, 5f, 0f), away - new Vector3(0f, 9f, 0f)),
                     "the test is relative to the gob's world position");

        // Everything above reads the gob through the typed views; a transposed row is a frozen alpha, not an
        // error, so the two rows this tick writes and reads are exercised against a synthetic gob.
        byte* gob = stackalloc byte[0x500];
        for (int i = 0; i < 0x500; i++) gob[i] = 0;
        var gv = new Gob((IntPtr)gob);
        gv.Rot = Quaternion.CreateFromAxisAngle(Vector3.UnitX, MathF.PI * 0.5f);
        // Read back as RAW floats, not through the view that wrote them: a quarter turn about X is
        // (w, x, y, z) = (h, h, 0, 0) and (x, y, z, w) = (h, 0, 0, h), so the component order shows here and
        // would cancel in a round trip through the view.
        float* raw = (float*)Unsafe.AsPointer(ref gv.Rot);
        float h = MathF.Sqrt(0.5f);
        check.Expect(MathF.Abs(raw[0] - h) < 1e-6f && MathF.Abs(raw[1] - h) < 1e-6f && raw[2] == 0f && raw[3] == 0f,
                     "Gob.Rot holds the orientation as the engine's (w, x, y, z), not System.Numerics' order");
        gv.FadeAlpha = Clamp(2f, 0.25f);
        check.Expect(gv.FadeAlpha == 1f,
                     "the integrator's output lands in Gob's fade alpha, the field the draw folds and HitCheck reads");

        TickSelfCheck(check);

        log.Info(check.Ok ? "DoorFade.SelfCheck: passed"
                          : "DoorFade.SelfCheck: FAILED -- the Alloy path stands down so the engine keeps FadeDoors");
        return check.Ok;
    }

    /// <summary>End-to-end door fade and pick passthrough over a synthetic world scene. Oracle: hand-computed
    /// gob-local bounds (scaled 2x, yawed 90 deg), 0.3 s ramp to 0.25 floor, and <c>HitTest.Cast</c> reaching
    /// the object behind a faded door while a non-door, same-side door, hidden door and GUI scene stay opaque.</summary>
    private static void TickSelfCheck(Checker check)
    {
        DbId world = SceneDb.Scenes.Alloc();
        DbId gui = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[world.Index] = true;
        SceneDb.SceneIsWorld[gui.Index] = false;
        SceneDb.SceneObjects[world.Index]?.Clear();
        SceneDb.SceneObjects[gui.Index]?.Clear();

        var leafMesh = new MeshDef
        {
            Positions = new[]
            {
                new Vector3(-1f, -0.1f, 0f), new Vector3(1f, -0.1f, 0f),
                new Vector3(1f, 0.1f, 3f), new Vector3(-1f, 0.1f, 3f),
            },
            BMin = new Vector3(-1f, -0.1f, 0f),
            BMax = new Vector3(1f, 0.1f, 3f),
            Faces = Array.Empty<FaceDef>(),
        };
        var boxMesh = new MeshDef
        {
            Positions = new[] { new Vector3(-0.5f, -0.5f, -0.5f), new Vector3(0.5f, 0.5f, 0.5f) },
            BMin = new Vector3(-0.5f, -0.5f, -0.5f),
            BMax = new Vector3(0.5f, 0.5f, 0.5f),
            Faces = Array.Empty<FaceDef>(),
        };
        var doorModel = new ModelDef
        {
            Name = "cx_selfcheck_door",
            Classification = HitTest.ClassDoor,
            Nodes = new[] { new NodeDef { Name = "leaf", Kind = NodeKind.TriMesh, Mesh = leafMesh } },
            BMin = leafMesh.BMin,
            BMax = leafMesh.BMax,
        };
        var propModel = new ModelDef
        {
            Name = "cx_selfcheck_behind",
            Classification = 0,
            Nodes = new[] { new NodeDef { Name = "box", Kind = NodeKind.TriMesh, Mesh = boxMesh } },
            BMin = boxMesh.BMin,
            BMax = boxMesh.BMax,
        };

        DbId door = default, behind = default, sideDoor = default, hiddenDoor = default, guiDoor = default;
        DbId staticTile = default, staticProp = default;
        DbId vtCeilDoor = default, vtFloorDoor = default, vtPlaceable = default;
        float savedMin = HitTest.MinDoorAlpha;
        try
        {
            HitTest.MinDoorAlpha = 0.25f;
            Quaternion yaw90 = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI * 0.5f);
            door = MakeObj(world, doorModel, new Vector3(10f, 0f, 0f), yaw90, 2f, visible: true);
            behind = MakeObj(world, propModel, new Vector3(12f, 0f, 1.5f), Quaternion.Identity, 1f, visible: true);
            sideDoor = MakeObj(world, doorModel, new Vector3(20f, 0f, 0f), yaw90, 1f, visible: true);
            hiddenDoor = MakeObj(world, doorModel, new Vector3(10f, 0f, 0f), yaw90, 1f, visible: false);
            guiDoor = MakeObj(gui, doorModel, new Vector3(10f, 0f, 0f), yaw90, 1f, visible: true);
            staticTile = MakeObj(world, doorModel, new Vector3(10f, 0f, 0f), yaw90, 2f, visible: true,
                                 flags: ObjFlag.Tile | ObjFlag.Static, isStatic: true);
            staticProp = MakeObj(world, doorModel, new Vector3(10f, 0f, 0f), yaw90, 2f, visible: true,
                                 flags: ObjFlag.Static, isStatic: true);

            int dp = SceneDb.ObjPartFirst[door.Index];
            int bp = SceneDb.ObjPartFirst[behind.Index];
            int sp = SceneDb.ObjPartFirst[sideDoor.Index];
            int hp = SceneDb.ObjPartFirst[hiddenDoor.Index];
            int gp = SceneDb.ObjPartFirst[guiDoor.Index];
            int tp = SceneDb.ObjPartFirst[staticTile.Index];
            int pp = SceneDb.ObjPartFirst[staticProp.Index];

            bool okBounds = LocalBounds(door.Index, out Vector3 bmin, out Vector3 bmax, out Vector3 dpos, out Quaternion drot);
            check.Expect(okBounds
                         && (bmin - new Vector3(-2f, -0.2f, 0f)).Length() < 1e-4f
                         && (bmax - new Vector3(2f, 0.2f, 6f)).Length() < 1e-4f
                         && (dpos - new Vector3(10f, 0f, 0f)).Length() < 1e-4f,
                         "LocalBounds unrotates the yawed door and keeps its 2x scale in gob-local space");

            Vector3 camFront = new(4f, 0f, 3f), focus = new(14f, 0f, 0f);
            HitQuery pick = HitQuery.Pick(world, new Vector3(4f, 0f, 1.5f), new Vector3(14f, 0f, 1.5f));
            check.Expect(HitTest.Cast(pick, out HitResult r0) && r0.Obj == door,
                         "before fading, a pick ray from the camera hits the door in front of the player");

            Tick(world, camFront, focus, 0.1f, 0.25f);
            float mid = SceneDb.HitObjFadeAlpha[door.Index];
            check.Expect(MathF.Abs(mid - (1f - 0.1f / 0.3f)) < 1e-4f && SceneDb.PartFade[dp] == mid,
                         "one 0.1s tick steps both HitObjFadeAlpha and PartFade by 1/3 of the range");
            check.Expect(HitTest.Cast(pick, out HitResult rMid) && rMid.Obj == door,
                         "a door mid-fade above mindooralpha still takes the pick");

            Tick(world, camFront, focus, 0.3f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[door.Index] == 0.25f && SceneDb.PartFade[dp] == 0.25f,
                         "a door between camera and focus fades to mindooralpha in both pick and draw columns");
            check.Expect(HitTest.Cast(pick, out HitResult rFaded) && rFaded.Obj == behind,
                         "once faded to mindooralpha, the same pick passes through the door to the object behind it");
            check.Expect(SceneDb.HitObjFadeAlpha[behind.Index] == 1f && SceneDb.PartFade[bp] == 1f,
                         "non-door objects behind the door are not faded");
            check.Expect(SceneDb.HitObjFadeAlpha[sideDoor.Index] == 1f && SceneDb.PartFade[sp] == 1f,
                         "a door not between camera and focus stays opaque");
            check.Expect(SceneDb.HitObjFadeAlpha[hiddenDoor.Index] == 1f && SceneDb.PartFade[hp] == 1f,
                         "a hidden door is skipped");
            check.Expect(SceneDb.HitObjFadeAlpha[staticTile.Index] == 1f && SceneDb.PartFade[tp] == 1f,
                         "a static tile misclassified as ClassDoor is never faded");
            check.Expect(SceneDb.HitObjFadeAlpha[staticProp.Index] == 1f && SceneDb.PartFade[pp] == 1f,
                         "a static placeable misclassified as ClassDoor is never faded");

            Tick(gui, camFront, focus, 0.3f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[guiDoor.Index] == 1f && SceneDb.PartFade[gp] == 1f,
                         "non-world scenes do not fade doors");

            long objMark = SceneDb.Objects.MarkAt(door.Index);
            long partMark = SceneDb.Parts.MarkAt(dp);
            Tick(world, camFront, focus, 0.1f, 0.25f);
            check.Expect(SceneDb.Objects.MarkAt(door.Index) == objMark && SceneDb.Parts.MarkAt(dp) == partMark,
                         "a settled faded door emits no dirty marks");

            // A part rebuild resets PartFade to 1 while HitObjFadeAlpha stays at the floor; the next tick heals it.
            SceneDb.PartFade[dp] = 1f;
            Tick(world, camFront, focus, 0.05f, 0.25f);
            check.Expect(SceneDb.PartFade[dp] == 0.25f,
                         "a part reset to opaque mid-fade is brought back in sync on the next tick");

            Vector3 camSameSide = new(16f, 0f, 3f);
            Tick(world, camSameSide, focus, 0.3f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[door.Index] == 1f && SceneDb.PartFade[dp] == 1f,
                         "once camera and focus share a side, the door fades back to opaque in both columns");
            check.Expect(HitTest.Cast(pick, out HitResult rBack) && rBack.Obj == door,
                         "a door driven back to opaque takes the pick again");

            long objMark2 = SceneDb.Objects.MarkAt(door.Index);
            long partMark2 = SceneDb.Parts.MarkAt(dp);
            Tick(world, camSameSide, focus, 0.1f, 0.25f);
            check.Expect(SceneDb.Objects.MarkAt(door.Index) == objMark2 && SceneDb.Parts.MarkAt(dp) == partMark2,
                         "a settled opaque door emits no dirty marks");

            // Visual-transformed doors (ceiling hatch pitched 90 deg and lifted to Z=3.5; floor trapdoor pitched 90 deg
            // at Z=0.1) and a VT usable placeable: Scene::FadeDoors uses raw Gob+0xa8/Gob+0xb4 while HitTest casts
            // against the visual-transformed PartWorld.
            Quaternion pitch90 = Quaternion.CreateFromAxisAngle(Vector3.UnitX, MathF.PI * 0.5f);
            Quaternion vtRot = yaw90 * pitch90;
            vtCeilDoor = MakeObj(world, doorModel, new Vector3(10f, 10f, 0f), yaw90, 1f, visible: true,
                                 worldPos: new Vector3(10f, 10f, 3.5f), worldRot: vtRot);
            vtFloorDoor = MakeObj(world, doorModel, new Vector3(10f, -10f, 0f), yaw90, 1f, visible: true,
                                  worldPos: new Vector3(10f, -10f, 0.1f), worldRot: vtRot);
            vtPlaceable = MakeObj(world, propModel, new Vector3(10f, 20f, 0f), yaw90, 1f, visible: true,
                                  worldPos: new Vector3(10f, 20f, 3.5f), worldRot: vtRot, worldScale: 1.5f);

            int vcp = SceneDb.ObjPartFirst[vtCeilDoor.Index];
            int vfp = SceneDb.ObjPartFirst[vtFloorDoor.Index];
            bool okVtBounds = LocalBounds(vtCeilDoor.Index, out Vector3 vtMin, out Vector3 vtMax,
                                          out Vector3 vtPos, out Quaternion vtOutRot);
            check.Expect(okVtBounds
                         && (vtMin - new Vector3(-1f, -0.1f, 0f)).Length() < 1e-4f
                         && (vtMax - new Vector3(1f, 0.1f, 3f)).Length() < 1e-4f
                         && (vtPos - new Vector3(10f, 10f, 0f)).Length() < 1e-4f
                         && MathF.Abs(Quaternion.Dot(vtOutRot, yaw90)) > 0.9999f,
                         "LocalBounds recovers unrotated gob-local bounds and raw ObjPos/ObjRot for a visual-transformed door");

            // Basement ceiling hatch: player on floor below, camera above ceiling plane on same side of raw node.
            Vector3 basementFocus = new(14f, 10f, 0f), basementCam = new(16f, 10f, 4.5f);
            Tick(world, basementCam, basementFocus, 0.5f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[vtCeilDoor.Index] == 1f && SceneDb.PartFade[vcp] == 1f,
                         "a horizontal ceiling-hatch VT door stays opaque when camera and focus share the raw node side");
            HitQuery pickCeil = HitQuery.Pick(world, new Vector3(12f, 10f, 1.5f), new Vector3(11.5f, 10f, 5f));
            check.Expect(HitTest.Cast(pickCeil, out HitResult rCeil) && rCeil.Obj == vtCeilDoor,
                         "a pick ray aimed up at the visual-transformed ceiling hatch hits it");

            // Opposite side of the raw node still fades like vanilla Scene::FadeDoors, and rotating back recovers it.
            Tick(world, new Vector3(4f, 10f, 3f), basementFocus, 0.5f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[vtCeilDoor.Index] == 0.25f && SceneDb.PartFade[vcp] == 0.25f,
                         "a VT door fades when camera and focus sit on opposite sides of its raw node");
            Tick(world, basementCam, basementFocus, 0.5f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[vtCeilDoor.Index] == 1f && SceneDb.PartFade[vcp] == 1f,
                         "rotating the camera back to the player side restores the VT door to opaque");

            // Upstairs floor hatch: player standing beside it on the ground, camera looking down from above.
            Vector3 floorFocus = new(14f, -10f, 0f), floorCam = new(16f, -10f, 4f);
            Tick(world, floorCam, floorFocus, 0.5f, 0.25f);
            check.Expect(SceneDb.HitObjFadeAlpha[vtFloorDoor.Index] == 1f && SceneDb.PartFade[vfp] == 1f,
                         "a horizontal floor-hatch VT door stays opaque from above when camera and focus share the raw node side");
            HitQuery pickFloor = HitQuery.Pick(world, new Vector3(11.5f, -10f, 3f), new Vector3(11.5f, -10f, -1f));
            check.Expect(HitTest.Cast(pickFloor, out HitResult rFloor) && rFloor.Obj == vtFloorDoor,
                         "a pick ray aimed down at the visual-transformed floor hatch hits it");

            // Usable VT placeable: hit at its visual-transformed pose, missed at its untransformed node.
            HitQuery pickPlc = HitQuery.Pick(world, new Vector3(10f, 20f, 6f), new Vector3(10f, 20f, 2f));
            HitQuery missNode = HitQuery.Pick(world, new Vector3(10f, 20f, 1.5f), new Vector3(10f, 20f, -1f));
            check.Expect(HitTest.Cast(pickPlc, out HitResult rPlc) && rPlc.Obj == vtPlaceable
                         && (!HitTest.Cast(missNode, out HitResult rMiss) || rMiss.Obj != vtPlaceable),
                         "a visual-transformed placeable picks at its transformed mesh pose and not at its raw node");
        }
        finally
        {
            HitTest.MinDoorAlpha = savedMin;
            FreeObj(door); FreeObj(behind); FreeObj(sideDoor); FreeObj(hiddenDoor); FreeObj(guiDoor);
            FreeObj(staticTile); FreeObj(staticProp);
            FreeObj(vtCeilDoor); FreeObj(vtFloorDoor); FreeObj(vtPlaceable);
            SceneDb.SceneObjects[world.Index]?.Clear();
            SceneDb.SceneObjects[gui.Index]?.Clear();
            SceneDb.Scenes.Free(world);
            SceneDb.Scenes.Free(gui);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
            SceneDb.Scenes.TakeDirty();
        }
    }

    private static DbId MakeObj(DbId scene, ModelDef model, Vector3 pos, Quaternion rot, float scale, bool visible,
                                ObjFlag flags = ObjFlag.None, bool isStatic = false,
                                Vector3? worldPos = null, Quaternion? worldRot = null, float? worldScale = null)
    {
        DbId o = SceneDb.Objects.Alloc();
        int i = o.Index;
        DbFeed.InitObject(i);
        SceneDb.ObjKindOf[i] = ObjKind.Model;
        SceneDb.ObjModel[i] = model;
        SceneDb.ObjScene[i] = scene;
        SceneDb.ObjFlags[i] = flags;
        DbScene.Members(scene).Add(o);
        SceneDb.ObjPos[i] = pos;
        SceneDb.ObjRot[i] = rot;
        SceneDb.ObjScale[i] = scale;
        SceneDb.ObjWorld[i] = Matrix4x4.CreateScale(worldScale ?? scale)
                            * Matrix4x4.CreateFromQuaternion(worldRot ?? rot)
                            * Matrix4x4.CreateTranslation(worldPos ?? pos);
        SceneDb.ObjVisible[i] = visible;
        DbId p = SceneDb.Parts.Alloc();
        int pi = p.Index;
        DbFeed.InitPart(pi);
        SceneDb.ObjPartFirst[i] = pi;
        SceneDb.ObjPartCount[i] = 1;
        SceneDb.PartObj[pi] = o;
        SceneDb.PartModel[pi] = model;
        SceneDb.PartNode[pi] = 0;
        SceneDb.PartParent[pi] = -1;
        SceneDb.PartPos[pi] = Vector3.Zero;
        SceneDb.PartRot[pi] = Quaternion.Identity;
        SceneDb.PartScale[pi] = 1f;
        SceneDb.PartWorld[pi] = SceneDb.ObjWorld[i];
        SceneDb.PartEnabled[pi] = true;
        SceneDb.PartMerged[pi] = false;
        SceneDb.PartMesh[pi] = -1;
        HitFeed.NoteObject(o, isStatic);
        HitBounds.Refresh(i);
        return o;
    }

    private static void FreeObj(DbId o)
    {
        if (!SceneDb.Objects.Valid(o)) return;
        HitGrid.Remove(o.Index);
        int first = SceneDb.ObjPartFirst[o.Index];
        for (int p = first; p < first + SceneDb.ObjPartCount[o.Index]; p++)
        {
            SceneDb.HitPartBMin[p] = new Vector3(1f);
            SceneDb.HitPartBMax[p] = new Vector3(-1f);
            SceneDb.Parts.Free(SceneDb.Parts.IdAt(p));
        }
        SceneDb.Objects.Free(o);
    }
}
