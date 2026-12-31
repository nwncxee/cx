using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>Hosts <see cref="ItemGroupsEditor"/>: its window, its faces and the draw. It opens from the Sort menu and closes with the
/// inventory.</summary>
internal static class ItemGroupsPanel
{
    private const string FaceOwner = "itemgroups";

    private sealed class PanelState
    {
        public ItemGroupsEditor? Editor;
        public Window? Win;
        public VertexBatch? Batch;
        public float BodyPx, SmallPx;
        public int Epoch = -1;
    }

    private static readonly PanelState _s = new();

    internal static void Init(InventoryWindow inv)
    {
        _s.Editor = new ItemGroupsEditor(inv);
        _s.Win = KnobPanelService.NewWindow(_s.Editor.Panel, Draw);
    }

    internal static void Open()
    {
        if (_s.Editor?.Panel is not { Open: false } p || _s.Win is not { } win) return;
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f, vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        TakeFaces(p, vw, vh, out GlyphAtlas? body, out GlyphAtlas? small);
        p.OpenAt(vw, vh, _s.BodyPx, body, small);
        UiHost.BringToFront(win);
        KnobPanelService.Sync(p, win);
    }

    internal static void Close()
    {
        if (_s.Editor?.Panel is { Open: true } p) KnobPanelService.Close(p, _s.Win);
    }

    /// <summary>Ask for the faces that fit the screen, and give the ones before them back.</summary>
    private static void TakeFaces(KnobPanel p, float vw, float vh, out GlyphAtlas? body, out GlyphAtlas? small)
    {
        (float wasBody, float wasSmall) = (_s.BodyPx, _s.SmallPx);
        p.FitFacePx(vw, vh, Metrics.GameUiScale, out _s.BodyPx, out _s.SmallPx);
        if (wasBody > 0f && wasBody != _s.BodyPx && wasBody != _s.SmallPx) TextRig.ReleaseFace(wasBody, FaceOwner);
        if (wasSmall > 0f && wasSmall != wasBody && wasSmall != _s.BodyPx && wasSmall != _s.SmallPx) TextRig.ReleaseFace(wasSmall, FaceOwner);
        TextRig.FacePair(_s.BodyPx, _s.SmallPx, FaceOwner, out body, out small, out _s.Epoch);
    }

    /// <summary>Per frame (render thread, hot): follow the screen's size and the faces, then draw. Allocates nothing while neither
    /// changes.</summary>
    private static void Draw()
    {
        if (_s.Editor?.Panel is not { Open: true } p) return;
        KnobPanelService.Sync(p, _s.Win);
        if (!GameGate.InGame) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        p.FitFacePx(vw, vh, Metrics.GameUiScale, out float bodyPx, out float smallPx);
        if (vw != (int)p.VpW || vh != (int)p.VpH || bodyPx != _s.BodyPx || smallPx != _s.SmallPx)
        {
            TakeFaces(p, vw, vh, out GlyphAtlas? body, out GlyphAtlas? small);
            p.Rebase(vw, vh, _s.BodyPx, body, small);
        }
        else if (_s.Epoch != TextRig.AtlasEpoch)
        {
            TextRig.BakedFacePair(_s.BodyPx, _s.SmallPx, out p.Body, out p.Small, out _s.Epoch);
            if (!p.Editing) { p.Place(); p.Relayout(); }
        }
        if (p.Body is not { } atlas) return;
        VertexBatch b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        p.Emit(b);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
