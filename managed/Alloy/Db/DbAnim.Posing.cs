using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy.Db;

/// <summary>The pose step's half in Rust (<c>cx_core::alloy::db::posing</c>): what a run makes of the parts of an object and of the pieces it
/// wears is one call, which comes back with a question when an animation was not stated yet, or when a mesh changes its shape.</summary>
public static unsafe partial class DbAnim
{
    private enum PoseAsk { Nothing, Fit, Piece, Morph }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseRequest
    {
        /// <summary>The ids of the animation and of the model the object shows from afar, 0 for none.</summary>
        public ulong Anim;
        public int Obj;
        public uint Far;
        public float T, Scale, W;
        public int Pass;
        public bool Curved, Driven, Pad0, Pad1, Pad2, Pad3, Pad4, Pad5;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseQuestion
    {
        public ulong Fit;
        public int Obj, Part, Node, Far;
        public uint Model, Pad;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseHead
    {
        public PoseRequest Request;
        public PoseQuestion Question;
        public int* Moved;
        public int MovedN, Wrote, Placed;
        public int Posed, Controllers, Pieces, Unbound, Beziers, Untaken, Lit, Unlit, Crammed;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseTrack
    {
        public float* Times, Values;
        public int TimesN, ValuesN, Kind, Columns;
        public bool Bezier, Varies;
        public byte Pad0, Pad1, Pad2, Pad3, Pad4, Pad5;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseNode { public int Tracks, Morphs; }

    /// <summary>What a node of a model has before an animation drives it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct PoseRest
    {
        public int Node, Burst;
        public Vector3 Colour;
        public float Radius, Mul;
        public int Pad;
        public EmitterTable.Block Block;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PoseHeld
    {
        public int Anims, Fits;
        public long Bytes, Stated, Gone;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PoseLocal
    {
        public Vector3 Pos;
        public Quaternion Rot;
        public float Scale;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_posing_new(IntPtr emitters, XformRow* rows, PoseHead** head, int* layout, int n);
    [DllImport("cxrs")] private static extern ulong cxrs_posing_state(IntPtr t, PoseNode* nodes, int nodesN, PoseTrack* tracks, int tracksN);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_posing_knows(IntPtr t, ulong anim);
    [DllImport("cxrs")] private static extern ulong cxrs_posing_fit(IntPtr t, uint model, ulong anim, int under, int* drives, int drivesN, int bound, int nodes, PoseRest* rests, int restsN);
    [DllImport("cxrs")] private static extern void cxrs_posing_forget(IntPtr t, ulong anim);
    [DllImport("cxrs")] private static extern PoseAsk cxrs_posing_pose(IntPtr t);
    [DllImport("cxrs")] private static extern PoseAsk cxrs_posing_answered(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_posing_sample(IntPtr t, ulong anim, int node, float at, float scale, byte curved, PoseLocal* to);
    [DllImport("cxrs")] private static extern void cxrs_posing_held(IntPtr t, PoseHeld* to);

    private static IntPtr OpenPosing(out PoseHead* head)
    {
        PoseRequest r; PoseQuestion q; PoseHead h; PoseTrack t; PoseNode n; PoseRest e; PoseHeld l;
        ReadOnlySpan<int> layout =
        [
            sizeof(PoseRequest), Lies(&r, &r.Anim), Lies(&r, &r.Obj), Lies(&r, &r.Far), Lies(&r, &r.T), Lies(&r, &r.Scale), Lies(&r, &r.W), Lies(&r, &r.Pass), Lies(&r, &r.Curved), Lies(&r, &r.Driven), Lies(&r, &r.Pad0),
            sizeof(PoseQuestion), Lies(&q, &q.Fit), Lies(&q, &q.Obj), Lies(&q, &q.Part), Lies(&q, &q.Node), Lies(&q, &q.Far), Lies(&q, &q.Model), Lies(&q, &q.Pad),
            sizeof(PoseHead), Lies(&h, &h.Request), Lies(&h, &h.Question), Lies(&h, &h.Moved), Lies(&h, &h.MovedN), Lies(&h, &h.Wrote), Lies(&h, &h.Placed), Lies(&h, &h.Posed), Lies(&h, &h.Controllers),
            Lies(&h, &h.Pieces), Lies(&h, &h.Unbound), Lies(&h, &h.Beziers), Lies(&h, &h.Untaken), Lies(&h, &h.Lit), Lies(&h, &h.Unlit), Lies(&h, &h.Crammed),
            sizeof(PoseTrack), Lies(&t, &t.Times), Lies(&t, &t.Values), Lies(&t, &t.TimesN), Lies(&t, &t.ValuesN), Lies(&t, &t.Kind), Lies(&t, &t.Columns), Lies(&t, &t.Bezier), Lies(&t, &t.Varies), Lies(&t, &t.Pad0),
            sizeof(PoseNode), Lies(&n, &n.Tracks), Lies(&n, &n.Morphs),
            sizeof(PoseRest), Lies(&e, &e.Node), Lies(&e, &e.Burst), Lies(&e, &e.Colour), Lies(&e, &e.Radius), Lies(&e, &e.Mul), Lies(&e, &e.Pad), Lies(&e, &e.Block),
            sizeof(PoseHeld), Lies(&l, &l.Anims), Lies(&l, &l.Fits), Lies(&l, &l.Bytes), Lies(&l, &l.Stated), Lies(&l, &l.Gone),
            sizeof(EmitterTable.Block),
        ];
        static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
        IntPtr made;
        fixed (PoseHead** to = &head) fixed (int* at = layout) made = cxrs_posing_new(EmitterTable.Handle, _place.Rows, to, at, layout.Length);
        if (made == IntPtr.Zero) throw new InvalidOperationException("the pose step's structs are not Rust's");
        return made;
    }

    // counted there, and said and begun anew by the period's line
    private static ref int _posed => ref _posing->Posed;
    private static ref int _controllers => ref _posing->Controllers;
    /// <summary>Pieces whose pose came from the object they are grafted onto.</summary>
    private static ref int _graftPosed => ref _posing->Pieces;
    private static ref int _unbound => ref _posing->Unbound;
    private static ref int _bezier => ref _posing->Beziers;
    private static ref int _offChannel => ref _posing->Untaken;
    private static ref int _litWrites => ref _posing->Lit;
    /// <summary>Light tracks with no DB column (shadow radius, vertical displacement), sampled by nobody.
    /// Named in the period line so "that light does not flicker right" has a line to check.</summary>
    private static ref int _litUncarried => ref _posing->Unlit;

    /// <summary>How many animations Rust holds, how they fit models, and what that takes.</summary>
    internal static PoseHeld PosesHeld { get { PoseHeld h; cxrs_posing_held(_poser, &h); return h; } }

    /// <summary>Apply run <paramref name="s"/> of <paramref name="anim"/> to <paramref name="obj"/>'s parts at
    /// weight <paramref name="w"/>. True when anything of them changed.</summary>
    private static bool Pose(DbId obj, AnimDef anim, int s, float w) => Pose(obj, anim, s, w, out _);

    /// <inheritdoc cref="Pose(DbId, AnimDef, int, float)"/>
    /// <param name="xform">whether where one of its own parts stands did.</param>
    private static bool Pose(DbId obj, AnimDef anim, int s, float w, out bool xform)
    {
        int i = obj.Index;
        ref PoseRequest r = ref _posing->Request;
        (r.Obj, r.Anim, r.Far, r.T, r.Scale, r.W) = (i, anim.PoseRow, SceneDb.ObjLodShown[i] == 0 ? 0 : FarModel(i)?.EmitterRow ?? 0, _rTime[s], _rPosScale[s], w);
        (r.Pass, r.Curved, r.Driven) = (_frame, AnimKnobs.Curves.V, ChannelSink != null);
        for (PoseAsk what = cxrs_posing_pose(_poser); what != PoseAsk.Nothing; what = cxrs_posing_answered(_poser)) AnswerPose(what, i, anim, ref _posing->Question);
        // what a piece moved is composed and skinned with whoever wears it
        for (int k = 0; k < _posing->MovedN; k++)
            if (_posing->Moved[k] is int m && (m == i || !Grafted(m)) && NeedsActive(m)) ActiveAdd(m);
        xform = _posing->Placed != 0;
        return _posing->Wrote != 0;
    }

    /// <summary>The SHOWN .lod alternate animates too, as the engine's does: SetLODModel swaps it in at Gob+0x90/+0x68, the very pair
    /// AnimateHierarchy reads.</summary>
    private static ModelDef? FarModel(int i) => SceneDb.ObjLodShown[i] switch { 1 => SceneDb.ObjSeamLodModel1[i], 2 => SceneDb.ObjSeamLodModel2[i], _ => null };

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void AnswerPose(PoseAsk what, int i, AnimDef anim, ref PoseQuestion q)
    {
        q.Fit = 0;
        switch (what)
        {
            case PoseAsk.Fit:
                if ((q.Far != 0 ? FarModel(i) : SceneDb.ObjModel[i]) is { } model) q.Fit = StateFit(ModelCache.Bind(model, anim), -1);
                break;
            case PoseAsk.Piece:
                if (SceneDb.ObjModel[q.Obj] is not { } piece) break;
                int under = q.Node < 0 ? 0 : ChildOf(anim, q.Node, piece);
                if (under < 0 || ModelCache.BindUnder(piece, anim, under) is not { Bound: > 0 } bind) break;
                q.Fit = StateFit(bind, q.Node);
                break;
            case PoseAsk.Morph:
                int before = _morphs;
                Morph(q.Part, anim.Nodes[q.Node].AnimMesh!, _posing->Request.T, _posing->Request.W);
                q.Fit = _morphs != before ? 1u : 0u;
                break;
        }
        if (_posing->Crammed != 0 && !_crammed.Said) SayCrammed();
    }

    private sealed class CrammedState { internal bool Said; }
    private static readonly CrammedState _crammed = new();

    private static void SayCrammed()
    {
        if (_log is not { } log) return;
        _crammed.Said = true;
        PoseHeld held = PosesHeld;
        log.Always($"DbAnim: more animations play at once than there is room for ({held.Anims} on {held.Fits} models, {held.Bytes >> 20} MB). "
                   + "Everybody moves as they should, but the frame rate may suffer.");
    }

    /// <summary>The child of animation node <paramref name="under"/> that carries the name of <paramref name="piece"/>'s root, or -1. A piece is
    /// scoped to its anchor as <c>AnimateHierarchy</c> @0x599990 is: from the animation root instead, a custom leg takes the hip track.</summary>
    private static int ChildOf(AnimDef anim, int under, ModelDef piece)
    {
        if (piece.Nodes.Length == 0) return -1;
        for (int j = 0; j < anim.Nodes.Length; j++)
            if (anim.Nodes[j].Parent == under && string.Equals(anim.Nodes[j].Name, piece.Nodes[0].Name, StringComparison.OrdinalIgnoreCase)) return j;
        return -1;
    }

    // ---- an animation and how it goes on a model, said once ----

    private static ulong StateAnim(AnimDef anim)
    {
        if (anim.PoseRow != 0 && cxrs_posing_knows(_poser, anim.PoseRow) != 0) return anim.PoseRow;
        var nodes = new PoseNode[anim.Nodes.Length];
        var tracks = new List<PoseTrack>();
        for (int a = 0; a < nodes.Length; a++)
        {
            AnimNode n = anim.Nodes[a];
            nodes[a] = new PoseNode { Tracks = n.Controllers.Length, Morphs = n.AnimMesh != null ? 1 : 0 };
            foreach (ControllerTrack c in n.Controllers)
            {
                ReadOnlySpan<float> times = c.Times, values = c.Values;   // (which stay where they are for as long as the track is held)
                tracks.Add(new PoseTrack
                {
                    Times = (float*)Unsafe.AsPointer(ref MemoryMarshal.GetReference(times)), Values = (float*)Unsafe.AsPointer(ref MemoryMarshal.GetReference(values)), TimesN = times.Length, ValuesN = values.Length,
                    Kind = c.Type, Columns = c.Columns, Bezier = c.Bezier, Varies = c.Varies,
                });
            }
        }
        fixed (PoseNode* n = nodes) fixed (PoseTrack* t = CollectionsMarshal.AsSpan(tracks)) anim.PoseRow = cxrs_posing_state(_poser, n, nodes.Length, t, tracks.Count);
        GC.KeepAlive(anim);
        return anim.PoseRow;
    }

    /// <summary>States <paramref name="bind"/>, whose model hangs under node <paramref name="under"/> of its animation, or under none when that is
    /// below 0.</summary>
    private static ulong StateFit(ModelCache.AnimBinding bind, int under)
    {
        ulong anim = StateAnim(bind.Anim);
        _posing->Request.Anim = anim;
        if (anim == 0) return 0;
        var rests = new List<PoseRest>();
        for (int a = 0; a < bind.Node.Length; a++)
        {
            if ((uint)bind.Node[a] >= (uint)bind.Model.Nodes.Length) continue;
            NodeDef nd = bind.Model.Nodes[bind.Node[a]];
            if (!NeedsRest(nd, bind.Anim.Nodes[a])) continue;
            var rest = new PoseRest { Node = bind.Node[a], Colour = Vector3.One, Radius = 1f, Mul = 1f, Burst = DbEmitterChannels.IsBurst(nd) ? 1 : 0 };
            if (nd.Controller(Ctl.LightColor) is { Values.Length: >= 3 } c) rest.Colour = new Vector3(c.Values[0], c.Values[1], c.Values[2]);
            if (nd.Controller(Ctl.LightRadius) is { Values.Length: > 0 } r) rest.Radius = r.Values[0];
            if (nd.Controller(Ctl.LightMultiplier) is { Values.Length: > 0 } m) rest.Mul = m.Values[0];
            DbEmitterChannels.RestOf(nd, ref rest.Block);
            rests.Add(rest);
        }
        fixed (int* node = bind.Node) fixed (PoseRest* at = CollectionsMarshal.AsSpan(rests))
            return cxrs_posing_fit(_poser, EmitterModels.RowOf(bind.Model), anim, under, node, bind.Node.Length, bind.Bound, bind.Model.Nodes.Length, at, rests.Count);
    }

    /// <summary>Whether <paramref name="by"/> drives more of the node than where it is, how it is turned, its size, and the alpha and glow of a
    /// mesh, whose parts have what they are drawn with from the start.</summary>
    private static bool NeedsRest(NodeDef nd, AnimNode by)
    {
        bool mesh = nd.Kind is NodeKind.TriMesh or NodeKind.Skin or NodeKind.Dangly or NodeKind.AnimMesh or NodeKind.Aabb;
        foreach (ControllerTrack c in by.Controllers)
            if (c.Type is not (Ctl.Position or Ctl.Orientation or Ctl.Scale) && !(mesh && c.Type is Ctl.Alpha or Ctl.SelfIllumColor)) return true;
        return false;
    }

    /// <summary>A check changed <paramref name="anim"/> or a model it goes on, which nothing else does: it is said anew.</summary>
    internal static void RestateAnim(AnimDef anim) { if (anim.PoseRow != 0) cxrs_posing_forget(_poser, anim.PoseRow); }

    /// <summary>What <paramref name="anim"/> makes of a node of <paramref name="model"/> at <paramref name="t"/>, whatever it does not drive as it is.</summary>
    private static void Sample(ModelDef model, AnimDef anim, int node, float t, float posScale, ref Vector3 pos, ref Quaternion rot, ref float scale)
    {
        int a = Array.IndexOf(ModelCache.Bind(model, anim).Node, node);
        if (a < 0) return;
        var to = new PoseLocal { Pos = pos, Rot = rot, Scale = scale };
        cxrs_posing_sample(_poser, StateAnim(anim), a, t, posScale, AnimKnobs.Curves.V ? (byte)1 : (byte)0, &to);
        (pos, rot, scale) = (to.Pos, to.Rot, to.Scale);
    }
}
