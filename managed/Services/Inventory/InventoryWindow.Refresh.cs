using System.Diagnostics;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- the refresh button: the player asks the server for what the window shows again ----

    /// <summary>The refresh button's design width in the title bar, left of the close button.</summary>
    private const float RefreshW = 60f;
    private const string RefreshText = "Refresh";
    /// <summary>How long a refresh holds the button down: a press inside it does nothing, so a held mouse cannot flood the server.</summary>
    private const float RefreshSec = 1f;
    /// <summary>When the last refresh went out; meaningful once <see cref="_refreshed"/> is set.</summary>
    private long _refreshAt;
    private bool _refreshed;

    /// <summary>The button is down: a refresh went out less than <see cref="RefreshSec"/> ago.</summary>
    private bool RefreshDown => _refreshed && Clock() - _refreshAt < (long)(RefreshSec * Stopwatch.Frequency);

    /// <summary>A press on the refresh button: one <see cref="InvActKind.Refresh"/> a <see cref="RefreshSec"/> at most.</summary>
    private void PressRefresh()
    {
        if (RefreshDown) return;
        _refreshed = true;
        _refreshAt = Clock();
        UiSound.PlayButton();
        Act?.Invoke(new InvAction(InvActKind.Refresh));
    }

    /// <summary>Forget what the server sent of the backpack's pages and the open container's, so each page in view is asked for
    /// again, the streamed ones too, and drawn from the server's answer.</summary>
    public void ForgetPages()
    {
        Model.Forget();
        if (Loot.Open) Loot.Forget();
    }
}
