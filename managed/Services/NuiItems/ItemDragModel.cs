using System;
using CX.Framework;

namespace CX.Services.NuiItems;

/// <summary>What a release or a cancel asks the service to do.</summary>
internal enum DragOutcomeKind
{
    /// <summary>Nothing to do: no gesture was under way.</summary>
    None,
    /// <summary>The press never moved: it stays the click the engine already took.</summary>
    Click,
    /// <summary>A drop the server is told about.</summary>
    Drop,
    /// <summary>The gesture ended on no element: the server is told so, and the image is put down.</summary>
    Cancel,
}

/// <summary>A release's or a cancel's verdict: what to do, and for a drop the two element ids it names, each with the id of its
/// window (empty when it has none).</summary>
internal readonly struct DragOutcome
{
    public readonly DragOutcomeKind Kind;
    public readonly string Pressed, Over, PressedWindow, OverWindow;

    private DragOutcome(DragOutcomeKind kind, string pressed = "", string over = "", string pressedWindow = "", string overWindow = "")
    {
        Kind = kind; Pressed = pressed; Over = over; PressedWindow = pressedWindow; OverWindow = overWindow;
    }

    public static readonly DragOutcome None = new(DragOutcomeKind.None);
    public static DragOutcome Click(string pressed) => new(DragOutcomeKind.Click, pressed);
    public static DragOutcome Drop(string pressed, string over, string pressedWindow = "", string overWindow = "")
        => new(DragOutcomeKind.Drop, pressed, over, pressedWindow, overWindow);
    public static DragOutcome Cancel(string pressed, string pressedWindow = "", string overWindow = "")
        => new(DragOutcomeKind.Cancel, pressed, "", pressedWindow, overWindow);
}

/// <summary>
/// The press, move, release and cancel rules of a drag, with no engine in them: a press on a declared element arms the
/// gesture, a pointer that travels <see cref="SlopPx"/> from where it went down turns it into a drag, and the release
/// decides. A press that never moved stays a click. A release over no element cancels and names the window it was over,
/// if any; an Escape cancels and names <see cref="Escaped"/> there, so a server can tell the two apart.
/// </summary>
internal sealed class ItemDragModel
{
    /// <summary>What an Escape names as the window under the pointer. No window key can name it, for its <c>!</c>.</summary>
    internal const string Escaped = "!cancel";

    /// <summary>How far the pointer travels, in unscaled px, before a press becomes a drag.</summary>
    internal const int DefaultSlopPx = 4;

    /// <summary>The travel this model treats as a drag; the caller scales it for the display.</summary>
    internal int SlopPx = DefaultSlopPx;

    /// <summary>The element the press went down on, empty when no gesture is under way.</summary>
    public string Pressed { get; private set; } = "";
    /// <summary>The id of that element's window, empty when it has none.</summary>
    public string PressedWindow { get; private set; } = "";
    /// <summary>True once the pointer has travelled past the slop: the image is being carried.</summary>
    public bool Dragging => _sm.Dragging != 0;

    private RustDragStateMachine _sm = new() { SlopPx = DefaultSlopPx };

    /// <summary>True while a press is held, moved or not.</summary>
    public bool Armed => _sm.Armed != 0;

    /// <summary>A press went down on <paramref name="id"/> of <paramref name="window"/> at <paramref name="x"/>, <paramref name="y"/>. False when the id is
    /// empty, which is a press on no element and arms nothing.</summary>
    public bool Press(string id, int x, int y, string window = "")
    {
        _sm.SlopPx = SlopPx;
        Pressed = id;
        PressedWindow = window;
        return RustHost.NuiItemsDragPress(ref _sm, id.Length != 0, x, y);
    }

    /// <summary>The pointer moved. True on the frame the gesture becomes a drag, so the caller shows the image once.</summary>
    public bool Motion(int x, int y)
    {
        _sm.SlopPx = SlopPx;
        return RustHost.NuiItemsDragMotion(ref _sm, x, y);
    }

    /// <summary>The button came up over the element <paramref name="overId"/>, empty when over none, of
    /// <paramref name="overWindow"/>, empty when over no server window.</summary>
    public DragOutcome Release(string overId, string overWindow = "")
    {
        string pressed = Pressed, window = PressedWindow;
        byte kind = RustHost.NuiItemsDragRelease(ref _sm, overId.Length != 0);
        Pressed = PressedWindow = "";
        return (DragOutcomeKind)kind switch
        {
            DragOutcomeKind.Click => DragOutcome.Click(pressed),
            DragOutcomeKind.Drop => DragOutcome.Drop(pressed, overId, window, overWindow),
            DragOutcomeKind.Cancel => DragOutcome.Cancel(pressed, window, overWindow),
            _ => DragOutcome.None,
        };
    }

    /// <summary>Escape, or anything else that abandons the gesture. The release that follows finds nothing armed.</summary>
    public DragOutcome Cancel()
    {
        string pressed = Pressed, window = PressedWindow;
        byte kind = RustHost.NuiItemsDragCancel(ref _sm);
        Pressed = PressedWindow = "";
        return (DragOutcomeKind)kind == DragOutcomeKind.Cancel ? DragOutcome.Cancel(pressed, window, Escaped) : DragOutcome.None;
    }
}
