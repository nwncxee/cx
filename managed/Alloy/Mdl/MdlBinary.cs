using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy.Mdl;

/// <summary>P/Invoke bindings for the Verus-verified binary MDL wrapper, node/AABB tree walkers,
/// controller validator, and overflow-free stream span checks in <c>cxrs</c>.</summary>
internal static unsafe class MdlBinaryNative
{
    internal const byte WrapOk = 0, WrapBadSize = 1, WrapBadGeom = 2, WrapBadRoot = 3;
    internal const uint PayloadMesh = 1, PayloadSkin = 2, PayloadAnimMesh = 4, PayloadDangly = 8,
                        PayloadAabb = 16, PayloadLight = 32, PayloadEmitter = 64, PayloadReference = 128;

    [StructLayout(LayoutKind.Sequential)]
    internal struct WrapperInfo
    {
        public byte Err, GeomType, Pad0, Pad1;
        public int ModelSize, RawSize, RootOff, AnimAt, AnimCount, Clamped;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct AnimPlan
    {
        public byte Ok, Pad0, Pad1, Pad2;
        public int RootAt, EventOff, EventCount, Clamped;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NodePlan
    {
        public int At, Parent;
        public uint NodeType, PayloadMask;
        public int ChildStart, ChildCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ControllerPlan
    {
        public int CtlType, Columns;
        public byte Bezier, HasData, Pad0, Pad1;
        public int Keys, Per, TimeByteOff, ValByteOff;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct AabbPlan
    {
        public int At, Left, Right;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct SkinSanitizeStats
    {
        public uint Repaired, Normalized, Fallback;
    }

    [DllImport("cxrs")] internal static extern byte cxrs_mdl_parse_wrapper(byte* data, nuint dataLen, out WrapperInfo info);
    [DllImport("cxrs")] internal static extern byte cxrs_mdl_validate_anim(byte* model, nuint modelLen, int at, out AnimPlan plan);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_mdl_seen_new();
    [DllImport("cxrs")] internal static extern void cxrs_mdl_seen_free(IntPtr seen);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_mdl_walk_tree(byte* model, nuint modelLen, int rootAt, IntPtr seen, ref int cycles, ref int clamped);
    [DllImport("cxrs")] internal static extern void cxrs_mdl_walk_free(IntPtr walk);
    [DllImport("cxrs")] internal static extern byte cxrs_mdl_walk_has_error(IntPtr walk, out int badOffset);
    [DllImport("cxrs")] internal static extern NodePlan* cxrs_mdl_walk_nodes(IntPtr walk, out nuint len);
    [DllImport("cxrs")] internal static extern int* cxrs_mdl_walk_children(IntPtr walk, out nuint len);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_mdl_controllers_new(byte* model, nuint modelLen, nuint at, ref int clamped, out nuint len);
    [DllImport("cxrs")] internal static extern ControllerPlan* cxrs_mdl_controllers_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_mdl_controllers_free(IntPtr v);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_mdl_aabb_walk_new(byte* model, nuint modelLen, int rootAt, out nuint len);
    [DllImport("cxrs")] internal static extern AabbPlan* cxrs_mdl_aabb_walk_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_mdl_aabb_walk_free(IntPtr v);
    [DllImport("cxrs")] internal static extern byte cxrs_mdl_fits_span(long at, long count, long stride, nuint len);
    [DllImport("cxrs")] internal static extern byte cxrs_mdl_fits_u32_span(uint off, int count, long stride, nuint len);
    [DllImport("cxrs")] internal static extern int cxrs_mdl_engine_controller_id(int file, byte kindClass);
    [DllImport("cxrs")] internal static extern byte cxrs_mdl_sanitize_skin(
        float* weights, ushort* boneIndices, uint* packedBones, nuint vertCount,
        float* positions, nuint posCount,
        uint* triIndices, nuint triIndexCount,
        int* influences, nuint influencesCount,
        int* boneNodes, nuint boneNodesCount,
        byte boneNodesAreMap,
        out SkinSanitizeStats stats);
}

/// <summary>The binary <c>.mdl</c> reader, ported from the engine's loader (@0x4bee60 model, @0x4bd400 node,
/// @0x4c01b0 part), with wrapper validation, node/AABB tree traversal, and span checks backed by Verus-verified
/// Rust in <c>cxrs</c>.</summary>
internal static unsafe class MdlBinary
{
    // ---- model block (verified in FUN_005bee60; the engine field each lands in is in the comment) ----
    private const int MWrapper = 12;              // not-an-offset: the {0,modelSize,rawSize} prefix
    private const int MName = 0x08;               // char[64]   -> Model+0x10; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MNodeCount = 0x4c;          // u32        -> Model+0x58; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MClassification = 0x72;     // u8         -> Model+0x8e (the `classification` keyword); not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MFog = 0x73;                // u8         -> Model+0x8f (`ignorefog` clears it); not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MBMin = 0x88;               // float[3]   -> Model+0xb0; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MBMax = 0x94;               // float[3]   -> Model+0xbc; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MRadius = 0xa0;             // float      -> Model+0xc8; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MAnimScale = 0xa4;          // float      -> Model+0xcc; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int MSuper = 0xa8;              // char[64]   -> Model+0xd0; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    /// <summary>An animation block repeats the model block's prefix and then states its own fields.</summary>
    private const int AnimLength = 0x70, AnimTransTime = 0x74, AnimRoot = 0x78;   // float, float, char[64]; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    /// <summary>One animation event: a time then a 32-byte name (the engine copies <c>count * 0x24</c>).</summary>
    private const int EventBytes = 0x24, EventNameChars = 0x20;   // not-an-offset: a field of the MDL FILE FORMAT, not of an engine object

    // ---- node block ----
    private const int NInheritColor = 0x18;       // u32 -> MdlNode+0x30; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int NPartNumber = 0x1c;         // u32 -> MdlNode+0x34; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
    private const int NName = 0x20;               // char[32] -> MdlNode+0x38; not-an-offset: a field of the MDL FILE FORMAT, not of an engine object

    /// <summary>The node-type bit set the file stores at <c>NType</c>, and which class the engine makes for each.</summary>
    private const uint TDummy = 1, TLight = 3, TEmitter = 5, TCamera = 9, TReference = 0x11, TTriMesh = 0x21,   // not-an-offset: a field of the MDL FILE FORMAT, not of an engine object
                       TSkin = 0x61, TAnimMesh = 0xa1, TDangly = 0x121, TAabb = 0x221, TTrigger = 0x421;

    /// <summary>The deepest node chain either reader keeps (`cx_core::mdl_binary::MAX_DEPTH`), so every recursive
    /// tree walk downstream of a parse stays this shallow.</summary>
    internal const int MaxDepth = 256;

    /// <summary>Whether a parsed track holds every value row its keys promise (`Rows * Columns` floats per key),
    /// and a position or orientation track -- read as 3 and 4 columns on every node kind -- is that wide. A
    /// track that is not is dropped at parse and counted, rather than left for the pose to index past.</summary>
    internal static bool TrackFits(ControllerTrack t)
    {
        int keys = t.Times.Length;
        if (keys == 0) return true;
        if (t.Columns < 0) return false;
        long st = (t.Bezier ? 3L : 1L) * t.Columns;
        if (t.Values.Length < keys * st) return false;
        if (t.Type == Ctl.Position && t.Columns < 3) return false;
        if (t.Type == Ctl.Orientation && t.Columns < 4) return false;
        return true;
    }

    /// <summary>Refusal counters and decode budgets shared across the model and animation tree walks.</summary>
    internal sealed class Ctx
    {
        internal int Cycles, Clamped;
        internal long ControllerFloatsRemaining;
        /// <summary>Controller records left to read for the whole model. Nodes may all point at one shared
        /// record array, so without this a file could have every node re-read it.</summary>
        internal long ControllerRecordsRemaining;
        internal int EventsRemaining;
        internal readonly HashSet<int> SeenAnims = new();
    }

    internal static ModelDef? Read(ReadOnlySpan<byte> data, string name, out string? error)
    {
        error = null;
        MdlBinaryNative.WrapperInfo wrap;
        byte err;
        fixed (byte* dp = data)
            err = MdlBinaryNative.cxrs_mdl_parse_wrapper(dp, (nuint)data.Length, out wrap);
        if (err == MdlBinaryNative.WrapBadSize)
        { error = $"wrapper claims {wrap.ModelSize}+{wrap.RawSize} of {data.Length - MWrapper}"; return null; }
        if (err == MdlBinaryNative.WrapBadGeom)
        { error = $"geometry type {wrap.GeomType} is not a model"; return null; }
        if (err == MdlBinaryNative.WrapBadRoot)
        { error = $"root node offset {wrap.RootOff} outside the model block"; return null; }

        ReadOnlySpan<byte> model = data.Slice(MWrapper, wrap.ModelSize);
        ReadOnlySpan<byte> raw = data.Slice(MWrapper + wrap.ModelSize, wrap.RawSize);
        var ctx = new Ctx
        {
            Clamped = wrap.Clamped,
            ControllerFloatsRemaining = Math.Max(4096L, (long)model.Length),
            // A record is 12 bytes of the model block; a quarter of the block in records is four times what a
            // file whose nodes each own their records can state, matching the float budget's slack.
            ControllerRecordsRemaining = Math.Max(4096L, (long)model.Length / 3),
            EventsRemaining = Math.Max(1024, model.Length / EventBytes),
        };

        var m = new ModelDef
        {
            Name = name,
            StatedName = Text(model.Slice(MName, 64)),
            SuperName = Resref(model.Slice(MSuper, 64)),
            Classification = model[MClassification],
            Fog = model[MFog] != 0,
            AnimScale = F(model, MAnimScale),
            BMin = V3(model, MBMin),
            BMax = V3(model, MBMax),
            Radius = F(model, MRadius),
            NodeIdNext = I(model, MNodeCount),
        };
        if (string.Equals(m.SuperName, "null", StringComparison.OrdinalIgnoreCase)) m.SuperName = "";

        IntPtr seen = MdlBinaryNative.cxrs_mdl_seen_new();
        try
        {
            NodeDef[]? nodes = WalkNodes(model, raw, wrap.RootOff, seen, ctx, out string? why);
            if (why != null) { error = why; return null; }
            m.Nodes = nodes!;
            for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName.TryAdd(m.Nodes[i].Name, i);

            if (wrap.AnimCount > 0)
            {
                var anims = new List<AnimDef>(Math.Min(wrap.AnimCount, 1024));
                for (int i = 0; i < wrap.AnimCount; i++)
                {
                    int animAt = I(model, wrap.AnimAt + i * 4);
                    if (!ctx.SeenAnims.Add(animAt))
                    {
                        ctx.Cycles++;
                        continue;
                    }
                    anims.Add(ReadAnim(model, raw, animAt, seen, ctx));
                }
                m.Anims = anims.ToArray();
            }
        }
        finally
        {
            MdlBinaryNative.cxrs_mdl_seen_free(seen);
        }

        m.Refusals = ctx.Cycles + ctx.Clamped;
        if (m.Refusals != 0)
            m.RefusalNote = $"{ctx.Cycles} cyclic/out-of-range node link(s), {ctx.Clamped} count(s) the file cannot supply";
        return m;
    }

    private static AnimDef ReadAnim(ReadOnlySpan<byte> model, ReadOnlySpan<byte> raw, int at, IntPtr seen, Ctx ctx)
    {
        MdlBinaryNative.AnimPlan plan;
        byte ok;
        fixed (byte* mp = model)
            ok = MdlBinaryNative.cxrs_mdl_validate_anim(mp, (nuint)model.Length, at, out plan);
        ctx.Clamped += plan.Clamped;
        if (ok == 0) return new AnimDef();

        var a = new AnimDef
        {
            Name = Resref(model.Slice(at + MName, 64)),
            Length = F(model, at + AnimLength),
            TransTime = F(model, at + AnimTransTime),
            AnimRoot = Text(model.Slice(at + AnimRoot, 64)),
            RawNodeCount = I(model, at + MNodeCount),
        };
        if (plan.EventCount > 0)
        {
            int take = Math.Min(plan.EventCount, ctx.EventsRemaining);
            if (take < plan.EventCount) ctx.Clamped++;
            ctx.EventsRemaining -= take;
            if (take > 0)
            {
                var ev = new AnimEvent[take];
                for (int i = 0; i < take; i++)
                {
                    int r = plan.EventOff + i * EventBytes;
                    ev[i] = new AnimEvent { Time = F(model, r), Name = Resref(model.Slice(r + 4, EventNameChars)) };
                }
                a.Events = ev;
            }
        }

        if (plan.RootAt > 0)
        {
            NodeDef[]? list = WalkNodes(model, raw, plan.RootAt, seen, ctx, out string? why);
            if (why != null) ctx.Clamped++;
            if (list != null && list.Length > 0)
            {
                var an = new AnimNode[list.Length];
                for (int i = 0; i < list.Length; i++)
                    an[i] = new AnimNode
                    {
                        Name = list[i].Name,
                        Kind = list[i].Kind,
                        DeclaredIndex = i,
                        PartNumber = list[i].PartNumber,
                        Parent = list[i].Parent,
                        Controllers = list[i].Controllers,
                        AnimMesh = list[i].AnimMesh,
                    };
                a.Nodes = an;
            }
        }
        return a;
    }

    private static NodeDef[]? WalkNodes(ReadOnlySpan<byte> model, ReadOnlySpan<byte> raw, int rootAt, IntPtr seen, Ctx ctx, out string? error)
    {
        error = null;
        int cycles = ctx.Cycles, clamped = ctx.Clamped;
        IntPtr walk;
        fixed (byte* mp = model)
            walk = MdlBinaryNative.cxrs_mdl_walk_tree(mp, (nuint)model.Length, rootAt, seen, ref cycles, ref clamped);
        ctx.Cycles = cycles;
        ctx.Clamped = clamped;
        if (walk == IntPtr.Zero) { error = $"node offset {rootAt} outside the model block"; return null; }
        try
        {
            if (MdlBinaryNative.cxrs_mdl_walk_has_error(walk, out int badOffset) != 0)
            {
                error = $"node offset {badOffset} outside the model block";
                return null;
            }
            MdlBinaryNative.NodePlan* np = MdlBinaryNative.cxrs_mdl_walk_nodes(walk, out nuint nLen);
            int* cp = MdlBinaryNative.cxrs_mdl_walk_children(walk, out _);
            int count = (int)nLen;
            var nodes = new NodeDef[count];
            for (int i = 0; i < count; i++)
            {
                MdlBinaryNative.NodePlan rec = np[i];
                int at = rec.At;
                var n = new NodeDef
                {
                    Name = Text(model.Slice(at + NName, 32)),
                    Index = i,
                    Parent = rec.Parent,
                    PartNumber = I(model, at + NPartNumber),
                    FileIndex = i,
                    InheritColor = I(model, at + NInheritColor) != 0,
                    ContentFlags = rec.NodeType,
                    Kind = KindOf(rec.NodeType),
                    Controllers = ReadControllers(model, at, ctx),
                };
                if (rec.ChildCount > 0)
                {
                    var kids = new int[rec.ChildCount];
                    for (int k = 0; k < rec.ChildCount; k++) kids[k] = cp[rec.ChildStart + k];
                    n.Children = kids;
                }
                MdlBinaryPayload.Read(model, raw, at, rec.PayloadMask, n, ctx);
                RestPose(n);
                nodes[i] = n;
            }
            return nodes;
        }
        finally
        {
            MdlBinaryNative.cxrs_mdl_walk_free(walk);
        }
    }

    /// <summary>The rest pose the scene layer reads: the position/orientation/scale controllers at key 0.
    /// An orientation key is stored <c>(x, y, z, w)</c> -- the order <c>Parse(AurGenericKey&amp;)</c> leaves
    /// after its axis-angle conversion, which is also <see cref="Quaternion"/>'s.</summary>
    internal static void RestPose(NodeDef n)
    {
        ControllerTrack? p = n.Controller(Ctl.Position);
        if (p is { Values.Length: >= 3 }) n.Position = new Vector3(p.Values[0], p.Values[1], p.Values[2]);
        ControllerTrack? o = n.Controller(Ctl.Orientation);
        if (o is { Values.Length: >= 4 }) n.Orientation = new Quaternion(o.Values[0], o.Values[1], o.Values[2], o.Values[3]);
        ControllerTrack? s = n.Controller(Ctl.Scale);
        if (s is { Values.Length: >= 1 }) n.Scale = s.Values[0];
    }

    private static ControllerTrack[] ReadControllers(ReadOnlySpan<byte> model, int at, Ctx ctx)
    {
        if (ctx.ControllerRecordsRemaining <= 0) { ctx.Clamped++; return Array.Empty<ControllerTrack>(); }
        int clamped = ctx.Clamped;
        nuint count;
        IntPtr vec;
        fixed (byte* mp = model)
            vec = MdlBinaryNative.cxrs_mdl_controllers_new(mp, (nuint)model.Length, (nuint)at, ref clamped, out count);
        ctx.Clamped = clamped;
        try
        {
            int cn = (int)Math.Min((long)count, ctx.ControllerRecordsRemaining);
            if (cn < (long)count) ctx.Clamped++;
            ctx.ControllerRecordsRemaining -= cn;
            if (cn == 0) return Array.Empty<ControllerTrack>();
            MdlBinaryNative.ControllerPlan* ptr = MdlBinaryNative.cxrs_mdl_controllers_ptr(vec);
            var outp = new List<ControllerTrack>(cn);
            for (int i = 0; i < cn; i++)
            {
                MdlBinaryNative.ControllerPlan rec = ptr[i];
                var t = new ControllerTrack
                {
                    Type = rec.CtlType,
                    Columns = rec.Columns,
                    Bezier = rec.Bezier != 0,
                };
                if (rec.HasData != 0)
                {
                    long need = (long)rec.Keys + (long)rec.Keys * rec.Per;
                    if (need <= ctx.ControllerFloatsRemaining)
                    {
                        ctx.ControllerFloatsRemaining -= need;
                        t.Times = new float[rec.Keys];
                        t.Values = new float[rec.Keys * rec.Per];
                        for (int k = 0; k < rec.Keys; k++) t.Times[k] = F(model, rec.TimeByteOff + k * 4);
                        for (int k = 0; k < rec.Keys * rec.Per; k++) t.Values[k] = F(model, rec.ValByteOff + k * 4);
                    }
                    else
                    {
                        ctx.Clamped++;
                    }
                }
                if (!TrackFits(t)) { ctx.Clamped++; continue; }
                outp.Add(t);
            }
            return outp.ToArray();
        }
        finally
        {
            MdlBinaryNative.cxrs_mdl_controllers_free(vec);
        }
    }

    internal static NodeKind KindOf(uint type) => type switch
    {
        TAabb => NodeKind.Aabb,
        TAnimMesh => NodeKind.AnimMesh,
        TDangly => NodeKind.Dangly,
        TSkin => NodeKind.Skin,
        TTrigger => NodeKind.Trigger,
        TTriMesh => NodeKind.TriMesh,
        TEmitter => NodeKind.Emitter,
        TLight => NodeKind.Light,
        TReference => NodeKind.Reference,
        TCamera => NodeKind.Camera,
        _ => NodeKind.Dummy,
    };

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
        return MdlBinaryNative.cxrs_mdl_engine_controller_id(file, cls);
    }

    private static int I(ReadOnlySpan<byte> s, int at) => BinaryPrimitives.ReadInt32LittleEndian(s[at..]);
    private static float F(ReadOnlySpan<byte> s, int at) => BinaryPrimitives.ReadSingleLittleEndian(s[at..]);
    private static Vector3 V3(ReadOnlySpan<byte> s, int at) => new(F(s, at), F(s, at + 4), F(s, at + 8));

    /// <summary>A fixed-width <c>char[]</c> field verbatim, cut at the first NUL: a node name, which the
    /// engine stores with its case and compares case-insensitively.</summary>
    internal static string Text(ReadOnlySpan<byte> s)
    {
        int n = s.IndexOf((byte)0);
        if (n == 0) return "";
        return MdlTok.TextRaw(n < 0 ? s : s[..n]);
    }

    /// <summary>A fixed-width <c>char[]</c> field as a lower-cased string, cut at the first NUL.</summary>
    internal static string Resref(ReadOnlySpan<byte> s)
    {
        int n = s.IndexOf((byte)0);
        if (n == 0) return "";
        return MdlTok.Text(n < 0 ? s : s[..n]);
    }
}
