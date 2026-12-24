using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;

namespace CX.Alloy;

internal static partial class MdlOracle
{
    /// <summary>A made model: what it is called in the table, the name it is parsed under and its bytes.</summary>
    internal readonly record struct Case(string Name, byte[] File);

    private static byte[] Bytes(string text) => Encoding.Latin1.GetBytes(text);

    /// <summary>A text of this file with the line ends the table was recorded with, whatever the checkout made of them.</summary>
    private static string Unix(string text) => text.ReplaceLineEndings("\n");

    /// <summary>Every made model, in the table's order.</summary>
    internal static List<Case> Cases()
    {
        List<Case> all = [];
        void A(string name, string text) => all.Add(new Case("ascii " + name, Bytes(text)));
        void B(string name, byte[] file) => all.Add(new Case("binary " + name, file));
        Files(A);
        Fields(A);
        Tracks(A);
        Arrays(A);
        Meshes(A);
        Skins(A);
        Moving(A);
        Trees(A);
        Animations(A);
        Hostile(A);
        CompiledCases(B);
        return all;
    }

    /// <summary><paramref name="nodes"/> under one root in the usual frame of a file.</summary>
    private static string Geo(string nodes) =>
        $"newmodel CX_Made\nsetsupermodel CX_Made null\nbeginmodelgeom CX_Made\nnode dummy Root\nparent NULL\nendnode\n{nodes}endmodelgeom CX_Made\ndonemodel CX_Made\n";

    private static string Node(string type, string fields, string name = "part", string parent = "root") => $"node {type} {name}\n parent {parent}\n{fields}\nendnode\n";

    private static readonly string Quad = Unix("""
         verts 4
          0 0 0
          1 0 0
          1 1 0
          0 1 0.5
         tverts 4
          0 0 0
          1 0 0
          1 1 0
          0 1 0
         faces 2
          0 1 2 1 0 1 2 7
          0 2 3 1 0 2 3 8

        """);

    private static string Lines(IEnumerable<string> lines) => string.Join('\n', lines);
    private static string Lines(int n, Func<int, string> line) => Lines(Enumerable.Range(0, n).Select(line));
    private static string F(float f) => f.ToString("R", CultureInfo.InvariantCulture);

    /// <summary>The file as a whole: its commands, its line ends, what is left out and what comes twice.</summary>
    private static void Files(Action<string, string> a)
    {
        a("empty", "");
        a("eleven bytes", "newmodel ab");
        a("twelve bytes", "newmodel abc");
        a("no nodes", "newmodel abc\nbeginmodelgeom abc\nendmodelgeom abc\n");
        a("plain", Geo(Node("trimesh", Quad)));
        a("no newline at the end", Geo(Node("trimesh", Quad)).TrimEnd('\n'));
        a("carriage returns", Geo(Node("trimesh", Quad)).Replace("\n", "\r\n"));
        a("carriage returns alone", Geo(Node("trimesh", Quad)).Replace('\n', '\r'));
        a("doubled carriage returns", Geo(Node("trimesh", Quad)).Replace("\n", "\r\r\n"));
        a("newline before return", Geo(Node("trimesh", Quad)).Replace("\n", "\n\r"));
        a("tabs", Geo(Node("trimesh", Quad)).Replace(' ', '\t'));
        a("tabs inside the block", Geo(Node("trimesh", Quad.Replace(" ", "\t \t"))));
        a("form feeds", Geo(Node("trimesh", Quad)).Replace(" 1 ", " \f1\v"));
        a("comments", "# one\n  # two\n" + Geo("# three\n" + Node("trimesh", " # four\n" + Quad + "#five")) + "# six");
        a("comment inside an array", Geo(Node("trimesh", " verts 3\n0 0 0\n# 1 2 3\n4 5 6\n faces 1\n0 1 2 0 0 0 0 0")));
        a("equal signs", "newmodel=CX_Eq\nclassification = = tile\nsetanimationscale=0.5\n" + Geo(""));
        a("commands in capitals", Geo(Node("trimesh", Quad)).Replace("beginmodelgeom", "BeginModelGeom"));
        a("fields in capitals", Geo(Node("TRIMESH", Quad.ToUpperInvariant())));
        a("node in capitals", Geo("NODE dummy x\nendnode\n"));
        a("end inside a word", Geo(Node("dummy", " position 1 2 3") + "endless\n" + Node("dummy", " position 4 5 6", "late")));
        a("done inside a word", Geo("donesomething\n" + Node("dummy", "", "late")));
        a("End in capitals", Geo("End\nDONE\n" + Node("dummy", "", "late")));
        a("no end", "newmodel CX_Made\nbeginmodelgeom CX_Made\nnode dummy Root\nparent NULL\nendnode\nnode trimesh cut\nparent root\nverts 3\n0 0 0\n1 0");
        a("no endnode", Geo("node dummy open\n parent root\n position 1 2 3\n"));
        a("endnode with a tail", Geo("node dummy a\nparent root\nendnodeX\nnode dummy b\nparent root\nendnode b\n"));
        a("twice", Geo(Node("dummy", "", "a")) + Geo(Node("dummy", "", "b")).Replace("CX_Made", "Second"));
        a("names", "newmodel  My\tModel x\nsetsupermodel My  C_SUPER  y\n" + Geo("")[Geo("").IndexOf("beginmodelgeom", StringComparison.Ordinal)..]);
        a("names of high bytes", Geo(Node("trimesh", " bitmap T\xc4\xe4\xff\xdf\n materialname \xc0\xe0\xd7\xf7\x80\n", "B\xc4r", "ROOT") + Node("dummy", "", "k", "b\xe4R") + Node("dummy", "", "m", "b\xc4\xd2")));
        a("a NUL", Geo(Node("trimesh", " bitmap ab\0cd ef\n diffuse 1 2\0 3\n verts 2\n1 2 3\0 4\n\0 5 5\n", "x\0y")));
        a("a super of null", "newmodel abc\nsetsupermodel abc NuLL\n" + Geo("")[9..]);
        a("a super left out", "newmodel abc\nsetsupermodel abc\nsetsupermodel\n" + Geo("").Replace("setsupermodel CX_Made null\n", ""));
        a("a super twice", "newmodel abc\nsetsupermodel abc one\nsetsupermodel abc Two\n" + Geo("").Replace("setsupermodel CX_Made null\n", ""));
        foreach (string c in (string[])["tile", "CHARACTER", "effect", "Effects", "door", "item", "tile x", "", "characters", "doo", "effectx"])
            a($"classification {(c.Length == 0 ? "of nothing" : c)}", $"newmodel abc\nclassification door\nclassification {c}\n" + Geo("")[9..]);
        a("scales", "newmodel abc\nsetanimationscale 0.25\nsetanimationscale x\n" + Geo(""));
        a("a scale of nan", "newmodel abc\nsetanimationscale nan\n" + Geo(""));
        foreach (string f in (string[])["1", "0", "2", "true", "FALSE", "x", ""]) a($"ignorefog {(f.Length == 0 ? "of nothing" : f)}", $"newmodel abc\nignorefog {f}\n" + Geo(""));
        a("bounds", Geo("radius 12.5\nbmin -1 -2 -3\nbmax 4 5\nBMIN x\nRADIUS\n"));
        a("bounds of nothing", Geo("bmin nan inf -infinity\nbmax 1e40 -1e40 -0\nradius -1e-50\n"));
        a("walkmesh", "#MAXWALKMESH  ASCII\nbeginwalkmeshgeom w\n" + Node("aabb", Quad + " render 1\n shadow 1\n aabb -5 -5 0 5 5 0 -1\n -5 -5 0 0 5 0 0\n 0 -5 0 5 5 0 1", "o", "w") + "endwalkmeshgeom\n");
        a("walkmesh of nothing", "#MAXWALKMESH  ASCII\nbeginwalkmeshgeom w\nendwalkmeshgeom\n");
        a("walkmesh of nothing with animations", "beginwalkmeshgeom w\nendwalkmeshgeom\nnewanim a b\n" + Node("dummy", "") + "doneanim\n");
        a("geometry in no block", "newmodel abc\n" + Node("dummy", ""));
    }

    /// <summary>Every field a node may state, in each kind of node, and what else is read out of one line.</summary>
    private static void Fields(Action<string, string> a)
    {
        string mesh = Quad + Unix("""
             texture1 Light_Map
             texture2 GLOSS
             materialname Hint2_Mat
             renderhint NormalAndSpecMapped extra
             diffuse 0.1 0.2 0.3
             ambient 0.4 0.5 0.6
             specular 0.7 0.8 0.9
             shininess 12.5
             shadow 0
             beaming 1
             render 0
             transparencyhint 3
             rotatetexture 1
             tilefade 2
             selfillumcolor 0.1 0.2 0.3
             alpha 0.5
             bmin -9 -8 -7
             bmax 9 8 7
             inheritcolor 1
             wirecolor 1 1 1
             position 1 2 3
             orientation 0 0 1 1.5
             scale 2
             vertexindicescount 2
             3
             3
             vertexindices 2
             3
             0
             1
             2
             2
             5
             6
             leftoverfaces 2
             1
             -1

            """);
        foreach (string type in (string[])["trimesh", "skin", "animmesh", "danglymesh", "aabb", "dummy", "light", "emitter", "reference", "camera", "trigger", "patch", "", "TriMesh", "trimesh2"])
            a($"every mesh field in a {(type.Length == 0 ? "node of no type" : type)}", Geo(Node(type, mesh)));
        a("no name", Geo("node dummy\n parent root\nendnode\nnode\nendnode\nnodetrimesh x\nendnode\nnode trimesh  spaced  name\nendnode\n"));
        a("one word glued", Geo(Node("trimesh", " bitmapx\n versts 3\n render0\n positions 1 2 3")));
        a("fields twice", Geo(Node("trimesh", " bitmap one\n bitmap two\n bitmap\n texture1 a\n texture1\n render 0\n render x\n shadow 0\n shadow yes\n" + Quad + Quad.Replace("0 1 2 1", "2 1 0 5"))));
        foreach (string h in (string[])["none", "NORMALTANGENTS", "normalandspecmapped", "metallic", ""]) a($"renderhint {(h.Length == 0 ? "of nothing" : h)}", Geo(Node("trimesh", $" renderhint {h}\n" + Quad)));
        a("lightmaps", Geo(Node("trimesh", " texture1 NULL") + Node("trimesh", " texture1 lm", "b") + Node("trimesh", " texture0 lm\n texture3 no", "c")));
        a("booleans", Geo(Node("trimesh", " rotatetexture TRUE\n render 2\n shadow -1\n beaming tRuE x\n inheritcolor 7", "a") + Node("trimesh", " rotatetexture 2\n render false\n shadow FALSE0\n beaming 0x1", "b")));
        a("dangly", Geo(Node("danglymesh", Quad + " displacement 0.5\n tightness 6\n period 3.5\n constraints 4\n 0\n 100\n 255\n 40.5")));
        a("dangly half stated", Geo(Node("danglymesh", Quad + " displacement x\n constraints 2\n 10\n 200") + Node("danglymesh", " constraints 1\n 5", "bare")));
        a("animmesh", Geo(Node("animmesh", Quad + " sampleperiod 0.25\n animverts 9\n" + Lines(9, i => $"{i} {i * 2} {i % 3}") + "\n animtverts 10\n" + Lines(10, i => $"{i * 0.5f:R} {i} 9"))));
        a("reference", Geo(Node("reference", " refModel FX_Ref tail\n reattachable 1") + Node("reference", " refmodel\n reattachable x", "b")));
        a("light", Geo(Node("light", Unix("""
             color 1 0.5 0.25
             radius 14
             shadowradius 9
             verticaldisplacement 0.5
             multiplier 2
             ambientonly 1
             shadow 0
             isdynamic 0
             affectdynamic 0
             lightpriority 2
             generateflare 1
             fadingLight 0
             flareradius 6.5
             texturenames 3
             Flare_A x
             &blank;
             FLARE_B
             flaresizes 2
             1.5
             2.5
             flarepositions 2
             0.25
             0.75
             flarecolorshifts 2
             0.1 0.2 0.3
             0.4 0.5 0.6
            """).Replace("&blank;", " ", StringComparison.Ordinal))));
        a("light by its other name", Geo(Node("light", " nDynamicType 0\n texturenames\n one\n TWO\n endlist\n flaresizes 0\n lightpriority 3.9") + Node("light", " ndynamictype 2\n lightpriority many", "b")));
        a("emitter", Geo(Node("emitter", Unix("""
             p2p 1
             p2p_sel 1
             affectedByWind true
             m_isTinted 1
             bounce 1
             random 1
             inherit 1
             inheritvel 1
             inherit_local 1
             splat 1
             inherit_part 1
             renderorder 70000
             spawntype 1
             update Fountain
             render Linked
             blend Lighten
             texture FX_Smoke
             chunkName Chunk
             xgrid 4
             ygrid 2
             loop 1
             deadspace 0.5
             twosidedtex 1
             blastRadius 3
             blastLength 4
            """))));
        foreach (string f in (string[])["p2p", "p2p_sel", "affectedByWind", "m_isTinted", "bounce", "random", "inherit", "inheritvel", "inherit_local", "splat", "inherit_part"])
            a($"emitter flag {f}", Geo(Node("emitter", $" {f} 1\n {f} 0\n {f}", "a") + Node("emitter", $" {f} 2", "b") + Node("emitter", $" {f} TRUE", "c")));
        a("emitter raises the radius", Geo("radius 12\n" + Node("emitter", "")));
        a("emitter leaves a larger radius", Geo("radius 41\n" + Node("emitter", "")));
        a("emitter and a radius of nan", Geo("radius nan\n" + Node("emitter", "")));
    }

    /// <summary>The spellings of the emitter's controllers, as the reader's own list has them.</summary>
    private static readonly string[] EmitterKeys =
    [
        "blurlength", "detonate", "velocity", "randvel", "birthrate", "colorStart", "colorMid", "colorEnd", "percentStart", "percentMid", "percentEnd",
        "alphaStart", "alphaMid", "alphaEnd", "sizeStart", "sizeMid", "sizeEnd", "sizeStart_y", "sizeMid_y", "sizeEnd_y", "frameStart", "frameEnd",
        "lifeExp", "mass", "spread", "particleRot", "lightningScale", "fps", "xsize", "ysize", "bounce_co", "lightningDelay", "lightningRadius",
        "p2p_bezier2", "p2p_bezier3", "combinetime", "drag", "grav", "threshold",
    ];

    /// <summary>Controllers: each keyword in its three spellings, and every number of values.</summary>
    private static void Tracks(Action<string, string> a)
    {
        static string Three(string key) => $" {key} 1 2 3\n {key}key 2\n 0 1 2 3\n 0.5 4 5 6\n {key.ToUpperInvariant()}BEZIERKEY 1\n 0 1 2 3 4 5 6 7 8 9\n";
        foreach (string key in EmitterKeys) a($"emitter controller {key}", Geo(Node("emitter", Three(key))));
        foreach (string key in (string[])["color", "radius", "shadowradius", "verticaldisplacement", "multiplier"]) a($"light controller {key}", Geo(Node("light", Three(key))));
        foreach (string key in (string[])["selfillumcolor", "alpha", "position", "orientation", "scale"]) a($"mesh controller {key}", Geo(Node("trimesh", Three(key))));
        a("a node of forty tracks", Geo(Node("emitter", string.Concat(EmitterKeys.Select(k => $" {k}\n {k} 1.5\n")))));
        a("one more letter", Geo(Node("light", " colorkeys 1\n 0 1 2 3\n colorbezier 1 2 3\n colorke 1\n multiplierkeykey 1")));
        for (int n = 0; n <= 11; n++)
        {
            string values = Lines([string.Join(' ', Enumerable.Range(1, n).Select(i => F(i * 0.25f)))]);
            foreach (string key in (string[])["position", "orientation", "scale", "alpha"])
                a($"{key} of {n} values", Geo(Node("trimesh", $" {key} {values}\n {key}key 2\n{values}\n{values} \n {key}bezierkey 1\n{values}")));
        }
        a("orientations", Geo(Node("dummy", " orientation 0 0 0 1", "a") + Node("dummy", " orientation 0 0 1 0", "b") + Node("dummy", " orientation 3 4 0 -2", "c")
            + Node("dummy", " orientation 1.000001 0 0 1", "d") + Node("dummy", " orientation nan 0 0 1", "e") + Node("dummy", " orientation 1 1 1 inf", "f")
            + Node("dummy", " orientation 1e30 0 0 1", "g") + Node("dummy", " orientation 1e-30 0 0 1", "h") + Node("dummy", " orientation 1 0 0 1e9", "i") + Node("dummy", " orientation 0.7 0.7 0.1 6.2831853", "j")));
        a("keys of uneven width", Geo(Node("dummy", " positionkey 3\n 0 1 2 3\n 1 4\n 2 5 6 7 8 9") + Node("dummy", " positionkey 2\n 0 1\n 1 2 3 4", "b") + Node("dummy", " orientationkey 2\n 0 0 0 1 1\n 1 0 0 1", "c") + Node("dummy", " scalekey 2\n x\n 1 2", "d")));
        a("a key block cut short", Geo(Node("dummy", " scalekey 9\n 0 1\n 1 2")));
        a("a key block to endlist", Geo(Node("dummy", " positionkey\n 0 1 2 3\n\n 1 4 5 6\n  endlist of it\n scale 3") + Node("dummy", " scalekey 0\n scale 4", "b") + Node("dummy", " scalekey -3\n scale 5", "c")));
        a("tracks that do not fit", Geo(Node("dummy", " position 1\n position 1 2\n position\n orientation 1 2 3\n orientation\n scale")));
        a("two tracks of one type", Geo(Node("dummy", " position 1 2 3\n position 4 5 6\n scale 2\n scale 3")));
        a("keys as a blob", Geo(Node("dummy", $" positionkey 2 x\n{Blob([0f, 1f, 2f, 3f, 9f, 9f, 9f, 9f, 9f, 9f], 4)}{Blob([1f, 4f, 5f, 6f, 9f, 9f, 9f, 9f, 9f, 9f], 4)} scale 2")
            + Node("dummy", $" orientationkey 1 x\n{Blob([0f, 0f, 0f, 1f, 1f, 9f, 9f, 9f, 9f, 9f], 5)}", "b") + Node("dummy", $" scalekey 1 x\n{Blob([0f, 1f, 2f, 3f, 4f, 5f, 6f, 7f, 8f, 9f], 4000)}", "c")
            + Node("dummy", $" scalekey 1 x\n{Blob([0f, 1f, 2f, 3f, 4f, 5f, 6f, 7f, 8f, 9f], -4)}", "d")));
    }

    /// <summary>Floats and a count, as an array field's raw form lays them.</summary>
    private static string Blob(float[] v, params ReadOnlySpan<int> then)
    {
        var s = new StringBuilder();
        foreach (float f in v) s.Append(Encoding.Latin1.GetString(BitConverter.GetBytes(f)));
        foreach (int i in then) s.Append(Encoding.Latin1.GetString(BitConverter.GetBytes(i)));
        return s.ToString();
    }

    /// <summary>The three forms of an array body, for every element type, and counts that are not true.</summary>
    private static void Arrays(Action<string, string> a)
    {
        (string Kind, string Key, int Width)[] kinds =
        [
            ("trimesh", "verts", 3), ("trimesh", "tverts", 3), ("trimesh", "tverts1", 3), ("trimesh", "tverts2", 3), ("trimesh", "tverts3", 3), ("trimesh", "colors", 3),
            ("trimesh", "normals", 3), ("trimesh", "tangents", 4), ("trimesh", "faces", 8), ("trimesh", "texindices1", 3), ("trimesh", "texindices2", 3), ("trimesh", "texindices3", 3),
            ("trimesh", "mirrorlist", 1), ("trimesh", "vertexindicescount", 1), ("trimesh", "leftoverfaces", 1), ("trimesh", "vertexindices", 1), ("animmesh", "animverts", 3),
            ("animmesh", "animtverts", 3), ("danglymesh", "constraints", 1), ("skin", "qbone_ref_inv", 4), ("skin", "tbone_ref_inv", 3), ("skin", "boneconstantindices", 1),
            ("skin", "weights", 4), ("light", "texturenames", 1), ("light", "flaresizes", 1), ("light", "flarepositions", 1), ("light", "flarecolorshifts", 3), ("dummy", "positionkey", 4),
        ];
        foreach ((string kind, string key, int width) in kinds)
        {
            string Row(int i) => string.Join(' ', Enumerable.Range(0, width).Select(c => key is "faces" or "vertexindices" ? (i + c) % 3 : i * 10 + c));
            string blob = Blob([.. Enumerable.Range(0, 24).Select(i => i * 1.5f)]);
            a($"{key} in lines", Geo(Node(kind, $" {key} 3\n{Row(0)}\n\n {Row(1)} 99 99\n{Row(2)}\n scale 2")));
            a($"{key} to endlist", Geo(Node(kind, $" {key}\n{Row(0)}\n\n {Row(1)}\n Endlist\n{Row(2)}\n\tendlist\n scale 2")));
            a($"{key} to the end of the file", Geo(Node(kind, $" {key} abc\n{Row(0)}")));
            a($"{key} as a blob", Geo(Node(kind, $" {key} 2 x\n{blob}\n scale 2")));
            if (key == "verts") a("a blob after two returns", Geo(Node(kind, $" {key} 2 x\r\r\n{blob}\n scale 2")));
            a($"{key} as a blob cut short", Geo(Node(kind, $" {key} 300 x\n{blob}")));
            a($"{key} of odd counts", Geo(Node(kind, $" {key} 0\n scale 2") + Node(kind, $" {key} -5\n scale 3", "b") + Node(kind, $" {key} -5 x\n scale 4", "c") + Node(kind, $" {key} 2.5\n{Row(0)}\n{Row(1)}\n scale 5", "d")));
            a($"{key} of a count past the file", Geo(Node(kind, $" {key} 2147483647\n{Row(0)}\n{Row(1)}")));
            a($"{key} of odd values", Geo(Node(kind, $" {key} 6\n x\n nan inf 1 2\n -0 -1 -2 -3 -4 -5\n 1e39 -1e39 1\n 2147483648 -99999999999 7\n 1.5x 2")));
        }
    }

    private static string Verts(params ReadOnlySpan<string> v) => $" verts {v.Length}\n{string.Join('\n', v.ToArray())}\n";
    private static string FaceLines(params ReadOnlySpan<string> v) => $" faces {v.Length}\n{string.Join('\n', v.ToArray())}\n";

    /// <summary>What the post-process makes of a mesh: derived normals, the weld, the purge, neighbours, tangents.</summary>
    private static void Meshes(Action<string, string> a)
    {
        void M(string name, string fields, string kind = "trimesh") => a($"{name}", Geo(Node(kind, fields)));
        string[] cube = ["0 0 0", "1 0 0", "1 1 0", "0 1 0", "0 0 1", "1 0 1", "1 1 1", "0 1 1"];
        string[] sides = ["0 2 1", "0 3 2", "4 5 6", "4 6 7", "0 1 5", "0 5 4", "1 2 6", "1 6 5", "2 3 7", "2 7 6", "3 0 4", "3 4 7"];
        foreach (string kind in (string[])["trimesh", "aabb", "danglymesh", "skin", "animmesh"])
        {
            M($"cube, one group, {kind}", Verts(cube) + FaceLines([.. sides.Select(s => s + " 1 0 0 0 1")]), kind);
            M($"cube, no groups, {kind}", Verts(cube) + FaceLines([.. sides.Select(s => s + " 0 0 0 0 1")]), kind);
            M($"cube, a group a side, {kind}", Verts(cube) + FaceLines([.. sides.Select((s, i) => $"{s} {1 << i / 2} 0 0 0 {i}")]), kind);
            M($"cube, groups that cross, {kind}", Verts(cube) + FaceLines([.. sides.Select((s, i) => $"{s} {i | 1 << i % 5} {i % 3} {(i + 1) % 3} {(i + 2) % 3} {i}")]) + " tverts 3\n0 0 0\n1 0 0\n0 1 0\n", kind);
            M($"out of range, {kind}", Verts("0 0 0", "1 0 0", "0 1 0") + FaceLines("0 1 2 1 0 9 -1 1", "0 1 9 1 0 0 0 1", "-1 0 1 1 0 0 0 1", "2147483647 -2147483648 0 1 0 0 0 1") + " tverts 1\n0.5 0.5 0.5\n", kind);
            M($"faces that collapse, {kind}", Verts("0 0 0", "1 0 0", "0 1 0", "0 0 0", "1 1 0") + FaceLines("0 1 2 1", "0 0 1 1", "0 3 1 1", "1 4 2 1", "2 2 2 1", "0 2 4 2"), kind);
            M($"every face collapses, {kind}", Verts("0 0 0", "1 0 0") + FaceLines("0 0 1 1", "1 1 1 1"), kind);
            M($"no faces, {kind}", Verts(cube), kind);
            M($"no verts, {kind}", FaceLines("0 1 2 1"), kind);
            M($"nan and infinity, {kind}", Verts("nan 0 0", "1 inf 0", "0 1 -inf", "2 2 2") + FaceLines("0 1 2 1", "0 1 2 1", "1 2 3 1", "3 3 1 1"), kind);
            M($"minus zero, {kind}", Verts("0 0 0", "1 0 0", "0 1 0", "-0 0 0", "1 -0 -0") + FaceLines("0 1 2 0", "3 4 2 0", "3 1 2 0") + " bmin 0 0 0\n bmax -0 -0 -0\n", kind);
            M($"every stream, {kind}", Verts(cube[..4]) + FaceLines("0 1 2 1 0 1 2 1", "0 2 3 1 3 1 0 2")
                + " tverts 4\n0 0 0\n1 0 0\n1 1 0\n0 1 7\n tverts1 4\n1 0 0\n2 0 0\n3 1 0\n4 1 0\n tverts2 2\n5 0 0\n6 0 0\n tverts3 4\n7 0 0\n8 0 0\n9 1 0\n7 0 1\n"
                + " colors 4\n0 0 0\n1 0.5 0.25\n2 -1 nan\n1e20 inf 0.999\n normals 4\n0 0 1\n0 1 0\n1 0 0\n0 0 -1\n tangents 4\n1 0 0 1\n0 1 0 -1\n0 0 1 1\n1 0 0 1\n mirrorlist 1\n257\n", kind);
            foreach (int hint in (int[])[0, 1, 2, 3])
                M($"a hint of {hint} splits by handedness, {kind}", $" materialname Hint{hint}_Mat\n" + Verts(cube[..4]) + FaceLines("0 1 2 1 0 1 2 1", "0 2 3 1 0 2 3 1") + " tverts 4\n0 0 0\n1 0 0\n1 1 0\n2 0 0\n colors 4\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n tverts2 4\n0 0 0\n1 0 0\n1 1 0\n2 0 0\n constraints 4\n10\n20\n30\n40\n weights 4\n root 1\n part 1\n root 0.5 part 0.5\n other 1\n", kind);
        }
        M("normals fewer than corners", Verts(cube) + FaceLines("0 1 2 1", "5 6 7 1") + " normals 2\n0 0 1\n0 1 0\n");
        M("colours fewer than corners", Verts(cube) + FaceLines("0 1 2 1", "5 6 7 1") + " colors 1\n1 1 1\n tangents 1\n1 0 0 1\n");
        M("a fold of opposite faces", Verts("0 0 0", "1 0 0", "0 1 0", "0 -1 0", "0.1 0.99 0.01") + FaceLines("0 1 2 1", "1 0 2 1", "0 3 1 1", "0 1 4 1", "4 1 0 3"));
        M("a face used twice", Verts(cube) + FaceLines("0 1 2 1", "0 1 2 1", "2 1 0 1", "0 1 5 2", "0 1 2 3"));
        M("a hint by the bitmap", " bitmap hint3_tex\n" + Quad);
        M("a hint by the mesh", " renderhint normaltangents\n bitmap hint1_tex\n" + Quad);
        M("a hint and flat coordinates", " materialname hint2\n" + Verts(cube[..4]) + FaceLines("0 1 2 1 0 0 0 0", "0 2 3 1 1 1 1 0") + " tverts 2\n0.5 0.5 0\n1 1 0\n");
        M("a hint and no coordinates", " materialname hint2\n" + Verts(cube[..4]) + FaceLines("0 1 2 1", "0 2 3 1"));
        M("a hint and many splits", " materialname hint2\n" + Verts(cube) + FaceLines(sides.Select((s, i) => $"{s} 1 {i % 4} {(i * 3 + 1) % 4} {(i * 2 + 2) % 4} 0").ToArray()) + " tverts 4\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n");
        a("a hint that throws", Geo(Node("trimesh", " materialname boom\n" + Quad)));
        a("two hundred walkmesh faces", Geo(Node("aabb", Grid(11))));
        a("a grid of four hundred faces", Geo(Node("trimesh", " materialname hint2\n" + Grid(15))));
    }

    /// <summary>A bumpy sheet of <paramref name="side"/> by <paramref name="side"/> points, two groups and some repeated points.</summary>
    private static string Grid(int side)
    {
        string v = Lines(side * side, i => $"{i % side} {i / side} {F((i * 7 % 5) * 0.125f)}");
        string t = Lines(side * side, i => $"{F(i % side * 0.1f)} {F(i / side * 0.1f)} 0");
        var f = new List<string>();
        for (int y = 0; y + 1 < side; y++)
            for (int x = 0; x + 1 < side; x++)
            {
                int o = y * side + x, g = 1 + (x > side / 2 ? 1 : 0);
                f.Add($"{o} {o + 1} {o + side} {g} {o} {o + 1} {o + side} {x % 7}");
                f.Add($"{o + 1} {o + side + 1} {o + side} {g} {o + 1} {o + side + 1} {o + side} {y % 7}");
            }
        return $" verts {side * side}\n{v}\n tverts {side * side}\n{t}\n faces {f.Count}\n{Lines(f)}\n";
    }

    private static void Skins(Action<string, string> a)
    {
        string bones = string.Concat(Enumerable.Range(0, 6).Select(i => Node("dummy", $" position {i} 0 0", $"Bone{i}")));
        void S(string name, string weights) => a($"skin {name}", Geo(bones + Node("skin", Quad + weights)));
        S("plain", " weights 4\n bone0 1\n BONE1 0.5 bone2 0.5\n bone3 0.25 bone4 0.25 bone5 0.25 bone0 0.25\n bone1 1.0");
        S("before its bones", "");
        a("skin named after it", Geo(Node("skin", Quad + " weights 4\n late 1\n late 1\n late 1\n nowhere 1") + Node("dummy", "", "Late")));
        S("sums that are off", " weights 4\n bone0 2\n bone0 0.3 bone1 0.3\n bone0 -0.5 bone1 1.5\n bone0 0.0001");
        S("odd lines", " weights 4\n\n bone0\n bone0 x bone1 1\n 0.5 0.5\n bone0 1 bone1 0 bone2 0 bone3 0 bone4 9");
        S("fewer lines than vertices", " weights 2\n bone0 1\n bone1 1");
        S("no good line at all", " weights 4\n bone0 nan\n bone0 inf\n bone0 0\n bone0 -1");
        S("one good corner", " weights 4\n bone3 1\n bone0 nan\n bone0 0\n bone0 1e30");
        S("twice", " weights 4\n bone0 1\n bone0 1\n bone0 1\n bone0 1\n boneconstantindices 2\n 4\n 5\n weights 4\n bone5 1\n bone4 1\n bone3 1\n bone2 1");
        S("as a blob", " weights 1 x\n" + new string('w', 0x48));
        S("to endlist", " weights\n bone0 1\n bone1 1\n bone2 1\n bone3 1\n endlist");
        S("bind pose", " weights 4\n bone0 1\n bone1 1\n bone2 1\n bone3 1\n qbone_ref_inv 2\n 1 2 3 4\n 5 6 7 8\n tbone_ref_inv 2\n 1 2 3\n 4 5 6");
        a("skin of seventy bones", Geo(string.Concat(Enumerable.Range(0, 70).Select(i => Node("dummy", "", $"b{i}"))) + Node("skin", $" verts 70\n{Lines(70, i => $"{i} {i % 7} 0")}\n faces 68\n{Lines(68, i => $"{i} {i + 1} {i + 2} 1")}\n weights 70\n{Lines(70, i => $"b{i} 1")}")));
        a("skin of three hundred bones", Geo(Node("skin", $" verts 300\n{Lines(300, i => $"{i} {i % 7} 0")}\n faces 298\n{Lines(298, i => $"{i} {i + 1} {i + 2} 1")}\n weights 300\n{Lines(300, i => $"n{i} 0.5 n{299 - i} 0.5")}")));
        a("skin of high names", Geo(Node("dummy", "", "\xc4\xd6") + Node("skin", Quad + " weights 4\n \xe4\xf6 1\n \xc4\xf6 1\n \xe4\xd6 1\n \xff 1")));
    }

    /// <summary>Danglies and animmeshes: what the weld and the frames make of each other.</summary>
    private static void Moving(Action<string, string> a)
    {
        for (int kind = 0; kind < 6; kind++)
        {
            string cloth = $" verts 24\n{Lines(24, i => $"{i % 4} 0 {F(-(i / 4) * 0.5f)}")}\n faces 30\n{Lines(30, i => { int o = i / 6 * 4 + i % 6 / 2; return i % 2 == 0 ? $"{o} {o + 1} {o + 4} 1" : $"{o + 1} {o + 5} {o + 4} 1"; })}\n";
            (string constraints, string rest) = kind switch
            {
                0 => (Lines(24, i => F(i / 4 * 40)), " displacement 0.3\n tightness 5\n period 6\n"),
                1 => (Lines(24, i => F(255 - i / 4 * 40)), " displacement 1\n tightness 2\n period 2\n"),
                2 => (Lines(24, _ => "0"), " displacement 1\n tightness 2\n period 2\n"),
                3 => (Lines(24, _ => "128"), " displacement 0.05\n tightness 20\n period 9\n"),
                4 => (Lines(24, i => i < 4 ? "0" : "250"), " displacement 0\n tightness 0\n period 0\n"),
                _ => (Lines(24, i => i % 5 == 0 ? "nan" : i % 5 == 1 ? "-20" : "300"), " displacement nan\n tightness inf\n period -4\n"),
            };
            a($"dangly rig {kind}", Geo(Node("danglymesh", $"{cloth} constraints 24\n{constraints}\n{rest} orientation 1 0 0 0.5\n")));
        }
        a("animmesh frames", Geo(Node("animmesh", Quad + $" animverts 12\n{Lines(12, i => $"{i % 4 % 3} {i % 4 / 2} {F(i / 4 * 0.5f)}")}\n animtverts 8\n{Lines(8, i => $"{F(i * 0.125f)} {i} 0")}\n")));
        a("animmesh frames that do not divide", Geo(Node("animmesh", Quad + $" animverts 7\n{Lines(7, i => $"{i} 0 0")}\n animtverts 3\n{Lines(3, i => $"{i} 0 0")}\n")));
        a("animmesh with a hint", Geo(Node("animmesh", " materialname hint3\n" + Quad + $" animverts 8\n{Lines(8, i => $"{i % 3} {i % 2} 1")}\n")));
        a("animmesh with groups", Geo(Node("animmesh", Verts("0 0 0", "1 0 0", "1 1 0", "0 1 0", "2 2 2") + FaceLines("0 1 2 1", "0 2 3 2", "2 1 4 3", "3 2 4 0") + $" animverts 10\n{Lines(10, i => $"{i % 5} {i * i % 7} {i % 3}")}\n")));
        a("animmesh of no geometry", Geo(Node("animmesh", $" animverts 4\n{Lines(4, i => $"{i} 0 0")}\n animtverts 4\n{Lines(4, i => $"{i} 0 0")}\n")));
        a("animmesh past the budget", Geo(Node("animmesh", $" verts 1\n0 0 0\n animverts 6000\n{Lines(6000, _ => "1 2 3")}\n faces 5000\n{Lines(5000, _ => "0 0 0")}\n")));
    }

    private static void Trees(Action<string, string> a)
    {
        void T(string name, string nodes) => a($"tree {name}", $"newmodel CX_Made\nbeginmodelgeom CX_Made\n{nodes}endmodelgeom CX_Made\n");
        T("two that name each other", Node("dummy", "", "a", "b") + Node("dummy", "", "b", "a") + Node("dummy", "", "c", "NULL"));
        T("a ring of three", Node("dummy", "", "a", "NULL") + Node("dummy", "", "x", "a") + Node("dummy", "", "x", "x") + Node("dummy", "", "x", "x"));
        T("a node of its own name", Node("dummy", "", "a", "NULL") + Node("dummy", "", "b", "b"));
        T("a child before its parent", Node("dummy", "", "a", "NULL") + Node("dummy", "", "c", "late") + Node("dummy", "", "late", "a"));
        T("parents nobody is", Node("dummy", "", "a", "NULL") + Node("dummy", "", "b", "nobody") + Node("dummy", "", "c", "b") + Node("dummy", "", "d", "nobody"));
        T("no parent line", "node dummy a\nendnode\nnode dummy b\nendnode\nnode dummy c\nPARENT a\nendnode\n");
        T("parent twice", "node dummy a\nparent NULL\nendnode\nnode dummy b\nparent NULL\nparent a\nendnode\nnode dummy c\nparent a\nparent null\nendnode\nnode dummy d\nparent\nendnode\n");
        T("two roots", Node("dummy", "", "a", "NULL") + Node("dummy", "", "b", "a") + Node("dummy", "", "r", "null") + Node("dummy", "", "c", "b") + Node("dummy", "", "d", "r"));
        T("names twice", Node("dummy", "", "a", "NULL") + Node("dummy", "", "b", "a") + Node("dummy", "", "c", "b") + Node("dummy", "", "B", "c") + Node("dummy", "", "d", "b") + Node("dummy", "", "e", "B") + Node("dummy", "", "A", "a") + Node("dummy", "", "f", "a"));
        T("one name on two branches", Node("dummy", "", "a", "NULL") + Node("dummy", "", "b", "a") + Node("dummy", "", "c", "a") + Node("dummy", " scale 2", "x", "c") + Node("dummy", " scale 3", "x", "b") + Node("dummy", "", "d", "x"));
        T("no names", "node dummy\nparent NULL\nendnode\nnode dummy\nparent x\nendnode\nnode dummy\nendnode\n");
        T("a parent glued", "node dummy a\nparent NULL\nendnode\nnode dummy b\nparenta\nendnode\nnode dummy c\nparentNULL\nendnode\n");
        T("three hundred deep", Lines(300, i => $"node dummy n{i}\nparent {(i == 0 ? "NULL" : $"n{i - 1}")}\nposition {i} 0 0\nendnode") + "\n");
        T("three hundred deep, beside others", Lines(600, i => $"node dummy n{i}\nparent {(i < 2 ? i == 0 ? "NULL" : "nobody" : $"n{i - 2}")}\nendnode") + "\n");
        foreach (int n in (int[])[2, 5, 16, 17, 40, 130])
        {
            T($"{n} children by hint", Node("dummy", "", "a", "NULL") + string.Concat(Enumerable.Range(0, n).Select(i => Node(i % 4 == 3 ? "dummy" : "trimesh", $" transparencyhint {i * 37 % 7 - 1}", $"k{i}", "a"))));
            T($"{n} children of falling hints", Node("dummy", "", "a", "NULL") + string.Concat(Enumerable.Range(0, n).Select(i => Node("trimesh", $" transparencyhint {n - i}", $"k{i}", "a"))));
            T($"{n} children of equal hints", Node("dummy", "", "a", "NULL") + string.Concat(Enumerable.Range(0, n).Select(i => Node("trimesh", $" transparencyhint {i / 9 % 2}", $"k{i}", "a"))));
        }
        T("children of no hint", Node("dummy", "", "a", "NULL") + string.Concat(Enumerable.Range(0, 9).Select(i => Node(i % 2 == 0 ? "dummy" : "trimesh", $" transparencyhint {-i}", $"k{i}", "a"))));
        void W(string name, string tree) => a($"aabb {name}", Geo(Node("aabb", Quad + tree)));
        W("with planes", " aabb 0 0 0 1 1 1 -1 4\n 0 0 0 1 1 0 0 2\n 0 0 0 1 1 1 1 9");
        foreach (string d in (string[])["9 0 0", "-9 0 0", "0 9 0", "0 -9 0", "0 0 9", "0 0 -9", "1 1 1", "0 0 0", "nan 0 0"]) W($"deriving a plane from {d}", $" aabb 0 0 0 1 1 1 -1\n 0 0 0 1 1 1 0\n {d} {d} 1");
        W("cut short", " aabb 0 0 0 1 1 1 -1\n 0 0 0 1");
        W("of words", " aabb x\n scale 2");
        W("twice", " aabb 0 0 0 1 1 1 3\n aabb 5 5 5 6 6 6 4");
        W("lopsided", " aabb " + string.Concat(Enumerable.Range(0, 140).Select(i => $"{i} 0 0 1 1 1 -1\n")));
        W("full", " aabb " + Balanced(6));
        W("one node past the bound", $" aabb 0 0 0 0 0 0 -1 1\n{Bare(17)}0 0 0 1 1 1 5\n scale 2");
        static string Bare(int depth)
        {
            string tree = "0 0 0 0 0 0\n";
            while (depth-- > 0) tree = $"0 0 0 0 0 0 -1 1\n{tree}{tree}";
            return tree;
        }
        static string Balanced(int depth) => depth == 0 ? "0 0 0 1 1 1 2\n" : $"{depth} 0 0 1 {depth} 1 -1\n{Balanced(depth - 1)}{Balanced(depth - 1)}";
    }

    private static void Animations(Action<string, string> a)
    {
        string bones = Node("dummy", "", "Torso") + Node("dummy", "", "Arm", "torso") + Node("dummy", "", "Hand", "arm");
        void N(string name, string block) => a($"animation {name}", Geo(Node("dummy", "", "torso")) + block);
        string tree = Node("dummy", " positionkey 2\n 0 0 0 0\n 1 1 0 0", "Root", "NULL") + Node("dummy", " orientationkey 1\n 0 0 0 1 1", "torso") + Node("dummy", " scale 2", "arm", "torso") + Node("dummy", " scale 3", "leg") + Node("dummy", " scale 4", "hand", "ARM");
        N("plain", $"newanim Walk CX_Made\n length 2.5\n transtime 0.125\n animroot Root\n event 1.5 Hit\n event 0.5 start\n event 1.5 again\n event x\n event\n{tree}doneanim Walk\n");
        N("fields in capitals", $"newanim Walk\n LENGTH 2\n TransTime 3\n ANIMROOT arm\n EVENT 1 no\n{tree}doneanim\n");
        N("animlength", $"newanim Walk\n length 2\n animlength 1.5\n animlength x 3.5\n animlengthy 1 9\n{tree}doneanim\n");
        foreach (string r in (string[])["torso", "Torso", "arm", "hand", "leg", "NULL", "", "nobody", "Root"]) N($"root {(r.Length == 0 ? "of nothing" : r)}", $"newanim w\n animroot {r}\n{tree}doneanim\n");
        N("two of one name", $"newanim w\n length 1\n{tree}doneanim\nnewanim w\n length 2\ndoneanim\nnewanim\ndoneanim\n");
        N("of nothing", "newanim w\ndoneanim\n");
        N("not ended", $"newanim w\n{tree}");
        N("events in no order", "newanim w\n" + Lines(20, i => $" event {i * 7 % 10} e{i}") + "\n event nan n\n event 3 last\n event -1 first\ndoneanim\n");
        N("one tree with a ring", $"newanim w\n{Node("dummy", "", "a", "b")}{Node("dummy", "", "b", "a")}{Node("dummy", "", "a", "NULL")}{Node("dummy", "", "c", "b")}doneanim\n");
        N("one tree with a ring and a root", $"newanim w\n animroot b\n{Node("dummy", " scale 1", "a", "NULL")}{Node("dummy", " scale 1", "x", "a")}{Node("dummy", " scale 1", "b", "x")}{Node("dummy", " scale 1", "b", "b")}doneanim\n");
        N("of every kind", "newanim w\n" + Node("trimesh", Quad + " alphakey 1\n 0 1", "m", "NULL") + Node("light", " colorkey 1\n 0 1 2 3", "l", "m") + Node("emitter", " birthratekey 1\n 0 9", "e", "m") + Node("skin", Quad + " weights 1\n m 1", "s", "m") + Node("danglymesh", Quad, "d", "m") + Node("aabb", Quad, "w", "m") + Node("reference", " refmodel x", "r", "m") + Node("camera", "", "c", "m") + "doneanim\n");
        N("of an animmesh", "newanim w\n" + Node("animmesh", Quad + $" materialname hint2\n sampleperiod 0.5\n animverts 8\n{Lines(8, i => $"{i % 3} {i % 2} {i / 4}")}\n animtverts 8\n{Lines(8, i => $"{i} 0 0")}\n", "m", "NULL") + Node("animmesh", " sampleperiod 2\n animverts 2\n1 2 3\n4 5 6\n", "bare", "m") + "doneanim\n");
        a("animation before the geometry", "newmodel abc\nnewanim w\n" + tree + "doneanim\n" + Geo(bones));
        a("animation alone", "newmodel abc\nnewanim w\n" + tree + "doneanim\n");
        a("animation inside the geometry", Geo("newanim w\n length 3\n" + Node("dummy", "", "x") + "doneanim\n" + Node("dummy", "", "y")));
    }

    /// <summary>Files that ask for more than there is.</summary>
    private static void Hostile(Action<string, string> a)
    {
        a("sixty-five thousand nodes and four", Geo(string.Concat(Enumerable.Repeat("node\nendnode\n", 65_540))));
        a("a walk of parents", $"newmodel f\nbeginmodelgeom f\nnode dummy n0\nparent NULL\nendnode\n{Lines(3000, i => $"node dummy n{i + 1}\nparent n{i}\nendnode")}\nendmodelgeom\n");
        a("nothing but opens", Geo(string.Concat(Enumerable.Repeat("node aabb x\naabb 0 0 0 0 0 0 -1\n", 400))));
        a("a word of ten thousand letters", Geo(Node("trimesh", $" bitmap {new string('A', 10_000)}\n", new string('n', 10_000))));
        a("a number of ten thousand digits", Geo(Node("trimesh", $" shininess {new string('9', 30)}.{new string('1', 10_000)}\n alpha 0.{new string('0', 10_000)}1e10001\n transparencyhint {new string('8', 10_000)}")));
    }

    /// <summary>Numbers as a file may spell them; each is read once as a float, as an integer and as a boolean.</summary>
    internal static readonly string[] Numbers =
    [
        "0", "-0", "+0", "1", "+1", "-1", "00012", "1.", ".5", "-.5", "+.5", ".", "-", "+", "", "1.5", "1,5", "1.5.5", "1..5", "--1", "+-1", "1e", "1e+", "1e-", "1e5", "1E5", "1e+5", "1e-5",
        "1e05", "1.e2", ".e2", "e2", "1e2.5", "1e38", "3.4028235e38", "3.4028236e38", "3.40282357e38", "1e39", "-1e39", "1e-45", "1e-46", "7e-46", "1.17549435e-38", "1.1754942e-38", "4.9e-324",
        "1e400", "1e-400", "1e99999999", "1e100000000", "1e-100000000", "1e2147483648", "1e-99999999999999999999", "0e99999999999", "0.0000000000000000000000000000000000000000000000000001e52",
        "100000000000000000000000000000000000000000000000000000e-53", "16777217", "16777219", "33554435", "0.1", "0.2", "0.3", "0.333333333333333333333333333333", "3.14159274101257324218750000001",
        "3.1415927410125732421875", "8388608.5", "8388609.5", "8388609.50000000000000000000000000000000000000000000000000000000000001", "1.00000005960464477539062500", "1.00000017881393432617187500",
        "inf", "INF", "+inf", "-inf", "info", "infinity", "Infinity", "+Infinity", "-INFINITY", "infinityx", "infinit", "nan", "NaN", "-nan", "+NAN", "nanx", "nan(1)", "1.#INF", "1.#QNAN", "-1.#IND",
        "0x10", "1f", "1.5f", "1d", "1_000", "1 000", "$1", "(1)", "1%", "\xa01", "2147483647", "2147483648", "-2147483648", "-2147483649", "4294967296", "99999999999999999999", "true", "TRUE", "True1",
        "false", "FALSE", "yes", "on", "2", "10", "t", "1true", "01", "\t1", "1\0", "\0" + "1",
    ];
}
