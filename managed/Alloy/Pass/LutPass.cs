using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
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
/// and uploads/crossfades them on the Vulkan render thread (<see cref="PrepareVk"/>) for <c>cx_resolve_f.glsl</c>.
/// </summary>
internal static unsafe partial class LutPass
{
    /// <summary>Resource name of the optional content-supplied per-area LUT table (<c>cx_lut.2da</c>).</summary>
    internal const string TableResRef = "cx_lut";

    /// <summary>Maximum decoded LUT cubes kept in CPU cache per content edge.</summary>
    private const int MaxCpuCache = 32;

    /// <summary>Maximum 3D LUT textures kept resident on the Vulkan device.</summary>
    private const int MaxGpuCache = 8;

    /// <summary>Frame delta ceiling (seconds) so a loading screen or hitch does not consume a smooth crossfade.</summary>
    private const double MaxStepDt = 0.1;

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

    /// <summary>Pure crossfade state machine, stepped on the Vulkan thread or directly in self-checks.</summary>
    internal struct LutFadeState
    {
        public LutCube? CurCube, PrevCube, LastWantCube;
        public float CurStartW, CurTargetW, PrevStartW, LastWantStrength;
        public float Elapsed, Duration;
        public double LastSec;
        public bool HasTarget, HasTime;
    }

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

    private sealed class GpuCacheEntry
    {
        public required LutCube Cube;
        public required ImageId Image;
    }

    /// <summary>Vulkan-thread lifetime owner: 3D texture cache and active crossfade state, replaced whole on device change.</summary>
    private sealed class LutVkState
    {
        public VkBackend? Dev;
        public int ContentGen = -1;
        public readonly List<GpuCacheEntry> Cache = new(MaxGpuCache);
        public LutFadeState Fade;
        public float LastActiveCurW, LastActivePrevW;
    }

    private static LutCpuState _cpu = new();
    private static LutVkState _vk = new();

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

    /// <summary>Context loss: drop GPU 3D textures so the next device re-uploads cleanly.</summary>
    internal static void Forget()
    {
        _vk = new LutVkState();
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

        byte[]? txtBytes = TexRegistry.ReadResourceBytes(resref, ResTypes.Txt, out string? whyTxt);
        if (txtBytes != null)
        {
            if (LutFormat.TryParseCube(resref, txtBytes, out LutCube? cube, out string cubeWhy))
                return cube;
            txtErr = $"{resref}.txt: {cubeWhy}";
        }

        byte[]? tgaBytes = TexRegistry.ReadResourceBytes(resref, ResTypes.Tga, out string? whyTga);
        if (tgaBytes != null)
        {
            if (LutFormat.TryParseTga(resref, tgaBytes, out LutCube? cube, out string tgaWhy))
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

    /// <summary>Advance the pure crossfade state machine by one frame at monotonic time <paramref name="nowSec"/>.</summary>
    internal static void StepFade(ref LutFadeState f, LutCube? wantCube, float wantStrength, float fadeSec, double nowSec,
                                  out LutCube? curCube, out float curW, out LutCube? prevCube, out float prevW)
    {
        LutCube? slot1 = null, slot2 = null, slot3 = null, slot4 = null;
        ulong IdOf(LutCube? c)
        {
            if (c == null) return 0;
            if (ReferenceEquals(c, slot1)) return 1;
            if (ReferenceEquals(c, slot2)) return 2;
            if (ReferenceEquals(c, slot3)) return 3;
            if (ReferenceEquals(c, slot4)) return 4;
            if (slot1 == null) { slot1 = c; return 1; }
            if (slot2 == null) { slot2 = c; return 2; }
            if (slot3 == null) { slot3 = c; return 3; }
            slot4 = c; return 4;
        }
        LutCube? CubeOf(ulong id) => id switch { 1 => slot1, 2 => slot2, 3 => slot3, 4 => slot4, _ => null };

        var pod = new RustLutFadeStatePod
        {
            CurId = IdOf(f.CurCube),
            PrevId = IdOf(f.PrevCube),
            LastWantId = IdOf(f.LastWantCube),
            LastSec = f.LastSec,
            CurStartW = f.CurStartW,
            CurTargetW = f.CurTargetW,
            PrevStartW = f.PrevStartW,
            LastWantStrength = f.LastWantStrength,
            Elapsed = f.Elapsed,
            Duration = f.Duration,
            HasTarget = f.HasTarget ? (byte)1 : (byte)0,
            HasTime = f.HasTime ? (byte)1 : (byte)0,
        };
        ulong wantId = IdOf(wantCube);
        RustLutFadeStepOut step = RustHost.P18PassLightLutStepFade(ref pod, wantId, wantStrength, fadeSec, nowSec);

        f.CurCube = CubeOf(pod.CurId);
        f.PrevCube = CubeOf(pod.PrevId);
        f.LastWantCube = CubeOf(pod.LastWantId);
        f.LastSec = pod.LastSec;
        f.CurStartW = pod.CurStartW;
        f.CurTargetW = pod.CurTargetW;
        f.PrevStartW = pod.PrevStartW;
        f.LastWantStrength = pod.LastWantStrength;
        f.Elapsed = pod.Elapsed;
        f.Duration = pod.Duration;
        f.HasTarget = pod.HasTarget != 0;
        f.HasTime = pod.HasTime != 0;

        curCube = CubeOf(step.CurId);
        curW = step.CurW;
        prevCube = CubeOf(step.PrevId);
        prevW = step.PrevW;
    }

    /// <summary>Vulkan render thread: uploads any newly active 3D LUT and returns this frame's resolve bindings.
    /// Zero allocations on steady frames.</summary>
    internal static LutBind PrepareVk(VkBackend vk, double nowSec, ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new LutVkState { Dev = vk };
        LutVkState s = _vk;

        LutTarget target = Volatile.Read(ref _cpu.Published);
        if (s.ContentGen != target.ContentGen)
        {
            ClearGpuCache(vk, s);
            s.ContentGen = target.ContentGen;
            s.Fade = default;
        }

        StepFade(ref s.Fade, target.Cube, target.Strength, target.FadeSec, nowSec,
                 out LutCube? curCube, out float curW, out LutCube? prevCube, out float prevW);

        s.LastActiveCurW = curW;
        s.LastActivePrevW = prevW;

        if (curCube == null && prevCube == null) return LutBind.None;

        ImageId curImg = curCube != null ? EnsureGpu(vk, s, curCube, log) : default;
        ImageId prevImg = prevCube != null ? EnsureGpu(vk, s, prevCube, log) : default;

        if (curImg.IsNull) curW = 0f;
        if (prevImg.IsNull) prevW = 0f;
        if (curW <= 0f && prevW <= 0f) return LutBind.None;

        return BuildBind(curCube, curImg, curW, prevCube, prevImg, prevW);
    }

    /// <summary>Construct a <see cref="LutBind"/> from resolved cubes, images, and weights.</summary>
    internal static LutBind BuildBind(LutCube? curCube, ImageId curImg, float curW,
                                      LutCube? prevCube, ImageId prevImg, float prevW)
    {
        Vector4 curScaleW = default, curBias = default, prevScaleW = default, prevBias = default;
        if (curCube != null && !curImg.IsNull && curW > 0f)
        {
            Vector3 sc = curCube.Scale, bi = curCube.Bias;
            curScaleW = new Vector4(sc.X, sc.Y, sc.Z, curW);
            curBias = new Vector4(bi.X, bi.Y, bi.Z, 0f);
        }
        if (prevCube != null && !prevImg.IsNull && prevW > 0f)
        {
            Vector3 sc = prevCube.Scale, bi = prevCube.Bias;
            prevScaleW = new Vector4(sc.X, sc.Y, sc.Z, prevW);
            prevBias = new Vector4(bi.X, bi.Y, bi.Z, 0f);
        }
        return new LutBind(curImg, prevImg, curScaleW, curBias, prevScaleW, prevBias);
    }

    /// <summary>Upload one decoded <see cref="LutCube"/> as a <c>Tex3D</c> (<c>Rgba16F</c>) on <paramref name="vk"/>.</summary>
    internal static ImageId UploadCube(VkBackend vk, LutCube cube, ExtenderLog log)
    {
        int n = cube.Size;
        ImageId img = vk.CreateImage(new ImageDesc(
            ImageKind.Tex3D, Format.Rgba16F, n, n, n, 1, 1, 1,
            ImageUse.Sampled | ImageUse.CopyDst, $"vk lut {cube.ResRef}"));
        if (img.IsNull)
        {
            log.Always($"LutPass: Vulkan refused {n}x{n}x{n} 3D LUT image for '{cube.ResRef}'");
            return default;
        }
        if (!vk.Upload(img, 0, 0, MemoryMarshal.AsBytes<LutTexel>(cube.Texels)))
        {
            log.Always($"LutPass: Vulkan refused upload of {n}x{n}x{n} 3D LUT '{cube.ResRef}'");
            vk.Destroy(img);
            return default;
        }
        return img;
    }

    private static ImageId EnsureGpu(VkBackend vk, LutVkState s, LutCube cube, ExtenderLog log)
    {
        for (int i = 0; i < s.Cache.Count; i++)
        {
            if (ReferenceEquals(s.Cache[i].Cube, cube))
            {
                if (i < s.Cache.Count - 1)
                {
                    GpuCacheEntry hit = s.Cache[i];
                    s.Cache.RemoveAt(i);
                    s.Cache.Add(hit);
                }
                return s.Cache[^1].Image;
            }
        }

        if (s.Cache.Count >= MaxGpuCache)
        {
            vk.Destroy(s.Cache[0].Image);
            s.Cache.RemoveAt(0);
        }

        ImageId img = UploadCube(vk, cube, log);
        if (!img.IsNull)
            s.Cache.Add(new GpuCacheEntry { Cube = cube, Image = img });
        return img;
    }

    private static void ClearGpuCache(VkBackend vk, LutVkState s)
    {
        for (int i = 0; i < s.Cache.Count; i++)
            vk.Destroy(s.Cache[i].Image);
        s.Cache.Clear();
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
            s.Cache.Remove(oldest);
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
