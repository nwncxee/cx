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
/// The free fluids on Vulkan: the floor they ask for is captured from above and read back, the pages of film they change are
/// uploaded, and each page on the screen writes its normal, its height over the surface and its look into the decal layer's
/// normal and material images, which the lit stage folds in (<c>cx_spill_lit</c>).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    [DeviceState]
    private sealed class VkSpillState
    {
        public VkBackend? Dev;
        public VkDefStage? Cs;
        public VkProg? Floor, Moves;
        public bool Failed, MovesFailed;
        /// <summary>The capture's draw lists and the parcels in the air, gathered and drawn as the fluid water's are.</summary>
        public readonly VkFluidWaterState Gather = new();
        public ImageId Depth;
        public BufferId Read, Pages, Rows;
        /// <summary>The capture in flight, and which one its read-back answers.</summary>
        public CxSpillAsk Ask;
        public bool Asked, Flies;
        /// <summary>The frame whose parcels wait for the upscale, the last that had any, and its camera without the jitter.</summary>
        public int HeldAt = -1, FlownAt = -1;
        public Matrix4x4 Vp, View;
        /// <summary><see cref="Spills.Clock"/> when the parcels were last asked for, and the seconds between the last two times.</summary>
        public double AskedAt;
        public float Since;
        public int Capture;
        public long RowsEdge = -1;
        public int LiveAt = -1;
        public bool Live => LiveAt == _frameSeq;
        public readonly CxSpillHead[] Heads = new CxSpillHead[RustHost.SpillPages];
        public readonly CxSpillPush[] Push = new CxSpillPush[RustHost.SpillPages];
        public readonly ulong[] Cells = new ulong[RustHost.SpillCells];
        public readonly SpillLook[] Looks = new SpillLook[SpillRowsMax];
        public readonly CxSpillDrop[] Drops = new CxSpillDrop[SpillDropsMax];
        public readonly SpillPart[] Parts = new SpillPart[SpillDropsMax];
        public readonly uint[] Commands = new uint[FluidCmdHeaderBytes / sizeof(uint) + SpillDropsMax];
        public float[] Land = [], Verts = [];
        public ushort[] Index = [];
    }

    /// <summary>A fluid as <c>cx_spill_cs</c> looks it up.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private record struct SpillLook(Vector4 Colour, Vector4 Gloss);

    /// <summary>A parcel as <c>cx_flpart_vs</c> reads its particles.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private record struct SpillPart(Vector4 PosAge, Vector4 VelLife, Vector4 Aux);

    private static VkSpillState _vkSpill = new();
    private static readonly Action<int, bool> VkSpillLanded = OnVkSpillLanded;

    /// <summary>Pages uploaded a frame at most.</summary>
    private const int SpillUploads = 12;
    private const int SpillRowsMax = 255;
    private const int SpillGroup = 8;
    /// <summary>Parcels drawn at most (Rust <c>DROPS_MAX</c>), and the kind <c>cx_flpart_vs</c> knows them by.</summary>
    private const int SpillDropsMax = 6144, SpillDropKind = 6;
    /// <summary>Vertices of a parcel's strip, two a ring (<c>CX_SPILL_RINGS</c>).</summary>
    private const uint SpillDropVerts = 20;

    /// <summary>Drop the programs on <paramref name="vk"/>; what lies stays.</summary>
    private static void VkSpillDropPrograms(VkBackend vk)
    {
        VkSpillState s = _vkSpill;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Cs);
        VkProgFree(vk, s.Floor);
        VkProgFree(vk, s.Moves);
        VkProgFree(vk, s.Gather.PartProg);
        s.Floor = s.Moves = s.Gather.PartProg = null;
        s.Failed = s.MovesFailed = s.Gather.PartFailed = false;
    }

    /// <summary>Everything the fluids hold on <paramref name="vk"/>: the setting is off, or the module names none.</summary>
    private static void VkSpillRelease(VkBackend vk)
    {
        VkSpillState s = _vkSpill;
        if (s.Dev != vk) return;
        VkSpillDropPrograms(vk);
        vk.Destroy(s.Depth);
        vk.Destroy(s.Read);
        vk.Destroy(s.Pages);
        vk.Destroy(s.Rows);
        vk.Destroy(s.Gather.ObsSlots);
        vk.Destroy(s.Gather.PartsBuf);
        vk.Destroy(s.Gather.CmdBuf);
        VkSpillOwner(null);
    }

    /// <summary>The state on <paramref name="vk"/>. One left behind had a floor asked for and pages, which are asked for and
    /// told again.</summary>
    private static VkSpillState VkSpillOwner(VkBackend? vk)
    {
        VkSpillState s = _vkSpill;
        if (s.Dev == vk) return s;
        if (s.Asked) RustHost.SpillFloor(s.Ask.Id, default, default);
        RustHost.SpillAgain();
        s = new VkSpillState { Dev = vk, Capture = s.Capture + 1 };
        s.Gather.Dev = vk;
        return _vkSpill = s;
    }

    private static bool VkSpillEnsure(VkBackend vk, VkSpillState s, ExtenderLog log)
    {
        if (s.Failed) return false;
        s.Cs ??= VkDefOwned(vk, ProgOwned.Spill);
        s.Floor ??= VkGet(vk, ProgId.SpillFloor);
        const int n = RustHost.SpillSheet;
        if (s.Depth.IsNull)
            s.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, n, n, 1, 1, 1, 1, ImageUse.DepthTarget | ImageUse.CopySrc, "vk spill floor"));
        if (s.Read.IsNull)
            s.Read = vk.CreateBuffer(new BufferDesc(n * n * sizeof(float), BufferUse.CopyDst, MemoryKind.Readback, "vk spill floor read"));
        if (s.Pages.IsNull)
            s.Pages = vk.CreateBuffer(new BufferDesc((long)RustHost.SpillPages * RustHost.SpillCells * sizeof(ulong), BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "vk spill pages"));
        if (s.Rows.IsNull)
            s.Rows = vk.CreateBuffer(new BufferDesc(SpillRowsMax * 32, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "vk spill rows"));
        if (s.Cs != null && s.Floor != null && !s.Depth.IsNull && !s.Read.IsNull && !s.Pages.IsNull && !s.Rows.IsNull) return true;
        s.Failed = true;
        log.Always("AlloyRenderer: the spilled fluids' programs or buffers were REFUSED (logged above) -- none is drawn until the shaders reload");
        return false;
    }

    /// <summary>The frame's fluids, after the decals and ahead of the first surface that folds either in.
    /// <paramref name="can"/> as <see cref="VkDecalPass"/> takes it.</summary>
    private static void VkSpillPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport, bool can, ExtenderLog log)
    {
        if (!Spills.Runs)
        {
            // what the loading hold built for the first hit waits for it
            if (_vkSpill.Dev == vk && (!_vkSpill.Pages.IsNull || !Spills.MayRun)) VkSpillRelease(vk);
            return;
        }
        VkSpillState s = VkSpillOwner(vk);
        s.LiveAt = -1;
        if (_capturing || !VkSpillEnsure(vk, s, log)) return;
        cl.BeginLabel("spills"u8);
        VkSpillCapture(vk, cl, s, c);
        if (s.RowsEdge != Spills.TableEdge) log.Info($"AlloyRenderer: {Spills.Describe()}");
        VkSpillUpload(cl, s);
        if (can) VkSpillDraw(vk, cl, s, c, in vp, viewport[2], viewport[3], log);
        cl.EndLabel();
    }

    /// <summary>The programs, and their pipelines on a worker: built at the first hit they stop the game for a second. Free once
    /// they are asked for.</summary>
    private static void VkPrewarmSpills(VkBackend vk, ExtenderLog log)
    {
        VkSpillState s = VkSpillOwner(vk);
        if (s.Failed || s.Gather.PartFailed || s.Gather.PartProg != null) return;
        s.Cs ??= VkDefOwned(vk, ProgOwned.Spill);
        s.Floor ??= VkGet(vk, ProgId.SpillFloor);
        if (!VkFluidSplashEnsure(vk, s.Gather, log)) return;
        VkColourState c = _vkc;
        VkFluidFxRecord(vk, null, c, s.Gather, s.Gather.PartProg!, RustHost.FluidFxSplash, -1, -1, c.ArenaUsed, 0, 0, RustHost.FluidFxWarmAhead);
        VkFluidFxRecord(vk, null, c, s.Gather, s.Gather.PartProg!, RustHost.FluidFxLate, -1, -1, c.ArenaUsed, 0, 0, RustHost.FluidFxWarmAhead);
        if (Post.FrameGen.V && VkSpillMovesEnsure(vk, s, log))
            VkFluidFxRecord(vk, null, c, s.Gather, s.Moves!, RustHost.FluidFxMoves, -1, -1, c.ArenaUsed, 0, 0, RustHost.FluidFxWarmAhead);
    }

    /// <summary>The next floor asked for, seen from above: its depth goes to the read-back, its steep walls straight over.</summary>
    private static void VkSpillCapture(VkBackend vk, CommandList cl, VkSpillState s, VkColourState c)
    {
        if (s.Flies || !Spills.FloorStands) return;
        if (!s.Asked && !RustHost.SpillAsk(out s.Ask)) return;
        s.Asked = true;
        VkFluidWaterState g = s.Gather;
        CxSpillAsk a = s.Ask;
        const float side = RustHost.SpillSheetSide;
        const int n = RustHost.SpillSheet;
        Span<int> solid = stackalloc int[MeshArena.Formats], cut = stackalloc int[MeshArena.Formats], water = stackalloc int[MeshArena.Formats];
        Span<int> solidAt = stackalloc int[MeshArena.Formats], cutAt = stackalloc int[MeshArena.Formats], waterAt = stackalloc int[MeshArena.Formats];
        solid.Clear(); cut.Clear(); water.Clear();
        bool wall = a.Over != default;
        Vector4 window = wall ? SpillWallWindow(in a) : new Vector4(a.X, a.Y, a.X + side, a.Y + side);
        VkFluidCollectObsWindow(g, window.X, window.Z, window.Y, window.W, out int nOpaque, out int nSolid, out int nTotal, solid, cut, water, sheets: true);
        for (int i = 0; i < nSolid && !wall; i++) VkSpillWalls(s, in a, g.ObsSlotList[i]);
        Matrix4x4 vp = MakeObsOrthoVp(a.X, a.Y, side, a.Top - RustHost.SpillSheetDepth, a.Top);
        if (wall) vp = SpillWallView(a.Origin, a.Over) * vp;
        int* view = stackalloc int[4] { 0, 0, n, n };
        // none there: its meshes are still coming up, or the area is another by now. A floor given back is asked for again
        // while anything waits for it.
        bool drawn = nSolid > 0 && VkFluidObsOrder(vk, cl, g, nOpaque, nSolid, nTotal, solid, cut, water, solidAt, cutAt, waterAt)
                     && VkFluidObsDepth(cl, g, c, s.Floor!, in vp, view, solidAt, nOpaque > 0 ? solid : default, cutAt, nSolid > nOpaque ? cut : default, s.Depth);
        if (!drawn)
        {
            RustHost.SpillFloor(a.Id, default, default);
            s.Asked = false;
            return;
        }
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Depth, new ImageRegion(0, 0, 0, 0), n, n, s.Read, 0));
        s.Flies = true;
        cl.WhenDone(VkSpillLanded, s.Capture);
    }

    /// <summary>The world as a wall sees it: to the right along it, up, and out of it (Rust <c>Frame::local</c>).</summary>
    private static Matrix4x4 SpillWallView(Vector3 origin, Vector2 over)
    {
        var turn = new Matrix4x4(-over.Y, 0f, over.X, 0f, over.X, 0f, over.Y, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 0f, 1f);
        return Matrix4x4.CreateTranslation(-origin) * turn;
    }

    /// <summary>What of the ground the capture of a wall looks over, least corner and greatest: a wall and little behind it.</summary>
    private static Vector4 SpillWallWindow(in CxSpillAsk a)
    {
        const float behind = 1.5f;
        var right = new Vector2(-a.Over.Y, a.Over.X);
        var at = new Vector2(a.Origin.X, a.Origin.Y) + right * a.X + a.Over * a.Top;
        Vector2 b = at + right * RustHost.SpillSheetSide, c = at - a.Over * (RustHost.SpillSheetHead + behind), d = b + c - at;
        Vector2 low = Vector2.Min(Vector2.Min(at, b), Vector2.Min(c, d)), high = Vector2.Max(Vector2.Max(at, b), Vector2.Max(c, d));
        return new Vector4(low, high.X, high.Y);
    }

    private static void VkSpillWalls(VkSpillState s, in CxSpillAsk a, int slot)
    {
        int part = _oDbPart[slot], range = DrawRecipe.Range(_oDbRecipe[slot]);
        if (range < 0 || !MeshArena.CopyRangeMirror(range, ref s.Verts, out int stride, out int verts, ref s.Index, out int index, positionsOnly: true)) return;
        RustHost.SpillWall(in a, s.Verts.AsSpan(0, verts * stride), stride, s.Index.AsSpan(0, index), in SceneDb.PartWorld[part]);
    }

    private static void OnVkSpillLanded(int capture, bool ran)
    {
        VkSpillState s = _vkSpill;
        if (capture != s.Capture || !s.Flies) return;
        s.Flies = s.Asked = false;
        const int n = RustHost.SpillSheet * RustHost.SpillSheet;
        if (s.Land.Length < n) s.Land = new float[n];
        bool read = ran && s.Dev != null && s.Dev.ReadMapped(s.Read, 0, MemoryMarshal.AsBytes(s.Land.AsSpan(0, n)));
        Span<byte> kinds = stackalloc byte[RustHost.SpillKinds * RustHost.SpillKinds];
        if (read && s.Ask.Over == default) Spills.Ground(in s.Ask, s.Land, kinds);
        RustHost.SpillFloor(s.Ask.Id, read ? s.Land.AsSpan(0, n) : default, kinds);
    }

    private static void VkSpillUpload(CommandList cl, VkSpillState s)
    {
        if (s.RowsEdge != Spills.TableEdge)
        {
            s.RowsEdge = Spills.TableEdge;
            Array.Clear(s.Looks);
            for (int i = 0; i < SpillRowsMax && RustHost.SpillRow(i, out CxFluidRow r); i++)
                s.Looks[i] = new SpillLook(new Vector4(r.Colour, r.Opacity), new Vector4(r.Gloss, 0f, 0f, 0f));
            cl.UpdateBuffer(s.Rows, 0, MemoryMarshal.AsBytes(s.Looks.AsSpan()));
        }
        for (int i = 0; i < SpillUploads && RustHost.SpillPage(out CxSpillHead h, s.Cells); i++)
        {
            if (h.Slot >= RustHost.SpillPages) continue;
            s.Heads[h.Slot] = h;
            if (h.Lies != 0)
                cl.UpdateBuffer(s.Pages, (long)h.Slot * RustHost.SpillCells * sizeof(ulong), MemoryMarshal.AsBytes(s.Cells.AsSpan()));
        }
    }

    private static void VkSpillDraw(VkBackend vk, CommandList cl, VkSpillState s, VkColourState c, in Matrix4x4 vp, int w, int h, ExtenderLog log)
    {
        int n = RustHost.SpillView(in vp, _eyePos, new Vector2(DecalLayer.Z0, DecalLayer.Z1), new Vector2(w, h), s.Heads, s.Push, SnowSheetTopM);
        if (n == 0) return;
        VkDecalState d = VkDecalOwner(vk);
        if (!VkDecalEnsure(vk, d, c, w, h, log)) return;
        // no decal cleared it this frame
        if (!d.Live) cl.ClearImage(d.Nrm);
        s.LiveAt = _frameSeq;
        cl.SetPipeline(s.Cs!.Pipe);
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(default,
            [new BufferBinding(SsboSlots.SpillPages, s.Pages), new BufferBinding(SsboSlots.SpillRows, s.Rows)],
            [new ImageBinding(0, c.DepthRead, c.Raw)], [new ImageBinding(0, d.Nrm), new ImageBinding(1, d.Pbr)]));
        for (int i = 0; i < n; i++)
        {
            ref readonly CxSpillPush p = ref s.Push[i];
            cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<CxSpillPush>(in p)));
            cl.Dispatch((p.X1 - p.X0 + SpillGroup - 1) / SpillGroup, (p.Y1 - p.Y0 + SpillGroup - 1) / SpillGroup);
        }
    }

    /// <summary>The parcels in the air over the finished scene, after the water's own splashes; under FSR they wait for its
    /// upscale, as the rain does: a thread a pixel wide and gone from there the next frame smears in the history it keeps.</summary>
    private static void VkSpillFly(VkBackend vk, CommandList cl, VkColourState c, int w, int h, in Matrix4x4 vp, in Matrix4x4 view,
                                   int* viewport, float near, float far, ExtenderLog log)
    {
        VkSpillState s = _vkSpill;
        if (!_capturing) Spills.Sees(in vp);
        if (_capturing || !Spills.Runs || s.Dev != vk || s.Failed) return;
        VkFluidWaterState g = s.Gather;
        int n = g.PartFailed ? 0 : RustHost.SpillDrops(s.Drops);
        (s.Since, s.AskedAt) = ((float)Math.Min(Spills.Clock - s.AskedAt, 0.1), Spills.Clock);
        if (n == 0) return;
        if (g.PartsBuf.IsNull)
            g.PartsBuf = vk.CreateBuffer(new BufferDesc(SpillDropsMax * FluidPartRecordBytes, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "vk spill parcels"));
        if (g.CmdBuf.IsNull)
            g.CmdBuf = vk.CreateBuffer(new BufferDesc(s.Commands.Length * sizeof(uint), BufferUse.Storage | BufferUse.Indirect | BufferUse.CopyDst, MemoryKind.Device, "vk spill parcel draw"));
        if (g.PartsBuf.IsNull || g.CmdBuf.IsNull) { g.PartFailed = true; return; }
        const int head = FluidCmdHeaderBytes / sizeof(uint);
        for (int i = 0; i < n; i++)
        {
            ref readonly CxSpillDrop d = ref s.Drops[i];
            Vector4 look = s.Looks[Math.Min(d.Row, SpillRowsMax - 1)].Colour;
            s.Parts[i] = new SpillPart(new Vector4(d.At, d.Age), new Vector4(d.Speed, 1f),
                                       new Vector4(d.Radius, SpillDropKind, d.Long, BitConverter.UInt32BitsToSingle(SpillTint(look))));
            s.Commands[head + i] = (uint)i;
        }
        (s.Commands[0], s.Commands[1]) = (SpillDropVerts, (uint)n);
        cl.UpdateBuffer(g.PartsBuf, 0, MemoryMarshal.AsBytes(s.Parts.AsSpan(0, n)));
        cl.UpdateBuffer(g.CmdBuf, 0, MemoryMarshal.AsBytes(s.Commands.AsSpan(0, head + n)));
        Matrix4x4 still = vp;
        still.M11 -= PostChain.JitterX * vp.M14; still.M12 -= PostChain.JitterY * vp.M14;
        still.M21 -= PostChain.JitterX * vp.M24; still.M22 -= PostChain.JitterY * vp.M24;
        still.M31 -= PostChain.JitterX * vp.M34; still.M32 -= PostChain.JitterY * vp.M34;
        still.M41 -= PostChain.JitterX * vp.M44; still.M42 -= PostChain.JitterY * vp.M44;
        (s.FlownAt, s.Vp, s.View) = (_frameSeq, still, view);
        if (Weather.DrawsWhere(Fsr.On, PostChain.TaaOn) == Weather.Site.AfterUpscale)
        {
            s.HeldAt = _frameSeq;
            return;
        }
        VkSpillFlown(vk, cl, c, w, h, in vp, in view, viewport, near, far, log);
    }

    /// <summary>The parcels the scene held back, onto <paramref name="into"/> at <paramref name="w"/> by
    /// <paramref name="h"/>: the upscaled frame, or the scene's own when there was no upscale after all.</summary>
    internal static void VkSpillLate(VkBackend vk, CommandList cl, ImageId into, int w, int h, float near, float far, ExtenderLog log)
    {
        VkSpillState s = _vkSpill;
        if (s.HeldAt != _frameSeq || s.Dev != vk || into.IsNull) return;
        s.HeldAt = -1;
        int* full = stackalloc int[4] { 0, 0, w, h };
        VkColourState c = _vkc;
        // the rain's copy of the depth: the water's shares its memory with the velocities, which the glow and the resolves
        // after this still read
        VkCopyDepth(cl, c);
        if (c.DepthRead.IsNull) return;
        cl.ReadImages([c.DepthRead]);
        cl.BeginLabel("spill parcels late"u8);
        VkFluidSplashDraw(vk, cl, c, s.Gather, in s.Vp, in s.View, full, near, far, log, into);
        cl.EndLabel();
    }

    /// <summary>This frame's parcels into <paramref name="vel"/>, <paramref name="w"/> by <paramref name="h"/>, and into the
    /// scene's depth, for frame generation alone and after all that reads either: a parcel crosses many of its own widths in a
    /// frame, and moved with what is behind it, every generated frame shows it where it is not.</summary>
    internal static void VkSpillMotion(VkBackend vk, CommandList cl, ImageId vel, int* viewport, in Matrix4x4 prevVp, float near, float far,
                                       ExtenderLog log)
    {
        VkSpillState s = _vkSpill;
        if (s.Dev != vk || s.FlownAt != _frameSeq || _capturing || vel.IsNull || prevVp == default) return;
        if (!VkSpillMovesEnsure(vk, s, log)) return;
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        int loose = VkSpillMovesBlock(s, in prevVp, viewport, near, far);
        int pass = VkArenaPass();
        if (loose < 0 || pass < 0) return;
        cl.BeginLabel("spill velocity"u8);
        VkFluidFxRecord(vk, cl, c, s.Gather, s.Moves!, RustHost.FluidFxMoves, loose, pass, arena0, viewport[2], viewport[3], late: vel);
        cl.EndLabel();
    }

    /// <summary>The velocity's block, the pass's staged for its size; negative when either has no room.</summary>
    private static int VkSpillMovesBlock(VkSpillState s, in Matrix4x4 prevVp, int* viewport, float near, float far)
    {
        if (!VkFluidCamBasis(in s.View, out Vector3 right, out Vector3 up)) return -1;
        FeatureTerms(viewport[2], viewport[3], out RustAlloyFeatTerms f);
        f.Now = VkFrameNow;
        StagePass(viewport, near, far);
        return VkEffect(s.Moves!, new RustAlloyFluidSplashTerms
        {
            Vp = s.Vp, View = s.View, PrevVp = prevVp, CamRight = right, CamUp = up, NearFar = new Vector2(near, far),
            Size = new Vector2(viewport[2], viewport[3]), Since = s.Since, Cubes = PassCubes, SunMedia = 1f, Has = RustAlloyFluidSplashTerms.Moves,
        }, &f);
    }

    /// <summary>The parcels' velocity program; refused, generated frames move them with what stands behind them this session,
    /// said once.</summary>
    private static bool VkSpillMovesEnsure(VkBackend vk, VkSpillState s, ExtenderLog log)
    {
        if (s.Moves != null || s.MovesFailed) return s.Moves != null;
        s.Moves = VkGet(vk, ProgEffect.SpillMotion);
        if (s.Moves != null && VkRustProg(vk, s.Moves) != 0) return true;
        VkProgFree(vk, s.Moves);
        s.Moves = null;
        s.MovesFailed = true;
        log.Always("AlloyRenderer: the spilled fluids' velocity program was REFUSED (logged above) -- generated frames blur what flies");
        return false;
    }

    /// <summary>The uploaded parcels, read against a copy of the scene's <paramref name="w"/> by <paramref name="h"/> depth.</summary>
    private static void VkSpillFlown(VkBackend vk, CommandList cl, VkColourState c, int w, int h, in Matrix4x4 vp, in Matrix4x4 view,
                                     int* viewport, float near, float far, ExtenderLog log)
    {
        VkWaterState ws = VkWaterOn(vk);
        if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyDepth | RustHost.WaterRead, w, h)) return;
        ws.Ready = true;
        cl.BeginLabel("spill parcels"u8);
        VkFluidSplashDraw(vk, cl, c, _vkSpill.Gather, in vp, in view, viewport, near, far, log);
        cl.EndLabel();
        VkWaterDone();
    }

    /// <summary>A colour and an opacity as <c>unpackUnorm4x8</c> takes them.</summary>
    private static uint SpillTint(Vector4 v)
    {
        static uint Byte(float f) => (uint)(Math.Clamp(f, 0f, 1f) * 255f + 0.5f);
        return Byte(v.X) | Byte(v.Y) << 8 | Byte(v.Z) << 16 | Byte(v.W) << 24;
    }

    /// <summary>The structs both sides lay out, and what the C# side adds to them. Oracle: the Rust and GLSL layouts by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkSpillSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkSpillSelfCheck");
        check.Expect((sizeof(CxSpillAsk), sizeof(CxSpillHead), sizeof(CxSpillDrop), sizeof(CxSpillPush), sizeof(CxFluidRow)) == (36, 44, 40, 96, 92)
                     && (sizeof(CxSpillStruck), sizeof(CxSpillStep)) == (48, 40)
                     && sizeof(SpillLook) == 32 && sizeof(SpillPart) == FluidPartRecordBytes,
            "a free fluid's struct is not laid out as Rust's and the shader's are");
        check.Expect(SpillTint(new Vector4(1f, 0f, 0.5f, 2f)) == 0xFF8000FFu, "a parcel's colour is packed in another order than unpackUnorm4x8 reads");
        check.Expect(ShaderSource.Get("cx_flpart_vs.glsl").Contains($"CX_SPILL_RINGS = {SpillDropVerts / 2};") && ShaderSource.Get("cx_flpart_fs.glsl").Contains("vKind > 5.5"),
            "the splash stages know no parcels of a free fluid");
        check.Expect(RustHost.SpillHit(1, "VWP_m_blood_red", false) && !RustHost.SpillHit(1, "vwp_m_bldspark", false) && RustHost.SpillFresh(0) == 0,
            "the blood of a hit is not known by its effect's model");
        Matrix4x4 eye = Matrix4x4.CreateLookAt(Vector3.Zero, Vector3.UnitY, Vector3.UnitZ) * Matrix4x4.CreatePerspectiveFieldOfView(1f, 1f, 0.1f, 100f);
        check.Expect(Spills.InView(in eye, new Vector3(0f, 10f, 0f)) && Spills.InView(in eye, new Vector3(5.8f, 10f, 0f)) && !Spills.InView(in eye, new Vector3(9f, 10f, 0f))
                     && !Spills.InView(in eye, new Vector3(0f, -10f, 0f)) && !Spills.InView(in eye, new Vector3(0f, 10f, 9f)) && Spills.InView(default, Vector3.Zero),
            "what the camera has in view is not told from what it has not");
        uint fist = DbId.Make(2, 1).Value;
        RustHost.SpillSmear(fist);
        check.Expect(!RustHost.SpillDrew(out _, out _) && RustHost.SpillBlade(0, out _) == 0, "a weapon is bloody before anybody was struck");
        ReadOnlySpan<byte> table = "2DA V2.0\n\n   Model Liters Colour\n0  fx_check 0.5 0xFF0000\n"u8;
        check.Expect(RustHost.SpillTable(table) == 1 && RustHost.SpillRow(0, out CxFluidRow r) && r.Liters == 0.5f && r.Colour == Vector3.UnitX,
            "a row of cx_fluids.2da does not cross as written");
        uint obj = DbId.Make(1, 1).Value;
        check.Expect(RustHost.SpillMint(obj, "FX_check") && !RustHost.SpillMint(obj + 1, "plc_chair") && RustHost.SpillSource(0) == obj,
            "an object is not known by its model");
        check.Expect(RustHost.SpillSet(obj, "CxFluidLiters", "2") && !RustHost.SpillSet(obj, "CxBuoyancy", "1"), "a script's liters are not the fluids'");
        RustHost.SpillDied(obj);
        check.Expect(RustHost.SpillSource(0) == 0 && RustHost.SpillTable(default) == 0, "a fluid outlives its object, or its table");
    }
}
