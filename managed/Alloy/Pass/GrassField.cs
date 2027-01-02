using System.Collections.Generic;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// Grass, as a REPLACEMENT class: the engine's <c>Scene::DoBinBucket</c> is left exactly as it is
/// and simply not called on the passes Alloy draws. GPU-driven -- the CPU culls whole patches, a compute
/// scatter regenerates each visible patch's blades from its faces' seeds -- off the ENGINE's own face data and
/// blade counts, and nothing it draws is ever semi-transparent AND depth-writing at once, as vanilla's is.
/// </summary>
internal static unsafe partial class GrassField
{
    /// <summary>Patches (one per visible bin x grass material) the cache holds, and the open-addressed slot
    /// table that interns them by <c>CAurTriangleList*</c> (power of two, ~2x for a 0.5 load factor).</summary>
    private const int MaxPatches = 32768;
    /// <summary>Grass FACES resident on the GPU, not blades -- the scatter regenerates every blade from
    /// its face's seed each frame, so the resident cost no longer grows with the density dial or the draw
    /// distance. 48 bytes a face (12MB at the cap); a 32x32 outdoor area is well under 100k faces.</summary>
    private const int MaxFaces = 262_144;
    /// <summary>Floats per resident face: <c>vec4 (a, first blade)</c>, <c>vec4 (b, seed)</c>, <c>vec4 (c, blades)</c>,
    /// the integers as their float bit patterns.</summary>
    /// <summary>Records one patch may carry, tufts of blades and cards alike. A patch over it has every face's count scaled down
    /// (and the period line says so); under it, a big patch is split across up to <see cref="MaxSplit"/> workgroups.</summary>
    internal const int MaxPatchBlades = 1 << 18;
    /// <summary>Workgroups one patch may be split across, and the blades each is sized for.</summary>
    private const int MaxSplit = 64, SplitBlades = 2048;
    /// <summary>Records the scatter may append per frame: 96MB of stream. Each draw takes a region sized on the
    /// CPU to what the ladder and the snow leave of it (<see cref="Regions"/>); a view that asks for more pulls the
    /// full-density radius in until it fits, and the period line says when it did.</summary>
    private const int RecordCap = 1 << 21;
    /// <summary>Card materials drawn per frame, one indirect draw each (a card draws with its atlas bound).
    /// The tileset's own plus a server's overrides: a handful in practice.</summary>
    private const int Slots = 32;
    /// <summary>Indirect commands: procedural blades near (0) and far (1), then one per card slot.</summary>
    private const int Cmds = 2 + Slots;
    /// <summary>Procedural blade strip pairs: 2 near (5 vertices), 1 far (a single triangle).</summary>
    private const int NearSegments = 2, FarSegments = 1;
    /// <summary>Words the frame keeps of a tuft beside its record (<c>CX_TUFT_RECV</c>, <c>cx_grasstuft.glsl</c>).</summary>
    internal const int TuftWords = 8;
    /// <summary>Floats per drawn record: the card stage's two instance vec4s plus the ground's normal.</summary>
    private const int InstFloats = 12;
    /// <summary>vec4s per material in the shared table (<c>cx_gbladebuf.glsl</c>'s <c>CX_GRASS_MATV</c>).</summary>
    private const int MatVec4 = 16;
    /// <summary>Patches baked per frame. Walking into a fresh area makes every visible bin new at once, and
    /// baking them all on one frame is a visible hitch; spread over a few frames it is not. The unbaked
    /// remainder is simply not drawn yet, which for one or two frames reads as grass fading in.</summary>
    private const int BakePerFrame = 48;
    /// <summary>Faces the bake names once per session, with every term that decides a blade count. The two
    /// scene paths share this function, so the lines are comparable between modes line for line.</summary>
    private const int DumpFaces = 6;
    private static int _dumped;
    /// <summary>One face's blade count: the tileset's authored number scaled by the density dial, truncated,
    /// and capped. The one definition, so the SelfCheck can call it rather than restate the arithmetic.
    /// </summary>
    private static int BladesForFace(int authored, float per)
        => RustHost.P18EnvGrassBladesForFace(authored, per);
    /// <summary><see cref="SceneDb.HitObjClass"/>'s "effect" value: spell VFX and target reticles, which are
    /// drawn over the grass rather than standing in it.</summary>
    private const byte ModelClassEffect = 1;
    /// <summary>Vertices in the blade template: two quads crossed at 90 degrees, six vertices each. Vanilla
    /// draws ONE flat card per blade, which reads as a paper cutout from the side; a cross costs one extra
    /// quad per blade and is the cheapest thing that makes grass look like grass from any angle.</summary>
    private const int TemplateVerts = 12;
    /// <summary>Grass material slots the pass resolves textures for. The engine's own <c>g_GrassInfo</c> list
    /// is short -- the tileset default is slot 3 and area/server overrides fill the rest -- and the list's
    /// real count still gates every read; this only bounds the per-frame resolve loop.</summary>
    private const int MaxGrassMaterials = 128;

    /// <summary>The blade template's six corners as (side, z, u): side is -1 or +1 across the quad's own
    /// axis, z is 0 at the root and 1 at the tip, and v equals z.</summary>
    private static readonly float[] Corner =
    {
        -1f, 0f, 0f,   1f, 0f, 1f,   1f, 1f, 1f,
        -1f, 0f, 0f,   1f, 1f, 1f,  -1f, 1f, 0f,
    };

    private static ExtenderLog? _log;
    private static ReloadGrassFn _origReload;
    private static AurTextureGetFn _aurGet;
    /// <summary><c>binbucket</c> (the BSP walk's active bins) and <c>g_GrassInfo</c> (the material records)
    /// are both bare list heads at global addresses.</summary>
    private static EngineList _binBucket, _grassInfo;
    private static byte* _grassEnabled;
    private static float* _farDist, _nearRadius;
    /// <summary>The RESOLUTION latch: a grass global, the texture loader or a hook that did not come up, so
    /// this client cannot run the Alloy pass at all. Separate from <see cref="Grass.Enabled"/> on purpose --
    /// <c>/grass enabled 1</c> must never re-enable a pass that could not arm.</summary>
    private static bool _off;
    private static readonly StandDown _down = new("GrassField");

    /// <summary>Baked patches, rebuilt from the scene database's grass faces at every world edge.</summary>
    private struct Patch
    {
        public Vector3 Min, Max;
        /// <summary><c>First</c>/<c>Count</c> are resident FACES; <c>Blades</c> the patch's blade total.</summary>
        public int Mat, First, Count, Blades, Seen;
    }

    private static readonly Patch[] _patches = new Patch[MaxPatches];
    private static int _patchCount, _faceCount;
    private static long _tuftsResident;
    private static int _prepGen = -1, _seen;
    /// <summary>CPU-side face stream. Allocated once, cold: the draw path never allocates.</summary>
    private static GrassFace[]? _faces;

    /// <summary>One visible patch as the scatter reads it: two uvec4 (<c>cx_grass_c.glsl</c>'s <c>uPatch</c>).</summary>
    [StructLayout(LayoutKind.Sequential, Size = 32)]
    private struct VisPatch
    {
        public int First, Count, Blades;
        /// <summary>The ladder's keep at the patch's nearest point.</summary>
        public float Keep;
        public int Mat;
    }

    /// <summary>The frame's visible patches.</summary>
    private static readonly VisPatch[] _visTable = new VisPatch[MaxPatches];
    private static readonly float[] _matTable = new float[MaxGrassMaterials * MatVec4 * 4];
    /// <summary>Draw slot -> the material drawn in it; <see cref="_slotCount"/> are live this frame.</summary>
    private static readonly int[] _slotMat = new int[Slots];
    private static readonly int[] _slotBase = new int[Slots];
    private static int _slotCount, _slotsOver, _fitted;

    private static int _drawnGen = -1, _frame;
    /// <summary>Set from the chat thread by a <see cref="Grass.Density"/> set; consumed by the render thread
    /// at the top of <see cref="Draw"/>. The tables it clears are the render thread's, so the flag is the
    /// handoff -- clearing them where the command runs would race a live bake.</summary>
    private static volatile bool _rebake;

    // period counters
    private static int _frames, _visible, _culled, _baked, _refused, _disabled;
    private static int _bladeNear, _bladeFar;
    private static long _reserved;
    /// <summary>Cap latches, cleared with the tables in <see cref="Forget"/> rather than per period: they
    /// describe the resident field, not the frame, and a cap that stops being reported reads as headroom
    /// that is not there.</summary>
    private static bool _capped, _patchCapped;
    private static int _thinned;

    /// <summary>Drop the resident faces and bake them again at the next pass.</summary>
    internal static void Rebake() => _rebake = true;

    // ---- install -----------------------------------------------------------------------------

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _binBucket = new EngineList(Native.Sym(SymbolMap.BinBucket));
        _grassInfo = new EngineList(Native.Sym(SymbolMap.GrassInfo));
        _grassEnabled = (byte*)Native.Sym(SymbolMap.GrassEnabled);
        // Not fatal: no gob list just means nothing displaces the grass (the pre-#127-followup look).
        _farDist = (float*)Native.Sym(SymbolMap.GrassFarDistance);
        _nearRadius = (float*)Native.Sym(SymbolMap.GrassNearRadius);
        _aurGet = EngineFn.AurTextureGet;
        if (_binBucket.IsNull || _grassInfo.IsNull || _grassEnabled == null || _farDist == null
            || _nearRadius == null || _aurGet == null || !AurTex.Ready)
        {
            _off = true;
            log.Info("GrassField: grass globals unresolved -- grass stays on the engine's own path");
            return;
        }

        _origReload = hooks.InstallReloadGrass(&OnReloadGrass);
        if (_origReload == null)
        {
            _off = true;
            log.Info("GrassField: the grass reload hook did not install -- no grass draws");
            return;
        }
        log.Info($"GrassField: armed -- Alloy instanced grass, {Describe()} (/grass tunes it)");
    }

    /// <summary>Every bin and triangle list the cache holds is freed inside here (area load, a grass option
    /// change, a server grass override), so every captured identity is void the moment it returns. Forgetting
    /// AFTER the original is what keeps a recycled allocation from serving the previous area's blades, and
    /// this is the only rebuild path: the area-reload slot's override calls straight back through this hook.</summary>
    [UnmanagedCallersOnly]
    private static void OnReloadGrass(IntPtr scene)
    {
        if (_origReload == null) return;
        _origReload(scene);
        Forget();
    }

    /// <summary>Device loss: forget the captured world with the device's objects, since a rebuilt device
    /// re-scatters anyway.</summary>
    internal static void ContextLost()
    {
        _down.Forget();
        Forget();
    }

    private sealed class ScatterState { public long Epoch; }
    private static readonly ScatterState _scatter = new();

    /// <summary>Per-frame candidate scratch for <see cref="Plan"/>'s soft horizon patch budget: indices and
    /// camera distances of frustum-visible patches before trimming the far tail, then the drawn ones as the
    /// region plan reads them. Allocated once.</summary>
    private sealed class PlanState
    {
        public readonly int[] Idx = new int[MaxPatches];
        public readonly float[] Dist = new float[MaxPatches];
        public readonly RustP18GrassPatchSpan[] Spans = new RustP18GrassPatchSpan[MaxPatches];
    }
    private static readonly PlanState _plan = new();

    /// <summary>Distance buckets spanning <c>[floorFar, farDist]</c> for the horizon patch budget.</summary>
    private const int HorizonBuckets = 32;
    /// <summary>Minimum far draw distance (m) the horizon patch budget may pull down to, keeping close and
    /// midground grass around the player intact.</summary>
    private const float HorizonMinFar = 35f;

    /// <summary>Snapshot of the non-matrix inputs that determine the Vulkan scatter output (<c>uOut</c> and <c>uCmd</c>).</summary>
    internal readonly record struct VkScatterKey(
        long Epoch, VkFrame Frame, bool BladesBuilt, int Style, int NearSegs, int FarSegs,
        float Density, float BladeDensity, float BladeLod, float Lod, float LodMin,
        float LodWidth, float LodHeight, float Clump, float FarDist, float SnowThin, Weather.GrassSnow Snow, Vector3 PushWindow);

    /// <summary>Current Vulkan scatter key for <paramref name="f"/> and <paramref name="bladesBuilt"/>.</summary>
    internal static VkScatterKey VkScatterState(in VkFrame f, bool bladesBuilt)
        => new(_scatter.Epoch, f, bladesBuilt, Grass.Style.V, NearSegments, FarSegments,
               Grass.Density.V, Grass.BladeDensity.V, Grass.BladeLod.V, _vkg.Plan.Lod, Grass.LodMin.V,
               Grass.LodWidth.V, Grass.LodHeight.V, Grass.Clump.V, _vkg.Plan.Far > 0f ? _vkg.Plan.Far : FarDist(),
               SnowThinNow(), Weather.GrassSnowNow(),
               new Vector3(_pushOriginX, _pushOriginY, _pushPerUnit / PushRes));

    /// <summary>Content hash of this frame's staged patch descriptors and material table for scatter reuse.</summary>
    internal static uint VkScatterDataHash(in VkFrame f)
    {
        uint h = 2166136261u;
        foreach (uint u in VkPatches(f.Patches)) h = (h ^ u) * 16777619u;
        foreach (uint u in MemoryMarshal.Cast<float, uint>(_matTable.AsSpan(0, f.Mats * MatVec4 * 4))) h = (h ^ u) * 16777619u;
        return h;
    }

    internal static void Forget()
    {
        ForgetDb();
        _scatter.Epoch++;
        _patchCount = 0;
        _faceCount = 0; _tuftsResident = 0;
        _vkg.FacesSent = 0;
        Array.Fill(_cls, default);
        _drawnGen = -1;
        _capped = false;
        _patchCapped = false;
        _refused = 0;
    }

    // ---- the pass ----------------------------------------------------------------------------

    /// <summary>Once per PassGen: bake, upload, push map. The seen count is kept for a second caller.</summary>
    private static int Prepare(Matrix4x4* vp)
    {
        if (_prepGen == AlloyRenderer.PassGen) return _seen;
        _prepGen = AlloyRenderer.PassGen;
        if (_rebake) { _rebake = false; Forget(); }
        _frame++;
        _frames++;
        _seen = Collect(vp);
        if (_seen == 0) return 0;
        BuildPush();
        return _seen;
    }

    /// <summary>Walk this frame's bins -- Alloy's own set, culled out of the scene's bin grid
    /// (<see cref="OwnedBins"/>), or the engine's <c>binbucket</c> when that stands down or the knob asks --
    /// baking whatever is new and marking everything sighted. A bin that stops appearing has gone out of view
    /// or been freed; either way it simply stops being drawn, and no pointer of it is ever touched again.</summary>
    private static int Collect(Matrix4x4* vp)
    {
        // The database's own patches: Scene::InitBins/AddFacesToBins are poisoned, so there are no engine bins to
        // walk -- the source is the part table.
        int budget = BakePerFrame;
        return CollectDb(AlloyRenderer._dbPassScene, vp, ref budget);
    }

    /// <summary>Scatter one patch from world-space faces and their per-face blade counts, as the scene
    /// database (<see cref="BakeDb"/>) produces them.</summary>
    private static int BakeFaces(GrassTriRec* verts, int* blades, int faces, int mat)
    {
        // The one refusal that CANNOT be interned: there is no slot to intern it in. Counted instead, and
        // loud in the period line -- past this point every list retries, which is the state to see.
        if (_patchCount >= MaxPatches || _faces == null) { _patchCapped = true; return -1; }
        int p = _patchCount++;
        _patches[p] = new Patch { Seen = _frame };   // Count 0: refused until proven otherwise
        if (verts == null || blades == null || faces <= 0) { _refused++; return p; }
        CAurGrassInfo info = GrassInfo(mat);
        if (info.IsNull || mat >= MaxGrassMaterials) { _refused++; return p; }
        float height = info.Height;
        if (!(height > 0f)) { _refused++; return p; }

        // one record a card of the art's, or a tuft of blades in its place: how many blades it has is the vertex stage's
        float per = Grass.Density.V;
        long want = 0;
        for (int f = 0; f < faces; f++) want += BladesForFace(blades[f], per);
        // a patch past the cap keeps its shape at a lower density
        float thin = want > MaxPatchBlades ? (float)MaxPatchBlades / want : 1f;
        if (thin < 1f) _thinned++;
        if (_dumped < DumpFaces)
            for (int f = 0; f < faces && _dumped < DumpFaces; f++)
            {
                ref GrassTriRec v = ref verts[f];
                Vector3 a0 = v.A, b0 = v.B, c0 = v.C;
                _dumped++;
                _log?.Info($"GrassField: [face] mat={mat} density={info.Density:F3} height={height:F2} "
                           + $"area={Vector3.Cross(b0 - a0, c0 - a0).Length() * 0.5f:F3} blades={blades[f]} "
                           + $"per={per:F3} src=db");
            }
        int first = _faceCount, total = 0;
        Vector3 min = new(float.MaxValue), max = new(float.MinValue);
        for (int f = 0; f < faces; f++)
        {
            int n = (int)(BladesForFace(blades[f], per) * thin);
            if (n <= 0) continue;
            if (_faceCount >= MaxFaces) { _capped = true; break; }
            ref GrassTriRec v = ref verts[f];
            Vector3 a = v.A, b = v.B, c = v.C;
            uint seed = Hash(BitConverter.SingleToUInt32Bits(a.X)
                           ^ (BitConverter.SingleToUInt32Bits(b.Y) * 2654435761u)
                           ^ (BitConverter.SingleToUInt32Bits(c.Z) * 40503u));
            _faces[_faceCount] = new GrassFace { A = a, FirstBlade = total, B = b, Seed = seed, C = c, BladeCount = n };
            _faceCount++;
            total += n;
            min = Vector3.Min(min, Vector3.Min(a, Vector3.Min(b, c)));
            max = Vector3.Max(max, Vector3.Max(a, Vector3.Max(b, c)));
        }
        if (total == 0) { _refused++; return p; }
        // Padded by what a tuft occupies around its root: its reach, its lean and far widening each way, its full
        // height (its patch's and the ladder's growth in it) up.
        min -= new Vector3(height * 1.25f, height * 1.25f, 0f);
        max += new Vector3(height * 1.25f, height * 1.25f, height * 2f);

        _patches[p] = new Patch { Min = min, Max = max, Mat = mat, First = first, Count = _faceCount - first,
                                  Blades = total, Seen = _frame };
        _tuftsResident += total;
        _baked++;
        return p;
    }

    private static CAurGrassInfo GrassInfo(int mat)
    {
        var recs = new CAurGrassInfo(_grassInfo.Items);
        if (recs.IsNull || mat < 0 || mat >= _grassInfo.Count) return default;
        return recs[mat];
    }

    /// <summary>The frame's CPU half: the textures and their BLADE classification, the patch cull into the
    /// visible table, and the regions and material table. The visible patches; 0 = nothing to draw.</summary>
    private static int Plan(Matrix4x4* vp, bool bladeProg, int* tids, bool* live, out FramePlan f)
    {
        f = default;
        Span<Vector4> planes = stackalloc Vector4[6];
        Frustum(in *vp, planes);
        Vector3 eye = AlloyRenderer.EyePos;
        float farDist = FarDist();
        // #355: the dither ramp is the CUT-OFF's edge, not the whole range -- the ladder thins the field by
        // count from the lod radius outward, and a blade the ramp would have dithered is simply not drawn instead.
        float nearDist = farDist * 0.85f;
        if (farDist <= nearDist) farDist = nearDist + 1f;
        // A patch wholly past the fog's opaque distance is a fully-fogged pixel the ground already is; the
        // engine's grass option runs to 173u and the fog end is commonly 125u, so it was never cut.
        float opaque = CullPass.FogCull ? SceneFog.OpaqueDistance() : float.PositiveInfinity;
        Vector3 fogOrigin = SceneFog.Origin(out _);

        // Every grass texture resolved BEFORE anything else: AurTextureGet's create path (first sight of a
        // resref) can touch GL and rebind buffers, and it must not do that between our binds. Re-fetched
        // every frame and never cached (#33) -- the engine frees its textures on area transitions, and a
        // stored CAurTexture* dangles into freed heap the moment it is bound.
        // The IN-USE byte comes off the same walk. It is the engine's own AurGrassMaterialInUse @0x4b4730,
        // and it is the ONLY gate on a grass material being drawn: RemoveGrassOverride (server minor 0x16)
        // clears it and forces a reload, but a reload rebuilds the bins for that material anyway -- the
        // engine's DoBinBucket simply refuses to draw them. Ignoring it renders grass a server just removed.
        ResolveTextures(tids, live);
        int* bits = stackalloc int[MaxGrassMaterials];
        ClassifyAll(tids, live, bits, bladeProg);

        long most = 0;
        float floorFar = MathF.Min(MathF.Max(Grass.Lod.V, HorizonMinFar), farDist);
        float span = farDist - floorFar;
        float invSpan = span > 0f ? HorizonBuckets / span : 0f;
        Span<int> hist = stackalloc int[HorizonBuckets];
        hist.Clear();
        PlanState ps = _plan;
        int candN = 0, nearCount = 0;
        for (int p = 0; p < _patchCount; p++)
        {
            ref Patch q = ref _patches[p];
            if (q.Seen != _frame || q.Count <= 0) continue;
            if (q.Mat < 0 || q.Mat >= MaxGrassMaterials || !live[q.Mat]) { _disabled++; continue; }
            float d = BoxDistance(q.Min, q.Max, eye);
            if (d > farDist || BoxDistance(q.Min, q.Max, fogOrigin) > opaque || !Visible(q.Min, q.Max, planes)) { _culled++; continue; }
            ps.Idx[candN] = p;
            ps.Dist[candN] = d;
            candN++;
            if (d < floorFar) nearCount++;
            else if (invSpan > 0f)
            {
                int b = (int)((d - floorFar) * invSpan);
                if (b >= HorizonBuckets) b = HorizonBuckets - 1;
                else if (b < 0) b = 0;
                hist[b]++;
            }
        }
        if (candN == 0) return 0;
        float capFar = HorizonFarDist(farDist, Grass.Lod.V, Grass.HorizonPatches.V, candN, nearCount, hist);
        if (capFar < farDist)
        {
            farDist = capFar;
            nearDist = farDist * 0.85f;
            if (farDist <= nearDist) farDist = nearDist + 1f;
        }
        int n = 0;
        for (int i = 0; i < candN; i++)
        {
            float d = ps.Dist[i];
            if (d > farDist) { _culled++; continue; }
            ref Patch q = ref _patches[ps.Idx[i]];
            ps.Dist[n] = d;
            _visTable[n] = new VisPatch { First = q.First, Count = q.Count, Blades = q.Blades, Mat = q.Mat };
            ps.Spans[n] = new RustP18GrassPatchSpan { Blades = q.Blades, Mat = q.Mat, Near = d, Far = BoxFar(q.Min, q.Max, eye) };
            most = Math.Max(most, q.Blades);
            n++;
        }
        if (n == 0) return 0;
        _visible += n;
        Span<int> cards = stackalloc int[MaxGrassMaterials];
        float lod = Regions(ps.Spans.AsSpan(0, n), live, bits, cards);
        // keep(NEAREST point of the patch), so it is never smaller than the keep any tuft of the patch
        // computes for itself: the scatter rejects on it before the tuft's own test closes the gap
        for (int i = 0; i < n; i++) _visTable[i].Keep = MathF.Min(Keep(ps.Dist[i], lod) * TuftKeep, 1f);
        f = new FramePlan(eye, nearDist, farDist, (int)Math.Clamp((most + SplitBlades - 1) / SplitBlades, 1, MaxSplit),
                          WriteMaterials(live, cards, bits), lod);
        return n;
    }

    /// <summary>What <see cref="Plan"/> decided for the frame's draws: the eye, the fade band, the scatter's split, one
    /// past the highest material written, and the full-density radius the records fit under.</summary>
    private readonly record struct FramePlan(Vector3 Eye, float Near, float Far, int Split, int Mats, float Lod);

    /// <summary>Size the blade regions and each material's card region (<paramref name="cards"/>) for the visible
    /// <paramref name="spans"/>; the full-density radius they were sized for, at most <see cref="Grass.Lod"/>.</summary>
    private static float Regions(ReadOnlySpan<RustP18GrassPatchSpan> spans, bool* live, int* bits, Span<int> cards)
    {
        Span<RustP18GrassCells> cells = stackalloc RustP18GrassCells[MaxGrassMaterials];
        for (int m = 0; m < MaxGrassMaterials; m++)
        {
            CAurGrassInfo info = live[m] ? GrassInfo(m) : default;
            Span<float> prob = info.IsNull ? default : info.Prob;
            cells[m] = info.IsNull ? default : new RustP18GrassCells { Prob = new Vector4(prob[0], prob[1], prob[2], prob[3]), BladeBits = (uint)bits[m] };
        }
        var t = new RustP18GrassPlanTerms { Lod = Grass.Lod.V, LodMin = Grass.LodMin.V, BladeLod = Grass.BladeLod.V, SnowThin = SnowThinNow(), TuftKeep = TuftKeep };
        RustP18GrassRegions r = RustHost.P18EnvGrassPlanRegions(spans, cells, in t, cards);
        (_bladeNear, _bladeFar) = (r.Near, r.Far);
        _reserved += (long)r.Near + r.Far + r.Cards;
        if (r.Fitted != 0) _fitted++;
        return r.Lod;
    }

    /// <summary>The blades of a procedural tuft, and those it is down to when tufts begin to go whole. The vertex stage makes
    /// the first three one broad and two tall.</summary>
    private static int Blades => Math.Max((int)Grass.BladeDensity.V, 1);
    private const int LastBlades = 3;

    /// <summary>How many times the ladder's keep a tuft stands by, having thinned inside first: 1 under the texture style.</summary>
    private static float TuftKeep => Grass.Style.V == Grass.StyleBlades ? (float)Blades / Math.Min(Blades, LastBlades) : 1f;

    /// <summary>Lay the frame's regions out -- near blades, far blades, then a card slot per material with
    /// <paramref name="cards"/> records to draw -- and fill the material table. Returns one past the highest
    /// material written.</summary>
    private static int WriteMaterials(bool* live, ReadOnlySpan<int> cards, int* bits)
    {
        int used = _bladeNear + _bladeFar;
        _slotCount = 0;
        int top = 0;
        for (int m = 0; m < MaxGrassMaterials; m++)
        {
            int o = m * MatVec4 * 4;
            _matTable[o + 5] = -1f;
            CAurGrassInfo info = live[m] ? GrassInfo(m) : default;
            if (info.IsNull) continue;
            top = m + 1;
            Span<float> prob = info.Prob;
            for (int k = 0; k < 4; k++) _matTable[o + k] = prob[k];
            _matTable[o + 4] = info.Height;
            _matTable[o + 7] = bits[m];
            Vector3 dif = info.Diffuse, amb = info.Ambient;
            _matTable[o + 8] = dif.X; _matTable[o + 9] = dif.Y; _matTable[o + 10] = dif.Z;
            _matTable[o + 12] = amb.X; _matTable[o + 13] = amb.Y; _matTable[o + 14] = amb.Z;
            for (int r = 0; r < 12; r++)
            {
                Vector3 c = _ramp[m * 12 + r];
                int q = o + 16 + r * 4;
                _matTable[q] = c.X; _matTable[q + 1] = c.Y; _matTable[q + 2] = c.Z;
                if (r % 3 == 0) _matTable[q + 3] = _bladeLen[m * 4 + r / 3];
            }
            if (cards[m] <= 0) continue;
            if (_slotCount >= Slots) { _slotsOver++; continue; }
            int slot = _slotCount++;
            _slotMat[slot] = m;
            _slotBase[slot] = used;
            used += cards[m];
            _matTable[o + 5] = slot;
            _matTable[o + 6] = cards[m];
        }
        return top;
    }

    /// <summary>The frame's indirect commands before the scatter appends: each draw's vertex count (a near tuft is one strip, its
    /// blades joined by the first and last vertex of each doubled, and a far one a triangle a blade) and its region's first record, every instance count zero.</summary>
    private static void FillCommands(uint* cmd)
    {
        for (int c = 0; c < Cmds; c++)
        {
            cmd[c * 4] = (uint)(c == 0 ? Blades * (2 * NearSegments + 3) : c == 1 ? Blades * (2 * FarSegments + 1) : TemplateVerts);
            cmd[c * 4 + 1] = 0; cmd[c * 4 + 2] = 0;
            cmd[c * 4 + 3] = (uint)(c == 0 ? 0 : c == 1 ? _bladeNear : c - 2 < _slotCount ? _slotBase[c - 2] : 0);
        }
    }

    /// <summary>The scatter's terms under camera <paramref name="vp"/>, but its pass switch
    /// (<see cref="RustAlloyGrassScatterTerms.Clamp"/>).</summary>
    internal static RustAlloyGrassScatterTerms VkScatterTerms(in Matrix4x4 vp)
    {
        FramePlan p = _vkg.Plan;
        Weather.GrassSnow snow = Weather.GrassSnowNow();
        var t = new RustAlloyGrassScatterTerms
        {
            CoverVp = snow.CoverEsm.Z > 0f ? CasterPass.CoverVp : default, CoverEsm = snow.CoverEsm, SnowLies = snow.Lies,
            SnowArea = snow.Area, SnowMapXf = snow.MapXf, SnowForm = snow.Form,
            Lod = new Vector4(p.Lod, Grass.LodMin.V, Grass.LodWidth.V, Grass.LodHeight.V), Eye = p.Eye, PushWindow = PushWindow,
            Fade = new Vector2(p.Near, p.Far), Clump = new Vector2(ClumpCell, Grass.Clump.V), BladeCap = new Int2(_bladeNear, _bladeFar),
            SnowThin = SnowThinNow(), Near = Grass.BladeLod.V, TuftKeep = TuftKeep,
        };
        Frustum(in vp, t.Planes);
        return t;
    }

    /// <summary>The push field's world origin, and its uv a world unit.</summary>
    private static Vector3 PushWindow => new(_pushOriginX, _pushOriginY, _pushPerUnit / PushRes);

    /// <summary>World size of a patch of tufts of like height and shade.</summary>
    private const float ClumpCell = 3.2f;

    /// <summary>Distance from a point to the FARTHEST point of the box.</summary>
    internal static float BoxFar(Vector3 min, Vector3 max, Vector3 p)
    {
        float dx = MathF.Max(p.X - min.X, max.X - p.X), dy = MathF.Max(p.Y - min.Y, max.Y - p.Y), dz = MathF.Max(p.Z - min.Z, max.Z - p.Z);
        return MathF.Sqrt(dx * dx + dy * dy + dz * dz);
    }

    /// <summary>Everything a colour program reads: the shared terms, the light rig, the weather's surface, the sky's map, the ground
    /// copy; the cards' own two when <paramref name="cards"/>, the fringe blended when <paramref name="soft"/> (the prepass laid
    /// the core's depth).</summary>
    internal static RustAlloyGrassTerms VkColourTerms(in Matrix4x4 vp, bool lightingOn, bool ground, bool cards, bool soft)
    {
        RustAlloyGrassTerms t = SharedTerms(in vp, vlit: Grass.VLight.V && lightingOn, ground, still: false);
        t.Has = RustAlloyGrassTerms.Coloured;
        (t.Shade, t.RootAo, t.GroundTint) = (Grass.Shade.V, Grass.RootAo.V, Grass.GTint.V);
        (t.Viz, t.Lit) = (AlloyRenderer._lightViz, lightingOn ? 1 : 0);
        RustP18GrassTerrain map = _vkg.Terrain;
        if (map.Draws > 0) (t.TerrainAt, t.TerrainZ) = (new Vector4(map.At.X, map.At.Y, 1f / map.Side, Grass.GroundMatch.V), new Vector2(map.At.Z, map.Deep));
        t.Look = new Vector4(Grass.Backlight.V, Grass.Sheen.V, Weather.WetShown, Weather.WetDark.V);
        if (cards) (t.SoftEdge, t.GroundViz) = (soft ? 1 : 0, Grass.GViz.V);
        Weather.GrassTerms(ref t);
        SkyView.LitTerms(AlloyRenderer.VkSkyMap, capturing: false, out t.SkyVp, out t.SkyTerm);
        return t;
    }

    /// <summary>A depth stage's terms: the shared ones under no light rig, then the draw's own -- a <paramref name="cast"/> view
    /// widens the blades, skips the keyhole and holds the dither still (a cascade is held across frames); the prepass lays the
    /// core alone when the fringe blends (<paramref name="soft"/>).</summary>
    internal static RustAlloyGrassTerms VkDepthTerms(in Matrix4x4 vp, bool cast, bool soft, bool ground)
    {
        RustAlloyGrassTerms t = SharedTerms(in vp, vlit: false, ground, still: cast);
        (t.Cast, t.SoftEdge) = (cast ? 1 : 0, soft ? 1 : 0);
        return t;
    }

    /// <summary>The velocity's terms: a depth stage's, and last frame's camera <paramref name="prevVp"/> and clock.</summary>
    internal static RustAlloyGrassTerms VkMotionTerms(in Matrix4x4 vp, in Matrix4x4 prevVp, Vector2 size, bool soft, bool ground)
    {
        RustAlloyGrassTerms t = VkDepthTerms(in vp, cast: false, soft, ground);
        t.Has = RustAlloyGrassTerms.Moves;
        (t.PrevVp, t.PrevTime, t.GustPrev) = (prevVp, MotionVectors.FieldPrevClock, AirScene.GustPrevUniform);
        (t.Jitter, t.Size) = (new Vector2(PostChain.JitterX, PostChain.JitterY), size);
        return t;
    }

    /// <summary>Share of the blades gone by rank: the cover's thinning, or while snow falls the
    /// <see cref="Grass.SnowFall"/> cut scaled by the falling density, whichever takes more.</summary>
    internal static float SnowThinShare(float cover, float falling)
        => RustHost.P18EnvGrassSnowThinShare(cover, falling, Grass.SnowThin.V, Grass.SnowFall.V);

    /// <summary><see cref="SnowThinShare"/> under this frame's weather.</summary>
    private static float SnowThinNow() => SnowThinShare(Weather.Snow, Weather.CurrentKind == Weather.Kind.Snow ? Weather.Density : 0f);

    /// <summary>What every grass program reads: camera, ladder, fade, wind, push map. The dither moves with the frame while the
    /// temporal pass reconstructs from it, unless <paramref name="still"/>.</summary>
    private static RustAlloyGrassTerms SharedTerms(in Matrix4x4 vp, bool vlit, bool ground, bool still)
    {
        FramePlan p = _vkg.Plan;
        return new RustAlloyGrassTerms
        {
            Vp = vp, Tuft = Grass.Tuft.V, TuftKeep = TuftKeep, Blades = Blades, Width = Grass.Width.V, CastWidth = Grass.CastWidth.V, VertexLit = vlit ? 1 : 0,
            // the snow on the ground (Weather's integrator) thins the field by rank and winters the survivors
            Snow = new Vector2(SnowThinNow(), Weather.Snow * Grass.SnowLook.V),
            Fade = new Vector2(p.Near, p.Far), Frame = !still && PostChain.TaaOn ? AlloyRenderer.FrameSeq & 63 : 0,
            Lod = new Vector4(p.Lod, Grass.LodMin.V, Grass.LodWidth.V, Grass.LodHeight.V),
            WindGain = Grass.Wind.V, WindSpeed = Grass.WindSpeed.V, Gust = AirScene.GustUniform, Edge = MathF.Max(Grass.Edge.V, 0.01f),
            PushGain = Grass.Push.V, PushWindow = PushWindow, GroundOn = ground ? 1 : 0,
        };
    }

    // ---- the distance ladder (#355) ----------------------------------------------------------

    /// <summary>The cut-off radius: <c>/grass far</c> when set, else the engine's own option, but never under
    /// <see cref="MinFar"/>. The option defaults to 30u (900 squared), sized for vanilla's per-blade alpha
    /// fade; under the ladder a far blade is nearly free, and a field that thins from 25u and is gone at 30u
    /// reads as the ground darkening a few steps ahead of the player.</summary>
    private static float FarDist() => Grass.Far.V > 0f ? Grass.Far.V : MathF.Max(MathF.Sqrt(MathF.Max(*_farDist, 0f)), MinFar);
    private const float MinFar = 90f;

    /// <summary>Effective grass far distance after applying the soft horizon patch budget <paramref name="budget"/>.
    /// Pulls <paramref name="farDist"/> smoothly down using <paramref name="hist"/> over <c>[floorFar, farDist]</c>
    /// when <paramref name="totalVisible"/> exceeds <paramref name="budget"/>, never dropping below
    /// <c>max(lod, HorizonMinFar)</c> (or <paramref name="farDist"/> if smaller).</summary>
    internal static float HorizonFarDist(float farDist, float lod, int budget, int totalVisible, int nearCount, ReadOnlySpan<int> hist)
        => RustHost.P18EnvGrassHorizonFarDist(farDist, lod, budget, totalVisible, nearCount, hist);

    /// <summary>The fraction of a patch's blades drawn at distance <paramref name="d"/>: all of them inside
    /// <see cref="Grass.Lod"/>, then <c>(lod/d)^2</c> -- the screen area a patch covers falls with the square
    /// of its distance, so this holds the blades PER PIXEL constant -- floored at <see cref="Grass.LodMin"/>.
    /// The vertex stage's <c>CxGrassKeep</c> is this function character for character.</summary>
    internal static float Keep(float d) => Keep(d, Grass.Lod.V);

    /// <summary><see cref="Keep(float)"/> under the full-density radius <paramref name="lod"/> a frame was planned with.</summary>
    private static float Keep(float d, float lod) => RustHost.P18EnvGrassKeep(d, lod, Grass.LodMin.V);

    // ---- culling maths -----------------------------------------------------------------------

    /// <summary>The six frustum planes of a row-vector <c>clip = v * VP</c> matrix (the convention every owned
    /// stage uses): each plane is a COLUMN of VP added to or subtracted from the w column.</summary>
    internal static void Frustum(in Matrix4x4 m, Span<Vector4> planes)
        => RustHost.P18EnvGrassFrustumPlanes(in m, planes);

    /// <summary>Is the AABB on the inside of every plane? The "positive vertex" test: only the corner furthest
    /// along each plane's normal can save the box, so one dot product per plane decides it.</summary>
    internal static bool Visible(Vector3 min, Vector3 max, ReadOnlySpan<Vector4> planes)
        => RustHost.P18EnvGrassBoxVisible(min, max, planes);

    /// <summary>Distance from a point to the nearest point of the box, 0 inside it.</summary>
    internal static float BoxDistance(Vector3 min, Vector3 max, Vector3 p)
        => RustHost.P18EnvGrassBoxDistance(min, max, p);

    /// <summary>A cheap integer avalanche (Murmur-style finalizer). Deterministic across runs and platforms,
    /// which is what the scatter needs -- <c>Random</c> is neither, and the engine's <c>srand</c>/<c>rand</c>
    /// is process-global state we must not perturb.</summary>
    internal static uint Hash(uint x) => RustHost.P18EnvGrassHash(x);

    internal static float Rnd(ref uint st) => RustHost.P18EnvGrassRnd(ref st);

    // ---- live tuning (/grass) ----------------------------------------------------------------

    /// <summary>One line for the <c>/grass</c> echo and the arm-time log.</summary>
    internal static string Describe()
        => $"{(_off ? "UNAVAILABLE" : Grass.Enabled.V ? "on" : "off")} density x{Grass.Density.V:0.##} wind x{Grass.Wind.V:0.##} windspeed {Grass.WindSpeed.V:0.####} " +
           $"edge {Grass.Edge.V:0.##} " +
           $"push x{Grass.Push.V:0.##} r{Grass.PushRadius.V:0.##} over {Grass.PushExtent.V:0.#}u " +
           $"cull {(Grass.Cull.V ? $"on shrink {Grass.CullShrink.V:0.##} height {Grass.CullHeight.V:0.##}u" + (Grass.CullMax.V > 0f ? $" max {Grass.CullMax.V:0.#}u" : "") : "off")} " +
           $"lod {Grass.Lod.V:0.#}u min {Grass.LodMin.V:0.###} w{Grass.LodWidth.V:0.##} h{Grass.LodHeight.V:0.##} shade {Grass.Shade.V:0.#}u tuft {Grass.Tuft.V:0} vlight {(Grass.VLight.V ? 1 : 0)} shadow {Grass.Shadow.V} castwidth {Grass.CastWidth.V:0.#} rootao {Grass.RootAo.V:0.##} gtint {Grass.GTint.V:0.##} far {(Grass.Far.V > 0f ? $"{Grass.Far.V:0.#}u" : "engine")} maxpatches {Grass.HorizonPatches.V} " +
           $"({_pushers} displacing, {_cullers} culling, {_reticles} non-solid skipped) " +
           $"style {(Grass.Style.V == Grass.StyleBlades ? $"tufts of {Blades} width {Grass.Width.V:0.##} clump {Grass.Clump.V:0.##} groundmatch {Grass.GroundMatch.V:0.##} detail {Grass.BladeLod.V:0}u" : "textures")} " +
           $"backlight {Grass.Backlight.V:0.##} sheen {Grass.Sheen.V:0.##} " +
           $"({_patchCount} patches, {_faceCount} faces / {_tuftsResident} tufts resident)";

    // ---- diagnostics -------------------------------------------------------------------------

    internal static void ResetPeriod()
    { _slotsOver = 0; _fitted = 0; _frames = 0; _visible = 0; _culled = 0; _baked = 0; _disabled = 0; _reserved = 0; _pushWalked = 0; _pushSkips = 0; _pushTexels = 0; _pushOver = 0; _pushFrames = 0; }

    internal static string Stats()
    {
        if (_off) return "no grass (Alloy pass unavailable)";
        if (!Grass.Enabled.V) return "no grass (/grass enabled 0)";
        if (_down.Failed) return "no grass (Alloy program unavailable)";
        if (_frames == 0) return "grass idle";
        return $"grass {_patchCount} patches / {_faceCount} faces / {_tuftsResident} tufts resident, " +
               $"{(float)_visible / _frames:F0} patches drawn + {(float)_culled / _frames:F0} culled per frame, " +
               $"{(float)_reserved / _frames:F0} records reserved, {_baked} baked" + DbNote() +
               (_thinned == 0 ? "" : $", {_thinned} patches thinned to {MaxPatchBlades} tufts") +
               (_slotsOver == 0 ? "" : $", {_slotsOver} MATERIAL-FRAMES PAST THE {Slots} DRAW SLOTS (not drawn)") +
               (_fitted == 0 ? "" : $", {_fitted} FRAMES THINNED TO THE {RecordCap} RECORD CAP (full density to {_vkg.Plan.Lod:F0} of {Grass.Lod.V:F0}u) -- lower /grass density") +
               // A refusal is invisible in every other number here -- the patch is present and empty, so
               // "0 blades" and "the area has no grass" read identically without it.
               (_refused == 0 ? "" : $", {_refused} LISTS REFUSED (no faces, no height, or a material index " +
                                     "past the live grass-info count)") +
               (_capped ? $", FACE CAP HIT ({MaxFaces}) -- the rest of the area has no grass" : "") +
               (_patchCapped ? $", PATCH CAP HIT ({MaxPatches}) -- the rest of the area has no grass" : "") +
               // Zero displacers with creatures on screen means the gob list, not the field: the shader term
               // is doing its job over a map nothing was splatted into, which no other number distinguishes.
               // A material a server removed is skipped here rather than never baked -- so it shows up as
               // resident blades that never draw, which without this reads as culling gone wrong.
               (_disabled == 0 ? "" : $", {(float)_disabled / _frames:F0} patches/frame on DISABLED materials") +
               $", {_pushers} gobs displacing, {_cullers} culling (push field walked {(float)_pushWalked / Math.Max(_pushFrames, 1):F0} objects/frame" +
               // The last walk, broken down so it ADDS UP: a census with a hole in it cannot say which reject
               // is doing the work. "touching no texel" is the outer shell the box-sized window test admits
               // and nothing writes into -- a creature's box widens the reach though a creature never culls.
               $"; last frame {_pushWalkedNow} = {_pushOut} outside the window or off the grass + {_pushNoGeom} without geometry" +
               $" + {_pushIdle} touching no texel + {_reticles} non-solid + {_pushers} displacing)" +
               // The field's own bus traffic. A high skip share with a low texel count is the gate working:
               // an unchanged list is neither cleared nor uploaded, and a changed one carries its rectangle.
               $", push field {(float)_pushSkips / Math.Max(_pushFrames, 1) * 100f:F0}% frames unchanged, " +
               $"{(float)_pushTexels / Math.Max(_pushFrames, 1):F0} texels uploaded/frame of {PushRes * PushRes}" +
               (_pushOver == 0 ? "" : $", {_pushOver} frames PAST {MaxPushers} PUSHERS (rebuilt whole)") +
               // Non-solid gobs are the target reticle and the spell VFX. A zero here on a client that is
               // clearly targeting something means PartTriMesh::GetIsOpaque did not resolve and everything
               // counts as solid again.
               $", {_reticles} non-solid skipped"
               + " (no pusher population -- displacement off)";
    }
}
