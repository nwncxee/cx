using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The grass pass's CPU half for the Vulkan frame: the same gate, bake and plan GL's draw runs, the tables
/// the pass sends, and the stages as Vulkan compiles them -- each record read from the scatter's output by instance,
/// since a Vulkan pipeline here takes one vertex stream and the scatter's is a second.</summary>
internal static unsafe partial class GrassField
{
    /// <summary>What the Vulkan copies hold: the resident faces sent since the last forget, the push field's
    /// generation (moved whenever <see cref="BuildPush"/> rewrites the field), and this frame's textures.</summary>
    private sealed class GrassVkState
    {
        public int FacesSent;
        public long PushGen;
        /// <summary>Pushers in the list the push field currently holds (-1 = none that can be trusted).</summary>
        public int PushWasN = -1;
        public readonly int[] Tids = new int[MaxGrassMaterials];
        public readonly bool[] Live = new bool[MaxGrassMaterials];
        /// <summary>The last <see cref="StageVk"/>'s plan, for the uniform writers.</summary>
        public FramePlan Plan;
        /// <summary>What the last pass scattered and drew (<c>Patches</c> 0 = nothing), and whether it took the ground
        /// copy: the cascade bake re-draws it next frame, the velocity sweep this frame.</summary>
        public VkFrame Drawn;
        public bool Ground;
    }

    private static GrassVkState _vkg = new();

    /// <summary>One Vulkan frame's grass as <see cref="StageVk"/> planned it: the visible patches (0 = nothing to draw),
    /// the scatter's split, one past the highest material, the two blade regions and the card slots.</summary>
    internal readonly record struct VkFrame(int Patches, int Split, int Mats, int BladeNear, int BladeFar, int Slots);

    /// <summary>A Vulkan program's locations, resolved against its block.</summary>
    internal sealed class VkLocs
    {
        internal Loc L;
        internal AlloyRenderer.FeatLoc F;
    }

    /// <summary>The indirect commands: blades near and far, then a card slot each; four words a command.</summary>
    internal const int VkCmds = Cmds;
    /// <summary>Bytes of the resident faces, the scatter's records, and the push field.</summary>
    internal static long VkFaceBytes => (long)MaxFaces * sizeof(GrassFace);
    internal const long VkRecordBytes = (long)RecordCap * InstFloats * sizeof(float);
    internal const int VkPushRes = PushRes;

    /// <summary>Area-edge scatter epoch bumped by <see cref="Forget"/> so Vulkan can drop idle grass record buffers.</summary>
    internal static long VkEpoch => _scatter.Epoch;

    /// <summary>Upper-bound output bytes the last <see cref="StageVk"/> plan can write to the scatter record buffer.</summary>
    internal static long VkRecordBytesNeeded(in VkFrame f)
    {
        long records = (long)f.BladeNear + f.BladeFar;
        if (f.Slots > 0)
        {
            int last = f.Slots - 1;
            int mat = _slotMat[last];
            ReadOnlySpan<Vector4> row = MemoryMarshal.Cast<float, Vector4>(_matTable.AsSpan(mat * MatVec4 * 4, MatVec4 * 4));
            records = Math.Max(records, (long)_slotBase[last] + (long)row[1].Z);
        }
        return records * InstFloats * sizeof(float);
    }

    /// <summary>The Vulkan pass draws grass: switched on, the player's option on, not stood down. Off, it builds nothing.</summary>
    internal static bool VkOn => !_off && Grass.Enabled.V && !_down.Failed && !_binBucket.IsNull && *_grassEnabled != 0;

    /// <summary>Gate, bake and plan the frame for the Vulkan pass as <see cref="Draw"/> does for GL. False hands the
    /// class back to the engine (switched off, the player's option off, stood down); true owns it this pass, with
    /// <c>Patches</c> 0 when nothing is drawn. <paramref name="bladeProg"/>: the blade program built on Vulkan.</summary>
    internal static bool StageVk(Matrix4x4* vp, bool bladeProg, out VkFrame f)
    {
        f = default;
        _vkg.Drawn = default;
        if (!VkOn) return false;
        EnsureCpu();
        _drawnGen = AlloyRenderer.PassGen;
        if (Grass.Density.V <= 0f || Prepare(vp) == 0) return true;
        GrassVkState s = _vkg;
        int n;
        FramePlan p;
        fixed (int* tids = s.Tids)
        fixed (bool* live = s.Live)
            n = Plan(vp, bladeProg, tids, live, out p);
        if (n == 0) return true;
        s.Plan = p;
        f = new VkFrame(n, p.Split, Math.Max(p.Mats, 1), _bladeNear, _bladeFar, _slotCount);
        return true;
    }

    /// <summary>Note what the pass drew this frame, for the cascade bake and the velocity sweep.</summary>
    internal static void VkDrew(in VkFrame f, bool ground)
    {
        _vkg.Drawn = f;
        _vkg.Ground = ground;
    }

    /// <summary>What the last pass drew, and whether it took the ground copy; <c>Patches</c> 0 when it drew nothing.</summary>
    internal static VkFrame VkLast(out bool ground)
    {
        ground = _vkg.Ground;
        return _vkg.Drawn;
    }

    /// <summary>Does sun cascade <paramref name="i"/> take last pass's blades as casters? Under <see cref="Grass.Shadow"/>,
    /// with grass drawn. A grass cascade's moving-caster layer re-bakes every frame: the sway is continuous motion.</summary>
    internal static bool CastsInto(int i)
        => i < Grass.Shadow.V && _vkg.Drawn.Patches > 0 && VkOn && AlloyRenderer.VkGrassCasts;

    /// <summary>This frame's visible-patch table, two uvec4 a patch.</summary>
    internal static ReadOnlySpan<uint> VkPatches(int n) => new(_visTable, 0, n * 8);

    /// <summary>This frame's material table, <paramref name="mats"/> materials.</summary>
    internal static ReadOnlySpan<float> VkMats(int mats) => new(_matTable, 0, mats * MatVec4 * 4);

    /// <summary>The frame's indirect commands before the scatter appends.</summary>
    internal static void VkCommands(Span<uint> cmd)
    {
        fixed (uint* c = cmd) FillCommands(c);
    }

    /// <summary>The faces baked since the Vulkan copy was last sent, and where they go in it; marked sent.</summary>
    internal static ReadOnlySpan<byte> VkNewFaces(out long at)
    {
        GrassVkState s = _vkg;
        at = (long)s.FacesSent * sizeof(GrassFace);
        if (_faces == null || _faceCount <= s.FacesSent) return default;
        ReadOnlySpan<byte> b = MemoryMarshal.AsBytes(_faces.AsSpan(s.FacesSent, _faceCount - s.FacesSent));
        s.FacesSent = _faceCount;
        return b;
    }

    /// <summary>The push field when it moved since generation <paramref name="sent"/>, which it then advances to.</summary>
    internal static ReadOnlySpan<byte> VkPush(ref long sent)
    {
        if (_push == null || sent == _vkg.PushGen) return default;
        sent = _vkg.PushGen;
        return _push;
    }

    /// <summary>Card slot <paramref name="slot"/>'s atlas (GL name, 0 when not uploaded yet) and its material's colours.</summary>
    internal static int VkSlot(int slot, out Vector3 dif, out Vector3 amb)
    {
        int mat = _slotMat[slot];
        CAurGrassInfo info = GrassInfo(mat);
        dif = default; amb = default;
        if (info.IsNull) return 0;
        dif = info.Diffuse; amb = info.Ambient;
        return _vkg.Tids[mat];
    }

    /// <summary>The scatter's terms into the open capture, <paramref name="clamp"/> its pass switch.</summary>
    internal static void VkScatterTerms(in ScatterLoc l, Matrix4x4* vp, int clamp)
    {
        Span<Vector4> planes = stackalloc Vector4[6];
        Frustum(in *vp, planes);
        FramePlan p = _vkg.Plan;
        Vector3 eye = p.Eye;
        var pw = new Vector3(_pushOriginX, _pushOriginY, _pushPerUnit / PushRes);
        ScatterTerms(in l, planes, &eye, p.Near, p.Far, pw);
        LooseBlock.Set(l.Clamp, clamp);
    }

    /// <summary>A colour stage's terms into the open capture; the cards' own three when <paramref name="cards"/>, the
    /// fringe blended when <paramref name="soft"/> (the prepass laid the core's depth). The pass block is staged by the
    /// light rig's bind inside.</summary>
    internal static void VkColourTerms(VkLocs v, Matrix4x4* vp, int* viewport, float near, float far, bool lightingOn,
                                       bool ground, bool cards, bool soft)
    {
        FramePlan p = _vkg.Plan;
        Vector3 eye = p.Eye;
        var pw = new Vector3(_pushOriginX, _pushOriginY, _pushPerUnit / PushRes);
        ColourUniforms(in v.L, in v.F, vp, &eye, p.Near, p.Far, pw, viewport, near, far, lightingOn, ground);
        if (!cards) return;
        LooseBlock.Set(v.L.Msaa, 0);
        LooseBlock.Set(v.L.SoftEdge, soft ? 1 : 0);
        LooseBlock.Set(v.L.GroundViz, Grass.GViz.V);
    }

    /// <summary>A depth stage's terms into the open capture: the shared ones under no light rig, then the draw's own --
    /// a cast view widens the blades, skips the keyhole and holds the dither still (a cascade is held across frames);
    /// the prepass lays the core alone when the fringe blends (<paramref name="soft"/>); the velocity arm reads last
    /// frame's camera and clock (<paramref name="prevVp"/> non-null) and the ground flag the colour pass drew with.</summary>
    internal static void VkDepthTerms(VkLocs v, Matrix4x4* vp, int* viewport, bool cast, bool soft, Matrix4x4* prevVp, bool ground)
    {
        FramePlan p = _vkg.Plan;
        Vector3 eye = p.Eye;
        var pw = new Vector3(_pushOriginX, _pushOriginY, _pushPerUnit / PushRes);
        SharedUniforms(in v.L, in v.F, vp, &eye, p.Near, p.Far, false, pw, viewport, vlit: false);
        LooseBlock.Set(v.L.Cast, cast ? 1 : 0);
        LooseBlock.Set(v.L.SoftEdge, soft ? 1 : 0);
        if (cast) LooseBlock.Set(v.L.Frame, 0);
        LooseBlock.Set(v.L.GroundOn, ground ? 1 : 0);
        if (prevVp == null) return;
        LooseBlock.Set(v.L.PrevVp, *prevVp);
        LooseBlock.Set(v.L.PrevTime, MotionVectors.FieldPrevClock);
        LooseBlock.Set(v.L.AirGustPrev, AirScene.GustPrevUniform);
        LooseBlock.Set(v.L.Jitter, PostChain.JitterX, PostChain.JitterY);
        LooseBlock.Set(v.L.MSize, (float)viewport[2], viewport[3]);
    }

    /// <summary>The strip pairs of blade draw <paramref name="far"/>.</summary>
    internal static int VkSegments(bool far) => far ? FarSegments : NearSegments;

    /// <summary>Does this frame take the ground copy: the root tint, or any blade?</summary>
    internal static bool VkWantsGround(in VkFrame f) => Grass.GTint.V > 0f || f.BladeNear + f.BladeFar > 0;

    /// <summary>The samplers the grass stages declare without a binding, on the units GL's build gives them.</summary>
    internal static readonly IReadOnlyDictionary<string, uint> VkUnits = RustHost.ProgUnits(RustHost.ProgUnitsGrass);

    /// <summary>Off-device: the Vulkan vertex text keeps no vertex input and reads every attribute GL's VAO feeds.
    /// Oracle: the embedded GLSL text, whose declarations are matched and whose reads are kept.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GrassField.VkSelfCheck");
        string cards = VkPrograms.Gl(VkPrograms.Id.Grass, null, embeddedOnly: true).Vs, blades = VkPrograms.Gl(VkPrograms.Id.GrassBlade, null, embeddedOnly: true).Vs;
        check.Expect(!cards.Contains(" in vec4 iPos;") && !cards.Contains(" in vec3 aPos;") && !cards.Contains(" in vec2 aUV;"),
            "the card stage declares no vertex input on Vulkan");
        check.Expect(!blades.Contains(" in vec4 iNrm;") && blades.Contains("#define iNrm uGrassInst[gl_InstanceIndex * 3 + 2]"),
            "the blade stage reads its record by instance");
        check.Expect(cards.Contains("vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 1.0), vec3(1.0, 1.0, 1.0)"),
            "the template's first three corners as (side, z, u)");
        // Rust writes the inputs: they have to read what the scatter here writes, where the pass binds it.
        string corners = "", stride = $"gl_InstanceIndex * {InstFloats / 4}";
        for (int i = 0; i < 6; i++)
            corners += FormattableString.Invariant($"{(i > 0 ? ", " : "")}vec3({Corner[i * 3]:0.0}, {Corner[i * 3 + 1]:0.0}, {Corner[i * 3 + 2]:0.0})");
        check.Expect(cards.Contains($"layout(std430, binding = {SsboSlots.GrassInst}) readonly buffer CxGrassInst") && cards.Contains($"uGrassInst[{stride} + 1]")
                  && cards.Contains(corners),
            "the records' binding and stride and the template's corners are the pass's own");
        check.Expect(cards.Contains("vCellUv = aUV;") && blades.Contains("vec3 root = iPos.xyz;"), "the reads stay as GL wrote them");
        check.Expect(GrassVmain.Contains("#ifndef CX_GRASS_UNLIT\n    if (uVLit != 0)") && BladeVmain.Contains("#ifndef CX_GRASS_UNLIT\n    if (uVLit != 0)"),
            "both vertex mains compile the light rig out under the unlit define");
        bool unlit = true;
        foreach (VkPrograms.Id id in (ReadOnlySpan<VkPrograms.Id>)[VkPrograms.Id.GrassDepth, VkPrograms.Id.GrassBladeDepth, VkPrograms.Id.GrassMotion, VkPrograms.Id.GrassBladeMotion])
            unlit &= VkPrograms.Gl(id, null).Vs.Contains("#define CX_GRASS_UNLIT 1\n");
        check.Expect(unlit, "every depth and velocity variant's vertex stage takes the unlit define");
        // A blade past uShade is still sun-shadowed: its root asks once in the vertex stage, and the fragment
        // stage falls back to that answer instead of to "lit" (which left a far field bright on shadowed ground).
        const string rootAsk = "    if (dist > CX_GRASS_SHADE_LO * uShade)\n        vSun = CxSunShadow(";
        const string farRead = "vSun, CxGrassRootShade(vDist)) : vSun;";
        check.Expect(GrassVmain.Contains(rootAsk) && BladeVmain.Contains(rootAsk)
                  && GrassFsMain.Contains(farRead) && ShaderSource.Get("cx_gblade_fmain.glsl").Contains(farRead),
            "both grass paths shadow a blade past the shading distance from its root");
        log.Info(check.Ok ? "GrassField.VkSelfCheck: passed" : "GrassField.VkSelfCheck: FAILED");
    }
}
