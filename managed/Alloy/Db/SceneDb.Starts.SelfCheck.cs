using System;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class SceneDb
{
    private const byte Junk = 0xA5; // not-an-offset: a byte no column starts with

    /// <summary>What a row of <see cref="Objects"/> and <see cref="Parts"/> starts and ends with, over every column they have:
    /// a row and its two neighbours are filled with junk, then seeded or emptied, and each byte is compared. Oracle: the
    /// values written out in <see cref="Seeded"/> and <see cref="Emptied"/>, taken from the assignments the C# made by hand
    /// before the declaration replaced them. A recorded script cannot hold them: whoever else writes a column on the way,
    /// as <c>DbAnim</c> does <see cref="ObjLodShown"/>, hides that its start value is gone.</summary>
    private static void StartsSelfCheck(Checker check)
    {
        Starts(check, Objects, nameof(Objects), ["Obj", "HitObj", "_kid", "Text"]);
        Starts(check, Parts, nameof(Parts), ["Part", "HitPart"]);
    }

    private static void Starts(Checker check, DbTable t, string table, string[] prefixes)
    {
        (string Name, ILentColumn At)[] columns = [.. typeof(SceneDb)
            .GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)
            .Where(f => prefixes.Any(p => f.Name.StartsWith(p, StringComparison.Ordinal)))
            .Select(f => (f.Name, At: f.GetValue(null) as ILentColumn)).Where(c => c.At != null)!];
        if (!t.AllocRange(3, out int first)) { check.Expect(false, $"{table}: no room for three rows"); return; }
        int row = first + 1;
        Span<byte> Rows(ILentColumn c) { int n = c.Bytes.Length / t.Capacity; return c.Bytes.Slice(first * n, 3 * n); }
        byte[][] had = [.. columns.Select(c => Rows(c.At).ToArray())];
        foreach (bool seed in (ReadOnlySpan<bool>)[true, false])
        {
            foreach ((_, ILentColumn at) in columns) Rows(at).Fill(Junk);
            if (seed) t.Seed(row); else t.Empty(row);
            foreach ((string name, ILentColumn at) in columns)
            {
                Span<byte> rows = Rows(at);
                int n = rows.Length / 3;
                byte[]? to = seed ? Seeded(name, t.IdAt(row)) : Emptied(name);
                var want = new byte[3 * n];
                want.AsSpan().Fill(Junk);
                for (int k = 0; to != null && k < n; k++) want[n + k] = to[k % to.Length];
                check.Expect(rows.SequenceEqual(want),
                    $"{name} of a row {(seed ? "seeded" : "emptied")} is {Convert.ToHexString(rows.Slice(n, n))}, not "
                    + (to == null ? "left as it was" : Convert.ToHexString(want, n, n)) + ", or a neighbour was written");
            }
        }
        for (int k = 0; k < columns.Length; k++) had[k].CopyTo(Rows(columns[k].At));
        t.FreeRange(first);
    }

    private static byte[] Floats(params float[] v) => MemoryMarshal.AsBytes(v.AsSpan()).ToArray();

    /// <summary>What <see cref="DbTable.Seed"/> gives a column, repeated to the end of the row; null for one it leaves to its
    /// writer or to the last tenant. A column nobody wrote down here throws.</summary>
    private static byte[]? Seeded(string column, DbId self) => column switch
    {
        "ObjScene" or "ObjCrossScene" or "ObjSceneKinds" or "ObjPartFirst" or "ObjPartCount" or "ObjAttachMode" or "ObjEmissive"
            or "ObjUnseen" or "ObjFacade" or "ObjFlags" or "ObjTexRotate" or "ObjLodShown" or "ObjSphere" or "HitObjSphereC"
            or "HitObjSphereR" or "HitObjClass" or "HitObjStatic" or "PartMtrOverride" or "PartDetonate" or "PartLodTree" or "PartLitAnim" => [0],
        _ when IsPieceLink(column) => [0],
        "ObjVisible" => [1],
        "ObjTint" or "HitObjBMin" or "HitObjAlpha" or "HitObjFadeAlpha"
            or "PartAlpha" or "PartFade" or "PartReveal" or "PartDissolve" => Floats(1f),
        "HitObjBMax" => Floats(-1f),
        "ObjMistPrev" => Floats(-1e7f),
        "ObjRunRoot" => BitConverter.GetBytes(self.Value),
        "PartSlot" or "PartBoneBase" => [0xFF],
        "ObjKindOf" or "ObjAttachTo" or "ObjAttachPart" or "_kidHead" or "_kidTail" or "_kidNext" or "_kidPrev" or "_kidOf"
            or "_kidParent" or "ObjPos" or "ObjRot" or "ObjScale" or "ObjWorld" or "ObjSeamFlags" or "ObjSeamWind"
            or "ObjSeamLightPri" or "ObjSeamScaleMode" or "ObjSeamLod" or "ObjSeamLodDist1" or "ObjSeamLodDist2"
            or "ObjSeamPrevPos" or "ObjSeamPartShells" or "ObjPltRow" or "TextPosOffset" or "TextOffsetBehavior"
            or "PartLit" or "PartPltRow" or "PartRecipe" or "PartLitColour" or "PartLitRadius" or "PartLitMul"
            or "HitPartBMin" or "HitPartBMax" or "HitPartTrigger" => null,
        _ when Emptied(column) != null => null,
        _ => throw new InvalidOperationException($"{column}: write down here what a new row starts with"),
    };

    /// <summary>What <see cref="DbTable.Empty"/> gives a column on top; null for one it leaves alone.</summary>
    private static byte[]? Emptied(string column) => column switch
    {
        "PartObj" or "PartNode" or "PartPos" or "PartEnabled" or "PartMerged" or "PartSelfIllum" or "PartRefObj" or "PartKindOf"
            or "PartMtl" or "PartTexId" or "PartBMin" or "PartBMax" or "PartCenter" or "PartRadius" or "PartPltOwn" => [0],
        "PartParent" or "PartMesh" => [0xFF],
        "PartScale" => Floats(1f),
        "PartRot" => Floats(0f, 0f, 0f, 1f),
        "PartWorld" => Floats(1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f),
        _ => null,
    };
}
