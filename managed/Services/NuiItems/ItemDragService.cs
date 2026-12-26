using System;
using System.Text;
using CX.Framework;
using CX.Services.Nui;

namespace CX.Services.NuiItems;

/// <summary>
/// Dragging an item between the elements of a server's NUI windows. The rules live in <see cref="ItemDragModel"/>; this
/// reads the element under the pointer from the NUI hit test, carries the image through the held-image primitive, and
/// hands a finished drop to the server as <c>drop;&lt;pressed id&gt;;&lt;id under the pointer&gt;;&lt;pressed window id&gt;;&lt;window id
/// under the pointer&gt;</c>. Released over no element the second id is empty; an Escape sends that and
/// <see cref="ItemDragModel.Escaped"/> as the last.
/// </summary>
internal static class ItemDragService
{
    /// <summary>The <see cref="ServerPolicy.EventMinor"/> action a finished drop is sent as.</summary>
    internal const string DropAction = "drop";

    /// <summary>The gesture under way, and the log that follows it.</summary>
    internal sealed class DragState
    {
        public readonly ItemDragModel Model = new();
        /// <summary>The image the pressed element drew, which the drag carries once it travels.</summary>
        public string Image = "";
        public ExtenderLog? Log;
    }

    private static readonly DragState _s = new();
    private static ItemDragModel Model => _s.Model;
    private static ExtenderLog? _log => _s.Log;

    /// <summary>
    /// Would a client whose hit test is <paramref name="armed"/> advertise the drag? The player's NUI work and the drag knob
    /// both have to be on, and the element under the pointer has to be knowable: without the hit test a drop could not name
    /// where it landed, so the server is better told nothing and left to its click-to-pick, click-to-place.
    /// </summary>
    internal static bool Live(bool armed) => RustHost.NuiItemsDragLive(armed, NuiKnobs.Enabled.V, NuiKnobs.Drag.V);

    /// <summary>True while the player, the server and the hooks all allow a drag.</summary>
    private static bool On => Live(NuiHitTest.Armed) && ItemDragPolicy.Count != 0;

    public static void Init(ExtenderLog log)
    {
        _s.Log = log;
        ItemDragPolicy.Init();
        HeldImageService.DragOwns(static (id, window) => On && ItemDragPolicy.Draggable(id, window));
        Capabilities.Register("drag", 2, static () => Live(NuiHitTest.Armed));
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
        NuiKnobs.Drag.Changed += Capabilities.Refresh;
    }

    /// <summary>A left press landed on NUI: arm the gesture when the element under the pointer was declared draggable.</summary>
    internal static void OnPress(int x, int y)
    {
        if (!On) return;
        string id = ElementUnderPointer(out string window, out string drawn);
        if (id.Length == 0 || !ItemDragPolicy.Draggable(id, window)) return;
        Model.Press(id, x, y, window);
        NuiHitTest.FollowPointer(true);
        _s.Image = CarryImage(id, drawn, window);
    }

    /// <summary>The pointer moved while a press is held.</summary>
    internal static void OnMotion(int x, int y)
    {
        if (!Model.Armed || !Model.Motion(x, y)) return;
        _log?.Info($"[drag] carrying {Model.Pressed} as {_s.Image}");
        if (_s.Image.Length != 0) HeldImageService.Carry(_s.Image);
    }

    /// <summary>The left button came up. A drag that travelled is a drop; a press that stayed put is the click the engine took.</summary>
    internal static void OnRelease()
    {
        if (!Model.Armed) return;
        string over = ElementUnderPointer(out string window, out _);
        if (over.Length == 0) window = NuiHitTest.PointedWindow() ?? Model.PressedWindow;
        NuiHitTest.FollowPointer(false);
        Act(Model.Release(over, window));
    }

    /// <summary>Escape: the gesture ends and nothing is dropped.</summary>
    internal static void OnCancel()
    {
        NuiHitTest.FollowPointer(false);
        Act(Model.Cancel());
    }

    /// <summary>The image a drag from <paramref name="pressedId"/> carries: its <c>held.pick.</c> image when the server declared
    /// one, else <paramref name="drawn"/>, the image the element drew when it was pressed.</summary>
    internal static string CarryImage(string pressedId, string drawn, string window = "") => HeldPicks.Find(pressedId, window) ?? drawn;

    /// <summary>True while an item is being carried, so a caller can leave the gesture alone.</summary>
    internal static bool Dragging => Model.Dragging;

    /// <summary>What a finished gesture does. A cancel is a drop on no element: the press reached the server as a click, which
    /// may have picked the item, and the server puts that pick down.</summary>
    internal static void Act(DragOutcome outcome)
    {
        switch (outcome.Kind)
        {
            case DragOutcomeKind.Drop:
                _log?.Info($"[drag] drop {outcome.Pressed} -> {outcome.Over}");
                ServerPolicy.Emit(DropAction, outcome.Pressed, outcome.Over, outcome.PressedWindow, outcome.OverWindow);
                HeldImageService.PutDown();
                break;
            case DragOutcomeKind.Cancel:
                _log?.Info($"[drag] cancelled on {outcome.Pressed}");
                ServerPolicy.Emit(DropAction, outcome.Pressed, "", outcome.PressedWindow, outcome.OverWindow);
                HeldImageService.CancelPick();
                HeldImageService.PutDown();
                break;
        }
    }

    /// <summary>The id of the element the pointer was last published over, empty when over none, its window's id, and the image
    /// it drew. Allocation-free until the id is one.</summary>
    private static string ElementUnderPointer(out string window, out string drawn)
    {
        window = drawn = "";
        if (!NuiHitTest.TryGet(out NuiHit hit)) return "";
        Span<char> id = stackalloc char[NuiHit.TokenCap];
        int n = Encoding.UTF8.GetChars(hit.Token(), id);
        if (n == 0) return "";
        drawn = Encoding.UTF8.GetString(hit.Image());
        Span<byte> win = stackalloc byte[NuiHit.TokenCap];
        window = Encoding.UTF8.GetString(NuiOverlayKeys<string>.WindowOf(in hit, win));
        return new string(id[..n]);
    }
}
