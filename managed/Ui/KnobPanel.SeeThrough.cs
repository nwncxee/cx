using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>See-through while dragging: while a slider or colour channel is held, everything but the title bar and the
/// dragged row fades to nothing over a short, motion-scaled ramp, and the row sits on a compact backdrop of its own, so
/// the change it makes shows behind the panel. Input is untouched -- the panel still hit-tests as a whole. The fade is
/// done in place on the vertices drawn between marks, so it allocates nothing.</summary>
public sealed partial class KnobPanel
{
    /// <summary>The fade's full length, before <see cref="UiMotion.ScaleSec"/>.</summary>
    private const float SeeThroughSec = 0.12f;

    /// <summary>0 = the whole panel, 1 = only the title bar and the dragged row.</summary>
    private float _seeT;
    /// <summary>The flat batch's vertex count at the last <see cref="SeeMark"/>.</summary>
    private int _seeMarkB;

    /// <summary>How far the panel has faded to its dragged row (0..1), for the host and the self-check.</summary>
    internal float SeeThroughAmount => _seeT;

    /// <summary>Step the fade toward on while a drag holds a row (and the setting allows it), off otherwise.</summary>
    private void StepSeeThrough()
        => _seeT = RustHost.KpSeeThroughStep(_seeT, _grab != null && SeeThroughDrag, _animDt, UiMotion.ScaleSec(SeeThroughSec));

    /// <summary>Start a segment that <see cref="SeeFade"/> will fade. Nothing while the panel shows whole.</summary>
    private void SeeMark(VertexBatch b, Skin? skin, Skin? rowArt)
    {
        if (_seeT <= 0f) return;
        _seeMarkB = b.VertexCount;
        skin?.Mark();
        rowArt?.Mark();
    }

    /// <summary>Fade everything drawn since <see cref="SeeMark"/> by the see-through amount.</summary>
    private void SeeFade(VertexBatch b, Skin? skin, Skin? rowArt)
    {
        if (_seeT <= 0f) return;
        float k = 1f - _seeT;
        b.ScaleAlphaFrom(_seeMarkB, k);
        skin?.FadeSinceMark(k);
        rowArt?.FadeSinceMark(k);
    }

    /// <summary>The dragged row's own backdrop, fading in as the rest fades out: the row column's width, the row's
    /// height plus a little air.</summary>
    private void SeeBackdrop(VertexBatch b, Skin? skin, Row r, float top, float bgA)
    {
        float pad = 0.35f * Em;
        float x0 = List.X, x1 = List.X + List.W, y0 = top - pad, y1 = top + r.H + pad;
        if (Art(skin, NativeChrome.Frame, x0, y0, x1, y1, _seeT * bgA)) return;
        Fill(b, x0, y0, x1, y1, PanelBg, 0.96f * bgA * _seeT);
        Outline(b, x0, y0, x1, y1, Border, _seeT);
    }
}
