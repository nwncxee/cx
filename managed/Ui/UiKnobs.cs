using CX.Framework;

namespace CX.Ui;

/// <summary>The <c>ui</c> group: the knobs every CX window shares. <see cref="Font"/> is the text size in design px
/// before GUI scale; <see cref="UiHostService"/> bakes the one atlas at <c>font × GUI scale</c>, sets
/// <see cref="Metrics.Scale"/> from it on a set and on the GUI-scale edge, and every window re-lays out from the
/// atlas epoch. <see cref="Typeface"/> picks the face <c>default</c> is bound to, from <see cref="FontRegistry.Names"/>.</summary>
internal static class UiKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<int> Font, GridPx;
    internal static readonly Knob<float> ConsoleScale;
    /// <summary>The outline ladder (<see cref="TextStyle.OutlineLevels"/>) for the console and posted-string layer.</summary>
    internal static readonly Knob<int> ConsoleOutline;
    /// <summary>The face <c>default</c> binds to; with <see cref="Font"/> it is the base every element's own
    /// <see cref="TextStyle"/> rows follow until set.</summary>
    internal static readonly Knob<string> Typeface;
    /// <summary>The UI's Default weight, 100 to 900, and Default style, Normal or Italic: what text that asks for no
    /// weight or style of its own draws at.</summary>
    internal static readonly Knob<int> FontWeight, FontStyle;
    /// <summary><see cref="HoverFocus"/> is read by <see cref="UiHost"/>; the snapping toggles and
    /// <see cref="GridPx"/> are applied to <see cref="WindowSnap"/> once a frame by <see cref="WindowSnap.Sync"/>.</summary>
    internal static readonly Knob<bool> HoverFocus, Snap, EdgeSnap, LockWindows, NativeMove, TextEdit, Streaming, HideHudCursor;
    /// <summary>Serialized saved screen positions for moved built-in native game panels (<c>key=x,y;...</c>).</summary>
    internal static readonly Knob<string> NativePos;
    /// <summary>Every CX tooltip's dwell, fade times, and background opacity, read live by <see cref="Tooltip"/>.</summary>
    internal static readonly Knob<float> TipDelay, TipFadeIn, TipFadeOut, TipOpacity;
    /// <summary>Draw tooltips on stock game windows with CX's own tooltip box instead of the built-in bubble.</summary>
    internal static readonly Knob<bool> StockTips;
    /// <summary>The one look every CX window follows (<see cref="Theme"/>); a server may hold both.</summary>
    internal static readonly Knob<string> Look, Palette, MotionKnob;
    /// <summary>Animate a fullscreen radial sweep when switching window style or colour palette.</summary>
    internal static readonly Knob<bool> Transition, Sounds, StockWindowSounds;
    /// <summary>How one area gives way to the next in place of the load screen (<see cref="CX.Ui.AreaSwap"/>); 0 leaves the
    /// game's own.</summary>
    internal static readonly Knob<int> AreaSwap;
    /// <summary>The most seconds the picture of an area load stays for textures and shaders missing near the player
    /// (<see cref="CX.Alloy.LoadProgress.WaitStep"/>); 0 waits for none. How long to wait is the player's, so no server holds it.</summary>
    internal static readonly Knob<int> LoadWait;
    /// <summary>Settings panel (<see cref="KnobPanel"/>) scale and background opacity.</summary>
    internal static readonly Knob<float> SettingsScale, SettingsOpacity;
    /// <summary>Where the settings panel opens: the place its title bar was last dragged to, kept at its distance to
    /// the nearest anchor point (Auto) across resizes and clamped on screen; centred until the first move and after
    /// its reset button.</summary>
    internal static readonly WindowPlacement SettingsPlacement;
    /// <summary>While a settings slider is dragged, the panel fades to its title bar and that row.</summary>
    internal static readonly Knob<bool> SeeThrough;
    /// <summary>Held while the settings panel is open: the panel hides and lets go of the pointer and keys.</summary>
    internal static readonly Knob<string> PeekKey;
    /// <summary>The custom palette's colour per <see cref="Role"/>, index-aligned; editable while <see cref="Palette"/> is custom.</summary>
    internal static readonly Knob<uint>[] CustomRgb;
    /// <summary>The id the custom palette saves under (<c>cxpal_&lt;id&gt;</c>).</summary>
    internal static readonly Knob<string> CustomName;

    static UiKnobs()
    {
        G = KnobGroup.Declare("ui", "Interface", "Theme & Fonts", order: 200, title: "Theme & fonts");

        G.Section("Theme");
        Look = G.Dropdown("look", "Window style", new[] { Theme.LookNative, Theme.LookFlat }, Theme.LookNative, new[] { "Game art", "Flat colour" },
                          help: "Visual style for all CX windows. Game art matches NWN's UI textures; Flat colour uses clean panels with the palette below.",
                          changed: Theme.Apply).AllowServer();
        string[] ids = new string[Theme.Palettes.Length], labels = new string[ids.Length];
        for (int i = 0; i < ids.Length; i++) { ids[i] = Theme.Palettes[i].Id; labels[i] = Theme.Palettes[i].Label; }
        Palette = G.Dropdown("palette", "Colour palette", ids, ids[0], labels, open: true,
                             parse: v => (Theme.ValidId(v), v),
                             help: "Colour scheme used by the Flat colour style. Choose a built-in set, Custom to edit colours below, or a palette file from your override folder or server.",
                             changed: Theme.Apply).AllowServer();
        Transition = G.Toggle("transition", "Theme transition", true,
                              help: "Animates a radial sweep across the screen when switching window style or colour palette.",
                              changed: static () => { if (!Transition.V) ThemeTransition.Cancel(); }).AllowServer();
        Sounds = G.Toggle("sounds", "UI sound effects", true,
                          help: "Plays classic interface click, toggle, and window open/close sounds across CX windows.").AllowServer();
        StockWindowSounds = G.Toggle("stocksounds", "Stock window sounds", false, Tier.Advanced,
                                     help: "Use the stock sound files for window open/close. Smooch.").AllowServer();
        StockWindowSounds.ShowIf = static () => Sounds.V;
        MotionKnob = G.Dropdown("motion", "UI animations", new[] { UiMotion.Full, UiMotion.Crisp, UiMotion.Off }, UiMotion.Crisp,
                                new[] { "Full", "Crisp", "Off" },
                                help: "Controls UI glides, fades, and smooth scrolling. Crisp snaps tightly; Off disables UI motion for an instant classic feel.",
                                changed: UiMotion.SyncToRust).AllowServer();

        G.Accordion("Custom palette");
        G.Button("customfrom", "Copy from previous palette", PaletteShare.StartFromPrevious, Tier.User,
                 help: "Copies your previously selected palette into the custom colours and switches to Custom.");
        CustomName = G.Text("customname", "Palette file name", "mine", Tier.User,
                            help: "Short name (1-10 letters, digits, or _) used when saving as cxpal_<name>.txt.");
        G.Button("customsave", "Save to override folder", PaletteShare.Save, Tier.User,
                 help: "Saves your custom palette to override/cxpal_<name>.txt so it appears in the palette list and can be shared.");
        G.Button("customcopy", "Copy palette to clipboard", PaletteShare.Copy, Tier.User,
                 help: "Copies the current palette as shareable text.");
        G.Button("custompaste", "Paste palette from clipboard", PaletteShare.Paste, Tier.User,
                 help: "Imports palette text from your clipboard into the custom colours and switches to Custom.");
        G.Accordion("Custom palette", compact: true);
        G.Section("Palette colours");
        CustomRgb = new Knob<uint>[PaletteText.Labels.Length];
        for (int i = 0; i < CustomRgb.Length; i++)
            CustomRgb[i] = G.Swatch("custom_" + ((Role)i).ToString().ToLowerInvariant(), PaletteText.Labels[i], Theme.Palettes[0].Rgba[i],
                                    Tier.User, help: "Colour used when Colour palette is set to Custom.", changed: Theme.Apply).AllowServer();
        G.Accordion(null);

        G.Section("Text");
        int[] ladder = new int[TextRig.MaxFontPx - TextRig.MinFontPx + 1];
        for (int i = 0; i < ladder.Length; i++) ladder[i] = TextRig.MinFontPx + i;
        Font = G.Dropdown("font", "Text size", ladder, (int)Metrics.DesignFontPx, layout: true,
                          help: "Base text size for all CX windows and labels. Individual widgets can override this in their own settings.").AllowServer();
        FontRegistry.MigrateStored("ui.typeface", "ui.weight", "ui.style");
        Typeface = FontRegistry.Lists(G.Dropdown("typeface", "Typeface", FontRegistry.Names, FontRegistry.DefaultName, FontRegistry.Labels, layout: true, open: true,
                              help: "Font used across CX windows. \"default\" is the game's own font; older CX versions used DejaVu Sans. Type in the list to search the game's, your computer's and the server's fonts.",
                              changed: UiHostService.AskTypeface)).AllowServer();
        FontWeight = G.Dropdown("weight", "Default weight", TextStyle.Weights, FontRegistry.Regular, layout: true,
                            help: "Font thickness for normal text (400 is regular, 700 is bold). Falls back to the nearest weight the font supports.",
                            changed: UiHostService.AskTypeface).AllowServer();
        FontStyle = G.Dropdown("style", "Default style", TextStyle.RowStyles[1..], FontRegistry.StyleNormal,
                           TextStyle.StyleNames[1..], layout: true,
                           help: "Upright or italic letters for normal text. Falls back to upright if the font has no italic style.",
                           changed: UiHostService.AskTypeface).AllowServer();
        FontWeight.ShowIf = FontStyle.ShowIf = static () => FontRegistry.IsFamily(Typeface.V);   // the built-in face and a declared font are one face
        Theme.SetFound(System.Array.Empty<Palette>());

        G.Place("Interface", "Windows & HUD", 205, "Windows & tooltips");
        G.Section("Windows");
        EdgeSnap = G.Toggle("edgesnap", "Snap to screen edges", true,
                            help: "Dragged CX, server, and built-in game windows snap cleanly to screen edges and to each other. Hold Shift while dragging to disable snapping.").AllowServer();
        LockWindows = G.Toggle("lockwindows", "Lock windows in place", false,
                               help: "Keeps every window where it is, so a stray drag cannot move one: CX windows, server windows and built-in game panels. Resizing still works. To lock a single server window, right-click its title bar.",
                               changed: Services.Quickbar.QuickbarService.Relayout);
        NativeMove = G.Toggle("nativemove", "Movable game panels", false,
                              help: "Drag built-in game panels to reposition them with edge and grid snapping. Hold Alt to drag from anywhere on a panel. Turning this off returns panels to their default positions.",
                              changed: NativePanelsBridge.SyncEnabled).AllowServer();
        G.Button("nativereset", "Reset game panel positions", NativePanelsBridge.Reset, Tier.User,
                 help: "Returns all moved built-in game panels to their default positions.");
        NativePos = G.Text("nativepos", "Native panel positions", "", Tier.Hidden,
                           changed: NativePanelsBridge.SyncSavedPositions).Share(Sharing.Always);
        SettingsScale = G.Slider("settingsscale", "Settings panel scale", 0.75f, 2f, 0.05f, 1f, "x",
                                 help: "Scales the CX Settings panel relative to the game's UI scale.").AllowServer();
        SettingsOpacity = G.Slider("settingsopacity", "Settings panel opacity", 0.25f, 1f, 0.05f, 0.97f, "",
                                   help: "Background opacity of the CX Settings panel.").AllowServer();
        SettingsPlacement = new WindowPlacement(G, prefix: "settings");
        G.Button("settingsrecentre", "Reset settings panel position", KnobPanelService.ResetPlacement, Tier.User,
                 help: "Moves the CX Settings panel back to the middle of the screen. Dragging it by its title bar remembers the new place.");
        SeeThrough = G.Toggle("seethrough", "See-through while dragging", true,
                              help: "While you drag a slider in the CX Settings panel, everything but its title bar and that slider fades away, so you can watch the change on screen.");
        PeekKey = G.KeyBind("peekkey", "Peek key", def: "Space", buttons: false,
                            help: "Hold this key while the CX Settings panel is open to hide it and see the game; let go and it comes back as it was. Typing in a field types the key instead.");
        PeekKey.KeyScope = "settings";
        HideHudCursor = G.Toggle("hidehudcursor", "Hide cursor with HUD", false, changed: RustHost.MouseLookSyncAction,
                                 help: "Hides the mouse cursor when you toggle the HUD off with H. Reappears automatically in dialogs, menus, or when unfocused.").AllowServer();
        TextEdit = G.Toggle("textedit", "Modern text box editing", true,
                            help: "Adds text selection (drag, double-click, Shift+arrows, Ctrl+A), Ctrl+C/X/V, and word deletion to the game's built-in text boxes.").AllowServer().NeedsAlloy();
        HoverFocus = G.Toggle("hoverfocus", "Focus window on hover", false, Tier.Advanced,
                              help: "Moves keyboard focus to a CX window when your pointer rests on it, without needing to click.").AllowServer();
        Snap = G.Toggle("snap", "Snap windows to grid", false, Tier.Advanced,
                        help: "Shows an alignment grid while moving or resizing CX, server, or built-in game windows and snaps them to it. Hold Shift while dragging to disable snapping.").AllowServer();
        GridPx = G.Dropdown("gridpx", "Grid spacing", new[] { 25, 50, 75, 100, 150, 200 }, 50, tier: Tier.Advanced,
                            help: "Distance between alignment grid lines, in pixels.").AllowServer();
        G.Section("Tooltips");
        StockTips = G.Toggle("stocktips", "CX tooltips on game windows", false,
                             help: "Replaces the game's built-in tooltips (inventory, spellbook, stores, character sheet, HUD) with crisp CX-styled tooltips.").AllowServer();
        TipDelay = G.Slider("tipdelay", "Tooltip delay", 0f, 2f, 0.05f, Tooltip.DelaySec, "s", Tier.Advanced,
                            help: "How long to hover before a tooltip appears. Moving directly to a neighbouring item shows immediately.").AllowServer();
        TipFadeIn = G.Slider("tipfadein", "Tooltip fade-in", 0f, 1f, 0.01f, Tooltip.FadeInSec, "s", Tier.Advanced,
                             help: "How quickly a tooltip fades in. Set to 0 to appear instantly.").AllowServer();
        TipFadeOut = G.Slider("tipfadeout", "Tooltip fade-out", 0f, 1f, 0.01f, Tooltip.FadeOutSec, "s", Tier.Advanced,
                              help: "How quickly a tooltip fades out when the pointer leaves. Set to 0 to hide instantly.").AllowServer();
        TipOpacity = G.Slider("tipopacity", "Tooltip opacity", 0.5f, 1f, 0.05f, 0.98f, "", Tier.Advanced,
                              help: "Background opacity of CX tooltips.").AllowServer();

        G.Place("Graphics", "Renderer & Quality", 601, "Game UI & console");
        Streaming = G.Toggle("streaming", "Show loading progress bar", true,
                             help: "Shows a slim progress bar at the top while area textures, meshes, and lighting finish loading after a load screen.").AllowServer().NeedsAlloy();
        AreaSwap = G.Dropdown("areaswap", "Area change effect", new[] { 0, 1, 2, 3, 4, 5, 6 }, 0,
                              new[] { "Off", "Mist", "Tiles", "Sketch", "Embers", "Fade", "Just load" },
                              help: "What you see between two areas in place of the loading screen. Mist, Tiles, Sketch and Embers are animated. Fade only dims and brightens. Just load keeps the last view still until the next area is there, and no server can change that. A server can give the others a look of its own.").AllowServer().NeedsAlloy();
        LoadWait = G.Slider("loadwait", "Wait for nearby textures", 0, 45, 1, 20, "s",
                            help: "Keeps the loading screen or the area change effect up until the textures around you are in, for this long at most. It ends early when nothing more arrives, and any key or click ends it. 0 does not wait for them.").NeedsAlloy();
        ConsoleScale = G.Slider("consolescale", "Console text size", 1f, 3f, 0.25f, 1.5f, "x", Tier.Advanced,
                                help: "Scales text in the ~ console and on-screen game messages relative to the default size.").AllowServer().NeedsAlloy();
        ConsoleOutline = G.Dropdown("consoleoutline", "Console text outline", TextStyle.OutlineLevels, 1, TextStyle.OutlineNames, tier: Tier.Advanced,
                                    help: "Adds a dark outline around ~ console and on-screen text so it stays readable over bright scenes.").AllowServer().NeedsAlloy();
    }
}

/// <summary>Every UI group declares here, from every UI service's Initialize, so its rows exist whatever initializes
/// first and whether or not the feature arms. The panel's order is each group's <c>order:</c> (ADR 0030), not this
/// list; what this fixes is the declaration order, which decides <c>/knobs</c> and settles an <c>order</c> tie. A
/// class of its own with no static state: a static method on a group class would run that group's constructor first.</summary>
internal static class UiCategory
{
    internal static void Declare()
    {
        _ = CX.Services.Setup.SetupKnobs.G;   // the driver the masters below ladder on
        _ = CX.Services.Chat.Core.ChatKnobs.G; _ = CX.Services.Chat.Core.SnippetKnobs.G; _ = CX.Services.ChatLog.ChatLogKnobs.G; _ = CX.Services.Dialog.DialogKnobs.G; _ = CX.Services.Nameplate.NameplateKnobs.G;
        _ = CX.Services.CombatText.CombatTextKnobs.G; _ = CX.Services.Inventory.InventoryKnobs.G; _ = CX.Services.Spellbook.SpellbookKnobs.G; _ = CX.Services.Map.MapKnobs.G; _ = CX.Services.Quickbar.QuickbarKnobs.G;
        _ = CX.Services.Radial.RadialKnobs.G; _ = CX.Services.Perf.FpsKnobs.G; _ = CX.Services.Nui.NuiKnobs.G;
        _ = CX.Services.ActionQueue.ActionQueueKnobs.G; _ = CX.Services.Effects.EffectsKnobs.G;
        _ = UiKnobs.G;
    }

    /// <summary>Off-device, read-only (a set would arm the writer against the user's real file): the UI groups
    /// declare in the fixed order above, the typeface row offers the registry's names, the font ladder is 6-32, and
    /// every re-keyed row binds under its current name with its stated default.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UiCategory.SelfCheck");
        Declare();
        string[] order = { "chat", "snippets", "chatlog", "dialog", "nameplate", "combattext", "inventory", "spellbook", "map", "quickbar", "radial", "fps", "nui", "actionqueue", "activeeffects", "ui" };
        int at = -1;
        var all = KnobGroup.All;
        foreach (string g in order)
        {
            int i = -1;
            for (int k = 0; k < all.Count; k++) if (all[k].Name == g) i = k;
            check.Expect(i > at, $"group {g} declares after the one before it");
            at = i;
        }
        check.Expect(!UiKnobs.Typeface.Disabled && UiKnobs.Typeface.Tier == Tier.User && UiKnobs.Typeface.Layout
          && UiKnobs.Typeface.Values.Length >= 1 && UiKnobs.Typeface.Values[0] == FontRegistry.DefaultName, "ui.typeface is a live layout row over the registry's names, default first");
        check.Expect(UiKnobs.Font.Values[0] == TextRig.MinFontPx && UiKnobs.Font.Values[^1] == TextRig.MaxFontPx && UiKnobs.Font.Layout, "ui.font is the 6-32 layout ladder");
        check.Expect(KnobGroup.Find("ui.hoverfocus") == UiKnobs.HoverFocus && !UiKnobs.HoverFocus.Default && UiKnobs.GridPx.Default == 50 && UiKnobs.EdgeSnap.Default,
          "hoverfocus / gridpx / edgesnap carry the cx-ui / cx-quickbar defaults");
        check.Expect(KnobGroup.Find("ui.hidehudcursor") == UiKnobs.HideHudCursor && !UiKnobs.HideHudCursor.Default
          && UiKnobs.HideHudCursor.Tier == Tier.User && UiKnobs.HideHudCursor.Changed == RustHost.MouseLookSyncAction,
          "ui.hidehudcursor is a User toggle defaulting off that syncs cursor visibility on change");
        check.Expect(KnobGroup.Find("fps.enabled") is Knob<bool> fe && fe.Persisted && !fe.Default, "fps.enabled persists and ships off");
        check.Expect(KnobGroup.Find("nameplate.probe") is KnobButton { Tier: Tier.ChatOnly } && KnobGroup.Find("nameplate.mode") == null, "nameplate.probe is the Chat-only button; mode is gone");
        check.Expect(KnobGroup.Find("nameplate.look") is Knob<string> { Default: "auto", Tier: Tier.User }
          && KnobGroup.Find("nameplate.padding") is Knob<string> { Default: "normal", Tier: Tier.Advanced }
          && KnobGroup.Find("nameplate.shadow") is Knob<bool> { Default: true, Tier: Tier.Advanced }
          && KnobGroup.Find("nameplate.portraitframe") is Knob<bool> { Default: true, Tier: Tier.Advanced },
          "nameplate styling knobs bind with expected defaults and tiers");
        check.Expect(KnobGroup.Find("dialog.placed") is Knob<bool> { Tier: Tier.Hidden } && KnobGroup.Find("dialog.x") is Knob<float> { Tier: Tier.Hidden }, "the dialog rect is Hidden state");
        check.Expect(KnobGroup.Find("quickbar.compass") is Knob<bool> { Default: true, EffectiveCategory: "Interface", EffectiveSubmenu: "Map", EffectiveTitle: "Compass" }
          && KnobGroup.Find("quickbar.align") is Knob<int> { Default: 1 }, "quickbar.compass shows by default, as a row of the Map submenu; align defaults to centre");
        check.Expect(KnobGroup.Find("combattext.enabled") is Knob<bool> { Default: true } && KnobGroup.Find("combattext.bannersize") is Knob<float> { Default: 1.3f }, "combattext rows bind");
        check.Expect(KnobGroup.Find("actionqueue.size") is Knob<int> { Default: 40, Tier: Tier.User, EffectiveCategory: "Interface", EffectiveSubmenu: "Action Queue" }
          && KnobGroup.Find("activeeffects.size") is Knob<int> { Default: 40, Tier: Tier.User, EffectiveCategory: "Interface", EffectiveSubmenu: "Effects List" }
          && KnobGroup.Find("actionqueue.preview") is Knob<bool> { Default: false, Tier: Tier.User }
          && KnobGroup.Find("activeeffects.preview") is Knob<bool> { Default: false, Tier: Tier.User },
          "the HUD panels have their own Interface submenus, one icon size, and a preview that starts off");
        var live = CommandRegistry.Global;
        foreach (string dead in new[] { "/np", "/ct", "/qbar", "/compass" }) check.Expect(!live.Knows(dead), $"{dead} is gone");
        check.Expect(KnobGroup.Find("ui.look") is Knob<string> { Default: Theme.LookNative } && KnobGroup.Find("ui.palette") is Knob<string> { Default: "slate" },
          "ui.look and ui.palette bind with their defaults");
        check.Expect(KnobGroup.Find("ui.transition") == UiKnobs.Transition && UiKnobs.Transition.Default && UiKnobs.Transition.Tier == Tier.User,
          "ui.transition is a User toggle defaulting on");
        check.Expect(KnobGroup.Find("ui.stocksounds") == UiKnobs.StockWindowSounds && !UiKnobs.StockWindowSounds.Default
          && UiKnobs.StockWindowSounds.Tier == Tier.Advanced && UiKnobs.StockWindowSounds.ShowIf != null,
          "ui.stocksounds is an Advanced toggle defaulting off, shown when ui.sounds is on");
        check.Expect(KnobGroup.Find("ui.stocktips") == UiKnobs.StockTips && !UiKnobs.StockTips.Default && UiKnobs.StockTips.Tier == Tier.User,
          "ui.stocktips is a User toggle defaulting off");
        check.Expect(KnobGroup.Find("ui.nativemove") == UiKnobs.NativeMove && !UiKnobs.NativeMove.Default && UiKnobs.NativeMove.Tier == Tier.User,
          "ui.nativemove is a User toggle defaulting off");
        check.Expect(KnobGroup.Find("ui.lockwindows") == UiKnobs.LockWindows && !UiKnobs.LockWindows.Default && UiKnobs.LockWindows.Tier == Tier.User,
          "ui.lockwindows is a User toggle defaulting off");
        check.Expect(KnobGroup.Find("ui.nativepos") == UiKnobs.NativePos && UiKnobs.NativePos.Tier == Tier.Hidden,
          "ui.nativepos is Hidden state");
        Theme.SelfCheck(log);
        ThemeTransition.SelfCheck(log);
        PaletteText.SelfCheck(log);
        NativeChrome.SelfCheck(log);
        UiSound.SelfCheck(log);
        UiMotion.SelfCheck(log);
        log.Info(check.Ok ? "UiCategory.SelfCheck: passed" : "UiCategory.SelfCheck: FAILED");
    }
}
