using System;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's Picture tab: focus and blur, black bars, the fade and how much color grading is mixed in; and the bars and
/// the fade themselves, which stay while the toolset is hidden. The values are Rust's (<c>cx_core::camera::film</c>).</summary>
internal static unsafe partial class PhotoPanel
{
    /// <summary>The widescreen shape the bars close to.</summary>
    private const float WideAspect = 2.39f;

    private sealed class PhotoPictureState
    {
        public readonly ScrollColumn Scroll = new() { BarWidthPx = 8f };
        public readonly string[] PicNames = ["Focus distance", "Sharp depth", "Blur", "Grading amount", "Black bars", "Fade to black"];
        public readonly string[] PicTips =
            ["How far from the camera the picture is sharp, in meters. It shows once Blur is above 0.",
             "How deep the sharp part is around the focus distance, in meters.",
             "How much is blurred in front of and behind the sharp part. At 0 your own depth of field setting applies.",
             "How much of the color grading (LUT) in play is mixed in: key it to fade a look in or out.",
             "Black bars over and under the picture, up to the 2.39:1 of the cinema. They stay when the toolset is hidden.",
             "The whole picture into black, for the start or the end of a shot. It stays when the toolset is hidden."];
        public readonly float[] PicLo = [0.5f, 0f, 0f, 0f, 0f, 0f], PicHi = [45f, 30f, 5f, 1f, 1f, 1f], PicDef = [6f, 3f, 0f, 1f, 0f, 0f];
    }

    // ---- the tab ----

    private static void PictureContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        PhotoPictureState p = S.Picture;
        float top = BeginColumn(b, p.Scroll, x0, vy0, x1, vy1, out float cx1), cy = top;
        if (Section(b, small, "Focus", ref S.Open[SecFocus], PicturesChanged(0, PhotoPicture.Blur), x0, ref cy, cx1))
        {
            for (int slot = 0; slot <= PhotoPicture.Blur; slot++) cy = PictureRow(b, small, slot, x0, cy, cx1);
            float y1 = cy + S.RowH;
            if (Visible(cy, y1))
            {
                if (TextButton(b, UiChrome.FlatOnly, small, "Focus on me", x0, cy, cx1, y1, false, scrolled: true) && !Anim(DoFocusMe)) Say("The track is full: delete a key first.");
                if (HotIn(x0, cy, cx1, y1)) Hover("photo:focusme", "Sets the focus distance to your character's eyes, with some blur if there is none.", x0, cy, y1);
            }
            cy = y1 + S.Gap * 0.5f;
        }
        if (Section(b, small, "Frame", ref S.Open[SecFrame], PicturesChanged(PhotoPicture.Blur + 1, PhotoPicture.Slots - 1), x0, ref cy, cx1))
            for (int slot = PhotoPicture.Blur + 1; slot < PhotoPicture.Slots; slot++) cy = PictureRow(b, small, slot, x0, cy, cx1);
        EndColumn(b, p.Scroll, top, cy);
    }

    private static int PicturesChanged(int from, int to)
    {
        int n = 0;
        for (int slot = from; slot <= to; slot++)
            if (S.Strip.V.Pic[slot] != S.Picture.PicDef[slot]) n++;
        return n;
    }

    private static float PictureRow(VertexBatch b, GlyphAtlas small, int slot, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        Pass(IdPicture | slot, cy);
        if (!Visible(cy, y1)) return y1;
        PhotoPictureState f = S.Picture;
        float v = S.Strip.V.Pic[slot];
        bool touched = v != f.PicDef[slot];
        Label(b, small, f.PicNames[slot], f.PicTips[slot], f.PicTips[slot], touched, x0, cy, x1);
        Slider(b, small, IdPicture | slot, v, f.PicLo[slot], f.PicHi[slot], x0, cy, x1, tapered: slot <= PhotoPicture.Range, step: slot <= PhotoPicture.Range ? 0.1f : 0.01f);
        if (touched && S.Drag != (IdPicture | slot) && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to where it starts.")) SetPicture(slot, f.PicDef[slot]);
        return y1;
    }

    private static void SetPicture(int slot, float v)
    {
        if (!Anim(DoPic, slot, v)) Say("The Picture track is full: delete a key first.");
        else if (slot == PhotoPicture.Blur && v > 0f && Dof.Enabled.Enforced && !Dof.Enabled.V) Say("The server keeps depth of field off.");
    }

    // ---- on the screen ----

    /// <summary>The bars and the fade, under the toolset.</summary>
    private static bool DrawPicture(VertexBatch b, int vw, int vh)
    {
        float* v = stackalloc float[PhotoPicture.Slots];
        if (!PhotoPicture.Read(v)) return false;
        float bars = Bar(vw, vh, v[PhotoPicture.Bars]), fade = v[PhotoPicture.Fade];
        if (bars > 0f)
        {
            b.Rect(0f, 0f, vw, bars, 0f, 0f, 0f, 1f);
            b.Rect(0f, vh - bars, vw, vh, 0f, 0f, 0f, 1f);
        }
        if (fade > 0f) b.Rect(0f, 0f, vw, vh, 0f, 0f, 0f, fade);
        return bars > 0f || fade > 0f;
    }

    /// <summary>How tall each bar is on a <paramref name="vw"/> x <paramref name="vh"/> screen.</summary>
    internal static float Bar(int vw, int vh, float amount)
        => MathF.Round(MathF.Max(0f, vh - vw / WideAspect) * 0.5f * Math.Clamp(amount, 0f, 1f));

    /// <summary>The bars and the fade while the toolset is hidden.</summary>
    private static void DrawPictureAlone()
    {
        if (!S.Ready || !RustHost.FreeCamActive || !GameGate.InWorld || !S.Faces.Ensure(FontRegistry.DefaultName)) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0 || vh <= 0) return;
        GlyphAtlas text = S.Faces.Text!;
        VertexBatch b = S.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        b.Reset(text.SolidU, text.SolidV);
        if (DrawPicture(b, vw, vh)) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
