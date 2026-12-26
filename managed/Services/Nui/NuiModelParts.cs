using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// The body a server gives a view's doll with <c>parts</c> and <c>colors</c>: what they name goes over the copied appearance record, after the
/// target's own look and after <c>wear</c>, and everything else follows the target. Read whole and never changed, so two can be compared.
/// </summary>
internal sealed unsafe class NuiModelParts
{
    /// <summary>The slots <c>cx_core::nui::model_parts</c> fills: the record's 19 body parts, then the choices it keeps apart from them.</summary>
    private const int BodyParts = 19, Head = 19, Wings = 20, Tail = 21, Phenotype = 22, PartNames = 23, ColorNames = 4;
    /// <summary>The tables a wing, a tail and a phenotype are rows of, as the engine's own cache names them.</summary>
    private const string WingTable = "wingmodel", TailTable = "tailmodel", PhenotypeTable = "phenotype";

    /// <summary>Nothing named: the doll is its target's copy.</summary>
    internal static readonly NuiModelParts None = new();

    private readonly int[] _parts = new int[PartNames], _colors = new int[ColorNames];

    private NuiModelParts()
    {
        Array.Fill(_parts, -1);
        Array.Fill(_colors, -1);
    }

    /// <summary>What the two values name. An entry the client cannot use is left out, and the first of each value is in
    /// <paramref name="partsWhy"/> and <paramref name="colorsWhy"/> (empty = none).</summary>
    internal static NuiModelParts Read(string parts, string colors, out string partsWhy, out string colorsWhy)
    {
        partsWhy = colorsWhy = "";
        if (parts.Length == 0 && colors.Length == 0) return None;
        var r = new NuiModelParts();
        if (parts.Length > 0)
            partsWhy = RustHost.NuiModelParts(parts, NuiModelTarget.RowsNamed(WingTable), NuiModelTarget.RowsNamed(TailTable), NuiModelTarget.RowsNamed(PhenotypeTable), r._parts);
        if (colors.Length > 0) colorsWhy = RustHost.NuiModelColors(colors, r._colors);
        return r;
    }

    internal bool Same(NuiModelParts o) => _parts.AsSpan().SequenceEqual(o._parts) && _colors.AsSpan().SequenceEqual(o._colors);

    /// <summary>Write what is named over <paramref name="info"/>, a copy of an appearance record. A body part goes into both of the record's
    /// sets, since the engine takes the worn armour's or the body's own by a rule of its own.</summary>
    internal void Apply(byte* info)
    {
        var a = new CCAppearanceInfo((IntPtr)info);
        Span<ushort> armor = a.ArmorParts, body = a.BodyParts;
        for (int i = 0; i < BodyParts; i++)
            if (_parts[i] >= 0) armor[i] = body[i] = (ushort)_parts[i];
        if (_parts[Head] >= 0) a.HeadVariation = (ushort)_parts[Head];
        if (_parts[Wings] >= 0) a.WingVariation = (uint)_parts[Wings];
        if (_parts[Tail] >= 0) a.TailVariation = (uint)_parts[Tail];
        if (_parts[Phenotype] >= 0) a.PhenoType = (byte)_parts[Phenotype];
        Span<byte> colors = a.BodyColors;
        for (int i = 0; i < ColorNames; i++)
            if (_colors[i] >= 0) colors[i] = (byte)_colors[i];
    }

    /// <summary>Oracle: hand-written lists, and the byte offsets of the appearance record read off the engine's body, head, wing and tail builders
    /// (worn parts at 0, the body's own at 0x26, the head at 0xce, the phenotype at 0xd1, skin, hair and two tattoos from 0xd2, the tail at 0xd8,
    /// the wings at 0xdc). Row 7 of <c>capart.2da</c> is the torso and 18 the robe. Nothing here reaches the engine.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(Read("", "", out string why, out string colorWhy) == None && why == "" && colorWhy == "", "no values name nothing");
        NuiModelParts p = Read("head=300,torso=5,robe=0,wings=2,tail=3,phenotype=4", "hair=40,tattoo2=9", out why, out colorWhy);
        check.Expect(why == "" && colorWhy == "", "a value of known names has no problem");
        byte[] rec = new byte[256];
        Array.Fill(rec, (byte)0xaa);
        fixed (byte* at = rec) p.Apply(at);
        check.Expect(BitConverter.ToUInt16(rec, 0xce) == 300, "the head is a word at 0xce");
        check.Expect(BitConverter.ToUInt16(rec, 14) == 5 && BitConverter.ToUInt16(rec, 0x26 + 14) == 5, "a torso goes into the worn parts and the body's own");
        check.Expect(BitConverter.ToUInt16(rec, 36) == 0 && BitConverter.ToUInt16(rec, 0x26 + 36) == 0, "a robe of 0 takes the robe off both");
        check.Expect(BitConverter.ToUInt32(rec, 0xdc) == 2 && BitConverter.ToUInt32(rec, 0xd8) == 3 && rec[0xd1] == 4, "wings, a tail and a phenotype have places of their own");
        check.Expect(rec[0xd3] == 40 && rec[0xd5] == 9 && rec[0xd2] == 0xaa && rec[0xd4] == 0xaa, "hair and the second tattoo change, the skin and the first tattoo follow the target");
        int kept = 0;
        foreach (byte b in rec) if (b == 0xaa) kept++;
        check.Expect(kept == 256 - 21, "and nothing else in the record changes");

        Array.Fill(rec, (byte)0xaa);
        fixed (byte* at = rec) None.Apply(at);
        check.Expect(!rec.AsSpan().ContainsAnyExcept((byte)0xaa), "a doll with nothing named is its target's copy");

        NuiModelParts bad = Read("ears=1,head=7", "skin=256", out why, out colorWhy);
        check.Expect(why == "ears=1: no such part" && colorWhy == "skin=256: needs a number 0-255", "an entry that cannot be used is said");
        check.Expect(bad.Same(Read("head=7", "", out _, out _)) && !bad.Same(None) && !bad.Same(Read("head=8", "", out _, out _)), "and left out, the rest standing");
    }
}
