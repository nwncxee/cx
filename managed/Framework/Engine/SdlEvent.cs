using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Engine;

/// <summary>The words of an <c>SDL_Event</c> the extender reads, by event kind: the kinds overlap, so a field is
/// only meaningful for the events that carry it.</summary>
[StructLayout(LayoutKind.Explicit, Size = 56)]
public unsafe struct SdlEvent
{
    /// <summary>The event type.</summary>
    [FieldOffset(0x0)] public uint Type;
    /// <summary>A window event's kind.</summary>
    [FieldOffset(0xc)] public byte WindowKind;
    /// <summary>A key event's repeat flag.</summary>
    [FieldOffset(0xd)] public byte Repeat;
    /// <summary>A key event's scancode.</summary>
    [FieldOffset(0x10)] public int Scancode;
    /// <summary>A key event's keysym.</summary>
    [FieldOffset(0x14)] public int Sym;
    /// <summary>A key event's keysym, unsigned.</summary>
    [FieldOffset(0x14)] public uint SymU;
    /// <summary>A key event's modifiers (SDL_Keymod), as they stand once this key went down or up.</summary>
    [FieldOffset(0x18)] public ushort Mod;
    /// <summary>A mouse button event's button.</summary>
    [FieldOffset(0x10)] public byte Button;
    /// <summary>A mouse button event's click count: 2 for the second click of a double-click at the system's speed.</summary>
    [FieldOffset(0x12)] public byte Clicks;
    /// <summary>A mouse event's x.</summary>
    [FieldOffset(0x14)] public int X;
    /// <summary>A mouse event's y.</summary>
    [FieldOffset(0x18)] public int Y;
    /// <summary>A mouse motion's x delta.</summary>
    [FieldOffset(0x1c)] public int XRel;
    /// <summary>A mouse motion's y delta.</summary>
    [FieldOffset(0x20)] public int YRel;
    /// <summary>A wheel event's vertical scroll.</summary>
    [FieldOffset(0x14)] public int WheelY;
    /// <summary>A text-input event's UTF-8 text.</summary>
    [FieldOffset(0xc)] public SdlText Text;
}

/// <summary>The SDL_Keymod bits the extender tests, from SDL_keycode.h: either side's Shift or Ctrl, and left Alt.</summary>
public static class SdlKeymod
{
    /// <summary>KMOD_LSHIFT | KMOD_RSHIFT.</summary>
    public const int Shift = 0x0003;   // not-an-offset: SDL key/event code
    /// <summary>KMOD_LCTRL only.</summary>
    public const int LCtrl = 0x0040;   // not-an-offset: SDL key/event code
    /// <summary>KMOD_LCTRL | KMOD_RCTRL.</summary>
    public const int Ctrl = 0x00C0;    // not-an-offset: SDL key/event code
    /// <summary>KMOD_LALT only: right Alt is AltGr (accented letters; on Windows AltGr is LCTRL+RALT), so a chord on it
    /// would take normal typing.</summary>
    public const int LAlt = 0x0100;    // not-an-offset: SDL key/event code
    /// <summary>KMOD_RALT only.</summary>
    public const int RAlt = 0x0200;    // not-an-offset: SDL key/event code
}

/// <summary>The 32 bytes an <c>SDL_TextInputEvent</c> carries its UTF-8 text in.</summary>
[InlineArray(32)]
public struct SdlText
{
    private byte _first;
}
