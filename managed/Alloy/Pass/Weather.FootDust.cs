using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Layered 3D footstep dust wisps and ballistic dirt/sand grit grains replacing stock <c>fx_step_dust</c>'s
/// flat ground pancakes, and the clods and powder a step throws out of lying weather snow. Simulation and packing run in Rust (<c>cx_core::alloy::sims::foot_dust</c>); rendered through
/// the Vulkan air particle shader (<c>cx_airpart_v</c>/<c>cx_airpart_f</c>, kinds 7 to 9) even when <c>air</c> is off.</summary>
internal static unsafe partial class Weather
{
    private const byte FootDustDirt = 0, FootDustSand = 1;
    private const float FootDustWispKind = 7f, FootDustGritKind = 8f, FootDustClodKind = 9f;
    /// <summary>Lying snow under which a step throws less than its full share.</summary>
    private const float ClodFullSnow = 0.4f;

    /// <summary>Lifetime owner for the native Rust <c>FootDustSim</c> handle and frame clock.</summary>
    private sealed class FootDustState
    {
        public nint Handle;
        public int Frame = -1;
        public long LastTicks;
        public int LiveCount;
    }

    private static readonly FootDustState _footDust = new();

    internal static bool FootDust3DActive
        => Particles.FootDust.V == Particles.FootDust3D && Particles.FootDustStrength.V > 0f;

    internal static void OnFootDustChanged()
    {
        if (!FootDust3DActive) ResetFootDust();
    }

    private static nint EnsureFootDustHandle()
    {
        FootDustState s = _footDust;
        if (s.Handle == 0) s.Handle = RustHost.FootDustNew();
        return s.Handle;
    }

    /// <summary>True when Alloy suppresses stock <c>fx_step_dust</c> emitters (in both 3D and Off modes),
    /// independent of whether Enhanced Weather is enabled.</summary>
    internal static bool SuppressesVanillaFootDust => SuppressesVanillaFootDustWhen(AlloyGate.Capable);

    private static bool SuppressesVanillaFootDustWhen(bool alloyCapable)
        => alloyCapable && Particles.FootDust.V != Particles.FootDustClassic;

    /// <summary>True when a stock <c>fx_step_dust</c> emitter model should be suppressed in favour of Alloy's footstep dust.</summary>
    internal static bool IsVanillaFootDustModel(string? modelName)
        => modelName != null && modelName.Equals("fx_step_dust", StringComparison.OrdinalIgnoreCase);

    /// <summary>True when at least one live 3D footstep dust particle is waiting to draw this frame.</summary>
    internal static bool HasFootDustParticles => FootDust3DActive && _footDust.LiveCount > 0;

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
        if (!FootDust3DActive) return;
        byte surf;
        if (kind == PrintKind.Dirt) surf = FootDustDirt;
        else if (kind == PrintKind.Sand) surf = FootDustSand;
        else return;

        if (FarFromFocus(footPos)) return;
        nint h = EnsureFootDustHandle();
        if (h == 0) return;
        float wet = open ? WetShown : 0f;
        RustHost.FootDustEmit(h, footPos, heading, surf, Particles.FootDustStrength.V, scale, wet);
        _footDust.LiveCount = RustHost.FootDustCount(h);
    }

    private static bool FarFromFocus(Vector3 p)
        => FrameInputs.HasFocus
           && Vector2.Distance(new Vector2(p.X, p.Y), new Vector2(FrameInputs.Focus.X, FrameInputs.Focus.Y)) >= TrackRangeM;

    /// <summary>Throws the clods, and the powder where it has not crusted, that a step at <paramref name="speed"/> metres a
    /// second kicks out of lying weather snow; <paramref name="scale"/> is the foot's size over a human's.</summary>
    private static void ThrowClods(Vector3 footPos, Vector2 heading, bool open, float scale, float speed)
    {
        float snow = SnowShown;
        if (!open || snow <= TrackMinSnow || !FootDust3DActive || FarFromFocus(footPos)) return;
        nint h = EnsureFootDustHandle();
        if (h == 0) return;
        float strength = Particles.FootDustStrength.V * MathF.Min(snow / ClodFullSnow, 1f);
        RustHost.FootDustEmitSnow(h, footPos, heading, strength, scale, SnowCrust, speed);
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
        string modeWas = Particles.FootDust.V;
        float dustWas = Particles.FootDustStrength.V, wetWas = _wet, wetStrWas = WetStrength.V;
        _off = false;
        Enabled.V = true;
        FrameInputs.HasFocus = false;
        WetStrength.V = 1f;
        _wet = 0f;
        Particles.FootDust.Set(Particles.FootDust3D);
        Particles.FootDustStrength.Set(Particles.FootDustStrength.Default);
        ResetFootDust();
        try
        {
            check.Expect(sizeof(AirPartRec) == 64, "AirPartRec matches Rust FootDustPackedRec 64-byte layout");
            check.Expect(IsVanillaFootDustModel("fx_step_dust") && IsVanillaFootDustModel("FX_STEP_DUST")
                         && !IsVanillaFootDustModel("fx_step_splash") && !IsVanillaFootDustModel(null),
                         "vanilla footstep dust matcher targets fx_step_dust case-insensitively");
            check.Expect(SuppressesVanillaFootDustWhen(true) && !SuppressesVanillaFootDustWhen(false)
                         && Particles.FootDustStrength.ShowIf != null && Particles.FootDustStrength.ShowIf(),
                         "3D mode suppresses vanilla fx_step_dust on Alloy and shows the intensity slider");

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

            // Works even when Enhanced Weather is turned off (both 3D emission and vanilla suppression).
            ResetFootDust();
            Enabled.V = false;
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(HasFootDustParticles && SuppressesVanillaFootDustWhen(true),
                         "3D footstep dust and vanilla suppression stay active when Enhanced Weather is off");

            // Classic mode restores vanilla fx_step_dust, clears 3D particles, and hides the intensity slider.
            Particles.FootDust.Set(Particles.FootDustClassic);
            check.Expect(!HasFootDustParticles && !SuppressesVanillaFootDustWhen(true)
                         && !Particles.FootDustStrength.ShowIf!(),
                         "classic mode clears live 3D dust, stops suppressing vanilla fx_step_dust, and hides intensity");
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(!HasFootDustParticles, "classic mode emits no 3D dust");

            // Off mode hides both 3D dust and vanilla fx_step_dust even when Enhanced Weather is off.
            Particles.FootDust.Set(Particles.FootDustOff);
            check.Expect(!HasFootDustParticles && SuppressesVanillaFootDustWhen(true)
                         && !Particles.FootDustStrength.ShowIf!(),
                         "off mode suppresses vanilla fx_step_dust even when Enhanced Weather is off");
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(!HasFootDustParticles, "off mode emits no 3D dust");

            // Dialing intensity to 0 in 3D mode clears live dust and emits nothing.
            Particles.FootDust.Set(Particles.FootDust3D);
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            Particles.FootDustStrength.Set(0f);
            check.Expect(!HasFootDustParticles, "setting particles.footduststrength to 0 clears live dust");
            ThrowDust(new Vector3(5f, 6f, 0f), Vector2.UnitX, PrintKind.Dirt, open: true, scale: 1f);
            check.Expect(!HasFootDustParticles, "setting particles.footduststrength to 0 emits nothing");
        }
        finally
        {
            ResetFootDust();
            _off = offWas;
            Enabled.V = enWas;
            FrameInputs.HasFocus = hasFocusWas;
            Particles.FootDust.Set(modeWas);
            Particles.FootDustStrength.Set(dustWas);
            _wet = wetWas;
            WetStrength.V = wetStrWas;
        }
    }
}
