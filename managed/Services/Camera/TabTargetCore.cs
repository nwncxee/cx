using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>
/// The tab-target mode's pure decisions: candidate cycling, cast verdicts, click-to-lock filtering, out-of-combat
/// lock expiry, and target-frame geometry. No native reads; <see cref="TabTargetService"/> and
/// <see cref="TabTargetFrame"/> act on the verdicts, and nothing here allocates.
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
    }

    internal const byte TypeCreature = 5, TypeItem = 6, TypeTrigger = 7, TypePlaceable = 9, TypeDoor = 0xa;  // not-an-offset: an object type enum, the trigger's from the CNWCTrigger ctor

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

    /// <summary>What a left-click on an object does: non-hostile creatures under Hostile-only keep their vanilla action
    /// (dialogue), and a second click on an already-locked ally or object acts on it so nothing is permanently blocked.</summary>
    internal static ClickVerdict Click(byte kind, bool dead, bool hostile, bool hostileOnly, bool objects,
                                       bool alreadyLocked, bool actionHeld)
    {
        if (kind == TypeCreature)
        {
            if (dead) return ClickVerdict.Vanilla;
            if (hostileOnly && !hostile) return ClickVerdict.Vanilla;
            if (!hostile && alreadyLocked) return ClickVerdict.Vanilla;
            return actionHeld ? ClickVerdict.LockAndVanilla : ClickVerdict.LockOnly;
        }
        if (kind is TypePlaceable or TypeDoor)
        {
            if (!objects || alreadyLocked) return ClickVerdict.Vanilla;
            return actionHeld ? ClickVerdict.LockAndVanilla : ClickVerdict.LockOnly;
        }
        return ClickVerdict.Vanilla;
    }

    /// <summary>Whether the held lock should drop on this tick: dead creature, creature no longer matching the hostile
    /// filter, off-screen target, or idle out of combat past <paramref name="clearAfterSec"/>.</summary>
    internal static bool ShouldDrop(byte kind, bool dead, bool hostile, bool hostileOnly, bool inView,
                                    bool inCombat, long idleMs, float clearAfterSec, out DropReason reason)
    {
        if (kind == TypeCreature && dead) { reason = DropReason.Dead; return true; }
        if (kind == TypeCreature && hostileOnly && !hostile) { reason = DropReason.Filter; return true; }
        if (!inView) { reason = DropReason.OffScreen; return true; }
        if (!inCombat && clearAfterSec > 0f && idleMs >= (long)(clearAfterSec * 1000f))
        {
            reason = DropReason.OutOfCombat;
            return true;
        }
        reason = DropReason.None;
        return false;
    }

    /// <summary>Fraction of the out-of-combat lock grace remaining (1 in combat or with auto-clear off, draining to 0).</summary>
    internal static float IdleRemaining(bool inCombat, long idleMs, float clearAfterSec)
    {
        if (inCombat || clearAfterSec <= 0f || idleMs <= 0L) return 1f;
        float total = clearAfterSec * 1000f;
        return Math.Clamp(1f - idleMs / total, 0f, 1f);
    }

    /// <summary>Target-frame layout in screen px, clamped inside (<paramref name="vw"/>, <paramref name="vh"/>). Defaults
    /// to top-centre when not yet placed; portrait shifts the text column right when present.</summary>
    internal static FrameRects LayoutFrame(float vw, float vh, float scale, bool placed, float savedX, float savedY,
                                           bool hasPortrait, float portraitAspect)
    {
        float s = scale > 0f ? scale : 1f;
        float w = MathF.Round(FrameBaseW * s);
        float h = MathF.Round(FrameBaseH * s);
        if (vw > 0f && w > vw) w = vw;
        if (vh > 0f && h > vh) h = vh;
        float pad = MathF.Round(FramePad * s);
        float accent = MathF.Max(2f, MathF.Round(FrameAccentW * s));
        float close = MathF.Round(FrameCloseBase * s);
        float x = placed ? savedX : MathF.Round((vw - w) * 0.5f);
        float y = placed ? savedY : MathF.Round(FrameDefaultTop * s);
        x = Math.Clamp(x, 0f, Math.Max(0f, vw - w));
        y = Math.Clamp(y, 0f, Math.Max(0f, vh - h));
        float accentX0 = x + 3f;
        float accentX1 = accentX0 + accent;
        float contentLeft = accentX1 + pad;
        float ph = MathF.Round(FramePortraitBaseH * s);
        float pw = MathF.Round(ph * portraitAspect);
        float px = contentLeft;
        float py = y + MathF.Round((h - ph) * 0.5f);
        float textX = hasPortrait ? px + pw + pad : contentLeft;
        float closeX = x + w - pad - close;
        float closeY = y + pad;
        float textRight = closeX - MathF.Round(4f * s);
        return new FrameRects(x, y, w, h, accentX0, accentX1, hasPortrait, px, py, pw, ph, textX, textRight, closeX, closeY, close);
    }

    /// <summary>What a target mode does at <paramref name="ev"/>. Normal never fires for us; Quick fires on
    /// open at the lock when one is held and the mode takes an object, else leaves the target cursor up for normal
    /// aiming; Preview leaves the mode up on open and fires on release (at the lock when held, else at the cursor).</summary>
    internal static CastVerdict Decide(CastMode mode, bool hasLock, bool takesObject, CastEvent ev)
    {
        if (ev == CastEvent.Cancel) return CastVerdict.Cancel;
        if (mode == CastMode.Quick)
            return ev == CastEvent.Open && hasLock && takesObject ? CastVerdict.FireAtLock : CastVerdict.LeaveUp;
        if (mode == CastMode.Preview && ev == CastEvent.Release)
            return hasLock && takesObject ? CastVerdict.FireAtLock : CastVerdict.FireAtCursor;
        return CastVerdict.LeaveUp;
    }

    /// <summary>Does <paramref name="c"/> pass the knobs? Creatures always by type; placeables and doors only
    /// with <paramref name="objects"/>; the hostility filter applies to creatures alone.</summary>
    internal static bool Passes(in Candidate c, bool hostileOnly, bool objects, float maxRange)
    {
        if (c.Id == 0 || c.Range > maxRange) return false;
        if (c.Type == TypeCreature) return !hostileOnly || c.Hostile;
        return objects && (c.Type == TypePlaceable || c.Type == TypeDoor);
    }

    /// <summary>The next lock. <paramref name="ring"/> / <paramref name="ringCount"/> are the persistent cycle
    /// order (see the class summary). Returns <paramref name="held"/> unchanged when nothing passes the filter
    /// or nothing else on the ring is live.</summary>
    internal static uint Cycle(ReadOnlySpan<Candidate> live, bool hostileOnly, bool objects, float maxRange,
                               uint held, bool reverse, Span<uint> ring, ref int ringCount)
    {
        Span<Candidate> ok = stackalloc Candidate[MaxCandidates];
        int n = 0;
        for (int i = 0; i < live.Length && n < MaxCandidates; i++)
            if (Passes(live[i], hostileOnly, objects, maxRange)) ok[n++] = live[i];
        if (n == 0) return held;
        for (int i = 1; i < n; i++)
        {
            Candidate c = ok[i];
            int j = i - 1;
            while (j >= 0 && ok[j].ScreenDist > c.ScreenDist) { ok[j + 1] = ok[j]; j--; }
            ok[j + 1] = c;
        }

        int at = IndexOf(ring, ringCount, held);
        if (held == 0 || at < 0)
        {
            ringCount = 0;
            for (int i = 0; i < n && ringCount < ring.Length; i++) ring[ringCount++] = ok[i].Id;
            at = IndexOf(ring, ringCount, held);
            if (at < 0) return ring[0];
        }
        else
        {
            for (int i = 0; i < n && ringCount < ring.Length; i++)
                if (IndexOf(ring, ringCount, ok[i].Id) < 0) ring[ringCount++] = ok[i].Id;
        }

        for (int step = 1; step < ringCount; step++)
        {
            int idx = ((reverse ? at - step : at + step) % ringCount + ringCount) % ringCount;
            uint id = ring[idx];
            for (int i = 0; i < n; i++) if (ok[i].Id == id) return id;
        }
        return held;
    }

    private static int IndexOf(Span<uint> ring, int count, uint id)
    {
        if (id == 0) return -1;
        for (int i = 0; i < count; i++) if (ring[i] == id) return i;
        return -1;
    }

    /// <summary>The cycle and cast-verdict cases off-device, run from the service's Initialize.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Candidate C(uint id, float px, float m = 5f, bool hostile = true, byte type = TypeCreature)
            => new() { Id = id, ScreenDist = px, Range = m, Hostile = hostile, Type = type };

        uint[] ring = new uint[MaxCandidates];
        int rc = 0;
        Candidate[] live = { C(30, 300f), C(10, 100f), C(20, 200f) };
        uint Next(uint held, bool rev = false, bool hostileOnly = true, bool objects = false, float range = 100f)
            => Cycle(live, hostileOnly, objects, range, held, rev, ring, ref rc);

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
        live = new[] { C(1, 10f, hostile: false), C(2, 20f) };
        check.Expect(Next(0) == 2, "hostile-only drops the non-hostile creature");
        rc = 0;
        check.Expect(Next(0, hostileOnly: false) == 1, "the wide filter keeps it");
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

        check.Expect(Decide(CastMode.Normal, true, true, CastEvent.Open) == CastVerdict.LeaveUp
          && Decide(CastMode.Normal, false, false, CastEvent.Open) == CastVerdict.LeaveUp, "Normal leaves every mode up");
        check.Expect(Decide(CastMode.Quick, true, true, CastEvent.Open) == CastVerdict.FireAtLock, "Quick + lock + object mode fires at the lock");
        check.Expect(Decide(CastMode.Quick, false, true, CastEvent.Open) == CastVerdict.LeaveUp, "Quick without a lock leaves normal targeting up");
        check.Expect(Decide(CastMode.Quick, true, false, CastEvent.Open) == CastVerdict.LeaveUp, "Quick + ground-only mode leaves normal targeting up even with a lock");
        check.Expect(Decide(CastMode.Quick, false, false, CastEvent.Open) == CastVerdict.LeaveUp, "Quick + ground-only without a lock leaves normal targeting up");
        check.Expect(Decide(CastMode.Preview, true, true, CastEvent.Open) == CastVerdict.LeaveUp, "Preview leaves the mode up on open");
        check.Expect(Decide(CastMode.Preview, true, true, CastEvent.Release) == CastVerdict.FireAtLock, "Preview fires at the lock on release");
        check.Expect(Decide(CastMode.Preview, false, false, CastEvent.Release) == CastVerdict.FireAtCursor, "Preview + ground mode fires at the cursor on release");
        check.Expect(Decide(CastMode.Preview, true, true, CastEvent.Cancel) == CastVerdict.Cancel, "a cancel before release cancels");
        check.Expect(Decide(CastMode.Quick, true, true, CastEvent.Release) == CastVerdict.LeaveUp, "a stray release under Quick does nothing");

        // Click-to-lock: independent oracle for friendly dialogue, hostile lock, re-click action, and action camera.
        check.Expect(Click(TypeCreature, dead: false, hostile: false, hostileOnly: true, objects: false, alreadyLocked: false, actionHeld: false) == ClickVerdict.Vanilla,
            "Hostile filter leaves friendly NPC clicks to vanilla dialogue");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, hostileOnly: true, objects: false, alreadyLocked: false, actionHeld: false) == ClickVerdict.LockOnly,
            "Hostile filter locks a living hostile creature without attacking");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, hostileOnly: true, objects: false, alreadyLocked: true, actionHeld: false) == ClickVerdict.LockOnly,
            "re-clicking an already-locked hostile still does not send a melee attack");
        check.Expect(Click(TypeCreature, dead: true, hostile: true, hostileOnly: true, objects: false, alreadyLocked: false, actionHeld: false) == ClickVerdict.Vanilla,
            "a dead creature is loot, never click-locked");
        check.Expect(Click(TypeCreature, dead: false, hostile: false, hostileOnly: false, objects: false, alreadyLocked: false, actionHeld: false) == ClickVerdict.LockOnly,
            "All-creatures filter locks a friendly creature on first click");
        check.Expect(Click(TypeCreature, dead: false, hostile: false, hostileOnly: false, objects: false, alreadyLocked: true, actionHeld: false) == ClickVerdict.Vanilla,
            "All-creatures filter lets a second click on an already-locked friendly open dialogue");
        check.Expect(Click(TypeCreature, dead: false, hostile: true, hostileOnly: true, objects: false, alreadyLocked: false, actionHeld: true) == ClickVerdict.LockAndVanilla,
            "action camera held keeps the vanilla click alongside the lock");
        check.Expect(Click(TypePlaceable, dead: false, hostile: false, hostileOnly: true, objects: false, alreadyLocked: false, actionHeld: false) == ClickVerdict.Vanilla,
            "placeables keep vanilla click when Objects is off");
        check.Expect(Click(TypeDoor, dead: false, hostile: false, hostileOnly: true, objects: true, alreadyLocked: false, actionHeld: false) == ClickVerdict.LockOnly,
            "doors lock on first click when Objects is on");
        check.Expect(Click(TypeDoor, dead: false, hostile: false, hostileOnly: true, objects: true, alreadyLocked: true, actionHeld: false) == ClickVerdict.Vanilla,
            "a second click on an already-locked door opens it");
        check.Expect(Click(TypeItem, dead: false, hostile: false, hostileOnly: false, objects: true, alreadyLocked: false, actionHeld: false) == ClickVerdict.Vanilla,
            "loose items never click-lock");

        // Lock drop + out-of-combat countdown: independent hand-worked timings and reasons.
        check.Expect(ShouldDrop(TypeCreature, dead: true, hostile: true, hostileOnly: true, inView: true, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r0) && r0 == DropReason.Dead,
            "a dead creature drops immediately even in combat");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: false, hostileOnly: true, inView: true, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r1) && r1 == DropReason.Filter,
            "a creature that turns non-hostile under Hostile-only drops immediately");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: false, hostileOnly: false, inView: true, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r2) && r2 == DropReason.None,
            "a friendly creature stays locked in combat under All-creatures");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: true, hostileOnly: true, inView: false, inCombat: true, idleMs: 0, clearAfterSec: 5f, out DropReason r3) && r3 == DropReason.OffScreen,
            "an off-screen target drops");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, hostileOnly: true, inView: true, inCombat: true, idleMs: 10000, clearAfterSec: 5f, out _),
            "in combat never times out");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, hostileOnly: true, inView: true, inCombat: false, idleMs: 4999, clearAfterSec: 5f, out _),
            "out of combat stays locked before the grace period elapses");
        check.Expect(ShouldDrop(TypeCreature, dead: false, hostile: true, hostileOnly: true, inView: true, inCombat: false, idleMs: 5000, clearAfterSec: 5f, out DropReason r4) && r4 == DropReason.OutOfCombat,
            "out of combat drops once the grace period elapses");
        check.Expect(!ShouldDrop(TypeCreature, dead: false, hostile: true, hostileOnly: true, inView: true, inCombat: false, idleMs: 99999, clearAfterSec: 0f, out _),
            "clearAfter = 0 disables out-of-combat auto-clear");
        check.Expect(IdleRemaining(inCombat: true, idleMs: 4000, clearAfterSec: 5f) == 1f, "in combat reports full bar");
        check.Expect(IdleRemaining(inCombat: false, idleMs: 2500, clearAfterSec: 5f) is > 0.49f and < 0.51f, "halfway through grace reports 0.5");
        check.Expect(IdleRemaining(inCombat: false, idleMs: 8000, clearAfterSec: 5f) == 0f, "past grace clamps to 0");

        // Target frame geometry: hand-calculated 1920x1080 at scale 1 (240x58 -> X = 840, Y = 24).
        FrameRects def = LayoutFrame(1920f, 1080f, 1f, placed: false, savedX: 0f, savedY: 0f, hasPortrait: true, portraitAspect: 0.64f);
        check.Expect(def.X == 840f && def.Y == 24f && def.W == 240f && def.H == 58f, $"default frame sits top-centre: ({def.X},{def.Y}) {def.W}x{def.H}");
        check.Expect(def.PortraitW == 28f && def.PortraitH == 44f && def.TextX > def.PortraitX + def.PortraitW && def.TextRight < def.CloseX,
            "portrait occupies 28x44 left of the text column, and text stops before the close button");
        check.Expect(def.Contains(def.X + 10f, def.Y + 10f) && !def.Contains(def.X - 1f, def.Y + 10f), "outer hit-test matches frame rect");
        check.Expect(def.CloseContains(def.CloseX + 5f, def.CloseY + 5f) && !def.CloseContains(def.TextX, def.CloseY + 5f), "close button hit-test is distinct from body");
        FrameRects noPort = LayoutFrame(1920f, 1080f, 1f, placed: false, savedX: 0f, savedY: 0f, hasPortrait: false, portraitAspect: 0.64f);
        check.Expect(noPort.TextX < def.TextX, "without a portrait, the text column shifts left");
        FrameRects clamped = LayoutFrame(800f, 600f, 1f, placed: true, savedX: 900f, savedY: -50f, hasPortrait: false, portraitAspect: 0.64f);
        check.Expect(clamped.X == 560f && clamped.Y == 0f, $"saved position clamps inside viewport: ({clamped.X},{clamped.Y})");

        log.Info(check.Ok ? "TabTargetCore.SelfCheck: passed" : "TabTargetCore.SelfCheck: FAILED");
    }
}
