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

        // 2. Signed single-bit metamagic level cost (matches CNWRules::GetMetaMagicLevelCost)
        sbyte empCost = RustHost.SpellMetaCost(MetaMagicDef.Empower, 2, 1, 3, 4, 1, 1);
        sbyte negCost = RustHost.SpellMetaCost(MetaMagicDef.Empower, -1, 1, 3, 4, 0, 1);
        sbyte multiCost = RustHost.SpellMetaCost((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), 2, 1, 3, 4, 1, 1);
        check.Expect(empCost == 2 && negCost == -1 && multiCost == 0,
            $"SpellMetaCost returns signed single-bit costs and 0 for combined masks (emp={empCost}, neg={negCost}, multi={multiCost})");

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
        string idSrvA = SpellbookStore.HostIdentityKey("play.very-long-persistent-world-hostname.example:5121" + PlayerIdentity.Sep + "Elminster");
        string idSrvB = SpellbookStore.HostIdentityKey("play.very-long-persistent-world-hostname.example:5121" + PlayerIdentity.Sep + "Drizzt");
        string idOtherSrv = SpellbookStore.HostIdentityKey("other.server.example:5121" + PlayerIdentity.Sep + "Elminster");
        check.Expect(idSrvA != idSrvB && idSrvA != idOtherSrv && idSrvA.Contains("elminster") && idSrvB.Contains("drizzt"),
            $"SpellbookStore.IdentityKey preserves both server and character without truncation collisions ('{idSrvA}' vs '{idSrvB}' vs '{idOtherSrv}')");

        // 9b. A character's data is keyed by the server's host without its port, so the servers one world runs on
        // one address share it, and what older builds filed per port is copied over once. Oracle: the key and entry
        // names as cx.cfg holds them (lower case, '_' for punctuation), seeded below by hand in the per-port form.
        string shardA = "203.0.113.7:5121" + PlayerIdentity.Sep + "Elminster";
        string shardB = "203.0.113.7:5122" + PlayerIdentity.Sep + "Elminster";
        string elsewhere = "203.0.113.8:5121" + PlayerIdentity.Sep + "Elminster";
        var savedMigEx = SpellbookKnobs.Exclusions.Pairs;
        var savedMigMl = SpellbookKnobs.MemLoadouts.Pairs;
        var savedMigSeq = SpellbookKnobs.BuffSeqs.Pairs;
        var savedMigAct = SpellbookKnobs.BuffActive.Pairs;
        var savedMigKeys = SpellbookKnobs.BuffKeys.Pairs;
        var savedMigDone = SpellbookKnobs.Migrated.Pairs;
        try
        {
            string mlP = SpellbookKnobs.MemLoadouts.Prefix + ".", exP = SpellbookKnobs.Exclusions.Prefix + ".";
            var seedMl = new List<KeyValuePair<string, string>>(savedMigMl)
            {
                new(mlP + "203_0_113_7_5121__elminster.c10.boss", "1:32:0:0"),
                new(mlP + "203_0_113_7_5122__elminster.c10.boss", "2:10:0:0"),
                new(mlP + "203_0_113_7_5121__elminster.c10.travel", "3:58:1:0"),
                new(mlP + "203_0_113_8_5121__elminster.c10.far", "4:99:0:0"),
                new(mlP + "203_0_113_7_5121__elminsterx.c10.other", "5:77:0:0"),
            };
            SpellbookKnobs.MemLoadouts.Replace(seedMl);
            var seedEx = new List<KeyValuePair<string, string>>(savedMigEx)
            {
                new(exP + "203_0_113_7_5121__elminster", RustHost.SpellEncodeExclusions(new uint[] { 58 })),
            };
            SpellbookKnobs.Exclusions.Replace(seedEx);
            SpellbookStore.ForgetMigrationCache();

            string keyB = SpellbookStore.IdentityKey(shardB), keyA = SpellbookStore.IdentityKey(shardA);
            string keyElsewhere = SpellbookStore.HostIdentityKey(elsewhere);
            List<string> migrated = SpellbookStore.ListMemLoadouts(shardA, 10);
            Span<CxLoadoutEntry> boss = stackalloc CxLoadoutEntry[4];
            int bossN = SpellbookStore.LoadMemLoadout(shardA, 10, "boss", boss);
            var seen = new HashSet<uint>();
            SpellbookStore.LoadExclusions(shardB, seen);
            check.Expect(keyB == "203_0_113_7__elminster" && keyA == keyB && keyElsewhere == "203_0_113_8__elminster",
                $"IdentityKey drops the port and keeps the host, so two ports of one address share a character and another address does not (B='{keyB}', A='{keyA}', other='{keyElsewhere}')");
            check.Expect(migrated.Count == 2 && migrated[0] == "boss" && migrated[1] == "travel"
                      && bossN == 1 && boss[0].Level == 2 && boss[0].SpellId == 10
                      && seen.Count == 1 && seen.Contains(58),
                $"per-port entries of every port of the host are copied over, the current server's winning a shared name, and no other host's or character's (names={string.Join(",", migrated)}, boss=L{boss[0].Level}:{boss[0].SpellId}, excl={seen.Count})");

            SpellbookStore.DeleteMemLoadout(shardA, 10, "travel");
            SpellbookStore.ForgetMigrationCache();
            List<string> afterDelete = SpellbookStore.ListMemLoadouts(shardB, 10);
            bool legacyKept = false;
            foreach (var kv in SpellbookKnobs.MemLoadouts.Pairs)
                legacyKept |= kv.Key == mlP + "203_0_113_7_5121__elminster.c10.travel";
            check.Expect(afterDelete.Count == 1 && afterDelete[0] == "boss" && legacyKept,
                $"the copy runs once: a loadout deleted afterwards stays deleted in a new session, and the per-port entry is left in place (names={string.Join(",", afterDelete)}, legacy={legacyKept})");

            ReadOnlySpan<CxBuffStep> stored = stackalloc CxBuffStep[]
            {
                new() { SpellId = 358, ClassIdx = 1, DomainLevel = 0, Meta = MetaMagicDef.Extend, Flags = 0 },
                new() { SpellId = 74, ClassIdx = 0, DomainLevel = 3, Meta = 0, Flags = 1 },
            };
            SpellbookStore.SaveBuffSeq(shardB, "Pre Fight", stored);
            SpellbookStore.SaveBuffSeq(shardB, "Empty", default);
            Span<CxBuffStep> storedBack = stackalloc CxBuffStep[8];
            int storedN = SpellbookStore.LoadBuffSeq(shardA, "Pre Fight", storedBack);
            int emptyN = SpellbookStore.LoadBuffSeq(shardA, "Empty", storedBack[4..]);
            List<string> seqNames = SpellbookStore.ListBuffSeqs(shardA);
            check.Expect(storedN == 2 && storedBack[0].SpellId == 358 && storedBack[0].ClassIdx == 1 && storedBack[0].Meta == MetaMagicDef.Extend
                      && storedBack[1].SpellId == 74 && storedBack[1].DomainLevel == 3 && storedBack[1].Flags == 1
                      && emptyN == 0 && seqNames.Count == 2 && seqNames.Contains("empty") && seqNames.Contains("pre_fight"),
                $"a buff sequence saved on one port reads back on another, and an empty one keeps its name (n={storedN}, empty={emptyN}, names={string.Join(",", seqNames)})");
            SpellbookStore.SaveBuffKey(shardB, "Pre Fight", "Shift+F5");
            string keyOnA = SpellbookStore.LoadBuffKey(shardA, "pre_fight"), keyUnset = SpellbookStore.LoadBuffKey(shardA, "Empty");
            SpellbookStore.DeleteBuffSeq(shardA, "Pre Fight");
            string keyGone = SpellbookStore.LoadBuffKey(shardB, "Pre Fight");
            var taken = new List<string> { "buffs", "buffs_2", "travel" };
            check.Expect(keyOnA == "Shift+F5" && keyUnset == "" && keyGone == ""
                      && SpellbookService.NextBuffSeqName(new List<string> { "travel" }) == "Buffs"
                      && SpellbookService.NextBuffSeqName(taken) == "Buffs_3"
                      && RustHost.SpellBuffKeyAction(false, false) == 0 && RustHost.SpellBuffKeyAction(true, true) == 1
                      && RustHost.SpellBuffKeyAction(true, false) == 2,
                $"a sequence keeps its own hotkey until it is deleted, a menu-made sequence takes the next free default name, and a hotkey is refused while another sequence runs (key='{keyOnA}', unset='{keyUnset}', gone='{keyGone}')");
            check.Expect(SpellbookStore.StripPort("203.0.113.7:5121") == "203.0.113.7" && SpellbookStore.StripPort("203.0.113.7") == "203.0.113.7"
                      && SpellbookStore.StripPort("host:") == "host:" && SpellbookStore.StripPort("host:123456") == "host:123456"
                      && SpellbookStore.StripPort("Singleplayer") == "Singleplayer" && SpellbookStore.StripPort("") == "",
                "StripPort drops only a trailing :port of one to five digits");

            // A character on a server's vault is keyed by its file there, so a disguise or rename keeps its data, and
            // what older builds filed under each name shown is copied over once. Oracle: key names written by hand.
            const string server = "203.0.113.7:5121";
            string trueName = server + PlayerIdentity.Sep + "Anna Smith", disguise = server + PlayerIdentity.Sep + "Hooded Stranger";
            string vaultKey = PlayerIdentity.KeyFor(server, "AnnaSmith", trueName);
            string oddFile = SpellbookStore.HostIdentityKey(PlayerIdentity.KeyFor(server, "anna.smith", trueName));
            string otherOddFile = SpellbookStore.HostIdentityKey(PlayerIdentity.KeyFor(server, "anna+smith", trueName));
            string tildeName = SpellbookStore.HostIdentityKey(server + PlayerIdentity.Sep + "~AnnaSmith");
            check.Expect(vaultKey == PlayerIdentity.KeyFor(server, "annasmith", disguise) && PlayerIdentity.HasCharacter(vaultKey)
                      && SpellbookStore.HostIdentityKey(vaultKey) == "203_0_113_7__~annasmith"
                      && SpellbookStore.HostIdentityKey(PlayerIdentity.KeyFor("203.0.113.7:5122", "annasmith", trueName)) == "203_0_113_7__~annasmith"
                      && tildeName == "203_0_113_7__annasmith" && oddFile != otherOddFile
                      && PlayerIdentity.KeyFor(server, "", disguise) == disguise,
                $"a vault character's key holds its file and not the name shown, never meets a name's key, and is the name when there is no file (key='{SpellbookStore.HostIdentityKey(vaultKey)}', tilde='{tildeName}', odd='{oddFile}' vs '{otherOddFile}')");

            ReadOnlySpan<CxBuffStep> own = stackalloc CxBuffStep[] { new() { SpellId = 74, ClassIdx = 0 } };
            ReadOnlySpan<CxBuffStep> worn = stackalloc CxBuffStep[] { new() { SpellId = 99, ClassIdx = 0 } };
            SpellbookStore.SaveBuffSeq(trueName, "fight", own);
            SpellbookStore.SaveExclusions(trueName, new HashSet<uint> { 58 });
            SpellbookStore.SaveBuffSeq(disguise, "fight", worn);
            SpellbookStore.SaveBuffSeq(disguise, "travel", worn);
            SpellbookStore.ForgetMigrationCache();
            int before = SpellbookStore.Adoptions;
            SpellbookStore.AdoptName(vaultKey, server + PlayerIdentity.Sep);
            int unnamed = SpellbookStore.Adoptions - before;
            SpellbookStore.AdoptName(vaultKey, trueName);
            string first = string.Join(",", SpellbookStore.ListBuffSeqs(vaultKey));
            SpellbookStore.AdoptName(vaultKey, disguise);
            string both = string.Join(",", SpellbookStore.ListBuffSeqs(vaultKey));
            int adopted = SpellbookStore.Adoptions - before;
            Span<CxBuffStep> fight = stackalloc CxBuffStep[4];
            int fightN = SpellbookStore.LoadBuffSeq(vaultKey, "fight", fight);
            SpellbookStore.LoadExclusions(vaultKey, seen);
            check.Expect(unnamed == 0 && first == "fight" && both == "fight,travel" && adopted == 2
                      && fightN == 1 && fight[0].SpellId == 74 && seen.Count == 1 && seen.Contains(58),
                $"each name's sets reach the vault character when it is first shown, and what it holds already stays (first={first}, both={both}, adopted={adopted}, fight={fight[0].SpellId}, excl={seen.Count})");

            SpellbookStore.DeleteBuffSeq(vaultKey, "travel");
            SpellbookStore.ForgetMigrationCache();
            SpellbookStore.AdoptName(vaultKey, disguise);
            string later = string.Join(",", SpellbookStore.ListBuffSeqs(vaultKey));
            string left = string.Join(",", SpellbookStore.ListBuffSeqs(disguise));
            check.Expect(later == "fight" && left == "fight,travel" && SpellbookStore.Adoptions - before == 2,
                $"a name is copied once: a sequence deleted afterwards stays deleted in a new session, and the name's own entries are left in place (vault={later}, name={left})");
        }
        finally
        {
            SpellbookKnobs.Exclusions.Replace(savedMigEx);
            SpellbookKnobs.MemLoadouts.Replace(savedMigMl);
            SpellbookKnobs.BuffSeqs.Replace(savedMigSeq);
            SpellbookKnobs.BuffActive.Replace(savedMigAct);
            SpellbookKnobs.BuffKeys.Replace(savedMigKeys);
            SpellbookKnobs.Migrated.Replace(savedMigDone);
            SpellbookStore.ForgetMigrationCache();
        }

        // 9c. Auto-buff codec and paced run (oracle: the documented record text, and a run walked by hand:
        // actions are 0 none, 1 cast, 2 skip, 3 done, 4 stalled).
        Span<byte> seqBuf = stackalloc byte[64];
        ReadOnlySpan<CxBuffStep> seqIn = stackalloc CxBuffStep[]
        {
            new() { SpellId = 102, ClassIdx = 1, DomainLevel = 0, Meta = 2, Flags = 0 },
            new() { SpellId = 7, ClassIdx = 0, DomainLevel = 3, Meta = 0, Flags = 1 },
        };
        string seqText = Encoding.ASCII.GetString(seqBuf[..RustHost.SpellEncodeBuffSeq(seqIn, seqBuf)]);
        Span<CxBuffStep> seqBack = stackalloc CxBuffStep[4];
        int seqN = RustHost.SpellDecodeBuffSeq("9,2,0,4,0;bad;5,8,0,0,0;5,0,0,3,0"u8, seqBack);
        check.Expect(seqText == "102,1,0,2,0;7,0,3,0,1" && seqN == 1 && seqBack[0].SpellId == 9 && seqBack[0].ClassIdx == 2 && seqBack[0].Meta == 4,
            $"buff sequence codec writes spell,class,domain,meta,flags records and drops a bad class slot or a double metamagic (text='{seqText}', n={seqN})");

        // A feat is "f<feat>" and a spell-like ability "a<spell>,<caster level>"; a record with no letter is a spell,
        // so text saved before feats existed still reads (feat 293, spell 761 at level 12 are arbitrary ids).
        ReadOnlySpan<CxBuffStep> mixedIn = stackalloc CxBuffStep[]
        {
            new() { Kind = CxBuffStep.KindFeat, SpellId = 293 },
            new() { SpellId = 102, ClassIdx = 1, Meta = 2 },
            new() { Kind = CxBuffStep.KindAbility, SpellId = 761, CasterLevel = 12 },
        };
        string mixedText = Encoding.ASCII.GetString(seqBuf[..RustHost.SpellEncodeBuffSeq(mixedIn, seqBuf)]);
        Span<CxBuffStep> mixedBack = stackalloc CxBuffStep[4];
        int mixedN = RustHost.SpellDecodeBuffSeq("a761,12;f293;f1,2,3;a5;7,0,3,0,1"u8, mixedBack);
        check.Expect(mixedText == "f293;102,1,0,2,0;a761,12" && mixedN == 3
                  && mixedBack[0].Kind == 2 && mixedBack[0].SpellId == 761 && mixedBack[0].CasterLevel == 12
                  && mixedBack[1].Kind == 1 && mixedBack[1].SpellId == 293
                  && mixedBack[2].Kind == 0 && mixedBack[2].SpellId == 7 && mixedBack[2].Flags == 1,
            $"buff sequence codec carries feats and spell-like abilities beside spells, and drops a feat with three numbers or an ability with one (text='{mixedText}', n={mixedN})");

        CxBuffRun run = RustHost.SpellBuffRunStart(2);
        byte actSkip = RustHost.SpellBuffRunTick(ref run, 1000, 0, 15000);
        byte actCast = RustHost.SpellBuffRunTick(ref run, 1200, 2, 15000);
        byte actWait = RustHost.SpellBuffRunTick(ref run, 9000, 2, 15000);
        int waitingStep = run.Step;
        byte actSpent = RustHost.SpellBuffRunTick(ref run, 9200, 1, 15000);
        byte actDone = RustHost.SpellBuffRunTick(ref run, 9400, 0, 15000);
        CxBuffRun stall = RustHost.SpellBuffRunStart(1);
        byte stallCast = RustHost.SpellBuffRunTick(ref stall, 0, 1, 15000);
        byte stallWait = RustHost.SpellBuffRunTick(ref stall, 14999, 1, 15000);
        byte stallEnd = RustHost.SpellBuffRunTick(ref stall, 15000, 1, 15000);
        check.Expect(actSkip == 2 && actCast == 1 && actWait == 0 && waitingStep == 1 && actSpent == 0 && actDone == 3
                  && run.Cast == 1 && run.Skipped == 1 && run.Phase == 0,
            $"a buff run skips a spent step, sends one cast, sends nothing more until it is spent, then finishes (acts={actSkip},{actCast},{actWait},{actSpent},{actDone}, cast={run.Cast}, skipped={run.Skipped})");
        check.Expect(stallCast == 1 && stallWait == 0 && stallEnd == 4 && stall.Phase == 0 && stall.Cast == 0,
            $"a buff run stops when its cast is still unspent at the stall time, not before (acts={stallCast},{stallWait},{stallEnd})");

        // 9d. Buffs tab: sequence pills select, the row buttons reorder and remove, Run toggles, and New names a
        // sequence. Oracle: the tab's layout at scale 1 with 8 px test glyphs -- bar at Y+58 (24 high), list rows
        // from Y+110 (28 high, 1 apart), and 22 px row buttons ending 14 px inside the right edge, 3 px apart.
        {
            var buffSnap = SnapWithCosts(0, "selfcheck_buffs" + PlayerIdentity.Sep + "Tester");
            var buffWiz = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
            buffWiz.ClearLevels();
            buffSnap.Classes.Add(buffWiz);
            var stoneskin = new SpellInfo { SpellId = 358, Name = "Stoneskin", Icon = "is_stone", TargetType = 3, Defined = true };
            var haste = new SpellInfo { SpellId = 78, Name = "Haste", Icon = "is_haste", TargetType = 3, Defined = true };
            buffSnap.ReadySpells.Add(new ReadySpellEntry(358, 0, 10, 4, 0, 0, false, 2, stoneskin));
            buffSnap.ReadySpells.Add(new ReadySpellEntry(78, 0, 10, 3, 0, 0, false, 1, haste));
            var buffModel = new AutoBuffState { Active = "Pre_Fight" };
            buffModel.Names.Add("Pre_Fight");
            buffModel.Names.Add("Travel");
            buffModel.Steps.Add(new CxBuffStep { SpellId = 358 });
            buffModel.Steps.Add(new CxBuffStep { SpellId = 78 });

            var buffBook = new SpellbookWindow
            {
                Open = true,
                LookupSpell = id => id == 358 ? stoneskin : id == 78 ? haste : null,
                Buffs = buffModel,
            };
            string pickedSeq = "", createdSeq = "";
            int movedIdx = -1, movedBy = 0, removedIdx = -1, runToggles = 0;
            buffBook.OnBuffSelect = n => pickedSeq = n;
            buffBook.OnBuffNew = n => createdSeq = n;
            buffBook.OnBuffMove = (i, d) => { movedIdx = i; movedBy = d; };
            buffBook.OnBuffRemove = i => removedIdx = i;
            buffBook.OnBuffRunToggle = () => runToggles++;
            string boundKey = "unset";
            int keySets = 0;
            buffBook.OnBuffKey = k => { boundKey = k; keySets++; };
            buffBook.Layout(1280, 720, 1f);
            var tabBg = new VertexBatch(body.SolidU, body.SolidV);
            var tabFg = new VertexBatch(small.SolidU, small.SolidV);
            var tabIcons = new List<SpellIconQuad>();
            void DrawTab()
            {
                tabBg.Clear(); tabFg.Clear(); tabIcons.Clear();
                buffBook.Draw(buffSnap, new HashSet<uint>(), null, tabBg, tabFg, body, small, tabIcons);
            }
            void Click(float x, float y)
            {
                buffBook.MouseButton(true, 1, x, y);
                buffBook.MouseButton(false, 1, x, y);
            }

            float barMidY = buffBook.Y + 70f, row0Y = buffBook.Y + 124f, row1Y = buffBook.Y + 153f;
            float right = buffBook.X + buffBook.W;
            float removeX = right - 25f, downX = right - 50f, upX = right - 75f;

            DrawTab();
            Click(removeX, row0Y);
            bool classTabIgnores = removedIdx == -1 && !buffBook.BuffTabShown;

            buffBook.ShowBuffTab(true);
            DrawTab();
            bool twoIcons = tabIcons.Count == 2 && tabIcons[0].ResRef == "is_stone" && tabIcons[1].ResRef == "is_haste";
            Click(upX, row0Y);
            bool firstCannotRise = movedIdx == -1;
            Click(downX, row0Y);
            bool firstSinks = movedIdx == 0 && movedBy == 1;
            Click(upX, row1Y);
            bool secondRises = movedIdx == 1 && movedBy == -1;
            Click(removeX, row1Y);
            Click(right - 8f - 62f, barMidY);
            Click(buffBook.X + 129f, barMidY);
            check.Expect(classTabIgnores && twoIcons && firstCannotRise && firstSinks && secondRises
                      && removedIdx == 1 && runToggles == 1 && pickedSeq == "Travel",
                $"Buffs tab lists the steps and routes reorder, remove, Run and sequence picks (class={classTabIgnores}, icons={tabIcons.Count}, up0={firstCannotRise}, down0={firstSinks}, up1={secondRises}, removed={removedIdx}, runs={runToggles}, picked='{pickedSeq}')");

            Click(right - 8f - 118f, barMidY);
            bool modalUp = buffBook.WantsKeyboard;
            buffBook.Type("Dungeon");
            buffBook.Key(0x0D, 0);
            // The Key button ("Key: none", 72 px of text + 10) ends 4 px left of New, so its middle is 189 px inside
            // the right pad; SDL codes: 'f' 0x66, Left Shift 0x400000E1, Backspace 0x08, Escape 0x1B; Shift mods 0x0003.
            DrawTab();
            float keyBtnX = right - 8f - 189f;
            Click(keyBtnX, barMidY);
            bool waiting = buffBook.WantsKeyboard;
            buffBook.Key(0x400000E1, 0x0001);
            bool modifierWaits = buffBook.WantsKeyboard && keySets == 0;
            buffBook.Key(0x66, 0x0001);
            string chordKey = boundKey;
            bool captureEnds = !buffBook.WantsKeyboard;
            DrawTab();
            Click(keyBtnX, barMidY);
            buffBook.Key(0x1B, 0);
            bool escapeKeeps = keySets == 1 && !buffBook.WantsKeyboard && buffBook.Open;
            DrawTab();
            Click(keyBtnX, barMidY);
            buffBook.Key(0x08, 0);
            check.Expect(waiting && modifierWaits && chordKey == "Shift+F" && captureEnds && escapeKeeps && boundKey == "" && keySets == 2,
                $"Buffs tab's Key button takes the next press with its modifiers as the sequence's hotkey, Escape keeps the old one and Backspace clears it (waiting={waiting}, mod={modifierWaits}, chord='{chordKey}', ended={captureEnds}, esc={escapeKeeps}, cleared='{boundKey}', sets={keySets})");

            // A feat step draws what its lookup answers, and the header's "+ Feat / Ability" button (16 glyphs + 10,
            // ending 12 px left of the 7-glyph "3 steps" count, in the header row 28 px under the bar) asks for the menu.
            var rage = new SpellInfo { SpellId = 293, Name = "Barbarian Rage", Icon = "ife_rage", TargetType = 1, Defined = true };
            buffModel.Steps.Add(new CxBuffStep { Kind = CxBuffStep.KindFeat, SpellId = 293 });
            int featLookups = 0, addMenus = 0;
            byte askedKind = 0;
            buffBook.BuffStepInfo = st => { featLookups++; askedKind = st.Kind; return st.SpellId == 293 ? rage : null; };
            buffBook.BuffStepUses = st => 3;
            buffBook.OnBuffAddMenu = (mx, my) => addMenus++;
            DrawTab();
            bool featRow = tabIcons.Count == 3 && tabIcons[2].ResRef == "ife_rage" && featLookups == 1 && askedKind == 1;
            Click(right - 8f - 137f, buffBook.Y + 98f);
            check.Expect(featRow && addMenus == 1,
                $"Buffs tab draws a feat step from its own lookup, never the spell table, and its add button opens the feat and ability menu (icons={tabIcons.Count}, lookups={featLookups}, kind={askedKind}, menus={addMenus})");
            // Dragging a step: rows are 28 high from Y+110 and 1 apart, so Y+190 is the lower half of the third row
            // (the gap after it, slot 3) and Y+150 the upper half of the second (slot 1). The "Travel" pill is the
            // one the pick above clicked.
            int reFrom = -1, reSlot = -1, seqFrom = -1, plainClicks = 0;
            string seqTo = "";
            buffBook.OnBuffReorder = (f, s) => { reFrom = f; reSlot = s; plainClicks++; };
            buffBook.OnBuffMoveToSeq = (f, n) => { seqFrom = f; seqTo = n; };
            float rowX = buffBook.X + 60f;
            Click(rowX, row0Y);
            bool clickIsNoDrag = plainClicks == 0;
            buffBook.MouseButton(true, 1, rowX, row0Y);
            buffBook.MouseMove(rowX, buffBook.Y + 190f);
            DrawTab();
            DrawTab();
            bool carried = buffBook.DragIcon(out SpellIconQuad carriedIcon) && carriedIcon.ResRef == "is_stone";
            buffBook.MouseButton(false, 1, rowX, buffBook.Y + 190f);
            bool toEnd = reFrom == 0 && reSlot == 3;
            DrawTab();
            buffBook.MouseButton(true, 1, rowX, buffBook.Y + 182f);
            buffBook.MouseMove(rowX, buffBook.Y + 150f);
            DrawTab();
            buffBook.MouseButton(false, 1, rowX, buffBook.Y + 150f);
            bool toMiddle = reFrom == 2 && reSlot == 1;
            DrawTab();
            buffBook.MouseButton(true, 1, rowX, row1Y);
            buffBook.MouseMove(buffBook.X + 129f, barMidY);
            DrawTab();
            buffBook.MouseButton(false, 1, buffBook.X + 129f, barMidY);
            bool dropped = !buffBook.DragIcon(out _);
            check.Expect(clickIsNoDrag && carried && toEnd && toMiddle && seqFrom == 1 && seqTo == "Travel" && pickedSeq == "Travel" && dropped,
                $"Buffs tab drags a step to a gap between rows or onto another sequence, and a plain click drags nothing (click={clickIsNoDrag}, carried={carried}, end={reFrom}->{reSlot}, seq={seqFrom}->'{seqTo}', dropped={dropped})");

            // A character with no spellcasting class still gets the tab: the book opens straight onto it.
            buffBook.ShowBuffTab(false);
            var plainSnap = SnapWithCosts(0, "selfcheck_buffs" + PlayerIdentity.Sep + "Fighter");
            tabBg.Clear(); tabFg.Clear(); tabIcons.Clear();
            buffBook.Draw(plainSnap, new HashSet<uint>(), null, tabBg, tabFg, body, small, tabIcons);
            int runsBefore = runToggles;
            Click(right - 8f - 62f, barMidY);
            check.Expect(buffBook.BuffTabShown && tabIcons.Count == 3 && runToggles == runsBefore + 1,
                $"a character with no caster class gets the Buffs tab and its controls (shown={buffBook.BuffTabShown}, icons={tabIcons.Count}, runs={runToggles - runsBefore})");

            check.Expect(modalUp && createdSeq == "Dungeon" && !buffBook.WantsKeyboard,
                $"Buffs tab's New asks for a name and hands it over on Enter (modal={modalUp}, created='{createdSeq}')");
        }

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
                AllocMark b0 = AllocMark.Start();
                for (int i = 0; i < 64; i++) { vb.Clear(); ti.Draw(vb, body, 100f, 300f, 10f, 34f, 26f, 1f, focused: true); }
                long alloc = b0.Delta();
                check.Expect(alloc == 0, $"TextInput.Draw allocates 0 bytes over 64 draws ({alloc} bytes)");
            }
            finally
            {
                TextInput.CopyText = realCopy;
                TextInput.PasteText = realPaste;
            }
        }

        // 12. Data-driven spontaneous metamagic UsesLeftFor uses live ruleset MetaCosts (not hardcoded +2)
        //     and defaults allowedMeta to 0 when omitted so unknown spells never pretend to allow metamagic
        {
            var snap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
            snap.MetaCosts[1] = 1; // custom server ruleset: Empower costs +1 instead of +2
            var sc = new CasterClassView { MultiClassIdx = 0, ClassId = 42, ClassName = "CustomCaster", MemorizesSpells = false };
            sc.ClearLevels();
            sc.Known[3].Add(new KnownSpellItem(58, false, 3));
            sc.MinAbilityMet[4] = true;
            sc.SpellsPerDayLeft[4] = 5;
            snap.Classes.Add(sc);
            byte usesAllowed = snap.UsesLeftFor(58, 0, 0, MetaMagicDef.Empower, 58, MetaMagicDef.Empower);
            byte usesDefaultDenied = snap.UsesLeftFor(58, 0, 0, MetaMagicDef.Empower);
            check.Expect(usesAllowed == 5 && usesDefaultDenied == 0,
                $"UsesLeftFor uses live ruleset MetaCosts (got {usesAllowed}) and denies metamagic when allowedMeta is omitted (got {usesDefaultDenied})");
        }

        // 13. SpellbookService.SyncKeyboard only claims the engine keyboard gate for active text inputs (book search/loadout
        //     and radial inline rename), never for plain Spell Radial or context menus, and never drops vanilla text input while idle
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
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, false, qcWin);
                check.Expect(gateOn == 0 && gateOff == 0,
                    $"idle SyncKeyboard never touches the engine keyboard gate (on={gateOn}, off={gateOff})");

                // Opening Spell Radial (without inline rename) or a context menu never claims full keyboard ownership.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, true, false, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, true, radialWin, true, false, bookWin, false, qcWin);
                check.Expect(gateOn == 0 && gateOff == 0 && !radialWin.WantsKeyboard && !ctxWin.WantsKeyboard,
                    $"open Spell Radial and CtxMenu leave engine keyboard gate off for movement (on={gateOn}, off={gateOff})");

                // Starting inline rename on Spell Radial claims keyboard once; ending rename drops it once.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, true, true, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, true, true, bookWin, false, qcWin);
                check.Expect(gateOn == 1 && gateOff == 0 && radialWin.WantsKeyboard,
                    $"Spell Radial inline rename acquires keyboard once (on={gateOn}, off={gateOff})");
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, true, false, bookWin, false, qcWin);
                check.Expect(gateOn == 1 && gateOff == 1 && !radialWin.WantsKeyboard,
                    $"ending Spell Radial rename releases keyboard once while radial stays open (on={gateOn}, off={gateOff})");

                // Book search claims keyboard once; a popup yields it so movement/Esc work, and restores on close;
                // direct handoff from book search to radial rename keeps the gate up without flickering.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, true, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, true, qcWin);
                check.Expect(gateOn == 2 && gateOff == 1 && bookWin.WantsKeyboard,
                    $"book search acquires keyboard once (on={gateOn}, off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, true, true, bookWin, true, qcWin);
                check.Expect(gateOff == 1 && radialWin.WantsKeyboard && !bookWin.WantsKeyboard,
                    $"handoff from book search to radial rename keeps engine keyboard gate up (off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, true, qcWin);
                check.Expect(gateOff == 1 && bookWin.WantsKeyboard && !radialWin.WantsKeyboard,
                    $"handoff from radial rename back to book search keeps engine keyboard gate up (off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, true, radialWin, false, false, bookWin, true, qcWin);
                check.Expect(gateOff == 2 && !ctxWin.WantsKeyboard && !bookWin.WantsKeyboard,
                    $"context menu over book search releases engine keyboard gate so WASD works (off={gateOff})");

                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, true, qcWin);
                check.Expect(gateOn == 5 && gateOff == 2 && bookWin.WantsKeyboard,
                    $"closing context menu restores focused book search keyboard ownership (on={gateOn}, off={gateOff})");

                // Releasing the last owner drops the gate once; further idle syncs stay silent.
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, false, qcWin);
                SpellbookService.SyncKeyboard(ctxWin, false, radialWin, false, false, bookWin, false, qcWin);
                check.Expect(gateOff == 3 && !bookWin.WantsKeyboard && !ctxWin.WantsKeyboard && !radialWin.WantsKeyboard && !qcWin.WantsKeyboard,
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
            var snap = SnapWithCosts(MetaMagicDef.Empower);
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
                qc.MouseButton(false, 1, clickX, parentRowY, 0);
                check.Expect(qcSubId == 358 && qcCastId == 0,
                    $"Quickcast left-click on sub-spell parent opens sub-menu instead of casting master (sub={qcSubId}, cast={qcCastId})");
                qcSubId = 0;
                qc.MouseButton(true, 1, clickX, normalRowY, 0);
                qc.MouseButton(false, 1, clickX, normalRowY, 0);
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
                rad.Key(9, 0); // Tab cycles sub-page (Q/E pass through for strafing)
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

        // 18. Across-the-board metamagic rules: single-bit validation, EffectiveSpellLevel, and UsesLeftFor
        {
            byte[] singles = { 0, MetaMagicDef.Empower, MetaMagicDef.Extend, MetaMagicDef.Maximize, MetaMagicDef.Quicken, MetaMagicDef.Silent, MetaMagicDef.Still };
            string[] letters = { "", "E", "X", "M", "Q", "S", "T" };
            for (int i = 0; i < singles.Length; i++)
            {
                check.Expect(MetaMagicDef.IsValidSingle(singles[i]) && MetaMagicDef.ShortLetter(singles[i]) == letters[i],
                    $"single metamagic 0x{singles[i]:x2} is valid with badge '{letters[i]}'");
            }
            check.Expect(!MetaMagicDef.IsValidSingle((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend))
                      && !MetaMagicDef.IsValidSingle(0x3f)
                      && !MetaMagicDef.IsValidSingle(0x40)
                      && MetaMagicDef.ShortLetter((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend)) == "",
                "combined or out-of-range metamagic masks are rejected by IsValidSingle and ShortLetter");

            var snap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend | MetaMagicDef.Silent));
            snap.MetaCosts[5] = 0; // custom ruleset: Silent Spell costs +0
            check.Expect(snap.EffectiveSpellLevel(0, MetaMagicDef.Extend, MetaMagicDef.Extend) == 1,
                "cantrip (lv 0) + Extend (+1) computes effective level 1");
            check.Expect(snap.EffectiveSpellLevel(8, MetaMagicDef.Empower, MetaMagicDef.Empower) == byte.MaxValue,
                "level 8 + Empower (+2) overflows level 9 and is rejected");
            check.Expect(snap.EffectiveSpellLevel(9, MetaMagicDef.Silent, MetaMagicDef.Silent) == 9,
                "level 9 + custom +0 Silent stays valid at level 9");
            check.Expect(snap.EffectiveSpellLevel(1, MetaMagicDef.Maximize, 0x3f) == byte.MaxValue,
                "unowned Maximize feat is rejected");
            check.Expect(snap.EffectiveSpellLevel(1, MetaMagicDef.Extend, MetaMagicDef.Silent) == byte.MaxValue,
                "disallowed AllowedMeta bit is rejected");
            check.Expect(snap.EffectiveSpellLevel(1, (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), 0x3f) == byte.MaxValue,
                "combined Empower|Extend mask is rejected by EffectiveSpellLevel");
            check.Expect(snap.EffectiveSpellLevel(3, 0, 0) == 3 && snap.EffectiveSpellLevel(10, 0, 0x3f) == byte.MaxValue,
                "normal cast (meta=0) returns baseLevel in 0..9 and rejects >= 10");

            var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
            sorc.ClearLevels();
            sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
            sorc.Known[4].Add(new KnownSpellItem(358, false, 4));
            sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 0;
            sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 6;
            sorc.MinAbilityMet[3] = false; sorc.SpellsPerDayLeft[3] = 4; // CHA drained below 13!
            sorc.MinAbilityMet[5] = true; sorc.SpellsPerDayLeft[5] = 3;
            snap.Classes.Add(sorc);

            check.Expect(snap.UsesLeftFor(107, 0, 0, MetaMagicDef.Extend, 107, MetaMagicDef.Extend) == 6,
                "UsesLeftFor resolves spontaneous Extend spell to level 2 slots even when base level 1 is exhausted");
            check.Expect(snap.UsesLeftFor(107, 0, 0, MetaMagicDef.Empower, 107, MetaMagicDef.Empower) == 0,
                "UsesLeftFor returns 0 when MinAbilityMet[eff] is false even if SpellsPerDayLeft[eff] > 0");
            check.Expect(snap.UsesLeftFor(107, 0, 0, MetaMagicDef.Extend, 107, MetaMagicDef.Silent) == 0,
                "UsesLeftFor returns 0 when spell AllowedMeta forbids the requested metamagic");
            check.Expect(snap.UsesLeftFor(107, 0, 0, (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), 107, 0x3f) == 0,
                "UsesLeftFor rejects multi-bit metamagic");
            check.Expect(snap.UsesLeftFor(362, 0, 0, MetaMagicDef.Extend, masterSpellId: 358, allowedMeta: MetaMagicDef.Extend) == 3,
                "UsesLeftFor resolves spontaneous sub-spell metamagic casts via master spell and master AllowedMeta");
            check.Expect(snap.UsesLeftFor(362, 0, 0, MetaMagicDef.Extend, masterSpellId: 358, allowedMeta: MetaMagicDef.Empower) == 0,
                "UsesLeftFor rejects spontaneous sub-spell metamagic disallowed by master AllowedMeta");
        }

        // 19. SpellbookWindow for spontaneous caster: spontaneous cast flag is false (never Cleric-conversion bit 37),
        // metamagic click/drag/context-menu carry Meta, zero-uses click is blocked, and level/feat changes clear stale meta
        {
            var mmInfo = new SpellInfo
            {
                SpellId = 107,
                MasterSpellId = 107,
                Name = "Magic Missile",
                Icon = "is_magmisl",
                AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend),
                Defined = true,
            };
            var snap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend));
            var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
            sorc.ClearLevels();
            sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
            sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 0;
            sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 4;
            sorc.MinAbilityMet[3] = true; sorc.SpellsPerDayLeft[3] = 2;
            snap.Classes.Add(sorc);

            var book = new SpellbookWindow
            {
                Open = true,
                LookupSpell = id => id == 107 ? mmInfo : null,
            };
            book.Layout(1280, 720, 1f);
            var bg = new VertexBatch(body.SolidU, body.SolidV);
            var fg = new VertexBatch(small.SolidU, small.SolidV);
            var icons = new List<SpellIconQuad>();
            var excl = new HashSet<uint>();

            uint castSid = 0; byte castMeta = 255; bool castSpont = true;
            SpellContextRequest ctxReq = default; bool gotCtx = false;
            long qbPacked = 0;
            string lastSound = "";
            book.OnCast = (sid, _, _, m, sp, _) => { castSid = sid; castMeta = m; castSpont = sp; };
            book.OnContextMenu = (_, _, req) => { gotCtx = true; ctxReq = req; };
            book.OnDropQuickbar = (_, _, p) => { qbPacked = p; return true; };
            book.OnSound = s => lastSound = s;

            // Select Level 2 pill
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            float lvPillY = book.Y + 84f + 15f;
            float lvCellW = (book.W - 16f - 4f * 9f) / 10f;
            float lv2X = book.X + 8f + 2f * (lvCellW + 4f) + lvCellW * 0.5f;
            book.MouseButton(true, 1, lv2X, lvPillY);
            book.MouseButton(false, 1, lv2X, lvPillY);
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);

            // Click Extend (+1) pill in metamagic bar (row 5: title 26+4 + class 24+4 + search 22+4 + level 30+4 = +118px)
            float metaY = book.Y + 118f + 11f;
            float normW = UiText.Measure(small, "Normal") + 12f;
            float empW = UiText.Measure(small, "Empower +2") + 12f;
            float extW = UiText.Measure(small, "Extend +1") + 12f;
            float extX = book.X + 8f + normW + 4f + empW + 4f + extW * 0.5f;
            book.MouseButton(true, 1, extX, metaY);
            book.MouseButton(false, 1, extX, metaY);
            check.Expect(book.SelectedMeta == MetaMagicDef.Extend,
                $"clicking Extend pill selects Extend metamagic (got 0x{book.SelectedMeta:x2})");

            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);

            // Click Magic Missile (Extended) row -> OnCast receives spontaneous=false and Meta=Extend
            float rowX = book.X + book.W * 0.35f;
            float rowY = book.Y + 26f + 4f + 24f + 4f + 22f + 4f + 30f + 4f + 22f + 6f + 22f + 14f;
            book.MouseButton(true, 1, rowX, rowY);
            book.MouseButton(false, 1, rowX, rowY);
            check.Expect(castSid == 107 && castMeta == MetaMagicDef.Extend && !castSpont,
                $"Sorcerer Spellbook click casts with Meta=Extend and spontaneous=false (sid={castSid}, meta={castMeta}, sp={castSpont})");

            // Right-click Magic Missile (Extended) row -> context request also carries spontaneous=false and Meta=Extend
            book.MouseButton(true, 3, rowX, rowY);
            book.MouseButton(false, 3, rowX, rowY);
            check.Expect(gotCtx && ctxReq.SpellId == 107 && ctxReq.Meta == MetaMagicDef.Extend && !ctxReq.Spontaneous,
                $"Sorcerer Spellbook context menu carries Meta=Extend and spontaneous=false (got={gotCtx}, meta={ctxReq.Meta}, sp={ctxReq.Spontaneous})");

            // Drag Magic Missile (Extended) row to quickbar -> packed ID has Meta=Extend and spontaneous=false
            book.MouseButton(true, 1, rowX, rowY);
            book.MouseMove(rowX + 20f, 700f);
            book.MouseButton(false, 1, rowX + 20f, 700f);
            RustHost.SpellUnpackId(qbPacked, out ushort qSid, out _, out _, out byte qMeta, out bool qSpont);
            check.Expect(qSid == 107 && qMeta == MetaMagicDef.Extend && !qSpont,
                $"Sorcerer Spellbook drag packs Meta=Extend and spontaneous=false (sid={qSid}, meta={qMeta}, sp={qSpont})");

            // Select Level 3 + Empower (+2), then switch to Level 1 -> SelectedMeta resets to 0 because 1 < cost 2
            float lv3X = book.X + 8f + 3f * (lvCellW + 4f) + lvCellW * 0.5f;
            float empX = book.X + 8f + normW + 4f + empW * 0.5f;
            float lv1X = book.X + 8f + 1f * (lvCellW + 4f) + lvCellW * 0.5f;
            book.MouseButton(true, 1, lv3X, lvPillY);
            book.MouseButton(false, 1, lv3X, lvPillY);
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            book.MouseButton(true, 1, empX, metaY);
            book.MouseButton(false, 1, empX, metaY);
            check.Expect(book.SelectedMeta == MetaMagicDef.Empower, "selected Empower at level 3");
            book.MouseButton(true, 1, lv1X, lvPillY);
            book.MouseButton(false, 1, lv1X, lvPillY);
            check.Expect(book.SelectedMeta == 0, $"switching to level 1 (< Empower cost 2) clears SelectedMeta (got 0x{book.SelectedMeta:x2})");

            // Level 1 has 0 casts left -> clicking Magic Missile plays gui_empty and does not invoke OnCast
            castSid = 0; lastSound = "";
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            book.MouseButton(true, 1, rowX, rowY);
            book.MouseButton(false, 1, rowX, rowY);
            check.Expect(castSid == 0 && lastSound == "gui_empty",
                $"clicking Sorcerer spell with 0 casts left plays gui_empty without casting (sid={castSid}, snd='{lastSound}')");

            // Losing a metamagic feat resets stale SelectedMeta on Draw
            book.MouseButton(true, 1, lv2X, lvPillY);
            book.MouseButton(false, 1, lv2X, lvPillY);
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            book.MouseButton(true, 1, extX, metaY);
            book.MouseButton(false, 1, extX, metaY);
            check.Expect(book.SelectedMeta == MetaMagicDef.Extend, "re-selected Extend before feat removal");
            snap.OwnedMetaMask = 0;
            bg.Clear(); fg.Clear(); icons.Clear();
            book.Draw(snap, excl, null, bg, fg, body, small, icons);
            check.Expect(book.SelectedMeta == 0, "Draw clears SelectedMeta when the character no longer owns the feat");
        }

        // 20. QuickcastWindow spontaneous metamagic bar, effective-level projection, sub-spell+meta, compact badges,
        // prepared-only bar hiding, and zero-alloc Draw
        {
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

                var mmInfo = new SpellInfo
                {
                    SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", Icon = "is_magmisl",
                    TargetType = 2, Hostile = true, AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true,
                };
                var subMissile = new SpellInfo
                {
                    SpellId = 362, MasterSpellId = 358, Name = "Shadow Conjuration: Magic Missile",
                    TargetType = 2, Hostile = true, Defined = true,
                };
                var shadowInfo = new SpellInfo
                {
                    SpellId = 358, MasterSpellId = 358, Name = "Shadow Conjuration", Icon = "is_shadconj",
                    TargetType = 1, Hostile = false, AllowedMeta = MetaMagicDef.Extend, Defined = true,
                    SubSpells = new uint[] { 362 },
                };
                SpellInfo? QcLookup(uint id) => id switch { 107 => mmInfo, 358 => shadowInfo, 362 => subMissile, _ => null };

                var snap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend));
                var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
                sorc.ClearLevels();
                sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
                sorc.Known[2].Add(new KnownSpellItem(358, false, 2));
                sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 0; // exhausted at lv 1!
                sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 5;
                sorc.MinAbilityMet[3] = true; sorc.SpellsPerDayLeft[3] = 4;
                snap.Classes.Add(sorc);
                snap.ReadySpells.Add(new ReadySpellEntry(107, 0, 9, 1, 0, 0, false, 0, mmInfo));
                snap.ReadySpells.Add(new ReadySpellEntry(358, 0, 9, 2, 0, 0, false, 5, shadowInfo));

                var qc = new QuickcastWindow { Open = true, LookupSpell = QcLookup };
                ReadySpellEntry castEntry = default; bool didCast = false;
                ReadySpellEntry subEntry = default; bool didSub = false;
                qc.OnCast = (e, _) => { didCast = true; castEntry = e; };
                qc.OnSubSpellMenu = (_, _, e, _) => { didSub = true; subEntry = e; };
                qc.Layout(1280, 720, 1f);
                var qBg = new VertexBatch(body.SolidU, body.SolidV);
                var qFg = new VertexBatch(small.SolidU, small.SolidV);
                var qIcons = new List<SpellIconQuad>();
                var excl = new HashSet<uint>();

                // Initial draw at Norm (ActiveMeta=0): click Extend pill in metamagic bar (top of locked window at Y + 6px)
                qc.Draw(snap, excl, null, qBg, qFg, body, small, qIcons);
                bool useShort = UiText.Measure(small, "Norm") + 8f + 3f + UiText.Measure(small, "Emp") + 8f + 3f
                              + UiText.Measure(small, "Ext") + 8f + 3f + UiText.Measure(small, "All") + 8f > qc.W - 12f;
                float pillPad = useShort ? 6f : 8f;
                float normW = UiText.Measure(small, useShort ? "N" : "Norm") + pillPad;
                float empW = UiText.Measure(small, useShort ? "E" : "Emp") + pillPad;
                float extW = UiText.Measure(small, useShort ? "X" : "Ext") + pillPad;
                float barY = qc.Y + 6f + 9f;
                float extX = qc.X + 6f + normW + 3f + empW + 3f + extW * 0.5f;
                qc.MouseButton(true, 1, extX, barY, 0);
                check.Expect(qc.ActiveMeta == MetaMagicDef.Extend,
                    $"clicking Quickcast metamagic bar switches ActiveMeta to Extend (got 0x{qc.ActiveMeta:x2})");

                // Redraw in Extend mode: Level 3 has Shadow Conjuration (Ext, 4 uses); Level 2 has Magic Missile (Ext, 5 uses)
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap, excl, null, qBg, qFg, body, small, qIcons);
                float bodyTop = qc.Y + 6f + 19f + 4f; // pad + metaBarH + gap
                float row1Y = bodyTop + 4f + 18f + 2f + 12f; // Lv 3 header + Shadow Conjuration (Ext)
                float row2Y = row1Y + 24f + 2f + 4f + 18f + 2f; // Lv 2 header + Magic Missile (Ext)
                qc.MouseButton(true, 1, qc.X + 40f, row1Y, 0);
                qc.MouseButton(false, 1, qc.X + 40f, row1Y, 0);
                check.Expect(didSub && !didCast && subEntry.SpellId == 358 && subEntry.Meta == MetaMagicDef.Extend
                          && subEntry.SpellLevel == 3 && subEntry.UsesLeft == 4 && !subEntry.Spontaneous,
                    $"Quickcast Extend mode opens sub-spell menu for Shadow Conjuration at Lv 3 with 4 uses (sub={didSub}, sid={subEntry.SpellId}, meta={subEntry.Meta}, lv={subEntry.SpellLevel}, uses={subEntry.UsesLeft})");

                didSub = false; didCast = false;
                qc.MouseButton(true, 1, qc.X + 40f, row2Y, 0);
                qc.MouseButton(false, 1, qc.X + 40f, row2Y, 0);
                check.Expect(didCast && !didSub && castEntry.SpellId == 107 && castEntry.Meta == MetaMagicDef.Extend
                          && castEntry.SpellLevel == 2 && castEntry.UsesLeft == 5 && !castEntry.Spontaneous,
                    $"Quickcast Extend mode projects Magic Missile (base lv1=0 uses) to Lv 2 with 5 uses and casts cleanly (cast={didCast}, sid={castEntry.SpellId}, meta={castEntry.Meta}, lv={castEntry.SpellLevel}, uses={castEntry.UsesLeft})");

                // Empower mode: Shadow Conjuration disallowed (AllowedMeta=Extend only), Magic Missile appears at Lv 3 with 4 uses
                didCast = false; didSub = false;
                qc.ActiveMeta = MetaMagicDef.Empower;
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap, excl, null, qBg, qFg, body, small, qIcons);
                qc.MouseButton(true, 1, qc.X + 40f, row1Y, 0);
                qc.MouseButton(false, 1, qc.X + 40f, row1Y, 0);
                check.Expect(didCast && castEntry.SpellId == 107 && castEntry.Meta == MetaMagicDef.Empower && castEntry.SpellLevel == 3 && castEntry.UsesLeft == 4,
                    $"Quickcast Empower mode filters disallowed Shadow Conjuration and shows Empowered Magic Missile at Lv 3 (sid={castEntry.SpellId}, meta={castEntry.Meta}, lv={castEntry.SpellLevel})");

                // Compact Icon Grid + MetaAll mode: zero-alloc steady-state Draw and renders badges without error
                SpellbookKnobs.QuickcastCompact.Set(true);
                qc.ActiveMeta = QuickcastWindow.MetaAll;
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap, excl, null, qBg, qFg, body, small, qIcons);
                int iconCountAll = qIcons.Count; // Shadow(lv2) + MM Ext(lv2) + Shadow Ext(lv3) + MM Emp(lv3) = 4 icons
                AllocMark b0 = AllocMark.Start();
                for (int i = 0; i < 64; i++)
                {
                    qBg.Clear(); qFg.Clear(); qIcons.Clear();
                    qc.Draw(snap, excl, null, qBg, qFg, body, small, qIcons);
                }
                long qcAlloc = b0.Delta();
                check.Expect(iconCountAll == 4 && qcAlloc == 0,
                    $"Quickcast Compact MetaAll emits all 4 valid variants (got {iconCountAll}) and allocates 0 bytes over 64 draws ({qcAlloc} bytes)");

                // Hiding the extended Magic Missile leaves its plain and empowered forms; an entry from before there
                // were forms (the bare spell ID) hides them all.
                int IconsWith(HashSet<uint> hiddenSet)
                {
                    qBg.Clear(); qFg.Clear(); qIcons.Clear();
                    qc.Draw(snap, hiddenSet, null, qBg, qFg, body, small, qIcons);
                    return qIcons.Count;
                }
                var forms = new HashSet<uint>();
                SpellbookStore.ToggleExclusion(forms, 107, MetaMagicDef.Extend, whole: false);
                check.Expect(IconsWith(forms) == 3 && SpellbookStore.IsExcluded(forms, 107, MetaMagicDef.Extend)
                          && !SpellbookStore.IsExcluded(forms, 107, 0) && !SpellbookStore.IsExcluded(forms, 107, MetaMagicDef.Empower),
                    $"hiding one metamagic form leaves the spell's other forms in Quickcast (icons={qIcons.Count})");
                var menu = new List<CascadeItem>();
                SpellbookService.AddExclusionItems(menu, forms, 107, MetaMagicDef.Extend, snap.OwnedMetaMask);
                SpellbookService.AddExclusionItems(menu, forms, 107, 0, snap.OwnedMetaMask);
                SpellbookService.AddExclusionItems(menu, forms, 107, 0, 0);
                check.Expect(menu.Count == 5 && menu[0].Label == "Show in Quickcast" && menu[1].Label == "Hide All Versions from Quickcast"
                          && menu[2].Label == "Hide from Quickcast" && menu[4].Tag is "exclude_all",
                    $"the spell menu names the clicked form, and offers every form only with metamagic ({menu.Count})");
                SpellbookStore.ToggleExclusion(forms, 107, MetaMagicDef.Extend, whole: true);
                check.Expect(IconsWith(forms) == 2 && forms.SetEquals(new uint[] { 107 }), $"hiding every version stores the bare spell ID (icons={qIcons.Count})");
                SpellbookStore.ToggleExclusion(forms, 107, MetaMagicDef.Extend, whole: false);
                check.Expect(IconsWith(forms) == 3 && !SpellbookStore.IsExcluded(forms, 107, MetaMagicDef.Extend) && SpellbookStore.IsExcluded(forms, 107, 0),
                    $"showing one form of a wholly hidden spell keeps the others hidden (icons={qIcons.Count})");

                // Prepared-only caster hides metamagic bar and resets ActiveMeta to 0
                var wizSnap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
                var wiz = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
                wiz.ClearLevels();
                wizSnap.Classes.Add(wiz);
                wizSnap.ReadySpells.Add(new ReadySpellEntry(107, 0, 10, 3, 0, MetaMagicDef.Empower, false, 2, mmInfo));
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(wizSnap, excl, null, qBg, qFg, body, small, qIcons);
                check.Expect(qc.ActiveMeta == 0 && qIcons.Count == 1,
                    $"prepared-only caster resets Quickcast ActiveMeta to 0 and draws memorized Empower spell cleanly (meta={qc.ActiveMeta}, icons={qIcons.Count})");
            }
            finally
            {
                SpellbookKnobs.QuickcastCompact.Set(savedCompact);
                SpellbookKnobs.QuickcastLocked.Set(savedLocked);
                SpellbookKnobs.QuickcastReadyOnly.Set(savedReadyOnly);
                SpellbookKnobs.QuickcastContext.Set(savedCtx);
            }
        }

        // 21. SpellRadialWindow spontaneous metamagic: sub-menu header/cast, AllowedMeta guard, SetWedgeMeta,
        // and CloneProfileFrom metamagic validation (keeps valid, strips overflowing/disallowed/multi-bit)
        {
            var savedProf3 = SpellbookKnobs.RadialProfiles.Pairs;
            var savedPages3 = SpellbookKnobs.RadialPages.Pairs;
            try
            {
                var mmInfo = new SpellInfo { SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true };
                var tsInfo = new SpellInfo { SpellId = 184, MasterSpellId = 184, Name = "Time Stop", AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true };
                var subMissile = new SpellInfo { SpellId = 362, MasterSpellId = 358, Name = "Shadow Conjuration: Magic Missile", Defined = true };
                var shadowInfo = new SpellInfo
                {
                    SpellId = 358, MasterSpellId = 358, Name = "Shadow Conjuration", AllowedMeta = MetaMagicDef.Extend,
                    Defined = true, SubSpells = new uint[] { 362 },
                };
                SpellInfo? RadLookup(uint id) => id switch { 107 => mmInfo, 184 => tsInfo, 358 => shadowInfo, 362 => subMissile, _ => null };

                string charKey = "selfcheck_sorc_rad";
                var snap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), charKey);
                var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
                sorc.ClearLevels();
                sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
                sorc.Known[4].Add(new KnownSpellItem(358, false, 4));
                sorc.Known[9].Add(new KnownSpellItem(184, false, 9));
                sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 6;
                sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 5;
                sorc.MinAbilityMet[4] = true; sorc.SpellsPerDayLeft[4] = 4;
                sorc.MinAbilityMet[5] = true; sorc.SpellsPerDayLeft[5] = 3;
                sorc.MinAbilityMet[9] = true; sorc.SpellsPerDayLeft[9] = 2;
                snap.Classes.Add(sorc);

                var rad = new SpellRadialWindow { LookupSpell = RadLookup };
                uint castId = 0; byte castMeta = 255; string snd = "";
                rad.OnCast = (sid, _, _, meta, _) => { castId = sid; castMeta = meta; };
                rad.OnSound = s => snd = s;

                rad.AssignWedge(charKey, 0, 0, 358, 0, 0, MetaMagicDef.Extend);  // valid Extend on Shadow Conjuration
                rad.AssignWedge(charKey, 0, 1, 358, 0, 0, MetaMagicDef.Empower); // disallowed Empower on Shadow Conjuration
                rad.OpenAt(640f, 360f, 1280, 720, charKey);
                var rBg = new VertexBatch(body.SolidU, body.SolidV);
                var rFg = new VertexBatch(small.SolidU, small.SolidV);
                rad.Draw(snap, null, rBg, rFg, body, small, new List<SpellIconQuad>());

                // Wedge 1 (disallowed Empower) has 0 uses and refuses to open sub-menu
                rad.Key('2', 0);
                check.Expect(rad.Open && !rad.InSubMenu && snd == "gui_empty",
                    $"radial rejects disallowed spontaneous metamagic on wedge 1 (inSub={rad.InSubMenu}, snd='{snd}')");

                // SetWedgeMeta fixes wedge 1 to Extend, TryGetWedge reflects it
                rad.SetWedgeMeta(charKey, 0, 1, MetaMagicDef.Extend);
                bool gotWedge = rad.TryGetWedge(charKey, 0, 1, out uint wSid, out _, out _, out byte wMeta);
                check.Expect(gotWedge && wSid == 358 && wMeta == MetaMagicDef.Extend,
                    $"SetWedgeMeta updates wedge meta in place (got={gotWedge}, sid={wSid}, meta={wMeta})");

                // Wedge 0 (Extended Shadow Conjuration) enters sub-menu with '(Ext)' header and casts sub-spell 362 with Extend
                rad.Key('1', 0);
                check.Expect(rad.InSubMenu && rad.SubParentName == "Shadow Conjuration (Ext)",
                    $"radial sub-menu header includes metamagic tag ('{rad.SubParentName}')");
                rad.Key('1', 0);
                check.Expect(!rad.Open && castId == 362 && castMeta == MetaMagicDef.Extend,
                    $"radial sub-spell cast preserves spontaneous Extend metamagic (id={castId}, meta={castMeta})");

                // CloneProfileFrom validates metamagic: keeps valid Extend, strips level-overflow, disallowed, and multi-bit
                string cSrc = "selfcheck_meta_clone" + PlayerIdentity.Sep + "SrcSorc";
                string cDst = "selfcheck_meta_clone" + PlayerIdentity.Sep + "DstSorc";
                ReadOnlySpan<CxRadialSlotEntry> srcSlots = stackalloc CxRadialSlotEntry[]
                {
                    new() { Page = 0, Wedge = 0, SpellId = 107, ClassIdx = 1, Meta = MetaMagicDef.Extend }, // keep (1+1=2 <= 9)
                    new() { Page = 0, Wedge = 1, SpellId = 184, ClassIdx = 1, Meta = MetaMagicDef.Empower }, // strip (9+2=11 > 9)
                    new() { Page = 0, Wedge = 2, SpellId = 358, ClassIdx = 1, Meta = MetaMagicDef.Empower }, // strip (disallowed)
                    new() { Page = 0, Wedge = 3, SpellId = 107, ClassIdx = 1, Meta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend) }, // strip (multi-bit)
                };
                SpellbookStore.SaveRadialProfile(cSrc, "sorc", srcSlots, SpellbookStore.DefaultPageNames);
                snap.CharacterKey = cDst;
                rad.CloneProfileFrom(cDst, SpellbookStore.IdentityKey(cSrc), "sorc", "SrcSorc", snap,
                    out int copied, out int missing, out int unknown);
                Span<CxRadialSlotEntry> cloned = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
                int nCloned = SpellbookStore.LoadRadialProfile(cDst, rad.ActiveProfile, cloned, new string[SpellbookStore.MaxRadialPages]);
                check.Expect(copied == 4 && missing == 0 && unknown == 0 && nCloned == 4
                          && cloned[0].Meta == MetaMagicDef.Extend
                          && cloned[1].Meta == 0
                          && cloned[2].Meta == 0
                          && cloned[3].Meta == 0,
                    $"CloneProfileFrom keeps valid spontaneous metamagic and strips overflow/disallowed/multi-bit (copied={copied}, m0={cloned[0].Meta}, m1={cloned[1].Meta}, m2={cloned[2].Meta}, m3={cloned[3].Meta})");
            }
            finally
            {
                SpellbookKnobs.RadialProfiles.Replace(savedProf3);
                SpellbookKnobs.RadialPages.Replace(savedPages3);
            }
        }

        // 22. SpellbookService spontaneous metamagic menu builders (radial assignment, wedge metamagic, cast-with-metamagic)
        {
            var mmInfo = new SpellInfo { SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true };
            var subMissile = new SpellInfo { SpellId = 362, MasterSpellId = 358, Name = "Shadow Conjuration: Magic Missile", Defined = true };
            var shadowInfo = new SpellInfo
            {
                SpellId = 358, MasterSpellId = 358, Name = "Shadow Conjuration", AllowedMeta = MetaMagicDef.Extend,
                Defined = true, SubSpells = new uint[] { 362 },
            };
            SpellInfo? MenuLookup(uint id) => id switch { 107 => mmInfo, 358 => shadowInfo, 362 => subMissile, _ => null };

            var snap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend));
            var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
            sorc.ClearLevels();
            sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
            sorc.Known[4].Add(new KnownSpellItem(358, false, 4));
            sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 6;
            sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 5;
            sorc.MinAbilityMet[3] = true; sorc.SpellsPerDayLeft[3] = 4;
            sorc.MinAbilityMet[4] = true; sorc.SpellsPerDayLeft[4] = 4;
            sorc.MinAbilityMet[5] = true; sorc.SpellsPerDayLeft[5] = 3;
            snap.Classes.Add(sorc);

            CascadeItem[] roots = SpellbookService.BuildAssignLevelItems(snap, MenuLookup, 0, 0);
            bool hasEmpRoot = false, hasExtRoot = false;
            for (int i = 0; i < roots.Length; i++)
            {
                if (roots[i].Tag is SpellbookService.RadialMetaRootTag metaRoot)
                {
                    if (metaRoot.Meta == MetaMagicDef.Empower) hasEmpRoot = true;
                    if (metaRoot.Meta == MetaMagicDef.Extend) hasExtRoot = true;
                }
            }
            check.Expect(hasEmpRoot && hasExtRoot,
                $"radial Assign Spell root lists spontaneous Empower and Extend menus (emp={hasEmpRoot}, ext={hasExtRoot})");

            CascadeItem[] extLevels = SpellbookService.BuildAssignMetaLevelItems(snap, MenuLookup, 0, 0, MetaMagicDef.Extend);
            check.Expect(extLevels.Length == 2
                      && extLevels[0].Tag is SpellbookService.RadialMetaLevelTag ml0 && ml0.EffectiveLevel == 2 && extLevels[0].Count == "5"
                      && extLevels[1].Tag is SpellbookService.RadialMetaLevelTag ml1 && ml1.EffectiveLevel == 5 && extLevels[1].Count == "3",
                $"radial Extend level list maps base lv 1->2 (5 uses) and lv 4->5 (3 uses) (count={extLevels.Length})");

            CascadeItem[] extLv5 = SpellbookService.BuildAssignMetaSpellsForLevel(snap, MenuLookup, 0, 0, MetaMagicDef.Extend, 5);
            check.Expect(extLv5.Length == 1 && extLv5[0].Tag is SpellbookService.RadialAssignSubRootTag sr && sr.SpellId == 358 && sr.Meta == MetaMagicDef.Extend,
                "radial Extend Level 5 lists Shadow Conjuration (Ext) with sub-spell cascade");
            if (extLv5.Length == 1 && extLv5[0].Tag is SpellbookService.RadialAssignSubRootTag subRoot)
            {
                CascadeItem[] subItems = SpellbookService.BuildAssignSubSpells(MenuLookup, subRoot);
                check.Expect(subItems.Length == 2
                          && subItems[0].Tag is SpellbookService.RadialAssignTag parentTag && parentTag.SpellId == 358 && parentTag.Meta == MetaMagicDef.Extend
                          && subItems[1].Tag is SpellbookService.RadialAssignTag childTag && childTag.SpellId == 362 && childTag.Meta == MetaMagicDef.Extend,
                    "radial Extend sub-spell cascade assigns both parent sub-menu and individual sub-spell with Meta=Extend");
            }

            CascadeItem[] wedgeMeta = SpellbookService.BuildWedgeMetaItems(snap, MenuLookup, 0, 0, 358, 0, 0, MetaMagicDef.Extend);
            check.Expect(wedgeMeta.Length == 2 && wedgeMeta[0].Label == "Normal" && wedgeMeta[1].Label.StartsWith("• Extend", StringComparison.Ordinal),
                $"radial wedge Metamagic menu marks active Extend and excludes disallowed Empower (len={wedgeMeta.Length})");

            CascadeItem[] castMetaShadow = SpellbookService.BuildSpontaneousMetaCastItems(snap, MenuLookup, shadowInfo, 0, 0, fromQuickcast: true);
            CascadeItem[] castMetaMm = SpellbookService.BuildSpontaneousMetaCastItems(snap, MenuLookup, mmInfo, 0, 0, fromQuickcast: true);
            check.Expect(castMetaShadow.Length == 1 && castMetaShadow[0].Tag is SpellbookService.MetaSubSpellCastRootTag msr && msr.Meta == MetaMagicDef.Extend && msr.UsesLeft == 3
                      && castMetaMm.Length == 2 && castMetaMm[0].Tag is SpellbookService.MetaCastTag mc0 && mc0.Meta == MetaMagicDef.Empower
                      && castMetaMm[1].Tag is SpellbookService.MetaCastTag mc1 && mc1.Meta == MetaMagicDef.Extend,
                $"Cast with Metamagic builds sub-spell cascade for Shadow Conjuration and direct casts for Magic Missile (shadow={castMetaShadow.Length}, mm={castMetaMm.Length})");

            // Prepared-only caster omits spontaneous metamagic roots in Assign Spell
            var wizSnap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
            var wiz = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
            wiz.ClearLevels();
            wiz.Known[1].Add(new KnownSpellItem(107, false, 1));
            wizSnap.Classes.Add(wiz);
            CascadeItem[] wizRoots = SpellbookService.BuildAssignLevelItems(wizSnap, MenuLookup, 0, 0);
            bool wizHasMetaRoot = false;
            for (int i = 0; i < wizRoots.Length; i++)
                if (wizRoots[i].Tag is SpellbookService.RadialMetaRootTag) wizHasMetaRoot = true;
            check.Expect(!wizHasMetaRoot, "prepared-only caster omits spontaneous metamagic roots from radial Assign Spell");
        }

        // 23. Sub-spell & Quickcast drag-and-drop: Quickcast drag-to-quickbar, sub-spell parent drop picker routing,
        // CtxMenu draggable tag extraction, and SpellbookWindow memorized sub-spell click + drop
        {
            var mmInfo = new SpellInfo
            {
                SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", Icon = "is_magmisl",
                AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true,
            };
            var subDark = new SpellInfo { SpellId = 359, MasterSpellId = 358, Name = "Shadow Conjuration: Darkness", Icon = "is_darknes", Defined = true };
            var subMm = new SpellInfo { SpellId = 362, MasterSpellId = 358, Name = "Shadow Conjuration: Magic Missile", Icon = "is_magmisl", Defined = true };
            var shadowInfo = new SpellInfo
            {
                SpellId = 358, MasterSpellId = 358, Name = "Shadow Conjuration", Icon = "is_shadconj",
                AllowedMeta = (byte)(MetaMagicDef.Empower | MetaMagicDef.Extend), Defined = true,
                SubSpells = new uint[] { 359, 362 },
            };
            SpellInfo? DragLookup(uint id) => id switch { 107 => mmInfo, 358 => shadowInfo, 359 => subDark, 362 => subMm, _ => null };

            // 23a. RouteQuickbarDrop assigns direct spells/sub-spells immediately and routes sub-spell parents to picker
            long directPacked = 0; int directSlot = -1;
            int pickSlot = -1; uint pickParent = 0; byte pickMeta = 0;
            long packedNormal = RustHost.SpellPackId(107, 0, 0, MetaMagicDef.Extend, false);
            long packedSub = RustHost.SpellPackId(362, 0, 0, MetaMagicDef.Extend, false);
            long packedParent = RustHost.SpellPackId(358, 0, 0, MetaMagicDef.Extend, false);

            bool okMiss = SpellbookService.RouteQuickbarDrop(DragLookup, -1, packedParent,
                (s, p) => { directSlot = s; directPacked = p; },
                (s, info, _, _, m) => { pickSlot = s; pickParent = info.SpellId; pickMeta = m; });
            check.Expect(!okMiss && directSlot == -1 && pickSlot == -1,
                "RouteQuickbarDrop returns false when dropped outside any quickbar slot");

            bool okDirect = SpellbookService.RouteQuickbarDrop(DragLookup, 3, packedNormal,
                (s, p) => { directSlot = s; directPacked = p; },
                (s, info, _, _, m) => { pickSlot = s; pickParent = info.SpellId; pickMeta = m; });
            check.Expect(okDirect && directSlot == 3 && directPacked == packedNormal && pickSlot == -1,
                "RouteQuickbarDrop assigns normal metamagic spell directly to quickbar slot");

            directSlot = -1; directPacked = 0;
            bool okSubDirect = SpellbookService.RouteQuickbarDrop(DragLookup, 5, packedSub,
                (s, p) => { directSlot = s; directPacked = p; },
                (s, info, _, _, m) => { pickSlot = s; pickParent = info.SpellId; pickMeta = m; });
            check.Expect(okSubDirect && directSlot == 5 && directPacked == packedSub && pickSlot == -1,
                "RouteQuickbarDrop assigns concrete sub-spell directly to quickbar slot");

            directSlot = -1;
            bool okParent = SpellbookService.RouteQuickbarDrop(DragLookup, 7, packedParent,
                (s, p) => { directSlot = s; directPacked = p; },
                (s, info, _, _, m) => { pickSlot = s; pickParent = info.SpellId; pickMeta = m; });
            check.Expect(okParent && directSlot == -1 && pickSlot == 7 && pickParent == 358 && pickMeta == MetaMagicDef.Extend,
                $"RouteQuickbarDrop routes sub-spell parent to sub-spell picker instead of collapsing to sub-spell 0 (slot={pickSlot}, parent={pickParent}, meta={pickMeta})");

            // 23b. BuildQuickbarSubSpellItems keeps all sub-spells enabled even at 0 casts left and carries metamagic
            var emptySnap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Extend };
            CascadeItem[] qbSubs = SpellbookService.BuildQuickbarSubSpellItems(emptySnap, DragLookup, 7, shadowInfo, 0, 0, MetaMagicDef.Extend);
            check.Expect(qbSubs.Length == 2
                      && !qbSubs[0].Disabled && !qbSubs[1].Disabled
                      && qbSubs[1].Label == "Shadow Conjuration: Magic Missile (Ext)"
                      && qbSubs[1].Tag is SpellbookService.QuickbarSubAssignTag qat && qat.Slot == 7 && qat.SubSpellId == 362 && qat.Meta == MetaMagicDef.Extend,
                $"BuildQuickbarSubSpellItems builds enabled metamagic sub-spell items for quickbar assignment (len={qbSubs.Length})");

            // 23c. TryExtractDraggableSpell extracts sub-spells & metamagic spells from CtxMenu tags and ignores non-spells
            bool exSub = SpellbookService.TryExtractDraggableSpell(
                new SpellbookService.SubSpellCastTag(362, 358, 0, 0, MetaMagicDef.Extend, false, false, true),
                DragLookup, out uint exSid, out _, out _, out byte exMeta, out string exIcon);
            bool exMetaCast = SpellbookService.TryExtractDraggableSpell(
                new SpellbookService.MetaCastTag(107, 0, 0, MetaMagicDef.Empower, true),
                DragLookup, out uint exSid2, out _, out _, out byte exMeta2, out _);
            bool exNonSpell = SpellbookService.TryExtractDraggableSpell("cast", DragLookup, out _, out _, out _, out _, out _);
            check.Expect(exSub && exSid == 362 && exMeta == MetaMagicDef.Extend && exIcon == "is_magmisl"
                      && exMetaCast && exSid2 == 107 && exMeta2 == MetaMagicDef.Empower
                      && !exNonSpell,
                "TryExtractDraggableSpell extracts sub-spell and metamagic cast rows from CtxMenu and rejects non-spell items");

            // 23d. QuickcastWindow drag-to-quickbar drags spell/sub-spell with metamagic icon, passes motion outside, and drops without casting
            bool savedCompact2 = SpellbookKnobs.QuickcastCompact.V;
            bool savedLocked2 = SpellbookKnobs.QuickcastLocked.V;
            bool savedReadyOnly2 = SpellbookKnobs.QuickcastReadyOnly.V;
            string savedCtx2 = SpellbookKnobs.QuickcastContext.V;
            try
            {
                SpellbookKnobs.QuickcastCompact.Set(false);
                SpellbookKnobs.QuickcastLocked.Set(true);
                SpellbookKnobs.QuickcastReadyOnly.Set(true);
                SpellbookKnobs.QuickcastContext.Set(SpellbookKnobs.ContextOff);

                var qSnap = SnapWithCosts(MetaMagicDef.Extend);
                var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
                sorc.ClearLevels();
                sorc.Known[2].Add(new KnownSpellItem(358, false, 2));
                sorc.MinAbilityMet[2] = true; sorc.SpellsPerDayLeft[2] = 4;
                sorc.MinAbilityMet[3] = true; sorc.SpellsPerDayLeft[3] = 3;
                qSnap.Classes.Add(sorc);
                qSnap.ReadySpells.Add(new ReadySpellEntry(358, 0, 9, 2, 0, 0, false, 4, shadowInfo));

                var qc = new QuickcastWindow { Open = true, LookupSpell = DragLookup, ActiveMeta = MetaMagicDef.Extend };
                int castCount = 0, subCount = 0;
                long qcDropped = 0;
                qc.OnCast = (_, _) => castCount++;
                qc.OnSubSpellMenu = (_, _, _, _) => subCount++;
                qc.OnDropQuickbar = (_, _, p) => { qcDropped = p; return true; };
                qc.Layout(1280, 720, 1f);
                var qBg = new VertexBatch(body.SolidU, body.SolidV);
                var qFg = new VertexBatch(small.SolidU, small.SolidV);
                qc.Draw(qSnap, new HashSet<uint>(), null, qBg, qFg, body, small, new List<SpellIconQuad>());

                float rowX = qc.X + 40f;
                float rowY = qc.Y + 6f + 19f + 4f + 4f + 18f + 2f + 12f;
                qc.MouseButton(true, 1, rowX, rowY, 0);
                bool inMove = qc.MouseMove(rowX + 12f, rowY + 12f);
                bool outMove = qc.MouseMove(100f, 700f);
                bool hasQcDrag = qc.DragIcon(out SpellIconQuad qcQuad);
                qc.MouseButton(false, 1, 100f, 700f, 0);
                RustHost.SpellUnpackId(qcDropped, out ushort qcSid, out _, out _, out byte qcMeta, out bool qcSp);
                check.Expect(inMove && !outMove && hasQcDrag && qcQuad.ResRef == "is_shadconj" && qcQuad.Meta == MetaMagicDef.Extend
                          && qcSid == 358 && qcMeta == MetaMagicDef.Extend && !qcSp && castCount == 0 && subCount == 0,
                    $"Quickcast drag tracks icon+meta outside window and drops onto quickbar without casting (in={inMove}, out={outMove}, drag={hasQcDrag}, sid={qcSid}, meta={qcMeta}, cast={castCount}, sub={subCount})");

                // Escape cancels an active Quickcast spell drag
                qcDropped = 0;
                qc.MouseButton(true, 1, rowX, rowY, 0);
                qc.MouseMove(100f, 700f);
                bool escTook = qc.Key(0x1B, 0); // not-an-offset: SDLK_ESCAPE
                qc.MouseButton(false, 1, 100f, 700f, 0);
                check.Expect(escTook && !qc.DragIcon(out _) && qcDropped == 0 && subCount == 0,
                    "Escape cancels an active Quickcast spell drag cleanly");
            }
            finally
            {
                SpellbookKnobs.QuickcastCompact.Set(savedCompact2);
                SpellbookKnobs.QuickcastLocked.Set(savedLocked2);
                SpellbookKnobs.QuickcastReadyOnly.Set(savedReadyOnly2);
                SpellbookKnobs.QuickcastContext.Set(savedCtx2);
            }

            // 23e. SpellbookWindow memorized sub-spell slot: click opens sub-spell cast menu, drag-drop to quickbar does not unmemorize
            var wizSnap = SnapWithCosts(MetaMagicDef.Empower);
            var wiz = new CasterClassView { MultiClassIdx = 0, ClassId = 10, ClassName = "Wizard", MemorizesSpells = true };
            wiz.ClearLevels();
            wiz.MinAbilityMet[6] = true;
            wiz.Memorized[6].Add(new MemSlotItem(0, 358, MetaMagicDef.Empower, IsDomain: false, Readied: true));
            wizSnap.Classes.Add(wiz);

            var book = new SpellbookWindow { Open = true, LookupSpell = DragLookup };
            book.Layout(1280, 720, 1f);
            var bBg = new VertexBatch(body.SolidU, body.SolidV);
            var bFg = new VertexBatch(small.SolidU, small.SolidV);
            book.Draw(wizSnap, new HashSet<uint>(), null, bBg, bFg, body, small, new List<SpellIconQuad>());
            float lvPillY = book.Y + 84f + 15f;
            float lvCellW = (book.W - 16f - 4f * 9f) / 10f;
            float lv6X = book.X + 8f + 6f * (lvCellW + 4f) + lvCellW * 0.5f;
            book.MouseButton(true, 1, lv6X, lvPillY);
            book.MouseButton(false, 1, lv6X, lvPillY);
            bBg.Clear(); bFg.Clear();
            book.Draw(wizSnap, new HashSet<uint>(), null, bBg, bFg, body, small, new List<SpellIconQuad>());

            uint memClickSid = 0; byte memClickMeta = 0;
            int memUnmem = 0;
            int memPickSlot = -1; uint memPickParent = 0; byte memPickMeta = 0;
            book.OnCast = (sid, _, _, m, _, _) => { memClickSid = sid; memClickMeta = m; };
            book.OnUnmemorize = (_, _, _) => memUnmem++;
            book.OnDropQuickbar = (_, _, p) => SpellbookService.RouteQuickbarDrop(
                DragLookup, 2, p, (_, _) => { }, (s, info, _, _, m) => { memPickSlot = s; memPickParent = info.SpellId; memPickMeta = m; });

            float memX = book.X + book.W * 0.75f;
            float memY = book.Y + 26f + 4f + 24f + 4f + 22f + 4f + 30f + 4f + 22f + 6f + 22f + 14f;
            book.MouseButton(true, 1, memX, memY);
            book.MouseButton(false, 1, memX, memY);
            check.Expect(memClickSid == 358 && memClickMeta == MetaMagicDef.Empower,
                $"clicking memorized sub-spell slot in Spellbook opens sub-spell cast menu with Meta=Empower (sid={memClickSid}, meta={memClickMeta})");

            book.MouseButton(true, 1, memX, memY);
            book.MouseMove(640f, 700f);
            bool hasBookDrag = book.DragIcon(out SpellIconQuad bookQuad);
            book.MouseButton(false, 1, 640f, 700f);
            check.Expect(hasBookDrag && bookQuad.Meta == MetaMagicDef.Empower && memPickSlot == 2 && memPickParent == 358
                      && memPickMeta == MetaMagicDef.Empower && memUnmem == 0,
                $"dragging memorized sub-spell parent to quickbar opens sub-spell picker without unmemorizing (slot={memPickSlot}, parent={memPickParent}, unmem={memUnmem})");
        }

        // 24. Data-driven completeness: negative ruleset costs, dynamic TLK/2DA labels, class-level tooltip,
        //     >32 memorized slots & >256 loadout entries, pooled snapshots, and zero-alloc SpellbookWindow.Draw
        {
            // 24a. Signed negative ruleset.2da metamagic cost (-1) across EffectiveSpellLevel & SpellbookService builders
            var negSnap = new SpellbookSnapshot { OwnedMetaMask = MetaMagicDef.Empower };
            negSnap.MetaCosts[1] = -1; // custom module reduces slot level by 1
            var sp3 = new SpellInfo { SpellId = 58, MasterSpellId = 58, Name = "Fireball", AllowedMeta = MetaMagicDef.Empower, Defined = true, InnateLevel = 3 };
            var sp0 = new SpellInfo { SpellId = 416, MasterSpellId = 416, Name = "Ray of Frost", AllowedMeta = MetaMagicDef.Empower, Defined = true, InnateLevel = 0 };
            SpellInfo? NegLookup(uint id) => id switch { 58 => sp3, 416 => sp0, _ => null };
            var customCv = negSnap.AcquireClassView();
            customCv.MultiClassIdx = 0; customCv.ClassId = 42; customCv.ClassName = "Arcanist"; customCv.MemorizesSpells = false;
            customCv.Known[0].Add(new KnownSpellItem(416, false, 0));
            customCv.Known[3].Add(new KnownSpellItem(58, false, 3));
            customCv.MinAbilityMet[2] = true; customCv.SpellsPerDayLeft[2] = 7;

            byte negEff3 = negSnap.EffectiveSpellLevel(3, MetaMagicDef.Empower, MetaMagicDef.Empower);
            byte negEff0 = negSnap.EffectiveSpellLevel(0, MetaMagicDef.Empower, MetaMagicDef.Empower);
            CascadeItem[] negLevels = SpellbookService.BuildAssignMetaLevelItems(negSnap, NegLookup, 0, 0, MetaMagicDef.Empower);
            CascadeItem[] negSpells = SpellbookService.BuildAssignMetaSpellsForLevel(negSnap, NegLookup, 0, 0, MetaMagicDef.Empower, 2);
            check.Expect(negEff3 == 2 && negEff0 == byte.MaxValue
                      && MetaMagicDef.FormatCost(-1) == "-1" && MetaMagicDef.FormatCost(0) == "+0" && MetaMagicDef.FormatCost(2) == "+2"
                      && negLevels.Length == 1 && negLevels[0].Tag is SpellbookService.RadialMetaLevelTag nml && nml.EffectiveLevel == 2 && negLevels[0].Count == "7"
                      && negSpells.Length == 1 && negSpells[0].Tag is SpellbookService.RadialAssignTag nat && nat.SpellId == 58,
                $"negative ruleset metamagic cost (-1) projects base lv 3->2, rejects lv 0->-1, and populates radial assign menus (eff3={negEff3}, eff0={negEff0}, levels={negLevels.Length}, spells={negSpells.Length})");

            // 24b. Dynamic TLK / feat.2da / SpellSchools.2DA label tables + class-level tooltip
            try
            {
                MetaMagicDef.SetMetaLabels(new[] { "Base", "Verstaerken", "Verlaengern", "Maximieren", "Schnell", "Lautlos", "Bewegungslos" });
                MetaMagicDef.SetSchoolLabels(new[] { "Allgemein", "Bannmagie", "Beschwoerung" }, new[] { "U", "A", "C" });
                var uniqueLetters = new HashSet<string>();
                for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
                    uniqueLetters.Add(MetaMagicDef.ShortLetter(MetaMagicDef.Bits[i]));
                var customSchoolSpell = new SpellInfo { SpellId = 500, Name = "Custom Ward", School = 1, InnateLevel = 4, Defined = true };
                string tipClassLv = SpellbookWindow.FormatTooltip(customSchoolSpell, MetaMagicDef.Empower, classSpellLevel: 2);
                check.Expect(MetaMagicDef.FullName(MetaMagicDef.Empower) == "Verstaerken"
                          && MetaMagicDef.SchoolName(1) == "Bannmagie"
                          && uniqueLetters.Count == 6
                          && tipClassLv.Contains("Bannmagie", StringComparison.Ordinal)
                          && tipClassLv.Contains("Lv 2", StringComparison.Ordinal)
                          && !tipClassLv.Contains("Lv 4", StringComparison.Ordinal),
                    $"dynamic metamagic/school labels and class-level tooltip override stock English defaults (letters={uniqueLetters.Count}, tip='{tipClassLv}')");
            }
            finally
            {
                MetaMagicDef.ResetLabels();
            }

            // 24c. High-slot custom modules (>32 slots per level, >256 loadout entries)
            var bigCur = new CxMemSlot[64];
            for (int i = 0; i < bigCur.Length; i++)
                bigCur[i] = new CxMemSlot { SpellId = uint.MaxValue };
            bigCur[50] = new CxMemSlot { SpellId = 58, Meta = 0, IsDomain = 0, Readied = 1 };
            var bigDes = new CxDesiredSpell[]
            {
                new() { SpellId = 58, Meta = 0, IsDomain = 0 },
                new() { SpellId = 107, Meta = 0, IsDomain = 0 },
            };
            var bigOps = new CxMemOp[128];
            int bigNOps = RustHost.SpellPlanLevelDiff(bigCur, bigDes, bigOps);
            var bigLoadIn = new CxLoadoutEntry[300];
            for (int i = 0; i < bigLoadIn.Length; i++)
                bigLoadIn[i] = new CxLoadoutEntry { Level = (byte)(i % 10), SpellId = (uint)(100 + i), Meta = 0, IsDomain = 0 };
            var bigWire = new byte[bigLoadIn.Length * 20];
            int bigWLen = RustHost.SpellEncodeLoadout(bigLoadIn, bigWire);
            var bigLoadOut = new CxLoadoutEntry[bigLoadIn.Length];
            int bigDLen = RustHost.SpellDecodeLoadout(bigWire.AsSpan(0, bigWLen), bigLoadOut);
            check.Expect(bigNOps == 1 && bigOps[0].Kind == 1 && bigOps[0].SlotIdx == 0 && bigOps[0].SpellId == 107
                      && bigDLen == 300 && bigLoadOut[299].SpellId == 399,
                $"supports >32 slots/level diff (nOps={bigNOps}) and >256 loadout entries (decoded={bigDLen})");

            // 24d. Pooled CasterClassView reuse & zero-alloc SpellbookWindow.Draw in steady state
            var poolSnap = SnapWithCosts((byte)(MetaMagicDef.Empower | MetaMagicDef.Extend));
            CasterClassView firstCv = poolSnap.AcquireClassView();
            firstCv.MultiClassIdx = 0; firstCv.ClassId = 10; firstCv.ClassName = "Wizard"; firstCv.ClassLevel = 7; firstCv.MemorizesSpells = true;
            firstCv.MinAbilityMet[0] = true;
            firstCv.Known[0].Add(new KnownSpellItem(58, false, 0));
            firstCv.Memorized[0].Add(new MemSlotItem(0, 58, 0, false, true));
            poolSnap.Classes.Clear();
            CasterClassView reusedCv = poolSnap.AcquireClassView();
            bool sameInstance = ReferenceEquals(firstCv, reusedCv);
            reusedCv.MultiClassIdx = 0; reusedCv.ClassId = 10; reusedCv.ClassName = "Wizard"; reusedCv.ClassLevel = 7; reusedCv.MemorizesSpells = true;
            reusedCv.MinAbilityMet[0] = true;
            reusedCv.Known[0].Add(new KnownSpellItem(58, false, 0));
            reusedCv.Memorized[0].Add(new MemSlotItem(0, 58, 0, false, true));

            var perfBook = new SpellbookWindow
            {
                Open = true,
                LookupSpell = id => id == 58 ? sp3 : null,
            };
            perfBook.Layout(1280, 720, 1f);
            var pBg = new VertexBatch(body.SolidU, body.SolidV);
            var pFg = new VertexBatch(small.SolidU, small.SolidV);
            var pIcons = new List<SpellIconQuad>(32);
            var pExcl = new HashSet<uint>();
            perfBook.Draw(poolSnap, pExcl, null, pBg, pFg, body, small, pIcons);
            AllocMark sb0 = AllocMark.Start();
            for (int i = 0; i < 64; i++)
            {
                pBg.Clear(); pFg.Clear(); pIcons.Clear();
                perfBook.Draw(poolSnap, pExcl, null, pBg, pFg, body, small, pIcons);
            }
            long bookAlloc = sb0.Delta();
            check.Expect(sameInstance && bookAlloc == 0,
                $"SpellbookSnapshot pools CasterClassView (reused={sameInstance}) and SpellbookWindow.Draw allocates 0 bytes over 64 draws ({bookAlloc} bytes)");
        }

        // 25. Spell Radial & context menu keyboard movement passthrough: WASD, Q/E strafe, and arrows reach the game
        //     at both pump and key-down stages while radial controls (1-8, Tab, Backspace, F2, Esc, radkey) stay ours,
        //     and inline rename claims the keyboard gate only while typing.
        {
            const uint KeyEsc = 0x1B;         // not-an-offset: SDLK_ESCAPE
            const uint KeyTab = 0x09;         // not-an-offset: SDLK_TAB
            const uint KeyBack = 0x08;        // not-an-offset: SDLK_BACKSPACE
            const uint KeyReturn = 0x0D;      // not-an-offset: SDLK_RETURN
            const uint KeyF2 = 0x4000003B;    // not-an-offset: SDLK_F2
            const uint KeyRight = 0x4000004F; // not-an-offset: SDLK_RIGHT
            const uint KeyLeft = 0x40000050;  // not-an-offset: SDLK_LEFT
            const uint KeyDown = 0x40000051;  // not-an-offset: SDLK_DOWN
            const uint KeyUp = 0x40000052;    // not-an-offset: SDLK_UP

            var savedProf4 = SpellbookKnobs.RadialProfiles.Pairs;
            var savedPages4 = SpellbookKnobs.RadialPages.Pairs;
            Action<bool>? savedGate = UiHost.KeyboardGate;
            try
            {
                var subA = new SpellInfo { SpellId = 359, MasterSpellId = 358, Name = "Sub A", Defined = true };
                var subB = new SpellInfo { SpellId = 360, MasterSpellId = 358, Name = "Sub B", Defined = true };
                var parentSp = new SpellInfo
                {
                    SpellId = 358, MasterSpellId = 358, Name = "Shadow Conjuration", Defined = true,
                    SubSpells = new uint[] { 359, 360 },
                };
                var directSp = new SpellInfo { SpellId = 107, MasterSpellId = 107, Name = "Magic Missile", Defined = true };
                SpellInfo? MoveLookup(uint id) => id switch { 107 => directSp, 358 => parentSp, 359 => subA, 360 => subB, _ => null };

                string moveChar = "selfcheck_move_rad";
                var snap = new SpellbookSnapshot { CharacterKey = moveChar };
                snap.ReadySpells.Add(new ReadySpellEntry(107, 0, 10, 1, 0, 0, false, 3, directSp));
                snap.ReadySpells.Add(new ReadySpellEntry(358, 0, 10, 4, 0, 0, false, 2, parentSp));

                var rad = new SpellRadialWindow { LookupSpell = MoveLookup };
                uint castId = 0;
                rad.OnCast = (sid, _, _, _, _) => castId = sid;
                rad.AssignWedge(moveChar, 0, 0, 107, 0, 0, 0);
                rad.AssignWedge(moveChar, 0, 1, 358, 0, 0, 0);

                var ctx = new CascadeMenu { DragEnabled = false };
                var bare = new UiInputService.EscUnder(false, false, IntPtr.Zero);
                int gateOn = 0, gateOff = 0;
                UiHost.KeyboardGate = on => { if (on) gateOn++; else gateOff++; };

                UiHost.Alone(() =>
                {
                    Window? radialWin = null;
                    Window? ctxWin = null;

                    void Sync() => SpellbookService.SyncKeyboard(ctxWin, ctx.Open, radialWin, rad.Open, rad.Open && rad.Renaming, null, false, null);

                    bool HandleRad(bool handled)
                    {
                        if (!handled) return false;
                        if (!rad.Open && radialWin != null) radialWin.SuppressChords = false;
                        Sync();
                        return true;
                    }

                    void ToggleClose()
                    {
                        rad.Close();
                        if (radialWin != null) radialWin.SuppressChords = false;
                        Sync();
                    }

                    void HandleCtx(CascadeAction a)
                    {
                        if (a.Kind == CascadeActionKind.CloseAll)
                        {
                            ctx.Close();
                            if (ctxWin != null) ctxWin.SuppressChords = false;
                            Sync();
                        }
                    }

                    radialWin = new Window(0, 0, 0, 0)
                    {
                        Layer = UiLayer.Popup,
                        Focusable = false,
                        CapturesPointer = true,
                        OnKey = (k, m) => SpellbookService.DispatchRadialKey(rad, ctx.Open, 'r', 0, k, m, ToggleClose, HandleRad),
                        OnText = p => { rad.Type(System.Runtime.InteropServices.Marshal.PtrToStringUTF8(p) ?? ""); Sync(); },
                    };
                    ctxWin = new Window(0, 0, 0, 0)
                    {
                        Layer = UiLayer.Popup,
                        Focusable = false,
                        CapturesPointer = true,
                        OnKey = (k, _) => SpellbookService.DispatchCtxKey(ctx, false, (int)k, static () => { }, HandleCtx),
                    };

                    void OpenRad()
                    {
                        rad.OpenAt(640f, 360f, 1280, 720, moveChar);
                        var rBg = new VertexBatch(body.SolidU, body.SolidV);
                        var rFg = new VertexBatch(small.SolidU, small.SolidV);
                        rad.Draw(snap, null, rBg, rFg, body, small, new List<SpellIconQuad>());
                        radialWin.SuppressChords = true;
                        UiHost.BringToFront(radialWin);
                        Sync();
                    }

                    bool GameGetsKey(uint k, int m = 0)
                        => !UiInputService.PumpKeyDown(k, m, bare) && !UiInputService.RouteKeyDown(k, m, false, bare);

                    uint[] moveKeys = { 'w', 'a', 's', 'd', 'q', 'e', KeyUp, KeyDown, KeyLeft, KeyRight };

                    // 25a. Main ring open: all WASD / Q / E / arrow movement keys pass to game, no KeyboardGate, action cam paused
                    OpenRad();
                    bool allMoveMain = true;
                    for (int i = 0; i < moveKeys.Length; i++)
                        if (!GameGetsKey(moveKeys[i])) allMoveMain = false;
                    check.Expect(allMoveMain && rad.Open && rad.ActivePage == 0 && gateOn == 0 && !UiHost.AnyKeyboardOwner && UiHost.AnyBlocksActionCamera,
                        $"Spell Radial main ring passes WASD/Q/E/arrows to game without raising keyboard gate (allMove={allMoveMain}, page={rad.ActivePage}, gateOn={gateOn})");

                    // Tab / Shift+Tab cycle pages and are consumed; 'r' toggle hotkey closes radial and is consumed
                    bool tabPump = UiInputService.PumpKeyDown(KeyTab, 0, bare);
                    byte pageAfterTab = rad.ActivePage;
                    bool shiftTabPump = UiInputService.PumpKeyDown(KeyTab, SdlKeymod.Shift, bare);
                    byte pageAfterShiftTab = rad.ActivePage;
                    bool togglePump = UiInputService.PumpKeyDown('r', 0, bare);
                    check.Expect(tabPump && pageAfterTab == 1 && shiftTabPump && pageAfterShiftTab == 0 && togglePump && !rad.Open && !radialWin.SuppressChords,
                        $"Tab/Shift+Tab cycle pages and radkey closes radial at pump (tab={tabPump}/{pageAfterTab}, stab={shiftTabPump}/{pageAfterShiftTab}, toggle={togglePump}, open={rad.Open})");

                    // '1' casts wedge 0 and is swallowed; Esc closes radial and is swallowed
                    OpenRad();
                    bool castPump = UiInputService.PumpKeyDown('1', 0, bare);
                    check.Expect(castPump && !rad.Open && castId == 107,
                        $"key '1' casts wedge 0 and is swallowed at pump (pump={castPump}, cast={castId}, open={rad.Open})");
                    OpenRad();
                    bool escPump = UiInputService.PumpKeyDown(KeyEsc, 0, bare);
                    check.Expect(escPump && !rad.Open && !radialWin.SuppressChords,
                        $"Escape closes Spell Radial and is swallowed at pump (pump={escPump}, open={rad.Open})");

                    // 25b. Sub-spell ring open: WASD / Q / E / arrows (including Left Arrow) pass to game; out-of-range '6' & Backspace stay ours
                    OpenRad();
                    bool enterSub = UiInputService.PumpKeyDown('2', 0, bare);
                    bool allMoveSub = true;
                    for (int i = 0; i < moveKeys.Length; i++)
                        if (!GameGetsKey(moveKeys[i])) allMoveSub = false;
                    bool outOfRangeTaken = UiInputService.PumpKeyDown('6', 0, bare);
                    bool backTaken = UiInputService.PumpKeyDown(KeyBack, 0, bare);
                    check.Expect(enterSub && allMoveSub && outOfRangeTaken && backTaken && rad.Open && !rad.InSubMenu && gateOn == 0,
                        $"Spell Radial sub-menu passes WASD/Q/E/arrows to game while keeping 1-8 and Backspace (sub={enterSub}, move={allMoveSub}, oor={outOfRangeTaken}, back={backTaken}, gateOn={gateOn})");

                    // 25c. Inline rename (F2): acquires KeyboardGate and eats WASD until Enter commits, then restores movement
                    bool f2Taken = UiInputService.PumpKeyDown(KeyF2, 0, bare);
                    bool wPumpRename = UiInputService.PumpKeyDown('w', 0, bare);
                    bool wRouteRename = UiInputService.RouteKeyDown('w', 0, false, bare);
                    unsafe
                    {
                        byte* txt = stackalloc byte[] { (byte)'w', (byte)'a', (byte)'l', (byte)'k', 0 };
                        UiHost.DispatchText((IntPtr)txt);
                    }
                    bool commitRename = UiInputService.RouteKeyDown(KeyReturn, 0, false, bare);
                    bool wAfterRename = GameGetsKey('w');
                    check.Expect(f2Taken && !wPumpRename && wRouteRename && commitRename
                              && gateOn == 1 && gateOff == 1 && !rad.Renaming && rad.Open
                              && rad.GetPageNames(moveChar)[0] == "walk" && wAfterRename,
                        $"inline rename claims keyboard gate only while typing and restores WASD after commit (f2={f2Taken}, routeW={wRouteRename}, gate={gateOn}/{gateOff}, name='{rad.GetPageNames(moveChar)[0]}', afterW={wAfterRename})");

                    // 25d. Context menu open over Spell Radial: passes movement keys, blocks radial 1-8 behind it, Esc closes only ctx menu
                    castId = 0;
                    ctx.OpenAt(new[] { new CascadeItem("Assign Spell", tag: "assign") }, 640f, 360f, body, 1280f, 720f);
                    ctxWin.SuppressChords = true;
                    UiHost.BringToFront(ctxWin);
                    Sync();
                    bool allMoveCtx = true;
                    for (int i = 0; i < moveKeys.Length; i++)
                        if (!GameGetsKey(moveKeys[i])) allMoveCtx = false;
                    bool digitBehindCtx = UiInputService.PumpKeyDown('1', 0, bare);
                    bool escCtx = UiInputService.PumpKeyDown(KeyEsc, 0, bare);
                    check.Expect(allMoveCtx && !digitBehindCtx && castId == 0 && escCtx && !ctx.Open && rad.Open && gateOn == 1,
                        $"CtxMenu over Spell Radial passes WASD/Q/E/arrows, prevents radial cast behind it, and closes on Esc (move={allMoveCtx}, digit={digitBehindCtx}, cast={castId}, esc={escCtx}, ctxOpen={ctx.Open}, radOpen={rad.Open})");

                    ToggleClose();
                });
            }
            finally
            {
                UiHost.KeyboardGate = savedGate;
                SpellbookKnobs.RadialProfiles.Replace(savedProf4);
                SpellbookKnobs.RadialPages.Replace(savedPages4);
            }
        }

        // 26. Quickcast & Spellbook geometry/open persistence: moving, resizing, and toggling arm cx.cfg writes
        //     and restore the exact user-placed bounds on a fresh window in the next session.
        {
            float savedX = SpellbookKnobs.X.V, savedY = SpellbookKnobs.Y.V;
            bool savedPlaced = SpellbookKnobs.Placed.V;
            string savedAp = SpellbookKnobs.BookPlacement.AnchorPoint.V;
            float savedOx = SpellbookKnobs.BookPlacement.OffX.V, savedOy = SpellbookKnobs.BookPlacement.OffY.V;
            float savedQcX = SpellbookKnobs.QcX.V, savedQcY = SpellbookKnobs.QcY.V;
            float savedQcW = SpellbookKnobs.QcW.V, savedQcH = SpellbookKnobs.QcH.V;
            bool savedQcPlaced = SpellbookKnobs.QcPlaced.V, savedQcOpen = SpellbookKnobs.QcOpen.V;
            string savedQcAnchor = SpellbookKnobs.QuickcastPlacement.AnchorMode.V;
            string savedQcAp = SpellbookKnobs.QuickcastPlacement.AnchorPoint.V;
            float savedQcOx = SpellbookKnobs.QuickcastPlacement.OffX.V, savedQcOy = SpellbookKnobs.QuickcastPlacement.OffY.V;
            bool savedQcLocked = SpellbookKnobs.QuickcastLocked.V;
            try
            {
                SpellbookKnobs.X.V = SpellbookKnobs.X.Default;
                SpellbookKnobs.Y.V = SpellbookKnobs.Y.Default;
                SpellbookKnobs.Placed.V = false;
                SpellbookKnobs.BookPlacement.AnchorPoint.V = SpellbookKnobs.BookPlacement.AnchorPoint.Default;
                SpellbookKnobs.BookPlacement.OffX.V = SpellbookKnobs.BookPlacement.OffX.Default;
                SpellbookKnobs.BookPlacement.OffY.V = SpellbookKnobs.BookPlacement.OffY.Default;
                SpellbookKnobs.QcX.V = SpellbookKnobs.QcX.Default;
                SpellbookKnobs.QcY.V = SpellbookKnobs.QcY.Default;
                SpellbookKnobs.QcW.V = SpellbookKnobs.QcW.Default;
                SpellbookKnobs.QcH.V = SpellbookKnobs.QcH.Default;
                SpellbookKnobs.QcPlaced.V = false;
                SpellbookKnobs.QcOpen.V = false;
                SpellbookKnobs.QuickcastPlacement.AnchorMode.V = SpellbookKnobs.QuickcastPlacement.AnchorMode.Default;
                SpellbookKnobs.QuickcastPlacement.AnchorPoint.V = SpellbookKnobs.QuickcastPlacement.AnchorPoint.Default;
                SpellbookKnobs.QuickcastPlacement.OffX.V = SpellbookKnobs.QuickcastPlacement.OffX.Default;
                SpellbookKnobs.QuickcastPlacement.OffY.V = SpellbookKnobs.QuickcastPlacement.OffY.Default;
                SpellbookKnobs.QuickcastLocked.V = false;

                var qc = new QuickcastWindow
                {
                    Open = true,
                    OnMoved = SpellbookService.PersistQuickcastPosition,
                    OnResized = SpellbookService.PersistQuickcastSize,
                };
                qc.Layout(1920, 1080, 1f);
                // The title-bar drag is the window frame's; no neighbour joins the gather, as no window stood beside it before.
                UiHost.Alone(() => qc.AttachFrame(new Window(0, 0, 0, 0)).SnapNeighbours = false);

                // Drag titlebar by (-400, -120) and release -> updates knobs and arms KnobFile
                int armsBeforeMove = KnobFile.HeldArms;
                float dragStartX = qc.X + 40f, dragStartY = qc.Y + 12f;
                float expectedX = qc.X - 400f, expectedY = qc.Y - 120f;
                qc.MouseButton(true, 1, dragStartX, dragStartY, 0);
                qc.MouseMove(dragStartX - 400f, dragStartY - 120f);
                qc.MouseButton(false, 1, dragStartX - 400f, dragStartY - 120f, 0);
                int armsAfterMove = KnobFile.HeldArms;
                check.Expect(armsAfterMove > armsBeforeMove
                          && SpellbookKnobs.QcPlaced.V
                          && MathF.Abs(SpellbookKnobs.QcX.V - expectedX) < 0.01f
                          && MathF.Abs(SpellbookKnobs.QcY.V - expectedY) < 0.01f,
                    $"Quickcast drag persists position and arms cx.cfg (arms {armsBeforeMove}->{armsAfterMove}, placed={SpellbookKnobs.QcPlaced.V}, x={SpellbookKnobs.QcX.V}, y={SpellbookKnobs.QcY.V})");

                // Resize bottom-right corner by (+120, +240) and release -> updates knobs and arms KnobFile
                int armsBeforeResize = KnobFile.HeldArms;
                float resStartX = qc.X + qc.W - 2f, resStartY = qc.Y + qc.H - 2f;
                float expectedW = qc.W + 120f, expectedH = qc.H + 240f;
                qc.MouseButton(true, 1, resStartX, resStartY, 0);
                qc.MouseMove(resStartX + 120f, resStartY + 240f);
                qc.MouseButton(false, 1, resStartX + 120f, resStartY + 240f, 0);
                int armsAfterResize = KnobFile.HeldArms;
                check.Expect(armsAfterResize > armsBeforeResize
                          && MathF.Abs(SpellbookKnobs.QcW.V - expectedW) < 0.01f
                          && MathF.Abs(SpellbookKnobs.QcH.V - expectedH) < 0.01f,
                    $"Quickcast resize persists size and arms cx.cfg (arms {armsBeforeResize}->{armsAfterResize}, w={SpellbookKnobs.QcW.V}, h={SpellbookKnobs.QcH.V})");

                // Focus lost mid-drag ends the drag where it stood with nothing saved; the late release is still the window's
                float lostX = qc.X, lostY = qc.Y;
                qc.MouseButton(true, 1, lostX + 40f, lostY + 12f, 0);
                qc.MouseMove(lostX + 10f, lostY + 2f);
                float heldX = qc.X;
                qc.FocusLost();
                qc.MouseMove(lostX - 100f, lostY - 50f);
                bool lateRelease = qc.MouseButton(false, 1, lostX - 100f, lostY - 50f, 0);
                check.Expect(!qc.Placing && qc.X == heldX && lateRelease
                          && MathF.Abs(SpellbookKnobs.QcX.V - expectedX) < 0.01f && MathF.Abs(SpellbookKnobs.QcY.V - expectedY) < 0.01f,
                    $"Quickcast focus lost ends the title drag where it stood, saves nothing, swallows the late release (placing={qc.Placing}, x={qc.X} vs {heldX}, late={lateRelease}, saved={SpellbookKnobs.QcX.V},{SpellbookKnobs.QcY.V})");

                // A resize far past the screen stops at the room to its edge (the cap), and nothing is saved here
                Action<float, float>? keptResized = qc.OnResized;
                qc.OnResized = null;
                float capX0 = qc.X + qc.W - 2f, capY0 = qc.Y + qc.H - 2f;
                qc.MouseButton(true, 1, capX0, capY0, 0);
                qc.MouseMove(capX0 + 5000f, capY0 + 5000f);
                qc.MouseButton(false, 1, capX0 + 5000f, capY0 + 5000f, 0);
                float capW = MathF.Max(80f, MathF.Min(1920f - 16f, 1920f - qc.X));
                float capH = MathF.Max(80f, MathF.Min(1080f - 16f, 1080f - qc.Y));
                check.Expect(MathF.Abs(qc.W - capW) < 0.01f && MathF.Abs(qc.H - capH) < 0.01f && !qc.Placing,
                    $"Quickcast resize past the screen stops at the cap ({qc.W}x{qc.H} vs {capW}x{capH})");
                qc.OnResized = keptResized;
                qc.Mover!.Detach();

                // Compose cx.cfg and verify a fresh QuickcastWindow restores the exact bounds
                string cfg = KnobFile.Compose();
                check.Expect(cfg.Contains("\nspellbook.qcplaced=1\n", StringComparison.Ordinal)
                          && cfg.Contains($"\nspellbook.qcx={SpellbookKnobs.QcX.FormatStored()}\n", StringComparison.Ordinal)
                          && cfg.Contains($"\nspellbook.qcy={SpellbookKnobs.QcY.FormatStored()}\n", StringComparison.Ordinal)
                          && cfg.Contains($"\nspellbook.qcw={SpellbookKnobs.QcW.FormatStored()}\n", StringComparison.Ordinal)
                          && cfg.Contains($"\nspellbook.qch={SpellbookKnobs.QcH.FormatStored()}\n", StringComparison.Ordinal),
                    "KnobFile.Compose emits all Quickcast position and size keys");

                var freshQc = new QuickcastWindow { Open = true };
                freshQc.Layout(1920, 1080, 1f);
                check.Expect(MathF.Abs(freshQc.X - expectedX) < 0.01f
                          && MathF.Abs(freshQc.Y - expectedY) < 0.01f
                          && MathF.Abs(freshQc.W - expectedW) < 0.01f
                          && MathF.Abs(freshQc.H - expectedH) < 0.01f,
                    $"fresh QuickcastWindow restores exact user-placed rect ({freshQc.X},{freshQc.Y},{freshQc.W},{freshQc.H} vs {expectedX},{expectedY},{expectedW},{expectedH})");

                // Compact height (100px = MinDesignH at scale 1) is preserved without clamping to 120px
                SpellbookService.PersistQuickcastSize(140f, 100f);
                freshQc.Layout(1920, 1080, 1f);
                check.Expect(MathF.Abs(freshQc.W - 140f) < 0.01f && MathF.Abs(freshQc.H - 100f) < 0.01f,
                    $"Quickcast preserves minimum design height 100px without clamping ({freshQc.W}x{freshQc.H})");

                // Quickcast open state and Spellbook position also arm cx.cfg writes
                int armsBeforeOpen = KnobFile.HeldArms;
                SpellbookService.PersistQuickcastOpen(true);
                int armsAfterOpen = KnobFile.HeldArms;
                SpellbookService.PersistBookPosition(320f, 180f);
                int armsAfterBook = KnobFile.HeldArms;
                string cfg2 = KnobFile.Compose();
                check.Expect(armsAfterOpen > armsBeforeOpen && armsAfterBook > armsAfterOpen
                          && cfg2.Contains("\nspellbook.qcopen=1\n", StringComparison.Ordinal)
                          && cfg2.Contains("\nspellbook.placed=1\n", StringComparison.Ordinal)
                          && cfg2.Contains("\nspellbook.x=320\n", StringComparison.Ordinal)
                          && cfg2.Contains("\nspellbook.y=180\n", StringComparison.Ordinal),
                    $"Quickcast open state and Spellbook position arm cx.cfg writes (arms {armsBeforeOpen}->{armsAfterOpen}->{armsAfterBook})");
            }
            finally
            {
                SpellbookKnobs.X.V = savedX;
                SpellbookKnobs.Y.V = savedY;
                SpellbookKnobs.Placed.V = savedPlaced;
                SpellbookKnobs.BookPlacement.AnchorPoint.V = savedAp;
                SpellbookKnobs.BookPlacement.OffX.V = savedOx;
                SpellbookKnobs.BookPlacement.OffY.V = savedOy;
                SpellbookKnobs.QcX.V = savedQcX;
                SpellbookKnobs.QcY.V = savedQcY;
                SpellbookKnobs.QcW.V = savedQcW;
                SpellbookKnobs.QcH.V = savedQcH;
                SpellbookKnobs.QcPlaced.V = savedQcPlaced;
                SpellbookKnobs.QcOpen.V = savedQcOpen;
                SpellbookKnobs.QuickcastPlacement.AnchorMode.V = savedQcAnchor;
                SpellbookKnobs.QuickcastPlacement.AnchorPoint.V = savedQcAp;
                SpellbookKnobs.QuickcastPlacement.OffX.V = savedQcOx;
                SpellbookKnobs.QuickcastPlacement.OffY.V = savedQcOy;
                SpellbookKnobs.QuickcastLocked.V = savedQcLocked;
            }
        }

        // 28. Quickcast grow-from-bottom (preserves level order, grows upward, anchors bottom & meta bar)
        //     and click-through non-spells (spells clickable, empty space / headers / wheel pass through)
        {
            bool savedCompact = SpellbookKnobs.QuickcastCompact.V;
            bool savedLocked = SpellbookKnobs.QuickcastLocked.V;
            bool savedReadyOnly = SpellbookKnobs.QuickcastReadyOnly.V;
            bool savedGrowBottom = SpellbookKnobs.QuickcastGrowBottom.V;
            bool savedAscending = SpellbookKnobs.QuickcastAscending.V;
            bool savedClickThrough = SpellbookKnobs.QuickcastClickThrough.V;
            float savedOpacity = SpellbookKnobs.QuickcastOpacity.V;
            string savedCtx = SpellbookKnobs.QuickcastContext.V;
            try
            {
                var lv1Spell = new SpellInfo { SpellId = 107, Name = "Magic Missile", Icon = "is_mmissile", TargetType = 2, Hostile = true, Defined = true };
                var lv4Spell = new SpellInfo { SpellId = 358, Name = "Stoneskin", Icon = "is_stone", TargetType = 3, Hostile = false, Defined = true };
                var lv6Spell = new SpellInfo { SpellId = 601, Name = "Chain Lightning", Icon = "is_clight", TargetType = 2, Hostile = true, Defined = true };
                SpellInfo? QcLookup(uint id) => id switch
                {
                    107 => lv1Spell,
                    358 => lv4Spell,
                    601 => lv6Spell,
                    _ => null,
                };

                SpellbookKnobs.QuickcastCompact.Set(true);
                SpellbookKnobs.QuickcastLocked.Set(true);
                SpellbookKnobs.QuickcastReadyOnly.Set(true);
                SpellbookKnobs.QuickcastContext.Set(SpellbookKnobs.ContextOff);
                SpellbookKnobs.QuickcastOpacity.Set(0f);
                SpellbookKnobs.QuickcastGrowBottom.Set(true);
                SpellbookKnobs.QuickcastAscending.Set(false);
                SpellbookKnobs.QuickcastClickThrough.Set(true);

                var qc = new QuickcastWindow { Open = true, LookupSpell = QcLookup };
                uint castId = 0, ctxSpellId = 0;
                int winCtxCount = 0;
                qc.OnCast = (e, _) => castId = e.SpellId;
                qc.OnSpellContextMenu = (_, _, e) => ctxSpellId = e.SpellId;
                qc.OnWindowContextMenu = (_, _) => winCtxCount++;
                qc.Layout(1280, 720, 1f);

                var qBg = new VertexBatch(body.SolidU, body.SolidV);
                var qFg = new VertexBatch(small.SolidU, small.SolidV);
                var qIcons = new List<SpellIconQuad>();
                var excl = new HashSet<uint>();

                // Initial snapshot: Level 4 + Level 1 in compact mode.
                // Body spans [qc.Y + 6, qc.Y + qc.H - 6]; bottom tile sits 4px above body bottom.
                var snap2 = new SpellbookSnapshot();
                snap2.ReadySpells.Add(new ReadySpellEntry(358, 0, 10, 4, 0, 0, false, 2, lv4Spell));
                snap2.ReadySpells.Add(new ReadySpellEntry(107, 0, 10, 1, 0, 0, false, 3, lv1Spell));
                qc.Draw(snap2, excl, null, qBg, qFg, body, small, qIcons);

                float bodyY0 = qc.Y + 6f;
                float bodyY1 = qc.Y + qc.H - 6f;
                // Tile center X: bodyX0(X+6) + innerPad(4) + gutter(22) + gap(4) + halfTile(17) = X + 53
                float tileX = qc.X + 53f;
                // Bottom-most level (Level 1) ends at bodyY1 - 4; center is bodyY1 - 4 - 17 = bodyY1 - 21.
                // Level 4 sits directly above Level 1 (34 + 6 = 40px higher), preserving descending level order.
                float lv1Y = bodyY1 - 21f;
                float lv4Y = lv1Y - 40f;

                // Level 4 is above Level 1, both anchored at bottom; clicking each casts the right spell.
                check.Expect(qc.HitTest(tileX, lv1Y) && qc.HitTest(tileX, lv4Y),
                    "grow-from-bottom hits Level 1 at bottom and Level 4 directly above it");
                bool takeLv1 = qc.MouseButton(true, 1, tileX, lv1Y, 0);
                qc.MouseButton(false, 1, tileX, lv1Y, 0);
                check.Expect(takeLv1 && castId == 107,
                    $"grow-from-bottom casts Level 1 at bottom position (take={takeLv1}, cast={castId})");
                castId = 0;
                bool takeLv4 = qc.MouseButton(true, 1, tileX, lv4Y, 0);
                qc.MouseButton(false, 1, tileX, lv4Y, 0);
                check.Expect(takeLv4 && castId == 358,
                    $"grow-from-bottom preserves descending order: Level 4 sits above Level 1 (take={takeLv4}, cast={castId})");

                // Add Level 6: grows upward while Level 1 and Level 4 remain pinned at their exact Y positions.
                snap2.ReadySpells.Add(new ReadySpellEntry(601, 0, 10, 6, 0, 0, false, 1, lv6Spell));
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap2, excl, null, qBg, qFg, body, small, qIcons);
                float lv6Y = lv4Y - 40f;
                castId = 0;
                qc.MouseButton(true, 1, tileX, lv6Y, 0);
                qc.MouseButton(false, 1, tileX, lv6Y, 0);
                check.Expect(castId == 601, $"adding Level 6 grows upward above Level 4 (cast={castId})");
                castId = 0;
                qc.MouseButton(true, 1, tileX, lv1Y, 0);
                qc.MouseButton(false, 1, tileX, lv1Y, 0);
                check.Expect(castId == 107, $"Level 1 stays pinned at the exact same bottom Y after upward growth (cast={castId})");

                // spellbook.qcascending: levels read 1, 4, 6 downward, wherever the block is anchored.
                uint CastAt(float cy)
                {
                    castId = 0;
                    qc.MouseButton(true, 1, tileX, cy, 0);
                    qc.MouseButton(false, 1, tileX, cy, 0);
                    return castId;
                }
                void Redraw()
                {
                    qBg.Clear(); qFg.Clear(); qIcons.Clear();
                    qc.Draw(snap2, excl, null, qBg, qFg, body, small, qIcons);
                }
                float topY = bodyY0 + 21f;
                SpellbookKnobs.QuickcastAscending.Set(true);
                Redraw();
                (uint, uint, uint) ascBottom = (CastAt(lv6Y), CastAt(lv4Y), CastAt(lv1Y));
                SpellbookKnobs.QuickcastGrowBottom.Set(false);
                Redraw();
                (uint, uint, uint) ascTop = (CastAt(topY), CastAt(topY + 40f), CastAt(topY + 80f));
                SpellbookKnobs.QuickcastAscending.Set(false);
                Redraw();
                (uint, uint, uint) descTop = (CastAt(topY), CastAt(topY + 40f), CastAt(topY + 80f));
                check.Expect(ascBottom == (107, 358, 601) && ascTop == (107, 358, 601) && descTop == (601, 358, 107),
                    $"qcascending lists the lowest level first from either anchor, and off lists the highest first (bottom={ascBottom}, top={ascTop}, off={descTop})");
                SpellbookKnobs.QuickcastGrowBottom.Set(true);
                Redraw();

                // Click-through non-spells: empty top space, space to the right of a tile, and level gutter all pass through.
                float emptyTopX = qc.X + 40f, emptyTopY = bodyY0 + 20f;
                float emptyRightX = qc.X + qc.W - 20f, emptyRightY = lv1Y;
                float gutterX = qc.X + 6f + 4f + 10f; // inside Roman numeral gutter [I]
                check.Expect(!qc.HitTest(emptyTopX, emptyTopY)
                          && !qc.HitTest(emptyRightX, emptyRightY)
                          && !qc.HitTest(gutterX, lv1Y),
                    "click-through rejects HitTest on empty top space, space beside tiles, and level gutter");
                check.Expect(!qc.MouseMove(emptyTopX, emptyTopY)
                          && !qc.MouseButton(true, 1, emptyTopX, emptyTopY, 0)
                          && !qc.MouseButton(false, 1, emptyTopX, emptyTopY, 0)
                          && !qc.MouseButton(true, 3, emptyTopX, emptyTopY, 0)
                          && !qc.MouseButton(false, 3, emptyTopX, emptyTopY, 0)
                          && !qc.MouseButton(true, 1, emptyRightX, emptyRightY, 0)
                          && !qc.MouseButton(true, 1, gutterX, lv1Y, 0)
                          && winCtxCount == 0,
                    $"click-through passes hover, left-click, and right-click through non-spell areas without opening window menu (winCtx={winCtxCount})");

                // Mouse wheel over empty space or non-overflowing spell passes through in click-through mode.
                qc.MouseMove(emptyTopX, emptyTopY);
                bool wheelEmpty = qc.MouseWheel(1f);
                qc.MouseMove(tileX, lv1Y);
                bool wheelNoOverflow = qc.MouseWheel(1f);
                check.Expect(!wheelEmpty && !wheelNoOverflow,
                    $"click-through passes wheel through empty space and non-overflowing spells (empty={wheelEmpty}, spell={wheelNoOverflow})");

                // Right-clicking a spell still opens its spell context menu in click-through mode.
                bool spellRmb = qc.MouseButton(true, 3, tileX, lv1Y, 0);
                qc.MouseButton(false, 3, tileX, lv1Y, 0);
                check.Expect(spellRmb && ctxSpellId == 107,
                    $"click-through still opens spell context menu on right-click (rmb={spellRmb}, sid={ctxSpellId})");

                // spellbook.qcrightself: a right-click casts a buff on self at once, Shift still asks for the menu,
                // and a hostile spell that cannot target the caster (Magic Missile, creature only) keeps its menu.
                bool savedRightSelf = SpellbookKnobs.QuickcastRightSelf.V;
                try
                {
                    SpellbookKnobs.QuickcastRightSelf.Set(true);
                    uint selfCastId = 0; bool selfForced = false;
                    qc.OnCast = (e, self) => { selfCastId = e.SpellId; selfForced = self; };
                    ctxSpellId = 0;
                    qc.MouseButton(true, 3, tileX, lv4Y, 0);
                    qc.MouseButton(false, 3, tileX, lv4Y, 0);
                    bool buffSelfCast = selfCastId == 358 && selfForced && ctxSpellId == 0;
                    selfCastId = 0;
                    qc.MouseButton(true, 3, tileX, lv4Y, SdlKeymod.Shift);
                    qc.MouseButton(false, 3, tileX, lv4Y, SdlKeymod.Shift);
                    bool shiftOpensMenu = selfCastId == 0 && ctxSpellId == 358;
                    ctxSpellId = 0;
                    qc.MouseButton(true, 3, tileX, lv1Y, 0);
                    qc.MouseButton(false, 3, tileX, lv1Y, 0);
                    bool hostileKeepsMenu = selfCastId == 0 && ctxSpellId == 107;
                    check.Expect(buffSelfCast && shiftOpensMenu && hostileKeepsMenu,
                        $"qcrightself casts a buff on self on right-click, keeps Shift+right-click and hostile spells on the menu (self={buffSelfCast}, shift={shiftOpensMenu}, hostile={hostileKeepsMenu})");
                }
                finally
                {
                    SpellbookKnobs.QuickcastRightSelf.Set(savedRightSelf);
                    qc.OnCast = (e, _) => castId = e.SpellId;
                }

                // Unlocked with click-through: title bar still drags/claims pointer while empty body remains click-through.
                SpellbookKnobs.QuickcastLocked.Set(false);
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap2, excl, null, qBg, qFg, body, small, qIcons);
                check.Expect(qc.HitTest(qc.X + 40f, qc.Y + 12f) && !qc.HitTest(qc.X + 40f, qc.Y + 50f),
                    "unlocked click-through still hits title bar while passing empty body through");

                // Spontaneous metamagic bar anchors at the bottom in grow-from-bottom mode;
                // pill clicks switch metamagic while empty space beside pills clicks through.
                SpellbookKnobs.QuickcastLocked.Set(true);
                var spSnap = SnapWithCosts(MetaMagicDef.Empower);
                var sorc = new CasterClassView { MultiClassIdx = 0, ClassId = 9, ClassName = "Sorcerer", MemorizesSpells = false };
                sorc.ClearLevels();
                sorc.Known[1].Add(new KnownSpellItem(107, false, 1));
                sorc.MinAbilityMet[1] = true; sorc.SpellsPerDayLeft[1] = 4;
                sorc.MinAbilityMet[3] = true; sorc.SpellsPerDayLeft[3] = 2;
                spSnap.Classes.Add(sorc);
                var empMm = new SpellInfo { SpellId = 107, Name = "Magic Missile", Icon = "is_mmissile", TargetType = 2, Hostile = true, AllowedMeta = MetaMagicDef.Empower, Defined = true };
                spSnap.ReadySpells.Add(new ReadySpellEntry(107, 0, 9, 1, 0, 0, true, 4, empMm));
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(spSnap, excl, null, qBg, qFg, body, small, qIcons);
                float metaBottomY = bodyY1 - 9f; // center of 19px meta bar anchored at bottom
                float firstPillX = qc.X + 6f + 10f;
                float metaEmptyX = qc.X + qc.W - 12f;
                check.Expect(qc.HitTest(firstPillX, metaBottomY) && !qc.HitTest(metaEmptyX, metaBottomY),
                    "grow-from-bottom anchors metamagic bar at bottom; pills hit-test while empty meta-bar space clicks through");
                check.Expect(!qc.MouseButton(true, 1, metaEmptyX, metaBottomY, 0),
                    "clicking empty space in metamagic bar passes through in click-through mode");
                float empPillX = qc.X + 6f + UiText.Measure(small, MetaMagicDef.PillLong(0)) + 8f + 3f + 8f; // inside Empower pill
                bool empClick = qc.MouseButton(true, 1, empPillX, metaBottomY, 0);
                qc.MouseButton(false, 1, empPillX, metaBottomY, 0);
                check.Expect(empClick && qc.ActiveMeta == MetaMagicDef.Empower,
                    $"clicking metamagic pill switches ActiveMeta in click-through mode (click={empClick}, meta={qc.ActiveMeta})");
                qc.ActiveMeta = 0;

                // Overflowing list in grow-from-bottom mode pins Level 0/1 to the bottom and wheel over spell scrolls.
                var manySnap = new SpellbookSnapshot();
                for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
                {
                    for (int k = 0; k < 4; k++)
                    {
                        uint ovSid = (uint)(700 + lv * 10 + k);
                        var si = new SpellInfo { SpellId = ovSid, Name = $"Spell L{lv}_{k}", Icon = "is_mmissile", Defined = true };
                        manySnap.ReadySpells.Add(new ReadySpellEntry(ovSid, 0, 10, lv, 0, 0, false, 2, si));
                    }
                }
                SpellbookKnobs.QuickcastCompact.Set(false);
                qc.NotifyOpened();
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(manySnap, excl, null, qBg, qFg, body, small, qIcons);
                // Bottom-most row (Level 0, last item) should sit right above body bottom (bodyY1 - 4 - 12).
                float bottomRowX = qc.X + 40f, bottomRowY = bodyY1 - 16f;
                castId = 0;
                qc.MouseButton(true, 1, bottomRowX, bottomRowY, 0);
                qc.MouseButton(false, 1, bottomRowX, bottomRowY, 0);
                bool wheelOverflow = qc.MouseMove(bottomRowX, bottomRowY) && qc.MouseWheel(1f);
                check.Expect(castId == 703 && wheelOverflow,
                    $"overflowing grow-from-bottom pins lowest spell (L0_3=703) at bottom and consumes wheel on spell (cast={castId}, wheel={wheelOverflow})");

                // Flipping the order of a scrolled list puts it back at its anchor: the last Level 9 row at the bottom.
                SpellbookKnobs.QuickcastAscending.Set(true);
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(manySnap, excl, null, qBg, qFg, body, small, qIcons);
                castId = 0;
                qc.MouseButton(true, 1, bottomRowX, bottomRowY, 0);
                qc.MouseButton(false, 1, bottomRowX, bottomRowY, 0);
                check.Expect(castId == 793, $"qcascending in the list view ends on L9_3=793 and returns the scroll to its anchor (cast={castId})");
                SpellbookKnobs.QuickcastAscending.Set(false);

                // Turning click-through off restores whole-window capture and right-click window menu.
                SpellbookKnobs.QuickcastCompact.Set(true);
                SpellbookKnobs.QuickcastLocked.Set(true);
                SpellbookKnobs.QuickcastClickThrough.Set(false);
                qBg.Clear(); qFg.Clear(); qIcons.Clear();
                qc.Draw(snap2, excl, null, qBg, qFg, body, small, qIcons);
                bool normalHit = qc.HitTest(emptyTopX, emptyTopY);
                bool normalRmb = qc.MouseButton(true, 3, emptyTopX, emptyTopY, 0);
                qc.MouseButton(false, 3, emptyTopX, emptyTopY, 0);
                check.Expect(normalHit && normalRmb && winCtxCount == 1,
                    $"click-through off restores whole-window hit-test and window context menu (hit={normalHit}, rmb={normalRmb}, winCtx={winCtxCount})");
            }
            finally
            {
                SpellbookKnobs.QuickcastCompact.Set(savedCompact);
                SpellbookKnobs.QuickcastLocked.Set(savedLocked);
                SpellbookKnobs.QuickcastReadyOnly.Set(savedReadyOnly);
                SpellbookKnobs.QuickcastGrowBottom.Set(savedGrowBottom);
                SpellbookKnobs.QuickcastAscending.Set(savedAscending);
                SpellbookKnobs.QuickcastClickThrough.Set(savedClickThrough);
                SpellbookKnobs.QuickcastOpacity.Set(savedOpacity);
                SpellbookKnobs.QuickcastContext.Set(savedCtx);
            }
        }

        CheckIsland(check, body, small);

        log.Info(check.Ok ? "Spellbook.SelfCheck: passed" : "Spellbook.SelfCheck: FAILED");
    }

    /// <summary>29. Quickcast's island: its size follows the spells while the corner it grows from holds still, on
    /// every side; it stays on the screen; only what it shows takes the pointer; and a drag moves the corner.</summary>
    private static void CheckIsland(Checker check, GlyphAtlas body, GlyphAtlas small)
    {
        var place = SpellbookKnobs.IslandPlacement;
        bool compact = SpellbookKnobs.QuickcastCompact.V, locked = SpellbookKnobs.QuickcastLocked.V, island = SpellbookKnobs.QuickcastIsland.V;
        bool through = SpellbookKnobs.QuickcastClickThrough.V, ascending = SpellbookKnobs.QuickcastAscending.V, placed = place.Placed.V;
        int grow = SpellbookKnobs.IslandGrow.V, perLine = SpellbookKnobs.IslandPerLine.V;
        string ctx = SpellbookKnobs.QuickcastContext.V, ap = place.AnchorPoint.V, mode = place.AnchorMode.V;
        float px = place.X.V, py = place.Y.V, ox = place.OffX.V, oy = place.OffY.V;
        try
        {
            SpellbookKnobs.QuickcastCompact.V = true;
            SpellbookKnobs.QuickcastLocked.V = true;
            SpellbookKnobs.QuickcastClickThrough.V = false;
            SpellbookKnobs.QuickcastAscending.V = false;
            SpellbookKnobs.QuickcastContext.V = SpellbookKnobs.ContextOff;
            SpellbookKnobs.QuickcastIsland.V = true;
            SpellbookKnobs.IslandGrow.V = RustHost.IslandGrowAuto;
            SpellbookKnobs.IslandPerLine.V = 4;
            place.AnchorMode.V = UiAnchor.ModeAuto;

            uint castId = 0;
            int menus = 0;
            var qc = new QuickcastWindow { Open = true, OnCast = (e, _) => castId = e.SpellId, OnWindowContextMenu = (_, _) => menus++ };
            qc.AttachFrame(new Window(0, 0, 0, 0));
            var bg = new VertexBatch(body.SolidU, body.SolidV);
            var fg = new VertexBatch(small.SolidU, small.SolidV);
            var icons = new List<SpellIconQuad>();
            var none = new HashSet<uint>();
            SpellbookSnapshot Spells(params int[] perLevel)
            {
                var snap = new SpellbookSnapshot();
                for (int lv = 0; lv < perLevel.Length; lv++)
                    for (int k = 0; k < perLevel[lv]; k++)
                    {
                        uint id = (uint)(700 + lv * 100 + k);
                        snap.ReadySpells.Add(new ReadySpellEntry(id, 0, 10, (byte)lv, 0, 0, false, 2,
                            new SpellInfo { SpellId = id, Name = $"Spell L{lv}_{k}", Icon = "is_mmissile", Defined = true }));
                    }
                return snap;
            }
            void Draw(SpellbookSnapshot snap)
            {
                bg.Clear(); fg.Clear(); icons.Clear();
                qc.Draw(snap, none, null, bg, fg, body, small, icons);
            }
            void At(float x, float y)
            {
                place.SavePosition(x, y, 0f, 0f, 1280, 720);
                qc.Layout(1280, 720, 1f);
            }
            uint CastAt(float x, float y)
            {
                castId = 0;
                qc.MouseButton(true, 1, x, y, 0);
                qc.MouseButton(false, 1, x, y, 0);
                return castId;
            }
            static bool Near(float a, float b) => MathF.Abs(a - b) < 1.01f;
            SpellbookSnapshot few = Spells(0, 1), more = Spells(0, 3, 6);

            // Each quarter of the screen: the corner holds still, the other sides move out, and an emptied list is gone.
            bool grows = true;
            foreach ((float cx, float cy) in new[] { (100f, 100f), (1100f, 100f), (100f, 600f), (1100f, 600f) })
            {
                At(cx, cy);
                bool left = cx > 640f, up = cy > 360f;
                Draw(few);
                float w = qc.W, h = qc.H;
                grows &= Near(left ? qc.X + w : qc.X, cx) && Near(up ? qc.Y + h : qc.Y, cy);
                Draw(more);
                // Four a line: level 2 takes two lines and level 1 one.
                grows &= Near(qc.W, w + 3f * 38f) && Near(qc.H, h + 40f + 38f)
                         && Near(left ? qc.X + qc.W : qc.X, cx) && Near(up ? qc.Y + qc.H : qc.Y, cy);
                Draw(new SpellbookSnapshot());
                grows &= qc.W == 0f && qc.H == 0f && !qc.HitTest(cx, cy);
            }
            check.Expect(grows, "the island grows and shrinks with its spells away from each quarter's corner, and an empty locked one takes no room");

            // Growing right, a level's first icon is beside its label at the left; growing left, both are at the right.
            At(100f, 100f);
            Draw(more);
            uint first = CastAt(qc.X + 10f + 26f + 17f, qc.Y + 10f + 17f), next = CastAt(qc.X + 10f + 26f + 38f + 17f, qc.Y + 10f + 17f);
            At(1100f, 100f);
            Draw(more);
            uint firstL = CastAt(qc.X + qc.W - 10f - 26f - 17f, qc.Y + 10f + 17f), nextL = CastAt(qc.X + qc.W - 10f - 26f - 38f - 17f, qc.Y + 10f + 17f);
            check.Expect((first, next, firstL, nextL) == (900u, 901u, 900u, 901u),
                $"an island growing left runs its icons from the right (right={first},{next}, left={firstL},{nextL})");

            // Level 2's second line holds two of four, so the place of a third is empty and the game's; a label is the island's.
            At(100f, 100f);
            Draw(more);
            float emptyX = qc.X + 10f + 26f + 3f * 38f + 17f, emptyY = qc.Y + 10f + 38f + 17f, labelX = qc.X + 20f, labelY = qc.Y + 10f + 17f;
            bool passes = !qc.HitTest(emptyX, emptyY) && qc.HitTest(labelX, labelY);
            qc.MouseButton(true, 3, labelX, labelY, 0);
            qc.MouseButton(false, 3, labelX, labelY, 0);
            qc.MouseMove(labelX, labelY);
            passes &= menus == 1 && !qc.MouseWheel(1f);
            SpellbookKnobs.QuickcastClickThrough.V = true;
            passes &= !qc.HitTest(labelX, labelY);
            SpellbookKnobs.QuickcastClickThrough.V = false;
            check.Expect(passes, $"an island's empty space and the wheel are the game's, and a level label opens the menu until click-through is on (menus={menus})");

            // More than the screen holds: it fills the height and scrolls, wholly on the screen.
            At(1100f, 300f);
            Draw(Spells(40, 40, 40, 40, 40, 40, 40, 40, 40, 40));
            check.Expect(qc.X >= 0f && qc.Y >= 0f && qc.X + qc.W <= 1280f && qc.Y + qc.H <= 720f && qc.H > 400f,
                $"an island with too many spells stays on the screen (x={qc.X}, y={qc.Y}, w={qc.W}, h={qc.H})");

            // The list view is as wide as its longest name.
            SpellbookKnobs.QuickcastCompact.V = false;
            At(100f, 100f);
            Draw(few);
            float shortW = qc.W;
            SpellbookSnapshot named = Spells(0, 1);
            named.ReadySpells.Add(new ReadySpellEntry(950, 0, 10, 1, 0, 0, false, 2,
                new SpellInfo { SpellId = 950, Name = "A Spell With a Rather Long Name", Icon = "is_mmissile", Defined = true }));
            Draw(named);
            check.Expect(qc.W > shortW, $"the island's list view is as wide as its longest name (short={shortW}, long={qc.W})");
            SpellbookKnobs.QuickcastCompact.V = true;

            // Unlocked, an empty island still shows its strip; dragging it across the screen turns the island around.
            SpellbookKnobs.QuickcastLocked.V = false;
            At(100f, 100f);
            Draw(new SpellbookSnapshot());
            bool strip = qc.W > 0f && qc.HitTest(qc.X + 5f, qc.Y + 4f);
            Draw(more);
            float gx = qc.X + 30f, gy = qc.Y + 4f, dw = qc.W, dh = qc.H;
            strip &= qc.MouseButton(true, 1, gx, gy, 0);
            qc.MouseMove(gx + 900f, gy + 400f);
            float movedX = qc.X, movedY = qc.Y;
            Draw(more);
            strip &= qc.MouseButton(false, 1, gx + 900f, gy + 400f, 0);
            check.Expect(strip && Near(qc.X, movedX) && Near(qc.Y, movedY) && qc.X > 900f && Near(qc.CornerX, movedX + dw) && Near(qc.CornerY, movedY + dh),
                $"the strip moves the island, which then grows from its far corner (x={qc.X}, y={qc.Y}, corner={qc.CornerX},{qc.CornerY})");

            // Back to a window: its own place and size, untouched by the island's.
            SpellbookKnobs.QuickcastIsland.V = false;
            qc.Layout(1280, 720, 1f);
            check.Expect(!qc.Island && qc.W >= 140f && qc.H >= 100f, $"leaving island mode brings the window back (w={qc.W}, h={qc.H})");
        }
        finally
        {
            SpellbookKnobs.QuickcastCompact.V = compact;
            SpellbookKnobs.QuickcastLocked.V = locked;
            SpellbookKnobs.QuickcastIsland.V = island;
            SpellbookKnobs.QuickcastClickThrough.V = through;
            SpellbookKnobs.QuickcastAscending.V = ascending;
            SpellbookKnobs.QuickcastContext.V = ctx;
            SpellbookKnobs.IslandGrow.V = grow;
            SpellbookKnobs.IslandPerLine.V = perLine;
            place.AnchorMode.V = mode;
            place.AnchorPoint.V = ap;
            place.X.V = px; place.Y.V = py;
            place.OffX.V = ox; place.OffY.V = oy;
            place.Placed.V = placed;
        }
    }

    private static SpellbookSnapshot SnapWithCosts(byte ownedMetaMask, string charKey = "")
    {
        var snap = new SpellbookSnapshot { OwnedMetaMask = ownedMetaMask, CharacterKey = charKey };
        snap.MetaCosts[1] = 2;
        snap.MetaCosts[2] = 1;
        snap.MetaCosts[3] = 3;
        snap.MetaCosts[4] = 4;
        snap.MetaCosts[5] = 1;
        snap.MetaCosts[6] = 1;
        return snap;
    }
}
