using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>
/// Pre-queues all body-part, head, cloak, wing, and tail models before <c>CNWCCreature::SetAppearance</c> creates
/// them sequentially, so all <c>cx-model-*</c> worker threads overlap I/O and MDL parsing instead of stalling the
/// main thread on ~20 serialized loads when a creature walks into view.
/// </summary>
internal static unsafe class CreaturePrefetch
{
    /// <summary>The <c>.2da</c> resource type (<c>0x7e1</c>).</summary>
    private const ushort ResType2da = 2017;
    /// <summary>Invalid game-object id sentinel: helmet absent when <see cref="CCAppearanceInfo.HelmId"/> equals this.</summary>
    private const uint InvalidObjectId = 0x7f000000u;   // not-an-offset: OBJECT_INVALID sentinel
    /// <summary>Body/armor part count in <c>CAPart.2da</c> and <c>CCAppearanceInfo</c>; slot 18 is the robe.</summary>
    private const int PartCount = 19;
    private const int RobePart = 18;
    /// <summary>Hook chain priority: runs before the engine body, non-exclusive.</summary>
    private const int HookPriority = 0;

    internal sealed class AppearanceTables
    {
        public readonly Dictionary<int, (string ModelType, string Race)> Appearance = new();
        public readonly Dictionary<int, string> Gender = new();
        public readonly string?[] CaPart = new string?[PartCount];
        public readonly Dictionary<int, (int Model, bool HideTail, bool HideWing)> CloakModel = new();
        public readonly Dictionary<int, string> TailModel = new();
        public readonly Dictionary<int, string> WingModel = new();
        public readonly Dictionary<int, int> DefaultPheno = new();
    }

    internal struct AppearanceSpec
    {
        public ushort AppearanceType;
        public ushort HeadVariation;
        public ushort CloakModel;
        public byte Gender;
        public byte PhenoType;
        public byte Flags;
        public uint HelmId;
        public uint TailVariation;
        public uint WingVariation;
        public int ArmorWorn;
    }

    private sealed class PrefetchState
    {
        public NwcCreatureSetAppearanceFn* Next;
        public long Edge = long.MinValue;
        public AppearanceTables? Tables;
        public long Calls;
        public long Queued;
        public long AlreadyCached;
    }

    private static readonly PrefetchState _st = new();

    /// <summary>Hook <c>CNWCCreature::SetAppearance</c> when Alloy's model seam is active.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _st.Next = hooks.ChainNwcCreatureSetAppearance(&OnSetAppearance, HookPriority);
        if (_st.Next == null)
            log.Info("CreaturePrefetch: CNWCCreature::SetAppearance did not hook -- creature spawns stay sequential");
        else
            log.Info("CreaturePrefetch: armed -- creature part/head/cloak/wing/tail models prefetch in parallel across cx-model workers");
    }

    /// <summary>Period-line clause, empty when no creature appearance calls have been observed.</summary>
    internal static string Stats()
        => _st.Calls == 0 ? "" : $"creatures {_st.Calls} ({_st.Queued} prefetched, {_st.AlreadyCached} cached)";

    [System.Runtime.InteropServices.UnmanagedCallersOnly]
    private static int OnSetAppearance(IntPtr creature, IntPtr infoPtr, byte flags)
    {
        if (Renderer.On && ModelKnobs.Prefetch.V && infoPtr != IntPtr.Zero && flags != 0)
            PrefetchFor(infoPtr, flags);
        return (*_st.Next)(creature, infoPtr, flags);
    }

    private static void PrefetchFor(IntPtr infoPtr, byte flags)
    {
        AppearanceTables? tables = CurrentTables();
        if (tables == null) return;
        _st.Calls++;
        var info = new CCAppearanceInfo(infoPtr);
        var spec = new AppearanceSpec
        {
            AppearanceType = info.AppearanceType,
            HeadVariation = info.HeadVariation,
            CloakModel = info.CloakModel,
            Gender = info.Gender,
            PhenoType = info.PhenoType,
            Flags = flags,
            HelmId = info.HelmId,
            TailVariation = info.TailVariation,
            WingVariation = info.WingVariation,
            ArmorWorn = info.ArmorWorn,
        };
        CollectModels(tables, in spec, info.ArmorParts, info.BodyParts,
            static resref => ModelCache.FindModel(resref) != null || ModelFeed.Present(resref),
            static resref =>
            {
                if (ModelCache.FindModel(resref) != null)
                {
                    _st.AlreadyCached++;
                    return;
                }
                ModelCache.Prefetch(resref, urgent: true);
                _st.Queued++;
            });
    }

    private static AppearanceTables? CurrentTables()
    {
        long edge = NwSyncReader.ContentEdge;
        if (_st.Edge == edge && _st.Tables != null) return _st.Tables;
        _st.Edge = edge;
        _st.Tables = LoadTables(static name => TexRegistry.ReadResourceText(name, ResType2da));
        return _st.Tables;
    }

    /// <summary>Load and parse the seven small creature-appearance 2DAs through <paramref name="read2da"/>.</summary>
    internal static AppearanceTables LoadTables(Func<string, string?> read2da)
    {
        var t = new AppearanceTables();
        foreach (var (row, vals) in Parse2da(read2da("appearance"), ["MODELTYPE", "RACE"]))
        {
            if (vals[0].Length > 0 || vals[1].Length > 0)
                t.Appearance[row] = (vals[0], vals[1]);
        }
        foreach (var (row, vals) in Parse2da(read2da("gender"), ["GENDER"]))
        {
            if (vals[0].Length > 0) t.Gender[row] = vals[0];
        }
        foreach (var (row, vals) in Parse2da(read2da("capart"), ["MDLNAME"]))
        {
            if ((uint)row < PartCount && vals[0].Length > 0)
                t.CaPart[row] = vals[0].ToLowerInvariant();
        }
        foreach (var (row, vals) in Parse2da(read2da("cloakmodel"), ["MODEL", "HIDETAIL", "HIDEWING"]))
        {
            if (int.TryParse(vals[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out int model))
            {
                bool hideTail = int.TryParse(vals[1], NumberStyles.Integer, CultureInfo.InvariantCulture, out int ht) && ht != 0;
                bool hideWing = int.TryParse(vals[2], NumberStyles.Integer, CultureInfo.InvariantCulture, out int hw) && hw != 0;
                t.CloakModel[row] = (model, hideTail, hideWing);
            }
        }
        foreach (var (row, vals) in Parse2da(read2da("tailmodel"), ["MODEL"]))
        {
            if (vals[0].Length > 0) t.TailModel[row] = vals[0].ToLowerInvariant();
        }
        foreach (var (row, vals) in Parse2da(read2da("wingmodel"), ["MODEL"]))
        {
            if (vals[0].Length > 0) t.WingModel[row] = vals[0].ToLowerInvariant();
        }
        foreach (var (row, vals) in Parse2da(read2da("phenotype"), ["DefaultPhenoType"]))
        {
            if (int.TryParse(vals[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out int def))
                t.DefaultPheno[row] = def;
        }
        return t;
    }

    /// <summary>Compute the creature model resrefs that <c>CNWCCreature::SetAppearance</c> will instantiate for
    /// <paramref name="spec"/>, checking existence via <paramref name="exists"/> for phenotype fallbacks.</summary>
    internal static void CollectModels(
        AppearanceTables tables,
        in AppearanceSpec spec,
        ReadOnlySpan<ushort> armorParts,
        ReadOnlySpan<ushort> bodyParts,
        Func<string, bool> exists,
        Action<string> emit)
    {
        if (!tables.Appearance.TryGetValue(spec.AppearanceType, out var app) || app.Race.Length == 0)
            return;

        bool wantBase = (spec.Flags & 0x40) != 0;
        bool wantBody = !wantBase && ((spec.Flags & 0x01) != 0 || ((spec.Flags & 0x20) != 0 && (spec.Flags & 0x41) == 0));
        byte attachMask = (byte)((spec.Flags & 0x20) != 0 ? (spec.Flags | 0x1e) : spec.Flags);
        bool wantHead = (attachMask & 0x02) != 0;
        bool wantTail = (attachMask & 0x04) != 0;
        bool wantWing = (attachMask & 0x08) != 0;
        bool wantCloak = (attachMask & 0x10) != 0;

        bool hideTail = false, hideWing = false;
        (int Model, bool HideTail, bool HideWing) cloakEntry = default;
        bool hasCloakEntry = spec.CloakModel != 0 && tables.CloakModel.TryGetValue(spec.CloakModel, out cloakEntry);
        if (hasCloakEntry)
        {
            hideTail = cloakEntry.HideTail;
            hideWing = cloakEntry.HideWing;
        }

        if (app.ModelType.Equals("P", StringComparison.OrdinalIgnoreCase))
        {
            int gRow = spec.Gender == 1 ? 1 : 0;
            string gCode = tables.Gender.TryGetValue(gRow, out string? gc) && gc.Length > 0
                ? gc : (gRow == 1 ? "f" : "m");
            string racePrefix = $"p{gCode}{app.Race}".ToLowerInvariant();
            byte pheno = spec.PhenoType;
            int defPheno = tables.DefaultPheno.TryGetValue(pheno, out int dp) ? dp : 0;

            void EmitPheno(string suffix)
            {
                string primary = $"{racePrefix}{pheno}{suffix}";
                if (exists(primary)) { emit(primary); return; }
                if (pheno != defPheno)
                {
                    string fb = $"{racePrefix}{defPheno}{suffix}";
                    if (exists(fb)) { emit(fb); return; }
                }
                if (defPheno != 0 && pheno != 0)
                {
                    string fb0 = $"{racePrefix}0{suffix}";
                    if (exists(fb0)) emit(fb0);
                }
            }

            if (wantBase || wantBody) EmitPheno("");

            if (wantBody)
            {
                int n = Math.Min(PartCount, Math.Min(armorParts.Length, bodyParts.Length));
                for (int k = 0; k < n; k++)
                {
                    string? part = tables.CaPart[k];
                    if (string.IsNullOrEmpty(part)) continue;
                    ushort v = spec.ArmorWorn != 0 ? armorParts[k] : bodyParts[k];
                    if (spec.ArmorWorn != 0 && (v < 3 || v == 0xff))
                        v = bodyParts[k];
                    if (k == RobePart && v < 3) continue;
                    if (v == 0) continue;
                    EmitPheno($"_{part}{v:000}");
                }
            }

            if (wantHead && spec.HeadVariation != 0 && spec.HelmId == InvalidObjectId)
                EmitPheno($"_head{spec.HeadVariation:000}");

            if (wantCloak && hasCloakEntry && cloakEntry.Model >= 0)
                EmitPheno($"_cloak_{cloakEntry.Model:000}");
        }
        else if (wantBase || wantBody)
        {
            string body = app.Race.ToLowerInvariant();
            if (exists(body)) emit(body);
        }

        if (wantTail && !hideTail && spec.TailVariation != 0
            && tables.TailModel.TryGetValue((int)spec.TailVariation, out string? tail) && tail.Length > 0
            && exists(tail))
            emit(tail);

        if (wantWing && !hideWing && spec.WingVariation != 0
            && tables.WingModel.TryGetValue((int)spec.WingVariation, out string? wing) && wing.Length > 0
            && exists(wing))
            emit(wing);
    }

    /// <summary>Minimal NWN <c>2DA V2.0</c> parser extracting <paramref name="wantCols"/> by case-insensitive header
    /// name; handles quoted values, <c>DEFAULT:</c> lines, and <c>****</c> empty sentinels.</summary>
    internal static List<(int Row, string[] Values)> Parse2da(string? text, string[] wantCols)
    {
        var result = new List<(int, string[])>();
        if (string.IsNullOrEmpty(text)) return result;

        var tokens = new List<string>(32);
        int[] colIdx = new int[wantCols.Length];
        Array.Fill(colIdx, -1);
        bool sawHeader = false;
        bool sawCols = false;

        int pos = 0;
        while (pos < text.Length)
        {
            int end = text.IndexOf('\n', pos);
            ReadOnlySpan<char> line = end < 0 ? text.AsSpan(pos) : text.AsSpan(pos, end - pos);
            pos = end < 0 ? text.Length : end + 1;
            if (line.Length > 0 && line[^1] == '\r') line = line[..^1];
            line = line.Trim();
            if (line.Length == 0) continue;

            if (!sawHeader)
            {
                sawHeader = true;
                continue;
            }
            if (!sawCols)
            {
                if (line.StartsWith("DEFAULT:", StringComparison.OrdinalIgnoreCase)) continue;
                Tokenize2daLine(line, tokens);
                for (int w = 0; w < wantCols.Length; w++)
                {
                    for (int c = 0; c < tokens.Count; c++)
                    {
                        if (string.Equals(tokens[c], wantCols[w], StringComparison.OrdinalIgnoreCase))
                        { colIdx[w] = c; break; }
                    }
                }
                sawCols = true;
                continue;
            }

            Tokenize2daLine(line, tokens);
            if (tokens.Count < 2 || !int.TryParse(tokens[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out int row))
                continue;
            var vals = new string[wantCols.Length];
            for (int w = 0; w < wantCols.Length; w++)
            {
                int ti = colIdx[w] >= 0 ? colIdx[w] + 1 : -1;
                string raw = (uint)ti < (uint)tokens.Count ? tokens[ti] : "";
                vals[w] = raw == "****" ? "" : raw;
            }
            result.Add((row, vals));
        }
        return result;
    }

    private static void Tokenize2daLine(ReadOnlySpan<char> line, List<string> dst)
    {
        dst.Clear();
        int i = 0;
        while (i < line.Length)
        {
            while (i < line.Length && char.IsWhiteSpace(line[i])) i++;
            if (i >= line.Length) break;
            if (line[i] == '"')
            {
                int start = ++i;
                while (i < line.Length && line[i] != '"') i++;
                dst.Add(line[start..i].ToString());
                if (i < line.Length) i++;
            }
            else
            {
                int start = i;
                while (i < line.Length && !char.IsWhiteSpace(line[i])) i++;
                dst.Add(line[start..i].ToString());
            }
        }
    }

    /// <summary>Off-device self-check verifying 2DA parsing, parts-based armor/body fallback, robe gating, head/helm
    /// suppression, phenotype fallback, cloak hide-tail/hide-wing, and monster appearances.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CreaturePrefetch.SelfCheck");
        var files = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["appearance"] = "2DA V2.0\n\n   LABEL      RACE   MODELTYPE\n6  Human      H      P\n7  Golem      c_gol  F\n",
            ["gender"] = "2DA V2.0\n\n   NAME   GENDER\n0  Male   M\n1  Female F\n",
            ["capart"] = "2DA V2.0\n\n   MDLNAME\n0  footr\n1  footl\n7  chest\n18 robe\n",
            ["cloakmodel"] = "2DA V2.0\n\n   MODEL  HIDETAIL  HIDEWING\n1  4      0         0\n2  7      1         1\n",
            ["tailmodel"] = "2DA V2.0\n\n   MODEL\n3  c_tail_demo\n",
            ["wingmodel"] = "2DA V2.0\n\n   MODEL\n5  c_wing_demo\n",
            ["phenotype"] = "2DA V2.0\nDEFAULT: ****\n   LABEL   DefaultPhenoType\n0  Normal  0\n2  Large   0\n",
        };
        AppearanceTables tables = LoadTables(name => files.TryGetValue(name, out string? s) ? s : null);

        // 1. Parts-based armored humanoid with phenotype fallback, armor < 3 fallback to bodyParts, robe >= 3,
        //    head with no helmet, cloak + tail + wing.
        var existing = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
        {
            "pmh2", "pmh2_footr005", "pmh0_footl001", "pmh2_chest012", "pmh2_robe004",
            "pmh0_head009", "pmh2_cloak_004", "c_tail_demo", "c_wing_demo",
        };
        ushort[] armor = new ushort[PartCount];
        ushort[] body = new ushort[PartCount];
        armor[0] = 5; body[0] = 1;
        armor[1] = 2; body[1] = 1;       // < 3 falls back to bodyParts[1] = 1, then pheno 2 -> 0 fallback
        armor[7] = 12; body[7] = 1;
        armor[18] = 4; body[18] = 0;     // robe >= 3 emitted
        var spec = new AppearanceSpec
        {
            AppearanceType = 6,
            Gender = 0,
            PhenoType = 2,
            HeadVariation = 9,
            HelmId = InvalidObjectId,
            CloakModel = 1,
            TailVariation = 3,
            WingVariation = 5,
            ArmorWorn = 1,
            Flags = 0x20,                // full appearance update -> body + head + tail + wing + cloak
        };
        var got = new List<string>();
        CollectModels(tables, in spec, armor, body, existing.Contains, got.Add);
        check.Expect(got.Contains("pmh2"), "parts base emitted");
        check.Expect(got.Contains("pmh2_footr005"), "armor part >= 3 emitted");
        check.Expect(got.Contains("pmh0_footl001"), "armor part < 3 fell back to body part + default pheno");
        check.Expect(got.Contains("pmh2_chest012"), "chest armor part emitted");
        check.Expect(got.Contains("pmh2_robe004"), "robe >= 3 emitted");
        check.Expect(got.Contains("pmh0_head009"), "head emitted with default pheno fallback when no helm");
        check.Expect(got.Contains("pmh2_cloak_004"), "cloak emitted with cloak_%03u");
        check.Expect(got.Contains("c_tail_demo") && got.Contains("c_wing_demo"), "tail and wing emitted");

        // 2. Helmet suppresses head; cloak HIDETAIL/HIDEWING suppresses tail/wing; robe < 3 skipped.
        var spec2 = spec;
        spec2.HelmId = 0x1234u;
        spec2.CloakModel = 2;
        armor[18] = 2;
        existing.Add("pmh2_cloak_007");
        got.Clear();
        CollectModels(tables, in spec2, armor, body, existing.Contains, got.Add);
        check.Expect(!got.Contains("pmh0_head009"), "equipped helmet suppressed head prefetch");
        check.Expect(!got.Contains("pmh2_robe002"), "robe < 3 skipped");
        check.Expect(got.Contains("pmh2_cloak_007"), "cloak 2 emitted");
        check.Expect(!got.Contains("c_tail_demo") && !got.Contains("c_wing_demo"), "cloak HIDETAIL/HIDEWING suppressed tail and wing");

        // 3. Non-parts monster appearance emits RACE directly.
        var spec3 = new AppearanceSpec { AppearanceType = 7, Flags = 0x01 };
        existing.Add("c_gol");
        got.Clear();
        CollectModels(tables, in spec3, armor, body, existing.Contains, got.Add);
        check.Expect(got.Count == 1 && got[0] == "c_gol", "non-parts appearance emitted RACE model");

        if (check.Ok) log.Info("CreaturePrefetch.SelfCheck: passed");
        return check.Ok;
    }
}
