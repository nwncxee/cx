using CX.Framework;

namespace CX.Ui;

/// <summary>The stock panels a server can turn off with NWScript's <c>SetGuiPanelDisabled</c>, numbered as its
/// <c>GUI_PANEL_*</c> constants. A CX window that replaces one names it in <see cref="Window.StandsFor"/>.</summary>
public enum GuiPanel
{
    /// <summary>No stock panel: the server's panel switches do not apply.</summary>
    None = -1,
    PlayerDeath = 0,
    /// <summary>The area map. A window that shows any of the area's map stands in for it, the minimap included.</summary>
    Minimap = 2,
    Compass = 3,
    Inventory = 4,
    PlayerList = 5,
    Journal = 6,
    Spellbook = 7,
    CharacterSheet = 8,
    LevelUp = 9,
    /// <summary>The inventory's gold button.</summary>
    GoldInventory = 10,
    GoldBarter = 11,
    ExamineCreature = 12,
    ExamineItem = 13,
    ExaminePlaceable = 14,
    ExamineDoor = 15,
    RadialTile = 16,
    RadialTrigger = 17,
    RadialCreature = 18,
    RadialItem = 19,
    RadialPlaceable = 20,
    RadialDoor = 21,
    RadialQuickbar = 22,
}

/// <summary>What the server has done with <c>SetGuiPanelDisabled</c>, read from the engine's own record each time it
/// is asked (<c>cx_host::services::ui::gui_panels</c>); CX keeps no copy.
///
/// <para>A window that replaces a stock panel sets <see cref="Window.StandsFor"/>, and <see cref="UiHost"/> then keeps it
/// off the screen and out of the input while the panel is disabled. That covers a window nobody remembered to guard.
/// A service still asks <see cref="RefuseOpen"/> where the player opens the window, because that is what tells the
/// server about the attempt, as the stock panel does.</para></summary>
public static class GuiPanels
{
    /// <summary>The target of a disable that names no object (the engine's <c>OBJECT_INVALID</c>): it covers every
    /// target, and asking about it asks only for such a disable.</summary>
    public const uint AnyTarget = 0x7F00_0000;  // not-an-offset: engine OBJECT_INVALID

    /// <summary>Whether the server has <paramref name="panel"/> disabled for <paramref name="target"/>: by a disable
    /// naming that object, or by one naming none. False outside a module. Sends nothing.</summary>
    public static bool Disabled(GuiPanel panel, uint target = AnyTarget)
        => panel != GuiPanel.None && RustHost.GuiPanelDisabled((int)panel, target);

    /// <summary>Whether the server is opening a panel itself right now (<c>PopUpGUIPanel</c>). It may open one it has
    /// disabled, so a window opened while this is true sets <see cref="Window.ServerOpened"/>.</summary>
    public static bool ServerPopup => RustHost.GuiPanelServerPopup();

    /// <summary>Whether the server is, right now, opening <paramref name="panel"/> over its own disable. A window
    /// opened while this is true remembers it and answers so from <see cref="Window.ServerOpened"/>, until it closes.</summary>
    public static bool OpenedOverDisable(GuiPanel panel, uint target = AnyTarget) => ServerPopup && Disabled(panel, target);

    /// <summary>Ask before opening a window for <paramref name="panel"/>: true when the server has it disabled for
    /// <paramref name="target"/> and is not the one opening it, so the open must not happen. A refusal sends the
    /// server <c>GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN</c> with the panel and <paramref name="reported"/>, the object
    /// the stock panel would name (most name none).</summary>
    public static bool RefuseOpen(GuiPanel panel, uint target = AnyTarget, uint reported = AnyTarget)
        => panel != GuiPanel.None && RustHost.GuiPanelRefuseOpen((int)panel, target, reported);
}
