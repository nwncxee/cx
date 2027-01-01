using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Services.Anim;
using CX.Services.Map;
using CX.Ui;

namespace CX.Services.Setup;

/// <summary>A ready-made setup of the first page. The interface, the layout and the camera are rungs of
/// <see cref="SetupKnobs.Interface"/>, <see cref="SetupKnobs.Layout"/> and <see cref="SetupKnobs.Camera"/>;
/// <paramref name="Effects"/> turns the optional graphics effects on.</summary>
internal sealed record SetupCard(string Title, string Text, int Interface, int Layout, int Camera, bool Graphics, bool Sound, bool Effects = false);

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
        new("Fixes only", "Everything is disabled and you only get bug fixes (such as the Steam Workshop fix). Choose this if you want a blank slate and work through every settings knob yourself.", 0, 1, 0, false, false),
        new("Better graphics, original interface", "Enables Alloy, a modern graphics renderer that requires a dedicated GPU. Keeps the vanilla UI.", 0, 1, 1, true, true),
        new("Original graphics, CX interface", "Keeps the vanilla graphics while enabling highly configurable CX UI elements, featuring many quality of life improvements.", 2, 1, 0, false, false),
        new("Recommended", "Enables Alloy, a modern graphics renderer that requires a dedicated GPU, as well as the recommended CX UI elements.", 2, 1, 1, true, true, Effects: true),
        new("Recommended+", "As Recommended, but the CX UI is arranged differently than the vanilla UI.", 2, 0, 1, true, true, Effects: true),
    ];

    internal const int Fixes = 0, Everything = 4;

    /// <summary>What is off under Fixes only and as the player has it under every other card.</summary>
    private static readonly string[] Extras = ["anim.enabled", "chatlog.enabled", "tabtarget.enabled", "fps.enabled", "ui.nativemove", "ui.stocktips", "post.framegen"];

    /// <summary>The graphics effects that are off until somebody asks for them. A card with <see cref="SetupCard.Effects"/>
    /// turns them on and Fixes only off; the others leave them as the player has them. Written, not rungs, so a player
    /// who never chose keeps them off. Frame generation is not one: it trades input lag for speed.
    /// Nor is cloak physics: it takes the place of the game's own animation, so it is left to whoever asks for it.</summary>
    private static readonly string[] Effects = ["vfog.enabled", "water.fluid", "air.enabled", "light.ssrplanar", "dof.enabled", "silhouette.enabled"];

    /// <summary>The rung of <see cref="SetupKnobs.Interface"/> with every CX window on.</summary>
    private const int AllWindows = 2;

    private static readonly string[] QualityNames = ["Low", "Medium", "High", "Ultra"];
    private static readonly int[] TextSizes = [15, 18, 22, 26];

    /// <summary>The rows, read from the settings. <paramref name="quality"/>: the level suggested to a player who has none
    /// of their own yet, or -1.</summary>
    internal static SetupPageRow[] Rows(int quality)
    {
        SetupPageRow plates = Window("Nameplates and chat bubbles", "Names, health bars and speech above people's heads.", "nameplate.enabled");
        Knob<bool> bar = Flag("quickbar.enabled"), graphics = Alloy.Renderer.Enabled, sound = Flag("sound.enabled");
        Knob<string> preset = Alloy.Quality.Preset;
        SetupPageRow map = Window("Area map", "", "map.enabled");
        SetupPageRow renderer = Switch("Graphics", "CX's graphics", "New lighting, shadows, water, reflections and weather. You'll need to restart the game after changing this.",
                                       graphics, c => c.Graphics);
        return
        [
            // First, so it is written first: it sets the minimap, and the minimap's own row has the last word.
            new("Windows", "Window layout", "Where windows open until you move them. Switching puts them all back in place. CX's own has the minimap instead of the game's compass.", ["CX's own", "Like the game"], SetupKnobs.Layout,
                () => Math.Max(0, SetupKnobs.Layout.ChoiceIndex), c => c.Layout,
                i =>
                {
                    SetLayout(i);
                    SetupLayout.PutWindowsBack();
                }),
            Window("Chat", "", "chat.enabled"),
            plates,
            Window("Combat text", "Damage and healing numbers that pop up in a fight.", "combattext.enabled") with { Needs = plates },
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
            Switch("", "Minimap", "A small map of your surroundings that stays on screen.", MapKnobs.Minimap, c => MapKnobs.Minimap.RungValue(c.Layout)) with { Needs = map },
            Window("Effects list", "The spells and effects on you, and how long they'll last.", "activeeffects.enabled"),
            Window("Action queue", "What your character is about to do.", "actionqueue.enabled"),
            Switch("", "Move the game's own windows", "Drag the game's windows and panels wherever you like.", UiKnobs.NativeMove,
                   c => ReferenceEquals(c, Cards[Everything]) || Extra(UiKnobs.NativeMove)(c)),
            renderer,
            new("", "Quality", quality >= 0 ? $"Your graphics card should be happy with {QualityNames[quality]}." : "", QualityNames, preset,
                () => Math.Max(0, preset.ChoiceIndex),
                c => quality >= 0 && c.Graphics ? quality : Math.Max(0, preset.ChoiceIndex),
                i => preset.Set(preset.Values[i])) { Needs = renderer },
            new("", "Extra effects", "Volumetric fog, simulated water, drifting mist and dust, mirrored puddles, depth of field, and silhouettes for creatures you only hear. Turn this off if the game runs slowly.", [],
                Flag(Effects[0]), () => AllEffects() ? 1 : 0, c => c.Effects || (AllEffects() && !ReferenceEquals(c, Cards[Fixes])) ? 1 : 0, on => SetEffects(on != 0)) { Needs = renderer },
            Switch("", "Frame generation", "Adds an extra picture between every two the game draws. Motion looks smoother on a fast screen, but the mouse and keys respond a little later. Works best from about 60 frames per second.", Alloy.Post.FrameGen, Extra(Alloy.Post.FrameGen)) with { Needs = renderer },
            Pick("Look", "Window style", "", UiKnobs.Look, ["Game art", "Flat colour"], [Theme.LookNative, Theme.LookFlat]),
            Pick("", "Text size", "", UiKnobs.Font, ["Small", "Normal", "Large", "Larger"], TextSizes),
            Switch("Sound and camera", "CX's sound", "3D sound, with echoes, and walls that muffle what's behind them.", sound, c => c.Sound),
            new("", "Camera", "", ["The game's own", "CX"], SetupKnobs.Camera,
                () => Math.Max(0, SetupKnobs.Camera.ChoiceIndex), c => c.Camera, i => SetupKnobs.Camera.Set(SetupKnobs.Camera.Values[i])),
            Switch("", "Character animations", "Characters lean, plant their feet on stairs and react when they're hit. Some people love it, some don't.", AnimKnobs.Enabled, Extra(AnimKnobs.Enabled)),
        ];
    }

    /// <summary>Sets where the windows are. The game's compass goes with the game's places: in CX's own the minimap has its
    /// corner. Not a rung of the layout, whose default is CX's own: a player who never chose would lose their compass.</summary>
    private static void SetLayout(int i)
    {
        SetupKnobs.Layout.Set(SetupKnobs.Layout.Values[i]);
        Quickbar.QuickbarKnobs.Compass.Set(SetupKnobs.LikeGame);
        MapKnobs.Minimap.Reset();   // the layout's own: none in the game's places
    }

    /// <summary>The layout picked on the second page, or -1 while it has no rows.</summary>
    internal static int LayoutIn(SetupPageRow[] rows, RustSetupRow[] draft)
        => Array.FindIndex(rows, static r => ReferenceEquals(r.Knob, SetupKnobs.Layout)) is >= 0 and int i ? draft[i].Value : -1;

    /// <summary>A click or a key was handled: with another layout than <paramref name="was"/> picked, the minimap's row shows
    /// what that layout does with it. The player can still switch it after.</summary>
    internal static void MinimapFollows(SetupPageRow[] rows, RustSetupRow[] draft, int was)
    {
        int now = LayoutIn(rows, draft);
        if (now < 0 || now == was) return;
        draft[Array.FindIndex(rows, static r => ReferenceEquals(r.Knob, MapKnobs.Minimap))].Value = (byte)(MapKnobs.Minimap.RungValue(now) ? 1 : 0);
    }

    private static bool AllEffects() => Array.TrueForAll(Effects, static key => Flag(key).V);

    private static void SetEffects(bool on)
    {
        foreach (string key in Effects) Flag(key).Set(on);
    }

    private static Knob<bool> Flag(string key)
        => KnobGroup.Find(key) as Knob<bool> ?? throw new InvalidOperationException($"the setup window's switch {key} is not a setting");

    /// <summary>A CX window: its switch follows the interface choice.</summary>
    private static SetupPageRow Window(string label, string help, string key)
    {
        Knob<bool> k = Flag(key);
        return Switch("", label, help, k, c => k.RungValue(c.Interface));
    }

    /// <summary>One of <see cref="Extras"/> under a card: as the player has it, off under Fixes only.</summary>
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
            SetLayout(card.Layout);
            SetupKnobs.Camera.Set(SetupKnobs.Camera.Values[card.Camera]);
            Alloy.Renderer.Enabled.Set(card.Graphics);
            Flag("sound.enabled").Set(card.Sound);
            if (ReferenceEquals(card, Cards[Fixes])) foreach (string key in Extras) Flag(key).Set(false);
            if (card.Effects || ReferenceEquals(card, Cards[Fixes])) SetEffects(card.Effects);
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
