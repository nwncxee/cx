namespace CX.Ui;

/// <summary>One baked glyph: atlas tex-coords, pixel size, bearings, and scaled advance. A bitmap font's glyph may carry a
/// black layer drawn under it: a second box of the same size, <see cref="UnderU"/> and <see cref="UnderV"/> away in the atlas.</summary>
public struct Glyph
{
    public float U0, V0, U1, V1;
    public int W, H, XOff, YOff;   // XOff/YOff = box offset from the pen baseline (YOff negative = above)
    public float Advance;
    public float UnderU, UnderV;

    /// <summary>True when the glyph has a black layer; the two boxes never share a place, so no offset means none.</summary>
    public readonly bool HasUnder => UnderU != 0f || UnderV != 0f;

    /// <summary>The black layer as a glyph of its own, at the same place.</summary>
    public readonly Glyph Under => this with { U0 = U0 + UnderU, U1 = U1 + UnderU, V0 = V0 + UnderV, V1 = V1 + UnderV, UnderU = 0f, UnderV = 0f };
}
