using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Quickbar;

/// <summary>What one engine quick button shows, read for the CX bar each frame.</summary>
internal readonly record struct QuickSlot(byte Type, uint Item, uint Item2, int Param, bool Disabled, int Outline, string Icon, string Count);

/// <summary>
/// The engine side of the CX quickbar. The engine's <c>CPanelQuickBar</c> stays alive off-screen and keeps doing all of
/// the work -- the server sync, counts, ghosting, every action -- while CX draws its 36 buttons, each read off its button:
/// the icon's resref and the count label's text. The GUI hit-test answers a CX slot with its engine button, so a click, a
/// right-click menu or a drop there is the engine's own; its tooltip text is CX's to show.
/// </summary>
internal static unsafe partial class QuickbarNative
{
    /// <summary>The trampolines and each button's icon and count as last decoded, one lifetime: the session.</summary>
    private sealed class QuickbarNativeState
    {
        public QuickbarClickButtonFn Click;
        public GuiObjectHitCheckFn* Hit;
        public GuiManShowTooltipTextFn* Show;
        /// <summary>Set around CX's own <c>HandleTriggerTooltip</c> call: the text is caught here, not shown.</summary>
        public bool Catching;
        /// <summary>Every setter a slot swap calls resolved; off, the bar works and its buttons stay put.</summary>
        public bool SwapReady;
        /// <summary>Item cast-spell background icon layout and symbols resolved; off, item slots draw the item alone.</summary>
        public bool ItemBgReady;
        public string Caught = "";
        /// <summary>The count label's text as its lines spell it (<see cref="CountRaw"/>) and as the bar shows it.</summary>
        public readonly string[] Icon = new string[Buttons], CountRaw = new string[Buttons], Count = new string[Buttons];
        /// <summary>Per-button cached <c>iprp_spells.2da</c> lookup: table pointer, property subtype (-1 empty), resolved spell id.</summary>
        public readonly IntPtr[] SpellTable = new IntPtr[Buttons];
        public readonly int[] SpellSubType = new int[Buttons], SpellId = new int[Buttons];
        public QuickbarNativeState()
        {
            Array.Fill(Icon, ""); Array.Fill(CountRaw, ""); Array.Fill(Count, "");
            Array.Fill(SpellSubType, -1); Array.Fill(SpellId, -1);
        }
    }

    private static QuickbarNativeState _s = new();

    internal const int Buttons = EngineLayout.QuickbarButtonCount;
    /// <summary>Below tab-target's layer (50), which hides the GUI from a fire at the lock.</summary>
    private const int HitPriority = 10;
    /// <summary>The interactivity mask <c>CGuiMan::HandleMouseWheel</c> hit-tests with.</summary>
    private const int WheelMask = 8;
    /// <summary>The disabled bit of <see cref="EngineLayout.GuiObjectFlags"/>.</summary>
    private const uint FlagDisabled = 1;
    /// <summary><see cref="QuickSlot.Type"/> of an item button (<c>HandleLeftButton</c>'s case 1).</summary>
    internal const byte TypeItem = 1;
    /// <summary>Item property type id for Cast Spell (<c>ITEM_PROPERTY_CAST_SPELL</c>).</summary>
    private const ushort PropertyCastSpell = 15;
    /// <summary>Sentinel byte/low-byte for no assigned property index or no sub-radial spell index (<c>0xff</c>).</summary>
    private const int NoProperty = 255;
    private const byte NoSubRadial = 255;
    /// <summary><see cref="QuickSlot.Outline"/>: none, an equipped item, an active mode.</summary>
    internal const int OutlineNone = 0, OutlineEquip = 1, OutlineMode = 2;
    private static readonly IntPtr RulesSym = Native.Sym(SymbolMap.Rules);
    private static ReadOnlySpan<byte> AnimEquip => "qbEquip\0"u8;
    private static ReadOnlySpan<byte> AnimMode => "qbMode\0"u8;

    /// <summary>Outside alloy.hitcheck's tooltip probe (0): a bubble swallowed here never shows, so the probe has nothing to track.</summary>
    private const int ShowPriority = 10;

    /// <summary>Arm the three hooks; false (and a logged reason) leaves the stock bar the only one.</summary>
    public static bool Attach(ExtenderLog log, HookService hooks)
    {
        if (!SymbolMap.Require(log, "CX quickbar", SymbolMap.QuickbarClickButton,
                               SymbolMap.QuickButtonHandleLeftButton, SymbolMap.GuiObjectHitCheck, SymbolMap.GuiMan,
                               SymbolMap.GuiManShowTooltipText)) return false;
        if (!EngineLayout.Require(log, "CX quickbar", "CGuiQuickButton", "CGuiButton", "CGuiObject", "CGuiIcon", "CPanelQuickBar", "CGuiInGame", "CGuiDragSource", "CGuiMan")) return false;
        if (DragMove == IntPtr.Zero) log.Always("QuickbarService: no CGuiDragSource::HandleMouseMoveCaptured -- a drop on the CX bar's grip falls through and a dragged icon draws under the bar");
        _s.SwapReady = SymbolMap.Require(log, "CX quickbar slot drag", SymbolMap.QuickbarSendButton, SymbolMap.QuickbarSetEmpty, SymbolMap.QuickbarSetItem,
            SymbolMap.QuickbarSetSkill, SymbolMap.QuickbarSetFeat, SymbolMap.QuickbarSetDialog, SymbolMap.QuickbarSetAttack, SymbolMap.QuickbarSetEmote,
            SymbolMap.QuickbarSetModeToggle, SymbolMap.QuickbarSetQuickChat, SymbolMap.QuickbarSetCancelPoly, SymbolMap.QuickbarSetFamiliar,
            SymbolMap.QuickbarSetExamine, SymbolMap.QuickbarSetBarter, SymbolMap.QuickbarSetRollDie, SymbolMap.QuickbarSetAssociate,
            SymbolMap.QuickButtonSetSpell, SymbolMap.QuickButtonSetSla);
        _s.ItemBgReady = SymbolMap.Require(log, "CX quickbar item spell background",
                                           SymbolMap.Rules, SymbolMap.GetGameObject, SymbolMap.C2DAGetINTEntry,
                                           SymbolMap.ExoStringInit, SymbolMap.ExoStringDtor)
                      && EngineLayout.Require(log, "CX quickbar item spell background",
                                              "CNWRules", "CTwoDimArrays", "CNWCItem", "CNWItemProperty",
                                              "CNWSpellArray", "CNWSpell", "CGameObject");
        _s.Click = hooks.InstallQuickbarClickButton(&OnClick);
        _s.Hit = hooks.ChainGuiObjectHitCheck(&OnHit, HitPriority);
        _s.Show = hooks.ChainGuiManShowTooltipText(&OnShowTip, ShowPriority);
        if (_s.Click != null && _s.Hit != null && _s.Show != null) return true;
        log.Always("QuickbarService: the CX quickbar stands down -- a hook was refused (see the hook: lines above)");
        return false;
    }

    // ---- the hooks ----

    /// <summary>The game's own quickbar keys stand down while the CX bar shows: its bindings replace them.</summary>
    [UnmanagedCallersOnly]
    private static void OnClick(IntPtr panel, byte slot)
    {
        if (QuickbarService.CxActive) return;
        _s.Click(panel, slot);
    }

    /// <summary>A point over the CX bar is its nearest slot's engine button (nothing while CX drags one slot onto another, so the
    /// pressed button sees no release over itself and does not fire), whatever the engine found there (the CX bar draws
    /// over the stock GUI); the wheel (mask 8) is left alone so it still zooms. GUI coordinates are y-up.</summary>
    [UnmanagedCallersOnly]
    private static IntPtr OnHit(IntPtr self, int x, int y, int fresh, int mask)
    {
        IntPtr hit = (*_s.Hit)(self, x, y, fresh, mask);
        if (!QuickbarService.CxShowing || self == IntPtr.Zero || mask == WheelMask) return hit;
        if (QuickbarService.SlotDragging) return QuickbarService.OverBar(x, new CGuiMan(self).VpHeight - y) ? IntPtr.Zero : hit;
        int b = QuickbarService.SlotAt(x, new CGuiMan(self).VpHeight - y);
        IntPtr button = b < 0 ? IntPtr.Zero : Button(b);
        return button != IntPtr.Zero ? button : hit;
    }

    /// <summary>The engine's bubble for a quick button stands down while the CX bar shows (CX draws its own), and the text of
    /// CX's own trigger is caught instead of shown. <c>TriggerToolTip</c> stores the hit object at +0x68 before it calls.</summary>
    [UnmanagedCallersOnly]
    private static void OnShowTip(IntPtr self, IntPtr text, int instant)
    {
        if (_s.Catching) { _s.Caught = Native.ReadExo(text); return; }
        if (QuickbarService.CxShowing && self != IntPtr.Zero && Index(new CGuiMan(self).TooltipObject) >= 0) return;
        (*_s.Show)(self, text, instant);
    }

    /// <summary>Button <paramref name="b"/>'s tooltip as the engine words it (its own <c>HandleTriggerTooltip</c>), colour
    /// tokens dropped; "" when it has none. Allocates: call on a hover change, not per frame.</summary>
    public static string TipText(int b)
    {
        IntPtr p = Button(b);
        if (p == IntPtr.Zero) return "";
        _s.Caught = ""; _s.Catching = true;
        try { new CGuiQuickButton(p).HandleTriggerTooltip(); }
        finally { _s.Catching = false; }
        if (_s.Caught.Length == 0) return "";
        var sb = new System.Text.StringBuilder();
        foreach (var run in Chat.Core.ColorRunParser.Parse(_s.Caught)) sb.Append(run.Text);
        return sb.ToString().Trim();
    }

    // ---- reads ----

    private static readonly IntPtr DragMove = Native.Sym(SymbolMap.DragSourceMoveCaptured);

    /// <summary>The engine's live drag past its slop and the <c>CGuiIcon*</c> it drags (zero when it shows none): the mouse
    /// captor whose <c>HandleMouseMoveCaptured</c> slot is the drag source's, which no derived source overrides.</summary>
    public static bool EngineDrag(out IntPtr icon)
    {
        icon = IntPtr.Zero;
        IntPtr gm = Native.Sym(SymbolMap.GuiMan);
        if (gm == IntPtr.Zero || *(IntPtr*)gm == IntPtr.Zero || DragMove == IntPtr.Zero) return false;
        IntPtr src = new CGuiMan(*(IntPtr*)gm).MouseCapture;
        if (src == IntPtr.Zero || new CGuiDragSource(src).HandleMouseMoveCapturedFn != DragMove) return false;
        var drag = new CGuiDragSource(src);
        if (drag.Dragging == 0) return false;
        icon = drag.Icon;
        return true;
    }

    public static bool EngineDragging() => EngineDrag(out _);

    /// <summary>The live <c>CPanelQuickBar*</c>, or zero outside a module.</summary>
    public static IntPtr Panel()
    {
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return IntPtr.Zero;
        CClientExoAppInternal intern = new CClientExoApp(app).Internal;
        return intern.IsNull || intern.InGameGui.IsNull ? IntPtr.Zero : intern.InGameGui.Quickbar;
    }

    /// <summary>Engine button <paramref name="b"/> (set × 12 + column), or zero.</summary>
    public static IntPtr Button(int b) => Button(Panel(), b);

    /// <summary>Button <paramref name="b"/> of a panel the caller already walked to.</summary>
    public static IntPtr Button(IntPtr panel, int b)
        => panel == IntPtr.Zero || (uint)b >= Buttons ? IntPtr.Zero : new CPanelQuickBar(panel).Button(b);

    /// <summary>Slot index (0..35) of <paramref name="button"/> within <paramref name="panel"/>, or -1 when outside it.</summary>
    internal static int Index(IntPtr panel, IntPtr button)
    {
        if (panel == IntPtr.Zero || button == IntPtr.Zero) return -1;
        long off = (long)button - (long)panel - EngineLayout.QuickbarButtons;
        int stride = EngineLayout.QuickbarButtonStride;
        return off < 0 || off % stride != 0 || off / stride >= Buttons ? -1 : (int)(off / stride);
    }

    private static int Index(IntPtr button) => Index(Panel(), button);

    /// <summary>Pure occlusion and routing decision for dropping onto either the CX quickbar or the native quickbar:
    /// an engine modal, another CX window covering the point, or (for the native bar) a covering NUI window declines.</summary>
    internal static int ResolveDropSlot(
        bool modalUp, Window? over, bool cxShowing, int cxSlot, bool nuiCovers, int nativeSlot)
    {
        if (modalUp || (over != null && !QuickbarService.IsBar(over))) return -1;
        if (cxShowing) return cxSlot;
        return nuiCovers ? -1 : nativeSlot;
    }

    /// <summary>Quickbar slot (0..35) under screen point (<paramref name="sx"/>, <paramref name="sy"/>) on either
    /// the CX quickbar (when shown) or the native quickbar, or -1 when none or occluded by another window/modal.</summary>
    internal static int SlotAtScreen(int sx, int sy)
    {
        bool modalUp = Native.ModalPanelUp();
        Window? over = UiHost.HitTest(sx, sy);
        bool cxShowing = QuickbarService.CxShowing;
        if (modalUp || (over != null && !QuickbarService.IsBar(over))) return -1;
        int cxSlot = cxShowing ? QuickbarService.SlotAt(sx, sy) : -1;
        bool nuiCovers = !cxShowing && UiInputService.NuiCovers(sx, sy);
        int nativeSlot = !cxShowing && !nuiCovers ? NativeSlotAt(sx, sy) : -1;
        return ResolveDropSlot(modalUp, over, cxShowing, cxSlot, nuiCovers, nativeSlot);
    }

    private static int NativeSlotAt(int sx, int sy)
    {
        if (!EngineLayout.KeyOk || EngineFn.GuiObjectHitCheck == null) return -1;
        IntPtr gmp = Native.Sym(SymbolMap.GuiMan);
        IntPtr gm = gmp == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)gmp;
        IntPtr panel = Panel();
        if (gm == IntPtr.Zero || panel == IntPtr.Zero) return -1;
        var man = new CGuiMan(gm);
        IntPtr obj = man.GuiObjectHitCheck(sx, man.VpHeight - sy, 1, 1);
        return Index(panel, obj);
    }

    internal static bool HasItem(uint oid) => oid != 0 && oid != Inventory.InventoryModel.Invalid;

    /// <summary>Reset per-button cached <c>iprp_spells.2da</c> lookups when leaving a module.</summary>
    internal static void ClearSpellCache()
    {
        Array.Clear(_s.SpellTable);
        Array.Fill(_s.SpellSubType, -1);
        Array.Fill(_s.SpellId, -1);
    }

    /// <summary>Button <paramref name="b"/> of <paramref name="panel"/> as it stands. The game thread, inside the present; allocates
    /// only when the button's icon or count changed since the last read.</summary>
    public static QuickSlot Read(IntPtr panel, int b)
    {
        IntPtr p = Button(panel, b);
        if (p == IntPtr.Zero) return default;
        var qb = new CGuiQuickButton(p);
        IntPtr anim = new CGuiButton(p).NormalAnim;
        int outline = anim == IntPtr.Zero ? OutlineNone : NameIs(anim, AnimEquip) ? OutlineEquip : NameIs(anim, AnimMode) ? OutlineMode : OutlineNone;
        byte type = qb.Type;
        uint item = qb.ItemOid, item2 = qb.ItemOid2;
        int param = qb.Param;
        string icon = type == TypeItem ? ItemSpellIcon(item, item2, param, b) : DecodeIcon(qb.Icon, b);
        return new QuickSlot(type, item, item2, param, (new CGuiObject(p).Flags & FlagDisabled) != 0, outline, icon, Count(qb, b));
    }

    /// <summary>Button <paramref name="b"/>'s icon name, lower-case: the string last decoded while <paramref name="raw"/>
    /// still spells it, a new one only when the resref changed.</summary>
    internal static string DecodeIcon(ReadOnlySpan<byte> raw, int b)
    {
        int n = raw.IndexOf((byte)0);
        if (n >= 0) raw = raw[..n];
        if (raw.IsEmpty) return "";
        if (Ascii.EqualsIgnoreCase(raw, _s.Icon[b])) return _s.Icon[b];
        Span<char> name = stackalloc char[ResRef.Chars];
        Ascii.ToLower(raw, name, out int w);
        return _s.Icon[b] = new string(name[..w]);
    }

    /// <summary>Base item types for which vanilla <c>SetButtonItem</c> suppresses the spell background icon (bits in <c>0x80000004000021</c> from base 49, including spell scrolls at 75).</summary>
    internal static bool SuppressesSpellBackground(int baseItem) => baseItem is 49 or 54 or 75 or 104;

    /// <summary>Unpack an assigned cast-spell property subtype and optional sub-radial index from an item quickbutton's <c>param</c>.</summary>
    internal static bool TryReadCastSpellProp(CNWCItem item, int param, out ushort subType, out byte subRadial)
    {
        subType = 0; subRadial = NoSubRadial;
        if (item.IsNull || SuppressesSpellBackground(item.BaseItem)) return false;
        int propIndex = param & NoProperty;
        if (propIndex == NoProperty) return false;
        int count = item.ActivePropertyCount;
        CNWItemProperty props = item.ActiveProperties;
        if (props.IsNull || propIndex >= count) return false;
        CNWItemProperty prop = props[propIndex];
        if (prop.PropertyName != PropertyCastSpell) return false;
        subType = prop.SubType;
        subRadial = (byte)((uint)param >> 16);
        return true;
    }

    /// <summary>Per-button cached <c>iprp_spells.2da</c> subtype-&gt;spell id lookup; avoids per-frame native CExoString churn in steady state.</summary>
    internal static int CachedSpellId(int b, IntPtr table, ushort subType, delegate*<IntPtr, ushort, int> lookup)
    {
        if (_s.SpellTable[b] == table && _s.SpellSubType[b] == subType) return _s.SpellId[b];
        int id = lookup(table, subType);
        _s.SpellTable[b] = table; _s.SpellSubType[b] = subType;
        return _s.SpellId[b] = id;
    }

    private static int LookupItemPropSpellId(IntPtr table, ushort subType)
    {
        if (table == IntPtr.Zero || EngineFn.C2DAGetINTEntry == null || EngineFn.ExoStringInit == null || EngineFn.ExoStringDtor == null)
            return -1;
        ExoStringRec col = default;
        ReadOnlySpan<byte> name = "SpellIndex\0"u8;
        fixed (byte* p = name) EngineFn.ExoStringInit((IntPtr)(&col), p, uint.MaxValue);
        int spellId = -1;
        int found = EngineFn.C2DAGetINTEntry(table, subType, (IntPtr)(&col), &spellId);
        EngineFn.ExoStringDtor((IntPtr)(&col));
        return found != 0 ? spellId : -1;
    }

    /// <summary>Resolve a spell (and optional sub-radial variant) icon resref span, or empty when invalid.</summary>
    internal static ReadOnlySpan<byte> SpellIconResRef(CNWSpellArray spells, int spellId, byte subRadial)
    {
        CNWSpell spell = spells.SpellAt(spellId);
        if (spell.IsNull) return default;
        if (subRadial != NoSubRadial && spell.SubRadialSpellCount != 0)
        {
            ReadOnlySpan<uint> subs = spell.SubRadialList;
            if (subRadial >= subs.Length) return default;
            spell = spells.SpellAt((int)subs[subRadial]);
            if (spell.IsNull) return default;
        }
        return spell.IconResRef;
    }

    private static string ItemSpellIcon(uint itemOid, uint itemOid2, int param, int b)
    {
        if (!_s.ItemBgReady || !HasItem(itemOid) || HasItem(itemOid2) || (param & NoProperty) == NoProperty) return "";
        IntPtr app = PlayerIdentity.App(), rulesPtr = RulesSym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)RulesSym;
        if (app == IntPtr.Zero || rulesPtr == IntPtr.Zero) return "";
        IntPtr go = EngineFn.GetGameObject(app, itemOid);
        if (go == IntPtr.Zero || new CGameObject(go).Type != GameObjItem) return "";
        IntPtr itemPtr = new CGameObject(go).AsNWCItem();
        if (itemPtr == IntPtr.Zero || !TryReadCastSpellProp(new CNWCItem(itemPtr), param, out ushort subType, out byte subRadial)) return "";
        var rules = new CNWRules(rulesPtr);
        CNWSpellArray spells = rules.SpellArray;
        IntPtr arrays = rules.TwoDimArrays;
        IntPtr table = arrays == IntPtr.Zero ? IntPtr.Zero : new CTwoDimArrays(arrays).ItemPropCastSpell;
        if (spells.IsNull || table == IntPtr.Zero) return "";
        int spellId = CachedSpellId(b, table, subType, &LookupItemPropSpellId);
        return DecodeIcon(SpellIconResRef(spells, spellId, subRadial), b);
    }

    /// <summary>The most lines and bytes a line of a count label is read to: a count is a number or a mark, a command label a few words.</summary>
    private const int CountLines = 4, CountLineBytes = 256;

    /// <summary>Button <paramref name="b"/>'s count as its label shows it, "" with no label (an empty count frees it): the string
    /// last decoded while the label's lines still spell it, a new one only when they changed.</summary>
    private static string Count(CGuiQuickButton qb, int b)
    {
        CAurString label = qb.CountLabel;
        if (label.IsNull) return "";
        string last = _s.CountRaw[b];
        int lines = Math.Min(label.GetTextLineCount(), CountLines), at = 0;
        bool same = true;
        for (int k = 0; same && k < lines; k++)
        {
            byte* p = (byte*)label.GetTextLine(k);
            for (int j = 0; same && p != null && j < CountLineBytes && p[j] != 0; j++) same = at < last.Length && last[at++] == p[j];
        }
        if (same && at == last.Length) return _s.Count[b];
        var sb = new StringBuilder();
        for (int k = 0; k < lines; k++)
        {
            byte* p = (byte*)label.GetTextLine(k);
            for (int j = 0; p != null && j < CountLineBytes && p[j] != 0; j++) sb.Append((char)p[j]);
        }
        _s.CountRaw[b] = sb.ToString();
        return _s.Count[b] = Native.EngineText(_s.CountRaw[b]);
    }

    private static bool NameIs(IntPtr s, ReadOnlySpan<byte> z)
    {
        var name = new ReadOnlySpan<byte>((void*)s, z.Length);
        for (int i = 0; i < z.Length; i++) if (name[i] != z[i]) return false;
        return true;
    }

    /// <summary>Pure gate for <see cref="Press"/> matching <c>CClientExoAppInternal::HandleInputEvent</c>:
    /// requires a live button, the Options panel shut, and either no player creature or a commandable one
    /// (<c>AiFlags != 0</c>). <see cref="Native.ModalPanelUp"/> is intentionally omitted so hotkeys like
    /// Examine work while <c>CGuiExaminePanel</c> is open; typing modals are already filtered by
    /// <c>keyboard_mode_active</c> before <c>FireChords</c>.</summary>
    internal static bool CanPress(IntPtr button, bool optionsOpen, bool hasCreature, bool aiActive)
        => button != IntPtr.Zero && !optionsOpen && (!hasCreature || aiActive);

    /// <summary>Press button <paramref name="b"/> as its key would: the stock key's own gates first -- no player creature,
    /// or one the player commands (<c>HandleInputEvent</c>'s test), and the Options panel shut.
    /// <see cref="Native.ModalPanelUp"/> is intentionally omitted here to match <c>CClientExoAppInternal::HandleInputEvent</c>
    /// (so hotkeys like Examine work while <c>CGuiExaminePanel</c> is open, while typing modals are already filtered by
    /// <c>keyboard_mode_active</c> before <c>FireChords</c>).</summary>
    public static void Press(int b)
    {
        IntPtr button = Button(b);
        bool optionsOpen = GameGate.OptionsOpen;
        if (button == IntPtr.Zero || optionsOpen) return;
        IntPtr app = PlayerIdentity.App();
        uint me = app == IntPtr.Zero ? Inventory.InventoryModel.Invalid : new CClientExoApp(app).Internal.PlayerCreatureId;
        IntPtr cre = me == Inventory.InventoryModel.Invalid ? IntPtr.Zero : EngineFn.GetGameObject(app, me);
        bool aiActive = cre == IntPtr.Zero || new CNWCCreature(cre).AiFlags != 0;
        if (!CanPress(button, optionsOpen, cre != IntPtr.Zero, aiActive)) return;
        EngineFn.QuickButtonHandleLeftButton(button);
    }

    // ---- slot swap ----

    /// <summary>A button's content in the setters' own terms: <c>SendButtonUpdateToServer</c>'s reads.</summary>
    private readonly record struct Content(byte Type, uint Item, uint Item2, int Param, long Spell, uint Target);

    private static Content Take(IntPtr p)
    {
        var q = new CGuiQuickButton(p);
        return new Content(q.Type, q.ItemOid, q.ItemOid2, q.Param, q.Spell, q.Target);
    }

    /// <summary>The types a swap re-sets through their own setter: empty, item, spell, skill, feat, dialog, attack, emote,
    /// mode, roll, familiar, associate, examine, barter, quick chat, cancel polymorph, spell-like ability. ponytail: the
    /// command line (two owned strings) and the DM buttons stay put; copy their strings first to move them.</summary>
    public static bool Movable(byte type) => type is 0 or 1 or 2 or 3 or 4 or 6 or 7 or 8 or 0xa or 0x25 or 0x26 or 0x27 or 0x28 or 0x29 or 0x2a or 0x2b or 0x2c;

    public static bool SwapReady => _s.SwapReady;

    /// <summary>The type engine button <paramref name="b"/> holds (0 empty).</summary>
    public static byte TypeOf(int b) { IntPtr p = Button(b); return p == IntPtr.Zero ? (byte)0 : new CGuiQuickButton(p).Type; }

    /// <summary>Swap engine buttons <paramref name="a"/> and <paramref name="b"/> the way the server's own set does: both set
    /// with the send gate shut, then one update each. False (nothing changed) when either holds a type <see cref="Movable"/> refuses.</summary>
    public static bool Swap(int a, int b, ExtenderLog? log)
    {
        IntPtr panel = Panel();
        IntPtr pa = Button(panel, a), pb = Button(panel, b);
        if (pa == IntPtr.Zero || pb == IntPtr.Zero || a == b) return false;
        Content ca = Take(pa), cb = Take(pb);
        if (!Movable(ca.Type) || !Movable(cb.Type)) return false;
        var qp = new CPanelQuickBar(panel);
        int gate = qp.SendGate;
        qp.SendGate = 0;
        try { Put(panel, a, pa, cb); Put(panel, b, pb, ca); }
        finally { qp.SendGate = gate; }
        EngineFn.QuickbarSendButton(panel, pa);
        EngineFn.QuickbarSendButton(panel, pb);
        if (new CGuiQuickButton(pa).Type != cb.Type || new CGuiQuickButton(pb).Type != ca.Type)
            log?.Always($"QuickbarService: swapping buttons {a} and {b} left types {new CGuiQuickButton(pa).Type}/{new CGuiQuickButton(pb).Type}, wanted {cb.Type}/{ca.Type} -- the engine refused a setter");
        return true;
    }

    private static void Put(IntPtr panel, int slot, IntPtr p, Content c)
    {
        byte s = (byte)slot;
        EngineFn.QuickbarSetEmpty(panel, s);   // SetButtonItem pairs into a slot already holding one item instead of replacing it
        switch (c.Type)
        {
            case 1: EngineFn.QuickbarSetItem(panel, s, c.Item, c.Param, c.Item2); break;
            case 2: EngineFn.QuickButtonSetSpell(p, c.Spell); break;
            case 3: EngineFn.QuickbarSetSkill(panel, s, c.Param); break;
            case 4: EngineFn.QuickbarSetFeat(panel, s, c.Param); break;
            case 6: EngineFn.QuickbarSetDialog(panel, s); break;
            case 7: EngineFn.QuickbarSetAttack(panel, s); break;
            case 8: EngineFn.QuickbarSetEmote(panel, s, c.Param); break;
            case 0xa: EngineFn.QuickbarSetModeToggle(panel, s, c.Param); break;
            case 0x25: EngineFn.QuickbarSetRollDie(panel, s, c.Param); break;
            case 0x26: EngineFn.QuickbarSetFamiliar(panel, s); break;
            case 0x27: EngineFn.QuickbarSetAssociate(panel, s, c.Param >> 16, (ushort)c.Param, c.Target); break;
            case 0x28: EngineFn.QuickbarSetExamine(panel, s); break;
            case 0x29: EngineFn.QuickbarSetBarter(panel, s); break;
            case 0x2a: EngineFn.QuickbarSetQuickChat(panel, s, c.Param); break;
            case 0x2b: EngineFn.QuickbarSetCancelPoly(panel, s, c.Param); break;
            case 0x2c: EngineFn.QuickButtonSetSla(p, c.Spell); break;
        }
    }

    /// <summary>Snapshot all 36 quickbar slots that <see cref="Movable"/> supports into <paramref name="dst"/>.
    /// Returns the number of entries written.</summary>
    internal static int ReadSnapshot(Span<CxQbSlotEntry> dst)
    {
        IntPtr panel = Panel();
        if (panel == IntPtr.Zero) return 0;
        int n = 0;
        for (int i = 0; i < Buttons && n < dst.Length; i++)
        {
            IntPtr p = Button(panel, i);
            if (p == IntPtr.Zero) continue;
            Content c = Take(p);
            if (c.Type == 0 || !Movable(c.Type)) continue;
            dst[n++] = new CxQbSlotEntry
            {
                Slot = (byte)i,
                Type = c.Type,
                Item = c.Item,
                Item2 = c.Item2,
                Param = c.Param,
                Target = c.Target,
                Spell = c.Spell,
            };
        }
        return n;
    }

    /// <summary>Apply a saved quickbar snapshot atomically using <c>SendGate</c>, clearing slots omitted from the
    /// snapshot (except non-movable macro/DM slots) and syncing only changed buttons to the server.</summary>
    internal static int ApplySnapshot(ReadOnlySpan<CxQbSlotEntry> entries)
    {
        if (!_s.SwapReady) return 0;
        IntPtr panel = Panel();
        if (panel == IntPtr.Zero) return 0;

        Span<Content> target = stackalloc Content[Buttons];
        for (int i = 0; i < entries.Length; i++)
        {
            ref readonly CxQbSlotEntry e = ref entries[i];
            if (e.Slot < Buttons && Movable(e.Type))
                target[e.Slot] = new Content(e.Type, e.Item, e.Item2, e.Param, e.Spell, e.Target);
        }

        Span<bool> changed = stackalloc bool[Buttons];
        int count = 0;
        var qp = new CPanelQuickBar(panel);
        int gate = qp.SendGate;
        qp.SendGate = 0;
        try
        {
            for (int i = 0; i < Buttons; i++)
            {
                IntPtr p = Button(panel, i);
                if (p == IntPtr.Zero) continue;
                Content cur = Take(p);
                if (!Movable(cur.Type)) continue;
                if (cur == target[i]) continue;
                Put(panel, i, p, target[i]);
                changed[i] = true;
                count++;
            }
        }
        finally { qp.SendGate = gate; }

        for (int i = 0; i < Buttons; i++)
        {
            if (!changed[i]) continue;
            IntPtr p = Button(panel, i);
            if (p != IntPtr.Zero) EngineFn.QuickbarSendButton(panel, p);
        }
        return count;
    }

    /// <summary>Assign a packed spell (or SLA) directly to quickbar <paramref name="slot"/> and sync to the server.
    /// Suppresses <c>SendGate</c> around the setter so its internal <c>ClearSlot</c> does not send a separate empty update.</summary>
    internal static bool AssignSpell(int slot, long packedSpellId, bool isSla = false)
    {
        if (!EngineLayout.KeyOk || (uint)slot >= Buttons) return false;
        if (EngineFn.QuickbarSendButton == null) return false;
        if (isSla ? EngineFn.QuickButtonSetSla == null : EngineFn.QuickButtonSetSpell == null) return false;
        IntPtr panel = Panel();
        IntPtr p = Button(panel, slot);
        if (panel == IntPtr.Zero || p == IntPtr.Zero) return false;
        var qp = new CPanelQuickBar(panel);
        int gate = qp.SendGate;
        qp.SendGate = 0;
        try
        {
            if (isSla) EngineFn.QuickButtonSetSla(p, packedSpellId);
            else EngineFn.QuickButtonSetSpell(p, packedSpellId);
        }
        finally { qp.SendGate = gate; }
        EngineFn.QuickbarSendButton(panel, p);
        return true;
    }

    /// <summary>The item's inventory size in cells (1x1 when it or its base item is gone).</summary>
    public static void ItemCells(uint oid, out int w, out int h)
    {
        w = h = 1;
        IntPtr app = PlayerIdentity.App(), rules = Native.Sym(SymbolMap.Rules);
        IntPtr go = app == IntPtr.Zero ? IntPtr.Zero : EngineFn.GetGameObject(app, oid);
        if (go == IntPtr.Zero || rules == IntPtr.Zero || *(IntPtr*)rules == IntPtr.Zero || new CGameObject(go).Type != GameObjItem) return;
        IntPtr item = new CGameObject(go).AsNWCItem();
        IntPtr bases = new CNWRules(*(IntPtr*)rules).BaseItems;
        var bi = new CNWBaseItem(item == IntPtr.Zero || bases == IntPtr.Zero ? IntPtr.Zero : EngineFn.GetBaseItem(bases, new CNWCItem(item).BaseItem));
        if (bi.IsNull) return;
        w = Math.Max(1, (int)bi.InvSlotWidth); h = Math.Max(1, (int)bi.InvSlotHeight);
    }

    /// <summary>CGameObject type byte of an item (<c>GetItemByGameObjectID</c>'s test).</summary>
    private const byte GameObjItem = 6;
}
