using System;
using System.Collections.Generic;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>Off-device self-checks verifying the Rust FFI spellbook bridge, packed spell IDs,
/// contextual target relevance, memorization diff planning, radial geometry/keybinds, and codecs.</summary>
internal static class SpellbookSelfCheck
{
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "Spellbook.SelfCheck");

        // 1. Packed 64-bit spell ID roundtrip (including bit 38 for classIdx >= 4)
        long packed = RustHost.SpellPackId(spellId: 58, classIdx: 5, domainLevel: 3, meta: MetaMagicDef.Maximize, spontaneous: true);
        RustHost.SpellUnpackId(packed, out ushort sid, out byte ci, out byte dl, out byte meta, out bool sp);
        check.Expect(sid == 58 && ci == 5 && dl == 3 && meta == MetaMagicDef.Maximize && sp,
            "SpellPackId/UnpackId roundtrips bit-38 class index, domain level, metamagic, and spontaneous flag");

        // 2. Metamagic level cost
        byte cost = RustHost.SpellMetaCost((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), 2, 1, 3, 4, 1, 1);
        check.Expect(cost == 3, "SpellMetaCost sums Empower (2) + Extend (1) = 3");

        // 3. Contextual target relevance (oracle: hostile spells never recommended on friend; buffs never on hostile)
        RustHost.SpellClassifyTarget(SpellTargetKind.Hostile, 2, hostileSetting: false, out byte relBuffOnHostile, out byte dispBuffOnHostile);
        check.Expect(relBuffOnHostile == SpellRelevance.Incompatible && dispBuffOnHostile != SpellDispatch.OnTarget,
            "non-hostile creature buff is Incompatible on HostileCreature and never auto-targets hostile");

        RustHost.SpellClassifyTarget(SpellTargetKind.Hostile, 6, hostileSetting: true, out byte relAoEOnHostile, out byte dispAoEOnHostile);
        check.Expect(relAoEOnHostile == SpellRelevance.Recommended && dispAoEOnHostile == SpellDispatch.OnTarget,
            "hostile AoE spell is Recommended and casts on HostileCreature");

        RustHost.SpellClassifyTarget(SpellTargetKind.Friend, 2, hostileSetting: true, out byte relHostileOnFriend, out _);
        check.Expect(relHostileOnFriend == SpellRelevance.Incompatible,
            "hostile spell is Incompatible on FriendlyCreature");

        // 4. Memorization diff planner preserves readied matches and produces minimal ops
        ReadOnlySpan<CxMemSlot> cur = stackalloc CxMemSlot[]
        {
            new() { SpellId = 58, Meta = 0, IsDomain = 0, Readied = 1 }, // keep!
            new() { SpellId = 102, Meta = 0, IsDomain = 0, Readied = 0 }, // replace with 107
            new() { SpellId = uint.MaxValue, Meta = 0, IsDomain = 0, Readied = 0 }, // fill with 58 (meta=1)
        };
        ReadOnlySpan<CxDesiredSpell> des = stackalloc CxDesiredSpell[]
        {
            new() { SpellId = 58, Meta = 0, IsDomain = 0 },
            new() { SpellId = 107, Meta = 0, IsDomain = 0 },
            new() { SpellId = 58, Meta = 1, IsDomain = 0 },
        };
        Span<CxMemOp> ops = stackalloc CxMemOp[16];
        int nOps = RustHost.SpellPlanLevelDiff(cur, des, ops);
        check.Expect(nOps == 3 && ops[0].Kind == 0 && ops[0].SlotIdx == 1,
            "SpellPlanLevelDiff keeps readied slot 0, unmemorizes slot 1, and memorizes slots 1 and 2");

        // 5. Radial page cycling & keybind mapping
        check.Expect(RustHost.SpellRadialCyclePage(0, 8, -1) == 7 && RustHost.SpellRadialCyclePage(7, 8, 1) == 0,
            "SpellRadialCyclePage wraps cleanly in [0, 8)");
        check.Expect(RustHost.SpellRadialKeyToWedge('1', 8) == 0 && RustHost.SpellRadialKeyToWedge('8', 8) == 7
                  && RustHost.SpellRadialKeyToWedge(1073741913, 8) == 0 && RustHost.SpellRadialKeyToWedge('x', 8) == -1,
            "SpellRadialKeyToWedge maps 1-8 and KP_1-KP_8 to wedges 0..7");

        // 6. Quickcast visibility & ASCII case-insensitive search
        check.Expect(RustHost.SpellQuickcastVisible(3, true, true, false, SpellRelevance.Recommended, 1) == QcVis.Hidden,
            "excluded spell is hidden when showExcluded=false");
        check.Expect(RustHost.SpellQuickcastVisible(3, true, false, false, SpellRelevance.Incompatible, 2) == QcVis.Hidden,
            "incompatible spell is hidden in Hide contextual mode");
        check.Expect(RustHost.SpellAsciiContainsCi("Magic Missile"u8, "miss"u8)
                  && !RustHost.SpellAsciiContainsCi("Fireball"u8, "ice"u8),
            "SpellAsciiContainsCi matches case-insensitively");

        // 7. Loadout & radial serialization roundtrips
        ReadOnlySpan<CxLoadoutEntry> loadIn = stackalloc CxLoadoutEntry[]
        {
            new() { Level = 1, SpellId = 107, Meta = 0, IsDomain = 0 },
            new() { Level = 3, SpellId = 58, Meta = 1, IsDomain = 1 },
        };
        Span<byte> wire = stackalloc byte[256];
        int wLen = RustHost.SpellEncodeLoadout(loadIn, wire);
        Span<CxLoadoutEntry> loadOut = stackalloc CxLoadoutEntry[8];
        int dLen = RustHost.SpellDecodeLoadout(wire[..wLen], loadOut);
        check.Expect(dLen == 2 && loadOut[0].SpellId == 107 && loadOut[1].SpellId == 58 && loadOut[1].Meta == 1 && loadOut[1].IsDomain == 1,
            "SpellEncodeLoadout/DecodeLoadout roundtrips cleanly");

        ReadOnlySpan<CxRadialSlotEntry> radIn = stackalloc CxRadialSlotEntry[]
        {
            new() { Page = 2, Wedge = 5, SpellId = 58, ClassIdx = 0, DomainLevel = 0, Meta = 1, IsSla = 0 },
        };
        int rLen = RustHost.SpellEncodeRadial(radIn, wire);
        Span<CxRadialSlotEntry> radOut = stackalloc CxRadialSlotEntry[8];
        int rdLen = RustHost.SpellDecodeRadial(wire[..rLen], radOut);
        check.Expect(rdLen == 1 && radOut[0].Page == 2 && radOut[0].Wedge == 5 && radOut[0].SpellId == 58 && radOut[0].Meta == 1,
            "SpellEncodeRadial/DecodeRadial roundtrips cleanly");

        // 8. KeyNames chord parsing/formatting & KnobPanel Shift+Click / Shift+Right-Click / bare-Shift capture
        KeyNames.ParseChord("Shift+Mouse1", out int c1, out int m1);
        KeyNames.ParseChord("Shift+Mouse3", out int c3, out int m3);
        KeyNames.ParseChord("Ctrl+Shift+R", out int cr, out int mr);
        check.Expect(c1 == -1 && m1 == SdlKeymod.Shift && KeyNames.FormatChord(-1, SdlKeymod.Shift) == "Shift+Mouse1",
            "KeyNames roundtrips Shift+Mouse1");
        check.Expect(c3 == -3 && m3 == SdlKeymod.Shift && KeyNames.FormatChord(-3, SdlKeymod.Shift) == "Shift+Mouse3",
            "KeyNames roundtrips Shift+Mouse3");
        check.Expect(cr == 'r' && mr == (SdlKeymod.Ctrl | SdlKeymod.Shift) && KeyNames.ModsMatch(SdlKeymod.Shift, SdlKeymod.Shift)
                  && !KeyNames.ModsMatch(SdlKeymod.Shift | SdlKeymod.Ctrl, SdlKeymod.Shift),
            "KeyNames parses multi-modifier chords and matches exact modifier masks");

        const uint LeftCtrl = 0x400000E0;  // not-an-offset: SDLK_LCTRL
        const uint LeftShift = 0x400000E1; // not-an-offset: SDLK_LSHIFT
        var body = new GlyphAtlas { LineHeight = 20, Ascent = 16, SpaceAdvance = 6f };
        var small = new GlyphAtlas { LineHeight = 16, Ascent = 13, SpaceAdvance = 5f };
        for (int cp = 0x20; cp < 0x7f; cp++) { body.SetTestGlyph(cp, 10f); small.SetTestGlyph(cp, 8f); }
        var tg = new KnobGroup("cx-spellchord-check", "Interface", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var tk = tg.KeyBind("rad", "Radial", help: "Open radial.", chords: true);
        var panel = new KnobPanel { Category = 0 };
        panel.OpenAt(1280f, 720f, 18f, body, small);
        panel._subs = new[] { new KnobPanel.SubMenu(tg) };
        panel.Sub = 0;
        panel.LayoutRows();
        KnobPanel.Row? krow = null;
        foreach (KnobPanel.Row r in panel.Rows)
            if (r.Kind == KnobPanel.RowKind.Knob && ReferenceEquals(r.K, tk)) { krow = r; break; }
        check.Expect(krow != null, "chord KeyBind row exists in KnobPanel");
        if (krow != null)
        {
            void StartWait()
            {
                panel.BoxRect(krow, panel.List.ToScreen(krow.Top), out float x0, out float x1, out float y0, out float y1);
                panel.MouseDown((x0 + x1) * 0.5f, (y0 + y1) * 0.5f);
                panel.MouseUp();
            }

            // Shift held waits (shows "Shift+...") then Left-Click captures "Shift+Mouse1"
            StartWait();
            panel.Key(LeftShift);
            check.Expect(panel.WaitingAny && tk.V == "" && panel.KeyBoxText(krow) == "Shift+...",
                $"holding Shift on a chord key row waits with 'Shift+...' instead of binding immediately (got '{panel.KeyBoxText(krow)}', val '{tk.V}')");
            bool tookLmb = panel.KeyButton(-1, 0);
            check.Expect(tookLmb && !panel.WaitingAny && tk.V == "Shift+Mouse1",
                $"Shift+Left-Click binds 'Shift+Mouse1' (took={tookLmb}, val='{tk.V}')");

            // Shift held + Right-Click captures "Shift+Mouse3"
            StartWait();
            panel.Key(LeftShift);
            bool tookRmb = panel.KeyButton(-3, 0);
            check.Expect(tookRmb && !panel.WaitingAny && tk.V == "Shift+Mouse3",
                $"Shift+Right-Click binds 'Shift+Mouse3' (took={tookRmb}, val='{tk.V}')");

            // Bare Left-Click without modifier is NOT bound
            StartWait();
            bool bareLmb = panel.KeyButton(-1, 0);
            check.Expect(!bareLmb && panel.WaitingAny, "bare Left-Click without modifier is rejected by chord key row");

            // Tapping and releasing bare Shift still binds "Left Shift"
            panel.Key(LeftShift);
            panel.PollHeldModifier(0);
            check.Expect(!panel.WaitingAny && tk.V == "Left Shift",
                $"releasing bare Shift binds 'Left Shift' (val='{tk.V}')");

            // Ctrl + R binds "Ctrl+R"
            StartWait();
            panel.Key(LeftCtrl);
            panel.Key('r');
            check.Expect(!panel.WaitingAny && tk.V == "Ctrl+R",
                $"Ctrl+R binds 'Ctrl+R' (val='{tk.V}')");
        }
        panel.Close();

        // 9. Per-(server, character) IdentityKey never collides across servers or long hostnames
        string idSrvA = SpellbookStore.IdentityKey("play.very-long-persistent-world-hostname.example:5121" + PlayerIdentity.Sep + "Elminster");
        string idSrvB = SpellbookStore.IdentityKey("play.very-long-persistent-world-hostname.example:5121" + PlayerIdentity.Sep + "Drizzt");
        string idOtherSrv = SpellbookStore.IdentityKey("other.server.example:5121" + PlayerIdentity.Sep + "Elminster");
        check.Expect(idSrvA != idSrvB && idSrvA != idOtherSrv && idSrvA.Contains("elminster") && idSrvB.Contains("drizzt"),
            $"SpellbookStore.IdentityKey preserves both server and character without truncation collisions ('{idSrvA}' vs '{idSrvB}' vs '{idOtherSrv}')");

        // 10. Cross-character profile cloning handles missing module spells, unknown spells, ClassIdx remapping & page names
        string srcChar = "selfcheck_srv_a" + PlayerIdentity.Sep + "SourceMage";
        string dstChar = "selfcheck_srv_b" + PlayerIdentity.Sep + "TargetMage";
        string srcId = SpellbookStore.IdentityKey(srcChar);
        var savedProf = SpellbookKnobs.RadialProfiles.Pairs;
        var savedPages = SpellbookKnobs.RadialPages.Pairs;
        try
        {
            ReadOnlySpan<CxRadialSlotEntry> srcSlots = stackalloc CxRadialSlotEntry[]
            {
                new() { Page = 0, Wedge = 0, SpellId = 58, ClassIdx = 2, DomainLevel = 0, Meta = MetaMagicDef.Empower }, // known by target (remap class 2->0, strip unowned Empower)
                new() { Page = 0, Wedge = 1, SpellId = 9999, ClassIdx = 2, DomainLevel = 0, Meta = 0 },                  // missing in target module's spells.2da
                new() { Page = 0, Wedge = 2, SpellId = 107, ClassIdx = 2, DomainLevel = 0, Meta = 0 },                   // defined in module, not known by target
            };
            string[] srcNames = { "Blaster", "Control", "Buffs", "Healing", "Utility", "Summons", "Defense", "Custom" };
            SpellbookStore.SaveRadialProfile(srcChar, "boss", srcSlots, srcNames);

            var snap = new SpellbookSnapshot { CharacterKey = dstChar, OwnedMetaMask = 0 };
            var cv = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
            cv.ClearLevels();
            cv.Known[3].Add(new KnownSpellItem(58, false, 3));
            snap.Classes.Add(cv);

            var rad = new SpellRadialWindow
            {
                LookupSpell = id => id switch
                {
                    58 => new SpellInfo { SpellId = 58, Name = "Fireball", Defined = true },
                    107 => new SpellInfo { SpellId = 107, Name = "Magic Missile", Defined = true },
                    _ => new SpellInfo { SpellId = id, Name = $"Spell #{id}", Defined = false },
                },
            };
            rad.CloneProfileFrom(dstChar, srcId, "boss", "SourceMage", snap,
                out int copied, out int skippedMissing, out int skippedUnknown);
            string[] dstNames = rad.GetPageNames(dstChar);
            Span<CxRadialSlotEntry> loaded = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
            string[] reloadedNames = new string[SpellbookStore.MaxRadialPages];
            int loadedCount = SpellbookStore.LoadRadialProfile(dstChar, rad.ActiveProfile, loaded, reloadedNames);
            check.Expect(copied == 1 && skippedMissing == 1 && skippedUnknown == 1
                      && loadedCount == 1 && loaded[0].SpellId == 58 && loaded[0].ClassIdx == 0 && loaded[0].Meta == 0
                      && dstNames[0] == "Blaster" && reloadedNames[0] == "Blaster",
                $"CloneProfileFrom remaps known spells, skips missing/unknown hak spells, and preserves page names (copied={copied}, missing={skippedMissing}, unknown={skippedUnknown})");
        }
        finally
        {
            SpellbookKnobs.RadialProfiles.Replace(savedProf);
            SpellbookKnobs.RadialPages.Replace(savedPages);
        }

        // 11. Shared CX.Ui.TextInput: Ctrl+A/C/X/V, Shift+Arrow, Ctrl+Shift+Arrow, Home/End, Delete, click-caret, zero-alloc Draw
        {
            var realCopy = TextInput.CopyText;
            var realPaste = TextInput.PasteText;
            string clip = "";
            TextInput.CopyText = s => { clip = s; return true; };
            TextInput.PasteText = () => clip;
            try
            {
                const uint KeyLeft = 0x40000050;  // not-an-offset: SDLK_LEFT
                const uint KeyRight = 0x4000004F; // not-an-offset: SDLK_RIGHT
                const uint KeyHome = 0x4000004A;  // not-an-offset: SDLK_HOME
                const uint KeyDel = 0x7F;         // not-an-offset: SDLK_DELETE

                var ti = new TextInput { MaxLength = 48 };
                ti.Insert("magic missile");
                ti.Key('a', SdlKeymod.Ctrl, out _);
                check.Expect(ti.HasSelection && ti.Anchor == 0 && ti.Caret == 13, "TextInput Ctrl+A selects all");
                ti.Key('c', SdlKeymod.Ctrl, out _);
                check.Expect(clip == "magic missile", $"TextInput Ctrl+C copies selection ('{clip}')");
                ti.Key(KeyHome, 0, out _);
                ti.Key(KeyRight, SdlKeymod.Ctrl | SdlKeymod.Shift, out _);
                check.Expect(ti.Anchor == 0 && ti.Caret == 5, $"TextInput Ctrl+Shift+Right selects first word (0..{ti.Caret})");
                ti.Key('x', SdlKeymod.Ctrl, out bool cutChanged);
                check.Expect(cutChanged && clip == "magic" && ti.Text == " missile", $"TextInput Ctrl+X cuts word ('{ti.Text}', clip='{clip}')");
                ti.Key(KeyDel, 0, out _);
                ti.Key(KeyLeft, SdlKeymod.Shift, out _);
                ti.Key('v', SdlKeymod.Ctrl, out _);
                ti.Insert(" ");
                check.Expect(ti.Text == "magic missile", $"TextInput Ctrl+V + insert restores text ('{ti.Text}')");

                // Click-to-place-caret (each glyph in body is 10px wide -> offset 30px = index 3)
                ti.MouseDown(body, 100f, 300f, 130f);
                ti.MouseUp();
                check.Expect(ti.Caret == 3 && !ti.HasSelection, $"TextInput click places caret at index 3 (got {ti.Caret})");

                // Zero-alloc Draw with active selection
                ti.Key('a', SdlKeymod.Ctrl, out _);
                var vb = new VertexBatch(body.SolidU, body.SolidV);
                ti.Draw(vb, body, 100f, 300f, 10f, 34f, 26f, 1f, focused: true);
                long b0 = GC.GetAllocatedBytesForCurrentThread();
                for (int i = 0; i < 64; i++) { vb.Clear(); ti.Draw(vb, body, 100f, 300f, 10f, 34f, 26f, 1f, focused: true); }
                long alloc = GC.GetAllocatedBytesForCurrentThread() - b0;
                check.Expect(alloc == 0, $"TextInput.Draw allocates 0 bytes over 64 draws ({alloc} bytes)");
            }
            finally
            {
                TextInput.CopyText = realCopy;
                TextInput.PasteText = realPaste;
            }
        }

        // 12. Data-driven spontaneous metamagic UsesLeftFor uses live ruleset MetaCosts (not hardcoded +2)
        {
            var snap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
            snap.MetaCosts[1] = 1; // custom server ruleset: Empower costs +1 instead of +2
            var sc = new CasterClassView { MultiClassIdx = 0, ClassId = 42, ClassName = "CustomCaster", MemorizesSpells = false };
            sc.ClearLevels();
            sc.Known[3].Add(new KnownSpellItem(58, false, 3));
            sc.MinAbilityMet[4] = true;
            sc.SpellsPerDayLeft[4] = 5;
            snap.Classes.Add(sc);
            check.Expect(snap.UsesLeftFor(58, 0, 0, MetaMagicDef.Empower) == 5,
                $"UsesLeftFor computes spontaneous metamagic casts from live ruleset MetaCosts (got {snap.UsesLeftFor(58, 0, 0, MetaMagicDef.Empower)})");
        }

        // 13. SpellbookService.SyncKeyboard never drops vanilla keyboard mode while idle, and keeps the gate up across internal handoffs
        {
            Action<bool>? savedGate = UiHost.KeyboardGate;
            var bookWin = new Window(0, 0, 10, 10) { Focusable = false };
            var qcWin = new Window(0, 0, 10, 10) { Focusable = false };
            var radialWin = new Window(0, 0, 10, 10) { Focusable = false };
            var ctxWin = new Window(0, 0, 10, 10) { Focusable = false };
            int gateOn = 0, gateOff = 0;
            UiHost.KeyboardGate = on => { if (on) gateOn++; else gateOff++; };
            try
            {
                // Idle sync (e.g. every key/click while typing in vanilla chatbox): zero gate calls.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, false, qcWin);
                check.Expect(gateOn == 0 && gateOff == 0,
                    $"idle SyncKeyboard never touches the engine keyboard gate (on={gateOn}, off={gateOff})");

                // Book search claims keyboard once; repeated syncs do not re-fire; handoff to CtxMenu and back never drops the gate.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, true, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, true, qcWin);
                check.Expect(gateOn == 1 && gateOff == 0 && bookWin.WantsKeyboard,
                    $"book search acquires keyboard once (on={gateOn}, off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, true, radialWin, false, bookWin, true, qcWin);
                check.Expect(gateOff == 0 && ctxWin.WantsKeyboard && !bookWin.WantsKeyboard,
                    $"handoff from book to context menu keeps engine keyboard gate up (off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, true, qcWin);
                check.Expect(gateOff == 0 && bookWin.WantsKeyboard && !ctxWin.WantsKeyboard,
                    $"handoff from context menu back to book keeps engine keyboard gate up (off={gateOff})");

                // Releasing the last owner drops the gate once; further idle syncs stay silent.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, bookWin, false, qcWin);
                check.Expect(gateOff == 1 && !bookWin.WantsKeyboard && !ctxWin.WantsKeyboard && !radialWin.WantsKeyboard && !qcWin.WantsKeyboard,
                    $"closing the last Spellbook keyboard owner drops the gate once (off={gateOff})");
            }
            finally
            {
                UiHost.KeyboardGate = null;
                UiHost.Unregister(ctxWin);
                UiHost.Unregister(radialWin);
                UiHost.Unregister(qcWin);
                UiHost.Unregister(bookWin);
                UiHost.KeyboardGate = savedGate;
            }
        }

        // 14. SpellbookWindow drag-and-drop: passes motion outside the window (so native quickbar hovers cleanly without flicker),
        // packs base domain level for metamagic domain spells, and does not unmemorize when OnDropQuickbar accepts the drop
        {
            var snap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
            var cv = new CasterClassView { MultiClassIdx = 1, ClassId = 2, ClassName = "Cleric", MemorizesSpells = true };
            cv.ClearLevels();
            cv.MinAbilityMet[3] = true;
            // Level 1 domain spell (Cure Light Wounds, spellId 32) prepared with Empower (+2 -> level 3 slot)
            cv.Memorized[3].Add(new MemSlotItem(SlotIdx: 0, SpellId: 32, Meta: MetaMagicDef.Empower, IsDomain: true, Readied: true));
            snap.Classes.Add(cv);

            var book = new SpellbookWindow
            {
                Open = true,
                LookupSpell = id => id == 32
                    ? new SpellInfo { SpellId = 32, Name = "Cure Light Wounds", Icon = "is_curelight", AllowedMeta = MetaMagicDef.Empower, Defined = true }
                    : null,
            };
            book.Layout(1280, 720, 1f);
            var bg = new VertexBatch(body.SolidU, body.SolidV);
            var fg = new VertexBatch(small.SolidU, small.SolidV);
            var icons = new System.Collections.Generic.List<SpellIconQuad>();
            var excl = new System.Collections.Generic.HashSet<uint>();

            // Draw once at level 0 to populate level pills, then switch to level 3 via level strip click, or directly draw & pick lv 3
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            // Click level 3 pill (4th of 10 pills across W - 16px, located below title(26)+gap(4)+class(24)+gap(4)+search(22)+gap(4) = +84px)
            float lvPillY = book.Y + 84f + 15f;
            float lvCellW = (book.W - 16f - 4f * 9f) / 10f;
            float lv3X = book.X + 8f + 3f * (lvCellW + 4f) + lvCellW * 0.5f;
            book.MouseButton(true, 1, lv3X, lvPillY);
            book.MouseButton(false, 1, lv3X, lvPillY);
            check.Expect(book.SelectedLevel == 3, $"clicked level 3 pill (got level {book.SelectedLevel})");

            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);

            // Memorized column is the right half; first row sits below body header (22px) + 2px pad
            float memRowX = book.X + book.W * 0.75f;
            float memRowY = book.Y + 26f + 4f + 24f + 4f + 22f + 4f + 30f + 4f + 22f + 6f + 22f + 14f;

            long droppedPacked = 0;
            float droppedX = -1f, droppedY = -1f;
            int unmemCount = 0;
            bool acceptDrop = true;
            book.OnDropQuickbar = (x, y, packed) => { droppedX = x; droppedY = y; droppedPacked = packed; return acceptDrop; };
            book.OnUnmemorize = (_, _, _) => unmemCount++;

            // Press memorized slot, drag inside window (consumed), then drag outside over native quickbar (passes through to engine)
            book.MouseButton(true, 1, memRowX, memRowY);
            bool insideMove = book.MouseMove(memRowX + 12f, memRowY + 12f);
            float qbX = 640f, qbY = 700f; // below SpellbookWindow (native quickbar region)
            bool outsideMove = book.MouseMove(qbX, qbY);
            bool hasIcon = book.DragIcon(out SpellIconQuad dragQuad);
            book.MouseButton(false, 1, qbX, qbY);

            RustHost.SpellUnpackId(droppedPacked, out ushort dSid, out byte dCi, out byte dDom, out byte dMeta, out _);
            check.Expect(insideMove && !outsideMove,
                $"active spell drag consumes motion inside Spellbook ({insideMove}) and passes through outside ({outsideMove})");
            check.Expect(hasIcon && dragQuad.ResRef == "is_curelight" && MathF.Abs(dragQuad.X + dragQuad.W * 0.5f - qbX) < 1f,
                $"dragged spell icon tracks pointer outside Spellbook (has={hasIcon}, icon='{dragQuad.ResRef}')");
            check.Expect(droppedX == qbX && droppedY == qbY && dSid == 32 && dCi == 1 && dDom == 1 && dMeta == MetaMagicDef.Empower,
                $"drop onto quickbar packs spellId=32, class=1, base domainLevel=1 (not 3), meta=Empower (got sid={dSid}, ci={dCi}, dom={dDom}, meta={dMeta})");
            check.Expect(unmemCount == 0, $"accepted quickbar drop does not unmemorize the slot (unmem={unmemCount})");

            // Dropping outside the window onto non-quickbar space still unmemorizes a memorized slot
            acceptDrop = false;
            book.MouseButton(true, 1, memRowX, memRowY);
            book.MouseMove(qbX, qbY);
            book.MouseButton(false, 1, qbX, qbY);
            check.Expect(unmemCount == 1, $"non-quickbar drop outside Spellbook still unmemorizes (unmem={unmemCount})");
        }

        // 15. Data-driven CNWSpell sub-radial & masterSpell view reads filter self-cycles and out-of-range sentinels
        unsafe
        {
            var spellsBuf = new NativeBuffer<byte>();
            var subsBuf = new NativeBuffer<uint>();
            try
            {
                int stride = Math.Max(EngineLayout.SpellStride,
                    Math.Max(EngineLayout.SpellMasterSpell + sizeof(uint),
                        Math.Max(EngineLayout.SpellSubRadialSpellCount + 1,
                            EngineLayout.SpellSubRadialSpells + IntPtr.Size)));
                check.Expect(spellsBuf.Take(3 * stride) && subsBuf.Take(4), "stand-in CNWSpell buffers allocate");
                subsBuf.Span[0] = 1u;           // valid sub-spell
                subsBuf.Span[1] = 0u;           // self-cycle -> filtered
                subsBuf.Span[2] = uint.MaxValue;// sentinel -> filtered
                subsBuf.Span[3] = 2u;           // valid sub-spell
                var spells = new CNWSpell((IntPtr)spellsBuf.Pointer);
                spells[0].MasterSpell = 0u;
                spells[0].SubRadialSpellCount = 4;
                spells[0].SubRadialSpells = (IntPtr)subsBuf.Pointer;
                spells[1].MasterSpell = 0u;
                spells[2].MasterSpell = 0u;
                uint[] filtered = SpellbookNative.ReadValidSubSpells(spells[0], 0u, 3u);
                check.Expect(filtered.Length == 2 && filtered[0] == 1u && filtered[1] == 2u && spells[1].MasterSpell == 0u,
                    $"ReadValidSubSpells reads CNWSpell.SubRadialList and filters invalid IDs (got len={filtered.Length})");
            }
            finally
            {
                spellsBuf.Free();
                subsBuf.Free();
            }
        }

        // 16. Sub-spell uses fallback, contextual relevance, Quickcast sub-menu trigger, Spell Radial sub-ring & cloning
        {
            var subDarkness = new SpellInfo { SpellId = 359, MasterSpellId = 358, Name = "Shadow Conjuration: Darkness", TargetType = 4, Hostile = true, Defined = true };
            var subInvis = new SpellInfo { SpellId = 360, MasterSpellId = 358, Name = "Shadow Conjuration: Invisibility", TargetType = 3, Hostile = false, Defined = true };
            var subArmor = new SpellInfo { SpellId = 361, MasterSpellId = 358, Name = "Shadow Conjuration: Mage Armor", TargetType = 3, Hostile = false, Defined = true };
            var subMissile = new SpellInfo { SpellId = 362, MasterSpellId = 358, Name = "Shadow Conjuration: Magic Missile", TargetType = 2, Hostile = true, Defined = true };
            var subSummon = new SpellInfo { SpellId = 363, MasterSpellId = 358, Name = "Shadow Conjuration: Summon Shadow", TargetType = 4, Hostile = false, Defined = true };
            var parentShadow = new SpellInfo
            {
                SpellId = 358,
                MasterSpellId = 358,
                Name = "Shadow Conjuration",
                TargetType = 1,
                Hostile = false,
                Defined = true,
                SubSpells = new uint[] { 359, 360, 361, 362, 363 },
            };
            var normalSpell = new SpellInfo { SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", TargetType = 2, Hostile = true, Defined = true };
            var manySubs = new SpellInfo
            {
                SpellId = 900,
                MasterSpellId = 900,
                Name = "Custom 10-Sub Spell",
                TargetType = 2,
                Hostile = true,
                Defined = true,
                SubSpells = new uint[] { 901, 902, 903, 904, 905, 906, 907, 908, 909, 910 },
            };

            SpellInfo? Lookup(uint id) => id switch
            {
                358 => parentShadow,
                359 => subDarkness,
                360 => subInvis,
                361 => subArmor,
                362 => subMissile,
                363 => subSummon,
                107 => normalSpell,
                900 => manySubs,
                >= 901 and <= 910 => new SpellInfo { SpellId = id, MasterSpellId = 900, Name = $"Custom Sub {id - 900}", TargetType = 2, Hostile = true, Defined = true },
                _ => null,
            };

            // 15a. Master-spell UsesLeftFor fallback for directly-assigned sub-spell
            var snap = new SpellbookSnapshot { CharacterKey = "selfcheck_sub_char", OwnedMetaMask = MetaMagicDef.Empower };
            snap.ReadySpells.Add(new ReadySpellEntry(358, 0, 10, 4, 0, MetaMagicDef.Empower, false, 3, parentShadow));
            snap.ReadySpells.Add(new ReadySpellEntry(107, 0, 10, 1, 0, 0, false, 2, normalSpell));
            snap.ReadySpells.Add(new ReadySpellEntry(900, 0, 10, 5, 0, 0, false, 1, manySubs));
            byte subUsesEmp = snap.UsesLeftFor(362, 0, 0, MetaMagicDef.Empower, subMissile.EffectiveMasterId);
            byte subUsesNorm = snap.UsesLeftFor(362, 0, 0, 0, subMissile.EffectiveMasterId);
            check.Expect(subUsesEmp == 3 && subUsesNorm == 0,
                $"UsesLeftFor resolves sub-spell casts via MasterSpellId (emp={subUsesEmp}, norm={subUsesNorm})");

            // 15b. Contextual target relevance inherits best relevance across sub-spells
            byte relHostile = SpellbookSnapshot.ClassifyRelevance(SpellTargetKind.Hostile, parentShadow, Lookup);
            byte relFriend = SpellbookSnapshot.ClassifyRelevance(SpellTargetKind.Friend, parentShadow, Lookup);
            byte relDoor = SpellbookSnapshot.ClassifyRelevance(SpellTargetKind.Door, parentShadow, Lookup);
            check.Expect(relHostile == SpellRelevance.Recommended && relFriend == SpellRelevance.Recommended && relDoor == SpellRelevance.Incompatible,
                $"ClassifyRelevance evaluates sub-spells for parent spell (hostile={relHostile}, friend={relFriend}, door={relDoor})");

            // 15c. Quickcast opens sub-menu on left-click for parent spell, casts directly for normal spell
            bool savedCompact = SpellbookKnobs.QuickcastCompact.V;
            bool savedLocked = SpellbookKnobs.QuickcastLocked.V;
            bool savedReadyOnly = SpellbookKnobs.QuickcastReadyOnly.V;
            string savedCtx = SpellbookKnobs.QuickcastContext.V;
            try
            {
                SpellbookKnobs.QuickcastCompact.Set(false);
                SpellbookKnobs.QuickcastLocked.Set(true);
                SpellbookKnobs.QuickcastReadyOnly.Set(true);
                SpellbookKnobs.QuickcastContext.Set(SpellbookKnobs.ContextOff);
                var qc = new QuickcastWindow { Open = true, LookupSpell = Lookup };
                uint qcCastId = 0, qcSubId = 0;
                qc.OnCast = (e, _) => qcCastId = e.SpellId;
                qc.OnSubSpellMenu = (_, _, e, _) => qcSubId = e.SpellId;
                qc.Layout(1280, 720, 1f);
                var qcBg = new VertexBatch(body.SolidU, body.SolidV);
                var qcFg = new VertexBatch(small.SolidU, small.SolidV);
                var qcIcons = new List<SpellIconQuad>();
                var qcSnap = new SpellbookSnapshot();
                qcSnap.ReadySpells.Add(new ReadySpellEntry(358, 0, 10, 4, 0, 0, false, 3, parentShadow));
                qcSnap.ReadySpells.Add(new ReadySpellEntry(107, 0, 10, 1, 0, 0, false, 2, normalSpell));
                qc.Draw(qcSnap, new HashSet<uint>(), null, qcBg, qcFg, body, small, qcIcons);
                // Level 4 header + first row (358) is at top of body, level 1 header + row (107) below it
                float clickX = qc.X + 40f;
                float parentRowY = qc.Y + 6f + 4f + 18f + 2f + 12f;
                float normalRowY = parentRowY + 24f + 2f + 4f + 18f + 2f;
                qc.MouseButton(true, 1, clickX, parentRowY, 0);
                check.Expect(qcSubId == 358 && qcCastId == 0,
                    $"Quickcast left-click on sub-spell parent opens sub-menu instead of casting master (sub={qcSubId}, cast={qcCastId})");
                qcSubId = 0;
                qc.MouseButton(true, 1, clickX, normalRowY, 0);
                check.Expect(qcCastId == 107 && qcSubId == 0,
                    $"Quickcast left-click on normal spell casts directly (cast={qcCastId}, sub={qcSubId})");
            }
            finally
            {
                SpellbookKnobs.QuickcastCompact.Set(savedCompact);
                SpellbookKnobs.QuickcastLocked.Set(savedLocked);
                SpellbookKnobs.QuickcastReadyOnly.Set(savedReadyOnly);
                SpellbookKnobs.QuickcastContext.Set(savedCtx);
            }

            // 15d. Spell Radial enters sub-spell ring on key/click/flick, casts chosen sub-spell with parent meta/class, and supports >8 sub-spell paging
            var savedProf2 = SpellbookKnobs.RadialProfiles.Pairs;
            var savedPages2 = SpellbookKnobs.RadialPages.Pairs;
            try
            {
                var rad = new SpellRadialWindow { LookupSpell = Lookup };
                uint castId = 0;
                byte castClass = 255, castMeta = 255;
                bool castSelf = false;
                rad.OnCast = (sid, ci, _, meta, self) => { castId = sid; castClass = ci; castMeta = meta; castSelf = self; };

                rad.AssignWedge("selfcheck_sub_char", 0, 0, 358, 0, 0, MetaMagicDef.Empower);
                rad.AssignWedge("selfcheck_sub_char", 0, 1, 900, 0, 0, 0);
                rad.OpenAt(640f, 360f, 1280, 720, "selfcheck_sub_char", openedByButton: 3);
                var rBg = new VertexBatch(body.SolidU, body.SolidV);
                var rFg = new VertexBatch(small.SolidU, small.SolidV);
                rad.Draw(snap, null, rBg, rFg, body, small, new List<SpellIconQuad>());

                // Flick-release North onto wedge 0 (Shadow Conjuration) opens sub-menu instead of casting master
                rad.MouseButton(false, 3, 640f, 220f);
                check.Expect(rad.Open && rad.InSubMenu && rad.ActiveWedgeCount == 5 && castId == 0,
                    $"Spell Radial flick-release on parent spell opens 5-wedge sub-menu (open={rad.Open}, sub={rad.InSubMenu}, n={rad.ActiveWedgeCount}, cast={castId})");

                // Out-of-range key '6' in 5-sub-spell ring is ignored
                rad.Key('6', 0);
                check.Expect(rad.Open && rad.InSubMenu && castId == 0,
                    "out-of-range number key in sub-spell ring does not cast or close");

                // Backspace exits sub-menu back to main 8-wedge ring
                rad.Key(8, 0);
                check.Expect(rad.Open && !rad.InSubMenu && rad.ActiveWedgeCount == 8,
                    $"Backspace exits sub-spell ring back to main page (open={rad.Open}, sub={rad.InSubMenu}, n={rad.ActiveWedgeCount})");

                // Key '1' enters sub-menu; Shift+'4' casts 4th sub-spell (Magic Missile = 362) with Empower + forceSelf
                rad.Key('1', 0);
                check.Expect(rad.Open && rad.InSubMenu && rad.ActiveWedgeCount == 5, "key '1' enters sub-spell ring");
                rad.Key('4', SdlKeymod.Shift);
                check.Expect(!rad.Open && !rad.InSubMenu && castId == 362 && castClass == 0 && castMeta == MetaMagicDef.Empower && castSelf,
                    $"Shift+'4' in sub-spell ring casts sub-spell 362 with parent Empower+self (cast={castId}, meta={castMeta}, self={castSelf})");

                // >8 sub-spell pagination: wedge 1 has 10 sub-spells (page 0 = 8, page 1 = 2)
                castId = 0;
                rad.OpenAt(640f, 360f, 1280, 720, "selfcheck_sub_char");
                rad.Draw(snap, null, rBg, rFg, body, small, new List<SpellIconQuad>());
                rad.Key('2', 0);
                check.Expect(rad.InSubMenu && rad.ActiveWedgeCount == 8, $"10-sub spell page 0 shows 8 wedges (got {rad.ActiveWedgeCount})");
                rad.Key('e', 0);
                check.Expect(rad.InSubMenu && rad.ActiveWedgeCount == 2, $"10-sub spell page 1 shows 2 wedges (got {rad.ActiveWedgeCount})");
                rad.Key('2', 0);
                check.Expect(!rad.Open && castId == 910, $"key '2' on sub-page 1 casts 10th sub-spell 910 (got {castId})");

                // 15e. Cross-character clone remaps directly-assigned sub-spell via MasterSpellId
                string subSrc = "selfcheck_srv_sub" + PlayerIdentity.Sep + "IllusionistA";
                string subDst = "selfcheck_srv_sub" + PlayerIdentity.Sep + "IllusionistB";
                ReadOnlySpan<CxRadialSlotEntry> subSlots = stackalloc CxRadialSlotEntry[]
                {
                    new() { Page = 0, Wedge = 0, SpellId = 362, ClassIdx = 1, DomainLevel = 0, Meta = 0 },
                };
                SpellbookStore.SaveRadialProfile(subSrc, "illusion", subSlots, SpellbookStore.DefaultPageNames);
                var dstSnap = new SpellbookSnapshot { CharacterKey = subDst };
                var dstCv = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
                dstCv.ClearLevels();
                dstCv.Known[4].Add(new KnownSpellItem(358, false, 4)); // knows master 358, not sub 362 directly
                dstSnap.Classes.Add(dstCv);
                rad.CloneProfileFrom(subDst, SpellbookStore.IdentityKey(subSrc), "illusion", "IllusionistA", dstSnap,
                    out int subCopied, out int subMissing, out int subUnknown);
                Span<CxRadialSlotEntry> subLoaded = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
                int subLoadedCount = SpellbookStore.LoadRadialProfile(subDst, rad.ActiveProfile, subLoaded, new string[SpellbookStore.MaxRadialPages]);
                check.Expect(subCopied == 1 && subMissing == 0 && subUnknown == 0
                          && subLoadedCount == 1 && subLoaded[0].SpellId == 362 && subLoaded[0].ClassIdx == 0,
                    $"CloneProfileFrom remaps directly-assigned sub-spell 362 via master 358 (copied={subCopied}, id={subLoaded[0].SpellId}, ci={subLoaded[0].ClassIdx})");
            }
            finally
            {
                SpellbookKnobs.RadialProfiles.Replace(savedProf2);
                SpellbookKnobs.RadialPages.Replace(savedPages2);
            }
        }

        // 17. SpellbookWindow domain spell memorization uses any empty slot (IsDomain=false when empty) and Clear Lv two-click confirms unmemorize
        {
            var snap = new SpellbookSnapshot();
            var cv = new CasterClassView { MultiClassIdx = 0, ClassId = 2, ClassName = "Cleric", MemorizesSpells = true, PickDomains = true };
            cv.ClearLevels();
            cv.MinAbilityMet[1] = true;
            cv.Known[1].Add(new KnownSpellItem(32, IsDomain: true, BaseLevel: 1));
            cv.Memorized[1].Add(new MemSlotItem(SlotIdx: 0, SpellId: 58, Meta: 0, IsDomain: false, Readied: true));
            cv.Memorized[1].Add(new MemSlotItem(SlotIdx: 1, SpellId: uint.MaxValue, Meta: 0, IsDomain: false, Readied: false));
            snap.Classes.Add(cv);

            var book = new SpellbookWindow
            {
                Open = true,
                LookupSpell = id => id switch
                {
                    32 => new SpellInfo { SpellId = 32, Name = "Cure Light Wounds", Defined = true },
                    58 => new SpellInfo { SpellId = 58, Name = "Bless", Defined = true },
                    _ => null,
                },
            };
            book.Layout(1280, 720, 1f);
            var bg = new VertexBatch(body.SolidU, body.SolidV);
            var fg = new VertexBatch(small.SolidU, small.SolidV);
            var icons = new List<SpellIconQuad>();
            var excl = new HashSet<uint>();

            // Draw level 0, click level 1 pill
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            float lvPillY = book.Y + 84f + 15f;
            float lvCellW = (book.W - 16f - 4f * 9f) / 10f;
            float lv1X = book.X + 8f + 1f * (lvCellW + 4f) + lvCellW * 0.5f;
            book.MouseButton(true, 1, lv1X, lvPillY);
            book.MouseButton(false, 1, lv1X, lvPillY);
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);

            uint memSid = 0; byte memSlot = 255, memDom = 255;
            book.OnMemorize = (_, sid, slot, dom, _) => { memSid = sid; memSlot = slot; memDom = dom; };
            int unmemCount = 0; byte unmemLv = 255, unmemSlot = 255;
            book.OnUnmemorize = (_, lv, slot) => { unmemCount++; unmemLv = lv; unmemSlot = slot; };

            // Click known domain spell in left column -> memorizes into empty slot 1 with domainLevel=1
            float knownRowX = book.X + book.W * 0.25f;
            float firstRowY = book.Y + 26f + 4f + 24f + 4f + 22f + 4f + 30f + 4f + 22f + 6f + 22f + 14f;
            book.MouseButton(true, 1, knownRowX, firstRowY);
            book.MouseButton(false, 1, knownRowX, firstRowY);
            check.Expect(memSid == 32 && memSlot == 1 && memDom == 1,
                $"clicking known domain spell memorizes into empty slot 1 with domainLevel=1 (sid={memSid}, slot={memSlot}, dom={memDom})");

            // Click Clear Lv once (arms confirmation, 0 unmemorizes), click again (unmemorizes slot 0)
            float clearX = book.X + book.W - 24f;
            float clearY = book.Y + 26f + 4f + 24f + 4f + 22f + 4f + 30f + 4f + 22f + 6f + 11f;
            book.MouseButton(true, 1, clearX, clearY);
            book.MouseButton(false, 1, clearX, clearY);
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            check.Expect(unmemCount == 0, $"first Clear Lv click asks for confirmation without unmemorizing (count={unmemCount})");
            book.MouseButton(true, 1, clearX, clearY);
            book.MouseButton(false, 1, clearX, clearY);
            check.Expect(unmemCount == 1 && unmemLv == 1 && unmemSlot == 0,
                $"second Clear Lv click unmemorizes slot 0 at level 1 (count={unmemCount}, lv={unmemLv}, slot={unmemSlot})");
        }
    }
}
