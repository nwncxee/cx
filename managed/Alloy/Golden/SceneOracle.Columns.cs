using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The scene database as <see cref="SceneOracle"/> reads it: every column <see cref="SceneDb"/> declares, found by
/// reflection so a new one is recorded without a line here, over tables of the check's own.</summary>
internal sealed class SceneTables : IDisposable
{
    /// <summary>Rows of a table that are put aside, wiped and read. The script stays below it but for the steps that fill a
    /// table, whose rows past this one hold nothing but their generation.</summary>
    private const int Window = 4096;

    /// <summary>Floats are recorded to this fraction: a hardware multiply-add and a software one differ in the last bit.</summary>
    private const float Steps = 4096f;

    private sealed record Table(string Name, DbTable T, string[] Prefixes);

    private static readonly Table[] Tables =
    [
        new("scenes", SceneDb.Scenes, ["Scene"]),
        new("objects", SceneDb.Objects, ["Obj", "HitObj", "_kid", "Text"]),
        new("parts", SceneDb.Parts, ["Part", "HitPart"]),
        new("cameras", SceneDb.Cameras, ["Cam"]),
        new("tiles", SceneDb.Tiles, ["Tile"]),
        new("lights", SceneDb.Lights, ["Lit"]),
    ];

    /// <summary>One column: <paramref name="Stride"/> elements a row, <paramref name="Size"/> bytes each. A column of
    /// references is an array and has no <paramref name="Lent"/> memory; its size is 0. One of <paramref name="Models"/> or
    /// <paramref name="Meshes"/> is written by the column alone, which files what Rust has of them as well.</summary>
    private sealed record Column(string Name, object?[]? Refs, ModelColumn? Models, MeshColumn? Meshes, ILentColumn? Lent, Table Of, int Stride, int Size)
    {
        internal void Refer(int at, object? to)
        {
            if (Models is { } models) models[at] = (ModelDef?)to;
            else if (Meshes is { } meshes) meshes[at] = (MeshDef?)to;
            else Refs![at] = to;
        }

        internal int Length => Refs?.Length ?? Lent!.Length;
        internal Type? Element => Lent?.Element;
    }

    /// <summary>What a column held before the check, in its first rows.</summary>
    private readonly List<(Column Col, byte[]? Bytes, object?[]? Refs)> _aside = [];
    private readonly List<Column> _columns = [];
    private readonly Dictionary<DbTable, nint> _tables = [];
    private readonly Dictionary<DbTable, (long Mark, long Static, long Re, long Pose)> _base = [];
    private readonly Dictionary<string, string> _last = new(StringComparer.Ordinal);

    /// <summary>Columns no table's prefix claims: the check fails on them, for a column nobody records is a hole.</summary>
    internal readonly List<string> Unclaimed = [];

    /// <summary>What the mesh arena was held by before the script.</summary>
    private readonly long _holders = MeshArena.Holders;

    /// <summary>Whose the part rows past the window were: the script hands all of them out once, and the marks of those whose object went
    /// without a fold would hang on which checks ran before.</summary>
    private readonly List<(int Row, DbId Obj)> _leftOver = [];

    /// <summary>With it set, every row a step changes is written out here as well as hashed.</summary>
    internal StringBuilder? Said;

    internal SceneTables()
    {
        foreach (FieldInfo f in typeof(SceneDb).GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic).OrderBy(f => f.Name, StringComparer.Ordinal))
        {
            object? held = f.GetValue(null);
            (ModelColumn? models, MeshColumn? meshes, ILentColumn? lent) = (held as ModelColumn?, held as MeshColumn?, held as ILentColumn);
            object?[]? refs = models?.AllForCheck ?? meshes?.AllForCheck ?? held as object?[];
            if (refs == null && lent == null) { if (held is Array) Unclaimed.Add(f.Name); continue; }
            int length = refs?.Length ?? lent!.Length;
            Table? of = Tables.FirstOrDefault(t => t.Prefixes.Any(p => f.Name.StartsWith(p, StringComparison.Ordinal)) && length % t.T.Capacity == 0);
            if (of == null || length == 0) { Unclaimed.Add(f.Name); continue; }
            _columns.Add(new Column(f.Name, refs, models, meshes, lent, of, length / of.T.Capacity, lent == null ? 0 : lent.Bytes.Length / length));
        }
        foreach (Column c in _columns)
        {
            if (c.Size == 0)
            {
                object?[] all = c.Refs!;
                int n = Math.Min(all.Length, Window * c.Stride);
                _aside.Add((c, null, all[..n]));
                for (int i = 0; i < n; i++) c.Refer(i, null);
                continue;
            }
            Span<byte> head = Head(c);
            _aside.Add((c, head.ToArray(), null));
            // the last row is one no session reaches: it holds what the column was made with
            Span<byte> made = Bytes(c, c.Length - c.Stride, c.Stride);
            byte[] row = made.ToArray();
            for (int at = 0; at < head.Length; at += row.Length) row.CopyTo(head[at..]);
        }
        for (int p = Window; p < SceneDb.MaxParts; p++)
        {
            if (SceneDb.PartObj[p].IsNull) continue;
            _leftOver.Add((p, SceneDb.PartObj[p]));
            SceneDb.PartObj[p] = default;
        }
        foreach (Table t in Tables)
        {
            _tables[t.T] = t.T.FreshForCheck();
            _base[t.T] = (t.T.MarkClock, t.T.StaticMarkClock, t.T.ReMarkClock, t.T.PoseSeq);
        }
    }

    public void Dispose()
    {
        foreach (Table t in Tables) t.T.PutBackForCheck(_tables[t.T]);
        foreach ((Column c, byte[]? bytes, object?[]? refs) in _aside)
            if (bytes != null) bytes.CopyTo(Head(c));
            else for (int i = 0; i < refs!.Length; i++) c.Refer(i, refs[i]);
        foreach ((int p, DbId obj) in _leftOver) SceneDb.PartObj[p] = obj;
    }

    private static Span<byte> Head(Column c) => Bytes(c, 0, Math.Min(c.Length, Window * c.Stride));

    private static Span<byte> Bytes(Column c, int first, int count) => c.Lent!.Bytes.Slice(first * c.Size, count * c.Size);

    /// <summary>The tables' own books, for the tables that moved since the last call, and how much the input lists file.</summary>
    internal string Books()
    {
        var all = new List<string>();
        foreach (Table t in Tables)
        {
            string now = Book(t);
            if (_last.TryGetValue(t.Name, out string? was) && was == now) continue;
            _last[t.Name] = now;
            all.Add($"{t.Name} {now}");
        }
        // filed by the part rows' reset as well as by the fold, so what they hold between two folds counts too
        string inputs = $"inputs {DbInputs.LightCount} lights {DbInputs.EmitterCount} emitters";
        if (_last.GetValueOrDefault("inputs") != inputs) { _last["inputs"] = inputs; all.Add(inputs); }
        return all.Count == 0 ? "-" : string.Join("; ", all);
    }

    private string Book(Table t)
    {
        DbTable d = t.T;
        (long mark, long stat, long re, long pose) = _base[d];
        int high = d.High;
        var sink = new Sink(null);
        for (int i = 0; i < high; i++) sink.Int(d.GenWordForCheck(i));
        string gens = sink.Take();
        for (int i = 0; i < high; i++) { sink.Int(Since(d.MarkAt(i), mark)); sink.Int(Since(d.PoseClock.Or0(i), pose)); }
        string marks = sink.Take();
        for (int k = 0; k < d.DirtyCount; k++) { sink.Int(d.DirtyIndex(k)); sink.Int((long)d.DirtyAt(d.DirtyIndex(k))); }
        string dirty = d.DirtyCount == 0 ? "" : " " + sink.Take();
        string ring = "";
        long statics = d.StaticMarkClock - stat;
        if (statics > 0)
        {
            for (long s = Math.Max(1, statics - DbTable.StaticDirtyRingCap + 1); s <= statics; s++) sink.Int(d.StaticDirtyAt(stat + s));
            ring = $" static {statics} {sink.Take()}";
        }
        return string.Create(CultureInfo.InvariantCulture,
            $"high {high} live {d.Live} held {d.RangeHeld} gen {gens} dirty {d.DirtyCount}{dirty} marks {d.MarkClock - mark} {marks} again {d.ReMarkClock - re}{ring}");
    }

    private static long Since(long v, long from) => v == 0 ? 0 : v - from;

    /// <summary>A digest of the live rows of every column that moved since the last call.</summary>
    internal string Moved(string step)
    {
        var sb = new StringBuilder();
        foreach (Column c in _columns)
        {
            StringBuilder? said = Said == null ? null : new StringBuilder();
            var sink = new Sink(said);
            int high = Math.Min(c.Of.T.High, Window);
            for (int i = 0; i < high; i++)
            {
                if (!c.Of.T.LiveAt(i)) continue;
                said?.Append("  ").Append(i).Append(':');
                sink.Int(i);
                for (int k = 0; k < c.Stride; k++) Value(sink, c, i, k);
                said?.Append('\n');
            }
            string now = sink.Take();
            if (_last.TryGetValue(c.Name, out string? was) && was == now) continue;
            _last[c.Name] = now;
            sb.Append(sb.Length == 0 ? "" : " ").Append(c.Name).Append(':').Append(now);
            Said?.Append(step).Append(" / ").Append(c.Name).Append('\n').Append(said);
        }
        return sb.Length == 0 ? "-" : sb.ToString();
    }

    /// <summary>Leaves row <paramref name="row"/> of <paramref name="t"/> as a tenant may who used everything it has: each
    /// plain value of it made another one. Links, handles and what a row is decide how it is released, so they stay.</summary>
    internal void Dirty(DbTable t, int row)
    {
        foreach (Column c in _columns)
        {
            if (c.Of.T != t || c.Name == nameof(SceneDb.SceneIsWorld)) continue;
            Span<byte> raw = c.Size == 0 ? default : Bytes(c, row * c.Stride, c.Stride);
            if (Floats(c.Element)) foreach (ref float f in MemoryMarshal.Cast<byte, float>(raw)) f = f * 0.5f + 3.25f;
            else if (c.Element == typeof(bool)) foreach (ref byte b in raw) b ^= 1;
            else if (c.Element == typeof(byte)) foreach (ref byte b in raw) b++;
            else if (c.Element == typeof(PartMaterial))
            {
                ref PartMaterial m = ref SceneDb.PartMtl[row];
                m = m with { Shininess = 99f, TileFade = 7, Beaming = !m.Beaming, RotateTexture = !m.RotateTexture };
            }
        }
    }

    /// <summary>What outside the tables is held through a part's row, and how much of it by rows nobody owns any more: slots,
    /// recipes, mesh ranges, bone rows.</summary>
    internal string Holds()
    {
        int high = Math.Min(SceneDb.Parts.High, Window);
        var held = new (string Name, Col<int> Column)[] { ("seats", SceneDb.PartSlot), ("recipes", SceneDb.PartRecipe), ("ranges", SceneDb.PartMesh), ("bones", SceneDb.PartBoneBase) };
        var sb = new StringBuilder();
        foreach ((string name, Col<int> col) in held)
        {
            int live = 0, dead = 0;
            for (int p = 1; p < high; p++)
                if (col[p] >= 0 && (SceneDb.Parts.LiveAt(p) || name != "ranges")) { if (SceneDb.Parts.LiveAt(p)) live++; else dead++; }
            sb.Append(sb.Length == 0 ? "" : ", ").Append(name).Append(' ').Append(live);
            if (dead > 0) sb.Append(" and ").Append(dead).Append(" on dead parts");
        }
        sb.Append(", mesh holders ").Append(MeshArena.Holders - _holders);
        var seen = new HashSet<int>();
        for (int p = 1; p < high; p++)
        {
            int slot = SceneDb.PartSlot[p];
            if (slot < 0) continue;
            if (!seen.Add(slot)) sb.Append(", SEAT SHARED by part ").Append(p);
            if (!AlloyRenderer.DbSlot(slot)) sb.Append(", SEAT NOT HELD by part ").Append(p);
        }
        return sb.ToString();
    }

    private static void Value(Sink to, Column c, int row, int k)
    {
        int at = row * c.Stride + k;
        if (c.Refs != null) { Reference(to, c.Refs[at]); return; }
        Span<byte> raw = Bytes(c, at, 1);
        switch (c.Name)
        {
            // what another table owns is recorded by what it says, never by its number
            case nameof(SceneDb.PartRecipe):
                int recipe = SceneDb.PartRecipe[at];
                to.Text(recipe < 0 ? "none" : $"{DrawRecipe.Model(recipe)?.Name}/{DrawRecipe.TexName(recipe, 0)}/{DrawRecipe.Cls(recipe)}/{(int)DrawRecipe.Flags(recipe)}");
                break;
            case nameof(SceneDb.PartMesh):
                int range = SceneDb.PartMesh[at];
                to.Text(range < 0 ? "none" : $"shared by {SceneDb.PartMesh.AsSpan(0, Math.Min(c.Of.T.High, Window)).Count(range)}");
                break;
            case nameof(SceneDb.PartSlot): to.Text(SceneDb.PartSlot[at] < 0 ? "none" : "seated"); break;
            case nameof(SceneDb.PartBoneBase): to.Text(SceneDb.PartBoneBase[at] < 0 ? "none" : "posed"); break;
            case nameof(SceneDb.PartTexId): to.Text(SceneDb.PartTexId[at] == 0 ? "none" : SceneDb.PartTexName(row, k)); break;
            case nameof(SceneDb.PartMtl): Material(to, SceneDb.PartMtl[at]); break;
            case nameof(SceneDb.ObjUnseen): to.Num(SceneDb.ObjUnseen[at].Amount); to.Int(SceneDb.ObjUnseen[at].In ? 1 : 0); break;
            default:
                if (c.Element == typeof(DbId)) to.Id(MemoryMarshal.Read<DbId>(raw));
                else if (c.Element == typeof(nint) || c.Name == nameof(SceneDb.HitPartTrigger)) to.Int(MemoryMarshal.Read<long>(raw) == 0 ? 0 : 1);
                else if (Floats(c.Element)) foreach (float f in MemoryMarshal.Cast<byte, float>(raw)) to.Num(f);
                else to.Int(raw.Length switch { 1 => raw[0], 2 => MemoryMarshal.Read<short>(raw), 4 => MemoryMarshal.Read<int>(raw), _ => MemoryMarshal.Read<long>(raw) });
                break;
        }
    }

    private static bool Floats(Type? e) => e == typeof(float) || e == typeof(Vector3) || e == typeof(Vector4)
                                          || e == typeof(Quaternion) || e == typeof(Matrix4x4) || e == typeof(Plane);

    private static void Material(Sink to, in PartMaterial m)
    {
        foreach (Vector3 v in (ReadOnlySpan<Vector3>)[m.Diffuse, m.Ambient, m.Specular]) { to.Num(v.X); to.Num(v.Y); to.Num(v.Z); }
        to.Num(m.Shininess);
        foreach (int v in (ReadOnlySpan<int>)[m.TransparencyHint, m.TileFade, m.RenderHint]) to.Int(v);
        foreach (bool v in (ReadOnlySpan<bool>)[m.Render, m.Shadow, m.Beaming, m.Lightmapped, m.RotateTexture]) to.Int(v ? 1 : 0);
    }

    private static void Reference(Sink to, object? o)
    {
        switch (o)
        {
            case null: to.Text("none"); break;
            case string s: to.Text($"\"{s}\""); break;
            case ModelDef m: to.Text(m.Name); break;
            case MeshDef m: to.Text($"mesh {m.Textures[0]} {m.Positions.Length}v {m.Indices.Length}i"); break;
            case MtrDef m: to.Text($"material {m.Textures[0]}"); break;
            case LightDef l: to.Text($"light {l.Priority} {l.Shadow} {l.AmbientOnly}"); break;
            case DbLines l: to.Text($"lines {l.PointCount} in {l.StripCount}"); break;
            case DbList l:
                to.Int(l.Count);
                for (int k = 0; k < l.Count; k++) { to.Id(l[k]); Vector4 x = l.Aux(k); to.Num(x.X); to.Num(x.Y); to.Num(x.Z); }
                break;
            default: to.Text("NOT RECORDED: " + o.GetType().Name); break;
        }
    }

    /// <summary>Gathers values into one digest, and into words when somebody reads them.</summary>
    private sealed class Sink(StringBuilder? said)
    {
        private readonly List<byte> _bytes = [];

        internal void Int(long v)
        {
            for (int k = 0; k < 8; k++) _bytes.Add((byte)(v >> (8 * k)));
            said?.Append(' ').Append(v);
        }

        internal void Num(float f)
        {
            if (!float.IsFinite(f) || MathF.Abs(f) > 1 << 20) { Int(BitConverter.SingleToInt32Bits(f)); return; }
            long v = (long)MathF.Round(f * Steps);
            for (int k = 0; k < 8; k++) _bytes.Add((byte)(v >> (8 * k)));
            said?.Append(' ').Append((v / Steps).ToString("0.####", CultureInfo.InvariantCulture));
        }

        internal void Id(DbId id)
        {
            for (int k = 0; k < 4; k++) _bytes.Add((byte)(id.Value >> (8 * k)));
            said?.Append(' ').Append(SceneFeedScript.Id(id));
        }

        internal void Text(string s)
        {
            _bytes.AddRange(Encoding.UTF8.GetBytes(s));
            _bytes.Add(0);
            said?.Append(' ').Append(s);
        }

        internal string Take()
        {
            string h = _bytes.Count == 0 ? "0" : ShaderOracle.Short(CollectionsMarshal.AsSpan(_bytes))[..4];
            _bytes.Clear();
            return h;
        }
    }
}
