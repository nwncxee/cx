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
/// from a live list the fixture lays. Each frame's scene colour and reactive mask are read back.</summary>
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
    internal static (FluidFxFixtureFrame Lens, FluidFxFixtureFrame Splash)? VkFluidFxFixture(VkBackend vk, ExtenderLog log, out string why)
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
        ImageId wasReact = c.React, react = default;
        BufferId rb = default;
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
            if (s.UnderPipe.IsNull && s.UnderProg == null) { why = "the lens's stage was refused"; return null; }
            if (!FluidFxFixtureRead(vk, cl, c, rb, lens, log)) { why = "the lens's readback was refused"; return null; }

            var splash = new FluidFxFixtureFrame();
            cl = new CommandList("golden fluid splash", 1 << 21, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            FluidFxFixtureClear(cl, c);
            FluidFxFixtureLay(cl, s);
            VkWaterState ws = VkWaterOn(vk);
            if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyDepth | RustHost.WaterRead, n, n)) { why = "the snapshot was refused"; return null; }
            ws.Ready = true;
            VkFluidSplashPass(vk, cl, c, in vp, in view, viewport, near, far, log);
            VkWaterDone();
            if (s.PartProg == null) { why = "the splashes' stage was refused"; return null; }
            if (!FluidFxFixtureRead(vk, cl, c, rb, splash, log)) { why = "the splashes' readback was refused"; return null; }
            return (lens, splash);
        }
        finally
        {
            vk.WaitSubmitted();
            if (!react.IsNull) c.React = wasReact;
            vk.Destroy(rb); vk.Destroy(react);
            VkFluidWaterDropPrograms(vk);
            VkFluidWaterRelease(vk);
            _vkFluid = live;
            c.MainInvVp = wasInvVp;
            c.FrameNow = wasNow;
            _eyePos = wasEye;
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.Splashes.SetTransient(wasSplashes);
            Water.WetLens.SetTransient(wasWetLens);
            FluidWater.Reset();
            c.DirtyAll = true;
        }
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
