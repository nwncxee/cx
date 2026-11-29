namespace CX.Engine;

/// <summary>A panel's state word, read as the engine reads it.</summary>
public readonly unsafe partial struct CGuiPanel
{
    /// <summary>On screen: the state word is exactly 1 (active, not hidden), the engine's own test in <c>Hide</c>,
    /// <c>UnHide</c>, <c>Activate</c> and the inventory key's <c>ToggleDisplay</c>.</summary>
    public bool Shown
    {
        get
        {
#pragma warning disable RS0030 // Shown is the one reader of the raw state word
            return State == 1;
#pragma warning restore RS0030
        }
    }

    /// <summary>Activated, hidden or not: bit 1 of the state word. <c>Deactivate</c> clears it, <c>Hide</c> only adds
    /// bit 2, so the voice command menu CX hides stays active (Linux @0x787160).</summary>
    public bool Active
    {
        get
        {
#pragma warning disable RS0030 // the state word's readers live in this file
            return (State & 1u) != 0;
#pragma warning restore RS0030
        }
    }

    /// <summary>A self-check's fake panel takes the state word the engine leaves: 1 after <c>Activate</c>, 3 after
    /// <c>Hide</c> on an active panel, 0 after <c>Deactivate</c>.</summary>
    internal void FakeState(uint state)
    {
#pragma warning disable RS0030 // the state word's readers and the fakes' writer live in this file
        State = state;
#pragma warning restore RS0030
    }
}
