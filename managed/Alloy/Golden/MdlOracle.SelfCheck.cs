using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Numerics;
using System.Reflection;
using System.Text;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>What the model parser makes of some eight hundred made models and of thousands of damaged ones, held to a table
/// recorded once (<c>Fixtures/MdlOracle.tsv</c>, whose head says how to read a row and when one may change).</summary>
internal static partial class MdlOracle
{
    private const string Fixture = "golden/MdlOracle";

    /// <summary>Failures said one by one; past these the count says enough, and the folder holds every row.</summary>
    private const int Said = 12;

    /// <summary>The table against the parser as it is now. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MdlOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would answer the session's material hints"); return; }
        List<Case> cases = Cases();
        EveryFieldIsSaid(check);
        ABlockIsFreedOnce(check);
        List<Case> more = MoreCases();
        List<string> rows = Rows(cases, more);
        Compare(check, rows);
        log.Info(check.Ok ? $"MdlOracle.SelfCheck: passed ({rows.Count} rows, {cases.Count + more.Count} made models, {Batch * Batches} damaged ones)" : "MdlOracle.SelfCheck: FAILED");
    }

    /// <summary>The block a parse hands over is freed when it was read, refused, or what reads or answers throws.</summary>
    private static void ABlockIsFreedOnce(Checker check)
    {
        KeptBlock.SettleForCheck();   // earlier suites' models
        long before = RustHost.MdlBlocksLive, during = 0;
        byte[] file = Bytes(Geo(Node("trimesh", " bitmap wall\n" + Quad)));
        RustHost.MdlParse(file, null, null, _ => during = RustHost.MdlBlocksLive - before);
        check.Expect(during == 1, $"{during} blocks are out while one is read");
        RustHost.MdlParse(file[..40], null, null, static block => !new MdlBlock(block).Answered);
        (string What, Action Parse)[] throws =
        [
            ("the reader", () => RustHost.MdlParse<int>(file, null, null, static _ => throw new InvalidOperationException("made"))),
            ("the reader of a part", () => RustHost.MdlParse<int>(file, null, null, static kept => throw new InvalidOperationException(kept.Part<int>(0, 2).Length == 2 ? "made" : "short"))),
            ("the list of materials", () => RustHost.MdlParse(file, static _ => throw new InvalidOperationException("made"), null, static _ => 0)),
            ("a hint", () => RustHost.MdlParse(file, null, static _ => throw new InvalidOperationException("made"), static _ => 0)),
        ];
        foreach ((string what, Action parse) in throws)
        {
            string? said = null;
            try { parse(); }
            catch (InvalidOperationException e) { said = e.Message; }
            check.Expect(said == "made", $"what {what} throws reaches the caller, got `{said}`");
        }
        check.Expect(RustHost.MdlBlocksLive == before, $"{RustHost.MdlBlocksLive - before} blocks are left after reads that threw");

        // a model holds its block, and any one array of it does; the late tangents have one of their own
        ModelDef m = MdlParser.Parse(file, "m", out _)!;
        check.Expect(RustHost.MdlBlocksLive == before + 1, $"a model holds one block, not {RustHost.MdlBlocksLive - before}");
        string was = Whole(m);
        KeptBlock.SettleForCheck();
        check.Expect(RustHost.MdlBlocksLive == before + 1 && Whole(m) == was, "a model reads the same after a collection");
        GC.KeepAlive(m);
    }

    /// <summary>Said after the last suite, when no model was asked for yet: a block still out was leaked by one of them.</summary>
    internal static void NoBlockOutlived(ExtenderLog log)
    {
        // A model's block goes when nobody holds the model: once the collector has seen that, at the next frame's start.
        for (int i = 0; i < 3 && RustHost.MdlBlocksLive != 0; i++) KeptBlock.SettleForCheck();
        long live = RustHost.MdlBlocksLive, told = KeptBlock.ToldForCheck;
        if (told != RustHost.MdlBlocksLiveBytes) log.Info($"MdlOracle.SelfCheck FAIL: the collector was told of {told} bytes of blocks, and {RustHost.MdlBlocksLiveBytes} are left after the suites");
        log.Info(live == 0 ? "MdlOracle.SelfCheck: no block of the model parser outlived the suites" : $"MdlOracle.SelfCheck FAIL: {live} block(s) of the model parser are left after the suites");
    }

    private static void Compare(Checker check, List<string> got)
    {
        using Stream? s = typeof(MdlOracle).Assembly.GetManifestResourceStream(Fixture);
        string recorded = s == null ? "" : new StreamReader(s).ReadToEnd();
        List<string> want = recorded.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0 && l[0] != '#').ToList();
        check.Expect(want.Count > 0, "the recorded table is embedded and holds rows");
        if (want.SequenceEqual(got)) return;
        string dir = Path.Combine(ShaderCache.Dir, "mdl-oracle");
        Directory.CreateDirectory(dir);
        File.WriteAllLines(Path.Combine(dir, "MdlOracle.tsv"), got);
        static string Key(string row) => string.Join(' ', row.Split('\t', 3)[..2]);
        ILookup<string, string> wantBy = want.ToLookup(Key), gotBy = got.ToLookup(Key);
        check.Expect(wantBy.Count == want.Count && gotBy.Count == got.Count, "no two rows of the table name one thing");
        List<string> bad = [.. got.Where(r => wantBy[Key(r)].FirstOrDefault() != r).Select(r => $"{Key(r)}: {Differs(wantBy[Key(r)].FirstOrDefault(), r)}"),
                            .. wantBy.Where(w => !gotBy.Contains(w.Key)).Select(w => $"{w.Key} is recorded, and nothing produced it")];
        if (bad.Count == 0) bad.Add("the rows come in another order");
        foreach (string b in bad.Take(Said)) check.Expect(false, b);
        check.Expect(false, $"{bad.Count} of {want.Count} recorded rows differ -- {dir} holds every row as it is now");
    }

    /// <summary>The words where two rows of one thing part.</summary>
    private static string Differs(string? want, string got)
    {
        if (want == null) return "is not in the recorded table";
        string[] x = want.Split('\t')[2].Split(' '), y = got.Split('\t')[2].Split(' ');
        int at = 0;
        while (at < x.Length && at < y.Length && x[at] == y[at]) at++;
        return $"recorded `{string.Join(' ', x.Skip(at).Take(6))}`, got `{string.Join(' ', y.Skip(at).Take(6))}`";
    }

    /// <summary>What a parse never writes: the chain, and what readers keep beside a model.</summary>
    private static readonly HashSet<string> NotParsed =
    [
        "ModelDef.Super", "ModelDef.GroundSheet", "ModelDef._movedNames", "ModelDef.NameBytes", "ModelDef.FileBytes", "ModelDef.ImpulseHash", "ModelDef.ImpulseOf", "ModelDef.EmitterRow", "SkinDef.SlotBind", "NodeDef.EmRest", "NodeDef._litKeyed", "ControllerTrack.Curves", "ControllerTrack._varies", "MeshDef.ArenaRefused", "MeshDef.ArenaKey",
        "EmitterDef._modeSrc", "EmitterDef._renderSrc", "EmitterDef._blendSrc", "EmitterDef._modeCache", "EmitterDef._renderCache", "EmitterDef._blendCache", "EmitterDef._ballisticRestSrc",
        "EmitterDef._ballisticRestCache", "EmitterDef._mistModel", "EmitterDef._mistNode", "EmitterDef._isMist",
    ];

    /// <summary>Changes every field of a model of all kinds, one at a time, and expects the dump to say so: a field added to
    /// <see cref="ModelDef"/> is in the table or named as one no parse writes.</summary>
    private static void EveryFieldIsSaid(Checker check)
    {
        var seen = new HashSet<string>();
        foreach (string source in (string[])["binary rich", "ascii dangly rig 0", "ascii every mesh field in a skin", "ascii animation of an animmesh"])
        {
            ModelDef? m = MdlParser.Parse(Cases().Find(c => c.Name == source).File, "m", out string? why);
            check.Expect(m != null, $"`{source}` parses: {why}");
            if (m != null) Touch(m, "ModelDef");

            void Touch(object o, string type)
            {
                foreach (FieldInfo f in o.GetType().GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic))
                {
                    string name = $"{type}.{f.Name}";
                    if (NotParsed.Contains(name) || (seen.Contains(name) && f.FieldType.Namespace == "System")) continue;
                    object? was = f.GetValue(o);
                    if (was is Array { Length: > 0 } a && !a.GetType().GetElementType()!.IsValueType && a.GetType().GetElementType() != typeof(string) && !IsKept(a.GetType().GetElementType()!))
                        foreach (object one in a) Touch(one, one.GetType().Name);
                    if (was is MeshDef or SkinDef or DanglyDef or AnimMeshDef or AabbDef or LightDef or EmitterDef or ReferenceDef or DanglyRig or MeshRaw) { Touch(was, was.GetType().Name); continue; }
                    if (Other(was, f.FieldType) is not { } now) continue;
                    string before = Whole(m!);
                    f.SetValue(o, now);
                    bool told = Whole(m!) != before;
                    f.SetValue(o, was);
                    check.Expect(told, $"{name} changed and the dump of the model did not");
                    if (told) seen.Add(name);
                }
            }
        }
        foreach (Type t in (Type[])[typeof(ModelDef), typeof(NodeDef), typeof(ControllerTrack), typeof(MeshDef), typeof(MeshRaw), typeof(SkinDef), typeof(DanglyDef), typeof(AnimMeshDef), typeof(AabbDef),
                                    typeof(LightDef), typeof(EmitterDef), typeof(ReferenceDef), typeof(AnimDef), typeof(AnimNode), typeof(DanglyRig)])
            foreach (FieldInfo f in t.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic))
                check.Expect(NotParsed.Contains($"{t.Name}.{f.Name}") || seen.Contains($"{t.Name}.{f.Name}") || f.FieldType.Namespace == typeof(ModelDef).Namespace || f.FieldType == typeof(DanglyRig),
                    $"{t.Name}.{f.Name} is in no model this tries, so nothing says the dump holds it");
    }

    private static string Whole(ModelDef m) => string.Join('\n', MdlFields.Of(m).Select(p => p.Where + Line(p)));

    /// <summary>Another value than <paramref name="was"/>, or null where there is none to try.</summary>
    private static object? Other(object? was, Type type)
    {
        switch (was)
        {
            case string s: return s + "x";
            case bool b: return !b;
            case float f: return f + 1f;
            case int i: return i ^ 1;
            case uint u: return u ^ 1;
            case ulong l: return l ^ 1;
            case byte y: return (byte)(y ^ 1);
            case Enum e: return Enum.ToObject(type, Convert.ToInt32(e) ^ 1);
            case Vector3 v: return v + Vector3.UnitZ;
            case Quaternion q: return q + Quaternion.Identity;
            case IDictionary d when was is Dictionary<string, int> names: return new Dictionary<string, int>(names) { [$"another {d.Count}"] = 1 };
            case Array a:
                Array longer = Array.CreateInstance(type.GetElementType()!, a.Length + 1);
                a.CopyTo(longer, 0);
                if (longer.GetValue(a.Length) == null)
                    longer.SetValue(type.GetElementType() == typeof(string) ? "x" : IsKept(type.GetElementType()!) ? KeptZeros(type.GetElementType()!, 1) : null, a.Length);
                return longer.GetValue(a.Length) == null ? null : longer;
            default: return IsKept(type) ? KeptZeros(type, was == null ? 1 : KeptKinds[type].Length(was) + 1) : null;
        }
    }

    private static bool IsKept(Type t) => t.IsGenericType && (t.GetGenericTypeDefinition() == typeof(Kept<>) || t.GetGenericTypeDefinition() == typeof(KeptTwo<>));

    /// <summary>Every kind of <see cref="Kept{T}"/> and <see cref="KeptTwo{T}"/> a model has, by name: the native image holds only the members that code names,
    /// so reflection finds none of them there. A kind that is missing here throws.</summary>
    private static readonly Dictionary<Type, (Func<object, int> Length, Func<int, object> Zeros)> KeptKinds = new()
    {
        [typeof(Kept<int>)] = Kind<int>(),
        [typeof(Kept<uint>)] = Kind<uint>(),
        [typeof(Kept<ushort>)] = Kind<ushort>(),
        [typeof(Kept<float>)] = Kind<float>(),
        [typeof(KeptTwo<float>)] = (k => ((KeptTwo<float>)k).First.Length, n => new KeptTwo<float>(new float[n], default)),
        [typeof(Kept<Vector2>)] = Kind<Vector2>(),
        [typeof(Kept<Vector3>)] = Kind<Vector3>(),
        [typeof(Kept<Vector4>)] = Kind<Vector4>(),
        [typeof(Kept<Quaternion>)] = Kind<Quaternion>(),
        [typeof(Kept<FaceDef>)] = Kind<FaceDef>(),
        [typeof(Kept<RawFace>)] = Kind<RawFace>(),
        [typeof(Kept<AabbNode>)] = Kind<AabbNode>(),
    };

    private static (Func<object, int>, Func<int, object>) Kind<T>() where T : unmanaged => (k => ((Kept<T>)k).Length, n => Kept.New<T>(n, out _));

    /// <summary>A <see cref="Kept{T}"/> of <paramref name="n"/> zeros.</summary>
    private static object KeptZeros(Type kept, int n) => KeptKinds[kept].Zeros(n);
}
