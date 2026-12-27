using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>
/// The tab-target mode's pure decisions: candidate cycling, cast verdicts, click-to-lock filtering, out-of-combat
/// lock expiry, invalidated-target action queue cleanup, and target-frame geometry. No native reads;
/// <see cref="TabTargetService"/> and <see cref="TabTargetFrame"/> act on the verdicts, and nothing here allocates.
/// </summary>
internal static class TabTargetCore
{
    /// <summary>Ring and candidate ceiling. ponytail: 64 is more than any fight puts in view; a bigger area
    /// simply drops the farthest candidates, which is what the range knob does anyway.</summary>
    internal const int MaxCandidates = 64;

    internal struct Candidate
    {
        public uint Id;
        /// <summary>Pixels from the screen centre.</summary>
        public float ScreenDist;
        /// <summary>Metres from the player.</summary>
        public float Range;
        public bool Hostile;
        /// <summary>The engine object type byte: 5 creature, 9 placeable, 0xa door.</summary>
        public byte Type;
        public bool Party;
    }

    internal const byte TypeCreature = 5, TypeItem = 6, TypeTrigger = 7, TypePlaceable = 9, TypeDoor = 0xa;  // not-an-offset: an object type enum, the trigger's from the CNWCTrigger ctor
    internal const uint ObjectInvalid = 0x7f000000u;  // not-an-offset: engine OBJECT_INVALID sentinel

    internal enum TargetFilter : byte { Hostile = 0, All = 1, Party = 2, Friendly = 3 }
    internal enum CastMode { Normal, Quick, Preview }
    internal enum CastEvent { Open, Release, Cancel }
    internal enum CastVerdict { LeaveUp, FireAtLock, FireAtCursor, Cancel }
    internal enum ClickVerdict { Vanilla, LockOnly, LockAndVanilla }
    internal enum DropReason { None, Dead, Filter, OffScreen, OutOfCombat }

    /// <summary>Target-frame metrics in screen px: outer rect, portrait box, text column, close button, and accent bar.</summary>
    internal readonly struct FrameRects
    {
        public readonly float X, Y, W, H;
        public readonly float AccentX0, AccentX1;
        public readonly float PortraitX, PortraitY, PortraitW, PortraitH;
        public readonly bool HasPortrait;
        public readonly float TextX, TextRight;
        public readonly float CloseX, CloseY, CloseSize;

        public FrameRects(float x, float y, float w, float h, float accentX0, float accentX1,
                          bool hasPortrait, float px, float py, float pw, float ph,
                          float textX, float textRight, float closeX, float closeY, float closeSize)
        {
            X = x; Y = y; W = w; H = h;
            AccentX0 = accentX0; AccentX1 = accentX1;
            HasPortrait = hasPortrait; PortraitX = px; PortraitY = py; PortraitW = pw; PortraitH = ph;
            TextX = textX; TextRight = textRight;
            CloseX = closeX; CloseY = closeY; CloseSize = closeSize;
        }

        public bool Contains(float px, float py) => px >= X && px < X + W && py >= Y && py < Y + H;
        public bool CloseContains(float px, float py) => px >= CloseX && px < CloseX + CloseSize && py >= CloseY && py < CloseY + CloseSize;
    }

    internal const float FrameBaseW = 240f, FrameBaseH = 58f, FrameDefaultTop = 24f;
    internal const float FramePad = 7f, FrameAccentW = 3f, FrameCloseBase = 18f, FramePortraitBaseH = 44f;

    /// <summary>What a left-click on an object does: hostile creatures lock-and-attack when <paramref name="clickAttack"/>,
    /// <paramref name="actionHeld"/>, or a double-click on the already-locked hostile (<paramref name="doubleClick"/>) is set;
    /// non-matching creatures keep vanilla actions, and a second click on an already-locked ally or object acts on it so nothing
    /// is permanently blocked.</summary>
    internal static ClickVerdict Click(byte kind, bool dead, bool hostile, bool party, TargetFilter filter, bool objects,
                                       bool alreadyLocked, bool doubleClick, bool actionHeld, bool clickAttack)
        => (ClickVerdict)RustHost.TabTargetClick(kind, dead, hostile, party, (byte)filter, objects, alreadyLocked, doubleClick, actionHeld, clickAttack);

    /// <summary>Temporary cast-mode flip while holding a target-selection key: automatic modes drop to Normal (manual
    /// targeting without breaking lock), and Normal promotes to Quick (auto-cast at lock).</summary>
    internal static CastMode EffectiveCastMode(CastMode mode, bool selectKeyHeld)
        => (CastMode)RustHost.TabTargetEffectiveCastMode((byte)mode, selectKeyHeld);

    /// <summary>Whether releasing a target-selection key should cycle targets: only short taps not consumed as a cast modifier.</summary>
    internal static bool ShouldCycleOnRelease(bool usedAsModifier, ulong heldMs, ulong holdThresholdMs)
        => RustHost.TabTargetShouldCycleOnRelease(usedAsModifier, heldMs, holdThresholdMs);

    /// <summary>Whether a click on <paramref name="id"/> counts as a double-click of <paramref name="lastId"/> within
    /// <paramref name="windowMs"/>.</summary>
    internal static bool IsDoubleClickHit(uint lastId, uint id, ulong elapsedMs, ulong windowMs)
        => RustHost.TabTargetIsDoubleClickHit(lastId, id, elapsedMs, windowMs);

    /// <summary>Whether the held lock should drop on this tick: dead creature, creature no longer matching its filter,
    /// off-screen target (unless <paramref name="allowOffscreen"/> is set for locked allies), or idle out of combat
    /// past <paramref name="clearAfterSec"/>.</summary>
    internal static bool ShouldDrop(byte kind, bool dead, bool hostile, bool party, TargetFilter filter, bool inView,
                                    bool allowOffscreen, bool inCombat, long idleMs, float clearAfterSec, out DropReason reason)
    {
        reason = (DropReason)RustHost.TabTargetShouldDrop(
            kind, dead, hostile, party, (byte)filter, inView, allowOffscreen, inCombat, idleMs, clearAfterSec);
        return reason != DropReason.None;
    }

    /// <summary>Whether the player's server-streamed attack target (<paramref name="aiTarget"/>) should take the
    /// tab-target lock on an attack-target transition, preserving manual locks and manual clears.</summary>
    internal static uint FollowAttackTarget(
        bool autoTarget, TargetFilter filter, bool objects, uint curLock, bool curLockAuto,
        uint prevAiTarget, uint aiTarget, byte aiTargetKind, bool aiTargetHostile)
        => RustHost.TabTargetFollowAttack(
            autoTarget, (byte)filter, objects, curLock, curLockAuto, prevAiTarget, aiTarget, aiTargetKind, aiTargetHostile);

    /// <summary>Whether dropping a locked target should automatically acquire the next hostile enemy (only on
    /// <see cref="DropReason.Dead"/> for a hostile creature under a hostile-permitting filter).</summary>
    internal static bool ShouldAutoRetargetOnDrop(
        bool autoTarget, DropReason dropReason, byte kind, bool hostile, TargetFilter filter)
        => RustHost.TabTargetShouldAutoRetarget(autoTarget, (byte)dropReason, kind, hostile, (byte)filter);

    /// <summary>Pick the nearest living hostile creature within <paramref name="maxRange"/> (excluding
    /// <paramref name="excludeId"/>), preferring enemies marked in combat by <paramref name="combatMask"/>.</summary>
    internal static uint PickNearestHostile(
        ReadOnlySpan<Candidate> live, ulong combatMask, float maxRange, uint excludeId)
    {
        int count = live.Length;
        RustTabCandidate[]? heap = count > 256 ? new RustTabCandidate[count] : null;
        Span<RustTabCandidate> buf = heap != null ? heap : stackalloc RustTabCandidate[count];
        for (int i = 0; i < count; i++)
        {
            ref readonly Candidate c = ref live[i];
            buf[i] = new RustTabCandidate
            {
                Id = c.Id,
                ScreenDist = c.ScreenDist,
                Range = c.Range,
                Hostile = c.Hostile ? (byte)1 : (byte)0,
                Kind = c.Type,
                Party = c.Party ? (byte)1 : (byte)0,
            };
        }
        return RustHost.TabTargetPickNearestHostile(buf, combatMask, maxRange, excludeId);
    }

    /// <summary>Fold one <c>actions.2da</c> row's <c>LABEL</c> into the data-driven cancel bitmask.</summary>
    internal static ulong CancelMaskAdd(ulong mask, ushort row, string label)
        => RustHost.TabTargetCancelMaskAdd(mask, row, label);

    /// <summary>Whether a queued action targeting <paramref name="targetId"/> should be cancelled when
    /// <paramref name="invalidTargetId"/> dies or becomes invalid.</summary>
    internal static bool ShouldCancelQueuedAction(
        ushort actionType, ulong cancelMask, uint targetId, uint invalidTargetId)
        => RustHost.TabTargetShouldCancelAction(actionType, cancelMask, targetId, invalidTargetId);

    /// <summary>Fraction of the out-of-combat lock grace remaining (1 in combat or with auto-clear off, draining to 0).</summary>
    internal static float IdleRemaining(bool inCombat, long idleMs, float clearAfterSec)
        => RustHost.TabTargetIdleRemaining(inCombat, idleMs, clearAfterSec);

    /// <summary>Target-frame layout in screen px, clamped inside (<paramref name="vw"/>, <paramref name="vh"/>). Defaults
    /// to top-centre when not yet placed; portrait shifts the text column right when present, and a text block of
    /// <paramref name="textH"/> px taller than the frame holds makes it grow.</summary>
    internal static FrameRects LayoutFrame(float vw, float vh, float scale, bool placed, float savedX, float savedY,
                                           bool hasPortrait, float portraitAspect, float textH)
    {
        RustTabFrameRects r = RustHost.TabTargetLayoutFrame(
            vw, vh, scale, placed, savedX, savedY, hasPortrait, portraitAspect, textH);
        return new FrameRects(
            r.X, r.Y, r.W, r.H, r.AccentX0, r.AccentX1, r.HasPortrait != 0,
            r.PortraitX, r.PortraitY, r.PortraitW, r.PortraitH, r.TextX, r.TextRight,
            r.CloseX, r.CloseY, r.CloseSize);
    }

    /// <summary>What a target mode does at <paramref name="ev"/>. Normal never fires for us; Quick fires on
    /// open at the lock when one is held and the mode fires at an object (respecting <paramref name="manualArea"/>
    /// for ground-capable spells), else leaves the target cursor up; Preview leaves the mode up on open and fires on
    /// release (at the lock when held and firing at an object, else at the cursor).</summary>
    internal static CastVerdict Decide(CastMode mode, bool hasLock, bool takesObject, bool allowsGround, bool manualArea, CastEvent ev)
        => (CastVerdict)RustHost.TabTargetDecide((byte)mode, hasLock, takesObject, allowsGround, manualArea, (byte)ev);

    /// <summary>Does <paramref name="c"/> pass the knobs? Creatures by <paramref name="filter"/>; placeables and doors
    /// only with <paramref name="objects"/>.</summary>
    internal static bool Passes(in Candidate c, TargetFilter filter, bool objects, float maxRange)
        => RustHost.TabTargetPasses(new RustTabCandidate
        {
            Id = c.Id,
            ScreenDist = c.ScreenDist,
            Range = c.Range,
            Hostile = c.Hostile ? (byte)1 : (byte)0,
            Kind = c.Type,
            Party = c.Party ? (byte)1 : (byte)0,
        }, (byte)filter, objects, maxRange);

    /// <summary>The next lock. <paramref name="ring"/> / <paramref name="ringCount"/> are the persistent cycle
    /// order (see the class summary). Returns <paramref name="held"/> unchanged when nothing passes the filter
    /// or nothing else on the ring is live.</summary>
    internal static uint Cycle(ReadOnlySpan<Candidate> live, TargetFilter filter, bool objects, float maxRange,
                               uint held, bool reverse, Span<uint> ring, ref int ringCount)
    {
        int count = live.Length;
        RustTabCandidate[]? heap = count > 256 ? new RustTabCandidate[count] : null;
        Span<RustTabCandidate> buf = heap != null ? heap : stackalloc RustTabCandidate[count];
        for (int i = 0; i < count; i++)
        {
            ref readonly Candidate c = ref live[i];
            buf[i] = new RustTabCandidate
            {
                Id = c.Id,
                ScreenDist = c.ScreenDist,
                Range = c.Range,
                Hostile = c.Hostile ? (byte)1 : (byte)0,
                Kind = c.Type,
                Party = c.Party ? (byte)1 : (byte)0,
            };
        }
        return RustHost.TabTargetCycle(buf, (byte)filter, objects, maxRange, held, reverse, ring, ref ringCount);
    }

    /// <summary>The cycle, click-attack, cast-verdict, queue-cleanup, and layout cases off-device, run from Initialize.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Candidate C(uint id, float px, float m = 5f, bool hostile = true, byte type = TypeCreature, bool party = false)
            => new() { Id = id, ScreenDist = px, Range = m, Hostile = hostile, Type = type, Party = party };

        uint[] ring = new uint[MaxCandidates];
        int rc = 0;
        Candidate[] live = { C(30, 300f), C(10, 100f), C(20, 200f) };
        uint Next(uint held, bool rev = false, TargetFilter filter = TargetFilter.Hostile, bool objects = false, float range = 100f)
            => Cycle(live, filter, objects, range, held, rev, ring, ref rc);

        check.Expect(Next(0) == 10, "no lock: the candidate nearest the screen centre wins");
        check.Expect(Next(10) == 20 && Next(20) == 30, "lock present: the next in ring order");
        check.Expect(Next(30) == 10, "the ring wraps at the end");
        check.Expect(Next(10, rev: true) == 30 && Next(30, rev: true) == 20, "reverse steps back and wraps at the start");

        live = new[] { C(20, 50f), C(30, 300f), C(10, 100f) };
        check.Expect(Next(20) == 30, "the ring is stable: the order does not follow a candidate that moved nearer");
        live = new[] { C(20, 50f), C(30, 300f), C(10, 100f), C(40, 20f) };
        check.Expect(Next(30) == 40 && Next(40) == 10, "a newcomer joins the end of the ring and the ring still wraps");
        live = new[] { C(30, 300f), C(10, 100f) };
        check.Expect(Next(10) == 30, "an id that left the candidate list is skipped");
        check.Expect(Next(99) == 10, "a lock no longer in the list behaves as no lock");
        live = Array.Empty<Candidate>();
        check.Expect(Next(10) == 10 && Next(0) == 0, "an empty list leaves the lock unchanged");

        rc = 0;
        live = new[] { C(1, 10f, hostile: false), C(2, 20f), C(3, 30f, hostile: false, party: true) };
        check.Expect(Next(0, filter: TargetFilter.Hostile) == 2, "Hostile filter drops non-hostiles");
        rc = 0;
        check.Expect(Next(0, filter: TargetFilter.All) == 1, "All filter keeps every creature");
        rc = 0;
        check.Expect(Next(0, filter: TargetFilter.Party) == 3, "Party filter picks only non-hostile party members");
        rc = 0;
        check.Expect(Next(0, filter: TargetFilter.Friendly) == 1 && Next(1, filter: TargetFilter.Friendly) == 3,
            "Friendly filter cycles non-hostiles and skips hostiles");

        rc = 0;
        live = new[] { C(1, 10f, m: 50f), C(2, 20f, m: 5f) };
        check.Expect(Next(0, range: 30f) == 2, "an out-of-range candidate is dropped");
        rc = 0;
        live = new[] { C(1, 10f, type: TypePlaceable), C(2, 20f, type: TypeDoor), C(3, 30f) };
        check.Expect(Next(0) == 3, "placeables and doors are out by default");
        rc = 0;
        check.Expect(Next(0, objects: true) == 1, "the objects knob lets them in");
        rc = 0;
        live = new[] { C(1, 10f, hostile: false, type: TypePlaceable) };
        check.Expect(Next(0, objects: true) == 1, "the hostility filter does not apply to a placeable");

        // Cast verdicts including hybrid ground+object area spells
        check.Expect(Decide(CastMode.Normal, true, true, false, false, CastEvent.Open) == CastVerdict.LeaveUp
          && Decide(CastMode.Normal, false, false, true, false, CastEvent.Open) == CastVerdict.LeaveUp, "Normal leaves every mode up");
        check.Expect(Decide(CastMode.Quick, true, true, false, false, CastEvent.Open) == CastVerdict.FireAtLock, "Quick + lock + object mode fires at the lock");
        check.Expect(Decide(CastMode.Quick, true, true, true, false, CastEvent.Open) == CastVerdict.FireAtLock, "Quick + hybrid AoE fires at the lock when manualArea is off");
        check.Expect(Decide(CastMode.Quick, true, true, true, true, CastEvent.Open) == CastVerdict.LeaveUp, "Quick + hybrid AoE leaves manual targeting up when manualArea is on");
        check.Expect(Decide(CastMode.Quick, true, true, false, true, CastEvent.Open) == CastVerdict.FireAtLock, "Quick + pure single-target still fires at the lock when manualArea is on");
        check.Expect(Decide(CastMode.Quick, false, true, false, false, CastEvent.Open) == CastVerdict.LeaveUp, "Quick without a lock leaves normal targeting up");
        check.Expect(Decide(CastMode.Quick, true, false, true, false, CastEvent.Open) == CastVerdict.LeaveUp, "Quick + ground-only mode leaves normal targeting up even with a lock");
        check.Expect(Decide(CastMode.Preview, true, true, false, false, CastEvent.Open) == CastVerdict.LeaveUp, "Preview leaves the mode up on open");
        check.Expect(Decide(CastMode.Preview, true, true, false, false, CastEvent.Release) == CastVerdict.FireAtLock, "Preview fires at the lock on release");
        check.Expect(Decide(CastMode.Preview, true, true, true, true, CastEvent.Release) == CastVerdict.FireAtCursor, "Preview + hybrid AoE + manualArea fires at the cursor on release");
        check.Expect(Decide(CastMode.Preview, false, false, true, false, CastEvent.Release) == CastVerdict.FireAtCursor, "Preview + ground mode fires at the cursor on release");
        check.Expect(Decide(CastMode.Preview, true, true, false, false, CastEvent.Cancel) == CastVerdict.Cancel, "a cancel before release cancels");
        check.Expect(Decide(CastMode.Quick, true, true, false, false, CastEvent.Release) == CastVerdict.LeaveUp, "a stray release under Quick does nothing");

        // Temporary manual/automatic cast-mode flip while holding CycleKey / AllyKey, plus tap-vs-hold cycle gate
        check.Expect(EffectiveCastMode(CastMode.Normal, false) == CastMode.Normal
          && EffectiveCastMode(CastMode.Quick, false) == CastMode.Quick
          && EffectiveCastMode(CastMode.Preview, false) == CastMode.Preview,
            "without a held target-selection key, the cast mode stays as configured");
        check.Expect(EffectiveCastMode(CastMode.Quick, true) == CastMode.Normal
          && EffectiveCastMode(CastMode.Preview, true) == CastMode.Normal
          && EffectiveCastMode(CastMode.Normal, true) == CastMode.Quick,
            "holding a target-selection key flips automatic modes to manual and Normal to Quick");
        check.Expect(ShouldCycleOnRelease(usedAsModifier: false, heldMs: 80, holdThresholdMs: 300)
          && !ShouldCycleOnRelease(usedAsModifier: false, heldMs: 300, holdThresholdMs: 300)
          && !ShouldCycleOnRelease(usedAsModifier: true, heldMs: 40, holdThresholdMs: 300),
            "only short unconsumed taps cycle on release; holds and modifier-consumed presses preserve the lock");
        check.Expect(IsDoubleClickHit(42u, 42u, 180, 500) && IsDoubleClickHit(42u, 42u, 500, 500)
          && !IsDoubleClickHit(42u, 42u, 501, 500) && !IsDoubleClickHit(42u, 43u, 100, 500)
          && !IsDoubleClickHit(0u, 0u, 100, 500),
            "double-click hit requires a non-zero matching target id within the double-click window");

        // Click-to-lock + click-attack parity: independent oracle for native parity vs pure-caster lock-only + double-click attack
        check.Expect(Click(TypeCreature, dead: false, hostile: false, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "Hostile filter leaves friendly NPC clicks to vanilla dialogue");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.LockAndVanilla,
            "clickAttack on locks a living hostile creature AND runs vanilla attack (native parity)");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: true, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.LockAndVanilla,
            "re-clicking an already-locked hostile with clickAttack on still attacks");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: false) == ClickVerdict.LockOnly,
            "clickAttack off (pure caster) locks a living hostile creature without attacking");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: true, doubleClick: false, actionHeld: false, clickAttack: false) == ClickVerdict.LockOnly,
            "a slow single re-click on an already-locked hostile with clickAttack off still does not send a melee attack");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: true, doubleClick: true, actionHeld: false, clickAttack: false) == ClickVerdict.LockAndVanilla,
            "double-left-clicking a hostile with clickAttack off selectively attacks it");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: true, actionHeld: false, clickAttack: false) == ClickVerdict.LockOnly,
            "an unlocked hostile does not attack on a stray double-click flag");
        check.Expect(Click(TypeCreature, dead: true, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "a dead creature is loot, never click-locked");
        check.Expect(Click(TypeCreature, dead: false, hostile: false, party: false, TargetFilter.All, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.LockOnly,
            "All-creatures filter locks a friendly creature on first click");
        check.Expect(Click(TypeCreature, dead: false, hostile: false, party: false, TargetFilter.All, objects: false, alreadyLocked: true, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "All-creatures filter lets a second click on an already-locked friendly open dialogue");
        check.Expect(Click(TypeCreature, dead: false, hostile: false, party: true, TargetFilter.Party, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.LockOnly,
            "Party filter locks a party member on first click");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Party, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "Party filter leaves hostile clicks to vanilla attack without clobbering the party lock");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: true, clickAttack: false) == ClickVerdict.LockAndVanilla,
            "action camera held keeps the vanilla click alongside the lock");
        check.Expect(Click(TypePlaceable, dead: false, hostile: false, party: false, TargetFilter.Hostile, objects: false, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "placeables keep vanilla click when Objects is off");
        check.Expect(Click(TypeDoor, dead: false, hostile: false, party: false, TargetFilter.Hostile, objects: true, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.LockOnly,
            "doors lock on first click when Objects is on");
        check.Expect(Click(TypeDoor, dead: false, hostile: false, party: false, TargetFilter.Hostile, objects: true, alreadyLocked: true, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "a second click on an already-locked door opens it");
        check.Expect(Click(TypeItem, dead: false, hostile: false, party: false, TargetFilter.All, objects: true, alreadyLocked: false, doubleClick: false, actionHeld: false, clickAttack: true) == ClickVerdict.Vanilla,
            "loose items never click-lock");

        // Lock drop + off-camera ally retention + out-of-combat countdown
        check.Expect(ShouldDrop(TypeCreature, dead: true, hostile: true, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r0) && r0 == DropReason.Dead,
            "a dead creature drops immediately even in combat");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: false, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r1) && r1 == DropReason.Filter,
            "a creature that turns non-hostile under Hostile-only drops immediately");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: false, party: true, TargetFilter.Party, inView: false, allowOffscreen: true, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r2) && r2 == DropReason.None,
            "a locked party ally stays locked even off-camera");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, inView: false, allowOffscreen: false, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r3) && r3 == DropReason.OffScreen,
            "an off-screen hostile target drops");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: true, idleMs: 10000, clearAfterSec: 5f, out _),
            "in combat never times out");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: false, idleMs: 4999, clearAfterSec: 5f, out _),
            "out of combat stays locked before the grace period elapses");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: false, idleMs: 5000, clearAfterSec: 5f, out DropReason r4) && r4 == DropReason.OutOfCombat,
            "out of combat drops once the grace period elapses");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, party: false, TargetFilter.Hostile, inView: true, allowOffscreen: false, inCombat: false, idleMs: 99999, clearAfterSec: 0f, out _),
            "clearAfter = 0 disables out-of-combat auto-clear");
        check.Expect(IdleRemaining(inCombat: true, idleMs: 4000, clearAfterSec: 5f) == 1f, "in combat reports full bar");
        check.Expect(IdleRemaining(inCombat: false, idleMs: 2500, clearAfterSec: 5f) is > 0.49f and < 0.51f, "halfway through grace reports 0.5");
        check.Expect(IdleRemaining(inCombat: false, idleMs: 8000, clearAfterSec: 5f) == 0f, "past grace clamps to 0");

        // Auto-target attack-target following and dead-target enemy retargeting
        check.Expect(FollowAttackTarget(true, TargetFilter.Hostile, false, 0u, false, 0u, 20u, TypeCreature, true) == 20u
            && FollowAttackTarget(true, TargetFilter.Hostile, false, 10u, false, 10u, 20u, TypeCreature, true) == 20u
            && FollowAttackTarget(true, TargetFilter.Hostile, false, 30u, true, 10u, 20u, TypeCreature, true) == 20u,
            "auto-target follows a new attack target when unlocked, holding the previous attack target, or holding an auto-acquired lock");
        check.Expect(FollowAttackTarget(true, TargetFilter.Hostile, false, 0u, false, 20u, 20u, TypeCreature, true) == 0u
            && FollowAttackTarget(true, TargetFilter.Hostile, false, 99u, false, 10u, 20u, TypeCreature, true) == 0u
            && FollowAttackTarget(false, TargetFilter.Hostile, false, 0u, false, 0u, 20u, TypeCreature, true) == 0u
            && FollowAttackTarget(true, TargetFilter.Party, false, 0u, false, 0u, 20u, TypeCreature, true) == 0u,
            "auto-target preserves manual clears, distinct manual locks, toggle-off, and non-hostile filters");
        check.Expect(ShouldAutoRetargetOnDrop(true, DropReason.Dead, TypeCreature, true, TargetFilter.Hostile)
            && ShouldAutoRetargetOnDrop(true, DropReason.Dead, TypeCreature, true, TargetFilter.All)
            && !ShouldAutoRetargetOnDrop(false, DropReason.Dead, TypeCreature, true, TargetFilter.Hostile)
            && !ShouldAutoRetargetOnDrop(true, DropReason.OffScreen, TypeCreature, true, TargetFilter.Hostile)
            && !ShouldAutoRetargetOnDrop(true, DropReason.OutOfCombat, TypeCreature, true, TargetFilter.Hostile)
            && !ShouldAutoRetargetOnDrop(true, DropReason.Dead, TypeCreature, false, TargetFilter.All)
            && !ShouldAutoRetargetOnDrop(true, DropReason.Dead, TypeCreature, true, TargetFilter.Party),
            "dead-target auto-retarget only fires on dead hostiles when enabled and filter permits hostiles");
        Candidate[] pack =
        {
            C(10, 50f, m: 2f, hostile: true),
            C(20, 200f, m: 6f, hostile: true),
            C(30, 10f, m: 4f, hostile: true),
            C(40, 5f, m: 1f, hostile: false),
            C(50, 15f, m: 4f, hostile: true),
        };
        check.Expect(PickNearestHostile(pack, 1ul << 1, 30f, 10u) == 20u
            && PickNearestHostile(pack, 0ul, 30f, 10u) == 30u
            && PickNearestHostile(pack, 0ul, 3f, 10u) == 0u,
            "nearest hostile picker prefers in-combat hostiles, then closest range, then screen distance");

        // Data-driven action queue cleanup: mask built from actions.2da LABEL entries (AttackObject excluded)
        ulong cancelMask = 0;
        (ushort row, string label)[] actionRows =
        {
            (0, "MoveToPoint"), (3, "AttackObject"), (4, "CastSpell"), (7, "DialogObject"),
            (15, "UseObject"), (16, "AnimalEmpathy"), (18, "Taunt"), (19, "ItemCastSpell"),
            (31, "CounterSpell"), (33, "Heal"), (34, "PickPocket"), (35, "Follow"),
            (38, "Barter"), (42, "DefensiveStance"), (43, "RandomWalk"), (55, "CastSpell"),
        };
        foreach ((ushort row, string label) in actionRows) cancelMask = CancelMaskAdd(cancelMask, row, label);

        check.Expect(ShouldCancelQueuedAction(4, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(16, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(18, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(19, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(31, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(33, cancelMask, 42u, 42u)
            && ShouldCancelQueuedAction(55, cancelMask, 42u, 42u),
            "actions.2da spell/ability rows cancel by label regardless of row index");
        check.Expect(!ShouldCancelQueuedAction(3, cancelMask, 42u, 42u),
            "AttackObject is never cancelled so server Cleave, Circle Kick, and melee auto-retarget stay intact");
        check.Expect(!ShouldCancelQueuedAction(20, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(99, cancelMask, 42u, 42u),
            "unmasked and out-of-range action types are never cancelled");
        check.Expect(!ShouldCancelQueuedAction(4, cancelMask, 99u, 42u)
            && !ShouldCancelQueuedAction(4, cancelMask, ObjectInvalid, ObjectInvalid),
            "actions targeting another still-valid creature or ground location are preserved");
        check.Expect(!ShouldCancelQueuedAction(0, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(7, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(15, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(34, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(35, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(38, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(42, cancelMask, 42u, 42u)
            && !ShouldCancelQueuedAction(43, cancelMask, 42u, 42u),
            "movement, dialogue, use-object, pickpocket, follow, barter, stance, and random-walk actions are never cancelled");

        // Target frame geometry: hand-calculated 1920x1080 at scale 1 (240x58 -> X = 840, Y = 24).
        FrameRects def = LayoutFrame(1920f, 1080f, 1f, placed: false, savedX: 0f, savedY: 0f, hasPortrait: true, portraitAspect: 0.64f, textH: 0f);
        check.Expect(def.X == 840f && def.Y == 24f && def.W == 240f && def.H == 58f, $"default frame sits top-centre: ({def.X},{def.Y}) {def.W}x{def.H}");
        check.Expect(def.PortraitW == 28f && def.PortraitH == 44f && def.TextX > def.PortraitX + def.PortraitW && def.TextRight < def.CloseX,
            "portrait occupies 28x44 left of the text column, and text stops before the close button");
        check.Expect(def.Contains(def.X + 10f, def.Y + 10f) && !def.Contains(def.X - 1f, def.Y + 10f), "outer hit-test matches frame rect");
        check.Expect(def.CloseContains(def.CloseX + 5f, def.CloseY + 5f) && !def.CloseContains(def.TextX, def.CloseY + 5f), "close button hit-test is distinct from body");
        FrameRects noPort = LayoutFrame(1920f, 1080f, 1f, placed: false, savedX: 0f, savedY: 0f, hasPortrait: false, portraitAspect: 0.64f, textH: 0f);
        check.Expect(noPort.TextX < def.TextX, "without a portrait, the text column shifts left");
        FrameRects clamped = LayoutFrame(800f, 600f, 1f, placed: true, savedX: 900f, savedY: -50f, hasPortrait: false, portraitAspect: 0.64f, textH: 0f);
        check.Expect(clamped.X == 560f && clamped.Y == 0f, $"saved position clamps inside viewport: ({clamped.X},{clamped.Y})");
        FrameRects tall = LayoutFrame(1920f, 1080f, 1f, placed: false, savedX: 0f, savedY: 0f, hasPortrait: true, portraitAspect: 0.64f, textH: 86f);
        check.Expect(tall.H == 100f && tall.W == def.W && tall.CloseY == def.CloseY, $"nameplate lines grow the frame down by their own height and its padding: {tall.H}");

        log.Info(check.Ok ? "TabTargetCore.SelfCheck: passed" : "TabTargetCore.SelfCheck: FAILED");
    }
}
