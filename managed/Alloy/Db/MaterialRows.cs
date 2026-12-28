using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><c>cx_materials.2da</c>: the server's word on which <c>.mtr</c> CX lays over the material a mesh has, by model, part
/// and texture. Rust reads and matches it (<c>cx_core::formats::material_rows</c>); <see cref="MtrDef.Laid"/> puts the two
/// together. A table is never written again once it is read, and is swapped whole, so any thread may ask.</summary>
internal static unsafe class MaterialRows
{
    internal const string ResRef = "cx_materials";

    /// <summary>One read table.</summary>
    internal sealed class Table
    {
        private readonly IntPtr _rust;
        /// <summary>The materials rows name, each once.</summary>
        internal readonly string[] Materials;

        internal Table(IntPtr rust)
        {
            _rust = rust;
            var names = new List<string>();
            byte* at;
            for (int k = 0, len; (at = cxrs_material_rows_name(rust, k, &len)) != null; k++)
                names.Add(Encoding.Latin1.GetString(new Lent<byte>(at, len).Slice(0, len)));
            Materials = names.ToArray();
        }

        ~Table() => cxrs_material_rows_free(_rust);

        /// <summary>-1 for no row, 0 for a mesh kept off glass, else its material's place from 1.</summary>
        internal int Find(string model, string part, string texture)
        {
            int found;
            fixed (char* m = model, p = part, t = texture)
                found = cxrs_material_rows_find(_rust, m, model.Length, p, part.Length, t, texture.Length);
            GC.KeepAlive(this);
            return found;
        }
    }

    private sealed class RowsState
    {
        /// <summary>Null while there is no table: all that a mesh is asked then.</summary>
        public Table? Now;
        public long Edge = long.MinValue;
        /// <summary>The scene tiles were last put in: with a new one the haks of its module are certainly there.</summary>
        public uint Scene;
        public byte[] Raw = [];
    }

    private static RowsState _s = new();

    /// <summary>For a self-check: no table, nothing read yet, and the session's back again.</summary>
    internal static object TakeForCheck() { RowsState had = _s; _s = new RowsState(); return had; }
    internal static void PutBackForCheck(object had) => _s = (RowsState)had;

    /// <summary>What the table says of part <paramref name="nd"/> of <paramref name="model"/>: <see cref="Table.Find"/>'s number, by
    /// which two meshes that rows tell apart differ. <paramref name="under"/> is the name of the material it draws with
    /// now, or empty where a script left it its bitmap alone.</summary>
    internal static int RowOf(ModelDef? model, NodeDef? nd, MeshDef mesh, string under)
        => Volatile.Read(ref _s.Now) is { } t ? RowOf(t, model, nd, mesh, under) : -1;

    private static int RowOf(Table t, ModelDef? model, NodeDef? nd, MeshDef mesh, string under)
        => t.Find(model?.Name ?? "", nd?.Name ?? "", under.Length > 0 ? under : mesh.Textures[0]);

    /// <summary>The material a row lays over that part's: null for none, empty for one kept off glass.</summary>
    internal static string? Over(ModelDef? model, NodeDef? nd, MeshDef mesh, string under) => Over(Volatile.Read(ref _s.Now), model, nd, mesh, under);

    /// <summary><see cref="Over(ModelDef?, NodeDef?, MeshDef, string)"/> as <paramref name="t"/> has it.</summary>
    internal static string? Over(Table? t, ModelDef? model, NodeDef? nd, MeshDef mesh, string under)
        => t == null ? null : RowOf(t, model, nd, mesh, under) switch { < 0 => null, 0 => "", int k => t.Materials[k - 1] };

    /// <summary>The material that part draws with: <paramref name="own"/>, with a row's laid over it.</summary>
    internal static MtrDef? Drawn(ModelDef? model, NodeDef? nd, MeshDef mesh, string under, MtrDef? own)
        => Over(model, nd, mesh, under) is { } over ? MtrDef.Laid(under.Length > 0 ? under : mesh.Textures[0], own, over) : own;

    /// <summary>Read the table again when the resource set has changed (a module entered or left, an NWSync manifest swapped),
    /// as <see cref="SkyEngine.SyncLooks()"/> does. Game thread; a long compare on a steady frame.</summary>
    internal static void Sync() => Sync(_s.Scene);

    /// <summary><see cref="Sync()"/>, ahead of a tile's going into <paramref name="scene"/>: the first of a scene reads it again, for the
    /// module's haks may have come since the edge. Before any merge plan of the area is made.</summary>
    internal static void Sync(uint scene)
    {
        RowsState s = _s;
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge == s.Edge && scene == s.Scene) return;
        byte[]? raw = TexRegistry.ReadResourceBytes(ResRef, ResTypes.TwoDa, out string? why);
        if (raw == null && why != null && TexRegistry.ResourceStandIn == null && !ResLocate.Ready) return;
        (s.Edge, s.Scene) = (edge, scene);
        if (raw == null && why != null) DrawRecipe.Log?.Always($"MaterialRows: {ResRef}.2da would not read ({why})");
        raw ??= [];
        if (raw.AsSpan().SequenceEqual(s.Raw)) return;
        s.Raw = raw;
        Table? was = s.Now, now = raw.Length == 0 ? null : Read(raw);
        Volatile.Write(ref s.Now, now);
        if (was != null || now != null) OverrideReset.RowsMoved(was);
    }

    /// <summary>The module edge: the next module brings a table of its own, or none.</summary>
    internal static void ModuleEdge()
    {
        RowsState s = _s;
        Volatile.Write(ref s.Now, null);
        (s.Edge, s.Scene, s.Raw) = (long.MinValue, 0, []);
    }

    /// <summary>The table in <paramref name="raw"/>, its materials read and what is wrong with it said; null for one with no row.</summary>
    private static Table? Read(byte[] raw)
    {
        Said said;
        IntPtr rust;
        fixed (byte* p = raw) rust = cxrs_material_rows_parse(p, (nuint)raw.Length, &said);
        if (rust == IntPtr.Zero) return null;
        var table = new Table(rust);
        ExtenderLog? log = DrawRecipe.Log;
        if (said.NoColumns != 0) log?.Always($"MaterialRows: {ResRef}.2da needs a Material column, and Model or Texture: none of it is used");
        if (said.Dropped != 0)
            log?.Always($"MaterialRows: {ResRef}.2da: {said.Dropped} row(s) left out, the first on line {said.FirstDropped}: a row needs a Model or a Texture, and a Material");
        foreach (string name in table.Materials)
        {
            MtrDef? m = MtrDef.ResolveImmediate(name);
            if (m == null) log?.Always(ExtenderLog.SanitizeLine($"MaterialRows: there is no '{name}'.mtr: what {ResRef}.2da gives it to draws as it was"));
            else if (m.ShaderVs.Length + m.ShaderFs.Length + m.ShaderGs.Length > 0)
                log?.Always(ExtenderLog.SanitizeLine($"MaterialRows: '{name}'.mtr names shaders of its own, which {ResRef}.2da does not hand on"));
        }
        if (said.Rows == 0) return null;
        log?.Info($"MaterialRows: {ResRef}.2da: {said.Rows} row(s), {table.Materials.Length} material(s)");
        return table;
    }

    /// <summary>What <c>cxrs_material_rows_parse</c> says beside the table.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Said { public int Rows, Dropped, FirstDropped, NoColumns; }

    [DllImport("cxrs")]
    private static extern IntPtr cxrs_material_rows_parse(byte* data, nuint len, Said* said);
    [DllImport("cxrs")]
    private static extern void cxrs_material_rows_free(IntPtr table);
    [DllImport("cxrs")]
    private static extern byte* cxrs_material_rows_name(IntPtr table, int k, int* len);
    [DllImport("cxrs")]
    private static extern int cxrs_material_rows_find(IntPtr table, char* model, int modelLen, char* part, int partLen, char* texture, int textureLen);
}
