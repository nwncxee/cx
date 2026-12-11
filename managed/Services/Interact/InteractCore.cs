using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Chat.Core;

namespace CX.Services.Interact;

/// <summary>The key a press came in on: Interact runs every rule in its fixed order, each other key its one rule.</summary>
internal enum InteractKey { Interact, Transition, Loot, PickUp, Door, Talk, Activatable }

/// <summary>What a nearby object is, as far as Interact's rules tell objects apart. A lootable corpse is a dead
/// <see cref="Creature"/>; a chest or a lever is a <see cref="Placeable"/>.</summary>
internal enum ThingKind { Transition, Door, BodyBag, Item, Creature, Placeable }

/// <summary>A creature's attitude to the player, as the attitude byte gives it.</summary>
internal enum Attitude { Friend, Neutral, Hostile }

/// <summary>One object near the player, as the engine side reads it on a press. A trap counts once it is found and a
/// lock once a try showed it; a trap nobody found is read too, so a rule can be seen to ignore it.</summary>
internal struct Thing
{
    public uint Id;
    public ThingKind Kind;
    public Vector3 Pos;
    /// <summary>A trigger's outline on the ground, measured by its nearest edge; null measures from <see cref="Pos"/>.</summary>
    public Vector3[]? Outline;
    public bool Locked, TrapFound, Open, Destroyed, Dead, Lootable, Usable;
    /// <summary>A trap on it the player has not found: what the player cannot know.</summary>
    public bool TrapUnfound;
    /// <summary>A door or trigger that leads to another area.</summary>
    public bool LeadsAway;
    /// <summary>The player's own associate (henchman, companion, familiar, summon): its master is the player.</summary>
    public bool Party;
    /// <summary>Another player's character.</summary>
    public bool OtherPlayer;
    public Attitude Attitude;
    /// <summary>An item whose pickup the client sent and the server has not answered: the character may still be
    /// walking to it.</summary>
    public bool Pending;
}

/// <summary>One entry in the player's action queue (<c>CPanelActionQueue</c>).</summary>
internal readonly struct QueuedAction(ushort actionType, ushort groupId, uint targetId)
{
    public readonly ushort ActionType = actionType;
    public readonly ushort GroupId = groupId;
    public readonly uint TargetId = targetId;
}

/// <summary>Everything a press reads and does, so the same entry runs on the engine and on a self-check's double.
/// Reads happen at the press; the acts are the engine's own.</summary>
internal interface IInteractWorld
{
    Vector3 Player { get; }
    IReadOnlyList<Thing> Things { get; }
    /// <summary>Actions currently in the player's action queue (current slot plus queued buttons).</summary>
    IReadOnlyList<QueuedAction> QueuedActions { get; }
    /// <summary>The object under the action camera's crosshair, <see cref="TypingSignal.ObjectInvalid"/> when none or off.</summary>
    uint Crosshair { get; }
    /// <summary>The tab-target lock, <see cref="TypingSignal.ObjectInvalid"/> when none.</summary>
    uint Lock { get; }
    /// <summary>No text box, chat line or CX window owns the keyboard: a press may run.</summary>
    bool KeysFree { get; }
    /// <summary>Line of sight over the area walkmesh alone: doors, placeables and creatures never block it.</summary>
    bool Sees(Vector3 from, Vector3 to);
    bool SoundExists(string resref);
    /// <summary>The game's Key Mapping action bound to <paramref name="code"/>, by its Key Mapping name; null when none.</summary>
    string? GameKeyAction(int code);
    /// <summary>Cancels one queued action on the server by its action-queue type and group id.</summary>
    void CancelAction(ushort actionType, ushort groupId);
    /// <summary>The object's own default action, as a click on it runs it.</summary>
    void DefaultAction(uint id);
    /// <summary>Toggles a door's open/closed state directly without walking through an area transition.</summary>
    void ToggleDoor(uint id);
    /// <summary>Walks the player to <paramref name="point"/> with <paramref name="id"/> as the walk's target, as a click
    /// on an area transition does, so the transition fires on arrival.</summary>
    void WalkTo(uint id, Vector3 point);
    void ShowLine(string text);
    void PlaySound(string resref);
}

/// <summary>Interact's pure decisions over a world snapshot: delegates rule classification, polygon outline geometry, and
/// nearby pick/cycle state to <c>cx_core::interact</c> via <see cref="RustHost"/>.</summary>
internal static unsafe class InteractCore
{
    /// <summary>How far, in metres, a rule reaches from the player.</summary>
    internal const float Reach = 10f;
    /// <summary>How far, in metres, the Transition rule reaches.</summary>
    internal const float TransitionReach = 2f;
    /// <summary>Engine <c>CPanelActionQueue</c> action-type ids (from <c>CNWSObject::GetAQActionIDByID</c>).</summary>
    internal const ushort AqMove = 0, AqPickUp = 1, AqOpenDoor = 5, AqCloseDoor = 6, AqDialog = 7, AqUseObject = 15;
    /// <summary>How far past a trigger's nearest edge a walk into it heads, in metres.</summary>
    internal const float Inset = 0.5f;

    /// <summary>The engine action-queue type id that acting on <paramref name="t"/> queues.</summary>
    internal static ushort ActionType(in Thing t, bool toggleDoor = false)
        => RustHost.InteractActionType((byte)t.Kind, t.LeadsAway, t.Open, t.Destroyed, t.Dead, toggleDoor);

    /// <summary>The object <paramref name="key"/> acts on in <paramref name="world"/>, or null. An object under the
    /// crosshair, else a tab-target lock, in the area is the only object the press may act on, and
    /// <paramref name="refused"/> says it qualified under no rule. <paramref name="alreadyQueued"/> is set when the
    /// only qualifying target already has that action queued.</summary>
    internal static Thing? Pick(InteractKey key, IInteractWorld world, InteractState _, out bool refused, out bool alreadyQueued)
    {
        IReadOnlyList<Thing> things = world.Things;
        IReadOnlyList<QueuedAction> queued = world.QueuedActions;
        int tCount = things.Count;
        int totalVerts = 0;
        for (int i = 0; i < tCount; i++)
            if (things[i].Outline is { } outline) totalVerts += outline.Length;

        var thingBuf = tCount == 0 ? Array.Empty<RustInteractThing>() : new RustInteractThing[tCount];
        var outVerts = totalVerts == 0 ? Array.Empty<Vector3>() : new Vector3[totalVerts];
        int off = 0;
        for (int i = 0; i < tCount; i++)
        {
            Thing t = things[i];
            uint olen = 0;
            uint ooff = (uint)off;
            if (t.Outline is { } outline && outline.Length > 0)
            {
                Array.Copy(outline, 0, outVerts, off, outline.Length);
                olen = (uint)outline.Length;
                off += outline.Length;
            }
            ushort flags = (ushort)(
                (t.Locked ? 1 << 0 : 0)
                | (t.TrapFound ? 1 << 1 : 0)
                | (t.Open ? 1 << 2 : 0)
                | (t.Destroyed ? 1 << 3 : 0)
                | (t.Dead ? 1 << 4 : 0)
                | (t.Lootable ? 1 << 5 : 0)
                | (t.Usable ? 1 << 6 : 0)
                | (t.TrapUnfound ? 1 << 7 : 0)
                | (t.LeadsAway ? 1 << 8 : 0)
                | (t.Party ? 1 << 9 : 0)
                | (t.OtherPlayer ? 1 << 10 : 0)
                | (t.Pending ? 1 << 11 : 0));
            thingBuf[i] = new RustInteractThing
            {
                Id = t.Id,
                Kind = (byte)t.Kind,
                Attitude = (byte)t.Attitude,
                Flags = flags,
                PosX = t.Pos.X,
                PosY = t.Pos.Y,
                PosZ = t.Pos.Z,
                OutlineOffset = ooff,
                OutlineLen = olen,
            };
        }

        int qCount = queued.Count;
        var qBuf = qCount == 0 ? Array.Empty<RustInteractQueuedAction>() : new RustInteractQueuedAction[qCount];
        for (int i = 0; i < qCount; i++)
        {
            QueuedAction qa = queued[i];
            qBuf[i] = new RustInteractQueuedAction
            {
                ActionType = qa.ActionType,
                GroupId = qa.GroupId,
                TargetId = qa.TargetId,
            };
        }

        byte ruleMask = (byte)(
            (InteractKnobs.Transitions.V ? 1 : 0)
            | (InteractKnobs.Loot.V ? 2 : 0)
            | (InteractKnobs.PickUp.V ? 4 : 0)
            | (InteractKnobs.Doors.V ? 8 : 0)
            | (InteractKnobs.Talk.V ? 16 : 0)
            | (InteractKnobs.Activatables.V ? 32 : 0));

        GCHandle h = GCHandle.Alloc(world);
        RustInteractPickResult r;
        try
        {
            nint seesCb = (nint)(delegate* unmanaged[Cdecl]<nuint, float, float, float, float, float, float, byte>)&SeesTrampoline;
            r = RustHost.InteractPick(
                (byte)key, ruleMask, InteractKnobs.Range.V, InteractKnobs.Cycle.V, world.Player, world.Crosshair, world.Lock,
                thingBuf, outVerts, qBuf, seesCb, (nuint)GCHandle.ToIntPtr(h));
        }
        finally
        {
            h.Free();
        }
        refused = r.Refused != 0;
        alreadyQueued = r.AlreadyQueued != 0;
        return r.PickedIndex >= 0 && r.PickedIndex < tCount ? things[r.PickedIndex] : null;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte SeesTrampoline(nuint ctx, float fx, float fy, float fz, float tx, float ty, float tz)
    {
        var world = (IInteractWorld)GCHandle.FromIntPtr((nint)ctx).Target!;
        return world.Sees(new Vector3(fx, fy, fz), new Vector3(tx, ty, tz)) ? (byte)1 : (byte)0;
    }

    /// <summary>Where a walk into area transition <paramref name="t"/> heads: just inside a trigger's nearest edge, where
    /// the player stands when already inside it, or a door's own position.</summary>
    internal static Vector3 WalkPoint(in Thing t, Vector3 player)
        => RustHost.InteractWalkPoint(t.Pos, t.Outline, player);

    /// <summary>The point of the closed outline <paramref name="outline"/> nearest <paramref name="from"/>, on the ground
    /// plane. A repeated point makes a zero-length edge that is skipped.</summary>
    internal static Vector3 NearestOnOutline(Vector3[] outline, Vector3 from)
        => RustHost.InteractNearestOnOutline(outline, from);

    /// <summary>Whether <paramref name="p"/> lies inside the closed outline <paramref name="outline"/> on the ground plane, by the
    /// even-odd crossing rule, so a concave trigger counts too.</summary>
    internal static bool Encloses(Vector3[] outline, Vector3 p)
        => RustHost.InteractEncloses(outline, p);
}
