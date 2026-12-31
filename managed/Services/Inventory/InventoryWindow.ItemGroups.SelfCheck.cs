using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Ui;
using Row = CX.Ui.KnobPanel.Row;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    /// <summary>A page collects the items of a group the player made, known by their names without the colours. Oracle: the cells
    /// worked out by hand below.</summary>
    private static void ItemGroupsSort(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        w.FactsOf = SortFacts(w);

        // Given a belt whose name has colour codes, a group for "magical belt", page II for armor and page III for the group
        // When the player sorts all pages
        // Then the belt, armor too, is on page III, the helmet on page II, and the rest on page I
        w.ItemGroups.Add();
        w.ItemGroups.Rename(0, "Magic");
        w.ItemGroups.Set(0, NameMatch.Exact, 0, "magical belt");
        w.SetPage(1);
        SortPick(b, TagKind);
        w.SetPage(2);
        SortPick(b, TagGroup);
        string menu = string.Join("|", w.SortSubmenu(TagRoles).Skip(6).Select(r => r.Label)), role = w.SortMenu()[7].Count;
        server.Clear();
        SortPick(b, TagAll);
        server.Run(25f);
        check.Expect(menu == "• Magic|Leave it alone|Edit item groups..." && role == "Magic" && w.RolesText == "0.1.256.0.0.0",
                     $"a page is set to a group in the menu ('{menu}', '{role}', {w.RolesText})");
        check.Expect(SortCells(w) == "101@0,0 105@0,6 106@4,0 107@1,0 108@3,0 109@0,12" && server.Strays == 0 && server.Said() == "",
                     $"a group's items go to its page before that of their kind ({SortCells(w)}; '{server.Said()}')");

        // Given that page for weapons too
        // When the group is removed
        // Then the page is for weapons only, and a new group in its place has neither the page nor the texts
        SortPick(b, TagKind + 1);
        string both = w.SortMenu()[7].Count;
        w.ItemGroups.Remove(0);
        w.GroupsChanged();
        string left = w.RolesText;
        w.ItemGroups.Add();
        check.Expect(both == "2 kinds" && left == "0.1.2.0.0.0" && !w.PageTakes(2, 0) && w.NamesIn(0).Count == 0, $"a group that is gone leaves its page ('{both}', {left})");

        // Given saved roles that name a group there is none of
        // When they are read
        // Then the page is for what else it was for
        w.LoadSort("", "256.514.128.0.0.0");
        check.Expect(w.RolesText == "256.2.128.0.0.0", $"unknown groups are dropped from what a page is for ({w.RolesText})");
    }

    /// <summary>The player makes, fills, uses and removes a group with clicks and keys. Oracle: the texts typed below.</summary>
    private static void ItemGroupsEdited(Checker check, Bench b)
    {
        const uint Enter = 0x0D, Escape = 0x1B;  // not-an-offset: SDL key code
        InventoryWindow w = b.W;
        int saves = 0;
        w.GroupsSaved = () => saves++;
        var editor = new ItemGroupsEditor(w);
        KnobPanel p = editor.Panel;
        var body = new GlyphAtlas { LineHeight = 24, Ascent = 19, SpaceAdvance = 6f };
        var small = new GlyphAtlas { LineHeight = 19, Ascent = 15, SpaceAdvance = 5f };
        for (int cp = 0x20; cp < 0x180; cp++) { body.SetTestGlyph(cp, 11f); small.SetTestGlyph(cp, 8f); }

        Row Named(string key, uint bit = 0, int nth = 0) => p.Rows.Where(r => r.Key == key && r.Bit == bit).ElementAt(nth);
        Row Text(NameMatch how, int nth) => Named("text", (uint)how, nth);
        string Texts(NameMatch how) => string.Join("|", p.Rows.Where(r => r.Key == "text" && r.Bit == (uint)how).Select(r => r.Adds ? "+" : r.Value));
        string Notes() => string.Join("|", p.Rows.Where(r => r.Kind == KnobPanel.RowKind.Note).Select(r => r.Text));
        void Click(float x0, float x1, float y0, float y1) { p.MouseDown((x0 + x1) / 2f, (y0 + y1) / 2f); p.MouseUp(); }
        float Show(Row r) { p.List.Offset = r.Top - 0.4f * p.Em; p.List.Clamp(); return p.RowTop(r); }
        void Press(Row r) { p.BoxRect(r, Show(r), out float x0, out float x1, out float y0, out float y1); Click(x0, x1, y0, y1); }
        void Edit(Row r) { p.ItemRect(r, Show(r), out float x0, out float x1, out float y0, out float y1); Click(x0, x1, y0, y1); }
        void Remove(Row r) { p.RemoveRect(r, Show(r), out float x0, out float x1, out float y0, out float y1); Click(x0, x1, y0, y1); }
        void Type(string text) { for (int i = p.EditText.Length; i > 0; i--) p.EditBackspace(); p.EditInsert(text); p.Key(Enter); }

        // Given no groups
        // When the player opens the panel, adds one, and names it
        // Then it says what a group is, and the new one is on the left
        p.OpenAt(1280f, 800f, 20f, body, small);
        p.MouseUp();
        bool about = Notes().StartsWith("A group is a list of names") && p.Categories.Length == 1;
        Press(Named("add"));
        string made = string.Join("|", p.Categories);
        Press(Named("name"));
        Type("Belts");
        check.Expect(about && made == "Group 1|Add new group..." && string.Join("|", p.Categories) == "Belts|Add new group..." && saves == 2,
                     $"a group is added and named (about {about}, '{made}', '{string.Join("|", p.Categories)}', saved {saves})");

        // Given the group
        // When the player types two parts of names, Enter after each, then Escape
        // Then both are in the list, the panel is still open, and it names the item that matches
        string none = Notes();
        Edit(Text(NameMatch.Contains, 0));
        Type("magical");
        bool goesOn = p.Editing;
        Type("sash");
        p.Key(Escape);
        check.Expect(none.StartsWith("Matches nothing on the backpack pages") && goesOn && p.Open && !p.Editing && Texts(NameMatch.Contains) == "magical|sash|+"
                     && Notes().StartsWith("Matches in your backpack now: Magical Belt."),
                     $"texts are typed one after another ({goesOn}, '{Texts(NameMatch.Contains)}', '{Notes()}')");

        // When they change the second, remove the first, and type a broken regex
        // Then the lists follow, and the panel says what is wrong with the regex
        Edit(Text(NameMatch.Contains, 1));
        Type("girdle");
        Remove(Text(NameMatch.Contains, 0));
        Edit(Text(NameMatch.Regex, 0));
        Type("(belt");
        p.Key(Escape);
        check.Expect(Texts(NameMatch.Contains) == "girdle|+" && Texts(NameMatch.Regex) == "(belt|+" && Notes().Contains("not a regular expression CX can read (unclosed group)")
                     && w.NamesIn(0).Count == 0, $"texts change, go, and are checked ('{Texts(NameMatch.Contains)}', '{Texts(NameMatch.Regex)}', '{Notes()}')");
        Edit(Text(NameMatch.Regex, 0));
        Type("^Mag.*t$");
        bool found = w.NamesIn(0).SequenceEqual(new[] { "Magical Belt" });

        // When they turn page III on
        // Then the page is for the group, and off again it is not
        int roles = 0;
        w.SortSaved = () => roles++;
        Row three = Named("page", 2);
        float top = Show(three);
        p.MouseDown(p.List.X + 5f, top + 2f); p.MouseUp();
        string on = w.RolesText;
        bool shown = Named("page", 2).On;
        top = Show(Named("page", 2));
        p.MouseDown(p.List.X + 5f, top + 2f); p.MouseUp();
        check.Expect(found && on == "0.0.256.0.0.0" && shown && w.RolesText == "0.0.0.0.0.0" && roles == 2, $"a page is given to the group (found {found}, {on}, {w.RolesText}, saved {roles})");

        // When they add a second group, go back to the first, and press Remove twice
        // Then the first press only asks, and the second group is left
        void Pick(int entry) { p.MouseDown(p.Cats.X + 5f, p.Cats.Y + 0.4f * p.Em + entry * (body.LineHeight + 1.2f * p.Em) + 2f); p.MouseUp(); }
        Pick(1);
        bool second = p.Category == 1 && p.Categories.Length == 3 && Texts(NameMatch.Contains) == "+";
        Pick(0);
        bool first = Texts(NameMatch.Contains) == "girdle|+";
        Press(Named("remove"));
        string asks = Named("remove").Text;
        int before = p.Categories.Length;
        Press(Named("remove"));
        check.Expect(second && first && asks == KnobPanel.ConfirmText && before == 3 && string.Join("|", p.Categories) == "Group 2|Add new group...",
                     $"a group is removed by two presses ({second}, {first}, '{asks}', {before}, '{string.Join("|", p.Categories)}')");
        p.Close();
    }

    /// <summary>The groups are saved for every character. Oracle: the lines written by hand below.</summary>
    private static void ItemGroupsSaved(Checker check, Bench b)
    {
        KeyValuePair<string, string>[] groups = InventoryKnobs.Groups.Pairs, places = InventoryKnobs.Places.Pairs;
        static string Lines(KnobBag bag) => string.Join(" ", bag.Pairs.OrderBy(p => p.Key).Select(p => p.Key + "=" + p.Value));
        try
        {
            // Given two groups, and two characters with a page for each, one also for weapons
            // When they are saved and read back, then the second is removed and they are saved again
            // Then they are as they were, and only the pages for the second change
            InventoryKnobs.Places.Replace(Array.Empty<KeyValuePair<string, string>>());
            InventorySort.Save("ann", "", "256.514.0.0.0.0");
            InventorySort.Save("bob", "", "0.0.512.0.0.0");
            var all = new ItemGroups();
            all.Add(); all.Add();
            all.Rename(1, "a = b");
            all.Set(1, NameMatch.Regex, 0, "^x=[a-z]: \\d$");
            InventorySort.SaveGroups(all);
            string saved = Lines(InventoryKnobs.Groups), kept = Lines(InventoryKnobs.Places);
            ItemGroups read = InventorySort.SavedGroups();
            bool same = read.Saved == all.Saved && read.Bits("x=q: 7") == ItemGroups.Bit(1);
            read.Remove(1);
            InventorySort.SaveGroups(read);
            check.Expect(saved == "group.0.name=Group 1 group.1.0=regex:^x=[a-z]: \\d$ group.1.name=a = b" && same && Lines(InventoryKnobs.Groups) == "group.0.name=Group 1",
                         $"groups are saved and read back ('{saved}', same {same}, '{Lines(InventoryKnobs.Groups)}')");
            check.Expect(kept == "lock.ann.pages=256.514.0.0.0.0 lock.bob.pages=0.0.512.0.0.0" && Lines(InventoryKnobs.Places) == "lock.ann.pages=256.2.0.0.0.0",
                         $"no character keeps a page for a group that is gone ('{kept}', '{Lines(InventoryKnobs.Places)}')");
        }
        finally { InventoryKnobs.Groups.Replace(groups); InventoryKnobs.Places.Replace(places); }
    }
}
