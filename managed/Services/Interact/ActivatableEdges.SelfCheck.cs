using CX.Framework;

namespace CX.Services.Interact;

/// <summary>Edges of the Activatable rule, pressed through <see cref="InteractInput.KeyDown"/> on a world double.
/// Oracle: the object ids, distances and feedback lines written here.</summary>
internal static class ActivatableEdges
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ActivatableEdges.SelfCheck");
        try
        {
            {
                var w = InteractWorldDouble.Install();
                w.Chest(2f, usable: false);
                uint chest = w.Chest(5f, usable: true);
                w.Press('F');
                check.Expect(w.Did(chest), $"a static/non-usable placeable is skipped and the activatable 5m away opens: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint decor = w.Chest(2f, usable: false);
                w.Crosshair = decor;
                w.Press('F');
                check.Expect(w.Acts.Count == 0 && w.Lines.Count == 1 && w.Lines[0] == InteractWorldDouble.Refused,
                    $"a static/non-usable placeable under the crosshair is refused: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                w.Chest(2f, trap: true);
                uint safe = w.Chest(6f);
                w.Press('F');
                check.Expect(w.Did(safe), $"an activatable with a found trap is skipped for a safe one: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint trapped = w.Chest(3f, trap: true);
                w.Crosshair = trapped;
                w.Press('F');
                check.Expect(w.Acts.Count == 0 && w.Lines.Count == 1 && w.Lines[0] == InteractWorldDouble.Refused,
                    $"a trapped activatable under the crosshair is refused: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint unfound = w.Chest(3f, unfoundTrap: true);
                w.Chest(6f);
                w.Press('F');
                check.Expect(w.Did(unfound), $"an unfound trap on an activatable is unknown to the player and acted on: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint locked = w.Chest(3f, locked: true);
                uint other = w.Lever(6f);
                w.Press('F');
                w.Change(locked, t => { t.Locked = false; return t; });
                w.Press('F');
                check.Expect(w.Did(other, locked),
                    $"a locked activatable is skipped immediately and activated once unlocked: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint locked = w.Chest(3f, locked: true);
                w.Crosshair = locked;
                w.Press('F');
                check.Expect(w.Acts.Count == 0 && w.Lines.Count == 1 && w.Lines[0] == InteractWorldDouble.Refused,
                    $"a locked activatable under the crosshair is refused: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.Activatables.Set(false);
                InteractKnobs.ActivatableKey.Set("U");
                uint chest = w.Chest(4f);
                bool took = w.Press('F');
                check.Expect(took && w.Acts.Count == 0, $"with Activatables off, Interact skips the chest: {w.Seen}");
                w.Press('U');
                check.Expect(w.Did(chest), $"the dedicated Activatable key still activates the chest: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.ActivatableKey.Set("U");
                w.Press('U');
                check.Expect(w.Lines.Count == 1 && w.Lines[0] == InteractWorldDouble.NoActivatable,
                    $"the Activatable key with nothing in reach shows its own line: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint chest = w.Chest(15f);
                w.Crosshair = chest;
                w.Press('F');
                check.Expect(w.Did(chest), $"a pointed activatable beyond 10m is acted on: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                w.Chest(2f);
                uint friend = w.Creature(5f);
                w.Press('F');
                check.Expect(w.Did(friend), $"Talk comes before Activatable: the friendly creature 5m away wins over the chest 2m away: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.Range.Set(4f);
                w.Chest(5f);
                w.Press('F');
                check.Expect(w.Acts.Count == 0 && w.Lines.Count == 1 && w.Lines[0] == InteractWorldDouble.Nothing,
                    $"an activatable past the adjusted 4m range is skipped: {w.Seen}");
                uint near = w.Chest(4f);
                w.Press('F');
                check.Expect(w.Did(near), $"an activatable at the adjusted 4m range opens: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.Range.Set(0f);
                InteractKnobs.TransitionKey.Set("T");
                uint bag = w.Bag(1f);
                w.Press('F');
                check.Expect(w.Acts.Count == 0, $"at 0m range, nearby scan skips an object 1m away: {w.Seen}");
                w.Crosshair = bag;
                w.Press('F');
                check.Expect(w.Did(bag), $"at 0m range, a pointed target under crosshair still acts: {w.Seen}");
                w.Crosshair = CX.Services.Chat.Core.TypingSignal.ObjectInvalid;
                uint exit = w.Transition(1.5f);
                w.Press('T');
                check.Expect(w.Did(bag, exit), $"the 2m Transition hotkey ignores 0m range: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.Range.Set(25f);
                check.Expect(InteractKnobs.Range.V == InteractCore.Reach, $"range clamps at 10m max ({InteractKnobs.Range.V})");
                InteractKnobs.Range.Set(-3f);
                check.Expect(InteractKnobs.Range.V == 0f, $"range clamps at 0m min ({InteractKnobs.Range.V})");
            }
            {
                var w = InteractWorldDouble.Install();
                uint a = w.Chest(2f), b = w.Chest(4f), c = w.Chest(6f);
                w.Press('F'); w.Press('F'); w.Press('F'); w.Press('F');
                check.Expect(w.Did(a, b, c, a), $"repeated presses cycle through new activatables before wrapping: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint a = w.Chest(2f), b = w.Chest(4f);
                w.Press('F');
                w.Press('F');
                w.Change(a, t => { t.Pos = new System.Numerics.Vector3(5f, 0f, 0f); return t; });
                w.Change(b, t => { t.Pos = new System.Numerics.Vector3(1f, 0f, 0f); return t; });
                w.Press('F');
                check.Expect(w.Did(a, b, a), $"wrap-around avoids re-queuing the last object even when it is now closer: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint bag = w.Bag(2f), door = w.Door(4f), chest = w.Chest(6f);
                w.Press('F'); w.Press('F'); w.Press('F'); w.Press('F');
                check.Expect(w.Did(bag, door, chest, bag), $"repeated presses cycle across rules before wrapping: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                uint only = w.Chest(2f);
                w.Press('F'); w.Press('F');
                check.Expect(w.Did(only, only), $"when nothing else is in range, a second press acts on the same object: {w.Seen}");
            }
            {
                var w = InteractWorldDouble.Install();
                InteractKnobs.DoorKey.Set("O");
                uint a = w.Chest(2f), b = w.Chest(4f);
                w.Press('F');
                w.Press('O');
                w.Press('F');
                check.Expect(w.Did(a, b), $"a single-rule press that finds nothing does not reset the cycle: {w.Seen}");
            }
        }
        finally
        {
            InteractWorldDouble.Restore();
        }
        log.Info(check.Ok ? "ActivatableEdges.SelfCheck: passed" : "ActivatableEdges.SelfCheck: FAILED");
        return check.Ok;
    }
}
