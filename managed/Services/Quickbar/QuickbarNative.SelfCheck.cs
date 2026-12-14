using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Quickbar;

internal static unsafe partial class QuickbarNative
{
    /// <summary>A CX slot shows what its engine button holds now: the icon and the count are read off the button, never a copy
    /// a hook kept from an earlier character. Regression tests, not approved examples. Oracle: the resrefs and counts typed
    /// here, written into a zeroed stand-in panel through the button's own fields and a stand-in count label.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        if (!EngineLayout.KeyOk) { check.Skip("no measured client build, so no button layout to lay a stand-in out by"); return; }
        QuickbarNativeState keep = _s;
        _s = new QuickbarNativeState();
        var mem = default(NativeBuffer<byte>);
        try
        {
            check.Expect(mem.Take(EngineLayout.QuickbarButtons + Buttons * EngineLayout.QuickbarButtonStride), "the stand-in panel allocates");
            Icons(check, (IntPtr)mem.Pointer);
            Counts(check, (IntPtr)mem.Pointer);
            PairedItems(check, (IntPtr)mem.Pointer);
            ItemSpellBackground(check, (IntPtr)mem.Pointer);
            SpellMetamagic(check, (IntPtr)mem.Pointer);
            CommandLineMacros(check, (IntPtr)mem.Pointer);
            PressGate(check);
            DropSlotResolution(check, (IntPtr)mem.Pointer, mem.Span);
        }
        finally { mem.Free(); _s = keep; }
        log.Info(check.Ok ? "QuickbarNative.SelfCheck: passed" : "QuickbarNative.SelfCheck: FAILED");
    }

    /// <summary>Oracle: the resrefs typed here, upper-case as the engine's setters write them, and their lower-case readings.</summary>
    private static void Icons(Checker check, IntPtr panel)
    {
        const int b = 4;
        var qb = new CGuiQuickButton(Button(panel, b));
        qb.Type = 2;
        Put(qb, "IS_MAGMISL");
        check.Expect(Read(panel, b).Icon == "is_magmisl", $"a spell button that no hook saw shows its spell's icon ({Read(panel, b).Icon})");
        check.Expect(ReferenceEquals(Read(panel, b).Icon, Read(panel, b).Icon), "an unchanged button reads the same string each frame, not a new one");

        Put(qb, "IS_DARKNES");
        check.Expect(Read(panel, b).Icon == "is_darknes", $"another spell whose name is just as long shows its own icon ({Read(panel, b).Icon})");

        qb.Type = 7;
        Put(qb, "IR_ATTACK");
        check.Expect(Read(panel, b).Icon == "ir_attack", $"the same button set to Attack shows Attack's icon ({Read(panel, b).Icon})");

        qb.Type = 0x12;
        Put(qb, "");
        check.Expect(Read(panel, b).Icon == "", $"a button cleared for a command line shows no icon from what it held ({Read(panel, b).Icon})");

        qb.Type = 4;
        Put(qb, "IFE_X2_SIXTEENCH");
        check.Expect(Read(panel, b).Icon == "ife_x2_sixteench", $"a resref of the full 16 characters reads whole ({Read(panel, b).Icon})");
    }

    /// <summary>A stand-in count label: its vtable, then the lines the two text slots answer with.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct FakeLabel
    {
        public IntPtr Vtbl;
        public int Lines;
        public IntPtr Line0, Line1;
    }

    [UnmanagedCallersOnly]
    private static int FakeLineCount(IntPtr label) => ((FakeLabel*)label)->Lines;

    [UnmanagedCallersOnly]
    private static IntPtr FakeLine(IntPtr label, int i) => i == 0 ? ((FakeLabel*)label)->Line0 : i == 1 ? ((FakeLabel*)label)->Line1 : IntPtr.Zero;

    /// <summary>Oracle: the counts typed here, as the label's lines and as the bar should show them.</summary>
    private static void Counts(Checker check, IntPtr panel)
    {
        const int b = 30;
        var qb = new CGuiQuickButton(Button(panel, b));
        qb.Type = 2;
        var label = default(NativeBuffer<FakeLabel>);
        var vt = default(NativeBuffer<IntPtr>);
        var line0 = default(NativeBuffer<byte>);
        var line1 = default(NativeBuffer<byte>);
        try
        {
            int slots = Math.Max(EngineLayout.AurStringGetTextLineCountSlot, EngineLayout.AurStringGetTextLineSlot) / IntPtr.Size + 1;
            check.Expect(label.Take(1) && vt.Take(slots) && line0.Take(LineBytes) && line1.Take(LineBytes), "the stand-in label allocates");
            var table = new FakeVtable((IntPtr)vt.Pointer);
            table.Set(EngineLayout.AurStringGetTextLineCountSlot, (IntPtr)(delegate* unmanaged<IntPtr, int>)&FakeLineCount);
            table.Set(EngineLayout.AurStringGetTextLineSlot, (IntPtr)(delegate* unmanaged<IntPtr, int, IntPtr>)&FakeLine);
            ref FakeLabel l = ref label[0];
            l.Vtbl = (IntPtr)vt.Pointer; l.Line0 = (IntPtr)line0.Pointer; l.Line1 = (IntPtr)line1.Pointer;

            qb.CountLabel = default;
            check.Expect(Read(panel, b).Count == "", $"a button with no count label shows no count ({Read(panel, b).Count})");

            qb.CountLabel = new CAurString((IntPtr)label.Pointer);
            Line(line0.Span, "5"); l.Lines = 1;
            check.Expect(Read(panel, b).Count == "5", $"a button's label reading 5 shows 5 ({Read(panel, b).Count})");
            check.Expect(ReferenceEquals(Read(panel, b).Count, Read(panel, b).Count), "an unchanged label reads the same string each frame, not a new one");
            Line(line0.Span, "4");
            check.Expect(Read(panel, b).Count == "4", $"the label set to 4 shows 4, not the 5 it showed ({Read(panel, b).Count})");
            Line(line0.Span, "Use "); Line(line1.Span, "Item"); l.Lines = 2;
            check.Expect(Read(panel, b).Count == "Use Item", $"a label wrapped over two lines reads as one ({Read(panel, b).Count})");
            l.Lines = 0;
            check.Expect(Read(panel, b).Count == "", $"a label with no lines shows no count ({Read(panel, b).Count})");
        }
        finally { qb.CountLabel = default; label.Free(); vt.Free(); line0.Free(); line1.Free(); }
    }

    /// <summary>A stand-in label line's room, NUL included.</summary>
    private const int LineBytes = 32;

    private static void Line(Span<byte> line, string text)
    {
        line.Clear();
        System.Text.Encoding.ASCII.GetBytes(text, line);
    }

    /// <summary>Oracle: paired item OIDs read into <see cref="QuickSlot"/>, invalidating tooltip signatures and splitting dual weapons.</summary>
    private static void PairedItems(Checker check, IntPtr panel)
    {
        const int b = 5;
        var qb = new CGuiQuickButton(Button(panel, b));
        qb.Type = TypeItem;
        qb.ItemOid = 0x101u;
        qb.ItemOid2 = Inventory.InventoryModel.Invalid;
        QuickSlot single = Read(panel, b);
        qb.ItemOid2 = 0x202u;
        QuickSlot paired = Read(panel, b);
        check.Expect(paired.Item == 0x101u && paired.Item2 == 0x202u,
                     $"paired item slot reads both primary and secondary item OIDs ({paired.Item:x}/{paired.Item2:x})");
        check.Expect(QuickbarService.TipSignature(single) != QuickbarService.TipSignature(paired),
                     "adding a secondary item to an item slot invalidates the cached tooltip signature");

        QuickbarService.DualSlotBands(10f, 50f, 40f, true, false, out float a0, out float a1, out float b0, out float b1);
        check.Expect(a0 == 10f && a1 == 50f && b0 == 20f && b1 == 40f,
                     $"square weapon+shield fits the offhand to the centred 2:1 band over the mainhand ({a0}..{a1}, {b0}..{b1})");
        QuickbarService.DualSlotBands(10f, 50f, 80f, true, false, out a0, out a1, out b0, out b1);
        check.Expect(a0 == 10f && a1 == 50f && b0 == 10f && b1 == 50f,
                     $"2:1 wide weapon+shield uses full slot height for the offhand ({a0}..{a1}, {b0}..{b1})");
        QuickbarService.DualSlotBands(10f, 50f, 40f, false, false, out a0, out a1, out b0, out b1);
        check.Expect(a0 == 10f && a1 == 50f && b0 == 20f && b1 == 40f,
                     $"unrotated mainhand+offhand keeps the offhand in the centred 2:1 band ({a0}..{a1}, {b0}..{b1})");
        QuickbarService.DualSlotBands(10f, 50f, 40f, false, true, out a0, out a1, out b0, out b1);
        check.Expect(a0 == 10f && a1 == 50f && b0 == 10f && b1 == 50f,
                     $"unrotated mainhand with rotated offhand keeps both centred ({a0}..{a1}, {b0}..{b1})");
        QuickbarService.DualSlotBands(10f, 50f, 40f, true, true, out a0, out a1, out b0, out b1);
        check.Expect(a0 == 10f && a1 == 36f && b0 == 24f && b1 == 50f,
                     $"dual-wielded rotated weapons split into upper and lower bands ({a0}..{a1}, {b0}..{b1})");
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FakeSpellTable { public int Calls, Result; }

    private static int FakeLookup(IntPtr table, ushort subType)
    {
        var t = (FakeSpellTable*)table;
        t->Calls++;
        return t->Result + subType;
    }

    private static void ItemSpellBackground(Checker check, IntPtr panel)
    {
        ReadOnlySpan<int> suppressed = [49, 54, 75, 104];
        foreach (int b in suppressed)
            check.Expect(SuppressesSpellBackground(b), $"base item {b} suppresses spell background");
        ReadOnlySpan<int> allowed = [-1, 0, 48, 50, 52, 53, 55, 74, 76, 103, 105];
        foreach (int b in allowed)
            check.Expect(!SuppressesSpellBackground(b), $"base item {b} allows spell background");

        var itemBuf = default(NativeBuffer<byte>);
        var propsBuf = default(NativeBuffer<byte>);
        var arrBuf = default(NativeBuffer<byte>);
        var spellsBuf = default(NativeBuffer<byte>);
        var subsBuf = default(NativeBuffer<uint>);
        var tableABuf = default(NativeBuffer<FakeSpellTable>);
        var tableBBuf = default(NativeBuffer<FakeSpellTable>);
        try
        {
            int itemSize = Math.Max(EngineLayout.ItemBaseItem + sizeof(int),
                                    Math.Max(EngineLayout.ItemActivePropertyCount + sizeof(int),
                                             EngineLayout.ItemActiveProperties + IntPtr.Size));
            int propStride = Math.Max(EngineLayout.ItemPropertyStride,
                                      Math.Max(EngineLayout.ItemPropertyType, EngineLayout.ItemPropertySubType) + sizeof(ushort));
            int arrSize = Math.Max(EngineLayout.SpellArrayCount + sizeof(int),
                                   EngineLayout.SpellArraySpells + IntPtr.Size);
            int spellStride = Math.Max(EngineLayout.SpellStride,
                                       Math.Max(EngineLayout.SpellIconResRef + 16,
                                                Math.Max(EngineLayout.SpellSubRadialSpellCount + 1,
                                                         EngineLayout.SpellSubRadialSpells + IntPtr.Size)));
            check.Expect(itemBuf.Take(itemSize) && propsBuf.Take(3 * propStride) && arrBuf.Take(arrSize)
                         && spellsBuf.Take(4 * spellStride) && subsBuf.Take(2) && tableABuf.Take(1) && tableBBuf.Take(1),
                         "stand-in item, spell array and lookup tables allocate");

            var props = new CNWItemProperty((IntPtr)propsBuf.Pointer);
            props[0].PropertyName = 15; props[0].SubType = 100;
            props[1].PropertyName = 15; props[1].SubType = 200;
            props[2].PropertyName = 0x37; props[2].SubType = 300;

            var item = new CNWCItem((IntPtr)itemBuf.Pointer);
            item.BaseItem = 52;
            item.ActivePropertyCount = 3;
            item.ActiveProperties = props;

            subsBuf.Span[0] = 2u;
            subsBuf.Span[1] = 3u;

            var spells = new CNWSpell((IntPtr)spellsBuf.Pointer);
            Put(spells[0].IconResRef, "IS_FIREBALL");
            Put(spells[1].IconResRef, "IS_PROTALN");
            spells[1].SubRadialSpellCount = 2;
            spells[1].SubRadialSpells = (IntPtr)subsBuf.Pointer;
            Put(spells[2].IconResRef, "IS_PROGOOD");
            Put(spells[3].IconResRef, "IS_PROEVIL");

            var spellArr = new CNWSpellArray((IntPtr)arrBuf.Pointer);
            spellArr.Count = 4;
            spellArr.Spells = spells;

            check.Expect(TryReadCastSpellProp(item, 0x00ff0000, out ushort st0, out byte sr0) && st0 == 100 && sr0 == 255,
                         "cast-spell property 0 unpacks subtype 100 and no sub-radial");
            string fireball = DecodeIcon(SpellIconResRef(spellArr, 0, sr0), 0);
            check.Expect(fireball == "is_fireball", $"fireball icon decodes to lower-case: '{fireball}'");
            check.Expect(ReferenceEquals(fireball, DecodeIcon(SpellIconResRef(spellArr, 0, sr0), 0)),
                         "repeating the same spell icon reuses the cached string");

            check.Expect(!TryReadCastSpellProp(item, 0x00ff00ff, out _, out _), "equip-only param has no cast property");
            check.Expect(!TryReadCastSpellProp(item, 0x00ff0002, out _, out _), "non-cast property does not match");
            check.Expect(!TryReadCastSpellProp(item, 0x00ff0005, out _, out _), "out-of-range property index is ignored");

            check.Expect(TryReadCastSpellProp(item, (0 << 16) | 1, out ushort st1, out byte srGood) && st1 == 200 && srGood == 0,
                         "sub-radial 0 unpacks index 0");
            check.Expect(DecodeIcon(SpellIconResRef(spellArr, 1, srGood), 1) == "is_progood", "sub-radial 0 resolves first child spell icon");
            check.Expect(TryReadCastSpellProp(item, (1 << 16) | 1, out _, out byte srEvil) && srEvil == 1,
                         "sub-radial 1 unpacks index 1");
            check.Expect(DecodeIcon(SpellIconResRef(spellArr, 1, srEvil), 1) == "is_proevil", "sub-radial 1 resolves second child spell icon");
            check.Expect(TryReadCastSpellProp(item, (0xff << 16) | 1, out _, out byte srNone) && srNone == 255,
                         "0xff sub-radial uses parent spell icon");
            check.Expect(DecodeIcon(SpellIconResRef(spellArr, 1, srNone), 1) == "is_protaln", "parent spell resolves own icon");
            check.Expect(SpellIconResRef(spellArr, 1, 5).IsEmpty, "out-of-range sub-radial yields empty resref");
            check.Expect(SpellIconResRef(spellArr, -1, 255).IsEmpty && SpellIconResRef(spellArr, 4, 255).IsEmpty,
                         "out-of-range spell id yields empty resref");

            foreach (int b in suppressed)
            {
                item.BaseItem = b;
                check.Expect(!TryReadCastSpellProp(item, 0x00ff0000, out _, out _), $"base item {b} rejects cast-spell background");
            }

            tableABuf.Span[0] = new FakeSpellTable { Calls = 0, Result = 1000 };
            tableBBuf.Span[0] = new FakeSpellTable { Calls = 0, Result = 2000 };
            IntPtr tA = (IntPtr)tableABuf.Pointer;
            IntPtr tB = (IntPtr)tableBBuf.Pointer;
            check.Expect(CachedSpellId(2, tA, 10, &FakeLookup) == 1010 && tableABuf.Span[0].Calls == 1,
                         "first lookup calls 2DA helper once");
            check.Expect(CachedSpellId(2, tA, 10, &FakeLookup) == 1010 && tableABuf.Span[0].Calls == 1,
                         "repeated lookup with same table and subtype hits cache");
            check.Expect(CachedSpellId(2, tA, 20, &FakeLookup) == 1020 && tableABuf.Span[0].Calls == 2,
                         "subtype change misses cache");
            check.Expect(CachedSpellId(2, tB, 20, &FakeLookup) == 2020 && tableBBuf.Span[0].Calls == 1,
                         "table change misses cache");
            ClearSpellCache();
            check.Expect(CachedSpellId(2, tB, 20, &FakeLookup) == 2020 && tableBBuf.Span[0].Calls == 2,
                         "ClearSpellCache forces fresh lookup");

            var qb = new CGuiQuickButton(Button(panel, 0));
            qb.Type = TypeItem; qb.ItemOid = 0x1001; qb.ItemOid2 = Inventory.InventoryModel.Invalid;
            qb.Param = 0x00ff00ff;
            var sEquip = QuickbarService.TipSignature(Read(panel, 0));
            qb.Param = 0x00ff0000;
            var sProp0 = QuickbarService.TipSignature(Read(panel, 0));
            qb.Param = 0x00010000;
            var sSub1 = QuickbarService.TipSignature(Read(panel, 0));
            check.Expect(sEquip != sProp0 && sProp0 != sSub1 && sEquip != sSub1,
                         "TipSignature changes when item quickbar param changes");
        }
        finally
        {
            itemBuf.Free(); propsBuf.Free(); arrBuf.Free(); spellsBuf.Free(); subsBuf.Free(); tableABuf.Free(); tableBBuf.Free();
        }
    }

    /// <summary>Oracle: spell quickbar slots read packed <see cref="QuickSlot.Spell"/>, map single metamagic bits
    /// to stock corner letters (E/X/M/Q/S/T), and invalidate <see cref="QuickbarService.TipSignature"/> when metamagic changes.</summary>
    private static void SpellMetamagic(Checker check, IntPtr panel)
    {
        const int b = 6;
        var qb = new CGuiQuickButton(Button(panel, b));
        qb.Type = TypeSpell;
        qb.Spell = RustHost.SpellPackId(107, classIdx: 0, domainLevel: 0, meta: 0, spontaneous: false);
        QuickSlot norm = Read(panel, b);
        check.Expect(norm.Spell == qb.Spell && QuickbarService.SpellMetaBadge(norm) == "",
            $"normal spell slot has empty metamagic badge (badge='{QuickbarService.SpellMetaBadge(norm)}')");

        byte[] metas = { 1, 2, 4, 8, 16, 32 };
        string[] badges = { "E", "X", "M", "Q", "S", "T" };
        for (int i = 0; i < metas.Length; i++)
        {
            qb.Spell = RustHost.SpellPackId(107, classIdx: 0, domainLevel: 0, meta: metas[i], spontaneous: false);
            QuickSlot slot = Read(panel, b);
            check.Expect(QuickbarService.SpellMetaBadge(slot) == badges[i]
                      && QuickbarService.TipSignature(slot) != QuickbarService.TipSignature(norm),
                $"spell quickbar metamagic 0x{metas[i]:x2} shows badge '{badges[i]}' and invalidates TipSignature");
        }

        qb.Spell = RustHost.SpellPackId(107, classIdx: 0, domainLevel: 0, meta: 0x03, spontaneous: false);
        check.Expect(QuickbarService.SpellMetaBadge(Read(panel, b)) == "",
            "combined metamagic bits produce no quickbar badge");

        qb.Type = TypeItem;
        QuickSlot itemSlot = Read(panel, b);
        check.Expect(itemSlot.Spell == 0 && QuickbarService.SpellMetaBadge(itemSlot) == "",
            "non-spell quickbar slot ignores Spell field and shows no metamagic badge");
    }

    /// <summary>Oracle: command-line text macros (0x12) are movable by drag, excluded from fixed-size snapshots, and
    /// invalidate <see cref="QuickbarService.TipSignature"/> whenever either their label or command bytes change.</summary>
    private static void CommandLineMacros(Checker check, IntPtr panel)
    {
        check.Expect(Movable(TypeCommandLine), "command-line text macros (0x12) are movable");
        check.Expect(!Snapshotable(TypeCommandLine), "command-line text macros are excluded from fixed-size snapshots");
        check.Expect(!Movable(0x13) && !Snapshotable(0x13), "DM buttons stay non-movable and non-snapshotable");

        const int macroSlot = 7, featSlot = 8;
        var qb = new CGuiQuickButton(Button(panel, macroSlot));
        var qbFeat = new CGuiQuickButton(Button(panel, featSlot));
        var lblA = default(NativeBuffer<byte>);
        var lblB = default(NativeBuffer<byte>);
        var cmdA = default(NativeBuffer<byte>);
        var cmdB = default(NativeBuffer<byte>);
        try
        {
            check.Expect(lblA.Take(16) && lblB.Take(16) && cmdA.Take(32) && cmdB.Take(32), "command-line buffers allocate");
            Line(lblA.Span, "Sit");
            Line(lblB.Span, "Bow");
            Line(cmdA.Span, "/e sits");
            Line(cmdB.Span, "/e bows");

            qb.Type = TypeCommandLine;
            qb.CommandLabel = new ExoStringRec { Buf = (byte*)lblA.Pointer, Len = 3 };
            qb.Command = new ExoStringRec { Buf = (byte*)cmdA.Pointer, Len = 7 };
            QuickSlot first = Read(panel, macroSlot);
            check.Expect(first.CommandSig != 0, "command-line slot computes non-zero command signature");

            qb.Command = new ExoStringRec { Buf = (byte*)cmdB.Pointer, Len = 7 };
            QuickSlot editedCmd = Read(panel, macroSlot);
            check.Expect(QuickbarService.TipSignature(first) != QuickbarService.TipSignature(editedCmd),
                "editing a text macro's command invalidates TipSignature even with the same label");

            qb.CommandLabel = new ExoStringRec { Buf = (byte*)lblB.Pointer, Len = 3 };
            QuickSlot editedLbl = Read(panel, macroSlot);
            check.Expect(QuickbarService.TipSignature(editedCmd) != QuickbarService.TipSignature(editedLbl),
                "editing a text macro's label invalidates TipSignature");

            qbFeat.Type = 4;
            qbFeat.Param = 99;
            Span<CxQbSlotEntry> snap = stackalloc CxQbSlotEntry[Buttons];
            int count = ReadSnapshot(panel, snap);
            bool sawMacro = false, sawFeat = false;
            for (int i = 0; i < count; i++)
            {
                if (snap[i].Slot == macroSlot) sawMacro = true;
                if (snap[i].Slot == featSlot && snap[i].Type == 4 && snap[i].Param == 99) sawFeat = true;
            }
            check.Expect(!sawMacro && sawFeat, "ReadSnapshot skips command-line macros while keeping feat slots");
        }
        finally
        {
            qb.Type = 0;
            qb.CommandLabel = default;
            qb.Command = default;
            qbFeat.Type = 0;
            qbFeat.Param = 0;
            lblA.Free(); lblB.Free(); cmdA.Free(); cmdB.Free();
        }
    }

    /// <summary>Oracle: <see cref="CanPress"/> matches <c>HandleInputEvent</c>'s quickbar hotkey gate (live button, Options shut,
    /// commandable or absent player creature; no modal-panel gate).</summary>
    private static void PressGate(Checker check)
    {
        IntPtr live = (IntPtr)1;
        check.Expect(CanPress(live, optionsOpen: false, hasCreature: true, aiActive: true), "live button with commandable creature and Options shut presses");
        check.Expect(CanPress(live, optionsOpen: false, hasCreature: false, aiActive: false), "live button with no player creature presses");
        check.Expect(!CanPress(IntPtr.Zero, optionsOpen: false, hasCreature: true, aiActive: true), "null button does not press");
        check.Expect(!CanPress(live, optionsOpen: true, hasCreature: true, aiActive: true), "Options open blocks quickbar hotkey press");
        check.Expect(!CanPress(live, optionsOpen: false, hasCreature: true, aiActive: false), "uncommandable player creature (AiFlags == 0) blocks press");
    }

    /// <summary>Oracle: button pointers at slot 0, 12, 24, 35 map back to those indices while out-of-range/misaligned
    /// pointers return -1; <see cref="ResolveDropSlot"/> routes native vs CX bar drops and honours modal/window/NUI occlusion.</summary>
    private static void DropSlotResolution(Checker check, IntPtr panel, Span<byte> panelMem)
    {
        foreach (int slot in new[] { 0, 11, 12, 24, 35 })
            check.Expect(Index(panel, Button(panel, slot)) == slot, $"Index(panel, Button({slot})) == {slot}");
        check.Expect(Index(panel, IntPtr.Zero) == -1 && Index(IntPtr.Zero, Button(panel, 0)) == -1, "null panel or button maps to -1");
        check.Expect(Index(panel, panel) == -1, "panel base before buttons maps to -1");
        fixed (byte* mis = panelMem.Slice(EngineLayout.QuickbarButtons + 1, 1))
            check.Expect(Index(panel, (IntPtr)mis) == -1, "misaligned pointer inside button maps to -1");
        var qp = new CPanelQuickBar(panel);
        check.Expect(Index(panel, qp.Button(-1)) == -1, "pointer before slot 0 maps to -1");
        check.Expect(Index(panel, qp.Button(Buttons)) == -1, "pointer past slot 35 maps to -1");

        var otherWin = new Window(0, 0, 10, 10) { Focusable = false };
        try
        {
            check.Expect(ResolveDropSlot(false, null, cxShowing: false, cxSlot: -1, nuiCovers: false, nativeSlot: 14) == 14,
                "native quickbar drop resolves Shift+3 slot when unobstructed");
            check.Expect(ResolveDropSlot(false, null, cxShowing: false, cxSlot: -1, nuiCovers: true, nativeSlot: 14) == -1,
                "native quickbar drop is blocked when a NUI window covers the point");
            check.Expect(ResolveDropSlot(false, otherWin, cxShowing: false, cxSlot: -1, nuiCovers: false, nativeSlot: 14) == -1,
                "native quickbar drop is blocked when another CX window covers the point");
            check.Expect(ResolveDropSlot(true, null, cxShowing: false, cxSlot: -1, nuiCovers: false, nativeSlot: 14) == -1,
                "native quickbar drop is blocked while a modal panel is up");
            check.Expect(ResolveDropSlot(false, null, cxShowing: true, cxSlot: 7, nuiCovers: false, nativeSlot: 14) == 7,
                "CX quickbar drop uses cxSlot when the CX bar is showing");
            check.Expect(ResolveDropSlot(false, otherWin, cxShowing: true, cxSlot: 7, nuiCovers: false, nativeSlot: 14) == -1,
                "CX quickbar drop is blocked when another CX window covers the point");
        }
        finally
        {
            UiHost.Unregister(otherWin);
        }
    }

    private static void Put(Span<byte> field, string resref)
    {
        field.Clear();
        System.Text.Encoding.ASCII.GetBytes(resref, field);
    }

    private static void Put(CGuiQuickButton qb, string resref) => Put(qb.Icon, resref);
}
