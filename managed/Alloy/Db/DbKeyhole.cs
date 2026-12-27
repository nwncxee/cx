using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;

namespace CX.Alloy.Db;

/// <summary><b>The keyhole, fed from the scene database.</b> The hole cut through a roof so the player stays
/// visible indoors: this is the writer of <see cref="SceneDb.PartDissolve"/>, which <c>AlloyRenderer.Route</c>
/// reads as <c>&lt; 1f</c>. The engine's own rule (<c>Camera::GetCanKeyholeDissolve</c>, reproduced in
/// <c>PartTable.KeyholeDissolvesBox</c>) and the same camera words, over the database's own world boxes.</summary>
internal static unsafe class DbKeyhole
{
    /// <summary>Write <see cref="SceneDb.PartDissolve"/> for every staged part of this pass. The camera words
    /// are read off the world camera's SHELL, where the engine's own <c>CAurBehaviorCameraFollow</c> puts them.
    /// TILE and STATIC parts only: the engine's rule tests <c>part+0x50 == 0</c> (a part with no gob), which is
    /// what <c>Scene::SpawnTile</c> makes, and a static placeable comes through that same call.</summary>
    internal static void Write(nint cameraShell, ReadOnlySpan<int> order, int n, ReadOnlySpan<int> slotPart, DbId camera)
    {
        Runtime(camera);
        byte on = 0;
        float cut = 0f;
        float p0 = 0f, p1 = 0f, p2 = 0f, p3 = 0f;
        if (cameraShell != 0)
        {
            var c = new Camera(cameraShell);
            on = c.KeyholeState;
            cut = c.KeyholeCut;
            System.Span<float> pl = c.KeyholePlane;
            p0 = pl[0]; p1 = pl[1]; p2 = pl[2]; p3 = pl[3];
        }
        Write(on, cut, p0, p1, p2, p3, order, n, slotPart, camera);
    }

    /// <summary>The column itself, over camera words already read. Split from the shell read so the
    /// self-check can exercise both arms -- the shell is engine memory and there is none off-device.</summary>
    private static void Write(byte on, float cut, float p0, float p1, float p2, float p3,
                             ReadOnlySpan<int> order, int n, ReadOnlySpan<int> slotPart, DbId camera)
    {
        // With the aperture shut the verdict is 1f for every part whatever the plane and the cut say, so the
        // words are zeroed out of the key: an indoor camera that shut the hole must not keep re-writing the
        // column because its stale plane drifts.
        if (on == 0) { _off++; cut = 0f; p0 = 0f; p1 = 0f; p2 = 0f; p3 = 0f; }
        else _armed++;
        // CX-188: O(changed), not O(14k ordered records) a frame. Every input of the loop below is in this key:
        //   - the camera's six keyhole words, and which camera they came off;
        //   - the static slot SET (AlloyRenderer.StaticDbSetGen: a Tile | Static seat/release/route change, ignoring
        //     mover churn) and the order's length;
        //   - the world boxes the verdict tests (AlloyRenderer.StaticBoxGen -- a static box that MOVED);
        //   - the LOD swaps (DbAnim.LodGen). Both alternates stay live across a swap, so it marks Dirty.Tree
        //     and nothing else: the ordered set can change identity with StaticDbSetGen and n both standing still.
        // The column is seeded to 1f and reset to 1f when a part record is freed (DbFeed.Records), so a part
        // this skip never reaches is opaque, which is what the walk would have written.
        if (_lastCam == camera.Value && _lastOn == on && _lastCut == cut
            && _lastP0 == p0 && _lastP1 == p1 && _lastP2 == p2 && _lastP3 == p3
            && _lastSet == AlloyRenderer.StaticDbSetGen && _lastBox == AlloyRenderer.StaticBoxGen
            && _lastLod == DbAnim.LodGen && _lastN == n)
        { _skipped++; return; }
        _lastCam = camera.Value; _lastOn = on; _lastCut = cut;
        _lastP0 = p0; _lastP1 = p1; _lastP2 = p2; _lastP3 = p3;
        _lastSet = AlloyRenderer.StaticDbSetGen; _lastBox = AlloyRenderer.StaticBoxGen;
        _lastLod = DbAnim.LodGen; _lastN = n;

        KeyholeCacheState st = _cache;
        bool topoChanged = st.TopoSet != AlloyRenderer.StaticDbSetGen
                        || st.TopoBox != AlloyRenderer.StaticBoxGen
                        || st.TopoLod != DbAnim.LodGen
                        || st.TopoN != n
                        || st.TopoOrder != At(order)
                        || st.TopoSlotPart != At(slotPart);

        if (topoChanged)
        {
            RebuildTopology(st, order, n, slotPart);
        }
        else if (n <= SmallSweepLimit && st.ObjCount == 0)
        {
            for (int k = 0; k < n; k++)
            {
                int part = slotPart[order[k]];
                if (part >= 0) SetPartDissolve(st, part, 1f);
            }
        }

        if (on != 0 && st.ObjCount > 0)
        {
            var plane = new Vector4(p0, p1, p2, p3);
            bool hasCorridor = TryCorridorBounds(camera, cut, out float cMinX, out float cMaxX,
                                                 out float cMinY, out float cMaxY, out float cMaxZ);
            for (int e = 0; e < st.ObjCount; e++)
            {
                int oi = st.ObjIdx[e];
                if (!SceneDb.Objects.LiveAt(oi) || (SceneDb.ObjFlags[oi] & (ObjFlag.Tile | ObjFlag.Static)) == 0)
                    continue;
                ref readonly Box b = ref st.ObjBox[e];
                if (hasCorridor && (b.Max.X < cMinX || b.Min.X > cMaxX
                                 || b.Max.Y < cMinY || b.Min.Y > cMaxY
                                 || !(b.Max.Z > cut) || b.Min.Z > cMaxZ))
                    continue;
                if (!PartTable.KeyholeDissolvesBox(in b, on, plane, cut)) continue;
                int c = st.ObjHead[e];
                if (c < 0) continue;
                if (st.CandNext[c] < 0)
                {
                    MarkDissolved(st, st.CandPart[c]);
                    continue;
                }
                for (; c >= 0; c = st.CandNext[c])
                {
                    int slot = st.CandSlot[c];
                    if (!PartTable.KeyholeDissolvesBox(in AlloyRenderer._oBox[slot], on, plane, cut)) continue;
                    MarkDissolved(st, st.CandPart[c]);
                }
            }
        }

        // Diff against the previous dissolved set: parts still dissolved stay at 0f without
        // bumping DissolveClock (avoiding 0->1->0 churn that overflows DissolveRingCap every walking frame);
        // only parts that left the corridor transition 0f->1f.
        for (int k = 0; k < st.DissolvedCount; k++)
        {
            int p = st.DissolvedParts[k];
            if ((uint)p < (uint)SceneDb.MaxParts)
            {
                int w = p >> 6;
                ulong bit = 1UL << (p & 63);
                st.PrevMask[w] &= ~bit;
                if ((st.CurrMask[w] & bit) != 0) continue;
                if (SceneDb.Parts.LiveAt(p))
                    SetPartDissolve(st, p, 1f);
            }
        }
        (st.DissolvedParts, st.NextDissolvedParts) = (st.NextDissolvedParts, st.DissolvedParts);
        (st.PrevMask, st.CurrMask) = (st.CurrMask, st.PrevMask);
        st.DissolvedCount = st.NextDissolvedCount;
        st.NextDissolvedCount = 0;
        _sweeps++;
    }

    /// <summary>Compute a conservative world AABB around the <c>(eye, target)</c> keyhole corridor extended by
    /// the camera FOV / fade margin and <paramref name="cut"/>; returns false when no valid chase camera is
    /// available (e.g., off-device self-check).</summary>
    private static bool TryCorridorBounds(DbId camera, float cut, out float minX, out float maxX,
                                          out float minY, out float maxY, out float maxZ)
    {
        minX = maxX = minY = maxY = maxZ = 0f;
        if (!SceneDb.Cameras.Valid(camera)) return false;
        DbId follow = SceneDb.CamFollow[camera.Index];
        if (!SceneDb.Objects.Valid(follow)) return false;
        Vector3 eye = DbCamera.PosOf(camera);
        Vector3 target = SceneDb.ObjPos[follow.Index];
        return RustHost.P18DbSceneKeyholeCorridor(eye, target, DbCamera.ViewAngleOf(camera), cut,
                                                  out minX, out maxX, out minY, out maxY, out maxZ);
    }

    private const int SmallSweepLimit = 16;

    private sealed class KeyholeCacheState
    {
        public const int FlipRingCap = 256;
        public const int FlipRingMask = FlipRingCap - 1;
        public int TopoSet = -1, TopoBox = -1, TopoLod = -1, TopoN = -1;
        public nint TopoOrder;
        public nint TopoSlotPart;
        public int ObjCount, CandCount, DissolvedCount, NextDissolvedCount, DissolveClock;
        public int[] ObjIdx = new int[256], ObjHead = new int[256];
        public Box[] ObjBox = new Box[256];
        public int[] CandSlot = new int[1024], CandPart = new int[1024], CandNext = new int[1024];
        public int[] DissolvedParts = new int[256], NextDissolvedParts = new int[256];
        public ulong[] PrevMask = new ulong[(SceneDb.MaxParts + 63) >> 6];
        public ulong[] CurrMask = new ulong[(SceneDb.MaxParts + 63) >> 6];
        public readonly int[] FlipRing = StageTable.Pinned<int>(FlipRingCap);
        public readonly int[] ObjMap = new int[SceneDb.MaxObjects];
    }

    private static readonly KeyholeCacheState _cache = new();

    /// <summary>Monotonic clock bumped whenever a part's <see cref="SceneDb.PartDissolve"/> <c>&lt; 1f</c> state flips.</summary>
    internal static int DissolveClock => _cache.DissolveClock;

    /// <summary>Ring capacity of recent dissolve state flips; overflow falls back to a full watch scan.</summary>
    internal const int DissolveRingCap = KeyholeCacheState.FlipRingCap;

    /// <summary>The parts whose <see cref="SceneDb.PartDissolve"/> flipped, each at its <see cref="DissolveClock"/> in the ring.</summary>
    internal static int* DissolveRing => StageTable.Place(_cache.FlipRing);

    private static void SetPartDissolve(KeyholeCacheState st, int part, float value)
    {
        float prev = SceneDb.PartDissolve[part];
        if (prev == value) return;
        SceneDb.PartDissolve[part] = value;
        if ((prev < 1f) != (value < 1f))
        {
            int seq = unchecked(++st.DissolveClock);
            st.FlipRing[seq & KeyholeCacheState.FlipRingMask] = part;
        }
    }

    /// <summary>Off-device only: the part dissolves by <paramref name="value"/>, as a frame of the camera's leaves it.</summary>
    internal static void DissolveForCheck(int part, float value) => SetPartDissolve(_cache, part, value);

    private static void MarkDissolved(KeyholeCacheState st, int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return;
        int w = part >> 6;
        ulong bit = 1UL << (part & 63);
        if ((st.CurrMask[w] & bit) == 0)
        {
            st.CurrMask[w] |= bit;
            if (st.NextDissolvedCount >= st.NextDissolvedParts.Length)
                Array.Resize(ref st.NextDissolvedParts, st.NextDissolvedParts.Length * 2);
            st.NextDissolvedParts[st.NextDissolvedCount++] = part;
            SetPartDissolve(st, part, 0f);
        }
        _cut++;
    }

    private static void RecordPrevDissolved(KeyholeCacheState st, int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return;
        int w = part >> 6;
        ulong bit = 1UL << (part & 63);
        if ((st.PrevMask[w] & bit) != 0) return;
        st.PrevMask[w] |= bit;
        if (st.DissolvedCount >= st.DissolvedParts.Length)
            Array.Resize(ref st.DissolvedParts, st.DissolvedParts.Length * 2);
        st.DissolvedParts[st.DissolvedCount++] = part;
    }

    /// <summary>Which column of parts it is, to tell one from another. The seat table's never moves.</summary>
    private static nint At(ReadOnlySpan<int> list) => (nint)System.Runtime.CompilerServices.Unsafe.AsPointer(ref System.Runtime.InteropServices.MemoryMarshal.GetReference(list));

    private static void RebuildTopology(KeyholeCacheState st, ReadOnlySpan<int> order, int n, ReadOnlySpan<int> slotPart)
    {
        for (int e = 0; e < st.ObjCount; e++) st.ObjMap[st.ObjIdx[e]] = 0;
        st.ObjCount = 0;
        st.CandCount = 0;

        for (int k = 0; k < n; k++)
        {
            int i = order[k];
            int part = slotPart[i];
            if (part < 0) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj) || (SceneDb.ObjFlags[obj.Index] & (ObjFlag.Tile | ObjFlag.Static)) == 0)
            {
                SetPartDissolve(st, part, 1f);
                continue;
            }
            if (SceneDb.PartDissolve[part] != 1f)
                RecordPrevDissolved(st, part);
            int o = obj.Index;

            int e = st.ObjMap[o] - 1;
            if (e < 0)
            {
                if (st.ObjCount >= st.ObjIdx.Length)
                {
                    int cap = st.ObjIdx.Length * 2;
                    Array.Resize(ref st.ObjIdx, cap);
                    Array.Resize(ref st.ObjHead, cap);
                    Array.Resize(ref st.ObjBox, cap);
                }
                e = st.ObjCount++;
                st.ObjMap[o] = e + 1;
                st.ObjIdx[e] = o;
                st.ObjHead[e] = -1;
                st.ObjBox[e] = AlloyRenderer._oBox[i];
            }
            else
            {
                ref Box dst = ref st.ObjBox[e];
                ref readonly Box src = ref AlloyRenderer._oBox[i];
                dst.Min = Vector3.Min(dst.Min, src.Min);
                dst.Max = Vector3.Max(dst.Max, src.Max);
            }

            if (st.CandCount >= st.CandSlot.Length)
            {
                int cap = st.CandSlot.Length * 2;
                Array.Resize(ref st.CandSlot, cap);
                Array.Resize(ref st.CandPart, cap);
                Array.Resize(ref st.CandNext, cap);
            }
            int c = st.CandCount++;
            st.CandSlot[c] = i;
            st.CandPart[c] = part;
            st.CandNext[c] = st.ObjHead[e];
            st.ObjHead[e] = c;
        }

        st.TopoSet = AlloyRenderer.StaticDbSetGen;
        st.TopoBox = AlloyRenderer.StaticBoxGen;
        st.TopoLod = DbAnim.LodGen;
        st.TopoN = n;
        st.TopoOrder = At(order);
        st.TopoSlotPart = At(slotPart);
    }

    /// <inheritdoc cref="Write(byte, float, float, float, float, float, int[], int, int[], DbId)"/>
    private static uint _lastCam;
    private static byte _lastOn;
    private static float _lastCut, _lastP0, _lastP1, _lastP2, _lastP3;
    private static int _lastSet = -1, _lastBox = -1, _lastLod = -1, _lastN = -1;

    /// <summary>The camera's keyhole block as <c>Camera::RenderScene</c> @0x5a7920 writes it: state byte 0
    /// unless global shader params 8 and 9 are both on and the camera has a scene; target = the SCENE's anchor
    /// (<c>scene+0x190</c>), <c>cut = GetGlobalShaderParamf(0x17) + target.z</c>, plane = the camera's first
    /// view-volume plane with xyz NEGATED and <c>w = -w - (dist - near)</c> (<c>cam+0x4cc</c> is NEAR).</summary>
    internal static void WriteCameraState(nint cameraShell, DbId camId, DbId scene)
    {
        if (cameraShell == 0) return;
        var cam = new Camera(cameraShell);
        nint sc = SceneDb.Scenes.Valid(scene) ? SceneDb.SceneFacade[scene.Index] : 0;
        // The WORLD camera only: this slot runs for every camera the frame draws through, GUI panels
        // included, and a panel's camera has no roof to pierce.
        if (!SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index]) return;
        int p8 = AlloyLights.GlobalShaderParami(8), p9 = AlloyLights.GlobalShaderParami(9);
        bool on = p8 != 0 && p9 != 0 && sc != 0;
        if (!on) { cam.KeyholeState = 0; SayOnce(p8, p9, sc, default, 0f, 0f); return; }
        if (!SceneDb.Cameras.Valid(camId) || !SceneDb.Objects.Valid(SceneDb.CamFollow[camId.Index]) || Directed())
        { cam.KeyholeState = 0; _directed++; return; }
        // The target and the near plane come from the DATABASE, not off the shell. Measured: a CX camera
        // shell carries near = 0 and its scene carries skyPos = (0,0,0), because both are filled by engine
        // paths DB mode replaces -- so the engine's own expression would centre the hole on the origin at a
        // zero camera range. The database's answers are the same two quantities: the followed object is what
        // the chase camera is built over, and FrameInputs.CamNear is the near this frame was projected with.
        System.Numerics.Vector3 target = SceneDb.ObjPos[SceneDb.CamFollow[camId.Index].Index];
        // The rendered eye, for the same reason the aperture's terms take it: the shell's own position word is
        // not where the view was built (measured 17,46 from the PC at the PC's height, against an eye 14 units
        // above it), and a plane pushed back by the wrong distance cuts at the wrong depth.
        System.Numerics.Vector3 eye = DbCamera.PosOf(camId);
        float dist = (target - eye).Length();
        // The CAMERA RECORD's near, not FrameInputs': this slot runs per camera and FrameInputs carries
        // whichever view was last published, which measured 81,92 here against the record's 0,1 -- an 80-unit
        // shift of the aperture plane.
        float near = SceneDb.CamNear[camId.Index];
        cam.KeyholeState = 1;
        cam.KeyholeCut = AlloyLights.GlobalShaderParamf(0x17) + target.Z;
        // Plane 0 -- the NEAR plane -- from the DATABASE's own volume, not off the shell's +0x4e8 list, which
        // is empty in DB mode (measured 0x0 every pass) because the engine path that fills it is the one this
        // slot replaces. DbCamera.ViewVolume hands back exactly what Camera::GetViewVolume(int) would: the
        // engine's plane order (near, far, then the four sides) and the engine's inside-NEGATIVE sign, which
        // is what this expression was written against. GetViewVolume @0x5a3a60 is
        // `*(Vec4*)(items + i*16)`, so index 0 is the first 16 bytes the decompiled block reads.
        if (!SceneDb.CamVolumeSet[camId.Index])
        { cam.KeyholeState = 0; SayOnce(p8, p9, sc, target, dist, near, 0); return; }
        Plane pl = DbCamera.ViewVolume(camId, 0);
        System.Span<float> kh = cam.KeyholePlane;
        kh[0] = -pl.Normal.X; kh[1] = -pl.Normal.Y; kh[2] = -pl.Normal.Z;
        kh[3] = -pl.D - (dist - near);
        SayOnce(p8, p9, sc, target, dist, near, 1);
    }

    /// <summary>Is the camera someone else's than the player's -- photo mode, or the engine's cutscene flag
    /// (<c>CClientExoApp::InCutscene</c>, the int <c>SetCutsceneMode</c> @0x745580 stores)? A directed shot shows
    /// the scene whole: no roof is cut.</summary>
    private static bool Directed()
    {
        if (PhotoModeService.Active) return true;
        IntPtr app = CameraService.App();
        return app != IntPtr.Zero && new CClientExoApp(app).Internal.CutsceneMode != 0;
    }

    private static long _directed;

    private static bool _said;
    private static int _calls;
    /// <summary>Calls before the state is reported. The first call of a session is at the main menu, before
    /// the engine has set either global shader param, so a one-shot there says "0 0" about nothing -- the
    /// same trap the frame diff's pass counter exists for.</summary>
    private const int SayAt = 600;

    private static void SayOnce(int p8, int p9, nint sc, System.Numerics.Vector3 target, float dist, float near, nint vv = 0)
    {
        if (_said || ++_calls < SayAt) return;
        _said = true;
        AlloyRenderer._log?.Info($"AlloyRenderer: [db] keyhole state -- param8={p8} param9={p9} scene=0x{sc:x} "
                                + $"target=({target.X:F2},{target.Y:F2},{target.Z:F2}) dist={dist:F2} near={near:F2} "
                                + $"viewVolume=0x{vv:x}");
    }

    /// <summary>The keyhole's SHAPE, the shader's half of it: the CPU verdict is only an enable bit, and
    /// <c>CxKeyhole</c> cuts the aperture from <c>uPlayer</c>, <c>uKeyholeCam</c> (the player-to-camera
    /// distance and the camera pitch) and <c>uKeyholeDia</c>. Those live in the engine's
    /// <c>ShaderExposedRuntimeData</c> block, which no engine path fills, so Alloy fills it like any uniform.</summary>
    private static void Runtime(DbId camera)
    {
        if (AlloyRenderer.Rt.Ptr == 0 || !SceneDb.Cameras.Valid(camera)) return;
        ShaderExposedRuntimeData rt = AlloyRenderer.Rt;
        int ci = camera.Index;
        // CamFOLLOW, not CamObj: CamObj is the CAurObject the camera itself IS ((CAurObject*)(camera + 8)),
        // so its position is the EYE and the aperture would be centred on the camera, cutting nothing.
        DbId obj = SceneDb.CamFollow[ci];
        // The RENDERED eye: the camera sub-object's position, where BuildView puts the view matrix. The raw
        // CamPos column is where NewCAurCamera left it -- the game's writes land in the sub-object instead.
        System.Numerics.Vector3 eye = DbCamera.PosOf(camera);
        // The followed object IS the player for the world camera: the chase behaviour is constructed over it
        // (CameraSlots.SetFollow), which is the same object vanilla's keyhole centres on.
        System.Numerics.Vector3 player = SceneDb.Objects.Valid(obj) ? SceneDb.ObjPos[obj.Index] : eye;
        rt.PlayerPos = player;
        rt.CamPos = eye;
        rt.CamFocus = player;
        rt.CamDist = (eye - player).Length();
        rt.CamPitch = PitchOf(eye, player);
        _rtWrites++;
    }

    /// <summary>The camera's pitch in degrees for an eye at <paramref name="eye"/> looking at <paramref name="player"/>, as the
    /// engine's <c>cameraPitch</c> counts it: 0 looks straight down, 90 is level.</summary>
    internal static float PitchOf(Vector3 eye, Vector3 player)
        => RustHost.P18DbSceneKeyholePitchDeg(eye, player);

    /// <summary>The pitch's convention. Oracle: the engine's <c>cameraPitch</c>, which the renderer takes from the camera
    /// orientation's pitch, and the stock <c>inc_postpr_dof</c>, which pushes its focus out most at 90: 0 is straight down.</summary>
    private static void PitchSelfCheck(Checker check)
    {
        check.Expect(MathF.Abs(PitchOf(new Vector3(0f, 0f, 5f), Vector3.Zero)) < 0.01f, "pitch: a camera straight above the player reads 0");
        check.Expect(MathF.Abs(PitchOf(new Vector3(5f, 0f, 0f), Vector3.Zero) - 90f) < 0.01f, "pitch: a level camera reads 90");
        check.Expect(MathF.Abs(PitchOf(new Vector3(0f, -3f, 3f), Vector3.Zero) - 45f) < 0.01f, "pitch: a camera 45 degrees up reads 45");
    }

    private static long _armed, _off, _cut, _rtWrites, _skipped, _sweeps;

    internal static string Stats() => $"dbkeyhole: {_armed} passes armed / {_off} with the aperture shut ({_directed} for a directed or unfollowing camera), {_cut} part dissolves, {_rtWrites} runtime fills, {_sweeps} column sweep(s) / {_skipped} pass(es) skipped (nothing the verdict reads moved)";

    /// <summary>Off-device: the SKIP, the only thing here that can be wrong without looking wrong -- a stale
    /// dissolve column is a roof that stays open (or shut) after the camera moved. Both arms, both directions:
    /// the skip must skip when nothing it reads moved, and must NOT skip when the slot set, a world box, a LOD
    /// swap or any camera word did.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbKeyhole.SelfCheck");
        PitchSelfCheck(check);
        // Save and restore the live key: this runs inside a session whose next pass must not inherit it.
        var was = (_lastCam, _lastOn, _lastCut, _lastP0, _lastP1, _lastP2, _lastP3,
                   _lastSet, _lastBox, _lastLod, _lastN);

        DbId obj = SceneDb.Objects.Alloc();
        if (obj.IsNull) { log.Info("DbKeyhole.SelfCheck: FAILED -- no object slot"); return false; }
        if (!SceneDb.Parts.AllocRange(1, out int part))
        { SceneDb.Objects.Free(obj); log.Info("DbKeyhole.SelfCheck: FAILED -- no part slot"); return false; }
        SceneDb.PartObj[part] = obj;
        // NOT a tile or a static: Dissolves refuses such a part before it reaches PartTable.KeyholeDissolvesBox, which
        // is engine code there is none of off-device. That refusal is what makes the armed arm checkable.
        SceneDb.ObjFlags[obj.Index] &= ~(ObjFlag.Tile | ObjFlag.Static);
        var order = new[] { 0 };
        var slotPart = new[] { part };

        // ---- the aperture SHUT ----
        SceneDb.PartDissolve[part] = 0f;
        _lastSet = -1; _lastBox = -1; _lastLod = -1; _lastN = -1; _lastCam = 0;
        Write(0, 0f, 0f, 0f, 0f, 0f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f, "a shut aperture writes every ordered part opaque");

        // Nothing the verdict reads has moved, so the second pass must not touch the column at all.
        SceneDb.PartDissolve[part] = 0.25f;
        Write(0, 0f, 0f, 0f, 0f, 0f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 0.25f,
                     "a pass with nothing changed re-wrote the dissolve column -- the skip is not skipping");
        // ...and a camera word moving while the hole is SHUT must still not re-write it: the verdict does not
        // read the plane or the cut in that arm, and a stale plane drifts every frame.
        Write(0, 7f, 1f, 2f, 3f, 4f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 0.25f,
                     "a shut aperture's drifting plane re-wrote the column -- the words are not zeroed out of the key");

        // ---- each edge in the key breaks the skip ----
        AlloyRenderer.StaticDbSetGen++;
        Write(0, 0f, 0f, 0f, 0f, 0f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f, "a static slot-set edge did not re-write the column");
        SceneDb.PartDissolve[part] = 0.25f;
        AlloyRenderer.StaticBoxGen++;
        Write(0, 0f, 0f, 0f, 0f, 0f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f, "a world-box change did not re-write the column");
        SceneDb.PartDissolve[part] = 0.25f;
        DbAnim.LodGen++;
        Write(0, 0f, 0f, 0f, 0f, 0f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f,
                     "a LOD swap did not re-write the column -- a swap changes which seated slot the order "
                   + "carries and moves neither StaticDbSetGen nor the order's length");

        // ---- the aperture ARMED ----
        SceneDb.PartDissolve[part] = 0.25f;
        Write(1, 3f, 0f, 0f, 1f, -2f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f,
                     "arming the aperture did not re-write the column (the ON byte is not in the key)");
        SceneDb.PartDissolve[part] = 0.25f;
        Write(1, 3f, 0f, 0f, 1f, -2f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 0.25f, "an armed pass with the same camera words re-walked");
        Write(1, 4f, 0f, 0f, 1f, -2f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f, "the keyhole CUT is not in the key -- the hole would "
                                                     + "cut at the previous frame's depth");
        SceneDb.PartDissolve[part] = 0.25f;
        Write(1, 4f, 0f, 0f, 1f, -2.5f, order, 1, slotPart, default);
        check.Expect(SceneDb.PartDissolve[part] == 1f, "the keyhole PLANE is not in the key -- the hole would "
                                                     + "stay where the camera last was");

        CorridorCullSelfCheck(check);

        SceneDb.Parts.FreeRange(part);
        SceneDb.Objects.Free(obj);
        SceneDb.Parts.TakeDirty(); SceneDb.Objects.TakeDirty();
        (_lastCam, _lastOn, _lastCut, _lastP0, _lastP1, _lastP2, _lastP3,
         _lastSet, _lastBox, _lastLod, _lastN) = was;
        _cache.TopoSet = -1; _cache.TopoBox = -1; _cache.TopoLod = -1; _cache.TopoN = -1;
        _cache.TopoOrder = 0; _cache.TopoSlotPart = 0;
        for (int k = 0; k < _cache.DissolvedCount; k++)
        {
            int p = _cache.DissolvedParts[k];
            if ((uint)p < (uint)SceneDb.MaxParts)
                _cache.PrevMask[p >> 6] &= ~(1UL << (p & 63));
        }
        _cache.DissolvedCount = 0; _cache.NextDissolvedCount = 0; _cache.CandCount = 0;
        for (int e = 0; e < _cache.ObjCount; e++) _cache.ObjMap[_cache.ObjIdx[e]] = 0;
        _cache.ObjCount = 0;
        log.Info(check.Ok ? "DbKeyhole.SelfCheck: passed"
                          : "DbKeyhole.SelfCheck: FAILED -- the dissolve column's skip would hide a real change");
        return check.Ok;
    }

    private static void CorridorCullSelfCheck(Checker check)
    {
        DbId targetObj = SceneDb.Objects.Alloc();
        DbId nearTile = SceneDb.Objects.Alloc();
        DbId farTile = SceneDb.Objects.Alloc();
        DbId cam = SceneDb.Cameras.Alloc();
        int nearPart = -1, farPart = -1;
        bool hasParts = !targetObj.IsNull && !nearTile.IsNull && !farTile.IsNull && !cam.IsNull
                     && SceneDb.Parts.AllocRange(1, out nearPart) && SceneDb.Parts.AllocRange(1, out farPart);
        check.Expect(hasParts, "corridor cull fixture allocates camera and tile slots");
        Box b0 = AlloyRenderer._oBox[0], b1 = AlloyRenderer._oBox[1];
        try
        {
            if (!hasParts) return;
            SceneDb.ObjPos[targetObj.Index] = Vector3.Zero;
            SceneDb.ObjFlags[nearTile.Index] = ObjFlag.Tile;
            SceneDb.ObjFlags[farTile.Index] = ObjFlag.Tile;
            SceneDb.PartObj[nearPart] = nearTile;
            SceneDb.PartObj[farPart] = farTile;
            SceneDb.CamObj[cam.Index] = default;
            SceneDb.CamFacade[cam.Index] = 0;
            SceneDb.CamPos[cam.Index] = new Vector3(0f, -10f, 10f);
            SceneDb.CamViewAngle[cam.Index] = 45f;
            SceneDb.CamFollow[cam.Index] = targetObj;

            AlloyRenderer._oBox[0] = new Box { Min = new Vector3(-2f, -5f, 3f), Max = new Vector3(2f, -1f, 5f) };
            AlloyRenderer._oBox[1] = new Box { Min = new Vector3(-100f, -100f, 3f), Max = new Vector3(-90f, -90f, 5f) };
            int[] cOrder = { 0, 1 };
            int[] cSlotPart = { nearPart, farPart };
            _lastSet = -1; _cache.TopoSet = -1;
            const float invSqrt2 = 0.70710678f;
            int clockBefore = DissolveClock;
            Write(1, 1.5f, 0f, invSqrt2, -invSqrt2, 0f, cOrder, 2, cSlotPart, cam);
            check.Expect(SceneDb.PartDissolve[nearPart] == 0f,
                         "a tile inside the (eye, target) keyhole corridor dissolves");
            check.Expect(SceneDb.PartDissolve[farPart] == 1f,
                         "a tile far outside the keyhole corridor is culled even when in front of the infinite plane");
            check.Expect(DissolveClock - clockBefore == 1,
                         "initial dissolve bumps DissolveClock once for the single dissolved tile");

            // Walking camera shift keeping nearPart dissolved must NOT bounce 0->1->0 or bump DissolveClock.
            int clockSteady = DissolveClock;
            Write(1, 1.55f, 0f, invSqrt2, -invSqrt2, -0.05f, cOrder, 2, cSlotPart, cam);
            check.Expect(SceneDb.PartDissolve[nearPart] == 0f && DissolveClock == clockSteady,
                         "a camera move that keeps a tile dissolved produces zero DissolveClock flips");

            // Topology rebuild while still dissolved must also preserve 0f with zero DissolveClock flips.
            AlloyRenderer.StaticDbSetGen++;
            Write(1, 1.6f, 0f, invSqrt2, -invSqrt2, -0.05f, cOrder, 2, cSlotPart, cam);
            check.Expect(SceneDb.PartDissolve[nearPart] == 0f && DissolveClock == clockSteady,
                         "a topology rebuild that keeps a tile dissolved produces zero DissolveClock flips");

            // Shutting the aperture restores nearPart to 1f with exactly one DissolveClock flip.
            Write(0, 0f, 0f, 0f, 0f, 0f, cOrder, 2, cSlotPart, cam);
            check.Expect(SceneDb.PartDissolve[nearPart] == 1f && DissolveClock - clockSteady == 1,
                         "shutting the aperture restores previously dissolved tile with one DissolveClock flip");
        }
        finally
        {
            AlloyRenderer._oBox[0] = b0;
            AlloyRenderer._oBox[1] = b1;
            if (nearPart >= 0) SceneDb.Parts.FreeRange(nearPart);
            if (farPart >= 0) SceneDb.Parts.FreeRange(farPart);
            if (!cam.IsNull) SceneDb.Cameras.Free(cam);
            if (!farTile.IsNull) SceneDb.Objects.Free(farTile);
            if (!nearTile.IsNull) SceneDb.Objects.Free(nearTile);
            if (!targetObj.IsNull) SceneDb.Objects.Free(targetObj);
        }
    }
}
