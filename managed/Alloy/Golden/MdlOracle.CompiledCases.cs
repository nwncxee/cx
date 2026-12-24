using System;
using System.Linq;

namespace CX.Alloy;

internal static partial class MdlOracle
{
    /// <summary>The node types a compiled file states: dummy, light, emitter, camera, reference, the five meshes and the
    /// trigger, and sums of bits that are none of them.</summary>
    private static readonly int[] Types = [1, 3, 5, 9, 0x11, 0x21, 0x61, 0xa1, 0x121, 0x221, 0x421, 0, 2, 0x20, 7, 0x3f, 0x7f, 0x661, 0x3e1, -1];   // not-an-offset: node type flags

    private static byte[] Made(Action<Compiled, int> fill, int type = 0x21)
    {
        var c = new Compiled();
        int root = c.Node(1, "CX_Root"), part = c.Node(type, "Part");
        c.Kids(root, part);
        fill(c, part);
        return c.File();
    }

    /// <summary>One node of each kind with every array it may own.</summary>
    private static Compiled Rich()
    {
        var c = new Compiled("CX_Rich", "C_Super");
        int root = c.Node(1, "CX_Root");
        int mesh = c.Node(0x21, "Mesh"), skin = c.Node(0x61, "Skin"), anim = c.Node(0xa1, "Anim"), dangly = c.Node(0x121, "Dangly"), aabb = c.Node(0x221, "Walk");
        int light = c.Node(3, "Lamp"), emitter = c.Node(5, "Smoke"), reference = c.Node(0x11, "Ref"), camera = c.Node(9, "Eye"), trigger = c.Node(0x421, "Trig");
        c.Kids(root, mesh, light, trigger).Kids(mesh, skin, anim, dangly, aabb).Kids(light, emitter, reference, camera);
        c.Int(root + 0x18, 1);
        c.Tracks(root, [0f, 1f, 0f, 0f, 0f, 1f, 2f, 3f, 0f, 0f, 0.6f, 0.8f, 1.5f], (8, 2, 0, 2, 3), (20, 1, 0, 8, 4), (36, 1, 0, 12, 1));
        c.Tracks(light, [0f, 0.5f, 1f, 0.9f, 0.8f, 0.7f, 0.6f, 0.5f, 0.4f, 0.3f, 0.2f, 14f], (76, 2, 0, 3, 3), (88, 1, 0, 11, 1), (140, 1, 0, 0, 0x11));
        foreach (int at in (int[])[mesh, skin, anim, dangly, aabb]) c.Faces(at, (0, 1, 2), (1, 3, 2), (2, 3, 4)).Verts(at, 5);
        c.Int(mesh + 0x258, c.RawFlts([.. Enumerable.Range(0, 15).Select(i => i * 0.1f)])).Int(mesh + 0x260, c.RawFlts(1f, -1f, 1f, -1f, 1f)).Int(mesh + 0x248, c.RawFlts(1f, 2f, 3f, 4f, 5f));
        for (int s = 1; s < 4; s++) c.Int(mesh + 0x234 + s * 4, c.RawFlts([.. Enumerable.Range(0, 10).Select(i => i + s * 100f)]));
        c.Int(mesh + 0x204, c.Ints(9)).Int(mesh + 0x208, 1).Int(mesh + 0x210, c.Ints(c.RawShorts(0, 1, 2, 1, 3, 2, 2, 3, 4))).Int(mesh + 0x214, 1).Int(mesh + 0x1f8, c.Ints(5, 6)).Int(mesh + 0x1fc, 2);
        c.Int(skin + 0x27c, c.RawFlts(1, 0, 0, 0, 0.5f, 0.5f, 0, 0, 0.25f, 0.25f, 0.25f, 0.25f, 1, 0, 0, 0, 1, 0, 0, 0)).Int(skin + 0x280, c.RawShorts(0, -1, -1, -1, 0, 1, -1, -1, 0, 1, 2, 3, 3, -1, -1, -1, 2, -1, -1, -1));
        c.Int(skin + 0x284, c.Shorts(-1, 0, 1, 2, 3, -1)).Int(skin + 0x288, 6).Int(skin + 0x28c, c.Flts(1, 0, 0, 0, 0.5f, 0.6f, 0.7f, 0.8f)).Int(skin + 0x290, 2);
        c.Int(skin + 0x298, c.Flts(1, 2, 3, 4, 5, 6)).Int(skin + 0x29c, 2).Int(skin + 0x2a4, c.Ints(9, 8, 7)).Int(skin + 0x2a8, 3);
        c.Flt(anim + 0x270, 0.25f).Int(anim + 0x298, c.Flts([.. Enumerable.Range(0, 30).Select(i => i * 0.5f)])).Int(anim + 0x2a0, 2).Int(anim + 0x29c, c.Flts([.. Enumerable.Range(0, 30).Select(i => i * 0.25f)])).Int(anim + 0x2a4, 3);
        c.Int(dangly + 0x270, c.Flts(0, 50, 100, 200, 255)).Int(dangly + 0x274, 5).Flt(dangly + 0x27c, 0.4f).Flt(dangly + 0x280, 5f).Flt(dangly + 0x284, 3f);
        int l = c.Room(0x28), r = c.Room(0x28), t = c.Room(0x28);
        c.Floats(t, 0, 0, 0, 1, 1, 1).Int(t + 0x18, l).Int(t + 0x1c, r).Int(t + 0x20, -1).Int(t + 0x24, 2);
        c.Floats(l, 0, 0, 0, 0.5f, 1, 1).Int(l + 0x20, 0).Floats(r, 0.5f, 0, 0, 1, 1, 1).Int(r + 0x20, 1).Int(aabb + 0x270, t);
        int one = c.Room(8), two = c.Room(8);
        c.Text(one, "FLARE_A").Text(two, "flare_b");
        c.Int(light + 0x80, c.Flts(1, 2)).Int(light + 0x84, 2).Int(light + 0x8c, c.Flts(3, 4, 5)).Int(light + 0x90, 3).Int(light + 0x98, c.Flts(1, 2, 3)).Int(light + 0x9c, 1).Int(light + 0xa4, c.Ints(one, 0, two)).Int(light + 0xa8, 3);
        c.Text(emitter + 0x88, "Fountain").Text(emitter + 0xa8, "Linked").Text(emitter + 0xc8, "Punch-Through").Text(emitter + 0xe8, "FX_Tex").Text(emitter + 0x128, "Chunk").Short(emitter + 0x140, -3);
        c.Text(reference + 0x70, "FX_Ref");
        int aroot = c.Node(1, "CX_Root"), akid = c.Node(0xa1, "Anim");
        c.Kids(aroot, akid).Tracks(akid, [0f, 1f, 5f, 6f], (36, 2, 0, 2, 1)).Verts(akid, 2).Int(akid + 0x298, c.Flts(1, 2, 3, 4, 5, 6)).Int(akid + 0x2a0, 1);
        c.Anims(c.Anim("Walk", aroot, (0.5f, "Hit"), (0.25f, "a_name_of_all_thirty_two_letters")), c.Anim("Still", 0), c.Anim("Same", aroot));
        return c;
    }

    private static void CompiledCases(Action<string, byte[]> b)
    {
        b("rich", Rich().File());
        foreach (int type in Types)
        {
            b($"node of type {type:x}", Made((_, _) => { }, type));
            b($"node of type {type:x} cut short", Made((c, at) => c.Model.RemoveRange(at + 0x70, c.Model.Count - at - 0x70 - 8), type));
        }
        b("shorter than its wrapper", new byte[12]);
        b("eleven bytes", new byte[11]);
        foreach ((string name, Action<Compiled> poke) in ((string, Action<Compiled>)[])
        [
            ("a model size past the file", c => c.ModelSize = 1 << 20), ("a raw size past the file", c => c.RawSize = 1), ("a size below the header", c => c.ModelSize = 0xe7), ("a size of minus one", c => c.ModelSize = -1),
            ("a raw size of minus one", c => c.RawSize = -1), ("sizes that overflow", c => (c.ModelSize, c.RawSize) = (int.MaxValue, int.MaxValue)), ("another geometry", c => c.Model[0x6c] = 5),
            ("a root of nothing", c => c.RootAt = 0), ("a root past the block", c => c.RootAt = 1 << 20), ("a root at the end", c => c.RootAt = c.Model.Count - 4), ("a negative root", c => c.RootAt = -8),
            ("a child past the block", c => c.Kids(c.Root, 1 << 20)), ("a negative child", c => c.Kids(c.Root, -4)), ("children past the block", c => c.Int(c.Root + 0x48, c.Model.Count - 4).Int(c.Root + 0x4c, 9)),
            ("children of a count that overflows", c => c.Int(c.Root + 0x4c, 0x40000001)), ("animations past the block", c => c.Int(0x78, 8).Int(0x7c, 0x40000000)), ("animations at nothing", c => c.Int(0x78, 0).Int(0x7c, 2)),
            ("an animation past the block", c => c.Anims(c.Model.Count + 400, -1)), ("one animation twice", c => { int a = c.Anim("x", 0); c.Anims(a, a, a); }), ("an animation over the model's tree", c => c.Anims(c.Anim("x", c.Root))),
            ("an animation with a broken tree", c => c.Anims(c.Anim("x", c.Model.Count + 999))), ("an animation with a broken child", c => { int r = c.Node(1, "r"); c.Kids(r, -4); c.Anims(c.Anim("x", r)); }),
            ("events past the block", c => { int a = c.Anim("x", 0, (1f, "e")); c.Int(a + 0xbc, 1 << 20).Anims(a); }), ("names with no end", c => { for (int i = 0; i < 64; i++) (c.Model[8 + i], c.Model[0xa8 + i]) = ((byte)'N', (byte)'S'); }),
            ("a node name with no end", c => { for (int i = 0; i < 32; i++) c.Model[c.Root + 0x20 + i] = (byte)(0xc0 + i); }), ("fog off", c => c.Model[0x73] = 0), ("numbers that are none", c => c.Floats(0x88, float.NaN, float.PositiveInfinity, -0f, 0f, 0f, 0f, float.NaN, float.NegativeInfinity)),
        ])
        {
            Compiled c = new();
            int root = c.Node(1, "CX_Root"), part = c.Node(0x21, "Part");
            c.Kids(root, part).Faces(part, (0, 1, 2)).Verts(part, 3);
            poke(c);
            b(name, c.File());
        }
        Loops(b);
        MeshCases(b);
        SkinCases(b);
        TrackCases(b);
        OtherCases(b);
    }

    private static void Loops(Action<string, byte[]> b)
    {
        b("a node that is its own child", Made((c, at) => c.Kids(at, at)));
        b("a ring of nodes", Made((c, at) => c.Kids(at, c.Root)));
        b("one child of two parents", Made((c, at) => { int two = c.Node(1, "two"); c.Kids(c.Root, at, two, at).Kids(two, at).Kids(at, two); }));
        b("three hundred deep", Made((c, at) => { for (int i = 0, up = at; i < 300; i++) { int next = c.Node(1, $"n{i}"); c.Kids(up, next); up = next; } }));
        b("an aabb ring", Made((c, at) => { int t = c.Room(0x28), k = c.Room(0x28); c.Int(t + 0x18, k).Int(t + 0x1c, t).Int(k + 0x18, t).Int(k + 0x1c, 1 << 20).Int(at + 0x270, t); }, 0x221));
        b("an aabb two hundred deep", Made((c, at) => { int up = c.Room(0x28); c.Int(at + 0x270, up); for (int i = 0; i < 200; i++) { int n = c.Room(0x28); c.Int(up + 0x18, n).Int(up + 0x20, i); up = n; } }, 0x221));
        b("an aabb at the end", Made((c, at) => c.Int(at + 0x270, c.Model.Count - 0x20), 0x221));
        b("an aabb before the start", Made((c, at) => c.Int(at + 0x270, -40), 0x221));
    }

    private static void MeshCases(Action<string, byte[]> b)
    {
        void M(string name, Action<Compiled, int> fill, int type = 0x21) => b("mesh " + name, Made((c, at) => { c.Faces(at, (0, 1, 2), (1, 3, 2), (2, 3, 4)).Verts(at, 5); fill(c, at); }, type));
        M("plain", (_, _) => { });
        M("faces and no vertices", (c, at) => c.Short(at + 0x230, 0));
        M("faces past the block", (c, at) => c.Int(at + 0x7c, 1 << 20));
        M("faces of a count that overflows", (c, at) => c.Int(at + 0x7c, 0x7fffffff));
        M("faces at a negative place", (c, at) => c.Int(at + 0x78, -32));
        M("some faces out of range", (c, at) => c.Faces(at, (0, 1, 2), (0, 1, 5), (0xffff, 0, 1), (2, 3, 4)));
        M("all faces out of range", (c, at) => c.Faces(at, (5, 6, 7), (0xffff, 0, 1)));
        foreach (int o in (int[])[0x22c, 0x244, 0x234, 0x238, 0x248, 0x258, 0x260])
        {
            M($"stream {o:x} past the block", (c, at) => c.Int(at + o, c.Raw.Count - 8));
            M($"stream {o:x} of no place", (c, at) => c.Int(at + o, -1));
            M($"stream {o:x} at minus two", (c, at) => c.Int(at + o, -2));
            M($"stream {o:x} at nothing", (c, at) => c.Int(at + o, 0));
        }
        M("tangents and no handedness", (c, at) => c.Int(at + 0x258, 0));
        M("tangents and handedness", (c, at) => c.Int(at + 0x258, 4).Int(at + 0x260, 8));
        void Groups(Compiled c, int at, int[] counts, int[] offsets, int? stated = null, int? listed = null)
            => c.Int(at + 0x204, c.Ints(counts)).Int(at + 0x208, listed ?? counts.Length).Int(at + 0x210, c.Ints(offsets)).Int(at + 0x214, stated ?? offsets.Length);
        M("one group", (c, at) => Groups(c, at, [6], [c.RawShorts(4, 3, 2, 0, 1, 2)]));
        M("one group out of range", (c, at) => Groups(c, at, [6], [c.RawShorts(4, 3, 2, 0, 9, 2)]));
        M("one group that is no triangles", (c, at) => Groups(c, at, [5], [c.RawShorts(4, 3, 2, 0, 1)]));
        M("one group out of range and no faces", (c, at) => { Groups(c, at, [8], [c.RawShorts(4, 3, 2, 0, 9, 2, 1, 2)]); c.Int(at + 0x7c, 0); });
        M("one group past the block", (c, at) => Groups(c, at, [600], [0]));
        M("one group of no place", (c, at) => Groups(c, at, [3], [-1]));
        M("one group of a negative count", (c, at) => Groups(c, at, [-3], [0]));
        M("two groups", (c, at) => Groups(c, at, [3, 6], [c.RawShorts(4, 3, 2), c.RawShorts(0, 1, 2, 2, 1, 0)]));
        M("two groups, the second broken", (c, at) => Groups(c, at, [3, 7], [c.RawShorts(4, 3, 2), c.RawShorts(0, 1, 2, 9, 1, 0, 1)]));
        M("two groups, the first broken", (c, at) => Groups(c, at, [3, 3], [c.RawShorts(9, 3, 2), c.RawShorts(0, 1, 2)]));
        M("more groups than counts", (c, at) => Groups(c, at, [3], [c.RawShorts(4, 3, 2), 0]));
        M("fewer groups than counts", (c, at) => Groups(c, at, [3, 3, 3], [c.RawShorts(4, 3, 2)]));
        M("groups past the block", (c, at) => Groups(c, at, [3], [0], stated: 1 << 20));
        M("counts past the block", (c, at) => Groups(c, at, [3], [0], listed: 1 << 28));
        M("an index list", (c, at) => c.Int(at + 0x21c, c.RawShorts(2, 1, 0)).Int(at + 0x220, 3));
        M("an index list out of range", (c, at) => c.Int(at + 0x21c, c.RawShorts(2, 1, 9)).Int(at + 0x220, 3));
        M("an index list past the block", (c, at) => c.Int(at + 0x21c, 4).Int(at + 0x220, 60_000));
        M("a group and an index list", (c, at) => { Groups(c, at, [3], [c.RawShorts(4, 3, 2)]); c.Int(at + 0x21c, c.RawShorts(2, 1, 0)).Int(at + 0x220, 3); });
        M("leftover faces", (c, at) => c.Int(at + 0x1f8, c.Ints(1, 2, -3)).Int(at + 0x1fc, 3));
        for (int hint = 0; hint < 5; hint++)
        {
            foreach (int type in (int[])[0x21, 0x121, 0xa1]) M($"of {type:x} with a hint of {hint} by its material", (c, at) => c.Text(at + 0x1a8, $"HINT{hint}_mat").Int(at + 0xe4, 0).Int(at + 0x270, c.Flts(1, 2, 3, 4, 5)).Int(at + 0x274, 5), type);
            M($"with a hint of {hint} of its own", (c, at) => c.Int(at + 0xe4, hint));
        }
        M("a hint by its texture", (c, at) => c.Text(at + 0x1a8, "").Text(at + 0xe8, "hint3").Int(at + 0xe4, 0));
        M("no material", (c, at) => c.Text(at + 0x1a8, "").Text(at + 0xe8, "").Int(at + 0xe4, 0));
        M("one group and a split", (c, at) => { Groups(c, at, [9], [c.RawShorts(0, 1, 2, 1, 3, 2, 2, 3, 4)]); c.Text(at + 0x1a8, "hint2").Int(at + 0xe4, 0); });
        M("two groups and a split", (c, at) => { Groups(c, at, [9, 3], [c.RawShorts(0, 1, 2, 1, 3, 2, 2, 3, 4), 0]); c.Text(at + 0x1a8, "hint2").Int(at + 0xe4, 0); });
        M("a second texture of null", (c, at) => c.Text(at + 0x128, "NULL"));
        M("no second texture", (c, at) => c.Text(at + 0x128, ""));
        M("names with no end", (c, at) => { foreach (int o in (int[])[0xe8, 0x128, 0x168, 0x1a8]) for (int i = 0; i < 64; i++) c.Model[at + o + i] = (byte)('A' + i % 26); });
        b("one pool for many meshes", Shared());
    }

    /// <summary>Nodes that all aim at one pool of vertices and faces, until a parse has decoded more than it may.</summary>
    private static byte[] Shared()
    {
        var c = new Compiled();
        int root = c.Node(1, "CX_Root");
        int[] kids = new int[150];
        int faces = c.Room(60_000 * 0x20), pool = c.RawFlts(new float[60_000 * 3]);
        for (int i = 0; i < kids.Length; i++)
        {
            kids[i] = c.Node(0x21, $"m{i}");
            c.Int(kids[i] + 0x78, faces).Int(kids[i] + 0x7c, 60_000).Short(kids[i] + 0x230, 60_000).Int(kids[i] + 0x22c, pool);
        }
        return c.Kids(root, kids).File();
    }

    private static void SkinCases(Action<string, byte[]> b)
    {
        void S(string name, Action<Compiled, int> fill) => b("skin " + name, Made((c, at) =>
        {
            c.Faces(at, (0, 1, 2), (1, 3, 2), (2, 3, 4)).Verts(at, 5);
            c.Int(at + 0x27c, c.RawFlts(1, 0, 0, 0, 0.5f, 0.5f, 0, 0, 0.25f, 0.25f, 0.25f, 0.25f, 1, 0, 0, 0, 1, 0, 0, 0)).Int(at + 0x280, c.RawShorts(0, -1, -1, -1, 0, 1, -1, -1, 0, 1, 2, 3, 3, -1, -1, -1, 2, -1, -1, -1));
            c.Int(at + 0x284, c.Shorts(-1, 0, 1, 2, 3, -1)).Int(at + 0x288, 6);
            fill(c, at);
        }, 0x61));
        S("plain", (_, _) => { });
        S("no weights", (c, at) => c.Int(at + 0x27c, -1));
        S("no bones", (c, at) => c.Int(at + 0x280, -1));
        S("no map", (c, at) => c.Int(at + 0x288, 0));
        S("a map of no slot", (c, at) => c.Int(at + 0x284, c.Shorts(-1, -1, -1)).Int(at + 0x288, 3));
        S("a map past the block", (c, at) => c.Int(at + 0x288, 60_000));
        S("a map past every model", (c, at) => c.Int(at + 0x288, 65_537));
        S("a map of sixty-five slots", (c, at) => c.Int(at + 0x284, c.Shorts([.. Enumerable.Range(0, 66)])).Int(at + 0x288, 66).Int(at + 0x280, c.RawShorts(63, 64, 65, 0, 63, 1, 2, 3, 64, 1, 2, 3, 63, 0, 0, 0, 0, 0, 0, 0)));
        S("weights past the block", (c, at) => c.Int(at + 0x27c, c.Raw.Count - 4));
        S("garbage in one corner", (c, at) => c.Int(at + 0x27c, c.RawFlts(1, 0, 0, 0, 1e30f, 0, 0, 0, float.NaN, 0, 0, 0, -5, 1, 0, 0, 0, 0, 0, 0)));
        S("garbage everywhere", (c, at) => c.Int(at + 0x27c, c.RawFlts([.. Enumerable.Repeat(float.NaN, 20)])));
        S("a hint and a split", (c, at) => c.Text(at + 0x1a8, "hint2").Int(at + 0xe4, 0));
        S("bind arrays past the block", (c, at) => c.Int(at + 0x28c, 8).Int(at + 0x290, 1 << 20).Int(at + 0x298, 8).Int(at + 0x29c, 1 << 20).Int(at + 0x2a4, 8).Int(at + 0x2a8, 1 << 28));
        S("two groups", (c, at) => c.Int(at + 0x204, c.Ints(3, 3)).Int(at + 0x208, 2).Int(at + 0x210, c.Ints(c.RawShorts(0, 1, 2), c.RawShorts(1, 3, 2))).Int(at + 0x214, 2).Int(at + 0x27c, c.RawFlts([.. Enumerable.Range(0, 20).Select(i => i < 4 ? i == 0 ? 1f : 0f : float.NaN)])));
        S("no vertices", (c, at) => c.Short(at + 0x230, 0));
    }

    private static void TrackCases(Action<string, byte[]> b)
    {
        void T(string name, Action<Compiled, int> fill, int type = 1) => b("track " + name, Made(fill, type));
        float[] pool = [.. Enumerable.Range(0, 60).Select(i => i * 0.5f)];
        T("of each width", (c, at) => c.Tracks(at, pool, [.. Enumerable.Range(0, 16).Select(i => (128, 2, 0, 2, i))]));
        T("of each bezier width", (c, at) => c.Tracks(at, pool, [.. Enumerable.Range(0, 16).Select(i => (128, 1, 0, 1, i | 0x10))]));
        T("with high format bits", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 0xe3), (8, 1, 0, 1, 0xf3)));
        T("of no keys", (c, at) => c.Tracks(at, pool, (8, 0, 0, 0, 3), (20, 0, 0, 0, 4), (36, 0, 0, 0, 0)));
        T("too narrow", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 2), (20, 1, 0, 1, 3), (36, 1, 0, 1, 0), (8, 1, 0, 1, 0x11)));
        T("past the pool", (c, at) => c.Tracks(at, pool, (8, 1, 60, 0, 3), (8, 1, 0, 58, 3), (8, 60, 0, 0, 3), (36, 1, 59, 59, 1)));
        T("of a pool past the block", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 3)).Int(at + 0x64, 1 << 20));
        T("of a pool at a negative place", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 3), (36, 0, 0, 0, 1)).Int(at + 0x60, -4));
        T("of a pool at nothing", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 3)).Int(at + 0x60, 0));
        T("records past the block", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 3)).Int(at + 0x58, 1 << 20));
        T("records at a negative place", (c, at) => c.Tracks(at, pool, (8, 1, 0, 1, 3)).Int(at + 0x54, -12));
        T("many over one pool", (c, at) => c.Tracks(at, [.. Enumerable.Range(0, 1200).Select(i => (float)i)], [.. Enumerable.Repeat((128, 200, 0, 0, 5), 40)]));
        T("many nodes over one record array", (c, at) =>
        {
            c.Tracks(at, pool, [.. Enumerable.Repeat((128, 10, 0, 0, 3), 300)]);
            int[] kids = [.. Enumerable.Range(0, 40).Select(i => c.Node(1, $"k{i}"))];
            foreach (int k in kids) for (int o = 0x54; o < 0x68; o++) c.Model[k + o] = c.Model[at + o];
            c.Kids(at, kids);
        });
        T("position and scale", (c, at) => c.Tracks(at, [0f, 1f, 2f, 3f, 4f, 5f, 6f, 7f], (8, 1, 0, 1, 3), (8, 1, 0, 4, 3), (20, 1, 0, 1, 4), (36, 1, 0, 7, 1)), 0x21);
    }

    private static void OtherCases(Action<string, byte[]> b)
    {
        void L(string name, Action<Compiled, int> fill) => b("light " + name, Made(fill, 3));
        L("arrays past the block", (c, at) => { foreach (int o in (int[])[0x80, 0x8c, 0x98, 0xa4]) c.Int(at + o, 8).Int(at + o + 4, 1 << 28); });
        L("textures out of range", (c, at) => c.Int(at + 0xa4, c.Ints(-1, 1 << 20, 0, 8, c.Model.Count + 100)).Int(at + 0xa8, 5));
        L("a texture with no end", (c, at) => { int t = c.Ints(0); int s = c.Room(40); for (int i = 0; i < 40; i++) c.Model[s + i] = (byte)'Q'; c.Int(t, s + 30).Int(at + 0xa4, t).Int(at + 0xa8, 1); });
        void D(string name, Action<Compiled, int> fill) => b("dangly " + name, Made((c, at) => { c.Faces(at, (0, 1, 2), (1, 3, 2), (2, 3, 4)).Verts(at, 5); c.Flt(at + 0x27c, 0.5f).Flt(at + 0x280, 4f).Flt(at + 0x284, 3f); fill(c, at); }, 0x121));
        D("of no constraints", (_, _) => { });
        D("of fewer constraints", (c, at) => c.Int(at + 0x270, c.Flts(0, 100)).Int(at + 0x274, 2));
        D("of odd constraints", (c, at) => c.Int(at + 0x270, c.Flts(float.NaN, -1, 1e30f, 128, 0)).Int(at + 0x274, 5));
        D("of constraints past the block", (c, at) => c.Int(at + 0x270, 8).Int(at + 0x274, 1 << 28));
        void F(string name, Action<Compiled, int> fill) => b("animmesh " + name, Made((c, at) => { c.Faces(at, (0, 1, 2)).Verts(at, 3); fill(c, at); }, 0xa1));
        F("of no frames", (_, _) => { });
        F("of two frames", (c, at) => c.Int(at + 0x298, c.Flts([.. Enumerable.Range(0, 18).Select(i => (float)i)])).Int(at + 0x2a0, 2));
        F("of frames past the block", (c, at) => c.Int(at + 0x298, 8).Int(at + 0x2a0, 1 << 20).Int(at + 0x29c, 8).Int(at + 0x2a4, int.MaxValue));
        F("of negative frames", (c, at) => c.Int(at + 0x298, 8).Int(at + 0x2a0, -1).Int(at + 0x29c, -8).Int(at + 0x2a4, 1));
        F("of three UV frames", (c, at) => c.Int(at + 0x29c, c.Flts([.. Enumerable.Range(0, 18).Select(i => (float)i)])).Int(at + 0x2a4, 3));
    }
}
