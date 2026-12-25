using System;
using System.Collections.Generic;
using System.Globalization;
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
        private readonly (int Serial, bool Water) _seen = (_classSerial, _classWater);
        private readonly string[] _pairs;

        internal SetAsideForCheck(ExtenderLog log)
        {
            if (Count != 0) throw new InvalidOperationException("a suite before this one left a recipe held");
            Wipe(High);
            _byNode.Clear();   // what is left names nobody: no recipe is held
            _own = new SlotState { Log = log };
            (_classSerial, _classWater) = (-1, false);
            (_refused.Looked, _refused.Asked) = (0, 0);
            _pairs = MtrParams.TakePairsForCheck();
        }

        public void Dispose()
        {
            int high = High;
            for (int r = 0; r < high; r++)
                if (Held(r)) throw new InvalidOperationException($"the scene left recipe {r} held");
            if (_byNode.Count + _own.ByNodeMtr.Count + _idx.MatHead.Count + _idx.TexWaitList.Count + _refused.List.Count != 0)
                throw new InvalidOperationException("the scene left a name, a wait or a refusal of a recipe that went");
            Wipe(high);
            cxrs_recipe_slots_free(_own.Slots);
            _own = _had;
            (_classSerial, _classWater) = _seen;
            MtrParams.PutPairsForCheck(_pairs);
        }

        /// <summary>What a slot's last tenant left behind goes, so no row hangs on what ran before.</summary>
        private static void Wipe(int high)
        {
            foreach (Array a in (Array[])[_node, _cls, _flags, _src, _dst, _prim, _feat, _param, _slots, _amb, _dif, _cos, _sin, _centre, _radius, _box, _range,
                                         _declWater, _coverage, _stageBlend, _content])
                Array.Clear(a, 0, high);
            Array.Clear(_featF, 0, high * 4);
            Array.Clear(_idx.HintAdditive, 0, high);
        }
    }

    /// <summary>Every word the table keeps of recipe <paramref name="r"/>, null for a slot nobody holds.</summary>
    internal static string? RowForCheck(int r)
    {
        if (!Held(r)) return null;
        var s = new StringBuilder();
        void Add(string what) => s.Append(' ').Append(what);
        void If(bool on, string what) { if (on) Add(what); }
        s.Append(CultureInfo.InvariantCulture, $"{r}.{Gen(r)}");
        If(cxrs_recipe_slots_is_orphan(_own.Slots, r) != 0, "orphan");
        If(IsDynamic(r), "dynamic");
        Add(Model(r) is { } m ? $"{m.Name}:{_node[r]}" : $"no model:{_node[r]}");
        If(Mesh(r) == null, "no mesh");
        If(_own.MtrOverridden[r], $"over \"{OverrideNameOf(r)}\"");
        Add($"mtr {(Mtr(r) is { } mtr ? $"\"{mtr.Name}\"" : "none")}");
        Add($"users {cxrs_recipe_slots_users(_own.Slots, r)}");
        Add($"{(AlloyClass)Cls(r)} [{Flags(r).ToString().Replace(", ", "|", StringComparison.Ordinal)}] blend {Src(r)},{Dst(r)} prim {Prim(r)} slots {Slots(r):x}");
        Add($"feat {Feat(r)} {Floats(_featF.AsSpan(r * 4, 4))}");
        If(_declWater[r], "declares-water"); If(_coverage[r], "coverage"); If(_stageBlend[r], "stage-blends"); If(_idx.HintAdditive[r], "additive");
        If(_own.FaceTerms[r] != 0, $"faces {_own.FaceTerms[r]}");
        If(Content(r) != 0, $"gui {GuiContent.What(Content(r))}");
        If(_own.ContentRow[r] >= 0, $"row {_own.ContentRow[r]}");
        ParamRow p = Params(r);
        string param = Floats(MemoryMarshal.Cast<byte, float>(MemoryMarshal.AsBytes(new ReadOnlySpan<ParamRow>(in p))));
        If(param != "0,0,0,0,0,0,0,0,-1,-1,0,-1,0,0,0,-1,-1,0,0,0,0,0", $"param {param}");
        Vector4 a = Ambient(r), d = Diffuse(r);
        Vector3 c = Centre(r), lo = ModelBox(r).Min, hi = ModelBox(r).Max;
        If(a != Vector4.One, $"amb {Floats([a.X, a.Y, a.Z, a.W])}"); If(d != Vector4.One, $"dif {Floats([d.X, d.Y, d.Z, d.W])}");
        If(Cos(r) != 1f || Sin(r) != 0f, $"turn {Floats([Cos(r), Sin(r)])}");
        Add($"box {Floats([lo.X, lo.Y, lo.Z])}..{Floats([hi.X, hi.Y, hi.Z])} at {Floats([c.X, c.Y, c.Z])} r {Floats([Radius(r)])}");
        Add($"range {MeshArena.OracleHost.Name(Range(r))}");
        ReadOnlySpan<byte> wait = _texWait.AsSpan(r * TexSlots, TexSlots);
        for (int k = 0; k < TexSlots; k++)
        {
            TexId id = Tex(r, k);
            if (TexName(r, k).Length == 0 && id.IsNull && wait[k] == 0) continue;
            Add($"t{k} \"{TexName(r, k)}\"={(id.IsNull ? "none" : $"{id.Index}.{id.Gen}")}{(wait[k] != 0 ? " waits" : "")}");
        }
        If(WaterContent(r), "water"); If(Graded(r), "graded"); If(Measured(r), "measured"); If(AwaitsTexture(r), "refused");
        If(_idx.DiffSlot[r] >= 0, $"under t{_idx.DiffSlot[r]}"); If(_idx.MatKey[r] != null, $"under \"{_idx.MatKey[r]}\"");
        return s.ToString();
    }

    /// <summary>Floats as one word; a negative zero and a NaN say so.</summary>
    internal static string Floats(ReadOnlySpan<float> v)
    {
        var s = new StringBuilder();
        foreach (float f in v)
            s.Append(s.Length == 0 ? "" : ",").Append(f == 0f && float.IsNegative(f) ? "-0" : f.ToString("g9", CultureInfo.InvariantCulture));
        return s.ToString();
    }

    /// <summary>The table's sums and every list in its order.</summary>
    internal static string BooksForCheck()
    {
        var s = new StringBuilder();
        s.Append(CultureInfo.InvariantCulture, $"count {Count} high {High} cap {Cap} spilled {Spilled} retired {Retired} in-use {RetiredInUse} twice {DoubleRetire}"
            + $" twins {TwinRefused} grown {BoxGrown}{(BoxGrown > 0 ? $" ({BoxGrownFirst})" : "")} reclassified {Reclassified} evicted {RoomEvicted}"
            + $" mtr {MtrSerial}/{_own.MtrSeen} content {ContentSerial} by-node {_byNode.Count}+{_own.ByNodeMtr.Count} range-wait {cxrs_recipe_slots_range_wait_len(_own.Slots)}");
        void List(string name, List<string> of) { if (of.Count > 0) s.Append("; ").Append(name).Append(' ').Append(of.Count <= 24 ? string.Join(' ', of) : $"({of.Count}: {of[0]} .. {of[^1]} {TexRegistry.OracleHost.Digest(string.Join(' ', of))})"); }
        var all = new List<string>();
        foreach (int o in _idx.TexWaitList) all.Add($"{o / TexSlots}:{o % TexSlots}");
        List("tex-wait", all);
        if (_texPending != _idx.TexWaitList.Count) s.Append(CultureInfo.InvariantCulture, $" BUT {_texPending} PENDING");
        all = [];
        foreach ((int r, uint gen) in _refused.List) all.Add($"{r}.{gen}");
        List("refused", all);
        all = [];
        for (int t = 0; t < TexRegistry.MaxSlots; t++)
        {
            if (_idx.DiffHead[t] < 0) continue;
            var chain = new List<int>();
            for (int r = _idx.DiffHead[t]; r >= 0; r = _idx.DiffNext[r]) chain.Add(r);
            all.Add($"t{t}:{string.Join('>', chain)}");
        }
        List("by-diffuse", all);
        all = [];
        foreach ((string key, int head) in _idx.MatHead)
        {
            var chain = new List<int>();
            for (int r = head; r >= 0; r = _idx.MatNext[r]) chain.Add(r);
            all.Add($"{key}:{string.Join('>', chain)}");
        }
        all.Sort(StringComparer.Ordinal);
        List("by-material", all);
        return s.ToString();
    }
}
