using CX.Framework;

namespace CX.Services.Interact;

/// <summary>The <c>interact</c> group in Controls, beside Hotkeys (ADR 0046, ADR 0051): the master, one press-to-bind
/// row per key, which rules the Interact key runs, and what a press says when nothing qualifies.</summary>
internal static class InteractKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<string> Key, TransitionKey, LootKey, PickUpKey, DoorKey, TalkKey, ActivatableKey;
    /// <summary>The key settings by <see cref="InteractKey"/>.</summary>
    internal static readonly Knob<string>[] Keys;
    internal static readonly Knob<bool> Transitions, Loot, PickUp, Doors, Talk, Activatables;
    internal static readonly Knob<float> Range;
    internal static readonly Knob<bool> Cycle;
    internal static readonly Knob<bool> FeedbackText, FeedbackSound;
    internal static readonly Knob<string> Sound;

    /// <summary>The transition reach as the help text writes it, from the rule's own constant.</summary>
    private static readonly string Near = Metres(InteractCore.TransitionReach);

    private static string Metres(float m) => m.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture) + "m";

    static InteractKnobs()
    {
        G = KnobGroup.Declare("interact", "Controls", "Interact", order: 420, title: "Interact", master: "Enable Interact keys",
            masterHelp: "Lets you bind a quick key to use the nearest exit, loot, item, door, NPC, or object. Off passes those keys directly to the game.");
        Enabled = G.Master!.AllowServer();
        G.Section("Keybinds");
        Key = G.KeyBind("key", "Interact", help: "Checks the enabled rules below from top to bottom and interacts with the first matching object in range.",
                       changed: InteractInput.KeysChanged).AllowServer();
        TransitionKey = G.KeyBind("transitionkey", "Transition", help: $"Uses the nearest area transition within {Near}.",
                                  changed: InteractInput.KeysChanged).AllowServer();
        LootKey = G.KeyBind("lootkey", "Loot", help: "Opens the nearest lootable corpse or body bag within range.", changed: InteractInput.KeysChanged).AllowServer();
        PickUpKey = G.KeyBind("pickupkey", "Pick up", help: "Picks up the nearest item lying on the ground within range.",
                              changed: InteractInput.KeysChanged).AllowServer();
        DoorKey = G.KeyBind("doorkey", "Door", help: "Opens or closes the nearest door within range.", changed: InteractInput.KeysChanged).AllowServer();
        TalkKey = G.KeyBind("talkkey", "Talk", help: "Starts a conversation with the nearest friendly or neutral NPC within range.",
                           changed: InteractInput.KeysChanged).AllowServer();
        ActivatableKey = G.KeyBind("activatablekey", "Activatable", help: "Uses the nearest usable object, chest, or lever within range.",
                                   changed: InteractInput.KeysChanged).AllowServer();
        Keys = new[] { Key, TransitionKey, LootKey, PickUpKey, DoorKey, TalkKey, ActivatableKey };
        G.Section("Interact priority");
        Transitions = G.Toggle("transition", "Area transitions", true, help: $"Includes nearby area exits (always within {Near}) as the highest priority for the Interact key.").AllowServer();
        Loot = G.Toggle("loot", "Loot", true, help: "Includes lootable corpses and body bags within range for the Interact key.").AllowServer();
        PickUp = G.Toggle("pickup", "Pick up", true, help: "Includes items lying on the ground within range for the Interact key.").AllowServer();
        Doors = G.Toggle("door", "Doors", true, help: "Includes doors to open or close within range for the Interact key.").AllowServer();
        Talk = G.Toggle("talk", "Talk", true, help: "Includes friendly or neutral NPCs outside your party within range for the Interact key.").AllowServer();
        Activatables = G.Toggle("activatable", "Activatables", true, help: "Includes unlocked, untrapped usable objects within range for the Interact key.").AllowServer();
        Range = G.Slider("range", "Interact range", 0f, InteractCore.Reach, 0.5f, InteractCore.Reach, "m",
                         help: $"Maximum search distance in meters for Interact keys, except area transitions (always {Near}).").AllowServer();
        Cycle = G.Toggle("cycle", "Cycle nearby targets", false, Tier.Advanced,
                         help: "Skips objects you recently interacted with so repeated presses move to the next item or loot pile. Off always picks the closest target.").AllowServer();
        G.Section("When nothing is in range");
        FeedbackText = G.Toggle("feedbacktext", "Show feedback message", true, help: "Displays a short message at the top of the screen explaining why an Interact key did nothing.").AllowServer();
        FeedbackSound = G.Toggle("feedbacksound", "Play feedback sound", true, help: "Plays a subtle sound when an Interact key finds nothing in range.").AllowServer();
        Sound = G.Text("sound", "Sound effect", "gui_nowalk", help: "Game sound filename (without extension) to play when nothing is in range. Defaults to gui_nowalk, the blocked-move sound.",
                       changed: InteractInput.SoundChanged).AllowServer();
        Sound.Note = InteractInput.SoundNote;
        Sound.ShowIf = static () => FeedbackSound.V;
    }
}
