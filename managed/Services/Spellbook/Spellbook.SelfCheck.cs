using System;
using System.Text;
using CX.Framework;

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
    }
}
