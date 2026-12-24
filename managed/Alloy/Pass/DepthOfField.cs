using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Depth of field on the Vulkan frame: AMD's effect on the HDR image, ahead of bloom and the resolve, so a lamp blurs at its
/// real brightness and the interface stays sharp. The focus follows the stock <c>inc_postpr_dof</c>'s rules, and the blur
/// grows in metres past the sharp band as the stock shader's does. It reads no history. The focus, its output image and
/// its depth reads are Rust's (<c>cx_alloy::dof</c>); this keeps the setting, the session's refusal and the device check.
/// </summary>
internal static unsafe partial class DepthOfField
{
    /// <summary>The frame's focus inputs, in the stock shader's terms: the camera, and the depths read under the mouse and ahead of it.</summary>
    internal readonly record struct Scene(float CamDist, float PitchDeg, bool Dialog, bool Cutscene, float MouseDepth,
                                          float AheadU, float AheadL, float AheadR);

    /// <summary>The sharp band in metres, and the distance the blur is measured against.</summary>
    internal readonly record struct Band(float Near, float Far, float Reference);

    /// <summary>The blur's limit as a fraction of the frame's height, which AMD halves for its half-size pixels: the stock
    /// shader's cap of confusion at 1 (<c>cx_core::alloy::pass::dof::COC_LIMIT_FACTOR</c>, which the sky's blur reads here).</summary>
    internal const float CocLimitFactor = 2f * 0.5f * 0.866f * 5f / 1080f;
    /// <summary>Rounds of the no-room protocol a record or a read may take, as the other Rust passes allow.</summary>
    private const int MaxRounds = 72;

    /// <summary>What the shim holds: the session's refusal, and the device and buffer a focus read lands in. The focus,
    /// the output image and the reads are Rust's (<c>cx_alloy::dof</c>). Replaced whole on context loss.</summary>
    private sealed class DofState
    {
        public VkBackend? Dev;
        public string? Refused;
        public BufferId Read;
    }

    private static DofState _s = new();

    /// <summary>World edge, or a camera cut: the next frame takes its focus whole.</summary>
    internal static void Revoke() => RustHost.cxrs_alloy_dof_revoke();

    /// <summary>Context loss: the session's refusal, the focus and its reads start over.</summary>
    internal static void Forget()
    {
        _s = new DofState();
        RustHost.cxrs_alloy_dof_reset();
    }

    private static RustAlloyDofScene Mirror(in Scene s) => new()
    {
        CamDist = s.CamDist, PitchDeg = s.PitchDeg, MouseDepth = s.MouseDepth, AheadU = s.AheadU, AheadL = s.AheadL, AheadR = s.AheadR,
        Dialog = s.Dialog ? (byte)1 : (byte)0, Cutscene = s.Cutscene ? (byte)1 : (byte)0,
    };

    /// <summary>The focus the stock rules give for this frame under the <c>dof</c> settings (Rust's
    /// <c>cx_core::alloy::pass::dof::focus</c>). With <see cref="Dof.NeverBlur"/> the band covers the character's true
    /// distance, where stock's covers the distance it offsets for the view.</summary>
    internal static Band Focus(in Scene s)
    {
        RustAlloyDofScene m = Mirror(in s);
        Band b = default;
        RustHost.cxrs_alloy_dof_focus(&m, (float*)&b);
        return b;
    }

    /// <summary>The focus a step of <paramref name="dt"/> seconds nearer <paramref name="target"/>, so a far move never jumps.</summary>
    internal static Band Ease(in Band cur, in Band target, float dt)
    {
        (Band c, Band t, Band b) = (cur, target, default);
        RustHost.cxrs_alloy_dof_ease((float*)&c, (float*)&t, dt, (float*)&b);
        return b;
    }

    /// <summary>Does the frame draw the effect? The setting is on, or photo mode's picture has a blur of its own that no
    /// server's setting forbids, and nothing refused it.</summary>
    internal static bool Wanted => (Dof.Enabled.V || !Dof.Enabled.Enforced && PhotoPicture.Blurs) && _s.Refused == null;

    /// <summary>Stand the effect down for the session: <paramref name="why"/> said once, on cx.log and on the panel.</summary>
    internal static void Refuse(string why, ExtenderLog log)
    {
        if (_s.Refused != null) return;
        _s.Refused = why;
        log.Always($"DepthOfField: OFF for the session -- {why}. The frame draws with no blur.");
    }

    /// <summary>The <c>dof</c> panel's line: why the effect is off for the session, or empty.</summary>
    internal static string PanelLine() => _s.Refused == null ? "" : $"Depth of field is off for this session: {_s.Refused}.";

    /// <summary>One dispatch in AMD's terms from Alloy's under <see cref="Dof.Amount"/>, with optional UV jitter offset when
    /// depth is jittered relative to colour.</summary>
    internal static DofCmd Command(ImageId color, ImageId depth, ImageId output, in Band band, int height, float near, float far,
                                   Vector2 jitterUv = default)
    {
        (Band b, DofCmd cmd) = (band, default);
        RustHost.cxrs_alloy_dof_command(color.Value, depth.Value, output.Value, (float*)&b, height, near, far, jitterUv.X, jitterUv.Y, &cmd);
        return cmd;
    }

    private static RustAlloyDofFrame Frame(ImageId color, ImageId depth, int w, int h, float near, float far, in Scene s)
        => new() { Color = color.Value, Depth = depth.Value, W = w, H = h, Near = near, Far = far, Scene = Mirror(in s) };

    /// <summary>The effect on this frame of <paramref name="w"/> x <paramref name="h"/>, when it is wanted:
    /// <paramref name="hdr"/> becomes the image it wrote, and <paramref name="cmd"/> holds the dispatch's resolved terms.
    /// A refusal stands it down for the session. True when DoF recorded a dispatch.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, ref ImageId hdr, ImageId depth, int w, int h, in Scene s, float dt,
                                float near, float far, ExtenderLog log, out DofCmd cmd, Vector2 jitterUv = default)
        => Record(vk, cl, ref hdr, depth, w, h, in s, dt, near, far, log, out cmd, jitterUv, landed: false);

    /// <summary>Convenience overload when the caller does not need the recorded <see cref="DofCmd"/>.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, ref ImageId hdr, ImageId depth, int w, int h, in Scene s, float dt,
                                float near, float far, ExtenderLog log, Vector2 jitterUv = default)
        => Record(vk, cl, ref hdr, depth, w, h, in s, dt, near, far, log, out _, jitterUv, landed: false);

    /// <summary>The live frame's record: the focus takes the depths the last <see cref="AskDepths"/> brought back in place
    /// of <paramref name="s"/>'s.</summary>
    internal static bool RecordLanded(VkBackend vk, CommandList cl, ref ImageId hdr, ImageId depth, int w, int h, in Scene s, float dt,
                                      float near, float far, ExtenderLog log, out DofCmd cmd, Vector2 jitterUv)
        => Record(vk, cl, ref hdr, depth, w, h, in s, dt, near, far, log, out cmd, jitterUv, landed: true);

    private static bool Record(VkBackend vk, CommandList cl, ref ImageId hdr, ImageId depth, int w, int h, in Scene s, float dt,
                               float near, float far, ExtenderLog log, out DofCmd cmd, Vector2 jitterUv, bool landed)
    {
        cmd = default;
        if (!Wanted) return false;
        if (vk.DofReady(w, h) is string why) { if (why != VkBackend.Settling) Refuse(why, log); return false; }
        RustAlloyDofFrame f = Frame(hdr, depth, w, h, near, far, in s);
        (f.Dt, f.JitterU, f.JitterV, f.Landed) = (dt, jitterUv.X, jitterUv.Y, landed ? (byte)1 : (byte)0);
        RustAlloyDofOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_dof_record(vk.Handle, &f, &o);
            if (o.Status != RustHost.PassNeedRoom || !vk.MakeRoom((long)w * h * 8, ref evictions, ref lastTry)) break;
        }
        if (o.Status == RustHost.PassFailed)
            Refuse(o.Why == RustHost.DofWhyOutput ? $"its {w}x{h} output image was refused (logged above)" : "its dispatch did not record", log);
        if (o.Status != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        cmd = o.Cmd;
        hdr = o.Cmd.Output;
        return true;
    }

    private static readonly Action<int, bool> ReadLanded = OnReadLanded;

    /// <summary>Copy out the depths the Mouse or Dynamic focus reads, landing a frame or more later with no wait: one read in flight
    /// at a time. The mouse is in rows from the bottom, as the frame's rows run, on the <paramref name="dw"/> x <paramref name="dh"/>
    /// display; depth is <paramref name="rw"/> x <paramref name="rh"/>. Off those focus types, or in a conversation, nothing is read.</summary>
    internal static void AskDepths(VkBackend vk, CommandList cl, ImageId depth, int dw, int dh, int rw, int rh, in Scene s, int mouseX, int mouseY, float near, float far, ExtenderLog log)
    {
        RustAlloyDofFrame f = Frame(default, depth, 0, 0, near, far, in s);
        (f.MouseX, f.MouseY, f.DisplayW, f.DisplayH, f.DepthW, f.DepthH) = (mouseX, mouseY, dw, dh, rw, rh);
        RustAlloyDofOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_dof_ask(vk.Handle, &f, &o);
            if (o.Status != RustHost.PassNeedRoom || !vk.MakeRoom(64 << 10, ref evictions, ref lastTry)) break;
        }
        if (o.Status == RustHost.PassFailed)
            Refuse(o.Why == RustHost.DofWhyRead ? "its focus read-back buffer was refused (logged above)" : "its focus read did not record", log);
        if (o.Status != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        (_s.Dev, _s.Read) = (vk, new BufferId(o.Read));
        cl.WhenDone(ReadLanded, o.Ticket);
    }

    /// <summary>A read landed: its three depths handed to Rust, which takes them as metres for the next frame's focus. A reader
    /// may find the state replaced; Rust drops a read it no longer waits on.</summary>
    private static void OnReadLanded(int ticket, bool ran)
    {
        DofState d = _s;
        Span<float> got = stackalloc float[3];
        bool read = ran && d.Dev != null && d.Dev.ReadMapped(d.Read, 0, MemoryMarshal.AsBytes(got));
        fixed (float* g = got) RustHost.cxrs_alloy_dof_landed(ticket, read ? (byte)1 : (byte)0, g);
    }

    /// <summary>The metres under the mouse, as last read: a Mouse focus reads the one texel three times.</summary>
    internal static float MouseDepth => RustHost.cxrs_alloy_dof_mouse_depth();

    /// <summary>This frame's camera, from the engine. The depths last read are the pass's: the live frame records through
    /// <see cref="RecordLanded"/>, which takes them.</summary>
    internal static Scene EngineScene()
    {
        ShaderExposedRuntimeData rt = AlloyRenderer.Rt;
        return new Scene(rt.CamDist, rt.CamPitch, rt.DialogCamera != 0, rt.InCutscene != 0, 0f, 0f, 0f, 0f);
    }

    /// <summary>A camera <paramref name="dist"/> metres behind a character at the origin, <paramref name="upDeg"/> degrees above
    /// the horizon, its pitch as the engine's camera reports it; nothing read under the mouse or ahead.</summary>
    internal static Scene Behind(float dist, float upDeg)
    {
        float up = float.DegreesToRadians(upDeg);
        var eye = new System.Numerics.Vector3(-dist * MathF.Cos(up), 0f, dist * MathF.Sin(up));
        return new Scene(dist, Db.DbKeyhole.PitchOf(eye, System.Numerics.Vector3.Zero), false, false, 0f, 0f, 0f, 0f);
    }

    /// <summary>Destroys what the pass made on <paramref name="vk"/>, and forgets it.</summary>
    internal static void Drop(VkBackend vk)
    {
        RustHost.cxrs_alloy_dof_drop(vk.Handle);
        _s = new DofState();
    }

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DepthOfField.SelfCheck");
        int skipped = Checker.Skipped;
        FocusRulesSelfCheck(check);
        check.Expect(RustHost.cxrs_alloy_dof_abi_size(0) == (nuint)sizeof(RustAlloyDofFrame)
                     && RustHost.cxrs_alloy_dof_abi_size(1) == (nuint)sizeof(RustAlloyDofOut)
                     && RustHost.cxrs_alloy_dof_abi_size(2) == (nuint)sizeof(RustAlloyDofScene)
                     && sizeof(Band) == 12,
            $"the Rust mirrors keep their sizes (frame {sizeof(RustAlloyDofFrame)}, out {sizeof(RustAlloyDofOut)}, scene {sizeof(RustAlloyDofScene)}, band {sizeof(Band)})");
        check.Expect(Dof.G.Get("vignette") == null, "vanilla's vignette has no setting");
        // the examples log a test refusal and read cx.log back: run-demo's own log, never a player's
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) check.Skip("in a session: the depth of field examples run in run-demo");
        else Examples(check, log);
        log.Info(!check.Ok ? "DepthOfField.SelfCheck: FAILED" : Checker.Skipped > skipped ? "DepthOfField.SelfCheck: ran the rest (a skip above)" : "DepthOfField.SelfCheck: passed");
    }

    /// <summary>The focus rules no approved example names. Oracle: <c>inc_postpr_dof</c> worked by hand at a camera 8 m away and
    /// pitched 70 degrees, where the view's offset makes that 10.007 m and the pitch rule 29.09 m, with a dead zone of 3 m; and
    /// the spec row's "Camera Pitch looks farther away the lower the camera sits".</summary>
    private static void FocusRulesSelfCheck(Checker check)
    {
        (bool never, int focus, float dead) = (Dof.NeverBlur.V, Dof.Focus.V, Dof.DeadZone.V);
        try
        {
            Dof.DeadZone.V = 3f; Dof.NeverBlur.V = false;
            void Rule(string name, int type, in Scene s, float near, float far)
            {
                Dof.Focus.V = type;
                Band b = Focus(in s);
                check.Expect(MathF.Abs(b.Near - near) < 0.02f && MathF.Abs(b.Far - far) < 0.02f, $"{name}: the sharp band runs {near} to {far} m (got {b.Near:F2} to {b.Far:F2})");
            }
            var cam = new Scene(8f, 70f, false, false, 0f, 20f, 18f, 25f);
            Rule("Player Character", Dof.FocusPlayer, in cam, 8.51f, 11.51f);
            Rule("Camera Pitch", Dof.FocusPitch, in cam, 27.59f, 30.59f);
            Rule("Dynamic", Dof.FocusDynamic, in cam, 17.5f, 20.5f);
            Rule("A horizontal camera's focus stops at the far limit", Dof.FocusPitch, cam with { PitchDeg = 90f }, 43.5f, 45f);
            Rule("A cutscene takes the pitch rule and keeps the character", Dof.FocusMouse, cam with { Cutscene = true }, 6.5f, 30.59f);
            Dof.Focus.V = Dof.FocusPitch;
            float low = Focus(Behind(8f, 10f)).Far, high = Focus(Behind(8f, 70f)).Far;
            check.Expect(low > high, $"Camera Pitch looks farther away the lower the camera sits ({low:F2} m at 10 degrees up, {high:F2} m at 70)");
        }
        finally { Dof.NeverBlur.V = never; Dof.Focus.V = focus; Dof.DeadZone.V = dead; }
    }

    /// <summary>The approved examples that need no device.</summary>
    static partial void Examples(Checker check, ExtenderLog log);
}
