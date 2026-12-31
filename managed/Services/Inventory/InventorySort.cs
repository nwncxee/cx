using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Spellbook;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>The Sort button's menu, the places and page roles each character saved (<see cref="InventoryKnobs.Places"/>), filed
/// under the server's host and the character as the spellbook's are, and the player's groups of items
/// (<see cref="InventoryKnobs.Groups"/>), which every character has.</summary>
internal static class InventorySort
{
    private const string HomesKey = ".at", RolesKey = ".pages", GhostsKey = ".ghosts", NoRoles = "0.0.0.0.0.0";

    private sealed class SortMenuState
    {
        public readonly ContextMenu Menu = new();
        public Window? Win;
        public ExtenderLog? Log;
        public InventoryWindow? Inv;
        /// <summary>The character the window's places are of, empty while none is known.</summary>
        public string Who = "";
        /// <summary>When the character is asked for again while none is known.</summary>
        public long AskAt;
    }

    private static readonly SortMenuState _s = new();

    internal static void Init(ExtenderLog log, InventoryWindow inv)
    {
        _s.Log = log;
        _s.Inv = inv;
        inv.GhostsSaved = static () => { if (_s.Who.Length > 0 && _s.Inv is { } w) Keep(_s.Who + GhostsKey, w.GhostsText); };
        inv.SortSaved = static () => { if (_s.Inv is { } w) Save(_s.Who, w.HomesText, w.RolesText); };
        inv.ItemGroups = SavedGroups();
        inv.GroupsSaved = static () => { if (_s.Inv is { } w) SaveGroups(w.ItemGroups); };
        ItemGroupsPanel.Init(inv);
        _s.Win = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = static () => { if (_s.Menu.Open) _s.Menu.Draw(_s.Log, TextRig.ViewportW, TextRig.ViewportH); },
            OnMouseButton = static (down, btn, x, y) => !Native.ModalPanelUp() && _s.Menu.MouseButton(down, btn, x, y),
            OnMouseMotion = static (x, y) => !Native.ModalPanelUp() && _s.Menu.MouseMove(x, y),
            OnMouseWheel = static dy => !Native.ModalPanelUp() && _s.Menu.MouseWheel(dy),
            OnKey = static (k, m) => !Native.ModalPanelUp() && _s.Menu.Key(k, m),
            HitTestOverride = static (_, _) => _s.Menu.Open && !Native.ModalPanelUp(),
        };
    }

    internal static void OpenMenu(int x, int y)
    {
        if (_s.Win is not Window win || _s.Inv is not { } inv) return;
        if (!_s.Menu.OpenAt(inv.SortMenu(), x, y, TextRig.ViewportW, TextRig.ViewportH, inv.PickSort,
                            static (level, row, tag) => _s.Menu.OpenChild(level, row, _s.Inv!.SortSubmenu(tag)), OnClosed)) return;
        win.SuppressChords = true;
        UiHost.BringToFront(win);
    }

    /// <summary>The inventory closed: so do its menu and the panel of the groups.</summary>
    internal static void CloseMenu()
    {
        if (_s.Menu.Open) _s.Menu.Close();
        ItemGroupsPanel.Close();
    }

    private static void OnClosed()
    {
        if (_s.Win is Window win) win.SuppressChords = false;
    }

    /// <summary>Per frame in the game: a locked item is not sold before the window was first opened either, so read the places as
    /// soon as the character is known.</summary>
    internal static void LoadEarly()
    {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        if (_s.Who.Length > 0 || now < _s.AskAt) return;
        _s.AskAt = now + System.Diagnostics.Stopwatch.Frequency;
        Load();
    }

    /// <summary>The module was left: the next character may be another, with another's places.</summary>
    internal static void Forget()
    {
        if (_s.Who.Length == 0) return;
        _s.Who = "";
        _s.Inv?.LoadSort("", "");
        _s.Inv?.LoadGhosts("");
    }

    /// <summary>The window opens: read what this character saved, when it is another than last time.</summary>
    internal static void Load()
    {
        string key = PlayerIdentity.Key();
        string who = string.IsNullOrWhiteSpace(key) ? "" : SpellbookStore.HostIdentityKey(key);
        if (who == _s.Who || _s.Inv is not { } inv) return;
        _s.Who = who;
        (string homes, string roles) = Saved(who);
        inv.LoadSort(homes, roles);
        inv.LoadGhosts(who.Length == 0 ? "" : InventoryKnobs.Places.Get(who + GhostsKey) ?? "");
    }

    internal static (string Homes, string Roles) Saved(string who)
        => who.Length == 0 ? ("", "") : (InventoryKnobs.Places.Get(who + HomesKey) ?? "", InventoryKnobs.Places.Get(who + RolesKey) ?? "");

    /// <summary>Keep what <paramref name="who"/> set; a character who set nothing keeps no line.</summary>
    internal static void Save(string who, string homes, string roles)
    {
        if (who.Length == 0) return;
        Keep(who + HomesKey, homes);
        Keep(who + RolesKey, roles == NoRoles ? "" : roles);
    }

    internal static ItemGroups SavedGroups()
    {
        int skip = InventoryKnobs.Groups.Prefix.Length + 1;
        return new ItemGroups(string.Join('\n', Array.ConvertAll(InventoryKnobs.Groups.Pairs, p => p.Key[skip..] + "=" + p.Value)));
    }

    /// <summary>Keep the groups. With every character, a page that was for one that is gone is for what else it was for.</summary>
    internal static void SaveGroups(ItemGroups groups)
    {
        var pairs = new List<KeyValuePair<string, string>>();
        foreach (string line in groups.Saved.Split('\n', StringSplitOptions.RemoveEmptyEntries))
        {
            int eq = line.IndexOf('=');
            pairs.Add(new(InventoryKnobs.Groups.Prefix + "." + line[..eq], line[(eq + 1)..]));
        }
        InventoryKnobs.Groups.Replace(pairs);

        var roles = new uint[InventoryModel.Pages];
        foreach ((string key, string text) in InventoryKnobs.Places.Pairs)
        {
            if (!key.EndsWith(RolesKey, StringComparison.Ordinal)) continue;
            RustHost.InvRolesRead(text, roles);
            string left = RustHost.InvRolesText(Array.ConvertAll(roles, groups.Known));
            Keep(key[(InventoryKnobs.Places.Prefix.Length + 1)..], left == NoRoles ? "" : left);
        }
    }

    private static void Keep(string key, string value)
    {
        if (value.Length == 0) InventoryKnobs.Places.Remove(key);
        else if (InventoryKnobs.Places.Get(key) != value) InventoryKnobs.Places.Set(key, value);
    }
}
