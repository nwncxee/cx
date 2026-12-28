using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary><b>The light rig</b>: which lights a frame has, in what order, and what the clusters, the bake, the shadow maps and the fluids read of
/// each. It is Rust's (<c>cx_core::alloy::db::rig</c>), walked in one call a frame, and read in place through <see cref="FrameInputs"/>.
/// <para>What a light's model and its owner make of it C# tells, in one <see cref="Fact"/> a light (<see cref="DbInputs.FactsOfAll"/>).</para></summary>
internal static unsafe class LightRig
{
    /// <summary>How a frame came by its lights (<c>rig::how</c>).</summary>
    internal enum How
    {
        /// <summary>The rows of the last frame stand.</summary>
        Kept,
        /// <summary>The lights that stand kept their rows, and the bake has not to hear of them.</summary>
        Replayed,
        /// <summary>The lights that stand were taken as they were, and the bake is to hear of all.</summary>
        Partial,
        Whole,
        /// <summary>Nothing was done: the facts have to be of every light.</summary>
        Asks,
    }

    /// <summary><c>rig::flags</c>.</summary>
    [Flags]
    internal enum Flag : uint
    {
        None = 0, HaveArea = 1 << 0, Night = 1 << 1, SunAmbient = 1 << 2, SunDiffuse = 1 << 3,
        /// <summary>The bake asks to be told of every light; its set is another than the one the rig was walked with; or it was told of those
        /// that stand and has none of the others.</summary>
        Wants = 1 << 4, BakeMoved = 1 << 5, Synced = 1 << 6,
        /// <summary>The facts are of every light.</summary>
        Whole = 1 << 7,
    }

    /// <summary><c>rig::facts</c>.</summary>
    [Flags]
    internal enum Is : uint { None = 0, Known = 1 << 0, Static = 1 << 1, Carried = 1 << 2 }

    /// <summary><c>rig::did</c>.</summary>
    [Flags]
    internal enum Has : uint { None = 0, Ambient = 1 << 0, Diffuse = 1 << 1, Sun = 1 << 2, FadeLater = 1 << 3 }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public Vector3 Ambient, Diffuse, SunAmbient, SunDiffuse;
        public float RadiusMult, Flicker, Time, Overbright, Directional;
        public uint Scene, Blind;
        public int Fade;
        public Flag Flags;
    }

    /// <summary>What C# knows of a light: the verdicts, and between which values an animation makes its reach and its strength pulse, 0 for none.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Fact
    {
        public Is Flags;
        public DbInputs.PulseRange Reach, Strength;
    }

    /// <summary>A light that is looked at each frame: a row of <see cref="SceneDb.Lights"/>, or a place among those that are filed.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Ref
    {
        public int Index, Tile;
    }

    /// <summary>What a part's light has while no animation drives it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Rest
    {
        public Vector3 Colour;
        public float Radius, Multiplier;
        public bool Ambient, Shadow;
    }

    /// <summary>A light the bake may take into its set, and its row, below 0 for one that does not light this frame.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Candidate
    {
        /// <summary>The id its row has, and above its 32 bits whose turn it is to have that row.</summary>
        public IntPtr Id;
        public Vector3 Pos;
        public float Reach;
        public Vector3 Colour;
        public int Row;
    }

    /// <summary>What a walk came to: the first <see cref="Still"/> candidates are lights that stand, <see cref="Plain"/> are lights the bake
    /// counts and has no other use for, and the area's own light is clamped and not yet through the gamma.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Did
    {
        public Candidate* Candidates;
        public int Count, Still, Plain;
        public How How;
        public Has Flags;
        public Vector3 Ambient, Diffuse, ToLight, Travel;
    }

    /// <summary>Of the last walk. <see cref="Fixed"/> is written here: the lights the bake has.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Counts
    {
        public int Walked, Tile, Deduped, Admitted, Fixed, Skipped, Off, NoReach, NoStrength, Black, Posed, Ambient, Diffuse;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Head
    {
        public long Reused;
        public int Count, Live, Casters;
        public uint Scene;
        public int Ghosts, Filed;
        public uint Rev;
        public int Spilled, Refs, InPlace;
        public Counts Counts;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Head* Head;
        public Vector4* PosRange;
        public Vector3* Colour;
        public IntPtr* Id;
        public int* Slot, SetIndex;
        public bool* Ambient, Fixed;
        public IntPtr* CasterId;
        public Vector3* CasterPos;
        public float* CasterReach;
        public Vector3* CasterColour;
        public bool* CasterCarried;
        public int* Part, IndexOf;
        public Fact* Facts;
        public Ref* LookedAt;
        public int Rows, Parts;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_rig_new(View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_rig_walk(IntPtr t, Pass* pass, Did* did);
    [DllImport("cxrs")] private static extern void cxrs_rig_fade(IntPtr t, int frames);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_rig_file(IntPtr t, int part, Rest* rest);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_rig_drop(IntPtr t, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_rig_bind(IntPtr t, IntPtr* cubes, int n);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_rig_tell(IntPtr t, byte what);

    [DllImport("cxrs")] private static extern void cxrs_rig_audit(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_rig_audited(IntPtr t, int k, byte** name, int* len);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;

    private static IntPtr Open(out View view)
    {
        Pass p; Fact f; Ref r; Rest e; Candidate c; Did d; Counts n; Head h; View v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Ambient), At(&p, &p.Diffuse), At(&p, &p.SunAmbient), At(&p, &p.SunDiffuse), At(&p, &p.RadiusMult),
            At(&p, &p.Flicker), At(&p, &p.Time), At(&p, &p.Overbright), At(&p, &p.Directional), At(&p, &p.Scene), At(&p, &p.Blind), At(&p, &p.Fade),
            At(&p, &p.Flags),
            sizeof(Fact), At(&f, &f.Flags), At(&f, &f.Reach.Lo), At(&f, &f.Reach.Hi), At(&f, &f.Strength.Lo), At(&f, &f.Strength.Hi),
            sizeof(Ref), At(&r, &r.Index), At(&r, &r.Tile),
            sizeof(Rest), At(&e, &e.Colour), At(&e, &e.Radius), At(&e, &e.Multiplier), At(&e, &e.Ambient), At(&e, &e.Shadow),
            sizeof(Candidate), At(&c, &c.Id), At(&c, &c.Pos), At(&c, &c.Reach), At(&c, &c.Colour), At(&c, &c.Row),
            sizeof(Did), At(&d, &d.Candidates), At(&d, &d.Count), At(&d, &d.Still), At(&d, &d.Plain), At(&d, &d.How), At(&d, &d.Flags),
            At(&d, &d.Ambient), At(&d, &d.Diffuse), At(&d, &d.ToLight), At(&d, &d.Travel),
            sizeof(Counts), At(&n, &n.Walked), At(&n, &n.Tile), At(&n, &n.Deduped), At(&n, &n.Admitted), At(&n, &n.Fixed), At(&n, &n.Skipped),
            At(&n, &n.Off), At(&n, &n.NoReach), At(&n, &n.NoStrength), At(&n, &n.Black), At(&n, &n.Posed), At(&n, &n.Ambient), At(&n, &n.Diffuse),
            sizeof(Head), At(&h, &h.Reused), At(&h, &h.Count), At(&h, &h.Live), At(&h, &h.Casters), At(&h, &h.Scene), At(&h, &h.Ghosts),
            At(&h, &h.Filed), At(&h, &h.Rev), At(&h, &h.Spilled), At(&h, &h.Refs), At(&h, &h.InPlace), At(&h, &h.Counts),
            sizeof(View), At(&v, &v.Head), At(&v, &v.PosRange), At(&v, &v.Colour), At(&v, &v.Id), At(&v, &v.Slot), At(&v, &v.SetIndex),
            At(&v, &v.Ambient), At(&v, &v.Fixed), At(&v, &v.CasterId), At(&v, &v.CasterPos), At(&v, &v.CasterReach), At(&v, &v.CasterColour),
            At(&v, &v.CasterCarried), At(&v, &v.Part), At(&v, &v.IndexOf), At(&v, &v.Facts), At(&v, &v.LookedAt), At(&v, &v.Rows), At(&v, &v.Parts),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout) t = cxrs_rig_new(to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the light rig's structs are not Rust's");
        return t;
    }

    private static readonly Head* _head = _view.Head;
    internal static ref Head Now => ref *_head;

    /// <summary>The rows, by light: where and how far, in what colour, whose, which cube of shadow maps, which place in the bake's set, whether it is
    /// ambient, and whether the bake has it.</summary>
    internal static readonly Col<Vector4> PosRange = new(_view.PosRange, _view.Rows);
    internal static readonly Col<Vector3> Colour = new(_view.Colour, _view.Rows);
    internal static readonly Col<IntPtr> Id = new(_view.Id, _view.Rows);
    internal static readonly Col<int> Slot = new(_view.Slot, _view.Rows), SetIndex = new(_view.SetIndex, _view.Rows);
    internal static readonly Col<bool> Ambient = new(_view.Ambient, _view.Rows), Fixed = new(_view.Fixed, _view.Rows);
    /// <summary>The lights that may cast a shadow.</summary>
    internal static readonly Col<IntPtr> CasterId = new(_view.CasterId, _view.Rows);
    internal static readonly Col<Vector3> CasterPos = new(_view.CasterPos, _view.Rows), CasterColour = new(_view.CasterColour, _view.Rows);
    internal static readonly Col<float> CasterReach = new(_view.CasterReach, _view.Rows);
    internal static readonly Col<bool> CasterCarried = new(_view.CasterCarried, _view.Rows);
    /// <summary>The part of each light that is filed, and by part its place among them and 1, 0 for none.</summary>
    internal static readonly Lent<int> Part = new(_view.Part, _view.Rows), IndexOf = new(_view.IndexOf, _view.Parts);
    /// <summary>Written before a walk: of the lights in <see cref="LookedAt"/>, or of all.</summary>
    internal static readonly Col<Fact> Facts = new(_view.Facts, _view.Rows);
    internal static readonly Lent<Ref> LookedAt = new(_view.LookedAt, _view.Rows);

    internal static Did Walk(in Pass pass)
    {
        Did did;
        fixed (Pass* p = &pass) cxrs_rig_walk(_table, p, &did);
        return did;
    }

    /// <summary>Writes into <see cref="Slot"/> which of <paramref name="cubes"/> each light has, with which the shadow slot of the frame is
    /// done; how many have one.</summary>
    internal static int Bind(ReadOnlySpan<IntPtr> cubes) { fixed (IntPtr* at = cubes) return cxrs_rig_bind(_table, at, cubes.Length); }

    /// <summary>Fades out who is gone over <paramref name="frames"/>: when the walk left it for later, and for a check.</summary>
    internal static void Fade(int frames) => cxrs_rig_fade(_table, frames);
    internal static void File(int part, Rest rest) => cxrs_rig_file(_table, part, &rest);
    internal static void Drop(int part) => cxrs_rig_drop(_table, part);
    /// <summary>Something changed that no light says of itself: the next walk is a whole one.</summary>
    internal static void Changed() => cxrs_rig_tell(_table, 0);
    internal static void DropAll() => cxrs_rig_tell(_table, 1);
    /// <summary>The lights of the last frame were another area's, and do not fade out in this one.</summary>
    internal static void Revoke() => cxrs_rig_tell(_table, 2);
    /// <summary>For a check: the next walk is a whole one, and with <paramref name="all"/> as if it were the first.</summary>
    internal static void ForgetForCheck(bool all) => cxrs_rig_tell(_table, all ? (byte)4 : (byte)3);

    /// <summary>What the last whole walk through the lights found that speaks of a part or a tile that does not know of it, by kind; the kinds it
    /// found none of are left out. A walk of the rig looks at a share of them, and at all of them in 256.</summary>
    internal static string Audited()
    {
        var said = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_rig_audited(_table, k, &name, &len)) >= 0; k++)
            if (found != 0) said.Append(said.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return said.ToString();
    }

    /// <summary>As <see cref="Audited"/>, of all of them as they are now, for a check.</summary>
    internal static string AuditedNow() { cxrs_rig_audit(_table); return Audited(); }
}
