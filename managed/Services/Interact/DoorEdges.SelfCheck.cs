using CX.Framework;

namespace CX.Services.Interact;

/// <summary>Edges of the Door rule no approved example reaches: the engine's door state byte, and the Door key and the
/// Doors toggle pressed through <see cref="InteractInput.KeyDown"/> on a world double. Oracle: the state values
/// GetState returns on both builds, and the object ids and distances written here.</summary>
internal static class DoorEdges
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DoorEdges.SelfCheck");
        try
        {
            foreach ((byte state, bool open, bool destroyed) in new (byte, bool, bool)[] { (0, false, false), (1, true, false), (2, true, false), (3, false, true) })
            {
                var t = new Thing { Kind = ThingKind.Door };
                InteractEngineWorld.ReadDoorState(ref t, state);
                check.Expect(t.Open == open && t.Destroyed == destroyed,
                    $"door state {state} reads open {open}, destroyed {destroyed}: read open {t.Open}, destroyed {t.Destroyed}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint at = w.Door(10f);
                w.Press('F');
                check.Expect(w.Did(at), $"a closed door exactly 10m away opens: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                w.Door(10.1f);
                w.Press('F');
                check.Expect(w.Acts.Count == 0, $"a closed door 10.1m away is out of reach: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.Doors.Set(false); InteractKnobs.DoorKey.Set("O");
                uint d = w.Door(4f);
                bool took = w.Press('F');
                check.Expect(took && w.Acts.Count == 0, $"Interact without the Doors rule leaves the door shut: took {took}, {w.Seen}");
                w.Press('O');
                check.Expect(w.Did(d), $"the Door key still opens it: {w.Seen}");
            }
            foreach ((string what, bool open, bool destroyed, bool leadsAway) in new (string, bool, bool, bool)[]
                     { ("a destroyed door", false, true, false), ("a destroyed transition door", false, true, true) })
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                w.Door(4f, open: open, destroyed: destroyed, leadsAway: leadsAway);
                w.Press('O');
                check.Expect(w.Acts.Count == 0, $"the Door key passes over {what} 4m away: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                uint td = w.Door(4f, leadsAway: true);
                w.Press('O');
                w.Change(td, t => { t.Open = true; return t; });
                w.Press('O');
                w.Change(td, t => { t.Open = false; return t; });
                w.Press('O');
                check.Expect(w.Did(td, td, td) && w.Walks.Count == 0 && w.ToggledDoors.Count == 1 && w.ToggledDoors[0] == td,
                    $"the Door key opens and closes a transition door without walking through it: walks={w.Walks.Count}, toggled={w.ToggledDoors.Count}, {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                uint d = w.Door(4f);
                w.Press('F');
                w.Change(d, t => { t.Open = true; return t; });
                w.Press('F');
                w.Change(d, t => { t.Open = false; return t; });
                w.Press('O');
                w.Change(d, t => { t.Open = true; return t; });
                w.Press('O');
                check.Expect(w.Did(d, d, d, d), $"Interact and the Door key both open and close the same door repeatedly: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint d = w.Door(4f, locked: true);
                w.Press('F');
                w.Press('F');
                check.Expect(w.Did(d, d), $"with Cycle off (default), a locked or re-locked door can be tried again: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint openDoor = w.Door(2f, open: true);
                w.Chest(5f);
                w.Press('F');
                check.Expect(w.Did(openDoor), $"an open door closer than an activatable closes: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint openDoor = w.Door(2f, open: true);
                w.Creature(5f);
                w.Press('F');
                check.Expect(w.Did(openDoor), $"an open door closer than a friendly creature closes: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint openDoor = w.Door(5f, open: true);
                uint chest = w.Chest(2f);
                w.Press('F');
                check.Expect(w.Did(chest), $"an open door farther than a nearby activatable yields to it: {w.Seen}");
                w.Crosshair = openDoor;
                w.Press('F');
                check.Expect(w.Did(chest, openDoor), $"pointing at the open door closes it even when a closer activatable is in range: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                w.Door(4f, trap: true);
                w.Press('O');
                check.Expect(w.Acts.Count == 0, $"the Door key passes over a door 4m away whose trap the player found: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                w.Item(2f);
                w.Press('O');
                check.Expect(w.Acts.Count == 0, $"the Door key passes over an item 2m away: {w.Seen}");
            }
        }
        finally
        {
            InteractWorldDouble.Restore();
        }
        log.Info(check.Ok ? "DoorEdges.SelfCheck: passed" : "DoorEdges.SelfCheck: FAILED");
        return check.Ok;
    }
}
