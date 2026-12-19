using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The fluid effects' golden fixture: the camera half a metre under a pool's surface looking along the Y axis,
/// over a scene colour cleared to <see cref="FluidFxFixtureGround"/> and a depth cleared to the far plane. Two frames,
/// each recorded the way the live frame records it: the underwater lens (<see cref="VkFluidUnderwaterPass"/>) over the
/// whole frame, then the splash particles (<see cref="VkFluidSplashPass"/>): one of each kind three metres ahead, drawn
/// from a live list the fixture lays; then the fluid water and the waterfalls (<see cref="VkFluidWaterDraws"/>): quads
/// three to four metres ahead, drawn as the live selection hands them over (two draws of one state apart, a draw of
/// another, then two waterfall curtains, one alpha-masked). Each frame's scene colour and reactive mask are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int FluidFxFixtureSide = 32;

    /// <summary>The scene colour under the effects: a mid grey, so both the lens's absorption and the particles show.</summary>
    internal static readonly Vector4 FluidFxFixtureGround = new(0.25f, 0.25f, 0.25f, 1f);

    /// <summary>The pool's surface height and the camera's place under it, in metres.</summary>
    private const float FluidFxFixtureWaterZ = 2f;
    private static readonly Vector3 FluidFxFixtureEye = new(16f, 16f, 1.5f);

    /// <summary>The splash particles the fixture lays: one of each kind (droplet, plume, puddle, ring, foam wash).</summary>
    private const int FluidFxFixtureParts = 5;

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel) and the mask.</summary>
    internal sealed class FluidFxFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[FluidFxFixtureSide * FluidFxFixtureSide];
        public readonly byte[] React = new byte[FluidFxFixtureSide * FluidFxFixtureSide];
    }

    /// <summary>The lens's frame and the splashes' frame. Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static (FluidFxFixtureFrame Lens, FluidFxFixtureFrame Splash, FluidFxFixtureFrame Water)? VkFluidFxFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = FluidFxFixtureSide;
        const float near = 0.25f, far = 200f;
        if (_capturing) { why = "a capture is running"; return null; }
        bool wasEnabled = Water.Enabled.V, wasFluid = Water.Fluid.V, wasSplashes = Water.Splashes.V, wasWetLens = Water.WetLens.V;
        VkFluidWaterState live = _vkFluid;
        var s = new VkFluidWaterState { Dev = vk };
        VkColourState c = _vkc;
        Matrix4x4 wasInvVp = c.MainInvVp;
        float wasNow = c.FrameNow;
        Vector3 wasEye = _eyePos;
        VkWaterState ws = VkWaterOn(vk);
        Matrix4x4 wasView = ws.View, wasProj = ws.Proj;
        ImageId wasReact = c.React, react = default;
        BufferId rb = default;
        int capWas = _recOwnCap;
        bool placed = false;
        try
        {
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            Water.Splashes.SetTransient(true);
            Water.WetLens.SetTransient(true);
            FluidWater.Reset();
            FluidWater.SetWaterBoxes([new FluidWaterBox { MinX = 0f, MaxX = 32f, MinY = 0f, MaxY = 32f, WaterZ = FluidFxFixtureWaterZ }]);
            FluidWater.UpdateCamera(FluidFxFixtureEye, near, MathF.PI / 2f, 0.1f);
            if (!FluidWater.CameraUnderwaterActive) { why = "the camera did not read as under water"; return null; }
            _vkFluid = s;
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            // the frame's mask is no copy source: the fixture's own stands in for it, read back like the scene colour
            wasReact = c.React;
            react = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                                 "golden fluid reactive"));
            if (react.IsNull) { why = "the fixture's mask was refused"; return null; }
            c.React = react;
            Matrix4x4 view = Matrix4x4.CreateLookAt(FluidFxFixtureEye, FluidFxFixtureEye + new Vector3(0f, 8f, 0f), Vector3.UnitZ);
            Matrix4x4 proj = WorldDepth.Fold(Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, near, far));
            Matrix4x4 vp = view * proj;
            if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp)) { why = "the view did not invert"; return null; }
            c.MainInvVp = invVp;
            c.FrameNow = 2f;
            _eyePos = FluidFxFixtureEye;
            s.PartCs = VkDefBuild(vk, FluidWater.ShdPartCs, null, "golden fluid particles cs", log);
            s.PartsBuf = vk.CreateBuffer(new BufferDesc((long)FluidFxFixtureParts * FluidPartRecordBytes, BufferUse.Storage,
                                                        MemoryKind.Device, "golden fluid particles"));
            s.CmdBuf = vk.CreateBuffer(new BufferDesc(FluidCmdHeaderBytes + (long)FluidFxFixtureParts * sizeof(uint),
                                                      BufferUse.Storage | BufferUse.Indirect, MemoryKind.Device, "golden fluid cmd"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 9, BufferUse.CopyDst, MemoryKind.Readback, "golden fluid readback"));
            if (s.PartCs == null || s.PartsBuf.IsNull || s.CmdBuf.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            int* viewport = stackalloc int[4] { 0, 0, n, n };

            var lens = new FluidFxFixtureFrame();
            var cl = new CommandList("golden fluid lens", 1 << 21, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            FluidFxFixtureClear(cl, c);
            VkFluidUnderwaterPass(vk, cl, c, n, n, in view, viewport, near, far, log);
            if (s.UnderProg == null) { why = "the lens's stage was refused"; return null; }
            if (!FluidFxFixtureRead(vk, cl, c, rb, lens, log)) { why = "the lens's readback was refused"; return null; }

            var splash = new FluidFxFixtureFrame();
            cl = new CommandList("golden fluid splash", 1 << 21, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            FluidFxFixtureClear(cl, c);
            FluidFxFixtureLay(cl, s);
            if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyDepth | RustHost.WaterRead, n, n)) { why = "the snapshot was refused"; return null; }
            ws.Ready = true;
            VkFluidSplashPass(vk, cl, c, in vp, in view, viewport, near, far, log);
            VkWaterDone();
            if (s.PartProg == null) { why = "the splashes' stage was refused"; return null; }
            if (!FluidFxFixtureRead(vk, cl, c, rb, splash, log)) { why = "the splashes' readback was refused"; return null; }

            var water = new FluidFxFixtureFrame();
            if (!VkFluidWaterProgramEnsure(vk, log) || s.WaterProg is not { } wp) { why = "the fluid water's stage was refused"; return null; }
            Span<float> verts = stackalloc float[FluidFxFixtureQuads * 6 * 9];
            FluidFxFixtureQuads6(verts);
            s.SubdivVbo = vk.CreateBuffer(new BufferDesc(verts.Length * sizeof(float), BufferUse.Vertex, MemoryKind.Device,
                                                         "golden fluid subdiv"));
            if (s.SubdivVbo.IsNull || !vk.Upload(s.SubdivVbo, 0, MemoryMarshal.AsBytes(verts))) { why = "the quads were refused"; return null; }
            _recOwnCap = Math.Max(_recOwnCap, FluidFxFixtureSlot + 1);
            placed = PlaceFixture(FluidFxFixtureSlot, 0, 0, Matrix4x4.Identity);
            if (!placed) { why = $"slot {FluidFxFixtureSlot} is taken"; return null; }
            WorldFixtureRecord(FluidFxFixtureSlot, 0, Matrix4x4.Identity, 0);
            cl = new CommandList("golden fluid water", 1 << 21, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            FluidFxFixtureClear(cl, c);
            (ws.View, ws.Proj) = (view, proj);
            if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyColour | RustHost.WaterCopyDepth | RustHost.WaterRead, n, n))
            {
                why = "the water's snapshot was refused";
                return null;
            }
            ws.Ready = true;
            Span<FluidDraw> draws = stackalloc FluidDraw[5];
            FluidFxFixtureDraws(draws, new ImageBinding(TextureSlots.FluidFlowMap, ws.Col, ws.Snap));
            VkFluidWaterDraws(vk, cl, c, s, wp, in vp, viewport, near, far, draws[..3], falls: false, log);
            if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyColour | RustHost.WaterCopyDepth | RustHost.WaterRead, n, n))
            {
                why = "the waterfalls' snapshot was refused";
                return null;
            }
            FluidFxFixtureDraws(draws, new ImageBinding(TextureSlots.FluidFlowMap, ws.Col, ws.Snap));
            VkFluidWaterDraws(vk, cl, c, s, wp, in vp, viewport, near, far, draws[3..], falls: true, log);
            VkWaterDone();
            if (!FluidFxFixtureRead(vk, cl, c, rb, water, log)) { why = "the water's readback was refused"; return null; }
            return (lens, splash, water);
        }
        finally
        {
            vk.WaitSubmitted();
            if (!react.IsNull) c.React = wasReact;
            vk.Destroy(rb); vk.Destroy(react);
            if (placed) ClearFixture(FluidFxFixtureSlot);
            _recOwnCap = capWas;
            VkFluidWaterDropPrograms(vk);
            VkFluidWaterRelease(vk);
            _vkFluid = live;
            c.MainInvVp = wasInvVp;
            c.FrameNow = wasNow;
            _eyePos = wasEye;
            (ws.View, ws.Proj) = (wasView, wasProj);
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.Splashes.SetTransient(wasSplashes);
            Water.WetLens.SetTransient(wasWetLens);
            FluidWater.Reset();
            c.DirtyAll = true;
        }
    }

    /// <summary>The quads the fluid water and the waterfalls draw, six vertices each.</summary>
    private const int FluidFxFixtureQuads = 5;

    /// <summary>The owned slot whose record places the quads (where they stand), clear of the other fixtures'.</summary>
    private const int FluidFxFixtureSlot = 1250;

    /// <summary>The quads facing the camera: three of water three metres ahead (the middle one's second triangle wound
    /// the other way, so a culled draw drops it), a curtain a metre behind them and one half a metre before.</summary>
    private static void FluidFxFixtureQuads6(Span<float> v)
    {
        // x from, x to, y, z from, z to, the second triangle reversed
        ReadOnlySpan<float> quads =
        [
            14.0f, 15.2f, 19f, 0.8f, 2.2f, 0f,
            16.8f, 18.0f, 19f, 0.8f, 2.2f, 1f,
            15.4f, 16.6f, 19f, 0.6f, 2.0f, 0f,
            14.6f, 16.0f, 20f, 1.0f, 2.6f, 0f,
            16.2f, 17.6f, 18.5f, 0.4f, 1.8f, 0f,
        ];
        int k = 0;
        for (int q = 0; q < FluidFxFixtureQuads; q++)
        {
            ReadOnlySpan<float> d = quads.Slice(q * 6, 6);
            ReadOnlySpan<int> corners = d[5] > 0f ? [0, 1, 2, 0, 3, 2] : [0, 1, 2, 0, 2, 3];
            foreach (int corner in corners)
            {
                float u = corner is 1 or 2 ? 1f : 0f, t = corner is 2 or 3 ? 1f : 0f;
                v[k++] = d[0] + (d[1] - d[0]) * u; v[k++] = d[2]; v[k++] = d[3] + (d[4] - d[3]) * t;
                v[k++] = u; v[k++] = t;
                v[k++] = 0f; v[k++] = -1f; v[k++] = 0f;
                v[k++] = FluidFxFixtureSlot;
            }
        }
    }

    /// <summary>The draws as the selection hands them over: two of one state with another's draw between them, then
    /// another state blended, culled and flow-mapped by <paramref name="flow"/>; then the two waterfall curtains, the
    /// first alpha-masked by <paramref name="flow"/>.</summary>
    private static void FluidFxFixtureDraws(Span<FluidDraw> d, ImageBinding flow)
    {
        var still = new FluidDraw
        {
            First = 0, Count = 6, Cull = CullMode.None, Flow = new Vector4(0.3f, 0.1f, 0.5f, 0f), Tune = new Vector4(1f, 1f, 0f, 0f),
        };
        d[0] = still;
        d[1] = still with { First = 12 };
        d[2] = new FluidDraw
        {
            First = 6, Count = 6, Blend = 1 + 0 * 8 + 1, Cull = CullMode.Back, FlowMap = flow,
            Flow = new Vector4(0.2f, 0.7f, 1f, 1f), Tune = new Vector4(1f, 1f, 0.5f, 1f),
        };
        d[3] = new FluidDraw
        {
            First = 18, Count = 6, Cull = CullMode.None, FlowMap = flow, Flow = new Vector4(0f, 0f, 0.8f, 1f), Tune = new Vector4(1f, 1f, 0f, 0f),
        };
        d[4] = d[3] with { First = 24, FlowMap = default, Flow = new Vector4(0f, 0f, 0.8f, 0f) };
    }

    /// <summary>The scene colour, the mask and the depth cleared.</summary>
    private static void FluidFxFixtureClear(CommandList cl, VkColourState c)
    {
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, FluidFxFixtureGround),
                                               new(c.React, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(c.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.EndRenderPass();
        c.Snapshot.Wrote();
    }

    /// <summary>One particle of each kind across the view three metres ahead, mid-flight, and the live list and indirect
    /// command that draw them all.</summary>
    private static void FluidFxFixtureLay(CommandList cl, VkFluidWaterState s)
    {
        Span<Vector4> parts = stackalloc Vector4[FluidFxFixtureParts * 3];
        int k = 0;
        for (int i = 0; i < FluidFxFixtureParts; i++)
        {
            Vector3 eye = FluidFxFixtureEye;
            parts[k++] = new Vector4(eye.X - 1f + 0.5f * i, eye.Y + 3f, eye.Z + 0.1f * (i & 1), 0.25f);
            parts[k++] = new Vector4(0.4f, 0.1f, 0.6f, 1f);
            parts[k++] = new Vector4(0.3f, i, 0.2f * i, eye.Z - 0.5f);
        }
        cl.UpdateBuffer(s.PartsBuf, 0, MemoryMarshal.AsBytes(parts));
        Span<uint> cmd = stackalloc uint[FluidCmdHeaderBytes / sizeof(uint) + FluidFxFixtureParts];
        cmd.Clear();
        cmd[0] = 4u;
        cmd[1] = FluidFxFixtureParts;
        cmd[5] = FluidFxFixtureParts;
        for (int i = 0; i < FluidFxFixtureParts; i++) cmd[FluidCmdHeaderBytes / sizeof(uint) + i] = (uint)i;
        cl.UpdateBuffer(s.CmdBuf, 0, MemoryMarshal.AsBytes(cmd));
    }

    /// <summary>The scene colour and the mask copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool FluidFxFixtureRead(VkBackend vk, CommandList cl, VkColourState c, BufferId rb, FluidFxFixtureFrame f, ExtenderLog log)
    {
        const int n = FluidFxFixtureSide;
        long px = (long)n * n;
        cl.CopyImageToBuffer(new CopyToBufferCmd(c.Hdr, new ImageRegion(0, 0, 0, 0), n, n, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(c.React, new ImageRegion(0, 0, 0, 0), n, n, rb, px * 8));
        var bytes = new byte[px * 9];
        if (!vk.Submit(cl)) { log.Always($"golden fluid: submit refused: {vk.LastFault}"); return false; }
        if (!vk.ReadBack(rb, bytes)) { log.Always("golden fluid: readback refused"); return false; }
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        bytes.AsSpan((int)px * 8, (int)px).CopyTo(f.React);
        return true;
    }
}
