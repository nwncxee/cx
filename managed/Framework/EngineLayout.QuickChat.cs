namespace CX.Framework;

/// <summary>Rows of <see cref="EngineLayout"/> for the voice command menu V opens: where the client keeps it, the
/// category it shows, its panel, and each category's letter, line and children. Alike on both programs.</summary>
public static unsafe partial class EngineLayout
{
    /// <summary>CClientExoAppInternal -&gt; CQuickChat*, the voice command menu V opens. <c>QuickChatActivate</c>
    /// (Windows rva 0x6ac600) and <c>UnHideQuickChat</c> (0x6acda0) load it here on both builds.</summary>
    public static readonly int InternalQuickChat = Field<CX.Engine.CQuickChat>("CClientExoAppInternal", "quickChat");
    /// <summary>CQuickChat -&gt; the category the menu shows, null once closed: <c>Activate</c> stores the root,
    /// <c>ProcessKey</c> and <c>HandleGuiMouseSelection</c> store what the selection returns (Linux @0x941330 / 0x9413f0 / 0x941050).</summary>
    public static readonly int QuickChatCurrent = Field<CX.Engine.CQuickChat_Category>("CQuickChat", "current");
    /// <summary>CQuickChat -&gt; its embedded <c>CQuickChat_Gui</c> panel, the one <c>Activate</c> activates and captures the keyboard to.</summary>
    public static readonly int QuickChatPanel = Field<CX.Engine.CGuiPanel>("CQuickChat", "panel", embedded: true);
    /// <summary>CQuickChat_Category -&gt; the letter that picks it (a char). <c>CQuickChat_Category::ProcessKey</c>
    /// matches the key against it, <c>DisplayMenu</c> shows it before a colon (Linux @0x941090 / 0x940b70).</summary>
    public static readonly int QuickCatHotkey = Field<byte>("CQuickChat_Category", "hotkey");
    /// <summary>CQuickChat_Category -&gt; the strref of its line, which <c>DisplayMenu</c> fetches; one not found is left off the list.</summary>
    public static readonly int QuickCatStrref = Field<uint>("CQuickChat_Category", "strref");
    /// <summary>CQuickChat_Category -&gt; its child category pointers; a child's index is its picklist id.</summary>
    public static readonly int QuickCatChildren = Field<IntPtr>("CQuickChat_Category", "children");
    /// <summary>CQuickChat_Category -&gt; how many children (ushort); none makes it a voice line that <c>HandleSelection</c> speaks.</summary>
    public static readonly int QuickCatChildCount = Field<ushort>("CQuickChat_Category", "childCount");
}
