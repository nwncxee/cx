using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Text;
using System.Threading;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// 3D color LUT pass: resolves the active per-area or global LUT on the game thread (<see cref="Tick"/>),
/// decodes <c>.txt</c> (<c>.cube</c>) and <c>.tga</c> (strip / Hald CLUT) assets from the NWN resource chain,
/// and hands them to Rust (<c>cx_alloy::lut</c>), which uploads and crossfades them each frame (<see cref="PrepareVk"/>)
/// for <c>cx_resolve_f.glsl</c>.
/// </summary>
internal static unsafe partial class LutPass
{
    /// <summary>Resource name of the optional content-supplied per-area LUT table (<c>cx_lut.2da</c>).</summary>
    internal const string TableResRef = "cx_lut";

    /// <summary>Maximum decoded LUT cubes kept in CPU cache per content edge.</summary>
    private const int MaxCpuCache = 32;

    /// <summary>Make-room rounds a prepare may take, and the bytes each asks for: a 65³ <c>Rgba16F</c> volume.</summary>
    private const int MaxRounds = 8;
    private const long RoomBytes = 65L * 65 * 65 * 8;

    /// <summary>Everything the resolve pass needs to sample and crossfade up to two 3D LUTs.</summary>
    internal readonly record struct LutBind(
        ImageId Cur,
        ImageId Prev,
        Vector4 CurScaleW,
        Vector4 CurBias,
        Vector4 PrevScaleW,
        Vector4 PrevBias)
    {
        internal static readonly LutBind None = default;
    }

    /// <summary>Pure resolved LUT specification before asset loading.</summary>
    internal readonly record struct ResolvedSpec(string ResRef, float Strength, float Fade, string Source, string? PolicyKey);

    /// <summary>Immutable game-thread -> render-thread handoff snapshot.</summary>
    internal sealed record LutTarget(LutCube? Cube, float Strength, float FadeSec, int ContentGen, string Source, string AreaResRef);

    private sealed class CpuCacheEntry
    {
        public required LutCube? Cube;
        public required string? Error;
    }

    /// <summary>Game-thread lifetime owner: area tracking, <c>cx_lut.2da</c> table, decoded LUT LRU, and published snapshot.</summary>
    private sealed class LutCpuState
    {
        public ExtenderLog? Log;
        public long ContentEdge = long.MinValue;
        public int ContentGen;
        public ulong AreaLo, AreaHi;
        public string AreaResRef = "";
        public Dictionary<string, LutAreaRule> TableAreas = new(StringComparer.OrdinalIgnoreCase);
        public LutAreaRule? TableWildcard;
        public readonly Dictionary<string, CpuCacheEntry> Cache = new(StringComparer.OrdinalIgnoreCase);
        public readonly LinkedList<string> CacheOrder = new();
        public readonly HashSet<string> LoggedErrors = new(StringComparer.OrdinalIgnoreCase);
        public bool Dirty = true;
        public bool LastEnabled;
        public string LastKnobName = "";
        public bool LastKnobEnforced;
        public float LastKnobStrength = -1f, LastKnobFade = -1f;
        public int LastPolicyVer = -1;
        public LutTarget Published = new(null, 0f, 0f, 0, "none", "");
    }

    private static LutCpuState _cpu = new();

    /// <summary>Monotonic wall-clock seconds for crossfade timing.</summary>
    internal static double NowSec => Stopwatch.GetTimestamp() / (double)Stopwatch.Frequency;

    internal static void Attach(ExtenderLog log)
    {
        _cpu.Log = log;
        LutPolicy.Register(static () => AlloyGate.Capable && !AlloyGate.OptedOut
                                       && PostChain.Configured && !PostChain.Failed
                                       && Lut.Enabled.V);
        FrameRegistry.Global.Register(FramePhase.Start, 15, Tick, "LutPass.tick", log);
        log.Info("LutPass: armed -- supports .txt (.cube) and .tga (strip / Hald CLUT) 3D LUTs via lut knobs, per-area policy rules, and cx_lut.2da");
    }

    /// <summary>The <c>/lut</c> status line.</summary>
    internal static string Describe()
    {
        LutTarget t = Volatile.Read(ref _cpu.Published);
        string active = t.Cube != null
            ? $"{t.Cube.ResRef} ({t.Cube.Source} {t.Cube.Size}³ @ {t.Strength:F2}, {t.Source})"
            : $"none ({t.Source})";
        string area = t.AreaResRef.Length > 0 ? t.AreaResRef : "(none)";
        return $"enabled {(Lut.Enabled.V ? "on" : "off")}  active {active}  area {area}  strength {Lut.Strength.V:F2}  fade {Lut.Fade.V:F2}s  policyAreas {LutPolicy.Count}";
    }

    /// <summary>Brief period stat for the <c>[alloy]</c> status line.</summary>
    internal static string Stats()
    {
        LutTarget t = Volatile.Read(ref _cpu.Published);
        return t.Cube != null && t.Strength > 0f ? $"lut {t.Cube.ResRef} ({t.Cube.Size}³@{t.Strength:F2})" : "lut off";
    }

    /// <summary>Game thread, once per frame: watches content edge, current area resref, policy, and knobs.
    /// Zero allocations on steady frames.</summary>
    internal static void Tick()
    {
        LutCpuState s = _cpu;
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge != s.ContentEdge)
        {
            s.ContentEdge = edge;
            s.ContentGen++;
            s.Cache.Clear();
            RustHost.cxrs_alloy_lut_clear();
            s.CacheOrder.Clear();
            s.LoggedErrors.Clear();
            ReloadTable(s);
            s.Dirty = true;
        }

        CNWCArea area = SceneInputs.CurrentArea();
        ulong lo = 0, hi = 0;
        if (!area.IsNull)
        {
            Span<byte> rr = area.Resref;
            lo = BinaryPrimitives.ReadUInt64LittleEndian(rr[..8]);
            hi = BinaryPrimitives.ReadUInt64LittleEndian(rr[8..16]);
        }
        if (lo != s.AreaLo || hi != s.AreaHi)
        {
            s.AreaLo = lo;
            s.AreaHi = hi;
            s.AreaResRef = area.IsNull ? "" : DecodeResRef(area.Resref);
            s.Dirty = true;
        }

        bool enabled = Lut.Enabled.V;
        string knobName = Lut.Name.V ?? "";
        bool knobEnforced = Lut.Name.Enforced;
        float knobStrength = Lut.Strength.V;
        float knobFade = Lut.Fade.V;
        int policyVer = LutPolicy.Version;

        if (!s.Dirty
            && enabled == s.LastEnabled
            && ReferenceEquals(knobName, s.LastKnobName)
            && knobEnforced == s.LastKnobEnforced
            && knobStrength == s.LastKnobStrength
            && knobFade == s.LastKnobFade
            && policyVer == s.LastPolicyVer)
            return;

        s.Dirty = false;
        s.LastEnabled = enabled;
        s.LastKnobName = knobName;
        s.LastKnobEnforced = knobEnforced;
        s.LastKnobStrength = knobStrength;
        s.LastKnobFade = knobFade;
        s.LastPolicyVer = policyVer;

        LutAreaRule? policyRule = LutPolicy.TryFindForArea(s.AreaResRef, out LutAreaRule pr) ? pr : null;
        LutAreaRule? tableAreaRule = s.AreaResRef.Length > 0 && s.TableAreas.TryGetValue(s.AreaResRef, out LutAreaRule tr) ? tr : null;

        ResolvedSpec spec = ResolveSpec(
            enabled, s.AreaResRef, policyRule, knobName, knobEnforced, knobStrength, knobFade,
            tableAreaRule, s.TableWildcard, out bool invalidEnforcedName);

        if (invalidEnforcedName)
            PolicyRefusals.Add(RefusalKind.Knob, "lut.name", knobName, "LUT resref must be 1..16 letters, digits, or _ (or 'none')");

        LutCube? cube = null;
        if (spec.ResRef.Length > 0 && spec.Strength > 0f)
            cube = GetOrLoadCube(s, spec);

        Volatile.Write(ref s.Published, new LutTarget(cube, cube != null ? spec.Strength : 0f, spec.Fade, s.ContentGen, spec.Source, s.AreaResRef));
    }

    /// <summary>Pure 4-level precedence resolver:
    /// 1) <c>lut.area.&lt;area&gt;</c> server policy,
    /// 2) server-held <c>lut.name</c> (PolicySet / cx_policy / SP <c>cx.lut.name</c>),
    /// 3) <c>cx_lut.2da</c> exact area row then <c>*</c> wildcard row,
    /// 4) player's local <c>lut.name</c>.
    /// Disabled outright when <paramref name="enabled"/> is false.</summary>
    internal static ResolvedSpec ResolveSpec(
        bool enabled,
        string areaResRef,
        LutAreaRule? policyAreaRule,
        string knobName,
        bool knobEnforced,
        float knobStrength,
        float knobFade,
        LutAreaRule? tableAreaRule,
        LutAreaRule? tableWildcard,
        out bool invalidEnforcedName)
    {
        float defStrength = float.IsFinite(knobStrength) ? Math.Clamp(knobStrength, 0f, 1f) : 0f;
        float defFade = float.IsFinite(knobFade) ? Math.Clamp(knobFade, 0f, 10f) : 0f;
        bool knobIsNone = LutFormat.IsNone(knobName);
        string cleanKnob = knobIsNone ? "" : LutFormat.SanitizeResRef(knobName);

        RustLutPolicyChoice choice = RustHost.P18PassLightLutPolicySelect(
            enabled,
            policyAreaRule.HasValue, policyAreaRule is { ResRef.Length: > 0 },
            knobEnforced, knobIsNone, cleanKnob.Length > 0,
            tableAreaRule.HasValue, tableAreaRule is { ResRef.Length: > 0 },
            tableWildcard.HasValue, tableWildcard is { ResRef.Length: > 0 });
        invalidEnforcedName = choice.InvalidEnforced != 0;

        switch (choice.SourceCode)
        {
            case 0: return new("", 0f, defFade, "disabled", null);
            case 1:
            case 2:
            {
                LutAreaRule pr = policyAreaRule!.Value;
                return new(pr.ResRef, pr.Strength ?? defStrength, pr.Fade ?? defFade,
                           choice.SourceCode == 2 ? "policy:area(none)" : "policy:area",
                           LutPolicy.AreaPolicyKey(areaResRef));
            }
            case 3: return new(cleanKnob, defStrength, defFade, "policy:global", "lut.name");
            case 4: return new("", 0f, defFade, "policy:global(none)", "lut.name");
            case 5: return new("", 0f, defFade, "policy:global(invalid)", "lut.name");
            case 6:
            case 7:
            {
                LutAreaRule tr = tableAreaRule!.Value;
                return new(tr.ResRef, tr.Strength ?? defStrength, tr.Fade ?? defFade,
                           choice.SourceCode == 7 ? "cx_lut.2da:area(none)" : "cx_lut.2da:area", null);
            }
            case 8:
            case 9:
            {
                LutAreaRule wr = tableWildcard!.Value;
                return new(wr.ResRef, wr.Strength ?? defStrength, wr.Fade ?? defFade,
                           choice.SourceCode == 9 ? "cx_lut.2da:*(none)" : "cx_lut.2da:*", null);
            }
            case 10: return new(cleanKnob, defStrength, defFade, "player", null);
            default: return new("", 0f, defFade, "none", null);
        }
    }

    /// <summary>Load a LUT cube from the NWN resource chain by resref, trying <c>.txt</c> (<c>.cube</c>) then <c>.tga</c>.
    /// Game thread, cold.</summary>
    internal static LutCube? LoadCubeFromResources(string resref, out string? error)
    {
        error = null;
        string? txtErr = null;

        string? whyTxt = null;
        byte[]? txtBytes = OwnFile(resref) ?? TexRegistry.ReadResourceBytes(resref, ResTypes.Txt, out whyTxt);
        if (txtBytes != null)
        {
            if (LutFormat.TryLoad(resref, txtBytes, tga: false, out LutCube? cube, out string cubeWhy))
                return cube;
            txtErr = $"{resref}.txt: {cubeWhy}";
        }

        byte[]? tgaBytes = TexRegistry.ReadResourceBytes(resref, ResTypes.Tga, out string? whyTga);
        if (tgaBytes != null)
        {
            if (LutFormat.TryLoad(resref, tgaBytes, tga: true, out LutCube? cube, out string tgaWhy))
                return cube;
            error = $"{resref}.tga: {tgaWhy}";
            return null;
        }

        error = txtErr
            ?? (whyTxt != null ? $"{resref}.txt: {whyTxt}"
                : whyTga != null ? $"{resref}.tga: {whyTga}"
                : $"'{resref}' not found in resource chain (.txt or .tga)");
        return null;
    }

    /// <summary>The frame's volumes: one Rust call steps the crossfade toward the published cube and uploads a cube the
    /// device does not hold yet. Zero allocations on steady frames.</summary>
    internal static LutBind PrepareVk(VkBackend vk, double nowSec, ExtenderLog log)
    {
        LutTarget t = Volatile.Read(ref _cpu.Published);
        var f = new RustAlloyLutFrame
        {
            Now = nowSec, Want = t.Cube?.Id ?? 0, Strength = t.Strength, Fade = t.FadeSec, ContentGen = t.ContentGen,
            Lane = RustHost.LutLaneLive,
        };
        TakeLook(ref f);
        return Prepare(vk, f);
    }

    /// <summary>One prepare on <paramref name="f"/>'s lane, making room while the device asks for it (the GPU golden
    /// drives the check lane through here too).</summary>
    internal static LutBind Prepare(VkBackend vk, RustAlloyLutFrame f)
    {
        RustAlloyLutOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_lut_prepare(vk.Handle, &f, &o);
            if (o.Status != RustHost.PassNeedRoom || !vk.MakeRoom(RoomBytes, ref evictions, ref lastTry)) break;
        }
        return o.Status != RustHost.PassReady
            ? LutBind.None
            : new LutBind(new ImageId(o.Cur), new ImageId(o.Prev), o.CurScaleW, o.CurBias, o.PrevScaleW, o.PrevBias);
    }

    private static LutCube? GetOrLoadCube(LutCpuState s, ResolvedSpec spec)
    {
        string resref = spec.ResRef;
        if (s.Cache.TryGetValue(resref, out CpuCacheEntry? cached))
        {
            if (cached.Cube == null && cached.Error != null && spec.PolicyKey != null)
                PolicyRefusals.Add(RefusalKind.Property, spec.PolicyKey, resref, cached.Error);
            return cached.Cube;
        }

        LutCube? cube = LoadCubeFromResources(resref, out string? error);
        if (s.Cache.Count >= MaxCpuCache && s.CacheOrder.First != null)
        {
            string oldest = s.CacheOrder.First.Value;
            s.CacheOrder.RemoveFirst();
            if (s.Cache.Remove(oldest, out CpuCacheEntry? gone) && gone.Cube != null)
                RustHost.cxrs_alloy_lut_drop(gone.Cube.Id);
        }
        s.Cache[resref] = new CpuCacheEntry { Cube = cube, Error = error };
        s.CacheOrder.AddLast(resref);

        if (cube != null)
        {
            s.Log?.Info($"LutPass: loaded '{cube.ResRef}' ({cube.Source}, {cube.Size}³)");
        }
        else if (error != null)
        {
            if (s.LoggedErrors.Add(resref))
                s.Log?.Always($"LutPass: failed to load LUT '{resref}' ({spec.Source}) -- {error}");
            if (spec.PolicyKey != null)
                PolicyRefusals.Add(RefusalKind.Property, spec.PolicyKey, resref, error);
        }
        return cube;
    }

    private static void ReloadTable(LutCpuState s)
    {
        s.TableAreas.Clear();
        s.TableWildcard = null;
        byte[]? raw = TexRegistry.ReadResourceBytes(TableResRef, ResTypes.TwoDa, out _);
        if (raw == null || raw.Length == 0 || raw.Length > LutFormat.MaxFileBytes) return;
        string text = Encoding.UTF8.GetString(raw);
        (s.TableAreas, s.TableWildcard) = LutFormat.ParseTable2da(text);
        int total = s.TableAreas.Count + (s.TableWildcard != null ? 1 : 0);
        if (total > 0)
            s.Log?.Info($"LutPass: loaded {TableResRef}.2da ({s.TableAreas.Count} area row(s){(s.TableWildcard != null ? " + wildcard *" : "")})");
    }

    private static string DecodeResRef(Span<byte> raw)
    {
        int n = 0;
        while (n < raw.Length && raw[n] != 0) n++;
        return n == 0 ? "" : Encoding.ASCII.GetString(raw[..n]).Trim().ToLowerInvariant();
    }
}
