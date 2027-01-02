using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The near snow surface on Vulkan (<see cref="Weather.SnowSheet"/>): snow as geometry over the ground round the camera's
/// focus. Rust decides whether and where a frame draws it (<c>cx_core::alloy::pass::snow_sheet</c>) and records its compute
/// stage (<c>cx_alloy::snow_sheet</c>), which works the vertices out into an image, over a map of the ground's height that
/// <see cref="VkSheetGround"/> draws now and then of the tiles' own ground alone: neither a plant nor a thing nor a marker shapes
/// the snow. The world's passes then draw the surface twice, into the prepass's depth and, with the lit ground's own stage, into the
/// G-buffer, so that everything after takes it for ground. Only the player's own view draws it. What the game marks the ground with is
/// raised onto it (<see cref="VkSheetRaise"/>). Whatever is refused or still being built leaves the ground as it is without it.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The surface on one device, replaced whole with the device.</summary>
    private sealed class VkSheetState
    {
        public VkBackend? Dev;
        /// <summary>The vertices' stage as it declares itself; its pipeline is Rust's.</summary>
        public VkDefStage? Stage;
        /// <summary>The surface's own twin of the deferred lit program, and its depth.</summary>
        public VkProg? Lit, Depth;
        /// <summary>The programs were asked for since the last reload; the surface's LIVE line was said.</summary>
        public bool Tried, Said;
        /// <summary>The G-buffer set this frame draws the surface into.</summary>
        public VkTargets Colour;
        public ImageId Vertices;
        /// <summary>A dispatch wrote <see cref="Vertices"/>, so that a stage may be offered it.</summary>
        public bool Holds;
        /// <summary>This frame draws the surface.</summary>
        public bool Live;
        /// <summary>The ground's height from above, where it lies, and the area and the scenery it was drawn of.</summary>
        public ImageId Ground;
        public RustAlloySheetGround Lies;
        public ulong Epoch;
        public (int Set, int Box, int Keys) Scenery;
        /// <summary>The map's draw lists, gathered as the fluid water's are.</summary>
        public readonly VkFluidWaterState Gather = new();
        /// <summary>The markers on the snow this frame and the last.</summary>
        public int[] Raised = new int[16], Raises = new int[16];
        public int NRaised;
        /// <summary>How high it may stand over the ground, with a lump on top (m).</summary>
        public float TopM;
        /// <summary>The player's last view had it all round the eye. Kept from view to view: the grass is placed anew when it changes.</summary>
        public bool RoundEye;
        public Weather.TrackLatch Tracks = new() { Frame = -1 };
        /// <summary>What the grid of objects finds near the focus, and the boxes of those to ask about and of the water.</summary>
        public int[] Near = new int[256];
        public RustAlloySheetBox[] Things = [], Waters = [];
    }

    private static VkSheetState _vkSheet = new();

    /// <summary>Does the view being drawn draw the surface?</summary>
    private static bool SnowSheetDraws => _vkSheet.Live && !_capturing;

    /// <summary>How high over the ground the view being drawn may have the surface (m), 0 without one.</summary>
    private static float SnowSheetTopM => SnowSheetDraws ? _vkSheet.TopM : 0f;

    /// <summary>Does the surface cover the deep snow all round the eye, and the grass that stands in it?</summary>
    internal static bool SnowSheetRoundEye => _vkSheet.RoundEye;

    /// <summary>Shader reload, or the resource chain's lit stage changed: the programs go and a refusal is lifted.</summary>
    private static void VkSheetDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSnowSheet);
        VkSheetState s = _vkSheet;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Stage);
        VkSheetFreePrograms(vk, s);
        s.Live = s.RoundEye = false;
    }

    private static void VkSheetFreePrograms(VkBackend vk, VkSheetState s)
    {
        VkProgFree(vk, s.Lit);
        VkProgFree(vk, s.Depth);
        s.Lit = s.Depth = null;
        s.Tried = false;
    }

    /// <summary>Decides whether this frame draws the surface into <paramref name="colour"/>, and then records its vertices and the
    /// record it is lit by. <paramref name="view"/>: the frame is the player's own view, lit by the deferred walk. Hot, and with the
    /// setting off nothing but the read of it.</summary>
    private static void VkSheetArm(VkBackend vk, CommandList cl, VkTargets colour, bool view)
    {
        VkSheetState s = _vkSheet;
        s.Live = false;
        if (_capturing || _planar) return;
        s.RoundEye = false;
        int raises = 0;
        if (Weather.SnowSheet.V) VkSheetWork(vk, cl, ref s, colour, view, out raises);
        VkSheetLower(s, raises);
    }

    /// <summary><see cref="VkSheetArm"/> with the setting on. <paramref name="raises"/>: how many markers it put into
    /// <see cref="VkSheetState.Raises"/>.</summary>
    private static void VkSheetWork(VkBackend vk, CommandList cl, ref VkSheetState s, VkTargets colour, bool view, out int raises)
    {
        raises = 0;
        RustAlloySheetAsk ask = Weather.SheetAsk(view && _depthPrepass);
        byte draws = RustHost.cxrs_alloy_snow_sheet_draws(&ask);
        if (draws == 0) return;
        if (s.Dev != vk)
        {
            VkSheetLower(s, 0);
            _vkSheet = s = new VkSheetState { Dev = vk };
            s.Gather.Dev = vk;
        }
        s.Colour = colour;
        if (!VkSheetEnsure(vk, s) || !VkSheetGround(vk, cl, s, &ask)) return;
        RustAlloySnowSheetTerms t = default;
        int things = VkSheetThings(s, in ask, out raises), waters = VkSheetWaters(s, ask.Focus);
        fixed (RustAlloySheetBox* pt = s.Things, pw = s.Waters)
            if (RustHost.cxrs_alloy_snow_sheet_plan(&ask, pt, (uint)things, pw, (uint)waters, &t.Plan) == 0) return;
        Weather.SheetTerms(ref s.Tracks, ref t);
        t.Ground = new Vector4(s.Lies.At, RustHost.SheetGroundDeepM);
        cl.BeginLabel("near snow"u8);
        s.Live = VkSheetDispatch(cl, s, in t);
        s.TopM = t.Plan.Focus.W + SheetLumpM;
        s.RoundEye = s.Live && draws == RustHost.SheetRoundEye;
        if (s.Live) VkSheetRecord(cl, _vkc);
        cl.EndLabel();
        if (!s.Live || s.Said) return;
        s.Said = true;
        _log?.Always($"AlloyRenderer: the near snow surface is LIVE -- {RustHost.SheetVertices / 3} triangles round the camera's focus (weather.snowsheet)");
    }

    /// <summary>The stage, the image and the two draws' pipelines. False while a worker still builds one, and for good, which is
    /// said once, when one was refused.</summary>
    private static bool VkSheetEnsure(VkBackend vk, VkSheetState s)
    {
        for (int round = 0; ; round++)
        {
            byte at = RustHost.cxrs_alloy_snow_sheet_begin(vk.Handle);
            if (at == RustHost.PassReady && s.Stage != null) break;
            if (round > 0 || at is not (RustHost.PassReady or RustHost.PassNeedPrograms)) return false;
            VkDefStageFree(vk, ref s.Stage);
            s.Stage = VkDefLoaded(vk, RustHost.PassSnowSheet, RustHost.SheetSlotVertices);
            vk.WakeLinkerIfQueued();
        }
        if (s.Vertices.IsNull)
            s.Vertices = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32F, RustHost.SheetImageW, RustHost.SheetImageH, 1, 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.Storage, "vk near snow surface"));
        if (s.Ground.IsNull)
            s.Ground = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, RustHost.SheetGroundTexels, RustHost.SheetGroundTexels, 1, 1, 1, 1,
                                                    ImageUse.Sampled | ImageUse.DepthTarget, "vk near snow ground"));
        if (!s.Tried)
        {
            s.Tried = true;
            s.Lit = VkGet(vk, ProgEffect.SnowSheet);
            s.Depth = VkGet(vk, ProgEffect.SnowSheetDepth);
        }
        s.Lit = VkFirstReady(vk, s.Lit, static p => VkSheetPipe(p, _vkSheet.Colour) != WorldPipe.Refused);
        s.Depth = VkFirstReady(vk, s.Depth, static p => VkSheetPipe(p, VkTargets.Prepass) != WorldPipe.Refused);
        // lit by the shipped stage beside a ground that an area lights by its own, the surface would show where it ends
        bool seam = s.Lit is { Embedded: true } && _vkc.Progs[(int)ProgId.LitDeferred] is { Embedded: false };
        if (s.Vertices.IsNull || s.Ground.IsNull || s.Lit == null || s.Depth == null || seam)
        {
            VkSheetFreePrograms(vk, s);
            RustHost.cxrs_alloy_snow_sheet_stand_down(vk.Handle);
            return false;
        }
        return VkSheetPipe(s.Lit, s.Colour) == WorldPipe.Made && VkSheetPipe(s.Depth, VkTargets.Prepass) == WorldPipe.Made;
    }

    /// <summary>The pipeline <paramref name="p"/> draws the surface with into <paramref name="targets"/>, asked of the workers.</summary>
    private static WorldPipe VkSheetPipe(VkProg p, VkTargets targets)
    {
        p.Deferred = targets != VkTargets.Prepass;
        return VkWorldPipeline(_vkSheet.Dev!, p, false, targets, 0, default, wait: false);
    }

    /// <summary>The map of the ground's height round the focus, drawn into <paramref name="cl"/> first when it is due: the area's
    /// tiles from straight above, and nothing that stands on them, be it one of a tile's own meshes. False while there is none: no tile has come up yet, or a part of the
    /// draw was refused or is still being built, and it is asked for again.</summary>
    private static bool VkSheetGround(VkBackend vk, CommandList cl, VkSheetState s, RustAlloySheetAsk* ask)
    {
        if (s.Epoch != AreaClock.Epoch) (s.Epoch, s.Lies) = (AreaClock.Epoch, default);
        (int, int, int) scenery = (StaticDbSetGen, StaticBoxGen, OrderTable.StillKeys);
        RustAlloySheetGround next = s.Lies;
        if (RustHost.cxrs_alloy_snow_sheet_ground(ask, _frameSeq, s.Scenery != scenery ? (byte)1 : (byte)0, &next) == 0) return true;
        s.Lies = default;
        if (_vkc.Progs[(int)ProgId.Depth] is not { } depth) return false;
        VkFluidWaterState g = s.Gather;
        Span<int> count = stackalloc int[MeshArena.Formats], start = stackalloc int[MeshArena.Formats], none = stackalloc int[MeshArena.Formats];
        Span<int> noneAt = stackalloc int[MeshArena.Formats], noneAt2 = stackalloc int[MeshArena.Formats];
        count.Clear(); none.Clear();
        const float side = RustHost.SheetGroundSideM;
        VkFluidEnsureObsStaticCands(g);
        int n = 0;
        VkFluidCollectStaticCandSlice(g, 0, g.Area.Current.ObsCandOpaqueEnd, isCutout: false, next.At.X, next.At.X + side, next.At.Y, next.At.Y + side,
                                      ref n, count, sheets: true, floorOnly: true);
        if (n == 0 || !VkFluidObsOrder(vk, cl, g, n, n, n, count, none, none, start, noneAt, noneAt2)) return false;
        Matrix4x4 vp = MakeObsOrthoVp(next.At.X, next.At.Y, side, next.At.Z, next.At.Z + RustHost.SheetGroundDeepM);
        int* whole = stackalloc int[4] { 0, 0, RustHost.SheetGroundTexels, RustHost.SheetGroundTexels };
        cl.BeginLabel("near snow ground"u8);
        bool drawn = VkFluidObsDepth(cl, g, _vkc, depth, in vp, whole, start, count, default, default, s.Ground);
        cl.ReadImages([s.Ground]);
        cl.EndLabel();
        if (drawn) (s.Lies, s.Scenery) = (next, scenery);
        return drawn;
    }

    /// <summary>Metres from the focus the surface reaches, out to its corners; the furthest an effect's sprites lie from its middle;
    /// how high a lump stands on the snow (<c>CxSheetLump</c>); and the tallest mark on the ground, and how far up it may start.</summary>
    private const float SheetReachM = 21f, SheetSpritesM = 12f, SheetLumpM = 0.03f, SheetMarkM = 0.2f;

    /// <summary>The boxes of what lies near the focus and the snow is to stay clear of, into <see cref="VkSheetState.Things"/>: of every thing
    /// that is no creature, no scenery and no plant, and of what an effect's emitters cover. How many; and how many marks on the ground, which
    /// are raised onto the snow instead.</summary>
    private static int VkSheetThings(VkSheetState s, in RustAlloySheetAsk ask, out int raises)
    {
        raises = 0;
        Vector3 focus = ask.Focus;
        DbId scene = _dbPassScene;
        if (!SceneDb.Scenes.Valid(scene)) return 0;
        Span<CullPlane> around = stackalloc CullPlane[6];
        around[0] = new CullPlane(Vector3.UnitX, SheetReachM - focus.X);
        around[1] = new CullPlane(-Vector3.UnitX, SheetReachM + focus.X);
        around[2] = new CullPlane(Vector3.UnitY, SheetReachM - focus.Y);
        around[3] = new CullPlane(-Vector3.UnitY, SheetReachM + focus.Y);
        around[4] = around[5] = CullPlane.KeepsEverything;
        int n = DbGrid.Query(around, 0f, s.Near, 0);
        if (n >= s.Near.Length && s.Near.Length < SceneDb.MaxObjects)
        {
            s.Near = new int[SceneDb.MaxObjects];
            n = DbGrid.Query(around, 0f, s.Near, 0);
        }
        int found = 0;
        for (int k = 0; k < n; k++)
        {
            int o = s.Near[k];
            const ObjFlag Not = ObjFlag.Tile | ObjFlag.Sky | ObjFlag.Gui | ObjFlag.Creature;
            if (!SceneDb.Objects.LiveAt(o) || SceneDb.ObjScene[o].Value != scene.Value || SceneDb.ObjKindOf[o] != ObjKind.Model
                || !SceneDb.ObjVisible[o] || (SceneDb.ObjFlags[o] & Not) != 0)
                continue;
            byte cls = SceneDb.HitObjClass[o];
            bool marker = SceneDb.ObjModel[o] is { IsMarker: true }, effect = marker || (cls & HitTest.ClassEffect) != 0;
            DbId on = SceneDb.ObjAttachTo[o];
            bool rides = SceneDb.Objects.Valid(on);
            if (rides && !marker && (!effect || (SceneDb.ObjFlags[on.Index] & ObjFlag.Creature) != 0)) continue;
            Vector3 min = SceneDb.HitObjBMin[o], max = SceneDb.HitObjBMax[o];
            bool mesh = min.X <= max.X;
            float foot = SceneDb.ObjWorld[rides ? on.Index : o].M43;
            if (effect && mesh && (marker || (max.Z - min.Z <= SheetMarkM && MathF.Abs(min.Z - foot) <= SheetMarkM + FluidWater.RaisedBy(o))))
                raises = VkSheetRaise(s, raises, o, new Vector3(0.5f * (min.X + max.X), 0.5f * (min.Y + max.Y), foot), in ask);
            if (mesh && !effect && (SceneDb.ObjFlags[o] & ObjFlag.Static) == 0 && !VkSheetPlant(o))
            {
                VkRustRoom(ref s.Things, found + 1);
                s.Things[found++] = new RustAlloySheetBox
                {
                    Min = min, Max = max,
                    Kind = (cls & HitTest.ClassDoor) != 0 ? RustAlloySheetKind.Door : RustAlloySheetKind.Thing,
                };
            }
            if (effect || !mesh) found = VkSheetSprites(s, found, o, foot, focus);
        }
        return found;
    }

    /// <summary>Is object <paramref name="o"/> all leaves and blades, which snow falls through and lies among?</summary>
    private static bool VkSheetPlant(int o)
    {
        bool plant = false;
        for (int p = SceneDb.ObjPartFirst[o], end = p + SceneDb.ObjPartCount[o]; p < end; p++)
        {
            int recipe = SceneDb.PartRecipe[p];
            if (recipe < 0) continue;
            if (DrawRecipe.Cls(recipe) == (int)AlloyClass.Opaque) return false;
            plant |= DrawRecipe.Cls(recipe) is (int)AlloyClass.Cutout or (int)AlloyClass.Blended;
        }
        return plant;
    }

    /// <summary>Raises object <paramref name="o"/>, a mark on the ground at <paramref name="at"/>, by the snow that lies there. How many were, with
    /// <paramref name="n"/> before it.</summary>
    private static int VkSheetRaise(VkSheetState s, int n, int o, Vector3 at, in RustAlloySheetAsk ask)
    {
        float up = CasterPass.CoverOpen(at + new Vector3(0f, 0f, SheetMarkM)) ? MathF.Min(Weather.SnowStandsM(at.X, at.Y), RustHost.SheetMaxDepthM) : 0f;
        if (up < 0.005f || Vector2.Distance(new Vector2(at.X, at.Y), new Vector2(ask.Focus.X, ask.Focus.Y)) > SheetReachM || !FluidWater.Raise(o, up)) return n;
        if (n == s.Raises.Length) Array.Resize(ref s.Raises, 2 * n);
        s.Raises[n] = o;
        return n + 1;
    }

    /// <summary>What was raised the frame before and is not among the <paramref name="n"/> of this one lies on the ground again.</summary>
    private static void VkSheetLower(VkSheetState s, int n)
    {
        ReadOnlySpan<int> now = s.Raises.AsSpan(0, n);
        foreach (int o in s.Raised.AsSpan(0, s.NRaised))
            if (!now.Contains(o)) FluidWater.Lower(o);
        (s.Raised, s.Raises, s.NRaised) = (s.Raises, s.Raised, n);
    }

    /// <summary>What each emitter of object <paramref name="o"/>, which stands at height <paramref name="foot"/>, covers of the ground joins
    /// the <paramref name="found"/> boxes: a spell's mark is often sprites alone, which no box of a mesh has.</summary>
    private static int VkSheetSprites(VkSheetState s, int found, int o, float foot, Vector3 focus)
    {
        ref readonly Matrix4x4 at = ref SceneDb.ObjWorld[o];
        if (MathF.Abs(at.M41 - focus.X) > SheetReachM + SheetSpritesM || MathF.Abs(at.M42 - focus.Y) > SheetReachM + SheetSpritesM) return found;
        for (int p = SceneDb.ObjPartFirst[o], end = p + SceneDb.ObjPartCount[o]; p < end; p++)
        {
            if (!SceneDb.PartEnabled[p] || !EmitterSim.Covers(p, out Vector3 c, out float half)) continue;
            VkRustRoom(ref s.Things, found + 1);
            s.Things[found++] = new RustAlloySheetBox
            {
                Min = new Vector3(c.X - half, c.Y - half, MathF.Min(foot, c.Z)), Max = new Vector3(c.X + half, c.Y + half, MathF.Max(foot, c.Z)),
                Kind = RustAlloySheetKind.Sprites,
            };
        }
        return found;
    }

    /// <summary>The boxes of the water near <paramref name="focus"/>, into <see cref="VkSheetState.Waters"/>. How many.</summary>
    private static int VkSheetWaters(VkSheetState s, Vector3 focus)
    {
        int found = 0;
        for (int k = _clsStart[(int)AlloyClass.Water], to = _clsEnd[(int)AlloyClass.Water]; k < to; k++)
        {
            int slot = _order[k];
            if (_oTri[slot] == IntPtr.Zero || !DbSlot(slot) || _gate[slot].EnrollGen == 0) continue;
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part]) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj) || !SceneDb.ObjVisible[obj.Index]) continue;
            DbId sc = SceneDb.ObjScene[obj.Index];
            if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;
            if (!MeshArena.Bounds(DrawRecipe.Range(_oDbRecipe[slot]), out Vector3 lo, out Vector3 hi, out _, out _)) continue;
            Matrix4x4 m = SceneDb.PartWorld[part];
            Vector3 mid = Vector3.Transform((lo + hi) * 0.5f, m), half = (hi - lo) * 0.5f;
            Vector3 x = new(m.M11, m.M12, m.M13), y = new(m.M21, m.M22, m.M23), z = new(m.M31, m.M32, m.M33);
            half = Vector3.Abs(x) * half.X + Vector3.Abs(y) * half.Y + Vector3.Abs(z) * half.Z;
            if (MathF.Abs(mid.X - focus.X) > half.X + SheetReachM || MathF.Abs(mid.Y - focus.Y) > half.Y + SheetReachM) continue;
            VkRustRoom(ref s.Waters, found + 1);
            s.Waters[found++] = new RustAlloySheetBox { Min = mid - half, Max = mid + half };
        }
        return found;
    }

    /// <summary>The vertices' dispatch, its block sent ahead of it, recorded by Rust. False when it must sit out: the arena is full
    /// (said), or the stage was refused.</summary>
    private static bool VkSheetDispatch(CommandList cl, VkSheetState s, in RustAlloySnowSheetTerms t)
    {
        VkColourState c = _vkc;
        VkDefStage st = s.Stage!;
        Span<ImageBinding> to = stackalloc ImageBinding[1];
        foreach (ref readonly RustAlloyPlanEntry e in st.Declared.AsSpan())
            if (e.Class == RustAlloyPlanEntry.Image) to[0] = new ImageBinding(e.Binding, s.Vertices);
        BufferBinding* ubo = stackalloc BufferBinding[(int)UboSlots.Budget], ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots], images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ubo, ssbo, sampled, images)[0];
        VkDispatchFrame(in st.Reads, default, out RustAlloyDispatchFrame frame);
        if (!VkEffectDispatch(st, in t, false, in frame.Binds, default, default, to, &set, out RustAlloyStaged at)) return false;
        cl.UpdateBuffer(c.Arena, at.Loose, c.ArenaBytes.Slice(at.Loose, st.BlockBytes));
        RustAlloySheetOut o;
        if (RustHost.cxrs_alloy_snow_sheet_record(&set, s.Vertices.Value, &o) != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects);
        return s.Holds = true;
    }

    /// <summary>The record the surface is lit by, in the row past every draw's (<see cref="VkSendRecords"/>): a plain tile's, where it
    /// stands, with no texture and no material declared.</summary>
    private static void VkSheetRecord(CommandList cl, VkColourState c)
    {
        var r = new DrawRecordBlock
        {
            Model = Matrix4x4.Identity, Prev = Matrix4x4.Identity, Cos = 1f, Alpha = 1f,
            AmbR = 1f, AmbG = 1f, AmbB = 1f, DifR = 1f, DifG = 1f, DifB = 1f, EmiW = 1f,
            PbrR = 0.048f, PbrG = 0.58f, PbrX = 1f, PbrY = 1f, PbrZ = 1f, PbrW = 1f,
            FeatY = -1f, FeatZ = -1f, FeatW = DrawRecordBlock.EncodeFeatW(false, false),
        };
        MtrParams.ResetExt(ref r.Ext);
        cl.UpdateBuffer(c.Records, c.RecCap * DrawFloats * sizeof(float), MemoryMarshal.AsBytes(new ReadOnlySpan<DrawRecordBlock>(in r)));
        Span<uint> textures = stackalloc uint[TexHandles.MaterialSlots];
        textures.Fill(c.WhiteIndex);
        cl.UpdateBuffer(c.TexH, c.RecCap * TexHandles.MaterialSlots * sizeof(uint), MemoryMarshal.AsBytes(textures));
    }

    /// <summary>The surface's depth over the prepass's, which the G-buffer's draws and all that reads the scene depth then take for
    /// the ground's. Where it was not drawn the frame goes on without the surface. False only when the device refused the
    /// recording.</summary>
    private static bool VkSheetDepth(CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkSheetState s = _vkSheet;
        if (!s.Live) return true;
        bool round = s.RoundEye;
        s.Live = s.RoundEye = false;
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindSnowSheet);
        if (!VkSheetBatch(s.Depth!, c, in vp, viewport, near, far, new DepthState(true, true, WorldDepth.Nearer), VkTargets.Prepass))
        {
            VkWorldAbandon(arena0);
            return true;
        }
        cl.BeginLabel("near snow depth"u8);
        Span<ColorAttachment> ids = stackalloc ColorAttachment[PrepassTargets];
        var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        if (!VkWorldFlush(cl, c, arena0, VkIdAttachments(ids, false), in depth, viewport[2], viewport[3], indirect: false, phase: 0)) return false;
        cl.EndLabel();
        s.Live = _vkWorld.AnyDrawn;
        s.RoundEye = round && s.Live;
        return true;
    }

    /// <summary>The surface joins the G-buffer pass being gathered, over the depth it laid.</summary>
    private static void VkSheetColour(VkColourState c, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkSheetState s = _vkSheet;
        if (!SnowSheetDraws
            || !VkSheetBatch(s.Lit!, c, in vp, viewport, near, far, new DepthState(true, false, WorldDepth.NearerOrEqual), s.Colour)) return;
        ref RustAlloyWorldPush push = ref _vkWorld.Batches[_vkWorld.NBatches - 1].Push;
        push.SsaoOn = SsaoPassVk.Live ? 1 : 0;
        push.AoDirect = SsaoPassVk.Live ? SsaoPass.Direct : 0f;
        push.Decal = _vkSpill.Live ? DecalLayer.ModeSpill : DecalLayer.ModeNone;   // painted decals stay under the snow
    }

    /// <summary>The one draw of program <paramref name="p"/>, both faces, joins the pass being gathered. False when its bind was
    /// refused or had no room.</summary>
    private static bool VkSheetBatch(VkProg p, VkColourState c, in Matrix4x4 vp, int* viewport, float near, float far, DepthState depth,
                                     VkTargets targets)
    {
        ulong prog = VkRustProg(c.Dev!, p);
        if (prog == 0 || !VkWorldBind(_vkWorld, c, p, prog, 0, in vp, viewport, near, far)) return false;
        VkWorldDirect(0, RustHost.SheetVertices, false, depth, targets, 0, -1f);
        _vkWorld.Batches[_vkWorld.NBatches - 1].Push.DrawBase = (int)c.RecCap;
        return true;
    }
}
