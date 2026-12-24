using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace CX.Alloy;

/// <summary>The large models <c>mdlcheck</c> times its parsers over.</summary>
internal static partial class MdlOracle
{
    private const int Side = 224, Bones = 40, Clips = 200, Keys = 10;

    /// <summary>100,352 vertices in two meshes and 200 animations of 40 nodes, each as text and compiled; and a mesh of
    /// 100,000 corners that share nothing.</summary>
    internal static List<Case> Large() =>
    [
        new("100,000 vertices as text", TextMesh()), new("100,000 vertices compiled", CompiledMesh()),
        new("200 animations as text", TextClips()), new("200 animations compiled", CompiledClips()),
        new("100,000 vertices skinned, as text", TextMesh(skinned: true)),
    ];

    private static string Say(FormattableString s) => s.ToString(CultureInfo.InvariantCulture);

    private static float Height(int x, int y) => MathF.Sin(x * 0.1f) * MathF.Cos(y * 0.07f);

    private static IEnumerable<(int A, int B, int C)> Grid()
    {
        for (int y = 0; y + 1 < Side; y++)
            for (int x = 0; x + 1 < Side; x++)
            {
                int at = y * Side + x;
                yield return (at, at + 1, at + Side);
                yield return (at + 1, at + Side + 1, at + Side);
            }
    }

    private static byte[] TextMesh(bool skinned = false)
    {
        var all = new StringBuilder();
        for (int half = 0; half < 2; half++)
        {
            var s = new StringBuilder(" bitmap hint2\n");
            s.Append(Say($" verts {Side * Side}\n"));
            for (int i = 0; i < Side * Side; i++) s.Append(Say($"  {i % Side * 0.1f} {i / Side * 0.1f} {Height(i % Side, i / Side)}\n"));
            s.Append(Say($" tverts {Side * Side}\n"));
            for (int i = 0; i < Side * Side; i++) s.Append(Say($"  {i % Side / 64f} {i / Side / 64f} 0\n"));
            if (skinned)
            {
                s.Append(Say($" weights {Side * Side}\n"));
                for (int i = 0; i < Side * Side; i++) s.Append(Say($"  root {i % 10 / 10f} part{half} {1f - i % 10 / 10f}\n"));
            }
            s.Append(Say($" faces {(Side - 1) * (Side - 1) * 2}\n"));
            foreach ((int a, int b, int c) in Grid()) s.Append(Say($"  {a} {b} {c}  {1 + a / 5000}  {a} {b} {c}  1\n"));
            all.Append(Node(skinned ? "skin" : "trimesh", s.ToString().TrimEnd('\n'), $"part{half}"));
        }
        return Bytes(Geo(all.ToString()));
    }

    private static byte[] CompiledMesh()
    {
        var c = new Compiled();
        int root = c.Node(1, "CX_Root"), one = c.Node(0x21, "One"), two = c.Node(0x21, "Two");
        c.Kids(root, one, two);
        (int A, int B, int C)[] faces = [.. Grid()];
        List<int> corners = [];
        foreach ((int a, int b, int d) in faces) corners.AddRange([a, b, d]);
        foreach (int at in (int[])[one, two])
            c.Faces(at, faces).Verts(at, Side * Side).Text(at + 0x1a8, "hint2").Int(at + 0x204, c.Ints(corners.Count)).Int(at + 0x208, 1)
             .Int(at + 0x210, c.Ints(c.RawShorts([.. corners]))).Int(at + 0x214, 1);
        return c.File();
    }

    private static byte[] TextClips()
    {
        var nodes = new StringBuilder();
        for (int b = 0; b < Bones; b++) nodes.Append(Node("dummy", " position 0 0 1", $"bone{b}", b == 0 ? "root" : $"bone{b - 1}"));
        var s = new StringBuilder(Geo(nodes.ToString()).Replace("donemodel CX_Made\n", "", StringComparison.Ordinal));
        for (int a = 0; a < Clips; a++)
        {
            s.Append(Say($"newanim clip{a} CX_Made\n length 1\n transtime 0.25\n animroot root\n event 0.5 hit\n"));
            for (int b = 0; b < Bones; b++)
            {
                s.Append(Say($" node dummy bone{b}\n  parent {(b == 0 ? "NULL" : $"bone{b - 1}")}\n  positionkey {Keys}\n"));
                for (int k = 0; k < Keys; k++) s.Append(Say($"   {k / 9f} {b * 0.1f} {k * 0.2f} {a * 0.01f}\n"));
                s.Append(Say($"  orientationkey {Keys}\n"));
                for (int k = 0; k < Keys; k++) s.Append(Say($"   {k / 9f} 0 0 1 {k * 0.3f + a * 0.01f}\n"));
                s.Append(" endnode\n");
            }
            s.Append(Say($"doneanim clip{a} CX_Made\n"));
        }
        return Bytes(s.Append("donemodel CX_Made\n").ToString());
    }

    private static byte[] CompiledClips()
    {
        var c = new Compiled();
        int root = Chain(false);
        c.Root = root;
        var clips = new int[Clips];
        for (int a = 0; a < Clips; a++) clips[a] = c.Anim($"clip{a}", Chain(true), (0.5f, "hit"));
        return c.Anims(clips).File();

        int Chain(bool keyed)
        {
            var pool = new float[Keys * 8];
            for (int k = 0; k < Keys; k++) (pool[k], pool[Keys + k * 3], pool[Keys * 4 + k * 4 + 3]) = (k / 9f, k * 0.2f, 1f);
            var at = new int[Bones];
            for (int b = 0; b < Bones; b++)
            {
                at[b] = c.Node(1, $"bone{b}");
                if (keyed) c.Tracks(at[b], pool, (8, Keys, 0, Keys, 3), (20, Keys, 0, Keys * 4, 4));
            }
            for (int b = 0; b + 1 < Bones; b++) c.Kids(at[b], at[b + 1]);
            return at[0];
        }
    }
}
