using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Services.Anim;
using CX.Services.Map;
using CX.Ui;

namespace CX.Services.Setup;

/// <summary>A ready-made setup of the first page. The interface, the layout and the camera are rungs of
/// <see cref="SetupKnobs.Interface"/>, <see cref="SetupKnobs.Layout"/> and <see cref="SetupKnobs.Camera"/>.</summary>
internal sealed record SetupCard(string Title, string Text, int Interface, int Layout, int Camera, bool Graphics, bool Sound);

/// <summary>One row of the second page: what it reads now, what a card makes of it, and how it is written.
/// No <paramref name="Choices"/> makes it a switch.</summary>
internal sealed record SetupPageRow(string Section, string Label, string Help, string[] Choices, Knob Knob,
                                    Func<int> Now, Func<SetupCard, int> Under, Action<int> Write)
{
    /// <summary>The row whose switch turns this one off with it, or null.</summary>
    public SetupPageRow? Needs { get; init; }
}

/// <summary>
/// What the setup window offers and what it writes: the cards, the rows of the second page, and the settings a choice
/// sets. Every write goes through the two setup choices first, which put the switches that follow them back on their
/// rungs, so a card means the same whatever was set before. Cold.
/// </summary>
internal static partial class SetupPages
{
    /// <summary>The cards, in the order <c>cx_core::ui::setup</c> numbers them.</summary>
    internal static readonly SetupCard[] Cards =
    [
        new("Just the fixes", "CX's bug fixes and nothing else. The game looks, sounds and plays as it always did.", 0, 1, 0, false, false),
        new("Better graphics, original interface", "New lighting, shadows and water, 3D sound and CX's camera. Every window stays the game's own.", 0, 1, 1, true, true),
        new("CX windows, original graphics", "All of CX's windows, placed where the game has its own. The world looks as it always did.", 2, 1, 0, false, false),
        new("Recommended", "Better graphics, sound and camera, and all of CX's windows, placed where the game has its own.", 2, 1, 1, true, true),
        new("Everything, CX's own layout", "All of Recommended, with windows that open mid-screen, your actions and effects beside your character, and game panels you can drag.", 2, 0, 1, true, true),
    ];

    internal const int Fixes = 0, Everything = 4;

    /// <summary>What is off under Just the fixes and as the player has it under every other card.</summary>
    private static readonly string[] Extras = ["anim.enabled", "chatlog.enabled", "tabtarget.enabled", "fps.enabled", "ui.nativemove", "ui.stocktips"];

    /// <summary>The rung of <see cref="SetupKnobs.Interface"/> with every CX window on.</summary>
    private const int AllWindows = 2;

    private static readonly string[] QualityNames = ["Low", "Medium", "High", "Ultra"];
    private static readonly int[] TextSizes = [15, 18, 22, 26];

    /// <summary>The rows, read from the settings. <paramref name="quality"/>: the level suggested to a player who has none
    /// of their own yet, or -1.</summary>
    internal static SetupPageRow[] Rows(int quality)
    {
        SetupPageRow plates = Window("Nameplates and chat bubbles", "Names, health bars and spoken lines over characters.", "nameplate.enabled");
        Knob<bool> bar = Flag("quickbar.enabled"), graphics = Alloy.Renderer.Enabled, sound = Flag("sound.enabled");
        Knob<string> preset = Alloy.Quality.Preset;
        SetupPageRow map = Window("Area map", "", "map.enabled");
        SetupPageRow renderer = Switch("Graphics", "CX's graphics", "Lighting, shadows, water, reflections and weather. A change needs a restart of the game.",
                                       graphics, c => c.Graphics);
        return
        [
            Window("Chat", "", "chat.enabled") with { Section = "Windows" },
            plates,
            Window("Combat text", "Damage and healing numbers over characters.", "combattext.enabled") with { Needs = plates },
            Window("Conversations", "", "dialog.enabled"),
            Window("Examine windows", "", "examine.enabled"),
            Window("Right-click menu", "", "radial.enabled"),
            Window("Quickbar", "", "quickbar.replace") with
            {
                // CX's quickbar is part of what its own switch governs, so it cannot be on without it.
                Now = () => bar.V && Flag("quickbar.replace").V ? 1 : 0,
                Write = on =>
                {
                    if (on != 0) bar.Set(true);
                    Flag("quickbar.replace").Set(on != 0);
                },
            },
            Window("Inventory", "", "inventory.enabled"),
            Window("Spellbook", "", "spellbook.enabled"),
            map,
            Switch("", "Minimap", "The map of what is around you, on screen all the time.", MapKnobs.Minimap, _ => MapKnobs.Minimap.V) with { Needs = map },
            Window("Effects list", "What is active on you, with the time left.", "activeeffects.enabled"),
            Window("Action queue", "What your character does next.", "actionqueue.enabled"),
            new("", "Window layout", "Where CX's windows are until you move them. A change puts all of them back.", ["CX's own", "Like the game"], SetupKnobs.Layout,
                () => Math.Max(0, SetupKnobs.Layout.ChoiceIndex), c => c.Layout,
                i =>
                {
                    SetupKnobs.Layout.Set(SetupKnobs.Layout.Values[i]);
                    SetupLayout.PutWindowsBack();
                }),
            Switch("", "Move the game's own windows", "Drag the game's windows and panels where you want them.", UiKnobs.NativeMove,
                   c => ReferenceEquals(c, Cards[Everything]) || Extra(UiKnobs.NativeMove)(c)),
            renderer,
            new("", "Quality", quality >= 0 ? $"{QualityNames[quality]} suits your graphics card." : "", QualityNames, preset,
                () => Math.Max(0, preset.ChoiceIndex),
                c => quality >= 0 && c.Graphics ? quality : Math.Max(0, preset.ChoiceIndex),
                i => preset.Set(preset.Values[i])) { Needs = renderer },
            Pick("Look", "Window style", "", UiKnobs.Look, ["Game art", "Flat colour"], [Theme.LookNative, Theme.LookFlat]),
            Pick("", "Text size", "", UiKnobs.Font, ["Small", "Normal", "Large", "Larger"], TextSizes),
            Switch("Sound and camera", "CX's sound", "3D sound with echoes and walls that muffle.", sound, c => c.Sound),
            new("", "Camera", "", ["The game's own", "CX"], SetupKnobs.Camera,
                () => Math.Max(0, SetupKnobs.Camera.ChoiceIndex), c => c.Camera, i => SetupKnobs.Camera.Set(SetupKnobs.Camera.Values[i])),
            Switch("", "Character animations", "Characters lean, plant their feet on stairs and react to hits.", AnimKnobs.Enabled, Extra(AnimKnobs.Enabled)),
        ];
    }

    private static Knob<bool> Flag(string key)
        => KnobGroup.Find(key) as Knob<bool> ?? throw new InvalidOperationException($"the setup window's switch {key} is not a setting");

    /// <summary>A CX window: its switch follows the interface choice.</summary>
    private static SetupPageRow Window(string label, string help, string key)
    {
        Knob<bool> k = Flag(key);
        return Switch("", label, help, k, c => k.RungValue(c.Interface));
    }

    /// <summary>One of <see cref="Extras"/> under a card: as the player has it, off under Just the fixes.</summary>
    private static Func<SetupCard, bool> Extra(Knob<bool> k) => c => k.V && !ReferenceEquals(c, Cards[Fixes]);

    private static SetupPageRow Switch(string section, string label, string help, Knob<bool> k, Func<SetupCard, bool> under)
        => new(section, label, help, [], k, () => k.V ? 1 : 0, c => under(c) ? 1 : 0, v => k.Set(v != 0));

    /// <summary>Some of a setting's values; one the player set to another value shows none of them picked.</summary>
    private static SetupPageRow Pick<T>(string section, string label, string help, Knob<T> k, string[] names, T[] values)
    {
        int At()
        {
            int i = Array.IndexOf(values, k.V);
            return i < 0 ? values.Length : i;
        }
        return new(section, label, help, names, k, At, _ => At(), i => k.Set(values[i]));
    }

    /// <summary>Write a card, then what the player changed from it on the second page (<paramref name="draft"/> beside
    /// <paramref name="rows"/>, or null from the first page). Without a card only the changed rows are written.
    /// <paramref name="quality"/> as in <see cref="Rows"/>.</summary>
    internal static void Apply(SetupCard? card, SetupPageRow[] rows, RustSetupRow[]? draft, int quality)
    {
        if (card != null)
        {
            SetupKnobs.Interface.Set(SetupKnobs.Interface.Values[card.Interface]);
            SetupKnobs.Layout.Set(SetupKnobs.Layout.Values[card.Layout]);
            SetupKnobs.Camera.Set(SetupKnobs.Camera.Values[card.Camera]);
            Alloy.Renderer.Enabled.Set(card.Graphics);
            Flag("sound.enabled").Set(card.Sound);
            if (ReferenceEquals(card, Cards[Fixes])) foreach (string key in Extras) Flag(key).Set(false);
            if (ReferenceEquals(card, Cards[Everything])) UiKnobs.NativeMove.Set(true);
            // The card says where the windows are, so ones the player had moved go there too; the setup before it is saved.
            if (card.Interface == AllWindows) SetupLayout.PutWindowsBack();
            if (draft == null && quality >= 0 && card.Graphics) Alloy.Quality.Preset.Set(Alloy.Quality.Preset.Values[quality]);
        }
        for (int i = 0; draft != null && i < draft.Length; i++)
            if ((draft[i].Flags & RustHost.SetupRowOff) == 0 && draft[i].Value != rows[i].Now()) rows[i].Write(draft[i].Value);
        SetupKnobs.Stage.Set(SetupKnobs.Done);
    }

    /// <summary>What was changed since the game started and waits for a restart, each named as its row on the second page
    /// names it. <paramref name="noGraphics"/>: the graphics never ran here, so nothing of theirs waits.</summary>
    internal static List<string> WaitsForRestart(SetupPageRow[] rows, bool noGraphics)
    {
        var names = new List<string>();
        foreach (Knob k in KnobGroup.All.SelectMany(static g => g.Knobs))
        {
            if (k.Effect != Effect.Restart || !k.BootMoved || k.Tier == Tier.ChatOnly || (noGraphics && k.Group.Category == "Graphics")) continue;
            string name = k.Label;
            for (Knob? up = k; up != null; up = up.Driver)
                if (Array.Find(rows, r => ReferenceEquals(r.Knob, up)) is { } row) { name = row.Label; break; }
            if (!names.Contains(name)) names.Add(name);
        }
        return names;
    }
}
