using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Alloy.Db;

internal static unsafe partial class DrawRecipe
{
    /// <summary>An empty recipe table for <c>RecipeOracle</c>, whose lines go to <paramref name="log"/>; the session's comes
    /// back when this is disposed. No recipe may be held at either end, so the columns are nobody's.</summary>
    internal sealed class SetAsideForCheck : IDisposable
    {
        private readonly SlotState _had = _own;
        private readonly (int Serial, int Routes) _seen = (_classSerial, _classRoutes);
        private readonly string[] _pairs;
        private readonly IntPtr _books;

        internal SetAsideForCheck(ExtenderLog log)
        {
            if (Count != 0) throw new InvalidOperationException("a suite before this one left a recipe held");
            _books = cxrs_recipes_set_aside(_table, IntPtr.Zero);
            _own = new SlotState { Log = log };
            (_classSerial, _classRoutes) = (-1, Routes);
            (_refused.Looked, _refused.Asked) = (0, 0);
            _pairs = MtrParams.TakePairsForCheck();
        }

        public void Dispose()
        {
            for (int r = High - 1; r >= 0; r--)
                if (Held(r)) throw new InvalidOperationException($"the scene left recipe {r} held");
            if (_head->Nodes + _head->NodesWithMaterial + ByMaterial().Count + _head->TexWaits + _head->Refused + _own.Models.Count != 0)
                throw new InvalidOperationException("the scene left a name, a wait or a refusal of a recipe that went");
            cxrs_recipes_set_aside(_table, _books);
            _own = _had;
            (_classSerial, _classRoutes) = _seen;
            MtrParams.PutPairsForCheck(_pairs);
        }

    }

    private static int[] Listing(Listed which, int at = 0)
    {
        var to = new int[cxrs_recipes_list(_table, which, at, null, 0)];
        fixed (int* t = to) cxrs_recipes_list(_table, which, at, t, to.Length);
        return to;
    }

    /// <summary>The material recipe <paramref name="at"/> is drawn under, or the <paramref name="at"/>th there is: "" for one no
    /// recipe is drawn under, null past the last.</summary>
    private static string? NameAt(int at, bool ofRecipe)
    {
        int n = cxrs_recipes_name(_table, at, ofRecipe ? 1 : 0, null, 0);
        if (n < 0) return null;
        var text = new char[n];
        fixed (char* t = text) cxrs_recipes_name(_table, at, ofRecipe ? 1 : 0, t, n);
        return new string(text);
    }

    /// <summary>Each material some recipe is drawn under, with those that are.</summary>
    private static List<string> ByMaterial()
    {
        var all = new List<string>();
        for (int k = 0; NameAt(k, ofRecipe: false) is { } name; k++)
            if (name.Length != 0) all.Add($"{name}:{string.Join('>', Under(name).ToArray())}");
        all.Sort(StringComparer.Ordinal);
        return all;
    }

    /// <summary>Every word the table keeps of recipe <paramref name="r"/>, null for a slot nobody holds.</summary>
    internal static string? RowForCheck(int r)
    {
        if (!Held(r)) return null;
        var s = new StringBuilder();
        void Add(string what) => s.Append(' ').Append(what);
        void If(bool on, string what) { if (on) Add(what); }
        s.Append(CultureInfo.InvariantCulture, $"{r}.{Gen(r)}");
        If(Listing(Listed.Orphans).Contains(r), "orphan");
        If(IsDynamic(r), "dynamic");
        Add(Model(r) is { } m ? $"{m.Name}:{_node[r]}" : $"no model:{_node[r]}");
        If(Mesh(r) == null, "no mesh");
        If((_said[r] & Said.Overridden) != 0, $"over \"{OverrideNameOf(r)}\"");
        Add($"mtr {(Mtr(r) is { } mtr ? $"\"{mtr.Name}\"" : "none")}");
        Add($"users {cxrs_recipes_users(_table, r)}");
        Add($"{(AlloyClass)Cls(r)} [{Flags(r).ToString().Replace(", ", "|", StringComparison.Ordinal)}] blend {Src(r)},{Dst(r)} prim 0 slots {Slots(r):x}");
        Add($"feat {Feat(r)} {Floats([FeatF(r, 0), FeatF(r, 1), FeatF(r, 2), FeatF(r, 3)])}");
        Said said = _said[r];
        If((said & Said.Water) != 0, "declares-water"); If((said & Said.Coverage) != 0, "coverage"); If((said & Said.StageBlends) != 0, "stage-blends"); If((said & Said.Additive) != 0, "additive");
        If(_faces[r] != 0, $"faces {_faces[r]}");
        If(Content(r) != 0, $"gui {GuiContent.What(Content(r))}");
        If(_row[r] >= 0, $"row {_row[r]}");
        ParamRow p = Params(r);
        string param = Words(p);
        If(param != "0,0,0,0,0,0,0,0,-1,-1,0,-1,0,0,0,-1,-1,0,0,0,0,0", $"param {param}");
        Vector4 a = Ambient(r), d = Diffuse(r);
        Vector3 c = Centre(r), lo = ModelBox(r).Min, hi = ModelBox(r).Max;
        If(a != Vector4.One, $"amb {Floats([a.X, a.Y, a.Z, a.W])}"); If(d != Vector4.One, $"dif {Floats([d.X, d.Y, d.Z, d.W])}");
        
        Add($"box {Floats([lo.X, lo.Y, lo.Z])}..{Floats([hi.X, hi.Y, hi.Z])} at {Floats([c.X, c.Y, c.Z])} r {Floats([Radius(r)])}");
        Add($"range {MeshArena.OracleHost.Name(Range(r))}");
        int[] waits = Listing(Listed.TexWaits);
        for (int k = 0; k < TexSlots; k++)
        {
            TexId id = Tex(r, k);
            bool wait = waits.Contains(r * TexSlots + k);
            if (TexName(r, k).Length == 0 && id.IsNull && !wait) continue;
            Add($"t{k} \"{TexName(r, k)}\"={(id.IsNull ? "none" : $"{id.Index}.{id.Gen}")}{(wait ? " waits" : "")}");
        }
        If(WaterContent(r), "water"); If(Graded(r), "graded"); If(Measured(r), "measured"); If(AwaitsTexture(r), "refused");
        int slot = Tex(r, 0).Index;
        string under = NameAt(r, ofRecipe: true) ?? "", own = OverrideNameOf(r);
        if (own.Length == 0 && Mesh(r) is { } mesh) own = MtrDef.NameOf(mesh);
        if (under.Equals(own, StringComparison.OrdinalIgnoreCase)) under = own;   // it is filed under one spelling of them all
        If(slot != 0 && Listing(Listed.UnderDiffuse, slot).Contains(r), $"under t{slot}"); If(under.Length != 0, $"under \"{under}\"");
        return s.ToString();
    }

    /// <summary>A parameter row's words, those of glass and of its look only where a material has some.</summary>
    internal static string Words(ParamRow p)
    {
        ReadOnlySpan<float> all = MemoryMarshal.Cast<byte, float>(MemoryMarshal.AsBytes(new ReadOnlySpan<ParamRow>(in p)));
        return Floats(p.HasLook ? all : p.Glass == default && p.GlassColour == default ? all[..^24] : all[..^16]);
    }

    /// <summary>Floats as one word; a negative zero and a NaN say so.</summary>
    internal static string Floats(ReadOnlySpan<float> v)
    {
        var s = new StringBuilder();
        foreach (float f in v)
            s.Append(s.Length == 0 ? "" : ",").Append(f == 0f && float.IsNegative(f) ? "-0" : f.ToString("g9", CultureInfo.InvariantCulture));
        return s.ToString();
    }

    /// <summary>What a whole pass of <see cref="Audit"/> finds now, without the draw seats: "" for nothing.</summary>
    internal static string AuditedNow()
    {
        long begun = Audit([], [], []);   // the pass under way may have begun with other tables
        while (Audit([], [], []) == begun) { }
        return Audited();
    }

    /// <summary>Does the table keep <paramref name="model"/> in memory by its number?</summary>
    internal static bool NumbersForCheck(CX.Alloy.Mdl.ModelDef model) => _own.Models.Find(model) != 0;

    /// <summary>What a table all of whose models, parts and private recipes are gone still counts: "" when that is nothing.</summary>
    internal static string LeftForCheck()
    {
        (string What, int N)[] all =
        [
            ("recipes", Count), ("nodes", _head->Nodes + _head->NodesWithMaterial), ("texture waits", _head->TexWaits), ("mesh waits", _head->RangeWaits),
            ("refusals", _head->Refused), ("wanted pairs", _head->Wants), ("models", _own.Models.Count), ("content rows", ContentTable.Used + ContentTable.Parked),
        ];
        return string.Join(", ", all.Where(static a => a.N != 0).Select(static a => $"{a.N} {a.What}"));
    }

    /// <summary>The table's sums and every list in its order.</summary>
    internal static string BooksForCheck()
    {
        var s = new StringBuilder();
        s.Append(CultureInfo.InvariantCulture, $"count {Count} high {High} cap {Cap} spilled {Spilled} retired {Retired} in-use {RetiredInUse} twice {DoubleRetire}"
            + $" twins {TwinRefused} grown {BoxGrown}{(BoxGrown > 0 ? $" ({BoxGrownFirst})" : "")} reclassified {Reclassified} evicted {RoomEvicted}"
            + $" mtr {MtrSerial}/{_own.MtrSeen} content {ContentSerial} by-node {_head->Nodes}+{_head->NodesWithMaterial} range-wait {_head->RangeWaits}");
        void List(string name, List<string> of) { if (of.Count > 0) s.Append("; ").Append(name).Append(' ').Append(of.Count <= 24 ? string.Join(' ', of) : $"({of.Count}: {of[0]} .. {of[^1]} {TexRegistry.OracleHost.Digest(string.Join(' ', of))})"); }
        var all = new List<string>();
        foreach (int o in Listing(Listed.TexWaits)) all.Add($"{o / TexSlots}:{o % TexSlots}");
        List("tex-wait", all);
        all = [];
        foreach (int r in Listing(Listed.Refused)) all.Add($"{r}.{Gen(r)}");
        List("refused", all);
        all = [];
        for (int t = 0; t < TexRegistry.MaxSlots; t++)
        {
            int[] chain = Listing(Listed.UnderDiffuse, t);
            if (chain.Length != 0) all.Add($"t{t}:{string.Join('>', chain)}");
        }
        List("by-diffuse", all);
        List("by-material", ByMaterial());
        return s.ToString();
    }
}
