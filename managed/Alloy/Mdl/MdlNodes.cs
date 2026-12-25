using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>What the engine makes of a parsed model's nodes: how a kind and a controller are numbered, and the numbers a model
/// takes from its supermodel.</summary>
internal static class MdlNodes
{
    /// <summary>The node-type bit set the file stores at <c>NType</c>, and which class the engine makes for each.</summary>
    private const uint TDummy = 1, TLight = 3, TEmitter = 5, TCamera = 9, TReference = 0x11, TTriMesh = 0x21,   // not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
                       TSkin = 0x61, TAnimMesh = 0xa1, TDangly = 0x121, TAabb = 0x221, TTrigger = 0x421;

    /// <summary>The deepest node chain the parser keeps (<c>cx_core::formats::mdl_binary::MAX_DEPTH</c>), so every recursive
    /// tree walk downstream of a parse stays this shallow.</summary>
    internal const int MaxDepth = 256;

    /// <summary>The node-type bit set a kind writes back, so an ASCII node carries the same
    /// <see cref="NodeDef.ContentFlags"/> a compiled one does.</summary>
    internal static uint FlagsOf(NodeKind k) => k switch
    {
        NodeKind.Aabb => TAabb,
        NodeKind.AnimMesh => TAnimMesh,
        NodeKind.Dangly => TDangly,
        NodeKind.Skin => TSkin,
        NodeKind.Trigger => TTrigger,
        NodeKind.TriMesh => TTriMesh,
        NodeKind.Emitter => TEmitter,
        NodeKind.Light => TLight,
        NodeKind.Reference => TReference,
        NodeKind.Camera => TCamera,
        _ => TDummy,
    };

    /// <summary>The engine's own controller numbering: piecewise remap of a file id per node class.</summary>
    internal static int EngineControllerId(int file, NodeKind kind)
    {
        byte cls = kind switch
        {
            NodeKind.Emitter => 3,
            NodeKind.TriMesh or NodeKind.Skin or NodeKind.AnimMesh or NodeKind.Dangly
                or NodeKind.Aabb or NodeKind.Trigger => 2,
            NodeKind.Light => 1,
            _ => 0,
        };
        return RustHost.MdlEngineControllerId(file, cls);
    }

    /// <summary><c>MaxTree::SynchronizeTree</c>: a model with a supermodel takes its node numbers from the
    /// supermodel BY NAME, and a node the supermodel does not have gets -1. The parser cannot do this on its
    /// own (it has no chain), so the model cache calls it once the chain resolves.</summary>
    public static void Resync(ModelDef model, ModelDef super)
    {
        if (model.Nodes.Length == 0 || super.Nodes.Length == 0) return;
        // ONLY an ASCII model is re-keyed. `beginmodelgeom` and `MaxTree::SynchronizeTree` are the ASCII
        // interpreter's; the binary loader (FUN_005bee60) calls neither, so a compiled model's node numbers
        // AND its counter are what the file states -- already seeded by whatever compiled it. Treating a
        // binary supermodel as if it still had to be seeded shifts the whole chain by one per link.
        if (!model.FromAscii) return;
        // beginmodelgeom seeds the node counter from the supermodel BEFORE any node is parsed
        // (`Model+0x58 = super->0x58 + 1`), so a node the scoped match never reaches keeps that seeded
        // number -- not its own file index, and not -1. Only a node the walk REACHES and cannot name-match
        // in its counterpart's children gets -1.
        int seed = super.NodeIdNext + 1;
        foreach (NodeDef n in model.Nodes) n.PartNumber = seed + n.FileIndex;
        model.NodeIdNext = seed + model.Nodes.Length;
        var children = new ChildNames(super.Nodes, StringComparer.OrdinalIgnoreCase);
        Walk(0, 0, 0);
        model.NodeIdsSynced = true;

        // The match is SCOPED: a child is looked for among its counterpart's children, and a node the
        // supermodel does not have takes -1 and its own subtree is not visited at all -- so that subtree keeps
        // the numbers the file order gave it.
        // Depth-capped like the parser's own walk, so a hostile tree cannot exhaust the stack here.
        void Walk(int a, int b, int depth)
        {
            model.Nodes[a].PartNumber = super.Nodes[b].PartNumber;
            if (depth >= MaxDepth) return;
            foreach (int c in model.Nodes[a].Children)
            {
                int match = children.First(b, model.Nodes[c].Name);
                if (match >= 0) Walk(c, match, depth + 1);
                else model.Nodes[c].PartNumber = -1;
            }
        }
    }

    /// <summary>The children of a model's nodes by name. Where a node has many, they are put in a table the first time one
    /// is looked for: a file can give one node tens of thousands, and match as many against it.</summary>
    internal readonly struct ChildNames(NodeDef[] nodes, IEqualityComparer<string> same)
    {
        /// <summary>Children looked through one by one, which for so few is as fast as the table.</summary>
        private const int Few = 12;

        private readonly Dictionary<int, Dictionary<string, int>> _tables = new();

        /// <summary>The first child of node <paramref name="parent"/> with this name, or -1.</summary>
        public int First(int parent, string name)
        {
            ReadOnlySpan<int> kids = nodes[parent].Children;
            if (kids.Length <= Few)
            {
                foreach (int k in kids)
                    if (same.Equals(nodes[k].Name, name)) return k;
                return -1;
            }
            if (!_tables.TryGetValue(parent, out Dictionary<string, int>? table))
            {
                table = new Dictionary<string, int>(kids.Length, same);
                foreach (int k in kids) table.TryAdd(nodes[k].Name, k);
                _tables[parent] = table;
            }
            return table.TryGetValue(name, out int first) ? first : -1;
        }
    }
}
