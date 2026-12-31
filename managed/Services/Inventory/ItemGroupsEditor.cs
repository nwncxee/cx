using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Framework;
using CX.Ui;
using Row = CX.Ui.KnobPanel.Row;

namespace CX.Services.Inventory;

/// <summary>Where the player makes groups of items: a <see cref="KnobPanel"/> with the groups down its left side and, for the one
/// chosen, its name, which items it has now, a list of texts for each way a name is matched, and the pages it goes on.</summary>
internal sealed class ItemGroupsEditor
{
    private const string AddText = "Add new group...", KeyName = "name", KeyText = "text", KeyPage = "page", KeyAdd = "add", KeyRemove = "remove";
    /// <summary>How many of the matching items are named.</summary>
    private const int NamesShown = 6;

    private const string About =
        "A group is a list of names, such as those of your healing potions. Turn on a page for it, and a sort puts the items with those names on that page. "
      + "The groups are the same for all your characters; which page is for which group is each character's own.";
    private const string Rules = "One match in any of these lists is enough. Capitals and the colors of a name do not matter.";
    private const string RegexRules = "Capitals do matter in a regex, unless it starts with (?i).";
    private const string PagesHelp = "A sort puts this group's items on the pages you turn on. When those are full, they go where the rest of their kind goes.";

    /// <summary>The ways a name is matched, in the order of the lists, and what they are called.</summary>
    private static readonly (NameMatch How, string Title, string Hint)[] Lists =
    {
        (NameMatch.Contains, "The name contains", "Add a part of a name"),
        (NameMatch.Exact, "The name is exactly", "Add a name"),
        (NameMatch.StartsWith, "The name starts with", "Add the start of a name"),
        (NameMatch.EndsWith, "The name ends with", "Add the end of a name"),
        (NameMatch.Regex, "The name matches a regex (advanced)", "Add a regular expression"),
    };

    public readonly KnobPanel Panel;
    private readonly InventoryWindow _inv;
    /// <summary>The group each entry on the left stands for; the one that adds a group is past them.</summary>
    private readonly List<int> _groups = new();
    /// <summary>The first press of the button that removes the group; any other press takes it back.</summary>
    private bool _armed;

    public ItemGroupsEditor(InventoryWindow inv)
    {
        _inv = inv;
        Panel = new KnobPanel
        {
            Title = "Item groups",
            WFrac = 0.46f, HFrac = 0.66f, CatFrac = 0.30f, SubFrac = 0f,
            Source = Layout,
            CategoryPicked = Pick,
            RowPressed = Press,
            CommitLabel = Commit,
        };
    }

    private int Group => (uint)Panel.Category < (uint)_groups.Count ? _groups[Panel.Category] : -1;

    private void Layout()
    {
        _groups.Clear();
        var names = new List<string>();
        for (int g = 0; g < ItemGroups.Max; g++)
            if (_inv.ItemGroups.Name(g) is { Length: > 0 } name) { _groups.Add(g); names.Add(name); }
        if (names.Count < ItemGroups.Max) names.Add(AddText);
        Panel.Categories = names.ToArray();
        if (Panel.Category >= _groups.Count) Panel.Category = Math.Max(0, _groups.Count - 1);

        var rows = new List<Row>();
        if (Group < 0)
        {
            rows.Add(Note(About));
            rows.Add(new Row { Ctl = KnobKind.Button, Key = KeyAdd, Text = "Add a group" });
        }
        else Fill(rows, Group);
        Panel.Publish(rows);
    }

    private void Fill(List<Row> rows, int group)
    {
        ItemGroups all = _inv.ItemGroups;
        rows.Add(Section("Group"));
        rows.Add(new Row { Ctl = KnobKind.Text, Key = KeyName, Text = "Name", Value = all.Name(group) });
        rows.Add(Note(Matching(_inv.NamesIn(group))));
        rows.Add(Note(Rules));

        int texts = 0;
        foreach ((NameMatch how, string title, string hint) in Lists)
        {
            rows.Add(Section(title));
            for (int i = 0; ; i++, texts++)
            {
                string text = all.Text(group, how, i);
                bool adds = text.Length == 0;
                rows.Add(new Row { Kind = KnobPanel.RowKind.Item, Key = KeyText, Bit = (uint)how, Item = i, Adds = adds, Value = text, Text = hint });
                if (adds) break;
                if (all.Wrong(group, how, i) is { Length: > 0 } why)
                    rows.Add(Note($"This is not a regular expression CX can read ({why}), so it matches nothing."));
            }
        }
        rows.Add(Note(RegexRules));
        if (texts >= ItemGroups.MaxTexts) rows.RemoveAll(static r => r.Adds);

        rows.Add(Section("Pages"));
        for (int p = 0; p < _inv.PageLimit; p++)
            rows.Add(new Row { Ctl = KnobKind.Toggle, Key = KeyPage, Bit = (uint)p, Text = "Page " + InventoryWindow.PageName(p), On = _inv.PageTakes(p, group),
                               HelpText = p == 0 ? PagesHelp : "" });
        rows.Add(Section("Remove"));
        rows.Add(new Row { Ctl = KnobKind.Button, Key = KeyRemove, Text = _armed ? KnobPanel.ConfirmText : "Remove this group" });
    }

    private static Row Note(string text) => new() { Kind = KnobPanel.RowKind.Note, Text = text };
    private static Row Section(string title) => new() { Kind = KnobPanel.RowKind.Section, Text = title.ToUpperInvariant() };

    /// <summary>What the group has of the backpack as far as the player has looked through it.</summary>
    private static string Matching(List<string> names)
    {
        if (names.Count == 0) return "Matches nothing on the backpack pages you have looked at.";
        int more = names.Count - NamesShown;
        string list = string.Join(", ", more > 0 ? names.GetRange(0, NamesShown) : names);
        return "Matches in your backpack now: " + list + (more > 0 ? " and " + more.ToString(CultureInfo.InvariantCulture) + " more." : ".");
    }

    private void Pick(int entry)
    {
        _armed = false;
        if (entry < _groups.Count) Panel.Category = entry; else Add();
    }

    private void Add()
    {
        int group = _inv.ItemGroups.Add();
        if (group < 0) return;
        _inv.GroupsChanged();
        // It takes the lowest number free, so it can come before others.
        Panel.Category = _groups.FindAll(g => g < group).Count;
    }

    private void Press(Row row)
    {
        bool armed = _armed;
        _armed = false;
        switch (row.Key)
        {
            case KeyAdd: Add(); break;
            case KeyPage: _inv.TogglePage((int)row.Bit, Group); break;
            case KeyRemove when !armed: _armed = true; break;
            case KeyRemove: _inv.ItemGroups.Remove(Group); _inv.GroupsChanged(); break;
        }
    }

    private void Commit(Row row, string text)
    {
        _armed = false;
        if (Group < 0) return;
        if (row.Key == KeyName) _inv.ItemGroups.Rename(Group, text);
        else _inv.ItemGroups.Set(Group, (NameMatch)row.Bit, row.Item, text);
        _inv.GroupsChanged();
        Layout();
    }
}
