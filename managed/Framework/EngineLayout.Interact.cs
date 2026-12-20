namespace CX.Framework;

/// <summary>Rows of <see cref="EngineLayout"/> for Interact: what a press reads off a nearby placeable, door, trigger, item
/// or corpse, and the game's key table. Each is read alike on both programs off the object's update reader, its radial
/// menu and the engine's default action on it, or for the key rows off CExoInput's event descriptions.</summary>
public static unsafe partial class EngineLayout
{
    /// <summary>CNWCPlaceable -&gt; "this placeable is a body bag" (int): the dropped-loot container a dead creature
    /// leaves. The update reader sets it from the server's flag; the bag's owner id is the dword before it.</summary>
    public static readonly int PlaceableBodyBag = Field<int>("CNWCPlaceable", "bodyBag", Expect.Byte01);
    /// <summary>CNWCPlaceable -&gt; locked (int), what the radial tests to offer Unlock and Pick Lock.</summary>
    public static readonly int PlaceableLocked = Field<int>("CNWCPlaceable", "locked", Expect.Byte01);
    /// <summary>CNWCPlaceable -&gt; a trap on it the player has found (int), what the radial tests to offer Disarm.</summary>
    public static readonly int PlaceableTrapShown = Field<int>("CNWCPlaceable", "trapShown", Expect.Byte01);
    /// <summary>CNWCDoor -&gt; locked (int), the door radial's Unlock test.</summary>
    public static readonly int DoorLocked = Field<int>("CNWCDoor", "locked", Expect.Byte01);
    /// <summary>CNWCDoor -&gt; a trap on it the player has found (int), the door radial's Disarm test.</summary>
    public static readonly int DoorTrapShown = Field<int>("CNWCDoor", "trapShown", Expect.Byte01);
    /// <summary>Virtual slot of <c>CGameObject::AsNWCDoor()</c>, the cast the default action makes on type byte 10: the
    /// base answers null and <c>CNWCDoor</c>'s override is an identity <c>return this</c>. Linux <c>vtbl+0x30</c>,
    /// Windows <c>vtbl+0x28</c>.</summary>
    public static readonly int GameObjAsNWCDoorSlot = Field("CGameObject", "vtbl.AsNWCDoor", Expect.VtblSlot, sig: "IntPtr()");
    /// <summary>CNWCCreature -&gt; lootable (int): the default action opens a dead creature's inventory when it is 1
    /// and <see cref="CreatureAiFlags"/> is 0.</summary>
    public static readonly int CreatureLootable = Field<int>("CNWCCreature", "lootable", Expect.Byte01);

    /// <summary>CNWCDoor -&gt; "this door leads to another area" (int), what SetIsAreaTransition writes. A click on a
    /// closed one opens it; a click on an open one walks the player through it.</summary>
    public static readonly int DoorAreaTransition = Field<int>("CNWCDoor", "areaTransition", Expect.Byte01);
    /// <summary>CNWCDoor -&gt; the door's state (ONE byte), what GetState returns: 0 closed, 1 and
    /// 2 open one way or the other, 3 destroyed, which the door add also writes for a generic door with no visible model.</summary>
    public static readonly int DoorState = Field<byte>("CNWCDoor", "state");
    /// <summary>CNWCTrigger -&gt; "this trigger is a trap" (int), set by the trigger add from the server's flag.</summary>
    public static readonly int TriggerIsTrap = Field<int>("CNWCTrigger", "isTrap", Expect.Byte01);
    /// <summary>CNWCTrigger -&gt; "this trigger leads to another area" (int); the trigger add sets it on a trigger that is
    /// not a trap.</summary>
    public static readonly int TriggerAreaTransition = Field<int>("CNWCTrigger", "areaTransition", Expect.Byte01);
    /// <summary>CNWCTrigger -&gt; how many points its outline holds (int; the message carries a byte).</summary>
    public static readonly int TriggerVertexCount = Field<int>("CNWCTrigger", "vertexCount");
    /// <summary>CNWCTrigger -&gt; its outline, <see cref="TriggerVertexCount"/> world-space points of three floats each
    /// (<c>Vec3*</c>), every height raised 0.05 over the ground.</summary>
    public static readonly int TriggerVertices = Field<IntPtr>("CNWCTrigger", "vertices");
    /// <summary>Virtual slot of <c>CGameObject::AsNWCTrigger()</c>: the base answers null and <c>CNWCTrigger</c>'s
    /// override is an identity <c>return this</c>. Linux <c>vtbl+0x80</c>, Windows <c>vtbl+0x78</c>.</summary>
    public static readonly int GameObjAsNWCTriggerSlot = Field("CGameObject", "vtbl.AsNWCTrigger", Expect.VtblSlot, sig: "IntPtr()");

    /// <summary>CNWCItem -&gt; the id of the creature wearing it, 0x7f000000 when none. An item's default action on a worn
    /// item runs the wearer's, which attacks a hostile one.</summary>
    public static readonly int ItemEquippedBy = Field<uint>("CNWCItem", "equippedBy");

    /// <summary>CExoInput -&gt; its CExoInputInternal, what every CExoInput call forwards to.</summary>
    public static readonly int ExoInputInternal = Field<CX.Engine.CExoInputInternal>("CExoInput", "internal");
    /// <summary>CExoInputInternal -&gt; its input event lists, an array of one CExoLinkedListInternal* per device, each
    /// holding the CExoInputEventDesc records SetEventDescriptions adds for that device.</summary>
    public static readonly int ExoInputDescLists = Field<CX.Engine.CExoInputDescLists>("CExoInputInternal", "descLists");
    /// <summary>The event list array -&gt; device 0's, the keyboard's: every description in it is a key's.</summary>
    public static readonly int DescListsKeyboard = Field<CX.Engine.CExoLinkedListInternal>("CExoInputDescLists", "keyboard");
    /// <summary>CExoInputInternal -&gt; the engine's key table: entry i is the SDL scancode of engine key i. AddEvent
    /// looks a key-down's scancode up in entries 10 to 0x69, the keyboard's keys.</summary>
    public static readonly int ExoInputKeyScancodes = Field<int>("CExoInputInternal", "keyScancodes", count: 0x6a);
    /// <summary>CExoInputInternal -&gt; Shift held (int), the modal slot GetModalKeys()[2] points at. Only the hotkey handler
    /// writes it, from a Shift key's down and up, and IsModalKeyDown_Shift reads it: a click with it set walks.</summary>
    public static readonly int ExoInputShiftHeld = Field<int>("CExoInputInternal", "shiftHeld", Expect.Byte01);
    /// <summary>CExoInputInternal -&gt; Ctrl held (int), GetModalKeys()[3], written and read as <see cref="ExoInputShiftHeld"/> is.</summary>
    public static readonly int ExoInputCtrlHeld = Field<int>("CExoInputInternal", "ctrlHeld", Expect.Byte01);
    /// <summary>CExoInputEventDesc -&gt; the action it runs (uint): 37 to 108 are keymap.2da's rows Action37 to Action108.</summary>
    public static readonly int InputDescAction = Field<uint>("CExoInputEventDesc", "action");
    /// <summary>CExoInputEventDesc -&gt; its key (uint): the engine key in the low byte, the modifier above it (0 none).</summary>
    public static readonly int InputDescKey = Field<uint>("CExoInputEventDesc", "key");
    /// <summary>The 2DA table -&gt; keymap.2da, the table SetEventDescriptions and the Key Mapping panel read a
    /// remappable action's default key and its name strref from, the same hop on both builds.</summary>
    public static readonly int TwoDimKeymap = Field<IntPtr>("CTwoDimArrays", "keymap");
    /// <summary>CTwoDimArrays -&gt; <c>actions.2da</c> (<c>C2DA*</c>), read in <c>CPanelActionQueue::AddAction</c>
    /// and <c>AddSpecialAttack</c> (Linux +0x1e8, Windows +0x1e8).</summary>
    public static readonly int TwoDimActions = Field<IntPtr>("CTwoDimArrays", "actions");

    /// <summary>CPanelActionQueue -&gt; the queued-button pointer array (<c>CPanelActionQueueButton**</c>),
    /// 8 bytes before <see cref="ActionQueueCount"/> (Linux +0xf8, Windows +0xf0).</summary>
    public static readonly int ActionQueueQueued = Field<IntPtr>("CPanelActionQueue", "queuedItems");
    /// <summary>CPanelActionQueueButton -&gt; target object id (uint), written in <c>AddAction</c>
    /// (Linux +0x104, Windows +0xe4).</summary>
    public static readonly int ActionQueueBtnTarget = Field<uint>("CPanelActionQueueButton", "targetId");
    /// <summary>CPanelActionQueueButton -&gt; action-queue type id (ushort), matched in <c>DeleteAction</c>
    /// and sent by <c>HandleActionClick</c> (Linux +0x10c, Windows +0xec).</summary>
    public static readonly int ActionQueueBtnType = Field<ushort>("CPanelActionQueueButton", "actionType");
    /// <summary>CPanelActionQueueButton -&gt; action group id (ushort), matched in <c>DeleteAction</c>
    /// and sent by <c>HandleActionClick</c> (Linux +0x10e, Windows +0xee).</summary>
    public static readonly int ActionQueueBtnGroup = Field<ushort>("CPanelActionQueueButton", "groupId");
    /// <summary>CPanelActionQueueButton -&gt; the action's world position (<c>Vector3</c>), copied from the <c>Vector</c>
    /// argument by <c>AddAction</c> and <c>AddSpecialAttack</c> (Linux +0xf8, Windows +0xd8). Only meaningful for the
    /// action types the PlayerInfo update reads three floats for (0, 2, 4, 12 and 19); for the rest the engine passes
    /// whatever its locals hold.</summary>
    public static readonly int ActionQueueBtnPosition = Field<System.Numerics.Vector3>("CPanelActionQueueButton", "position");
    /// <summary>CPanelActionQueueButton -&gt; 1 on a special attack (int): <c>AddSpecialAttack</c> sets it and queues the
    /// button ahead of the plain actions; the button constructor leaves it 0 (Linux nm @0x676880 +0x108, Windows rva
    /// 0x8741f0 +0xe8).</summary>
    public static readonly int ActionQueueBtnSpecial = Field<int>("CPanelActionQueueButton", "special");
    /// <summary>CGuiInGame -&gt; the player state bar (<c>CPanelPlayerStateBar*</c>), the strip of effect icons. The
    /// PlayerInfo update's effect block feeds it, and <c>RegisterActivePopup</c> deactivates it beside the action queue
    /// (+0xb0 on both builds; Windows rva 0x7b4f70 reads it through <c>GetInGameGui</c>).</summary>
    public static readonly int GuiInGamePlayerStateBar = Field<CX.Engine.CPanelPlayerStateBar>("CGuiInGame", "playerStateBar");
    /// <summary>CPanelPlayerStateBar -&gt; its effect buttons (<c>CGuiButton**</c>), newest first: <c>AddEffect</c> inserts
    /// at index 0 and <c>FindEffect</c> walks them by icon id (Linux +0xf8, Windows rva 0x895b40 +0xf0).</summary>
    public static readonly int PlayerStateBarItems = Field<IntPtr>("CPanelPlayerStateBar", "items");
    /// <inheritdoc cref="PlayerStateBarItems"/>
    public static readonly int PlayerStateBarCount = Field<int>("CPanelPlayerStateBar", "count");
    /// <summary>CGuiObject -&gt; its id (uint). On an effect button <c>AddEffect</c> stores the effecticons.2da row there,
    /// which <c>FindEffect</c> matches and <c>HandleEffectIconClick</c> sends (+0x18 on both builds; Windows rva 0x895340).</summary>
    public static readonly int GuiObjectId = Field<uint>("CGuiObject", "id");
    /// <summary>CTwoDimArrays -&gt; <c>effecticons.2da</c> (<c>C2DA*</c>), whose "Icon" and "StrRef" columns
    /// <c>CPanelPlayerStateBar::AddEffect</c> reads (+0x240 on both builds; Linux nm @0x69f5a0, Windows rva 0x895340).</summary>
    public static readonly int TwoDimEffectIcons = Field<IntPtr>("CTwoDimArrays", "effectIcons");
}
