// A leaf-card level draws a share of its mesh's cards (MeshSimplify.LeafCut), and vLodGain is how many of the
// mesh's cards each kept one stands for: 0 on a base run and on a simplified level. A kept card owes the opacity
// of that many stacked, so light through the crown meets what it met through all of them: 1 - (1 - a)^gain.
// Zero and one stay themselves, so a texel that was cut or solid before is cut or solid now.
flat in float vLodGain;
float CxLodAlpha(float a)
{
    return vLodGain > 1.0 ? 1.0 - pow(clamp(1.0 - a, 0.0, 1.0), vLodGain) : a;
}
