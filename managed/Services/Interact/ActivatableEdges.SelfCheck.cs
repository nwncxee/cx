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
        }
        finally
        {
            InteractWorldDouble.Restore();
        }
        log.Info(check.Ok ? "ActivatableEdges.SelfCheck: passed" : "ActivatableEdges.SelfCheck: FAILED");
        return check.Ok;
    }
}
