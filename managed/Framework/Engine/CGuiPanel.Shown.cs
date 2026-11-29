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

    /// <summary>Bit 2 of the state word: hidden by <c>CGuiPanel::Hide</c>, tested by <c>CQuickChat::UnHide</c>.</summary>
    private const uint HiddenBit = 2u;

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

    /// <summary>Hidden bit (bit 2) of the state word: <c>CGuiPanel::Hide</c> sets it, <c>UnHide</c> clears it.</summary>
    public bool Hidden
    {
        get
        {
#pragma warning disable RS0030 // the state word's readers live in this file
            return (State & HiddenBit) != 0;
#pragma warning restore RS0030
        }
    }

    /// <summary>Clear the hidden bit without re-attaching the model, so hiding a stock panel does not collide with
    /// the engine's own <c>Hide</c>/<c>UnHide</c> state machine.</summary>
    public void ClearHiddenBit()
    {
#pragma warning disable RS0030 // the state word's readers and writers live in this file
        State &= ~HiddenBit;
#pragma warning restore RS0030
    }

    /// <summary>Clear the active bit, matching <c>CGuiPanel::Deactivate</c> (which leaves the hidden bit untouched).</summary>
    internal void FakeDeactivate()
    {
#pragma warning disable RS0030 // the state word's readers and the fakes' writer live in this file
        State &= ~1u;
#pragma warning restore RS0030
    }

    /// <summary>Set the hidden bit, matching <c>CGuiPanel::Hide</c> on both active and inactive panels.</summary>
    internal void FakeHide()
    {
#pragma warning disable RS0030 // the state word's readers and the fakes' writer live in this file
        State |= HiddenBit;
#pragma warning restore RS0030
    }

    /// <summary>A self-check's fake panel takes the state word the engine leaves: 1 after <c>Activate</c>, 3 after
    /// <c>Hide</c> on an active panel, 0 after <c>Deactivate</c> on an unhidden one.</summary>
    internal void FakeState(uint state)
    {
#pragma warning disable RS0030 // the state word's readers and the fakes' writer live in this file
        State = state;
#pragma warning restore RS0030
    }
}
