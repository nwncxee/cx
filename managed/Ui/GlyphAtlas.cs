using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// One baked <b>face</b> -- a (typeface, pixel height) pair: its glyph table, line height, ascent and
/// advances. Several faces share one <see cref="AtlasSheet"/> bitmap, so every face's UVs address the
/// same GL texture. Face objects are epoch-scoped: a sheet re-bake produces new ones, so callers
/// re-fetch through <c>TextRig</c> when <c>TextRig.AtlasEpoch</c> changes rather than caching a reference.
/// </summary>
public sealed class GlyphAtlas
{
    public float LineHeight, Ascent;

    public GlyphAtlas() { AdvanceOfCached = AdvanceOf; }

    /// <summary>Centre texcoord of the sheet's solid-white block, so chrome rects can sample the same
    /// texture as text and get <c>coverage==1</c> -- one shader, one draw call.</summary>
    public float SolidU, SolidV;

    /// <summary>Dense codepoint ceiling for the flat array (0x0000-0x04FF covers Basic Latin, Latin-1,
    /// Latin Extended-A, and Cyrillic). Sparse extras (▾ ⚙) fall back to the dictionary.</summary>
    private const int DenseCeil = 0x0500;  // not-an-offset: a Unicode codepoint
    private readonly Glyph[] _dense = new Glyph[DenseCeil];
    private readonly byte[] _denseOk = new byte[DenseCeil];
    private readonly float[] _denseAdv = new float[DenseCeil];
    private readonly Dictionary<int, Glyph> _sparse = new();
    private int[] _sparseCp = Array.Empty<int>();
    private float[] _sparseAdv = Array.Empty<float>();
    private int _sparseCount;
    internal float SpaceAdvance;
    /// <summary>The look of the game's own text, when this face draws as that does: its glyphs carry the game's outline as
    /// their black layer, and its pen moves in whole px.</summary>
    internal GameText? Look { get; private set; }
    /// <summary>The px the game adds after a glyph before it rounds the pen.</summary>
    private float _penGap;

    /// <summary>Draws this face, <paramref name="px"/> high, as the game draws its own text. Before the first glyph.</summary>
    internal void UseGameLook(GameText look, float px)
    {
        Look = look;
        _penGap = RustHost.GameTextPenGap(look.Spacing, px, look.Px);
        SpaceAdvance = RustHost.GameTextPenStep(SpaceAdvance, _penGap);
    }
    /// <summary>The advance of this face's widest digit: the cell <see cref="UiText.DrawFigures"/> sets every digit in.</summary>
    internal float FigureAdvance { get; private set; }

    internal ReadOnlySpan<float> DenseAdv => _denseAdv;
    internal ReadOnlySpan<byte> DenseOk => _denseOk;
    internal ReadOnlySpan<int> SparseCp => _sparseCp.AsSpan(0, _sparseCount);
    internal ReadOnlySpan<float> SparseAdv => _sparseAdv.AsSpan(0, _sparseCount);

    /// <summary>Cached delegate for <see cref="AdvanceOf"/>, reused across all WrapRunes calls to avoid
    /// per-call delegate allocation.</summary>
    public readonly System.Func<System.Text.Rune, float> AdvanceOfCached;

    public bool TryGet(int cp, out Glyph g)
    {
        int slot = RustHost.UiGlyphDenseSlot(cp);
        if (slot >= 0) { g = _dense[slot]; return _denseOk[slot] != 0; }
        return _sparse.TryGetValue(cp, out g);
    }

    /// <summary>Scaled pixel advance for a rune; falls back to the space advance for uncovered codepoints.</summary>
    public float AdvanceOf(System.Text.Rune r)
        => RustHost.UiGlyphLookupAdvance(r.Value, _denseAdv, _denseOk, SparseCp, SparseAdv, SpaceAdvance);

    /// <summary>A digit 0 to 9: the characters a changing number is made of.</summary>
    internal static bool IsFigure(int cp) => cp is >= '0' and <= '9';

    internal void Store(int cp, Glyph g)
    {
        if (Look != null) g.Advance = RustHost.GameTextPenStep(g.Advance, _penGap);
        int slot = RustHost.UiGlyphDenseSlot(cp);
        if (slot >= 0)
        {
            _dense[slot] = g;
            _denseOk[slot] = 1;
            _denseAdv[slot] = g.Advance;
            if (IsFigure(cp)) FigureAdvance = MathF.Max(FigureAdvance, g.Advance);
        }
        else
        {
            _sparse[cp] = g;
            int idx = RustHost.UiGlyphSparseLookup(SparseCp, cp);
            if (idx >= 0)
            {
                _sparseAdv[idx] = g.Advance;
            }
            else
            {
                if (_sparseCount == _sparseCp.Length)
                {
                    int nextCap = _sparseCp.Length == 0 ? 16 : _sparseCp.Length * 2;
                    Array.Resize(ref _sparseCp, nextCap);
                    Array.Resize(ref _sparseAdv, nextCap);
                }
                int ins = _sparseCount;
                while (ins > 0 && _sparseCp[ins - 1] > cp)
                {
                    _sparseCp[ins] = _sparseCp[ins - 1];
                    _sparseAdv[ins] = _sparseAdv[ins - 1];
                    ins--;
                }
                _sparseCp[ins] = cp;
                _sparseAdv[ins] = g.Advance;
                _sparseCount++;
            }
        }
    }

    internal int Count
    {
        get { int n = _sparse.Count; for (int i = 0; i < DenseCeil; i++) if (_denseOk[i] != 0) n++; return n; }
    }

    /// <summary>Test-only: register a glyph advance for a codepoint so off-device self-checks can exercise
    /// measurement/alignment without a native font bake.</summary>
    internal void SetTestGlyph(int cp, float advance) => Store(cp, new Glyph { Advance = advance });

    /// <summary>Test-only: a glyph with a box, so a draw emits its quad: <paramref name="w"/> by <paramref name="h"/> px,
    /// standing on the baseline.</summary>
    internal void SetTestGlyph(int cp, float advance, int w, int h) =>
        Store(cp, new Glyph { Advance = advance, W = w, H = h, YOff = -h, U1 = 1f, V1 = 1f });
}
