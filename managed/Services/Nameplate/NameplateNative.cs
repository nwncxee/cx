using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nameplate;

/// <summary>
/// Thin C# facade over the Rust host's overhead plate/bubble native engine reads (<c>cx_host::services::nameplate</c>).
/// Every <c>CNWCObject*</c> below is BORROWED; callers hold object ids and re-resolve through <see cref="GameObject"/>
/// every frame, treating zero as the despawn signal.
/// </summary>
public static class NameplateNative
{
    /// <summary>No-op retained for callers: layout-probe warnings are emitted through the Rust host's global log.</summary>
    public static void UseLog(ExtenderLog log) { _ = log; }

    /// <summary>Portrait size byte: 3 = MEDIUM (64x100).</summary>
    private const byte PortraitSizePlate = 3;

    /// <summary>Whether the engine chain we need resolved at all.</summary>
    public static bool Ready => RustHost.NameplateReady();

    /// <summary>A live CNWCObject* for <paramref name="id"/>, or Zero when the object is gone.</summary>
    public static IntPtr GameObject(uint id) => RustHost.NameplateGameObject(id);

    public static uint IdOf(IntPtr obj) => RustHost.NameplateIdOf(obj);
    public static byte TypeOf(IntPtr obj) => RustHost.NameplateTypeOf(obj);

    /// <summary>Object type bytes we care about.</summary>
    public const byte TypeCreature = 5, TypeItem = 6, TypePlaceable = 9, TypeDoor = 0xa;  // not-an-offset: an object type enum

    /// <summary>Object types whose chat lines the engine prefixes with <c>"[speaker]: "</c>: types 7, 9, 10.</summary>
    public static bool SpeakerPrefixed(byte type) => RustHost.NameplateSpeakerPrefixed(type);

    /// <summary>The server has retired this object -- it gets neither element.</summary>
    public static bool Retired(IntPtr obj) => RustHost.NameplateRetired(obj);

    /// <summary>The object's own bubble panel, or a null view when it has none yet.</summary>
    public static CGuiInGamePopUpBubble Bubble(IntPtr obj)
        => new(RustHost.NameplateBubble(obj));

    /// <summary>The engine's own projected anchor for this object's bubble panel, EXACTLY as stored.</summary>
    public static bool AnchorRaw(IntPtr obj, out float x, out float y)
        => RustHost.NameplateAnchorRaw(obj, out x, out y);

    /// <summary>Clear the bubble's "live text owns me" latch.</summary>
    public static void ClearLiveTextLatch(IntPtr obj) => RustHost.NameplateClearLiveTextLatch(obj);

    /// <summary>Clear the bubble's hide bit so <c>UpdatePopUpBubble</c> projects its anchor again.</summary>
    public static void UnfreezeAnchor(IntPtr obj) => RustHost.NameplateUnfreezeAnchor(obj);

    /// <summary>Is the engine currently showing its feedback plate for this object?</summary>
    public static bool Plated(IntPtr obj, byte type) => RustHost.NameplatePlated(obj, type);

    /// <summary>The object's <c>ObjectTextBubbleOverride</c> mode: 1 replace, 2 prepend, 3 append, 0 none.</summary>
    public static int OverrideMode(IntPtr obj) => RustHost.NameplateOverrideMode(obj);

    /// <summary>Does the object's override text still equal <paramref name="cached"/>? Zero-alloc hot check.</summary>
    public static bool OverrideTextIs(IntPtr obj, string cached) => RustHost.NameplateOverrideTextIs(obj, cached);

    /// <summary>The override text verbatim -- NOT trimmed. Cold.</summary>
    public static string OverrideText(IntPtr obj) => RustHost.NameplateOverrideText(obj);

    public static void Position(IntPtr obj, out float x, out float y, out float z)
        => RustHost.NameplatePosition(obj, out x, out y, out z);

    /// <summary>The live game camera's world position.</summary>
    public static bool CameraPosition(out float x, out float y, out float z)
        => RustHost.NameplateCameraPosition(out x, out y, out z);

    /// <summary>The live game camera's forward axis in world space.</summary>
    public static bool CameraForward(out float x, out float y, out float z)
        => RustHost.NameplateCameraForward(out x, out y, out z);

    /// <summary>The viewport rect <c>Camera::MapToScreen</c> projected into, falling back to the GL viewport.</summary>
    public static bool ViewportRect(out float x, out float y, out float w, out float h)
        => RustHost.NameplateViewportRect(out x, out y, out w, out h);

    /// <summary>The camera's own viewport fields, unfiltered.</summary>
    public static bool CameraViewportRect(out float x, out float y, out float w, out float h)
        => RustHost.NameplateCameraViewportRect(out x, out y, out w, out h);

    /// <summary>The GL viewport as the engine last set it.</summary>
    public static bool GlViewportRect(out float x, out float y, out float w, out float h)
        => RustHost.NameplateGlViewportRect(out x, out y, out w, out h);

    /// <summary>The player's current area id, or 0 when there is no module/area.</summary>
    public static uint PlayerAreaId() => RustHost.NameplatePlayerAreaId();

    /// <summary>A creature's area id (0 for anything else).</summary>
    public static uint CreatureAreaId(IntPtr obj, byte type) => RustHost.NameplateCreatureAreaId(obj, type);

    /// <summary>The "show mouse-over feedback" option word.</summary>
    public static int FeedbackWord() => RustHost.NameplateFeedbackWord();

    /// <summary>A creature's damage level row, or -1 when it has no stats.</summary>
    public static int DamageLevel(IntPtr obj, byte type) => RustHost.NameplateDamageLevel(obj, type);

    /// <summary>Reaction byte for the name colour: 1 friend, 2 enemy, anything else neutral.</summary>
    public static byte Reaction(IntPtr obj, byte type) => RustHost.NameplateReaction(obj, type);

    /// <summary>The creature's display name off its stats block: override, else "first last", else "".</summary>
    public static string CreatureName(IntPtr obj, byte type) => RustHost.NameplateCreatureName(obj, type);

    /// <summary>The placeable's own name, trimmed; "" when it has none. COLD.</summary>
    public static string PlaceableName(IntPtr obj) => RustHost.NameplatePlaceableName(obj);

    /// <summary>The object's plate portrait resref via the GetPortrait virtual.</summary>
    public static string Portrait(IntPtr obj) => RustHost.NameplatePortrait(obj, PortraitSizePlate);

    /// <summary>The vanilla decay for a bubble line.</summary>
    public static float Decay(int textLen, float perChar, float fixedSec)
        => RustHost.NameplateDecay(textLen, perChar, fixedSec);

    /// <summary>Chat channels that never bubble (server message 5, 0x0c, 0x0f).</summary>
    public static bool ChannelBubbles(int channel) => RustHost.NameplateChannelBubbles(channel);

    /// <summary>Off-device proof of the two pure engine rules this file owns: the decay formula (both
    /// branches and both clamp rails) and the no-bubble channel set.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        check.Expect(Decay(10, 1f, 0f) == 4f, "a short line clamps to the 4s floor");
        check.Expect(Decay(1000, 1f, 0f) == 12f, "a long line clamps to the 12s ceiling");
        float mid = Decay(40, 1f, 0f);
        check.Expect(mid > 5.9f && mid < 6.1f, "40 chars at 1.0/char is 0.15*40 = 6s, inside the clamp");
        check.Expect(Decay(40, 0.75f, 0f) < mid, "a smaller per-char scale shortens the line");
        check.Expect(Decay(1000, 1f, 30f) == 30f, "a server-sent fixed value bypasses the length formula entirely");

        check.Expect(Decay(10, 1f, 0.1f) == 4f, "a positive fixed value below 0.15 is NOT a fixed value (jbe @0x69fdf3)");
        check.Expect(Decay(10, 1f, 0.15f) == 4f, "exactly 0.15 is not a fixed value either (jbe, not jb)");
        check.Expect(Decay(10, 1f, 0.0001f) == 4f, "a hair above zero still falls through to the length formula");
        check.Expect(Decay(10, 1f, 0.16f) == 0.16f, "just past 0.15 IS a fixed value, however short");
        check.Expect(Decay(1000, 1f, -1f) == 12f, "a negative fixed value falls through to the formula");

        check.Expect(!ChannelBubbles(5) && !ChannelBubbles(0x0c) && !ChannelBubbles(0x0f), "channels 5, 0x0c and 0x0f never bubble");
        check.Expect(SpeakerPrefixed(7) && SpeakerPrefixed(TypePlaceable) && SpeakerPrefixed(TypeDoor),
                     "triggers, placeables and doors speak with the engine's [name]: prefix");
        check.Expect(!SpeakerPrefixed(TypeCreature) && !SpeakerPrefixed(TypeItem) && !SpeakerPrefixed(200),
                     "creatures and items do not, and an out-of-range type is not shifted into the mask");
        check.Expect(ChannelBubbles(1) && ChannelBubbles(3) && ChannelBubbles(4) && ChannelBubbles(0x0e), "every other handled channel bubbles");

        log.Info(check.Ok ? "NameplateNative.SelfCheck: passed" : "NameplateNative.SelfCheck: FAILED");
    }
}
