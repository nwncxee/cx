using System;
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
    }
}
