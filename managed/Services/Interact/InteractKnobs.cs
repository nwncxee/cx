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
        G = KnobGroup.Declare("interact", "Controls", "Interact", order: 545, master: "Enable the Interact keys",
            masterHelp: "One key acts on the nearest thing worth acting on: an exit, loot, an item, a door, someone to "
                      + "talk to or an activatable, as clicking it would. Off, every Interact key reaches the game.");
        Enabled = G.Master!;
        G.Section("Keys");
        Key = G.KeyBind("key", "Interact", help: "Runs every rule below in order and acts on the first thing that qualifies.",
                       changed: InteractInput.KeysChanged);
        TransitionKey = G.KeyBind("transitionkey", "Transition", help: $"Takes an area transition within {Near}.",
                                  changed: InteractInput.KeysChanged);
        LootKey = G.KeyBind("lootkey", "Loot", help: "Opens the nearest corpse or body bag within range.", changed: InteractInput.KeysChanged);
        PickUpKey = G.KeyBind("pickupkey", "Pick up", help: "Picks up the nearest item on the ground within range.",
                              changed: InteractInput.KeysChanged);
        DoorKey = G.KeyBind("doorkey", "Door", help: "Opens or closes the nearest door within range.", changed: InteractInput.KeysChanged);
        TalkKey = G.KeyBind("talkkey", "Talk", help: "Talks to the nearest friendly or neutral creature within range.",
                           changed: InteractInput.KeysChanged);
        ActivatableKey = G.KeyBind("activatablekey", "Activatable", help: "Activates the nearest usable placeable within range.",
                                   changed: InteractInput.KeysChanged);
        Keys = new[] { Key, TransitionKey, LootKey, PickUpKey, DoorKey, TalkKey, ActivatableKey };
        G.Section("The Interact key runs");
        Transitions = G.Toggle("transition", "Area transitions", true, help: $"An exit within {Near} comes before everything else.");
        Loot = G.Toggle("loot", "Loot", true, help: "A corpse or body bag you can loot, within range.");
        PickUp = G.Toggle("pickup", "Pick up", true, help: "An item on the ground, within range.");
        Doors = G.Toggle("door", "Doors", true, help: "A door to open or close, within range.");
        Talk = G.Toggle("talk", "Talk", true, help: "A friendly or neutral creature outside your party, within range.");
        Activatables = G.Toggle("activatable", "Activatables", true, help: "A usable, unlocked, untrapped placeable, within range.");
        Range = G.Slider("range", "Range", 0f, InteractCore.Reach, 0.5f, InteractCore.Reach, "m",
                         help: $"How far Interact and its single-rule keys reach, except Transition (always {Near}).");
        Cycle = G.Toggle("cycle", "Cycle through nearby targets", false, Tier.Advanced,
                         help: "Skips objects you already interacted with so repeated presses move through nearby loot or placeables. Off, always acts on the nearest qualifying target.");
        G.Section("When nothing qualifies");
        FeedbackText = G.Toggle("feedbacktext", "Show a line", true, help: "A short line at the top of the screen says why nothing happened.");
        FeedbackSound = G.Toggle("feedbacksound", "Play a sound", true, help: "A quiet sound plays.");
        Sound = G.Text("sound", "Sound", "gui_nowalk", help: "The sound's resref. The default is the one the game plays when it refuses a move.",
                       changed: InteractInput.SoundChanged);
        Sound.Note = InteractInput.SoundNote;
        Sound.ShowIf = static () => FeedbackSound.V;
    }
}
