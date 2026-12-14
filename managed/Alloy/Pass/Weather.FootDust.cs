using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Layered 3D footstep dust wisps and ballistic dirt/sand grit grains replacing stock <c>fx_step_dust</c>'s
/// flat ground pancakes. Simulation and packing run in Rust (<c>cx_core::alloy::sims::foot_dust</c>); rendered through
/// the Vulkan air particle shader (<c>cx_airpart_v</c>/<c>cx_airpart_f</c>, kinds 7 and 8) even when <c>air</c> is off.</summary>
internal static unsafe partial class Weather
{
    private const byte FootDustDirt = 0, FootDustSand = 1;
    private const float FootDustWispKind = 7f, FootDustGritKind = 8f;

    /// <summary>Lifetime owner for the native Rust <c>FootDustSim</c> handle and frame clock.</summary>
    private sealed class FootDustState
    {
        public nint Handle;
        public int Frame = -1;
        public long LastTicks;
        public int LiveCount;
    }

    private static readonly FootDustState _footDust = new();

    private static void DeclareFootDustKnob(out Knob<float> footDust)
    {
        footDust = G.Slider("footdust", "Footstep dust", 0f, 1f, 0.05f, 0.7f, tier: Tier.Advanced,
                            help: "Replaces classic flat dirt puffs with 3D dust wisps and kicked grains when walking on dry dirt or sand. 0 turns footstep dust off.",
                            changed: OnFootDustChanged)
                    .Ladder(Quality.Effects, 0f, 0.45f, 0.7f, 1f).AllowServer();
    }

    private static void OnFootDustChanged()
    {
        if (FootDust.V <= 0f) ResetFootDust();
    }

    private static nint EnsureFootDustHandle()
    {
        FootDustState s = _footDust;
        if (s.Handle == 0) s.Handle = RustHost.FootDustNew();
        return s.Handle;
    }

    /// <summary>True when Alloy replaces stock <c>fx_step_dust</c> with the 3D footstep dust system (or suppresses it
    /// cleanly when <see cref="FootDust"/> is dialed to 0).</summary>
    internal static bool SuppressesVanillaFootDust => !_off && Enabled.V && AlloyGate.Capable;

    /// <summary>True when a stock <c>fx_step_dust</c> emitter model should be suppressed in favour of Alloy's footstep dust.</summary>
    internal static bool IsVanillaFootDustModel(string? modelName)
        => modelName != null && modelName.Equals("fx_step_dust", StringComparison.OrdinalIgnoreCase);

    /// <summary>True when at least one live 3D footstep dust particle is waiting to draw this frame.</summary>
    internal static bool HasFootDustParticles => !_off && Enabled.V && FootDust.V > 0f && _footDust.LiveCount > 0;

    /// <summary>Clear all live footstep dust particles on area transition or disable.</summary>
    internal static void ResetFootDust()
    {
        FootDustState s = _footDust;
        if (s.Handle != 0) RustHost.FootDustClear(s.Handle);
        s.LiveCount = 0;
        s.LastTicks = 0;
    }

    /// <summary>Emit a footfall's layered dust wisps and ballistic grit grains on dry dirt or sand.</summary>
    private static void ThrowDust(Vector3 footPos, Vector2 heading, PrintKind kind, bool open, float scale)
    {
        if (_off || !Enabled.V || FootDust.V <= 0f) return;
        byte surf;
        if (kind == PrintKind.Dirt) surf = FootDustDirt;
        else if (kind == PrintKind.Sand) surf = FootDustSand;
        else return;

        if (FrameInputs.HasFocus
            && Vector2.Distance(new Vector2(footPos.X, footPos.Y), new Vector2(FrameInputs.Focus.X, FrameInputs.Focus.Y)) >= TrackRangeM)
            return;

        nint h = EnsureFootDustHandle();
        if (h == 0) return;
        float wet = open ? WetShown : 0f;
        RustHost.FootDustEmit(h, footPos, heading, surf, FootDust.V, scale, wet);
        _footDust.LiveCount = RustHost.FootDustCount(h);
    }

    /// <summary>Advance live footstep dust particles once per rendered frame under drag, gravity, curl, and area wind.</summary>
    internal static void TickFootDust(int frameSeq, Vector2 wind)
    {
        FootDustState s = _footDust;
        if (s.Frame == frameSeq) return;
        s.Frame = frameSeq;
        if (s.Handle == 0 || s.LiveCount == 0) { s.LastTicks = 0; return; }
        long now = Stopwatch.GetTimestamp();
        float dt = s.LastTicks == 0 ? 0f : MathF.Min((float)(now - s.LastTicks) / Stopwatch.Frequency, 0.1f);
        s.LastTicks = now;
        if (dt <= 0f) return;
        s.LiveCount = RustHost.FootDustStep(s.Handle, dt, wind);
    }

    /// <summary>Pack live footstep dust wisps and grit grains directly into <paramref name="into"/>.</summary>
    internal static int PackFootDustParticles(Span<AirPartRec> into)
    {
        FootDustState s = _footDust;
        if (!HasFootDustParticles || s.Handle == 0 || into.IsEmpty) return 0;
        return RustHost.FootDustPack(s.Handle, into);
    }

    private static void FootDustSelfCheck(Checker check)
    {
        bool offWas = _off, enWas = Enabled.V, hasFocusWas = FrameInputs.HasFocus;
        float dustWas = FootDust.V, wetWas = _wet, wetStrWas = WetStrength.V;
        _off = false;
        Enabled.V = true;
        FrameInputs.HasFocus = false;
        WetStrength.V = 1f;
        _wet = 0f;
        FootDust.V = FootDust.Default;
        ResetFootDust();
        try
        {
            check.Expect(sizeof(AirPartRec) == 64, "AirPartRec matches Rust FootDustPackedRec 64-byte layout");
            check.Expect(IsVanillaFootDustModel("fx_step_dust") && IsVanillaFootDustModel("FX_STEP_DUST")
                         && !IsVanillaFootDustModel("fx_step_splash") && !IsVanillaFootDustModel(null),
                         "vanilla footstep dust matcher targets fx_step_dust case-insensitively");

            // Dry dirt emits wisps (kind 7) and grit (kind 8) with sandiness 0.
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(HasFootDustParticles, "dry dirt footstep spawns live 3D footstep dust");
            _footDust.LiveCount = RustHost.FootDustStep(_footDust.Handle, 0.05f, new Vector2(1f, 0f));
            Span<AirPartRec> buf = stackalloc AirPartRec[64];
            int nDirt = PackFootDustParticles(buf);
            int dWisp = 0, dGrit = 0;
            bool dAllDirt = true;
            for (int i = 0; i < nDirt; i++)
            {
                if (buf[i].VelKind.W == FootDustWispKind) dWisp++;
                else if (buf[i].VelKind.W == FootDustGritKind) dGrit++;
                if (buf[i].RotPhase.W != 0f) dAllDirt = false;
            }
            check.Expect(dWisp >= 2 && dGrit >= 3 && dAllDirt,
                         $"dry dirt packs wisps ({dWisp}) and grit ({dGrit}) with dirt profile");

            // Dry sand emits more ballistic grit with sandiness 1.
            ResetFootDust();
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Sand, open: true, scale: 1f);
            _footDust.LiveCount = RustHost.FootDustStep(_footDust.Handle, 0.05f, Vector2.Zero);
            int nSand = PackFootDustParticles(buf);
            int sGrit = 0;
            bool sAllSand = true;
            for (int i = 0; i < nSand; i++)
            {
                if (buf[i].VelKind.W == FootDustGritKind) sGrit++;
                if (buf[i].RotPhase.W != 1f) sAllSand = false;
            }
            check.Expect(sGrit > dGrit && sAllSand,
                         $"dry sand packs richer ballistic grit ({sGrit} vs {dGrit}) with sand profile");

            // Rain-soaked open ground kicks up no dry dust.
            ResetFootDust();
            _wet = 0.5f;
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(!HasFootDustParticles, "wet open dirt kicks up no dry dust");

            // Sheltered dry dirt still kicks up dust even during rain.
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: false, scale: 1f);
            check.Expect(HasFootDustParticles, "sheltered dry dirt still kicks up dust while it rains outside");

            // Dialing FootDust to 0 clears live particles and suppresses further spawns.
            FootDust.V = 0f;
            check.Expect(!HasFootDustParticles, "setting weather.footdust to 0 clears live dust");
            _wet = 0f;
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(!HasFootDustParticles, "setting weather.footdust to 0 emits nothing");
        }
        finally
        {
            ResetFootDust();
            _off = offWas;
            Enabled.V = enWas;
            FrameInputs.HasFocus = hasFocusWas;
            FootDust.V = dustWas;
            _wet = wetWas;
            WetStrength.V = wetStrWas;
        }
    }
}
