namespace CX.Ui;

/// <summary>How the game draws one of its own text fonts, from the font's <c>.txi</c>: how much its letters are brightened,
/// how dark the outline under them is, and the extra advance in the <c>.txi</c>'s units. <paramref name="Px"/> is the font's
/// height in the game's chat at GUI scale 1.</summary>
internal readonly record struct GameText(float Contrast, float Outline, float Spacing, int Px);
