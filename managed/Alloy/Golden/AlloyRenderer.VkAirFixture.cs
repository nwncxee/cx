using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The air golden's fixture: one frame of the air pass over flat ground, recorded the way the live pass
/// records it (<see cref="VkAirRecord"/>) -- a field of dust and mist one metre deep over a level floor, marched at a
/// quarter of the frame and lifted onto the scene colour, then a wind ribbon across the view and a row of air
/// particles of every kind ahead of the camera -- over a scene depth cleared to the far plane. The camera stands
/// above the floor looking along the Y axis, over a scene colour cleared to <see cref="AirFixtureGround"/>. The scene
/// colour and the reactive mask are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int AirFixtureSide = 32;

    /// <summary>The scene colour the air lands on: a mid grey, so the dust's extinction and the particles' cover both
    /// show in an unlit fixture.</summary>
    internal static readonly Vector4 AirFixtureGround = new(0.25f, 0.25f, 0.25f, 1f);

    /// <summary>The clock the fixture's particles move on, in seconds.</summary>
    private const float AirFixtureNow = 2f;

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel) and the mask.</summary>
    internal sealed class AirFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[AirFixtureSide * AirFixtureSide];
        public readonly byte[] React = new byte[AirFixtureSide * AirFixtureSide];
    }

    /// <summary>The fixture recorded with the air pass's own stages. Null (with <paramref name="why"/>) when a step was
    /// refused.</summary>
    internal static AirFixtureFrame? VkAirFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = AirFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkAirState { Dev = vk };
        ImageId react = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            s.Def = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform, MemoryKind.Upload,
                                                   "golden air deferred block"));
            if (s.Def.IsNull || !VkAirEnsureDust(vk, s, n, n, log)
                || !VkAirEnsureGfx(vk, s.Ribbons, AirScene.RibbonVs, AirScene.RibbonFs, "vk air ribbons", log)
                || !VkAirEnsureGfx(vk, s.Parts, AirScene.PartVs, AirScene.PartFs, "vk air particles", log))
            { why = "an air stage was refused"; return null; }
            react = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                                 "golden air reactive"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 9, BufferUse.CopyDst, MemoryKind.Readback, "golden air readback"));
            if (react.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            var cl = new CommandList("golden air frame", 3 * GroundMist.PackedBytes, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            if (!AirFixtureRecord(cl, s, react, log)) { why = "the recording was refused"; return null; }
            var f = new AirFixtureFrame();
            if (!AirFixtureRead(vk, cl, react, rb, f)) { why = "the readback was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            vk.Destroy(react); vk.Destroy(rb);
            VkAirFixtureFree(vk, s);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The scene colour, the mask and the depth cleared; the field, the ribbon and the particles laid; then the
    /// air pass.</summary>
    private static bool AirFixtureRecord(CommandList cl, VkAirState s, ImageId react, ExtenderLog log)
    {
        const int n = AirFixtureSide;
        VkColourState c = _vkc;
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, AirFixtureGround),
                                               new(react, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(c.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.EndRenderPass();
        c.Snapshot.Wrote();
        AirFixtureField(s.AirBytes);
        cl.UpdateBuffer(s.Air, 0, s.AirBytes);
        int ribbons = AirFixtureRibbon(s.RibbonData), parts = AirFixtureParts(s.PartData);

        Vector3 eye = new(0f, -6f, 2.5f);
        Matrix4x4 view = Matrix4x4.CreateLookAt(eye, new Vector3(0f, 4f, 0.5f), Vector3.UnitZ);
        Matrix4x4 proj = WorldDepth.Fold(Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 0.5f, 200f));
        if (!Matrix4x4.Invert(view * proj, out Matrix4x4 invVp)) return false;
        var blk = new DeferredBlock
        {
            Rect = new Int4(0, 0, n, n), InvVp = invVp, Proj = proj, View = view, EyePos = eye, LightCount = 0,
            Tiles = VkDefTiles(Lighting.DeferredTiles.V, false, 0), ShSize = default, ShRes = 0,
        };
        var windDir = new Vector4(1f, 0f, 1f, 0f);
        int* viewport = stackalloc int[4] { 0, 0, n, n };
        // the dust unclipped and the particles on a fixed clock, so the frame hashes the same on every run
        return VkAirRecord(cl, s, c, react, true, ribbons, parts, in blk, in windDir, Vector4.Zero, AirFixtureNow, in view, in proj,
                           viewport, 0.5f, 200f, out bool laid) && laid;
    }

    /// <summary>A level floor at height 0 under the whole field, holding dust to 1.5 m and mist to 1 m, with no wind
    /// and every column far inside its floor.</summary>
    private static void AirFixtureField(Span<byte> into)
    {
        into.Clear();
        const int side = GroundMist.Side;
        MemoryMarshal.Write(into, new Vector4(-side / 2, -side / 2, side, 1f));
        MemoryMarshal.Write(into[GroundMist.SlabAt..], new Vector4(-1f, 3f, 0f, 1f));
        Span<Vector4> cells = MemoryMarshal.Cast<byte, Vector4>(into[GroundMist.Head..GroundMist.PlanesAt]);
        cells.Fill(new Vector4(0f, 0.5f, 0.8f, 1.5f));
        Span<Vector4> planes = MemoryMarshal.Cast<byte, Vector4>(into[GroundMist.PlanesAt..GroundMist.PackedBytes]);
        planes.Fill(new Vector4(0f, 0f, 50f, 0f));
    }

    /// <summary>One half-metre ribbon across the view three metres ahead, 0.8 m up; the ribbons it lays.</summary>
    private static int AirFixtureRibbon(Span<AirRibbonSeg> into)
    {
        for (int i = 0; i < AirScene.RibbonSegs; i++)
        {
            float t = i / (float)(AirScene.RibbonSegs - 1);
            into[i] = new AirRibbonSeg
            {
                PosWidth = new Vector4(-3f + 6f * t, 3f, 0.8f + 0.3f * MathF.Sin(t * MathF.PI), 0.5f),
                TanAlpha = new Vector4(1f, 0f, 0f, 0.6f),
            };
        }
        return 1;
    }

    /// <summary>A row of particles two metres ahead, one of each kind and a second row of motes; the records laid.</summary>
    private static int AirFixtureParts(Span<AirPartRec> into)
    {
        int k = 0;
        for (int i = 0; i < 10; i++)
        {
            float x = -2.25f + 0.5f * i;
            into[k++] = new AirPartRec
            {
                PosSize = new Vector4(x, 2f, 1.2f + 0.2f * (i & 1), 0.6f),
                VelKind = new Vector4(0.5f, 0.1f, 0f, i % 5),
                TintAlpha = new Vector4(0.9f, 0.8f, 0.6f, 0.8f),
                RotPhase = new Vector4(0.3f * i, 0.2f * i, 0.17f * i, 0.1f),
            };
        }
        return k;
    }

    /// <summary>The scene colour and the mask copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool AirFixtureRead(VkBackend vk, CommandList cl, ImageId react, BufferId rb, AirFixtureFrame f)
    {
        const int n = AirFixtureSide;
        VkColourState s = _vkc;
        long px = (long)n * n;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), n, n, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(react, new ImageRegion(0, 0, 0, 0), n, n, rb, px * 8));
        var bytes = new byte[px * 9];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) return false;
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        bytes.AsSpan((int)px * 8, (int)px).CopyTo(f.React);
        return true;
    }

    /// <summary>Everything the fixture's own air state holds: its stages, buffers, images and sampler. Rust's march goes
    /// with it, so a live pass on this device loads its own again.</summary>
    private static void VkAirFixtureFree(VkBackend vk, VkAirState s)
    {
        VkDefStageFree(vk, ref s.Dust);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassAir);
        VkProgFree(vk, s.DustUpProg);
        foreach (VkAirGfxSlot g in (ReadOnlySpan<VkAirGfxSlot>)[s.Ribbons, s.Parts])
        {
            VkProgFree(vk, g.Prog);
            vk.Destroy(g.Buf);
        }
        vk.Destroy(s.Air); vk.Destroy(s.Def);
        vk.Destroy(s.DustLo); vk.Destroy(s.DustDepth); vk.Destroy(s.AirNoise);
        vk.Destroy(s.AirNoiseSamp);
    }
}
