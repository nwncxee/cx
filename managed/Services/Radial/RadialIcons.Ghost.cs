using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Radial;

internal static unsafe partial class RadialIcons
{
    // ---- an item's icon kept past the item: a locked place shows what belongs there ----

    /// <summary>What the icon of item <paramref name="oid"/> is drawn from, into <paramref name="g"/>; false when it has none.</summary>
    internal static bool Describe(uint oid, ref RustGhost g)
    {
        IntPtr icon = _ready ? ItemIcon((IntPtr)oid) : IntPtr.Zero;
        return icon != IntPtr.Zero && DescribeIcon(icon, ref g);
    }

    /// <summary>The walk of <see cref="Layers"/> with nothing looked up: an armour's names without its empty slots, each with the
    /// scheme it would have were none of its textures missing.</summary>
    internal static bool DescribeIcon(IntPtr icon, ref RustGhost g)
    {
        IconKind kind = Classify(icon);
        g.Kind = (byte)kind;
        g.LayerCount = g.DyeCount = 0;
        Span<byte> resref = new CGuiIcon(icon).Resref;
        switch (kind)
        {
            case IconKind.Layered:
                var layered = new CLayeredIcon(icon);
                Keep(ref g, resref, (ushort*)layered.Scheme, layered.SchemeCount);
                break;
            case IconKind.Composite:
                var composite = new CCompositeIcon(icon);
                Keep(ref g, resref, null, 0);
                Keep(ref g, composite.Resref2, null, 0);
                Keep(ref g, composite.Resref3, null, 0);
                break;
            case IconKind.Armor:
                var armor = new CArmorIcon(icon);
                int count = armor.SchemeCount;
                ushort* perLayer = (ushort*)armor.LayerSchemes;
                for (int slot = 0; slot < MaxLayers; slot++)
                {
                    Span<byte> name = armor.Resrefs.Slice(slot * EngineLayout.ArmorIconResRefStride, EngineLayout.ArmorIconResRefStride);
                    if (name[0] != 0) Keep(ref g, name, perLayer != null ? perLayer + g.LayerCount * count : (ushort*)armor.Scheme, count);
                }
                break;
            default:
                Keep(ref g, resref, null, 0);
                break;
        }
        return g.LayerCount > 0;
    }

    private static void Keep(ref RustGhost g, ReadOnlySpan<byte> resref, ushort* scheme, int count)
    {
        int l = g.LayerCount++;
        for (int i = 0; i < RustGhost.ResLen && resref[i] != 0; i++) g.Res[l * RustGhost.ResLen + i] = resref[i];
        if (scheme == null || (uint)count > MaxScheme) return;
        g.DyeCount = (byte)Math.Min(count, RustGhost.Dyes);
        for (int i = 0; i < g.DyeCount; i++) g.Dye[l * RustGhost.Dyes + i] = scheme[i];
    }

    /// <summary>The layers of a kept icon as <see cref="Layers"/> has them of a live one.</summary>
    internal static int GhostLayers(ref RustGhost g, Span<int> tids)
    {
        Array.Clear(_cxPlt);
        int n = Math.Min((int)g.LayerCount, MaxLayers), dyes = Math.Min((int)g.DyeCount, RustGhost.Dyes);
        ushort* schemes = stackalloc ushort[MaxLayers * RustGhost.Dyes];
        for (int i = 0; i < MaxLayers * RustGhost.Dyes; i++) schemes[i] = g.Dye[i];
        ReadOnlySpan<byte> names = g.ResNames;
        switch ((IconKind)g.Kind)
        {
            case IconKind.Armor: return ArmorLayers(names, RustGhost.ResLen, schemes, RustGhost.Dyes, dyes, tids);
            case IconKind.Layered:
                ReadOnlySpan<byte> name = names[..RustGhost.ResLen];
                tids[0] = TidPlt(name, schemes, dyes);
                if (tids[0] == 0) tids[0] = CxPlt(name, schemes, dyes, 0, out _);
                return 1;
            default:
                for (int l = 0; l < n; l++) tids[l] = TidPlain(names.Slice(l * RustGhost.ResLen, RustGhost.ResLen));
                return n;
        }
    }

    /// <summary>Draw a kept icon as the item's own would be, clipped to a grid.</summary>
    internal static void DrawGhost(ref RustGhost g, in Inventory.InvIcon at, int cx, int cy, int cw, int ch)
    {
        if (!_ready || !AurTex.Ready || g.LayerCount == 0) return;
        Span<int> tids = stackalloc int[MaxLayers];
        int n = GhostLayers(ref g, tids);
        IconFrames.Frame f = default;
        ReadOnlySpan<byte> names = g.ResNames;
        if ((IconKind)g.Kind == IconKind.Armor) f = IconFrames.OfArmor(names, RustGhost.ResLen);
        else
            for (int l = 0; l < Math.Min((int)g.LayerCount, MaxLayers); l++)
                f = IconFrames.Union(f, IconFrames.Read(names.Slice(l * RustGhost.ResLen, RustGhost.ResLen), (IconKind)g.Kind == IconKind.Layered));
        DrawCells(tids[..n], f, at.X, at.Y, at.W, at.H, at.Alpha, at.CellsW, at.CellsH, clip: true, cx, cy, cw, ch, rotate: false);
    }
}
