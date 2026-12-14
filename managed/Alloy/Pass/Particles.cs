using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// Particles: the vertex build, which is the only part of an emitter that was ever a draw -- a
/// REBUILD, not a replay, since vanilla's own build survives nothing past its draw. Punch-through and
/// additive commute, so those batch by texture across the whole screen while the alpha-blended remainder
/// keeps the engine's order. Suppression is per EMITTER, because the engine's routine IS the cost.
/// </summary>
internal static unsafe partial class Particles
{
    // Every emitter, particle, node and material field this pass reads is a member of its CX.Engine view
    // (PartEmitter, Particle, MdlNodeEmitter, Material); the RE provenance lives on the EngineLayout rows
    // those are generated from, and PartEmitter::RenderEmitter @0x4ad4c0 is the function they all came off.

    /// <summary>A list longer than this is a bad pointer, not a .mtr.</summary>
    private const int MaxParams = 64;
    /// <summary>The .mtr parameter an effect declares to say how bright it really is. Named the way
    /// a content repo already names its own (<c>noirExempt</c> on <c>fsparticle</c>); absent means 1.0.</summary>
    private const string EmissiveParam = "fEmissive";
    /// <summary>Refuse an absurd declaration rather than hand the bloom a value that blows the whole frame
    /// out. Ten is already four stops over white.</summary>
    private const float MaxEmissive = 10f;

    // ---- the engine's own literals, read out of .rodata rather than guessed ----

    /// <summary>Colour scale: <c>DAT_013f3780</c> = 255.99, not 255. The build multiplies a clamped 0..1
    /// channel by it and truncates, so 255.99 is what makes a 1.0 channel reach 255 instead of stopping one
    /// short of it on every particle in the game.</summary>
    private const float ByteScale = 255.99f;
    /// <summary>Half, in the two places the engine uses it: the quaternion half-angle on the roll, and the
    /// half-extent every size term is scaled by.</summary>
    private const float Half = 0.5f;
    /// <summary>The interpolation rate an age-domain emitter with no lifetime falls back to
    /// (<c>DAT_013eee18</c> = 0.01).</summary>
    private const float NoLifeRate = 0.01f;

    /// <summary>The alpha-discard threshold a punch-through emitter draws under. It is
    /// <c>fAlphaDiscardValue</c> under <c>RenderInterface::Enable(1)</c>, the same 0.2 every other cutout
    /// class in the Alloy pass uses (<see cref="AlloyClasses.Discard"/>); the other two blend classes draw
    /// under <c>Disable(1)</c> and get -1, the engine's own "no discard" sentinel.</summary>
    private const float PunchDiscard = 0.2f, NoDiscard = -1f;

    /// <summary>The engine's own <c>particleSoftness</c>, from the disassembly at 0x4ae641 (the decompiler
    /// renders it as a bare <c>SetShaderParamf(0)</c> -- the float is invisible there). It is <c>5.0</c> when
    /// <c>0.2 * S &gt; 0.2</c> and <c>1 / (0.2 * S)</c> otherwise over the largest half-extent S the emitter
    /// reaches, so the whole of it is <c>5 / min(S, 1)</c> -- a RECIPROCAL fade distance.</summary>
    private const float SoftScale = 5f;
    /// <summary>Softness is suppressed outright on splat emitters and on render types 1 and 2 -- the engine
    /// does the same, and the reason is geometric: those quads are pinned to a plane rather than facing the
    /// camera, so the depth gap under them is their own orientation and fading on it would eat the decal.
    /// </summary>
    private static bool SoftSuppressed(bool splat, int type) => splat || type == 1 || type == 2;

    /// <summary>The softness the stage pushes for one emitter: the collapsed <c>5 / min(S, 1)</c>, or 0 where
    /// it is suppressed or the emitter reaches no size at all. The one definition, so the SelfCheck can call
    /// it rather than restate it.</summary>
    internal static float SoftnessFor(bool splat, int type, float sMax)
        => SoftSuppressed(splat, type) || sMax <= 0f ? 0f : SoftScale / MathF.Min(sMax, 1f);

    /// <summary>Blend classes, in the order the Alloy pass draws them -- which is NOT the engine's single
    /// back-to-front order. Punch-through first is free: it writes depth and discards, so the blended classes
    /// get to depth-test against it. Additive last IS a real change -- addition does not commute with
    /// alpha-over, so a glow behind a dust cloud brightens; <c>particles.batch=0</c> is the A/B.</summary>
    private const int ClsPunch = 0, ClsBlend = 1, ClsAdd = 2, ClsCount = 3;

    /// <summary>One particle RECORD, in floats: seven <c>vec4</c>s, std430, <c>{pos.xyz, col} {far.xyz,
    /// colFar} {right.xyz, soft} {up.xyz, type} {centre.xyz, tinted} {u0,u1,v0,v1} {prev.xyz, -}</c>, the two
    /// colours as <c>uintBitsToFloat</c>. All WORLD space -- the build transforms the centre and the two
    /// axes, cheaper than the corners -- and <c>prev</c> is where that centre was LAST frame.</summary>
    private static readonly int RecFloats = sizeof(ParticleRec) / sizeof(float);
    /// <summary>The record and index buffers the vertex stage names, above the light rig it also reads
    /// (<see cref="SsboSlots"/>).</summary>
    internal const uint BindRecs = SsboSlots.ParticleRecs, BindIdx = SsboSlots.ParticleIdx;
    /// <summary>The largest group the depth sort will order. ponytail: a bigger group keeps fill order --
    /// a global key sort is the upgrade, and <c>sort-skipped=</c> the trip-wire.</summary>
    private const int SortCap = 2048;

    /// <summary>Emitters tracked at once: initial table capacity and safety ceiling; doubles on demand.</summary>
    private const int InitialEmitters = 256;
    internal const int MaxEmitters = SceneDb.MaxParts;
    /// <summary>Draw groups per pass: initial group table capacity and ceiling; doubles on demand.</summary>
    private const int InitialGroups = 128;
    private const int MaxGroups = SceneDb.MaxParts;
    /// <summary>Record-buffer growth, in records: start here and double until the frame fits.</summary>
    private const int MinRecs = 1024;
    /// <summary>The record buffer's hard sanity ceiling (~1.8 GB at 112 B/rec), never hit under normal scenes.</summary>
    internal const int MaxRecs = 1 << 24;

    private struct RecSpan { public int At, Len; }

    /// <summary>One captured emitter. Only the identity and the transform are held; everything the build
    /// reads is re-read off the live emitter at draw time.</summary>
    private struct Emit
    {
        public IntPtr Ptr;
        /// <summary>The database part this emitter is, or -1 when it is an engine <c>PartEmitter</c>.
        /// The discriminant for every read the build makes.</summary>
        public int Part;
        /// <summary>The GL texture name the simulation resolved for this emitter, which is both the batch key
        /// and what the draw binds. There is no <c>CAurTexture</c> to bind through here.</summary>
        public uint DbTex;
        public Matrix4x4 Model;
        public bool Ident;
        public int CapFrame;
        /// <summary><see cref="AlloyRenderer.PassGen"/> at the pass this emitter was actually ISSUED.
        /// The engine-side hook suppresses on exactly this, so an emitter the Alloy pass declined -- or one
        /// that spawned after the last capture and has therefore never been built -- keeps its vanilla
        /// draw.</summary>
        public int IssuedGen;
        /// <summary>The emitter material's <c>fEmissive</c>, read when the slot is allocated and again on a later
        /// capture only while that material has not been answered for (<see cref="EmissiveSettled"/>).</summary>
        public float Emissive;
        /// <summary>The material behind <see cref="Emissive"/> was read or is known absent: nothing left to wait for.</summary>
        public bool EmissiveSettled;
        /// <summary>This emitter's slice of the persistent record buffer, in RECORDS: its particles' history,
        /// stable across frames, and moved only when the emitter needs more room than it holds.</summary>
        public int RecBase, RecCap;
        /// <summary>This emitter's particle array and its count, as the enroller handed them in. The pass is
        /// indifferent to who stepped them -- <see cref="EmitterSim"/>'s pool records are laid out as engine
        /// <c>Particle</c>s -- which is what lets one build loop serve the owned simulation and the engine's
        /// own walk.</summary>
        public IntPtr* Parts;
        public int PartCount;
        /// <summary>The particles the enroller has room for, which its block is sized to.</summary>
        public int PartRoom;
        /// <summary>The pass counter at the frame this emitter's block was last BUILT. Last frame's centres
        /// are only in the mirror while this says the mirror was written last frame.</summary>
        public int BuiltFrame;
        /// <summary>FNV-1a over the block as it was last built. Zero means the block holds no particle's
        /// history, which is what a new block holds.</summary>
        public ulong Hash;
    }

    private sealed class PartTableState
    {
        public Emit[] Tab = new Emit[InitialEmitters];
        public int TabN;
        public readonly int[] SlotOfPart = new int[SceneDb.MaxParts];
        /// <summary>Capture order = the engine's own back-to-front sort, which is the order the blended class
        /// has to keep. Rebuilt each capture window.</summary>
        public int[] Order = new int[InitialEmitters];
        public int OrderN;
        public int OrderGen = -1;

        // per-pass staging: resolved once in Classify, consumed by the group builder and the writer.
        public int[] SSlot = new int[InitialEmitters], STex = new int[InitialEmitters],
                     SCls = new int[InitialEmitters], SCull = new int[InitialEmitters],
                     SCount = new int[InitialEmitters];
        public float[] SEmis = new float[InitialEmitters];
        public IntPtr[] STexObj = new IntPtr[InitialEmitters];
        public bool[] STaken = new bool[InitialEmitters];
        public bool[] SDb = new bool[InitialEmitters];
        public Emitter[] SEmitter = new Emitter[InitialEmitters];

        public int[] GFirst = new int[InitialGroups], GCount = new int[InitialGroups],
                     GStart = new int[InitialGroups], GParts = new int[InitialGroups],
                     GTex = new int[InitialGroups], GCls = new int[InitialGroups],
                     GCull = new int[InitialGroups];
        public float[] GEmis = new float[InitialGroups];
        public IntPtr[] GTexObj = new IntPtr[InitialGroups];
        public bool[] GDb = new bool[InitialGroups];

        public int[] Wrote = new int[InitialEmitters];
        public uint[] Span = new uint[InitialEmitters * 4];
        public int[] Draw = new int[InitialEmitters];
        public int DrawN;

        public RecSpan[] RecFree = new RecSpan[64];
        public int RecFreeN;
    }

    private static readonly PartTableState _st = new();

    private static ExtenderLog? _log;
    private static AurTextureBindInUnitFn _bindInUnit;
    private static EmitterGetTileAlphaFn _tileAlpha;
    private static EmitterGetGobAlphaFn _gobAlpha;
    private static EmitterIsSplatFn _isSplat;
    private static EmitterIsTintedFn _isTinted;

    /// <summary><see cref="_off"/> is the RESOLUTION latch -- a helper, a global or a hook that did not
    /// come up, so this client cannot run the Alloy pass at all. It is not the user toggle
    /// (<see cref="Enabled"/>) and <c>particles.enabled</c> must never clear it.</summary>
    private static bool _off;
    /// <summary>The CPU shadow of the record buffer, addressed by <see cref="Emit.RecBase"/>. The build
    /// writes here; only the blocks whose hash moved are sent to GL.</summary>
    private static NativeBuffer<ParticleRec> _recs;
    private static int _recTop;
    /// <summary>Record indices in DRAW order, one per particle. The WRITE of this list is the GPU's, so the
    /// CPU shadow is only the <c>/particles sort 0</c> path's staging area -- kept because that dial is the
    /// escape hatch for a driver where the compute program does not build.</summary>
    private static NativeBuffer<uint> _idx;

    private static int _frame;
    private static int _captured, _declined, _emitters, _groups, _suppressed, _overflow;
    /// <summary>Blocks the hash said were unchanged.</summary>
    private static int _blockSkips;
    /// <summary>Groups this period's sort ordered.</summary>
    private static int _sorted;
    // Why an emitter was declined, split -- "particles are still vanilla" has five different fixes behind
    // it and only the split says which.
    private static int _decFade, _decEmpty, _decShader, _decTex, _decFull, _reclaimed, _emissive;
    /// <summary>Light records the emitter tint walked this period -- the cost of sampling the rig per tinted
    /// emitter, and the trip-wire for the walk's ponytail (<see cref="SceneTint"/>).</summary>
    private static int _tintLights;
    /// <summary>How far inside its own cell a quad's UV range is pulled, as a fraction of the cell. An atlas
    /// cell has no border, so bilinear filtering at its edge reaches into the NEIGHBOURING cell and a mip
    /// averages cells outright. ponytail: a fraction of the cell rather than a true half-texel, which would
    /// mean querying and caching every texture's dimensions; 1/128 is half a pixel at NWN's 64px cells.</summary>
    private const float CellInset = 1f / 128f;
    private static readonly int[] _cType = new int[7], _cCls = new int[ClsCount];
    private static int _cSplat, _cTinted, _cGrid;
    /// <summary>The engine's own names for the render types, from <c>PartEmitter::Initialize</c> @0x4aaaa0 --
    /// the same strings the model's emitter node carries, so a census line names something greppable in the
    /// model data rather than an index.</summary>
    private static readonly string[] TypeNames =
    {
        "Normal", "Billboard_to_Local_Z", "Billboard_to_World_Z", "Linked",
        "Aligned_to_World_Z", "Aligned_to_Particle_Dir", "Motion_Blur",
    };

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;

        _bindInUnit = EngineFn.AurTextureBindInUnit;
        _tileAlpha = EngineFn.EmitterGetTileAlpha;
        _gobAlpha = EngineFn.EmitterGetGobAlpha;
        _isSplat = EngineFn.EmitterIsSplat;
        _isTinted = EngineFn.EmitterIsTinted;

        if (_bindInUnit == null || _tileAlpha == null || _gobAlpha == null || _isSplat == null
            || _isTinted == null
            || !AurTex.Ready)
        {
            _off = true;
            log.Info("Particles: an emitter helper, a global or AurTex did not resolve -- no particles are drawn");
            return;
        }

        log.Info($"Particles: armed and {(Enabled.V ? "ON" : "IDLE")} -- {Describe()} (/particles enabled 1 arms it)");
    }

    /// <summary>Enrolment from <see cref="EmitterSim"/>, which walks <c>emitterbucket</c> itself now that
    /// <c>Scene::DoEmitterBucket</c> is not called. The same two jobs the render hook had -- learn the
    /// population and its transform -- minus the suppression, because there is no original left to decline.
    /// The caller walks in its own back-to-front order, so capture order still IS draw order.</summary>
    internal static void Enroll(IntPtr em, int part, uint dbTex, IntPtr scene, IntPtr* parts, int count, int room)
    {
        // CX-188: `part` is always a database part index. The engine arm this used to carry (an engine
        // PartEmitter*, its Scene checked for the world BSP and the table dropped on an area change) had no
        // caller: EmitterSim's only Enroll passes slot.Part, and nothing fills a snapshot from a PartEmitter.
        if (_off || !Enabled.V || parts == null || count <= 0 || part < 0) return;
        Capture(em, part, dbTex, parts, count, Math.Max(count, room));
    }

    /// <summary>Record this emitter and its place in the sort. Returns its table slot, or -1 when the table
    /// is full -- which is not a failure, it just leaves the emitter vanilla.</summary>
    private static int Capture(IntPtr em, int part, uint dbTex, IntPtr* parts, int count, int room)
    {
        PartTableState st = _st;
        // The capture window opens on the first emitter of a new pass: DoEmitterBucket walks the sorted list
        // in one go, so "the pass changed" is the same event as "a new walk started" without a second hook.
        if (st.OrderGen != AlloyRenderer.PassGen) { st.OrderGen = AlloyRenderer.PassGen; st.OrderN = 0; }

        int s = -1, free = -1, stale = -1;
        if ((uint)part < (uint)st.SlotOfPart.Length)
        {
            int mapped = st.SlotOfPart[part] - 1;
            if ((uint)mapped < (uint)st.TabN && st.Tab[mapped].Part == part) s = mapped;
        }
        if (s < 0)
        {
            for (int i = 0; i < st.TabN; i++)
            {
                if (part >= 0 ? st.Tab[i].Part == part : st.Tab[i].Ptr == em && st.Tab[i].Part < 0) { s = i; break; }
                if (st.Tab[i].Ptr == IntPtr.Zero && st.Tab[i].Part < 0) { if (free < 0) free = i; }
                else if (stale < 0 && st.Tab[i].CapFrame < _frame - 1) stale = i;
            }
        }
        if (s < 0)
        {
            if (free >= 0) s = free;
            else if (st.TabN < MaxEmitters)
            {
                EnsureEmitterCap(st.TabN + 1);
                s = st.TabN++;
            }
            else if (stale >= 0) { s = stale; _reclaimed++; }
            else { _declined++; _decFull++; return -1; }
            int prevPart = st.Tab[s].Part;
            if ((uint)prevPart < (uint)st.SlotOfPart.Length && st.SlotOfPart[prevPart] == s + 1)
                st.SlotOfPart[prevPart] = 0;
            if (st.Tab[s].RecCap > 0) ReturnRecSpan(st.Tab[s].RecBase, st.Tab[s].RecCap);
            st.Tab[s].IssuedGen = -1;
            st.Tab[s].RecBase = 0; st.Tab[s].RecCap = 0; st.Tab[s].Hash = 0;
            st.Tab[s].EmissiveSettled = false;
            _captured++;
        }
        if ((uint)part < (uint)st.SlotOfPart.Length) st.SlotOfPart[part] = s + 1;
        ref Emit e = ref st.Tab[s];
        if (!e.EmissiveSettled) e.Emissive = EmissiveOfPart(part, out e.EmissiveSettled);
        e.Ptr = em;
        e.Part = part;
        e.DbTex = dbTex;
        e.CapFrame = _frame;
        e.Parts = parts; e.PartCount = count; e.PartRoom = room;
        // RenderEmitter pushes nothing and Scene::DoEmitterBucket does no matrix work either, so an emitter
        // draws on whatever base the frame left in the model stack -- which CX-109 established is the identity
        // (AlloyCamera.ModelBase, CX-109 §2). Particles simulate in world space, so this
        // is also the only base that would place them correctly.
        e.Model = AlloyCamera.ModelBase;
        e.Ident = e.Model.IsIdentity;
        if (st.OrderN >= st.Order.Length) EnsureEmitterCap(st.OrderN + 1);
        if (st.OrderN < st.Order.Length) st.Order[st.OrderN++] = s;
        return s;
    }

    /// <summary>The pass's CPU half: classify and group the captured emitters, build each one's records into
    /// its persistent block, and lay the groups' particle ranges out. The particles placed; 0 = nothing to draw.</summary>
    private static int Build(Matrix4x4* view, bool lightingOn, out Vector3 eye, out bool lit, out int groups)
    {
        // The camera the billboards face: the frame's own camera block, where the seam published this view's pose.
        eye = default; lit = false; groups = 0;
        if (!FrameInputs.HasCamera) return 0;
        Quaternion camRot = FrameInputs.CameraRot;
        Basis(camRot, out Vector3 camFwd, out Vector4 camQ, out Vector3 axisY, out Vector3 axisX);
        // The eye, from the view matrix rather than from the camera object: the sphere normal has to bulge
        // TOWARDS the viewer and the engine's quaternion does not say by itself which way its own Z points.
        // Inverting the matrix we are about to upload cannot disagree with the matrix we are about to upload.
        if (Matrix4x4.Invert(*view, out Matrix4x4 vi)) eye = new Vector3(vi.M41, vi.M42, vi.M43);

        int n = Classify();
        if (n == 0) return 0;
        groups = Group(n);
        PartTableState st = _st;
        if (groups == 0 || st.DrawN == 0) return 0;

        int parts = 0, room = 0;
        for (int i = 0; i < st.DrawN; i++)
        {
            parts += st.SCount[st.Draw[i]];
            room += Math.Max(st.SCount[st.Draw[i]], st.Tab[st.SSlot[st.Draw[i]]].PartRoom);
        }
        if (!EnsureBuffers(parts, room)) return 0;

        // #148: only the alpha-blended class is lit. Additive is self-illuminated by definition, and
        // punch-through in this game's content is Turn Undead auras and a holy strike -- lighting those
        // would dim the effect in exactly the dark crypt it is cast in. Decided BEFORE the build, because
        // the build reads it: an emitter drawn lit must not also get the CPU tint.
        lit = Lit.V && lightingOn && AlloyLights.Ready;

        // #261: build each emitter's records into its OWN persistent block. #288: what this loop stages for
        // the index list is one SPAN an emitter -- the list itself is written by the compute dispatch below.
        int at = 0;
        BeginTintPass();
        try
        {
            for (int i = 0; i < st.DrawN; i++)
            {
                int k = st.Draw[i];
                ref Emit e = ref st.Tab[st.SSlot[k]];
                // Every entry gets a span, so an emitter that produced nothing is an EMPTY span rather than a
                // stale one -- the compute pass walks spans by group membership, not by what was written.
                st.Span[i * 4] = 0; st.Span[i * 4 + 1] = 0; st.Span[i * 4 + 2] = (uint)at; st.Span[i * 4 + 3] = 0;
                if (!EnsureBlock(ref e, st.SCount[k])) { st.Wrote[i] = 0; continue; }
                Span<ParticleRec> block = _recs.Span.Slice(e.RecBase, e.RecCap);
                int wrote = BuildEmitter(ref e, in st.SEmitter[k], block, st.SCount[k],
                                         camFwd, camQ, axisY, axisX, eye,
                                         lit && st.SCls[k] == ClsBlend);
                st.Wrote[i] = wrote;
                if (wrote == 0) continue;
                // Vulkan uploads packed particle records wholesale, so per-emitter FNV hashing is skipped here while keeping
                // Hash non-zero so motion-blur freshness still tracks frame-to-frame history.
                e.Hash = 1;
                _blockSkips++;
                // #288: the span, not the particles. The index list itself is filled by the compute pass below
                // -- or, under /particles sort 0, from this same descriptor on the CPU.
                st.Span[i * 4] = (uint)e.RecBase; st.Span[i * 4 + 1] = (uint)wrote; st.Span[i * 4 + 2] = (uint)at;
                at += wrote;
            }
        }
        finally
        {
            EndTintPass();
        }
        if (at == 0) return 0;

        // groups are contiguous in st.Draw and written in that order, so their PARTICLE ranges follow directly
        int cursor = 0;
        for (int gi = 0; gi < groups; gi++)
        {
            int gn = 0;
            for (int j = 0; j < st.GCount[gi]; j++) gn += st.Wrote[st.GFirst[gi] + j];
            st.GStart[gi] = cursor; st.GParts[gi] = gn;
            cursor += gn;
        }
        return at;
    }

    /// <summary>Resolve every captured emitter into (texture, class, cull, particle count), dropping the
    /// ones this pass cannot build. Returns how many made it into the staging arrays.</summary>
    private static int Classify()
    {
        PartTableState st = _st;
        bool hdr = PostChain.Armed;
        int n = 0;
        for (int i = 0; i < st.OrderN; i++)
        {
            int s = st.Order[i];
            if (s >= st.TabN) continue;
            ref Emit e = ref st.Tab[s];
            // A dead capture: the emitter stopped being walked (culled, finished, or its Gob went away
            // between the walk and here). Replaying it would read a particle array nobody maintains.
            if ((e.Ptr == IntPtr.Zero && e.Part < 0) || e.CapFrame < _frame - 1) continue;
            if (!Resolve(ref e, out Emitter emv, out int tex, out IntPtr texObj, out int cls,
                         out int cull, out int count))
            { _declined++; continue; }
            st.SSlot[n] = s; st.STex[n] = tex; st.SCls[n] = cls; st.SCull[n] = cull; st.SCount[n] = count;
            st.SEmitter[n] = emv;
            // Emissive means nothing without headroom to put it in: on an 8-bit target everything above 1.0
            // clips to white, so a declared 4.0 would turn a warm flame into a flat disc. #139 off, or
            // refusing to arm, forces the neutral value.
            st.STexObj[n] = texObj;
            st.SDb[n] = e.Part >= 0;
            st.SEmis[n] = hdr ? st.Tab[s].Emissive : 1f;
            if (st.SEmis[n] != 1f) _emissive++;
            st.STaken[n] = false;
            n++;
        }
        return n;
    }

    /// <summary>Everything about an emitter that decides whether -- and how -- the Alloy pass draws it.
    /// False means DECLINE, which costs one vanilla emitter draw and nothing else.</summary>
    private static bool Resolve(ref Emit slot, out Emitter e, out int tex, out IntPtr texObj,
                                out int cls, out int cull, out int count)
    {
        tex = 0; texObj = IntPtr.Zero; cls = 0; cull = 0; count = 0;
        if (!Snapshot(in slot, out e)) { _decEmpty++; return false; }

        // RenderEmitter's own opening early-out: a fading Gob or tile draws NO particles at all. Declining
        // is the cheapest reproduction -- the engine takes the same exit.
        if (e.Faded) { _decFade++; return false; }

        int type = e.Type;
        // Type 3 pairs each particle with the NEXT one, so the last has no partner and the loop runs one
        // short. The engine does the same subtraction.
        count = slot.PartCount - (type == 3 ? 1 : 0);
        if (count < 1 || e.Life == 0f) { _decEmpty++; return false; }
        if (slot.Parts == null) { _decEmpty++; return false; }

        // CX-120: the texture is a TexRegistry GL name, resolved by the simulation when it took the
        // emitter's slot. Zero means the atlas has not landed yet -- the registry marks its dependents
        // dirty at arrival, so the emitter draws from the frame it does.
        if (slot.DbTex == 0) { _decTex++; return false; }
        tex = (int)slot.DbTex;
        texObj = (IntPtr)slot.DbTex;

        cls = e.Blend == 1 ? ClsPunch : e.Blend == 0 ? ClsBlend : ClsAdd;
        cull = !e.NoCull ? 1 : 0;
        return true;
    }

    /// <summary>This captured emitter's parameters, from whichever source owns it. One call, and every
    /// read after it is a plain field -- which is what lets one build loop serve the engine's objects and the
    /// scene database.</summary>
    private static bool Snapshot(in Emit slot, out Emitter e)
    {
        e = default;
        return slot.Part >= 0 && EmitterSim.FillDbForRender(slot.Part, ref e);
    }

    /// <summary>Can these two staged emitters share a draw? Texture and cull are GL state; emissive is a
    /// uniform, and a uniform that varies inside a draw is one that has to cut it. Exact float compare is
    /// right here -- both values came out of the same parsed record or are both the literal 1.0.</summary>
    private static bool SameGroup(PartTableState st, int a, int b)
        => st.STexObj[a] == st.STexObj[b] && st.SCull[a] == st.SCull[b] && st.SEmis[a] == st.SEmis[b]
        && st.SDb[a] == st.SDb[b];

    /// <summary>Build the draw order and its groups. Punch-through and additive gather by (texture, cull)
    /// across the whole screen, which is legal because neither class depends on order; the blended remainder
    /// keeps the engine's back-to-front sequence and merges only ADJACENT runs, the most that can be done
    /// without changing what the frame looks like.</summary>
    private static int Group(int n)
    {
        PartTableState st = _st;
        int g = 0, at = 0;
        st.DrawN = 0;
        if (!Batch.Boot)
        {
            for (int i = 0; i < n; i++)
            {
                if (st.STaken[i]) continue;
                if (g >= st.GFirst.Length)
                {
                    if (g >= MaxGroups) break;
                    EnsureGroupCap(g + 1);
                }
                int first0 = at;
                st.Draw[at++] = i; st.STaken[i] = true;
                for (int j = i + 1; j < n && !st.STaken[j] && st.SCls[j] == st.SCls[i] && SameGroup(st, j, i); j++)
                { st.Draw[at++] = j; st.STaken[j] = true; }
                st.GFirst[g] = first0; st.GCount[g] = at - first0;
                st.GTex[g] = st.STex[i]; st.GTexObj[g] = st.STexObj[i]; st.GDb[g] = st.SDb[i];
                st.GCls[g] = st.SCls[i]; st.GCull[g] = st.SCull[i]; st.GEmis[g] = st.SEmis[i];
                g++;
            }
            if (at < n) _overflow++;
            st.DrawN = at;
            return g;
        }
        for (int cls = 0; cls < ClsCount && g < MaxGroups; cls++)
        {
            for (int i = 0; i < n; i++)
            {
                if (st.STaken[i] || st.SCls[i] != cls) continue;
                if (g >= st.GFirst.Length)
                {
                    if (g >= MaxGroups) break;
                    EnsureGroupCap(g + 1);
                }
                int first = at;
                st.Draw[at++] = i; st.STaken[i] = true;
                if (cls == ClsBlend)
                {
                    // adjacent-run merge, in capture order
                    for (int j = i + 1; j < n && st.SCls[j] == cls && !st.STaken[j]
                                        && SameGroup(st, j, i); j++)
                    { st.Draw[at++] = j; st.STaken[j] = true; }
                }
                else
                {
                    for (int j = i + 1; j < n; j++)
                        if (!st.STaken[j] && st.SCls[j] == cls && SameGroup(st, j, i))
                        { st.Draw[at++] = j; st.STaken[j] = true; }
                }
                st.GFirst[g] = first; st.GCount[g] = at - first;
                st.GTex[g] = st.STex[i]; st.GTexObj[g] = st.STexObj[i]; st.GDb[g] = st.SDb[i];
                st.GCls[g] = cls; st.GCull[g] = st.SCull[i]; st.GEmis[g] = st.SEmis[i];
                g++;
            }
        }
        // Only a real drop counts. Landing exactly ON the cap with every emitter placed is a full table,
        // not an overflow, and counting it would put a permanent warning on a frame that lost nothing.
        if (at < n) _overflow++;
        st.DrawN = at;
        return g;
    }

    // ---- the vertex build -----------------------------------------------------------------------------

    /// <summary>The camera-derived bases <c>RenderEmitter</c> computes once per emitter, hoisted to once per
    /// pass because every term in them is the camera's. The quaternion at <c>CurrentCamera+0xbc</c> is stored
    /// (w, x, y, z), which is what makes these the standard rotations of the unit axes. The caller hands the
    /// pose over rather than a camera pointer, because the database path has no camera object.</summary>
    private static void Basis(in Quaternion c, out Vector3 fwd, out Vector4 q, out Vector3 axisY, out Vector3 axisX)
    {
        float w = c.W, x = c.X, y = c.Y, z = c.Z;
        q = new Vector4(w, x, y, z);
        fwd = AxisZ(w, x, y, z);
        axisY = new Vector3(2f * (x * y - z * w), 1f - 2f * (x * x + z * z), 2f * (y * z + x * w));
        axisX = AxisX(w, x, y, z);
    }

    private static Vector3 AxisX(float w, float x, float y, float z)
        => new(1f - 2f * (y * y + z * z), 2f * (x * y + w * z), 2f * (x * z - w * y));

    private static Vector3 AxisZ(float w, float x, float y, float z)
        => new(2f * (x * z + w * y), 2f * (y * z - w * x), 1f - 2f * (x * x + y * y));

    /// <summary>Hamilton product, (w, x, y, z) in and out -- the engine's <c>Quaternion::operator*</c>.
    /// </summary>
    private static Vector4 QMul(in Vector4 a, in Vector4 b)
        => new(a.X * b.X - a.Y * b.Y - a.Z * b.Z - a.W * b.W,
               a.X * b.Y + a.Y * b.X + a.Z * b.W - a.W * b.Z,
               a.X * b.Z - a.Y * b.W + a.Z * b.X + a.W * b.Y,
               a.X * b.W + a.Y * b.Z - a.Z * b.Y + a.W * b.X);

    /// <summary>Port of <c>PartEmitter::RenderEmitter</c>'s build loop: six vertices per particle, written
    /// in the engine's own order and layout. Returns the vertex count written.
    /// <para>Allocation-free by construction -- this runs inside the colour bracket.</para></summary>
    private static int BuildEmitter(ref Emit e, in Emitter emv, Span<ParticleRec> dst, int count,
                                    Vector3 camFwd, Vector4 camQ, Vector3 axisY, Vector3 axisX,
                                    Vector3 eye, bool drawsLit)
    {
        IntPtr em = e.Ptr;
        int type = emv.Type;
        float life = emv.Life;
        bool splat = emv.Splat;
        // #148: the CPU tint and the vertex light rig are the SAME quantity computed two ways -- one sample
        // at the emitter's origin against the whole scene's lights, versus a per-vertex walk of the cluster
        // and sun shadow this particle sits in. Applying both multiplies the scene lighting into itself.
        // When drawsLit is true, the vertex stage handles m_isTinted via ParticleRec.CentreW (allowing
        // scene-tinted dust/smoke to darken below 1.0 while keeping untinted fires/spells floored at 1.0);
        // CPU SceneTint stays for every path drawsLit does not cover (particles.lit=0, punch-through, additive).
        bool cpuTinted = !drawsLit && emv.Tinted;
        float litTinted = emv.Tinted ? 1f : 0f;

        // scale: the Gob's, through the vtable slot RenderEmitter calls. No Gob means 1; in DB mode it is the
        // object's adjusted scale, which is the same quantity through ObjectBridge.
        float scale = emv.Scale;

        // ---- per-emitter terms, all hoisted exactly as the engine hoists them ----

        // the interpolation parameter's rate: over the particle's INDEX, or over its age
        bool byAge = emv.LifeInterp != 0;
        float rate = !byAge ? 1f / MathF.Max(1, e.PartCount)
                            : life > 0f ? 1f / life : NoLifeRate;

        // colour, optionally run through the scene lighting at the emitter's position first. The engine
        // decides whether to interpolate off the DECLARED pair, before either the tint or the clamp.
        Vector3 cStart = emv.ColorStart, cEnd = emv.ColorEnd;
        bool lerpColor = cStart != cEnd;
        if (cpuTinted) { Vector3 tint = SceneTint(emv.M.Pos); cStart *= tint; cEnd *= tint; }
        cStart = Vector3.Clamp(cStart, Vector3.Zero, Vector3.One) * ByteScale;
        cEnd = Vector3.Clamp(cEnd, Vector3.Zero, Vector3.One) * ByteScale;

        // alpha: the emitter's own pair, folded with the tile's and the Gob's.
        // DB mode reads the two columns that carry those: PartFade is the tile-fade/reveal product the tiles
        // stream writes (PartEmitter::GetTileAlpha @0x4ac300 reads TileData+0x70), and the object's tint
        // alpha is what GetGobAlpha @0x4ac2d0 answers (it is Gob+0x108 and nothing else).
        // The part's OWN alpha controller is deliberately NOT in this product: the engine folds it through
        // PartTriMesh::Mat, which an emitter part never reaches. Folding it here multiplied every VFX whose
        // emitter node fades in from `alpha 0` by zero -- a lightning beam drew a perfectly placed bolt of
        // fully transparent quads.
        float aScene = SceneDb.PartFade[emv.Part] * SceneDb.ObjTint[emv.Obj.Index].W;
        float aStart = Sat(emv.AlphaStart * aScene) * ByteScale;
        float aEnd = Sat(emv.AlphaEnd * aScene) * ByteScale;
        bool lerpAlpha = emv.AlphaStart != emv.AlphaEnd;

        // half-extents; the engine only interpolates a dimension whose two ends actually differ
        float sx0 = emv.SizeStartX, sx1 = emv.SizeEndX;
        float sy0 = emv.SizeStartY, sy1 = emv.SizeEndY;
        float wStart = sx0 * scale * Half, wEnd = sx1 * scale * Half;
        float hStart = sy0 * scale * Half, hEnd = sy1 * scale * Half;
        bool lerpW = !splat && sx0 != sx1;
        bool lerpH = !splat && sy0 != sy1 && (sy0 != 0f || sy1 != 0f);

        // UV grid
        int gx = emv.GridX, gy = emv.GridY;
        bool grid = Grid.V && (gx > 1 || gy > 1);
        if (Diag.V)
        {
            if ((uint)type < 7) _cType[type]++;
            int blend = emv.Blend;
            _cCls[blend == 1 ? ClsPunch : blend == 0 ? ClsBlend : ClsAdd]++;
            if (splat) _cSplat++;
            if (emv.Tinted) _cTinted++;
            if (grid) _cGrid++;
        }
        if (gx == 0) gx = 1;
        if (gy == 0) gy = 1;
        float du = 1f / gx, dv = 1f / gy;
        float fps = emv.Fps;
        float period = fps > 0f ? 1f / fps : 0f;
        float frameStart = emv.FrameStart, frameEnd = emv.FrameEnd;

        // #148: softness, hoisted with everything else the engine hoists. S is the largest half-extent the
        // emitter can REACH, so an end size only counts when the engine would actually interpolate to it --
        // the same two predicates the size lerp uses, not a blind max over all four.
        float sMax = MathF.Max(wStart, hStart);
        if (splat || sx0 != sx1) sMax = MathF.Max(sMax, wEnd);
        if (splat || sy0 != 0f || sy1 != 0f) sMax = MathF.Max(sMax, hEnd);
        float soft = SoftnessFor(splat, type, sMax);

        // the world-Z flip render type 4 stands its quads up with: the engine picks it off the sign of the
        // camera's own Y axis in Z, once per emitter
        float flip = axisY.Z >= 0f ? 1f : -1f;

        // types 1 and 2 replace the camera basis with one of their own
        Vector3 fwd = camFwd; Vector4 q = camQ;
        if (type == 1)
        {
            Quat o = emv.M.Orient;
            q = new Vector4(o.W, o.X, o.Y, o.Z);
            fwd = AxisZ(o.W, o.X, o.Y, o.Z);
        }
        else if (type == 2)
        {
            q = new Vector4(1f, 0f, 0f, 0f);
            fwd = new Vector3(0f, 0f, 1f);
        }

        // The render type, carried per vertex in the one byte the packed normal leaves spare. It costs
        // nothing when the viz dial is off and it is the difference between "particles are wrong" and
        // "Motion_Blur is wrong", which are questions of very different size.
        float vizType = type;
        IntPtr* parts = e.Parts;
        float u0 = 0f, u1 = 1f, v0 = 0f, v1 = 1f;
        Span<ParticleRec> recs = dst;
        int written = 0;
        // Is the mirror's own content last frame's? A slice reassigned (Hash 0) or an emitter the pass did
        // not build last frame holds some other frame's particles, which is no history at all.
        bool fresh = e.Hash == 0 || e.BuiltFrame != _frame - 1;
        e.BuiltFrame = _frame;

        for (int i = 0; i < count; i++)
        {
            var pt = new Particle(parts[i]);
            if (pt.IsNull) continue;
            bool pSplat = pt.Splat != 0;

            float t = 0f;
            float halfW = wStart, halfH = hStart;
            float af = aStart;
            uint cr = (uint)(long)cStart.X, cg = (uint)(long)cStart.Y, cb = (uint)(long)cStart.Z;
            if (life > 0f)
            {
                t = MathF.Min(1f, (byAge ? pt.Age : i) * rate);
                float it = 1f - t;
                if (lerpColor)
                {
                    cr = (uint)(long)(cEnd.X * t + cStart.X * it);
                    cg = (uint)(long)(cEnd.Y * t + cStart.Y * it);
                    cb = (uint)(long)(cEnd.Z * t + cStart.Z * it);
                }
                if (lerpAlpha) af = aStart * it + aEnd * t;
                if (lerpW) halfW = wStart * it + wEnd * t;
                if (lerpH) halfH = hStart * it + hEnd * t;
            }
            // An emitter that declared no Y size at all is SQUARE, not flat: the engine copies the X extent
            // across. Miss this and every single-size emitter -- which is most of them -- collapses to a
            // zero-height line.
            if (!lerpH && sy0 == 0f) halfH = halfW;
            // A landed splat freezes at the END size in both dimensions, and takes the X end for Y when no
            // Y end was declared.
            if (splat && pSplat) { halfW = wEnd; halfH = sy1 == 0f ? wEnd : hEnd; }

            uint ca = (uint)(long)af;
            uint col = (cr & 0xff) | ((cg & 0xff) << 8) | ((cb & 0xff) << 16) | ((ca & 0xff) << 24);
            uint colFar = col;

            Vector3 pos = pt.Pos;
            // The particle's OWN position, kept aside: the linked type reassigns `pos` to the next particle
            // in the chain, and taking the view direction from that would anchor the normal one segment
            // along the chain from the quad it shades.
            Vector3 centre = pos;
            Vector3 far = pos;
            Vector3 right, up;

            if (type == 6 || type == 3)
            {
                // The stretched pair. Type 6 (motion-blurred) runs from the particle back to where the
                // previous simulation step left it; type 3 (linked) runs from the NEXT particle in the array
                // back to this one -- so the near edge of a linked quad is the next particle, not this one,
                // and reading it the other way round shifts a lightning bolt one segment along itself.
                Vector3 d;
                if (type == 6) { far = pt.PrevPos; d = pos - far; }
                else
                {
                    var nxt = new Particle(parts[i + 1]);
                    if (nxt.IsNull) continue;
                    far = pos; pos = nxt.Pos; d = pos - far;
                }
                float s = Vector3.Dot(axisX, d), c = Vector3.Dot(axisY, d);
                float inv = Rsqrt(s * s + c * c);
                s *= inv; c *= inv;
                right = axisX * c - axisY * s;
                up = axisY * c + axisX * s;
                halfW *= 2f; halfH *= Half;
                // ...and on the motion-blurred type only, the far end fades with how far the streak is
                // stretched. The linked type carries the same colour end to end.
                if (type == 6)
                {
                    float stretch = inv * halfW;
                    float fa = stretch <= 1f ? stretch * af : af;
                    colFar = (col & 0x00ffffffu) | (((uint)(long)fa & 0xff) << 24);
                }
            }
            else if (type == 5)
            {
                Quat pq = pt.Quat;
                right = AxisX(pq.W, pq.X, pq.Y, pq.Z);
                up = AxisZ(pq.W, pq.X, pq.Y, pq.Z);
            }
            else
            {
                // The ordinary billboard: roll the quad about its normal, compose that onto the reference
                // orientation, and take the rotated X axis.
                // The two axes come from DIFFERENT flags and it matters: the ROLL follows the particle's own
                // splat state (a landed splat rolls about its own contact normal, against its own
                // quaternion), while the CROSS follows the emitter's, because a splat emitter's quads lie in
                // the ground plane whether or not this particular particle has landed yet.
                float roll = pt.Roll * Half;
                float sn = MathF.Sin(roll), cs = MathF.Cos(roll);
                Vector3 spinAxis = pSplat ? pt.SplatNormal : fwd;
                // Through Quat, not one Vector4 load: the quaternion sits at a 4-byte-aligned engine offset
                // and Vector4's 16-byte alignment is a fault waiting for the wrong allocation.
                Quat pq2 = pt.Quat;
                Vector4 spinOn = pSplat ? new Vector4(pq2.W, pq2.X, pq2.Y, pq2.Z) : q;
                Vector4 spin = QMul(new Vector4(cs, sn * spinAxis.X, sn * spinAxis.Y, sn * spinAxis.Z), spinOn);
                right = AxisX(spin.X, spin.Y, spin.Z, spin.W);
                // type 4 stands the quad up against world Z instead of against the camera
                up = type == 4 ? new Vector3(0f, 0f, flip)
                               : Vector3.Cross(splat ? pt.SplatNormal : fwd, right);
            }

            right *= halfW;
            up *= halfH;

            if (grid) Frame(pt, period, frameStart, frameEnd, du, dv, gx, gx * gy,
                            out u0, out u1, out v0, out v1);

            // #261: the record is WORLD space. Transforming the centre and the two axes is exactly
            // equivalent to transforming the four corners for an affine matrix -- and the vertex stage's
            // hemispherical normal, which used to be four CPU normalisations per particle, falls out of the
            // same two axes there. See RecFloats for the layout.
            if (!e.Ident)
            {
                pos = Vector3.Transform(pos, e.Model);
                far = Vector3.Transform(far, e.Model);
                centre = Vector3.Transform(centre, e.Model);
                right = Vector3.TransformNormal(right, e.Model);
                up = Vector3.TransformNormal(up, e.Model);
            }
            // Last frame's centre for THIS record slot, out of the mirror before the write overwrites it.
            ref ParticleRec rec = ref recs[written++];
            Put(ref rec, pos, col, far, colFar, right, soft, up, vizType, centre, litTinted, u0, u1, v0, v1,
                PrevCentre(fresh, rec.Centre, centre));
        }
        return written;
    }

    /// <summary>One record, in the <see cref="RecFloats"/> layout. The two colours ride the <c>w</c> slots
    /// as raw bits, which is what <c>uintBitsToFloat</c> undoes in the stage.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void Put(ref ParticleRec p, in Vector3 pos, uint col, in Vector3 far, uint colFar,
                            in Vector3 right, float soft, in Vector3 up, float type,
                            in Vector3 centre, float tinted, float u0, float u1, float v0, float v1, in Vector3 prev)
    {
        p.Pos = pos; p.Col = BitConverter.UInt32BitsToSingle(col);
        p.Far = far; p.ColFar = BitConverter.UInt32BitsToSingle(colFar);
        p.Right = right; p.Soft = soft;
        p.Up = up; p.Type = type;
        p.Centre = centre; p.CentreW = tinted;
        p.U0 = u0; p.U1 = u1; p.V0 = v0; p.V1 = v1;
        p.Prev = prev; p.PrevW = 0f;
    }

    /// <summary>The <c>fEmissive</c> of part <paramref name="part"/>'s emitter: <c>PartEmitter::Initialize</c> @0x4aaaa0 loads
    /// the emitter's material through <c>Material::LoadTextures</c> @0x4c76d0, which names the <c>.mtr</c> after the
    /// emitter's texture. <paramref name="settled"/> is false while that material may still be read.</summary>
    internal static float EmissiveOfPart(int part, out bool settled)
    {
        string name = MaterialOfPart(part);
        MtrDef? mtr = MtrDef.Resolve(name);
        settled = mtr != null || !MtrDef.Pending(name);
        return EmissiveOf(mtr);
    }

    /// <summary>The material part <paramref name="part"/>'s emitter draws with: its texture's name. Empty for no emitter.</summary>
    private static string MaterialOfPart(int part)
    {
        Mdl.ModelDef? m = (uint)part < (uint)SceneDb.PartModel.Length ? SceneDb.PartModel[part] : null;
        int n = (uint)part < (uint)SceneDb.PartNode.Length ? SceneDb.PartNode[part] : -1;
        return m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n].Emitter?.Texture ?? "" : "";
    }

    /// <summary>A server's override changed the materials in <paramref name="names"/>: every captured emitter drawing
    /// one asks for its <c>fEmissive</c> again at its next capture. Game thread, cold.</summary>
    internal static void MaterialsReset(System.Collections.Generic.HashSet<string> names)
    {
        PartTableState st = _st;
        for (int i = 0; i < st.TabN; i++)
            if (st.Tab[i].Part >= 0 && names.Contains(MaterialOfPart(st.Tab[i].Part))) st.Tab[i].EmissiveSettled = false;
    }

    /// <summary><paramref name="mtr"/>'s float <c>fEmissive</c> (the last one stated wins), or 1.0 when it states none,
    /// none above zero, or there is no material; capped at <see cref="MaxEmissive"/>.</summary>
    internal static float EmissiveOf(MtrDef? mtr)
    {
        float v = 1f;
        if (mtr != null)
            foreach ((string name, float[] values, bool isInt) in mtr.Parameters)
                if (!isInt && values.Length > 0 && name.Equals(EmissiveParam, StringComparison.OrdinalIgnoreCase)) v = values[0];
        return v <= 0f ? 1f : MathF.Min(v, MaxEmissive);
    }

    private static float Sat(float x) => x < 0f ? 0f : x > 1f ? 1f : x;

    /// <summary>Normalise, or hand back zero. A degenerate axis (a zero-size emitter, a quad whose up-vector
    /// came out parallel to its right) would otherwise put a NaN in the packed normal and, through the
    /// shading, in the fragment.</summary>
    private static Vector3 Norm(Vector3 v)
    {
        float len = v.LengthSquared();
        return len > 0f ? v * (1f / MathF.Sqrt(len)) : Vector3.Zero;
    }

    /// <summary>Guard on the motion normalisation: a zero-length delta would otherwise divide by zero and
    /// make every corner of the quad NaN, which takes the WHOLE emitter's draw with it rather than one
    /// particle. Zero instead collapses that one quad to a point -- degenerate, invisible, and harmless, and
    /// the engine's own <c>fast_rsqrt</c> path is degenerate at zero too.</summary>
    private static float Rsqrt(float x) => x > 0f ? 1f / MathF.Sqrt(x) : 0f;

    /// <summary>UV-grid animation, including the frame ADVANCE -- which is a WRITE back into the particle
    /// (<c>+0x44</c> frame index, <c>+0x48</c> the age it last stepped at). Owning the vertex build means
    /// owning that write: suppress the engine's draw without it and every animated particle freezes on
    /// whatever frame it was showing. Both wrap branches come straight off the engine's.</summary>
    private static void Frame(Particle pt, float period, float frameStart, float frameEnd,
                              float du, float dv, int gx, int cells,
                              out float u0, out float u1, out float v0, out float v1)
    {
        int idx = pt.Frame;
        float f = idx;
        if (period != 0f && frameStart != frameEnd)
        {
            float elapsed = pt.Age - pt.FrameTime;
            if (elapsed >= period)
            {
                if (frameStart <= frameEnd)
                {
                    idx += (int)(elapsed / period);
                    if (idx > frameEnd) idx = (int)frameStart;
                }
                else
                {
                    idx += (int)(-elapsed / period);
                    if (idx < frameEnd) idx = (int)frameStart;
                }
                pt.Frame = idx;
                pt.FrameTime = pt.Age;
                f = idx;
            }
        }
        if (Guard.V)
        {
            // CONTAINMENT, and the engine does not do it. The engine does not have to: it advances this
            // index every frame of every emitter's life, from the frame the particle is born. This pass
            // starts advancing an index it inherited mid-life, from a capture, after an area change or a
            // table reclaim -- so an index outside the frames the emitter actually declared is reachable
            // here and unreachable there, and the cell it lands on is some other effect's artwork.
            // The atlas bound always; the DECLARED range only when the emitter declared one. Equal ends
            // mean "this emitter does not animate", and its per-particle index is then a free choice the
            // model made -- a random frame per particle is a real authoring idiom. Clamping to the range
            // there would collapse every particle onto one cell, which is a different bug of my own making.
            float lo = 0f, hi = cells - 1;
            if (frameStart != frameEnd)
            {
                lo = MathF.Max(lo, MathF.Min(frameStart, frameEnd));
                hi = MathF.Min(hi, MathF.Max(frameStart, frameEnd));
            }
            if (hi < lo) hi = lo;
            f = f < lo ? lo : f > hi ? hi : f;
        }
        float row = MathF.Floor(f * du);
        u0 = (f - gx * row) * du;
        u1 = du + u0;
        v1 = 1f - row * dv;
        v0 = v1 - dv;
        if (Guard.V)
        {
            float iu = du * CellInset, iv = dv * CellInset;
            u0 += iu; u1 -= iu; v0 += iv; v1 -= iv;
        }
    }

    /// <summary>May the depth sort reorder this group? The whole of the ordering rule, in one place so that
    /// <see cref="SelfCheck"/> pins the SAME predicate the pass stages rather than a restatement of it.</summary>
    private static bool WillSort(int cls, int parts) => cls == ClsBlend && parts > 1 && parts <= SortCap;

    /// <summary>The persistent record buffer, with room for <paramref name="room"/> more records, and the per-frame
    /// index list for <paramref name="parts"/>. Growth is by doubling and keeps every block's records, so each
    /// particle's history survives it.</summary>
    private static T[] GrowArr<T>(T[] src, int n, int next)
    {
        var a = new T[next];
        if (n > 0) Array.Copy(src, a, n);
        return a;
    }

    private static void EnsureEmitterCap(int minCap)
    {
        PartTableState st = _st;
        if (minCap <= st.Tab.Length) return;
        int cap = st.Tab.Length;
        while (cap < minCap && cap < MaxEmitters) cap = Math.Min(MaxEmitters, cap * 2);
        if (cap <= st.Tab.Length) return;
        st.Tab = GrowArr(st.Tab, st.TabN, cap);
        st.Order = GrowArr(st.Order, st.OrderN, cap);
        st.SSlot = new int[cap]; st.STex = new int[cap]; st.SCls = new int[cap];
        st.SCull = new int[cap]; st.SCount = new int[cap]; st.SEmis = new float[cap];
        st.STexObj = new IntPtr[cap]; st.STaken = new bool[cap]; st.SDb = new bool[cap];
        st.SEmitter = new Emitter[cap];
        st.Wrote = new int[cap]; st.Span = new uint[cap * 4]; st.Draw = new int[cap];
    }

    private static void EnsureGroupCap(int minCap)
    {
        PartTableState st = _st;
        if (minCap <= st.GFirst.Length) return;
        int cap = st.GFirst.Length;
        while (cap < minCap && cap < MaxGroups) cap = Math.Min(MaxGroups, cap * 2);
        if (cap <= st.GFirst.Length) return;
        int keep = st.GFirst.Length;
        st.GFirst = GrowArr(st.GFirst, keep, cap); st.GCount = GrowArr(st.GCount, keep, cap);
        st.GStart = GrowArr(st.GStart, keep, cap); st.GParts = GrowArr(st.GParts, keep, cap);
        st.GTex = GrowArr(st.GTex, keep, cap); st.GCls = GrowArr(st.GCls, keep, cap);
        st.GCull = GrowArr(st.GCull, keep, cap); st.GEmis = GrowArr(st.GEmis, keep, cap);
        st.GTexObj = GrowArr(st.GTexObj, keep, cap); st.GDb = GrowArr(st.GDb, keep, cap);
    }

    private static void RemoveRecFreeAt(PartTableState st, int idx)
    {
        int last = --st.RecFreeN;
        for (int k = idx; k < last; k++) st.RecFree[k] = st.RecFree[k + 1];
    }

    /// <summary>Return a detached record slice to the sorted, coalesced free list (or shrink _recTop).</summary>
    private static void ReturnRecSpan(int at, int len)
    {
        if (len <= 0) return;
        PartTableState st = _st;
        int n = st.RecFreeN;
        int i = 0;
        while (i < n && st.RecFree[i].At < at) i++;
        if (i > 0 && st.RecFree[i - 1].At + st.RecFree[i - 1].Len == at)
        {
            at = st.RecFree[i - 1].At;
            len += st.RecFree[i - 1].Len;
            i--;
            RemoveRecFreeAt(st, i);
            n = st.RecFreeN;
        }
        if (i < n && at + len == st.RecFree[i].At)
        {
            len += st.RecFree[i].Len;
            RemoveRecFreeAt(st, i);
        }
        if (at + len == _recTop)
        {
            _recTop = at;
            return;
        }
        if (st.RecFreeN >= st.RecFree.Length)
            st.RecFree = GrowArr(st.RecFree, st.RecFreeN, st.RecFree.Length * 2);
        for (int k = st.RecFreeN; k > i; k--) st.RecFree[k] = st.RecFree[k - 1];
        st.RecFree[i] = new RecSpan { At = at, Len = len };
        st.RecFreeN++;
    }

    private static int TakeRecSpan(int want)
    {
        PartTableState st = _st;
        for (int i = 0; i < st.RecFreeN; i++)
        {
            RecSpan f = st.RecFree[i];
            if (f.Len < want) continue;
            int at = f.At;
            if (f.Len == want) RemoveRecFreeAt(st, i);
            else st.RecFree[i] = new RecSpan { At = f.At + want, Len = f.Len - want };
            return at;
        }
        return -1;
    }

    /// <summary>The persistent record buffer, with room for <paramref name="room"/> more records, and the per-frame
    /// index list for <paramref name="parts"/>. Growth is by doubling and keeps every block's records, so each
    /// particle's history survives it.</summary>
    private static bool EnsureBuffers(int parts, int room)
    {
        if (parts <= 0 || parts > MaxRecs) { if (parts > MaxRecs) _overflow++; return false; }
        if (_idx.Length < parts)
        {
            int want = _idx.Length > 0 ? _idx.Length : MinRecs;
            while (want < parts) want *= 2;
            if (!_idx.Take(want)) return false;
        }
        // The record store is sized off the ALLOCATOR's high-water mark, not off this frame's particle
        // count: blocks are persistent, so an emitter that went off screen still owns its slice.
        if (_recs.Length < _recTop + room)
        {
            long need = (long)_recTop + room;
            if (need > MaxRecs) { _overflow++; return false; }
            int want = _recs.Length > 0 ? _recs.Length : MinRecs;
            while (want < need && want < MaxRecs) want = Math.Min(MaxRecs, want * 2);
            if (want < need || !_recs.Grow(want)) { _overflow++; return false; }
        }
        return true;   // Vulkan uploads the CPU records itself
    }

    /// <summary>Give this emitter a block for <paramref name="count"/> records, sized to its enroller's room,
    /// reusing coalesced free spans first; a move copies old records BEFORE returning the old slice.</summary>
    private static bool EnsureBlock(ref Emit e, int count)
    {
        if (count <= 0) return false;
        if (e.RecCap >= count) return true;
        int cap = Math.Max(count, e.PartRoom);
        int at = TakeRecSpan(cap);
        if (at < 0)
        {
            if (_recTop + cap > _recs.Length)
            {
                long need = (long)_recTop + cap;
                int next = _recs.Length > 0 ? _recs.Length : MinRecs;
                while (next < need && next < MaxRecs) next = Math.Min(MaxRecs, next * 2);
                if (need > MaxRecs || next < need || !_recs.Grow(next)) { _declined++; _decFull++; return false; }
            }
            at = _recTop;
            _recTop += cap;
        }
        int oldBase = e.RecBase, oldCap = e.RecCap;
        if (oldCap > 0) _recs.Span.Slice(oldBase, oldCap).CopyTo(_recs.Span.Slice(at, cap));
        e.RecBase = at; e.RecCap = cap;
        if (oldCap > 0) ReturnRecSpan(oldBase, oldCap);
        return true;
    }

    /// <summary>Drop any captured DB emitter slot holding <paramref name="part"/> and recycle its record span.</summary>
    internal static void ForgetPart(int part)
    {
        PartTableState st = _st;
        if ((uint)part >= (uint)st.SlotOfPart.Length) return;
        int i = st.SlotOfPart[part] - 1;
        if (i < 0) return;
        st.SlotOfPart[part] = 0;
        if ((uint)i >= (uint)st.TabN || st.Tab[i].Part != part) return;
        if (st.Tab[i].RecCap > 0) ReturnRecSpan(st.Tab[i].RecBase, st.Tab[i].RecCap);
        st.Tab[i] = default;
        st.Tab[i].Part = -1;
        st.Tab[i].IssuedGen = -1;
    }

    /// <summary>Clear raw <see cref="Emit.Parts"/> pointers across all DB emitter slots when the simulation
    /// arena buffer grows, while keeping each emitter's <see cref="Emit.RecBase"/> motion history intact.</summary>
    internal static void InvalidatePtrs()
    {
        PartTableState st = _st;
        for (int i = 0; i < st.TabN; i++)
        {
            if (st.Tab[i].Part < 0) continue;
            st.Tab[i].Parts = null;
            st.Tab[i].PartCount = 0;
        }
    }

    /// <summary>Every captured identity is void: the emitters belong to a Scene whose unload freed them.
    /// The GL objects are deliberately untouched -- this fires on every area transition, and rebuilding a
    /// program per area would be a stall for nothing.</summary>
    internal static void Forget()
    {
        PartTableState st = _st;
        for (int i = 0; i < st.TabN; i++)
        {
            int p = st.Tab[i].Part;
            if ((uint)p < (uint)st.SlotOfPart.Length) st.SlotOfPart[p] = 0;
            st.Tab[i] = default;
            st.Tab[i].Part = -1;
            st.Tab[i].IssuedGen = -1;
        }
        st.TabN = 0; st.OrderN = 0; st.OrderGen = -1; st.DrawN = 0;
        st.RecFreeN = 0;
        _recTop = 0;
    }

    /// <summary>The device went away: the table goes with the records it named, and the staging memory is
    /// released. Separate from <see cref="Forget"/>, which keeps the staging.</summary>
    internal static void ContextLost()
    {
        Forget();
        _recs.Free();
        _idx.Free();
        _vk.Upload.Free();
    }

    /// <summary>One line for the <c>/particles</c> status and the arm-time log.</summary>
    internal static string Describe()
        => $"{(_off ? "UNAVAILABLE" : Enabled.V ? "on" : "off")} soft {(Soft.V ? 1 : 0)} lit {(Lit.V ? 1 : 0)} shadows {(Shadows.V ? 1 : 0)} " +
           $"viz {Viz.V} grid {(Grid.V ? 1 : 0)} guard {(Guard.V ? 1 : 0)} diag {(Diag.V ? 1 : 0)} " +
           $"sort {(Sort.V ? 1 : 0)} (batch {(Batch.Boot ? 1 : 0)} -- restarts)";

    internal static void ResetPeriod()
    {
        _captured = 0; _declined = 0; _emitters = 0; _groups = 0; _suppressed = 0;
        _decFade = 0; _decEmpty = 0; _decShader = 0; _decTex = 0; _decFull = 0;
        _reclaimed = 0; _overflow = 0; _emissive = 0;
        for (int i = 0; i < 7; i++) _cType[i] = 0;
        for (int i = 0; i < ClsCount; i++) _cCls[i] = 0;
        _cSplat = 0; _cTinted = 0; _cGrid = 0;
        _blockSkips = 0; _sorted = 0;
        _tintLights = 0;
    }

    /// <summary>AC 4's number: emitters owned against draws issued. Vanilla's ratio is 1:1 by construction --
    /// it depth-sorts emitters individually and cannot merge two -- so anything above 1.0 here is a
    /// draw-call reduction the engine could not have made.</summary>
    internal static string Stats(int frames) => _off ? "no particles (Alloy pass unavailable)"
        : !Enabled.V ? "no particles (/particles enabled 0)"
        : $"particles {_st.TabN} emitters ({_captured} captured), {_emitters} owned in {_groups} draws"
          + (_emitters == 0 ? "" : $" ({(float)_emitters / MathF.Max(1, _groups):F1}x batched)")
          + $", {_suppressed} engine draws suppressed"
          + (_declined == 0 ? "" : $", {_declined} declined ({_decFade} fading, {_decEmpty} empty, " +
                                    $"{_decShader} custom shader, {_decTex} no texture, {_decFull} table full)")
          + (Soft.V ? "" : ", soft OFF")
          + (Lit.V ? "" : ", unlit")
          + (_emissive == 0 ? "" : $", {_emissive} emissive")
          + (_reclaimed == 0 ? "" : $", {_reclaimed} table slots reclaimed from unwalked emitters")
          + (Sort.V ? $", {_sorted} groups depth-sorted" : ", index unsorted (/particles sort 0)")
          + (_st.RecFreeN == 0 ? "" : $", {_st.RecFreeN} free record span(s)")
          + (_overflow == 0 ? "" : $", {_overflow} passes OVERFLOWED (group or record cap)")
          + (_tintLights == 0 ? "" : $", tint={(float)_tintLights / MathF.Max(1, frames):F0} light samples/frame")
          + Census();

    /// <summary><c>/particles diag 1</c> only: which of the seven billboard bases and which blend classes this period
    /// actually exercised. A zero against a render type is the useful reading -- it says that base is
    /// UNTESTED, not that it works.</summary>
    private static string Census()
    {
        if (!Diag.V) return "";
        var sb = new System.Text.StringBuilder(" [census");
        for (int i = 0; i < 7; i++) sb.Append($" {TypeNames[i]}={_cType[i]}");
        sb.Append($" | punch={_cCls[ClsPunch]} blended={_cCls[ClsBlend]} additive={_cCls[ClsAdd]}");
        sb.Append($" | splat={_cSplat} tinted={_cTinted} uvgrid={_cGrid}]");
        return sb.ToString();
    }

    // ---- shaders ---------------------------------------------------------------------------------------

    /// <summary>The vertex stage, attributeless: six vertices a particle expanded from <c>gl_VertexID</c>
    /// against the persistent record buffer, through the draw-order index list, with the CPU build's own
    /// winding -- (A, B, C) then (C, B, D), near centre then far, so a motion-blurred streak fades along its
    /// length rather than across it. The light rig runs HERE, per vertex, not per fragment.</summary>
    private static string ParticleVsHead => ShaderSource.Get("cx_part_vhead.glsl");

    /// <summary>The vertex main, composed after <see cref="AlloyLights"/>'s three libraries.</summary>
    private static string ParticleVsMain => ShaderSource.Get("cx_part_vmain.glsl");

    /// <summary>The fragment stage, ported from the client's <c>fsparticle</c>: modulate, discard, soft fade,
    /// fog. The fog split is the stock one -- an additive fragment cannot be lerped towards the fog colour,
    /// so it loses alpha instead -- and the soft fade sits where the stock stage puts it, after the discard,
    /// which is why punch-through needs no special case. The stage writes LINEAR; the resolve encodes.</summary>
    internal static string ParticleFsHead => ShaderSource.Get("cx_part_fhead.glsl");

    /// <summary>The body, composed after <see cref="AlloyLights"/>'s three libraries.</summary>
    private static string ParticleFsMain => ShaderSource.Get("cx_part_fmain.glsl");
}
