using CX.Framework;
using CX.Services.ActionQueue;
using CX.Services.Camera;
using CX.Services.Chat;
using CX.Services.Dialog;
using CX.Services.Effects;
using CX.Services.Examine;
using CX.Services.Inventory;
using CX.Services.Map;
using CX.Services.Quickbar;
using CX.Services.Spellbook;
using CX.Ui;

namespace CX.Services.Setup;

/// <summary>Puts the windows back where <see cref="SetupKnobs.Layout"/> has them. Cold.</summary>
internal static class SetupLayout
{
    /// <summary>Forgets where the player put CX's windows, the chat's and the game's panels, and how the quickbar's rows lie;
    /// laid out like the game, the quickbar goes back to its one row, its size and its wide slots too. Which windows are on
    /// and how big any other is stay as they are. The settings panel, the FPS counter and the tools (chat log, Workshop) are
    /// not part of the game's screen and stay too.</summary>
    internal static void PutWindowsBack()
    {
        ChatService.PutBack();
        if (SetupKnobs.LikeGame)
        {
            QuickbarKnobs.Rows.Reset();
            QuickbarKnobs.Size.Reset();
            QuickbarKnobs.CellWidth.Reset();
        }
        QuickbarKnobs.Arrange.Reset();
        QuickbarKnobs.Orient.Reset();
        foreach (Knob<string> orient in QuickbarKnobs.LooseOrients) orient.Reset();
        QuickbarService.ResetPositions();
        ActionQueueService.ResetPosition();
        EffectsService.ResetPosition();
        ExamineService.ResetPositions();
        InventoryKnobs.Placement.Reset();
        SpellbookKnobs.BookPlacement.Reset();
        SpellbookKnobs.QuickcastPlacement.Reset();
        SpellbookKnobs.IslandPlacement.Reset();
        MapKnobs.FullPlacement.Reset();
        MapKnobs.MinimapPlacement.Reset();
        MapService.Relayout();
        DialogKnobs.Placement.Reset();
        TabTarget.FramePlacement.Reset();
        NativePanelsBridge.Reset();
        KnobGroup.Log?.Info($"SetupLayout: every window is back in its place ({SetupKnobs.Layout.V})");
    }
}
