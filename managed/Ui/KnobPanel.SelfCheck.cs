using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

public sealed partial class KnobPanel
{
    /// <summary>Off-device proof: the tree (categories, submenus, rows without ChatOnly/Hidden, section headers),
    /// each control's set through the registry, the per-motion slider apply, the text edit, Escape, the three
    /// independent scrolls, geometry that fits 1280×720 and 1920×1080 with no clipped label; then the semantics --
    /// boxed master, greying, Advanced, Reset, badges, link copy, confirm, swatch channels, lists -- and a zero-alloc draw.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var body = new GlyphAtlas { LineHeight = 24, Ascent = 19, SpaceAdvance = 6f };
        var small = new GlyphAtlas { LineHeight = 19, Ascent = 15, SpaceAdvance = 5f };
        for (int cp = 0x20; cp < 0x180; cp++) { body.SetTestGlyph(cp, cp == ' ' ? 6f : 11f); small.SetTestGlyph(cp, cp == ' ' ? 5f : 8f); }
        foreach (int cp in new[] { 0x2014, 0x21BB, 0x25B8, 0x25BE }) { body.SetTestGlyph(cp, 11f); small.SetTestGlyph(cp, 8f); }

        long now = 0;
        Func<long> realClock = Clock, realTipClock = Tooltip.Clock;
        Func<string, bool> realCopy = CopyText;
        var realTiming = Tooltip.Timing;
        Tooltip.Timing = () => (Tooltip.DelaySec, Tooltip.FadeInSec, Tooltip.FadeOutSec);
        string copied = "";
        Clock = () => now; Tooltip.Clock = () => now;
        CopyText = s => { copied = s; return true; };
        try
        {
            // A throwaway parent group and a child group under it, in a category that has nothing else: every row
            // kind, every tier, a Restart row, a link, a confirming button, an expanded swatch.
            int pressed = 0, changed = 0, wiped = 0, statusN = 0;
            var pg = new KnobGroup("cx-panelparent", "Controls", "Parent", "Enable the parent", "The parent master.", true,
                                   Effect.Restart, null, null, "", register: false);
            var g = new KnobGroup("cx-panelcheck", "Controls", "Panel check", "Enable the check", "The master row.", true,
                                  Effect.Live, null, "cx-panelparent.enabled", "A header line for the note row.", register: false);
            g.PanelStatus = () => $"Running: check — {statusN}";
            g.Section("Field");
            var dens = g.Slider("density", "Density", 0f, 4f, 0.25f, 2f, help: "Blades per patch relative to the stock game, a help line long enough to wrap once at least.", changed: () => changed++);
            var far = g.Slider("far", "Distance", 0, 400, 10, 0, "m", help: "How far grass draws.");
            g.Section("Shadows");
            var shadow = g.Dropdown("shadow", "Grass casts shadows", new[] { 0, 1, 2, 4 }, 1, new[] { "none", "1", "2", "4" }, help: "Cascades.");
            var tex = g.Text("bordertex", "Border grass textures", "grass", help: "Comma-separated texture names.");
            var col = g.Swatch("col", "Colour", 0x11223344u, help: "A swatch.");
            var size = g.Dropdown("size", "Sun shadow resolution", new[] { 512, 1024, 2048 }, 2048, effect: Effect.Restart, help: "Per-cascade map size.");
            var adv = g.Slider("lod", "Full-density radius", 5f, 200f, 1f, 40f, "m", Tier.Advanced, help: "Every blade draws inside this.");
            var advNoHelp = g.Slider("lodmin", "Far density floor", 0.001f, 1f, 0.001f, 0.02f, tier: Tier.Advanced);
            var btn = g.Button("dump", "Dump next frame", () => { pressed++; statusN++; }, help: "Writes the frame's pass images.");
            var wipe = g.Button("wipe", "Forget every server", () => wiped++, help: "Click again to confirm.", confirm: true);
            bool inSession = true; int bound = 0;
            var bind = g.Button("bind", "Bind keys on this server…", () => bound++, help: "Greyed outside a server session.");
            bind.Enabled = () => inSession;
            var link = g.Link("site", "Releases", "https://example.invalid/releases");
            var face = g.Dropdown("typeface", "Typeface", new[] { "default" }, "default", help: "One choice until multi-font.");
            face.Disabled = true;
            var many = g.Dropdown("many", "Many", new[] { "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet" }, "alpha", help: "Ten choices: the list searches.");
            var chat = g.Toggle("prepass", "prepass", true, Tier.ChatOnly);
            g.Swatch("hidden", "hidden", 0u, Tier.Hidden);

            var p = new KnobPanel();
            p.ResolveParent = grp => ReferenceEquals(grp, g) ? pg.Master : null;
            // The registry is live: point the panel at the throwaway group directly (it is not enumerated).
            p.Category = Array.IndexOf(KnobCategories, "Controls");
            p.OpenAt(1280f, 720f, FacePx, body, small);
            p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.LayoutRows();
            check.Expect(p.Open && MathF.Abs(p.W - 896f) < 0.5f && MathF.Abs(p.H - 540f) < 0.5f, $"70%×75% of 1280×720 ({p.W}×{p.H})");
            check.Expect(MathF.Abs(p.X - 192f) < 0.5f && MathF.Abs(p.Y - 90f) < 0.5f, "centred");
            check.Expect(p.Cats.W < p.SubCol.W && p.SubCol.W < p.List.W && MathF.Abs(p.Cats.W + p.SubCol.W + p.List.W - p.W) < 0.5f, "columns split 18/22/60 and fill the width");

            Row R(Knob k) { foreach (Row r in p.Rows) if (r.Kind == RowKind.Knob && ReferenceEquals(r.K, k)) return r; throw new InvalidOperationException(k.Key + " has no row"); }
            int Count(RowKind kind) { int n = 0; foreach (Row r in p.Rows) if (r.Kind == kind) n++; return n; }
            bool Has(Knob k) { foreach (Row r in p.Rows) if (ReferenceEquals(r.K, k)) return true; return false; }
            Row? Find(RowKind kind) { foreach (Row r in p.Rows) if (r.Kind == kind) return r; return null; }
            float right = p.List.X + p.List.W - p.Pad - ScrollColumn.BarW;
            void Show(Row r) { p.List.Offset = r.Top - 0.4f * p.Em; p.List.Clamp(); }
            void Press(float mx, float my) { p.MouseDown(mx, my); p.MouseUp(); }
            void PressBox(Row r) { Show(r); p.BoxRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1); Press((x0 + x1) * 0.5f, (y0 + y1) * 0.5f); }
            void PressToggle(Row r) { Show(r); p.ControlAnchor(r, p.List.ToScreen(r.Top), out float rr, out float cy); Press(rr - 5f, cy); }

            // The tree: header note, status, the boxed master first, sections, User rows in order, the closed disclosure; no Advanced/ChatOnly/Hidden row.
            check.Expect(p.Rows[0].Kind == RowKind.Note && p.Rows[1].Kind == RowKind.Status && p.Rows[1].Help.Length == 1 && p.Rows[1].Help[0] == "Running: check — 0", "the header note, then the status line");
            check.Expect(p.Rows[2].Kind == RowKind.Knob && p.Rows[2].K == g.Master && p.Rows[2].Master && p.Rows[2].H > 3.3f * FacePx + 0.8f * FacePx, "the master is the first knob row, boxed and taller by its margins");
            check.Expect(p.Rows[3].Kind == RowKind.Section && p.Rows[3].Text == "FIELD" && p.Rows[6].Text == "SHADOWS", "section headers appear where the section changes, upper-cased");
            check.Expect(Count(RowKind.Knob) == 13 && Count(RowKind.Advanced) == 1 && !Has(adv) && !Has(advNoHelp) && !Has(chat), $"13 User rows, one closed disclosure, no Advanced / ChatOnly / Hidden row ({Count(RowKind.Knob)})");
            check.Expect(p.Rows[p.Rows.Count - 1].Kind == RowKind.Advanced && p.Rows[p.Rows.Count - 1].Text == AdvancedClosed, "the disclosure is the last row, closed");
            check.Expect(Find(RowKind.Strip) == null && !p.MasterOff, "parent and master on: no strip, nothing greyed");
            Row dr = R(dens);
            check.Expect(p.Greyed(R(face)) && !p.Greyed(dr), "a Disabled knob's row is greyed while everything else is live");
            PressBox(R(face));
            check.Expect(!p.Drop.Open, "a press on the disabled dropdown opens nothing");
            check.Expect(dr.Help.Length >= 2 && dr.H > 3.3f * FacePx, "a long help wraps under the label and the row grows");
            check.Expect(dr.Value == "2" && MathF.Abs(dr.Norm - 0.5f) < 0.001f && !dr.OffDefault, "the slider row caches its value text, knob position and default state");
            Row sr = R(size);
            check.Expect(sr.Restart && !sr.Moved && sr.ExtraW > 0f && !R(btn).Restart, "a Restart row reserves the badge; a button has none");
            Row lr = R(link);
            check.Expect(lr.Help.Length >= 1 && lr.Help[0].StartsWith("https://") && lr.Label.Length == 1 && lr.Label[0] == "Releases", "a link row shows its label with the address beneath");

            // No clipped text: every label fits left of its control, every help line fits, at both sizes.
            void FitCheck(string at)
            {
                foreach (Row r in p.Rows)
                {
                    if (r.Kind != RowKind.Knob) continue;
                    float lw = p.LabelW(r);
                    foreach (string l in r.Label) check.Expect(UiText.Measure(body, l) <= lw + 0.5f, $"{at}: label line '{l}' fits left of its control");
                    foreach (string l in r.Help) check.Expect(UiText.Measure(small, l) <= lw + r.ExtraW + 0.5f, $"{at}: help line fits left of the control");
                    check.Expect(r.H >= 0.8f * p.Em + r.Label.Length * body.LineHeight + (r.Help.Length > 0 ? r.Help.Length * small.LineHeight : 0f), $"{at}: the row is tall enough for its lines");
                }
            }
            FitCheck("720p");

            // Toggle: press the master's pill -> the master goes off, every value row greys, the action and link rows do not.
            Row mr = R(g.Master!);
            PressToggle(mr);
            check.Expect(!g.Master!.V && p.MasterOff && p.Greyed(dr) && p.Greyed(sr) && !p.Greyed(mr) && !p.Greyed(R(btn)) && !p.Greyed(lr), "pressing the master toggle flips it; value rows grey, the master, the button and the link stay live");
            mr.Refresh();
            check.Expect(mr.OffDefault && SubDirty(g), "the master left its default: the row and the submenu carry the dot");
            // A greyed value row is inert; the greyed submenu's button still fires.
            Show(dr); p.TrackRect(dr, p.List.ToScreen(dr.Top), out float tx0, out float tx1, out float tcy);
            Press(tx1 - 1f, tcy);
            check.Expect(dens.V == 2f, "a press on a greyed slider changes nothing");
            PressBox(R(btn));
            check.Expect(pressed == 1, "the action row fires under an off master");
            check.Expect(p.Rows[1].Help[0] == "Running: check — 1", "a press that changed the status line re-laid it out");
            PressToggle(R(g.Master!));
            check.Expect(g.Master.V && !p.MasterOff && !p.Greyed(dr), "the master back on: rows live again");
            check.Expect(Find(RowKind.Strip) == null, "the group's own master never lays the strip");

            // Parent off: the strip above the rows, every value row greyed, the master too is a value row of ITS group but stays live here.
            pg.Master!.Set(false);
            p.LayoutRows();
            Row? strip = Find(RowKind.Strip);
            check.Expect(strip != null && p.Rows[0] == strip && strip.Help.Length >= 1 && strip.Text.StartsWith("Enable the parent is off") && strip.Text.Contains("Controls » Parent (restart)"), $"an off ancestor lays the strip first, naming it and where to turn it on ({strip?.Text})");
            check.Expect(p.MasterOff && p.Greyed(R(dens)) && !p.Greyed(R(g.Master!)) && !p.Greyed(R(btn)) && !p.Greyed(R(link)), "under an off ancestor the value rows grey; master, button and link stay live");
            PressBox(R(btn));
            check.Expect(pressed == 2, "the button fires under an off ancestor");
            pg.Master.Set(true);
            // The parent flipped without the panel: the stale strip goes on the next press.
            check.Expect(Find(RowKind.Strip) != null, "the strip is laid until the next input");
            p.List.Reset(); Press(p.List.X + 5f, p.List.Y + 2f);
            check.Expect(Find(RowKind.Strip) == null && !p.MasterOff, "a press re-lays the rows once the ancestor is back on");

            // Slider: press the track at its right end, then drag to the middle: two sets, applied per motion.
            dr = R(dens); Show(dr);
            p.TrackRect(dr, p.List.ToScreen(dr.Top), out tx0, out tx1, out tcy);
            int before = changed;
            check.Expect(p.MouseDown(tx1 - 1f, tcy) && dens.V == 4f && changed == before + 1, $"a track press sets the value under the pointer ({dens.V})");
            p.MouseMove((tx0 + tx1) * 0.5f, tcy);
            check.Expect(MathF.Abs(dens.V - 2f) < 0.01f && changed == before + 2, $"dragging applies per motion, snapped to the step ({dens.V})");
            p.MouseMove(tx0 - 50f, tcy);
            check.Expect(dens.V == 0f && p.MouseUp(), "the drag clamps at the range and release ends it");
            dr.Refresh();
            check.Expect(dr.OffDefault && SubDirty(g), "an off-default slider carries the dot and marks the submenu");
            // Int slider snaps to whole steps.
            Row fr = R(far); Show(fr); p.TrackRect(fr, p.List.ToScreen(fr.Top), out float fx0, out float fx1, out float fcy);
            Press(fx0 + (fx1 - fx0) * 0.5f, fcy);
            check.Expect(far.V == 200 && fr.K!.Format() == "200", $"an int slider snaps to its step ({far.V})");
            // Value box: type an exact value.
            Show(dr); p.ValueRect(dr, p.List.ToScreen(dr.Top), out float vx0, out float vx1, out float vy0, out float vy1);
            Press((vx0 + vx1) * 0.5f, (vy0 + vy1) * 0.5f);
            check.Expect(p.Editing && p.EditingRow(dr), "a value-box press starts an edit");
            p.EditInsert("3.5"); p.Key(0x0D);
            check.Expect(!p.Editing && dens.V == 3.5f, $"Enter commits the typed value through Parse ({dens.V})");
            Press((vx0 + vx1) * 0.5f, (vy0 + vy1) * 0.5f); p.EditInsert("9"); p.Key(0x1B);
            check.Expect(!p.Editing && dens.V == 3.5f && p.Open, "Escape cancels the edit and leaves the panel open");
            // Dropdown: open, pick the last.
            Row shr = R(shadow); PressBox(shr);
            check.Expect(p.Drop.Open && ReferenceEquals(p.Drop.Tag, shr) && p.Drop.Selected == 1, "the dropdown press opens the list on the current choice");
            Press(p.Drop.X + 5f, p.Drop.ItemTop(3) + 2f);
            check.Expect(!p.Drop.Open && shadow.V == 4, $"picking the last choice sets its value ({shadow.V})");
            check.Expect(!p.Drop.Searching, "four choices: no search row");
            // a long list opens searchable; typed text filters it and Enter picks the one match.
            Row manyRow = R(many); PressBox(manyRow);
            check.Expect(p.Drop.Open && p.Drop.Searching && p.Editing, "ten choices open with the search row, and the panel wants text");
            p.EditInsert("JU");
            check.Expect(p.Drop.Shown == 1 && p.Drop.Filter == "JU", $"typing filters the list, case-folded ({p.Drop.Shown})");
            p.Key(0x08);
            check.Expect(p.Drop.Filter == "J" && p.Drop.Shown == 1, "backspace edits the filter, not a field");
            p.Key(0x0D);
            check.Expect(!p.Drop.Open && !p.Editing && many.V == "juliet", $"Enter picks the one match ({many.V})");
            PressBox(manyRow); p.EditInsert("l");
            check.Expect(p.Drop.Shown == 6 && p.Drop.ChoiceAt(0) == 0 && p.Drop.ChoiceAt(1) == 2, "'l' keeps the six choices with an l, alpha first");
            Press(p.Drop.X + 5f, p.Drop.List.Y + p.Drop.ItemH + 2f);
            check.Expect(!p.Drop.Open && many.V == "charlie", $"the second visible row is the second choice with an l ({many.V})");
            // Text: seeded with the value, edited, committed.
            Row tr = R(tex); PressBox(tr);
            check.Expect(p.Editing && p.EditText == "grass", "a text press seeds the edit with the value");
            p.EditBackspace(); p.EditInsert("y,moss"); p.Key(0x40000058);
            check.Expect(tex.V == "grasy,moss", $"KP_Enter commits the text ({tex.V})");
            // Swatch: hex edit, then the colour box expands four channel rows in place; a channel drag sets its byte.
            Row cr = R(col); PressBox(cr);
            p.EditBackspace(); p.EditBackspace(); p.EditInsert("ff"); p.Key(0x0D);
            check.Expect(col.V == 0x112233ffu, $"the swatch hex box edits the colour ({col.V:x8})");
            Show(cr); p.SwatchRect(cr, p.List.ToScreen(cr.Top), out float swx0, out float swx1, out float swy0, out float swy1);
            Press((swx0 + swx1) * 0.5f, (swy0 + swy1) * 0.5f);
            cr = R(col);
            int ci = p._rows.IndexOf(cr);
            check.Expect(Count(RowKind.Channel) == 4 && p.Rows[ci + 1].Kind == RowKind.Channel && p.Rows[ci + 1].Channel == 0 && p.Rows[ci + 4].Channel == 3 && p.Rows[ci + 4].Text == "A", "the colour box expands R/G/B/A channel rows right under the swatch");
            Row gch = p.Rows[ci + 2];
            check.Expect(gch.Byte == 0x22 && gch.Value == "34" && MathF.Abs(gch.Norm - 0x22 / 255f) < 0.001f, $"a channel row caches its byte ({gch.Value})");
            Show(gch); p.TrackRect(gch, p.List.ToScreen(gch.Top), out float gx0, out float gx1, out float gcy);
            Press(gx1 + 2f, gcy);
            check.Expect(col.V == 0x11ff33ffu, $"dragging the G channel to its end sets that byte only ({col.V:x8})");
            Show(gch); p.ValueRect(gch, p.List.ToScreen(gch.Top), out float gv0, out float gv1, out float gy0, out float gy1);
            Press((gv0 + gv1) * 0.5f, (gy0 + gy1) * 0.5f); p.EditInsert("16"); p.Key(0x0D);
            check.Expect(col.V == 0x111033ffu, $"a channel value box takes 0-255 ({col.V:x8})");
            Show(cr); p.SwatchRect(cr, p.List.ToScreen(cr.Top), out swx0, out swx1, out swy0, out swy1);
            Press((swx0 + swx1) * 0.5f, (swy0 + swy1) * 0.5f);
            check.Expect(Count(RowKind.Channel) == 0, "a second press on the colour box folds the channels");

            // Restart badge: a Restart dropdown moved off its boot value shows amber; back on it, plain.
            sr = R(size); PressBox(sr);
            Press(p.Drop.X + 5f, p.Drop.ItemTop(0) + 2f);
            sr.Refresh();
            check.Expect(size.V == 512 && sr.Moved && sr.OffDefault && size.Boot == 2048, "a Restart row whose value left Boot is amber-badged");
            size.Set(2048); sr.Refresh();
            check.Expect(!sr.Moved && !sr.OffDefault, "back at the boot value the badge is plain again");

            // Link: a press copies the address and flashes "copied" for a while.
            lr = R(link); Show(lr);
            Press(p.List.X + p.Pad + 5f, p.List.ToScreen(lr.Top) + 5f);
            check.Expect(copied == "https://example.invalid/releases" && p.CopiedShown(lr), "a link row press copies its address and flashes");
            now += (long)((CopiedSec + 0.1f) * Stopwatch.Frequency);
            check.Expect(!p.CopiedShown(lr), "the flash ends after CopiedSec");
            check.Expect(g.Master.V && !p.MasterOff, "the link press set nothing");

            // Two-click confirm: the first press arms, the second within 3 s fires, a late second press re-arms only.
            Row wr = R(wipe);
            PressBox(wr);
            check.Expect(wiped == 0 && p.ConfirmArmed(wr), "the first press on a confirming button arms it and fires nothing");
            now += (long)(1f * Stopwatch.Frequency);
            PressBox(wr);
            check.Expect(wiped == 1 && !p.ConfirmArmed(wr), "the second press within 3 s fires");
            PressBox(wr);
            now += (long)((KnobButton.ConfirmSec + 0.1f) * Stopwatch.Frequency);
            check.Expect(!p.ConfirmArmed(wr), "the arm expires after 3 s");
            PressBox(wr);
            check.Expect(wiped == 1 && p.ConfirmArmed(wr), "a press after the window re-arms rather than fires");
            PressBox(R(btn));
            check.Expect(!p.ConfirmArmed(wr) && pressed == 3, "a press elsewhere disarms");

            // A button's own Enabled predicate: false greys the row and swallows the press, true fires it.
            inSession = false;
            check.Expect(p.Greyed(R(bind)) && !p.Greyed(R(btn)), "a button whose Enabled says no is greyed; one without stays live");
            PressBox(R(bind));
            check.Expect(bound == 0, "a press on a greyed button fires nothing");
            inSession = true;
            PressBox(R(bind));
            check.Expect(!p.Greyed(R(bind)) && bound == 1, "Enabled back on: the row is live and the press fires");

            // Advanced: hidden until disclosed; disclosed rows are compact; the marker only where there is help; hover shows the tooltip after the dwell.
            Row advRow = p.Rows[p.Rows.Count - 1]; Show(advRow);
            Press(p.List.X + p.Pad + 5f, p.List.ToScreen(advRow.Top) + advRow.H - 5f);
            check.Expect(p.AdvOpen && Has(adv) && Has(advNoHelp) && !Has(chat), "pressing the disclosure reveals the Advanced rows and nothing else");
            Row ar = R(adv), anr = R(advNoHelp);
            check.Expect(ar.Adv && ar.HasMark && ar.Help.Length == 0 && ar.H < 3.3f * FacePx, "an Advanced row with help is compact, its help behind the marker");
            check.Expect(anr.Adv && !anr.HasMark && anr.ExtraW == 0f, "an Advanced row without help has no marker");
            check.Expect(ar.Label.Length == 2, $"a long Advanced label still wraps at 720p ({ar.Label.Length})");
            Show(ar);
            float hx = p.MarkX(ar) + 2f, hy = p.List.ToScreen(ar.Top) + 0.6f * p.Em;
            p.MouseMove(hx, hy);
            check.Expect(p.Tip.Hovering && ReferenceEquals(p.Tip.Key, ar) && !p.Tip.Visible, "hovering the marker starts the tooltip dwell");
            now += (long)((Tooltip.DelaySec + 0.05f) * Stopwatch.Frequency);
            check.Expect(p.Tip.Visible && p.Tip.Text == "Every blade draws inside this.", "after the dwell the row's help shows");
            p.MouseMove(hx - 5f * p.Em, hy);
            check.Expect(!p.Tip.Hovering, "leaving the marker hides it");
            foreach (Row r in p.Rows) if (r.Adv) { Show(r); p.MouseMove(p.MarkX(r) + 2f, p.List.ToScreen(r.Top) + 0.6f * p.Em); check.Expect(p.Tip.Hovering == r.HasMark, "only a marked row hovers"); }
            p.MouseMove(1f, 1f);
            FitCheck("720p advanced");
            // Reset section (footer): far away from top-right Close ×, requires two-click confirmation,
            // restores User + Advanced rows, leaves ChatOnly and Hidden untouched, and clears the dots.
            adv.Set(90f); chat.Set(false);
            Knob hidden = g.Get("hidden")!; hidden.Parse("deadbeef");
            check.Expect(SubDirty(g) && R(dens).OffDefault, "off-default rows before the reset");
            p.ResetRect(out float rx0, out float rx1, out float ry0, out float ry1);
            check.Expect(ry0 > p.Y + p.H * 0.8f, $"Reset section sits in the bottom footer far from Close × ({ry0} vs top {p.Y})");
            Press((rx0 + rx1) * 0.5f, (ry0 + ry1) * 0.5f);
            check.Expect(p.ResetConfirmArmed && !dens.IsDefault, "first press on Reset section arms confirmation and changes nothing");
            now += (long)((KnobButton.ConfirmSec + 0.1f) * Stopwatch.Frequency);
            check.Expect(!p.ResetConfirmArmed, "Reset section confirmation expires after 3 s");
            Press((rx0 + rx1) * 0.5f, (ry0 + ry1) * 0.5f);
            check.Expect(p.ResetConfirmArmed, "re-arming after expiry arms again rather than resetting");
            now += (long)(1f * Stopwatch.Frequency);
            Press((rx0 + rx1) * 0.5f, (ry0 + ry1) * 0.5f);
            check.Expect(!p.ResetConfirmArmed && dens.IsDefault && far.IsDefault && shadow.IsDefault && tex.IsDefault && col.IsDefault && adv.IsDefault && size.IsDefault, "second press within 3 s restores every User and Advanced row");
            check.Expect(!chat.V && hidden.Format() == "deadbeef", "Reset leaves ChatOnly and Hidden keys alone");
            foreach (Row r in p.Rows) if (r.Kind == RowKind.Knob) { r.Refresh(); check.Expect(!r.OffDefault, $"{r.K!.Key}: no dot after the reset"); }
            check.Expect(!SubDirty(g), "the submenu dot is gone after the reset");
            Press((rx0 + rx1) * 0.5f, (ry0 + ry1) * 0.5f);
            check.Expect(!p.ResetConfirmArmed, "Reset section does not arm when the submenu is already at defaults");
            chat.Set(true); hidden.Parse("00000000");
            check.Expect(p.Rows[1].Help[0] == "Running: check — 3", "the status line follows the presses");

            // A submenu change closes the disclosure; a status-only group is its status.
            var z = new KnobGroup("cx-panelzero", "Controls", "Zero", null, null, true, Effect.Live, null, null, "", register: false);
            z.PanelStatus = () => "line one\nline two that is long enough to wrap in the column at seven twenty by twelve eighty for sure";
            p._subs = new[] { new SubMenu(g), new SubMenu(z) }; p.SelectSub(1); p.LayoutRows();
            check.Expect(p.Sub == 1 && !p.AdvOpen && p.Rows.Count == 1 && p.Rows[0].Kind == RowKind.Status && p.Rows[0].Help.Length >= 3 && !p._resettable, "a zero-knob group renders its status as the whole body, no reset box");
            p.Sub = 7;
            bool threw = false;
            try { p.LayoutRows(); } catch (IndexOutOfRangeException) { threw = true; }
            check.Expect(!threw && p.Sub == 1, "a tab past the end opens the last tab");
            // A ShowIf row: absent while its predicate says no, laid out once a pick turns it true.
            var cg = new KnobGroup("cx-panelshowif", "Controls", "ShowIf", null, null, true, Effect.Live, null, null, "", register: false);
            var pick = cg.Dropdown("pick", "Pick", new[] { "a", "b" }, "a", help: "Which one.");
            var dep = cg.Slider("dep", "Only with b", 0f, 1f, 0.1f, 0.5f, help: "Shows when b is picked.");
            dep.ShowIf = () => pick.V == "b";
            p._subs = new[] { new SubMenu(cg) }; p.SelectSub(0); p.LayoutRows();
            check.Expect(Has(pick) && !Has(dep), "a row whose ShowIf says no is not laid out");
            p.PickChoice(R(pick), 1);
            check.Expect(pick.V == "b" && Has(dep), "picking the choice it waits on lays the row out");
            p.PickChoice(R(pick), 0);
            check.Expect(!Has(dep), "...and picking away takes it out again");
            // A tapered slider: the middle of the track is a quarter of the range, and the grip rests where it was let go.
            var tg = new KnobGroup("cx-paneltaper", "Controls", "Taper", null, null, true, Effect.Live, null, null, "", register: false);
            var thin = tg.Slider("thin", "Thin", 0f, 0.9f, 0.001f, 0f, help: "Fine at the low end.").Taper();
            p._subs = new[] { new SubMenu(tg) }; p.SelectSub(0); p.LayoutRows();
            Row thinRow = R(thin); Show(thinRow);
            p.TrackRect(thinRow, p.List.ToScreen(thinRow.Top), out float nx0, out float nx1, out float ncy);
            Press((nx0 + nx1) * 0.5f, ncy); thinRow.Refresh();
            check.Expect(thin.V == 0.225f && thinRow.Value == "0.225" && MathF.Abs(thinRow.Norm - 0.5f) < 0.001f,
                         $"a tapered slider's middle is a quarter of its range ({thinRow.Value} at {thinRow.Norm:F3})");
            check.Expect(thin.Parse("0.3") && thin.V == 0.3f, "...and a typed value is taken as it stands");
            // A shared submenu: each group under its heading, greyed by its own gate only; a chat-only master that is
            // off lays a strip that turns it back on; a diagnostics-only group earns no submenu.
            var sa = new KnobGroup("cx-sharea", "Controls", "Shared", "Enable A", "A's master.", true, Effect.Live, null, null, "", register: false, title: "Alpha");
            var aRow = sa.Toggle("x", "A row", true, help: "A help.");
            var sb = new KnobGroup("cx-shareb", "Controls", "Shared", "Enable B", null, false, Effect.Live, null, null, "", register: false,
                                   masterTier: Tier.ChatOnly, title: "Bravo");
            var bRow = sb.Toggle("y", "B row", true, help: "B help.");
            var diag = new KnobGroup("cx-sharediag", "Controls", "Diag", null, null, true, Effect.Live, null, null, "", register: false);
            diag.Toggle("probe", "probe", false, Tier.ChatOnly); diag.Status = () => "counters";
            var own = new KnobGroup("cx-shareown", "Controls", "Own", "Own", "Own surface.", true, Effect.Live, null, null, "", register: false) { OwnSurface = true };
            own.Toggle("row", "Own row", true, help: "Shown on own surface.");
            check.Expect(Shown(sa) && Shown(sb) && !Shown(diag) && !Shown(own), "a group with rows is shown; ChatOnly-and-Status and OwnSurface groups are not");
            p._subs = new[] { new SubMenu(sa, sb) }; p.SelectSub(0); p.LayoutRows();
            check.Expect(Count(RowKind.Heading) == 2 && p.Rows[0].Kind == RowKind.Heading && p.Rows[0].Text == "Alpha", "a shared submenu heads each group with its title");
            check.Expect(!p.Rows.Exists(r => r.Kind == RowKind.Knob && ReferenceEquals(r.K, sb.Master)) && !p.Greyed(R(aRow)) && p.Greyed(R(bRow)), "B's chat-only master is no row; off, it greys B's rows only");
            Row? bStrip = Find(RowKind.Strip);
            check.Expect(bStrip != null && bStrip.K == sb.Master && bStrip.Text.Contains("cx-shareb.enabled=0"), "an off chat-only master lays a strip naming its cfg key");
            Show(bStrip!); Press(p.List.X + p.Pad + 2f * p.Em, p.List.ToScreen(bStrip!.Top) + bStrip.H - 0.5f * p.Em);
            check.Expect(sb.Master!.V && Find(RowKind.Strip) == null && !p.Greyed(R(bRow)), "a press on that strip turns the master back on");
            sa.Master!.Set(false);
            check.Expect(p.Greyed(R(aRow)) && !p.Greyed(R(bRow)), "A's master off greys A's rows, not B's");
            p._subs = new[] { new SubMenu(g), new SubMenu(z) };
            p.SelectSub(0); p.LayoutRows();
            check.Expect(p.Sub == 0 && Count(RowKind.Knob) == 13 && !p.AdvOpen, "back to the group: the disclosure is closed again");

            // Independent scrolls: the knob list overflows at 720p, the nav columns do not; each wheel hits its own column.
            check.Expect(p.List.Overflows && !p.Cats.Overflows, "the row column scrolls; five categories fit");
            p.List.Reset();
            p.MouseMove(p.List.X + 10f, p.List.Y + 10f); p.MouseWheel(-1);
            check.Expect(p.List.Offset > 0f && p.Cats.Offset == 0f && p.SubCol.Offset == 0f, "a wheel over the rows scrolls the rows only");
            p.MouseMove(p.Cats.X + 10f, p.Cats.Y + 10f); p.MouseWheel(-1);
            check.Expect(p.Cats.Offset == 0f && p.List.Offset > 0f, "a wheel over a column that fits moves nothing else");
            // Header drag moves the panel and its columns; a category press relayouts.
            UiHost.Alone(() => KnobPanelService.NewWindow(p));   // the header drag is the window frame's
            float ox = p.X, oy = p.Y;
            p.MouseDown(p.X + p.Pad + 5f, p.Y + 5f); p.MouseMove(p.X + p.Pad + 35f, p.Y + 25f); p.MouseUp();
            check.Expect(MathF.Abs(p.X - ox - 30f) < 0.5f && MathF.Abs(p.Y - oy - 20f) < 0.5f && MathF.Abs(p.List.X - (p.X + p.Cats.W + p.SubCol.W)) < 0.5f, "the header drags the panel and the columns follow");
            // Given the header grabbed and the pointer moving it
            // When the game window loses focus and the pointer then moves with no release
            // Then the drag has ended where it stood and the late release is still swallowed
            p.MouseDown(p.X + p.Pad + 5f, p.Y + 5f); p.MouseMove(p.X + p.Pad + 15f, p.Y + 5f);
            float lostX = p.X;
            p.CancelDrags(); p.MouseMove(p.X + 200f, p.Y + 5f);
            check.Expect(!p.Moving && p.X == lostX && p.MouseUp(), "focus lost ends the header drag where it stood; the late release is still the panel's");
            p.Mover!.Detach();
            p.MouseDown(p.Cats.X + 10f, p.CatTop(2) + 5f); p.MouseUp();
            check.Expect(p.Category == 2 && p.Sub == (p.Subs.Count > 0 ? 0 : -1), "a category press selects it and its first submenu");
            check.Expect(!p.MouseDown(1f, 1f), "a press off the panel is not consumed");
            // 1080p: the same tree fits with nothing clipped, Advanced open.
            p.Category = Array.IndexOf(KnobCategories, "Controls");
            p.OpenAt(1920f, 1080f, FacePx, body, small); p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.AdvOpen = true; p.LayoutRows();
            check.Expect(MathF.Abs(p.W - 1344f) < 0.5f && MathF.Abs(p.H - 810f) < 0.5f, "70%×75% of 1920×1080");
            FitCheck("1080p");

            // 1080p at UI scale 3.0: FitFacePx caps em so every column stays legible and the panel stays on-screen; 4K keeps full 60px.
            p.FitFacePx(1920f, 1080f, 3f, out float bpx3, out float spx3);
            p.FitFacePx(3840f, 2160f, 3f, out float bpx4k, out _);
            check.Expect(bpx4k == 60f && bpx3 < 60f, $"4K at 3x keeps full 60px ({bpx4k}); 1080p caps body ({bpx3})");
            var body3 = new GlyphAtlas { LineHeight = bpx3 * 1.2f, Ascent = bpx3 * 0.95f, SpaceAdvance = bpx3 * 0.3f };
            var small3 = new GlyphAtlas { LineHeight = spx3 * 1.2f, Ascent = spx3 * 0.95f, SpaceAdvance = spx3 * 0.3f };
            for (int cp = 0x20; cp < 0x180; cp++) { body3.SetTestGlyph(cp, cp == ' ' ? bpx3 * 0.3f : bpx3 * 0.55f); small3.SetTestGlyph(cp, cp == ' ' ? spx3 * 0.3f : spx3 * 0.5f); }
            foreach (int cp in new[] { 0x2014, 0x21BB, 0x25B8, 0x25BE }) { body3.SetTestGlyph(cp, bpx3 * 0.55f); small3.SetTestGlyph(cp, spx3 * 0.5f); }
            p.OpenAt(1920f, 1080f, bpx3, body3, small3); p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.AdvOpen = false; p.LayoutRows();
            check.Expect(p.W <= 1920f && p.H <= 1080f && p.X >= 0f && p.Y >= 0f, $"1080p@3x stays inside viewport ({p.W}x{p.H} at {p.X},{p.Y})");
            bool labelsRoomy = true;
            foreach (Row r in p.Rows)
            {
                if (r.Kind != RowKind.Knob) continue;
                float lw = p.LabelW(r);
                if (lw < 4f * p.Em) labelsRoomy = false;
                foreach (string l in r.Label) check.Expect(UiText.Measure(body3, l) <= lw + 0.5f, $"1080p@3x: label '{l}' fits left of its control");
                foreach (string l in r.Help) check.Expect(UiText.Measure(small3, l) <= lw + r.ExtraW + 0.5f, "1080p@3x: help fits left of control");
            }
            check.Expect(labelsRoomy, "1080p@3x keeps >= 4 em label column on every knob row");
            // Restore 1080p@30px state for the remaining assertions below.
            p.OpenAt(1920f, 1080f, FacePx, body, small); p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.AdvOpen = true; p.LayoutRows();
            // Escape closes; the face is the panel's own (a different Em re-lays out, nothing reads Metrics.Scale).
            check.Expect(!p.Key(0x1B) && !p.Open, "Escape closes the panel");
            p.OpenAt(1920f, 1080f, 30f, body, small); p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.LayoutRows();
            check.Expect(MathF.Abs(p.W - 1344f) < 0.5f && R(g.Master!).H >= 3.3f * 30f, "the window size is the viewport's; the rows scale with the panel face only");

            // Draw allocates nothing, with every semantic on: strip, status, master off, dots, amber badge, Advanced open with
            // the tooltip visible, the confirm armed, the copied flash, the channels expanded, the open list.
            pg.Master.Set(false); dens.Set(1f); size.Set(1024);
            p.AdvOpen = true; p._expanded = col; p.LayoutRows();
            lr = R(link); Show(lr); Press(p.List.X + p.Pad + 5f, p.List.ToScreen(lr.Top) + 5f);
            PressBox(R(wipe));
            ar = R(adv); Show(ar); p.MouseMove(p.MarkX(ar) + 2f, p.List.ToScreen(ar.Top) + 0.6f * p.Em);
            now += (long)((Tooltip.DelaySec + 0.05f) * Stopwatch.Frequency);
            check.Expect(p.Tip.Visible && p.ConfirmArmed(R(wipe)) && p.CopiedShown(lr) && p.MasterOff && Count(RowKind.Channel) == 4 && Find(RowKind.Strip) != null, "everything is on for the draw");
            var vb = new VertexBatch(body.SolidU, body.SolidV);
            p.Emit(vb);
            check.Expect(vb.VertexCount > 100, "the draw emitted the panel");
            AllocMark before2 = AllocMark.Start();
            for (int i = 0; i < 100; i++) { vb.Clear(); p.Emit(vb); }
            long delta = before2.Delta();
            check.Expect(delta == 0, $"100 draws allocate nothing ({delta} bytes)");
            g.Master.Set(false);
            before2 = AllocMark.Start();
            for (int i = 0; i < 100; i++) { vb.Clear(); p.Emit(vb); }
            delta = before2.Delta();
            check.Expect(delta == 0, $"100 greyed draws allocate nothing ({delta} bytes)");
            dens.Set(3f); p.List.Reset();
            vb.Clear(); p.Emit(vb);
            check.Expect(R(dens).Value == "3", "a value moved outside the panel re-formats its text on the next draw");
            g.Master.Set(true); pg.Master.Set(true);

            // See-through: holding a slider fades everything but the title bar and the dragged row (on its own
            // backdrop) over the motion-scaled ramp, allocating nothing; the release brings the whole panel back.
            p.Tip.Cut();
            Row seeRow = R(dens); Show(seeRow);
            for (int i = 0; i < 20; i++) { now += Stopwatch.Frequency / 20; vb.Clear(); p.Emit(vb); }
            p.TrackRect(seeRow, p.RowTop(seeRow), out float stx0, out float stx1, out float sty);
            p.MouseDown((stx0 + stx1) / 2f, sty);
            for (int i = 0; i < 20; i++) { now += Stopwatch.Frequency / 20; vb.Clear(); p.Emit(vb); }
            float rowTop = p.RowTop(seeRow), band0 = rowTop - p.Em, band1 = rowTop + seeRow.H + p.Em, head1 = p.Y + p.HeaderH + 1f;
            ReadOnlySpan<float> sv = vb.AsSpan();
            int lit = 0, stray = 0;
            for (int i = 0; i + 7 < sv.Length; i += VertexBatch.Floats)
            {
                if (sv[i + 7] <= 0.001f) continue;
                lit++;
                float vy = sv[i + 1];
                if (vy > head1 && (vy < band0 || vy > band1)) stray++;
            }
            check.Expect(p.SliderDragging && p.SeeThroughAmount == 1f && lit > 0 && stray == 0,
                         $"a held slider leaves only the title bar and its row lit (t={p.SeeThroughAmount} lit={lit} stray={stray})");
            AllocMark seeAlloc = AllocMark.Start();
            for (int i = 0; i < 100; i++) { vb.Clear(); p.Emit(vb); }
            long seeDelta = seeAlloc.Delta();
            check.Expect(seeDelta == 0, $"100 see-through draws allocate nothing ({seeDelta} bytes)");
            p.MouseUp();
            for (int i = 0; i < 20; i++) { now += Stopwatch.Frequency / 20; vb.Clear(); p.Emit(vb); }
            check.Expect(!p.SliderDragging && p.SeeThroughAmount == 0f, $"the release brings the whole panel back (t={p.SeeThroughAmount})");
            p.SeeThroughDrag = false;
            p.MouseDown((stx0 + stx1) / 2f, sty);
            for (int i = 0; i < 20; i++) { now += Stopwatch.Frequency / 20; vb.Clear(); p.Emit(vb); }
            check.Expect(p.SliderDragging && p.SeeThroughAmount == 0f, "with see-through off a held slider keeps the whole panel");
            p.MouseUp();
            p.SeeThroughDrag = true;
            dens.Set(3f);

            // Placement: a saved place reopens there, clamped on screen; a reset place reopens centred.
            var placeGroup = new KnobGroup("cx-panelplace", "Controls", "Place check", "Enable", "The master.", true,
                                           Effect.Live, null, null, "", register: false);
            var place = new WindowPlacement(placeGroup, prefix: "settings");
            p.Placement = place;
            place.SavePosition(40f, 60f);
            p.Close(); p.OpenAt(1920f, 1080f, 30f, body, small);
            bool atSaved = p.X == 40f && p.Y == 60f;
            place.SavePosition(5000f, 5000f);
            p.Close(); p.OpenAt(1920f, 1080f, 30f, body, small);
            bool clamped = p.X >= 0f && p.Y >= 0f && p.X + p.W <= 1920f && p.Y + p.H <= 1080f;
            // Given the 1344 x 810 panel dropped at (560, 250) in 1920 x 1080, when the window grows to 2560 x 1440, then
            // it keeps its distance to the bottom right: the slack is 576 x 270, so 560 and 250 sit in the last thirds and
            // the offsets are 560 - 576 = -16 and 250 - 270 = -20 from that corner.
            p.Close(); p.OpenAt(1920f, 1080f, 30f, body, small);
            place.SavePosition(560f, 250f, p.W, p.H, 1920, 1080);
            bool br = place.AnchorPoint.V == "br" && place.OffX.V == -16f && place.OffY.V == -20f;
            p.Rebase(2560f, 1440f, 30f, body, small);
            bool tracked = p.X == 2560f - p.W - 16f && p.Y == 1440f - p.H - 20f;
            p.Rebase(1920f, 1080f, 30f, body, small);
            bool back = p.X == 560f && p.Y == 250f;
            check.Expect(br && tracked && back,
                         $"a dropped panel anchors to the bottom right and keeps its distance across a resize: br={br} tracked={tracked} back={back} ({place.AnchorPoint.V} {place.OffX.V},{place.OffY.V}; {p.X},{p.Y} {p.W}x{p.H})");
            place.Reset();
            p.Close(); p.OpenAt(1920f, 1080f, 30f, body, small);
            // 1344 x 810 in 1920 x 1080: (1920 - 1344) / 2 = 288, (1080 - 810) / 2 = 135.
            bool centred = p.X == 288f && p.Y == 135f;
            check.Expect(atSaved && clamped && centred, $"the panel reopens where it was dragged, on screen, and centred after a reset: saved={atSaved} clamped={clamped} centred={centred} ({p.X},{p.Y} {p.W}x{p.H})");
            p.Placement = null;
            p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.LayoutRows();
            // Collapse: at Em 30 on 1344 px the box is 1212..1263 px in (the right pad 36 less 6, the × 51, then its own 51).
            Press(p.X + 1237f, p.Y + 40f);
            check.Expect(p.Collapsed && p.ShownH == 81f && !p.Contains(p.X + 600f, p.Y + 400f) && p.Contains(p.X + 600f, p.Y + 40f),
                         $"the box left of the × folds the panel to its 81 px title bar ({p.ShownH})");
            vb.Clear(); p.Emit(vb);
            int folded = vb.VertexCount;
            check.Expect(folded > 0 && folded < 200 && !p.MouseWheel(1), $"collapsed: only the title bar draws ({folded} vertices), the wheel passes");
            Press(p.X + 1237f, p.Y + 40f);
            check.Expect(!p.Collapsed && p.Contains(p.X + 600f, p.Y + 400f), "a second press unfolds it");
            p.Close();

            // List: an item row per entry and a trailing add box; the add box appends (Enter keeps adding), an item box
            // edits in place, the × or an emptied entry removes, the cfg / chat form is one | line, a press aimed at a row
            // that a commit just moved is not applied, an off master greys the items, and the draw allocates nothing.
            var lg = new KnobGroup("cx-panellist", "Controls", "List check", "Enable the list", "The list master.", true,
                                   Effect.Live, null, null, "", register: false);
            var lst = lg.List("items", "Shortcuts", new[] { ";a alpha" }, hint: "Add one", help: "One entry each.");
            p.OpenAt(1280f, 720f, FacePx, body, small); p._subs = new[] { new SubMenu(lg) }; p.Sub = 0; p.LayoutRows();
            Row I(int i) { foreach (Row r in p.Rows) if (r.Kind == RowKind.Item && r.Item == i) return r; throw new InvalidOperationException($"no item row {i}"); }
            void ItemBox(Row r, out float cx, out float cy) { Show(r); p.ItemRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1); cx = (x0 + x1) * 0.5f; cy = (y0 + y1) * 0.5f; }
            void PressItem(Row r) { ItemBox(r, out float cx, out float cy); Press(cx, cy); }
            check.Expect(Count(RowKind.Item) == 2 && I(0).Value == ";a alpha" && !I(0).Adds && I(1).Adds && I(1).Text == "Add one" && R(lst).CtlW == 0f,
                         "a list lays out its entry, then an add box carrying the hint; the label row has no control of its own");
            PressItem(I(1)); p.EditInsert(";b bravo"); p.Key(0x0D);
            check.Expect(lst.V.Count == 2 && lst.V[1] == ";b bravo" && p.Editing && p.EditingRow(I(2)), "Enter in the add box appends and opens the next add box");
            p.EditInsert("  "); p.Key(0x0D);
            check.Expect(lst.V.Count == 2 && !p.Editing, "Enter on a blank add box appends nothing and stops");
            PressItem(I(0));
            check.Expect(p.EditText == ";a alpha", "an item box seeds the edit with its entry");
            p.EditBackspace(); p.EditInsert("Z"); p.Key(0x0D);
            check.Expect(lst.V.Count == 2 && lst.V[0] == ";a alphZ", "a commit replaces the entry in place");
            Row r1 = I(1); Show(r1); p.RemoveRect(r1, p.List.ToScreen(r1.Top), out float lx0, out float lx1, out float ly0, out float ly1);
            Press((lx0 + lx1) * 0.5f, (ly0 + ly1) * 0.5f);
            check.Expect(lst.V.Count == 1 && lst.V[0] == ";a alphZ" && Count(RowKind.Item) == 2, "the × removes its entry and the rows follow");
            PressItem(I(0)); for (int i = 0; i < 8; i++) p.EditBackspace(); p.Key(0x0D);
            check.Expect(lst.V.Count == 0 && Count(RowKind.Item) == 1 && I(0).Adds && !lst.IsDefault, "an emptied entry is removed; the add box stays");
            PressItem(I(0)); p.EditInsert(new string('x', ItemMax + 10));
            check.Expect(p.EditText.Length == ItemMax, "an item takes ItemMax characters");
            p.CancelEdit();
            check.Expect(lst.Parse("p|q\\|r") && lst.V.Count == 2 && lst.V[1] == "q|r" && lst.Format() == "p|q\\|r", $"the cfg / chat form is one | line with escapes ({lst.Format()})");
            p.LayoutRows();
            check.Expect(Count(RowKind.Item) == 3, "a set from outside the panel shows on the next layout");
            ItemBox(I(0), out float i0x, out float i0y);
            ItemBox(I(2), out float ax, out float ay);
            Press(ax, ay); p.EditInsert("s");
            Press(i0x, i0y);
            check.Expect(lst.V.Count == 3 && lst.V[2] == "s" && !p.Editing, "a press while the add box appends commits it and does not open the row aimed at");
            lg.Master!.Set(false);
            check.Expect(p.Greyed(I(0)) && p.Greyed(I(3)), "an off master greys the items and the add box");
            Row r0 = I(0); Show(r0); p.RemoveRect(r0, p.List.ToScreen(r0.Top), out lx0, out lx1, out ly0, out ly1);
            Press((lx0 + lx1) * 0.5f, (ly0 + ly1) * 0.5f);
            check.Expect(lst.V.Count == 3, "a greyed × removes nothing");
            lg.Master.Set(true);
            PressItem(I(0)); p.EditInsert(" and a long enough tail to scroll the box while it is typed in");
            p.MouseMove(ax, ay);
            var lvb = new VertexBatch(body.SolidU, body.SolidV);
            p.Emit(lvb);
            AllocMark lb = AllocMark.Start();
            for (int i = 0; i < 100; i++) { lvb.Clear(); p.Emit(lvb); }
            long ld = lb.Delta();
            check.Expect(ld == 0, $"100 draws of a list with an item being typed allocate nothing ({ld} bytes)");
            p.CancelEdit(); p.Close();

            // Long key rows (>64 chars), caret/selection editing, click-to-place-caret, clipboard, and function keys
            // in BindsKey text rows (quickbar keys editing).
            Func<string?> realPaste = PasteText;
            string? clip = null;
            PasteText = () => clip;
            try
            {
                var kg = new KnobGroup("cx-panelkeys", "Controls", "Keys check", "Enable keys", "Keys master.", true,
                                       Effect.Live, null, null, "", register: false);
                string plainDefault = "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12";
                string shiftDefault = "Shift+F1 Shift+F2 Shift+F3 Shift+F4 Shift+F5 Shift+F6 Shift+F7 Shift+F8 Shift+F9 Shift+F10 Shift+F11 Shift+F12";
                var plainKeys = kg.Text("keys", "Plain keys", plainDefault, keys: (row, code) => false, help: "Plain key row.");
                var shiftKeys = kg.Text("shiftkeys", "Shift set keys", shiftDefault, keys: (row, code) => false, help: "Shift key row.");
                var normalText = kg.Text("note", "Note", "hello world", help: "Plain text row.");
                p.OpenAt(1280f, 720f, FacePx, body, small); p._subs = new[] { new SubMenu(kg) }; p.Sub = 0; p.LayoutRows();

                // 1. Long key row (>64 chars) is not truncated and accepts edits up to EditMax (240).
                Row skr = R(shiftKeys); PressBox(skr);
                check.Expect(p.Editing && p.EditText == shiftDefault && p.EditText.Length == 110 && p.EditCaret == 110,
                             $"Shift key row seeds full 110 chars with caret at end ({p.EditText.Length}, caret {p.EditCaret})");
                p.Key(KeyHome);
                check.Expect(p.EditCaret == 0 && p.EditAnchor == 0, "Home moves caret to 0");
                p.Key(KeyRight, CX.Engine.SdlKeymod.Ctrl | CX.Engine.SdlKeymod.Shift);
                check.Expect(p.EditAnchor == 0 && p.EditCaret == 8, $"Ctrl+Shift+Right selects Shift+F1 (0..{p.EditCaret})");
                p.EditInsert("Alt+Q");
                p.Key(KeyReturn);
                check.Expect(!p.Editing && shiftKeys.V.StartsWith("Alt+Q Shift+F2") && shiftKeys.V.EndsWith("Shift+F12") && shiftKeys.V.Length == 107,
                             $"editing a 110-char key row at the start keeps the rest intact ({shiftKeys.V.Length} chars)");

                // 2. Exact Discord report scenario: change F1 to ',' in Plain keys without replacing the whole row.
                Row pkr = R(plainKeys); PressBox(pkr);
                p.Key(KeyHome);
                p.Key(KeyDelete); p.Key(KeyDelete);
                p.EditInsert(",");
                p.Key(KeyReturn);
                check.Expect(plainKeys.V == ", F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12",
                             $"Home + Delete + insert replaces F1 with ',' in place ({plainKeys.V})");

                // 3. Function keys in BindsKey row insert key/chord tokens at caret (or replace selection); normal text ignores them.
                PressBox(pkr);
                p.Key(KeyHome);
                p.Key(KeyRight, CX.Engine.SdlKeymod.Shift); // selects ','
                p.Key(KeyF1);
                check.Expect(p.EditText == "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12", $"pressing F1 replaces selection with F1 ({p.EditText})");
                p.Key(KeyRight); // past space, before F2
                p.Key(KeyRight, CX.Engine.SdlKeymod.Ctrl | CX.Engine.SdlKeymod.Shift); // selects F2
                p.Key(KeyF1 + 4, CX.Engine.SdlKeymod.Shift); // Shift+F5
                check.Expect(p.EditText == "F1 Shift+F5 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12", $"Shift+F5 inserts chord token ({p.EditText})");
                p.Key(KeyEnd);
                p.Key(KeyLeft, CX.Engine.SdlKeymod.Ctrl | CX.Engine.SdlKeymod.Shift); // selects F12
                p.Key(KeyF12, CX.Engine.SdlKeymod.Ctrl | CX.Engine.SdlKeymod.Shift | CX.Engine.SdlKeymod.LAlt);
                check.Expect(p.EditText.EndsWith("Ctrl+Shift+Alt+F12"), $"Ctrl+Shift+Alt+F12 inserts full chord ({p.EditText})");
                p.CancelEdit();

                Row ntr = R(normalText); PressBox(ntr);
                p.Key(KeyF1); p.Key(KeyF12, CX.Engine.SdlKeymod.Shift);
                check.Expect(p.EditText == "hello world", "function keys do not insert into normal non-key text fields");

                // 4. Click-to-place-caret inside an active edit box, plus Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V.
                Show(ntr); p.BoxRect(ntr, p.List.ToScreen(ntr.Top), out float nbx0, out float nbx1, out float nby0, out float nby1);
                float ntx0 = nbx0 + 0.4f * p.Em;
                // Each glyph in body is 11px (space 6px); clicking at 22px lands at index 2 (after "he").
                Press(ntx0 + 22f, (nby0 + nby1) * 0.5f);
                check.Expect(p.Editing && p.EditingRow(ntr) && p.EditCaret == 2 && p.EditAnchor == 2,
                             $"clicking inside active edit box places caret instead of committing (caret {p.EditCaret})");
                p.EditInsert("!");
                check.Expect(p.EditText == "he!llo world" && p.EditCaret == 3, $"insert after click inserts at caret ({p.EditText})");
                p.Key('a', CX.Engine.SdlKeymod.Ctrl);
                check.Expect(p.EditAnchor == 0 && p.EditCaret == p.EditText.Length, "Ctrl+A selects all");
                copied = "";
                p.Key('c', CX.Engine.SdlKeymod.Ctrl);
                check.Expect(copied == "he!llo world", $"Ctrl+C copies selection ({copied})");
                p.Key('x', CX.Engine.SdlKeymod.Ctrl);
                check.Expect(p.EditText == "" && p.EditCaret == 0 && copied == "he!llo world", "Ctrl+X cuts selection");
                clip = "pasted";
                p.Key('v', CX.Engine.SdlKeymod.Ctrl);
                check.Expect(p.EditText == "pasted" && p.EditCaret == 6, $"Ctrl+V pastes clipboard ({p.EditText})");
                p.Key(KeyReturn);
                check.Expect(!p.Editing && normalText.V == "pasted", "Enter commits pasted value");

                // 5. Zero-alloc draw with caret in the middle and active selection on a scrolled long key row.
                PressBox(skr);
                p.Key(KeyHome);
                p.Key(KeyRight, CX.Engine.SdlKeymod.Ctrl);
                p.Key(KeyRight, CX.Engine.SdlKeymod.Ctrl | CX.Engine.SdlKeymod.Shift);
                var kvb = new VertexBatch(body.SolidU, body.SolidV);
                p.Emit(kvb);
                AllocMark kb0 = AllocMark.Start();
                for (int i = 0; i < 100; i++) { kvb.Clear(); p.Emit(kvb); }
                long kd = kb0.Delta();
                check.Expect(kd == 0, $"100 draws of an active text edit with selection allocate nothing ({kd} bytes)");
                p.CancelEdit(); p.Close();
            }
            finally { PasteText = realPaste; }

            // Per-row off-default dot: clicking resets that knob to its default (or current quality preset rung);
            // hovering shows the reset tooltip and draws zero-alloc; greyed / enforced rows ignore dot presses.
            {
                void HoverDot(Row r) { Show(r); p.DotRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1); p.MouseMove((x0 + x1) * 0.5f, (y0 + y1) * 0.5f); }
                void PressDot(Row r) { Show(r); p.DotRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1); Press((x0 + x1) * 0.5f, (y0 + y1) * 0.5f); }

                p.OpenAt(1280f, 720f, FacePx, body, small);
                p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.AdvOpen = false; p.LayoutRows();
                dens.Set(3.5f); shadow.Set(4); g.Master!.Set(true);
                Row drDot = R(dens), shDot = R(shadow);
                drDot.Refresh(); shDot.Refresh();

                // Hover shows reset tooltip and zero-alloc draw renders the hover affordance.
                HoverDot(drDot);
                check.Expect(p.Tip.Hovering && p.Tip.Text == "Reset to default (2)", $"hovering slider dot shows reset tooltip ({p.Tip.Text})");
                var dvb = new VertexBatch(body.SolidU, body.SolidV);
                p.Emit(dvb);
                AllocMark db0 = AllocMark.Start();
                for (int i = 0; i < 100; i++) { dvb.Clear(); p.Emit(dvb); }
                long dd = db0.Delta();
                check.Expect(dd == 0, $"100 draws with hovered reset dot allocate nothing ({dd} bytes)");

                // Clicking slider dot resets only that row; dropdown remains off-default.
                PressDot(drDot);
                check.Expect(dens.V == 2f && dens.IsDefault && !drDot.OffDefault && shadow.V == 4 && !p.Tip.Hovering,
                             $"clicking slider dot resets only slider ({dens.V}, shadow={shadow.V})");

                // Dropdown dot shows choice label in tooltip and resets dropdown.
                HoverDot(shDot);
                check.Expect(p.Tip.Text == "Reset to default (1)", $"dropdown dot tooltip names choice label ({p.Tip.Text})");
                PressDot(shDot);
                check.Expect(shadow.V == 1 && shadow.IsDefault && !shDot.OffDefault, $"clicking dropdown dot resets dropdown ({shadow.V})");

                // Master toggle off-default: clicking dot resets master on (and un-greys value rows).
                dens.Set(3.5f);
                g.Master.Set(false);
                check.Expect(p.Greyed(drDot), "value row greyed while master off");
                // Greyed row's dot is inert on both hover and click.
                HoverDot(drDot);
                check.Expect(!p.Tip.Hovering, "hovering a greyed row's dot shows no reset tooltip");
                PressDot(drDot);
                check.Expect(dens.V == 3.5f, "clicking a greyed row's dot changes nothing");
                // Master's own dot stays live and resets the master on.
                Row mrDot = R(g.Master); mrDot.Refresh();
                HoverDot(mrDot);
                check.Expect(p.Tip.Text == "Reset to default (on)", $"toggle dot tooltip uses on/off ({p.Tip.Text})");
                PressDot(mrDot);
                check.Expect(g.Master.V && !p.Greyed(drDot), "clicking master dot resets master to default on");

                // Enforced knob's dot is inert.
                dens.Set(2f);
                dens.Enforce("3.5");
                drDot.Refresh();
                PressDot(drDot);
                check.Expect(dens.Enforced && dens.V == 3.5f, "clicking an enforced row's dot changes nothing");
                dens.Release();
                dens.Reset();

                // List row dot resets list items and re-lays out Item rows.
                lst.Set(new TextList(new[] { ";x one", ";y two" }));
                p._subs = new[] { new SubMenu(lg) }; p.Sub = 0; p.LayoutRows();
                check.Expect(Count(RowKind.Item) == 3 && !lst.IsDefault, "modified list has 2 items + add box");
                PressDot(R(lst));
                check.Expect(lst.IsDefault && lst.V.Count == 1 && Count(RowKind.Item) == 2,
                             $"clicking list dot resets items and re-lays out ({lst.V.Count} items, {Count(RowKind.Item)} rows)");

                // ShowIf driver dot resets driver and re-lays out dependent row away.
                pick.Set("b");
                p._subs = new[] { new SubMenu(cg) }; p.Sub = 0; p.LayoutRows();
                check.Expect(Has(dep), "ShowIf row present while driver is b");
                PressDot(R(pick));
                check.Expect(pick.V == "a" && !Has(dep), "clicking ShowIf driver dot resets driver and hides dependent row");

                // Quality preset ladder: clicking a laddered knob's dot resets it to its current preset rung,
                // and clicking a driver's dot cascades to its members.
                var qg = new KnobGroup("cx-panelqual", "Graphics", "QualityCheck", null, null, true, Effect.Live, null, null, "", register: false);
                var qPreset = qg.Dropdown("preset", "Quality preset", new[] { "classic", "low", "medium", "high" }, "high",
                                          new[] { "Classic", "Low", "Medium", "High" }, help: "Overall preset.");
                var qArea = qg.Dropdown("area", "Area quality", new[] { "low", "medium", "high" }, "high",
                                        new[] { "Low", "Medium", "High" }, help: "Area preset.")
                              .Ladder(qPreset, "low", "low", "medium", "high");
                var qDens = qg.Slider("density", "Blade density", 0f, 5f, 0.5f, 3f, "x", help: "Laddered slider.")
                              .Ladder(qArea, 1f, 2f, 3f);
                var qFlag = qg.Toggle("flag", "Extra effect", true, help: "Laddered toggle.")
                              .Ladder(qPreset, false, true, true, true);
                p._subs = new[] { new SubMenu(qg) }; p.Sub = 0; p.LayoutRows();

                qPreset.Set("medium");
                qDens.Set(4.5f);
                p.LayoutRows();
                HoverDot(R(qDens));
                check.Expect(p.Tip.Text == "Reset to Medium preset (2 x)", $"laddered slider dot tooltip names preset & rung ({p.Tip.Text})");
                PressDot(R(qDens));
                check.Expect(qDens.V == 2f && qDens.IsDefault && qPreset.V == "medium",
                             $"clicking laddered slider dot resets to current Medium rung, not High ({qDens.V})");

                // Classic preset maps area to Low: tooltip names both Classic and Low; flag defaults off under Classic.
                qPreset.Set("classic");
                qArea.Set("high");
                qFlag.Set(true);
                p.LayoutRows();
                HoverDot(R(qArea));
                check.Expect(p.Tip.Text == "Reset to Classic preset (Low)", $"Classic area dot tooltip names Classic & Low ({p.Tip.Text})");
                HoverDot(R(qFlag));
                check.Expect(p.Tip.Text == "Reset to Classic preset (off)", $"Classic toggle dot tooltip names Classic & off ({p.Tip.Text})");
                PressDot(R(qFlag));
                check.Expect(!qFlag.V && qFlag.IsDefault, "clicking laddered toggle dot resets to Classic rung (off)");

                // The same driver as a choice about the whole setup: a page reset keeps it and puts back what follows it.
                qPreset.WholeSetup = true;
                qFlag.Set(true);
                check.Expect(ResetTip(qFlag) == "Reset to default (off)", $"what follows a setup choice resets to its default ({ResetTip(qFlag)})");
                check.Expect(p.ActiveSubDirty(), "a changed follower: the page has something to reset");
                p.ResetActiveSubmenu();
                check.Expect(qPreset.V == "classic" && !qFlag.V && !p.ActiveSubDirty(), $"a page reset leaves the setup choice alone ({qPreset.V}, {qFlag.V})");
                qPreset.WholeSetup = false;
                PressDot(R(qArea));
                check.Expect(qArea.V == "low" && qArea.IsDefault && qDens.V == 1f,
                             $"clicking area driver dot resets area to Classic rung and cascades ({qArea.V}, dens={qDens.V})");

                // Area under Medium matching preset label omits redundant "(Medium)".
                qPreset.Set("medium");
                qArea.Set("high");
                p.LayoutRows();
                HoverDot(R(qArea));
                check.Expect(p.Tip.Text == "Reset to Medium preset", $"area dot tooltip avoids duplicate label ({p.Tip.Text})");

                // Clicking top-level preset dot resets preset to High and cascades to all members.
                HoverDot(R(qPreset));
                check.Expect(p.Tip.Text == "Reset to default (High)", $"top preset dot tooltip names High ({p.Tip.Text})");
                PressDot(R(qPreset));
                check.Expect(qPreset.V == "high" && qArea.V == "high" && qDens.V == 3f && qFlag.V,
                             $"clicking top preset dot resets to High and cascades ({qPreset.V}/{qArea.V}/{qDens.V}/{qFlag.V})");
                p.Close();
            }

            // Cross-category live search, Alloy dock/gating, slice-scoped reset, and mild zero-alloc animations.
            {
                Func<Knob<bool>?> realAlloySrc = AlloyKnobSource;
                Func<(bool Active, bool Incapable, string Reason)>? realAlloyRt = AlloyRuntime;
                try
                {
                    var ag = new KnobGroup("cx-alloycheck", "Graphics", "Renderer", "Enable Alloy renderer", "Toggle Alloy.", true,
                                           Effect.Restart, null, null, "", register: false, alloyOnly: true);
                    Knob<bool> fakeAlloy = ag.Master!;
                    fakeAlloy.AlloyDep = AlloyRequirement.None;
                    var alloyKnob = ag.Toggle("bloomcheck", "Bloom glow", true, help: "Alloy-only bloom.").NeedsAlloy();
                    var sg = new KnobGroup("cx-stockcheck", "Interface", "Renderer", null, null, true,
                                           Effect.Live, null, null, "", register: false);
                    var partialKnob = sg.Toggle("reverbcheck", "Room reverb", true, help: "Uses Alloy geometry.").PartialAlloy();
                    var stockKnob = sg.Toggle("stockcheck", "Stock option", true, help: "Works everywhere.");
                    var crossAlloyKnob = sg.Toggle("crossalloy", "Behind walls", true, help: "Cross-cutting Alloy knob.").NeedsAlloy();

                    bool rtActive = true, rtIncapable = false;
                    string rtReason = "";
                    AlloyKnobSource = () => fakeAlloy;
                    AlloyRuntime = () => (rtActive, rtIncapable, rtReason);

                    p.Category = Array.IndexOf(KnobCategories, "Interface");
                    p.OpenAt(1280f, 720f, FacePx, body, small);
                    p._subs = new[] { new SubMenu(ag, sg) }; p.Sub = 0; p.LayoutRows();
                    check.Expect(p.HasAlloyDock && p.HasAlloyDivider, "registry mode shows the docked Alloy card and ALLOY ONLY divider");
                    check.Expect(!p.Greyed(R(alloyKnob)) && !p.Greyed(R(crossAlloyKnob)) && !p.Greyed(R(partialKnob)) && !p.Greyed(R(stockKnob)), "with Alloy active, all rows are live");
                    check.Expect(R(crossAlloyKnob).AlloyBadge == AlloyRequirement.Required && R(partialKnob).AlloyBadge == AlloyRequirement.Partial && R(stockKnob).AlloyBadge == AlloyRequirement.None,
                                 "cross-cutting Alloy knobs carry their Alloy / Alloy 3D badges");

                    // Click the docked Alloy card -> toggles fakeAlloy off -> Alloy-required rows grey while stock & partial stay live.
                    p.AlloyDockRect(out float ax0, out float ax1, out float ay0, out float ay1);
                    Press((ax0 + ax1) * 0.5f, (ay0 + ay1) * 0.5f);
                    check.Expect(!fakeAlloy.V && p.AlloyDisabledForRows, "clicking the sidebar Alloy dock flips alloy.enabled off");
                    p._subs = new[] { new SubMenu(ag, sg) }; p.Sub = 0; p.LayoutRows();
                    Row? alloyStrip = Find(RowKind.Strip);
                    check.Expect(alloyStrip != null && alloyStrip.K == fakeAlloy && p.Greyed(R(alloyKnob)) && p.Greyed(R(crossAlloyKnob))
                                 && !p.Greyed(R(stockKnob)) && !p.Greyed(R(partialKnob)) && !p.Greyed(R(fakeAlloy)),
                                 "with Alloy off, Alloy-required rows grey and a clickable strip appears; stock, partial and the Alloy master stay live");

                    // Clicking the Alloy strip turns Alloy back on.
                    Show(alloyStrip!);
                    Press(p.List.X + p.Pad + 2f * p.Em, p.List.ToScreen(alloyStrip!.Top) + alloyStrip.H - 0.5f * p.Em);
                    check.Expect(fakeAlloy.V && !p.AlloyDisabledForRows, "clicking the Alloy strip re-enables alloy.enabled");

                    // Hardware incapable dims Alloy-required rows even when V is true.
                    rtActive = false; rtIncapable = true; rtReason = "no Vulkan driver";
                    p._subs = new[] { new SubMenu(ag, sg) }; p.Sub = 0; p.LayoutRows();
                    check.Expect(p.AlloyDisabledForRows && p.Greyed(R(alloyKnob)) && p.Greyed(R(crossAlloyKnob)) && !p.Greyed(R(stockKnob)) && Find(RowKind.Strip) is { K: null },
                                 "incapable hardware dims Alloy rows with a non-clickable refusal strip");
                    rtActive = true; rtIncapable = false; rtReason = "";

                    // Slice-scoped reset: splitting one group into two slices resets only the active slice's knobs.
                    var splitG = new KnobGroup("cx-split", "Interface", "SliceA", null, null, true, Effect.Live, null, null, "", register: false);
                    var kA = splitG.Toggle("a", "Knob A", true, help: "In slice A.");
                    var kB = splitG.Toggle("b", "Knob B", true, help: "In slice B.").InPanel("Interface", "SliceB", 205, "Slice B");
                    kA.Set(false); kB.Set(false);
                    var subA = new SubMenu("SliceA", new[] { new SubSlice(splitG, new Knob[] { kA }, "SliceA", 200, true) });
                    var subB = new SubMenu("SliceB", new[] { new SubSlice(splitG, new Knob[] { kB }, "SliceB", 205, false) });
                    p._subs = new[] { subA, subB }; p.SelectSub(0); p.LayoutRows();
                    p.ResetRect(out float srx0, out float srx1, out float sry0, out float sry1);
                    Press((srx0 + srx1) * 0.5f, (sry0 + sry1) * 0.5f);
                    Press((srx0 + srx1) * 0.5f, (sry0 + sry1) * 0.5f);
                    check.Expect(kA.IsDefault && !kB.IsDefault, "Reset section resets only the active slice's knobs, leaving sibling slices intact");

                    // A row placed in another submenu than its group's master: off, the master greys it under a strip that
                    // says where the master is (quickbar.compass under Map).
                    var awayG = new KnobGroup("cx-away", "Interface", "Home", "Enable home", "Home's master.", true, Effect.Live, null, null, "", register: false);
                    var kAway = awayG.Toggle("far", "Far row", true, help: "Placed elsewhere.").InPanel("Interface", "Elsewhere", 205, "Far");
                    p._subs = new[] { new SubMenu("Elsewhere", new[] { new SubSlice(awayG, new Knob[] { kAway }, "Far", 205, false) }) };
                    p.SelectSub(0); p.LayoutRows();
                    check.Expect(Find(RowKind.Strip) == null && !p.Greyed(R(kAway)), "a placed row under an on master is live, no strip");
                    awayG.Master!.Set(false); p.LayoutRows();
                    check.Expect(Find(RowKind.Strip) is { K: null } awayStrip && awayStrip.Text.Contains("Enable home is off") && p.Greyed(R(kAway)),
                                 "an off master greys its row placed elsewhere under a strip naming it, not pressable");

                    // Fixed widths: sliders with and without units align on identical TrackRect/ValueRect X coordinates;
                    // dropdowns, text boxes, sliders, and toggles share the same fixed ControlColW wrap boundary.
                    p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.AdvOpen = false; p.LayoutRows();
                    Row rNoUnit = R(dens), rUnit = R(far), rDrop = R(shadow), rTxt = R(tex), rTog = R(g.Master!);
                    p.TrackRect(rNoUnit, p.RowTop(rNoUnit), out float nt0, out float nt1, out _);
                    p.TrackRect(rUnit, p.RowTop(rUnit), out float ut0, out float ut1, out _);
                    p.ValueRect(rNoUnit, p.RowTop(rNoUnit), out float nv0, out float nv1, out _, out _);
                    p.ValueRect(rUnit, p.RowTop(rUnit), out float uv0, out float uv1, out _, out _);
                    check.Expect(MathF.Abs(nt0 - ut0) < 0.01f && MathF.Abs(nt1 - ut1) < 0.01f
                                 && MathF.Abs(nv0 - uv0) < 0.01f && MathF.Abs(nv1 - uv1) < 0.01f,
                                 "unitless and unit sliders share identical track and value box X alignment");
                    check.Expect(MathF.Abs(rDrop.CtlW - p.ControlColW) < 0.01f && MathF.Abs(rTxt.CtlW - p.ControlColW) < 0.01f
                                 && MathF.Abs(rNoUnit.CtlW - p.ControlColW) < 0.01f,
                                 "sliders, dropdowns, and text boxes use one fixed ControlColW");
                    check.Expect(MathF.Abs(p.LabelW(rDrop) - p.LabelW(rUnit)) < 0.01f && MathF.Abs(p.LabelW(rTxt) - p.LabelW(rUnit)) < 0.01f
                                 && MathF.Abs((p.LabelW(rTog) + 2f * p.MasterPadX) - p.LabelW(rUnit)) < 0.01f,
                                 "dropdowns, text boxes, sliders, and toggles share one fixed text wrap width");

                    // Inline accordion: collapsed by default right in place, opens on click, shows compact & full rows,
                    // expands swatch channels inside the accordion, and draws zero-alloc.
                    var accG = new KnobGroup("cx-acccheck", "Interface", "AccCheck", null, null, true, Effect.Live, null, null, "", register: false);
                    var accTop = accG.Dropdown("pal", "Colour palette", new[] { "slate", "custom" }, "slate", help: "Pick palette.");
                    accG.Accordion("Custom palette");
                    var accAct = accG.Text("name", "Palette file name", "mine", help: "Name to save under.");
                    accG.Accordion("Custom palette", compact: true);
                    accG.Section("Palette colours");
                    var accSw = accG.Swatch("bg", "Window", 0x112233ffu, help: "Window colour.");
                    accG.Accordion(null);
                    accG.Section("Text");
                    var accAfter = accG.Toggle("after", "After accordion", true, help: "Follows the accordion.");
                    p._subs = new[] { new SubMenu(accG) }; p.SelectSub(0); p.LayoutRows();
                    Row? accHdr = Find(RowKind.Accordion);
                    int palIdx = p.Rows.IndexOf(R(accTop)), hdrIdx = accHdr != null ? p.Rows.IndexOf(accHdr) : -1;
                    check.Expect(accHdr != null && hdrIdx == palIdx + 1 && !accHdr.AccordionOpen && !Has(accAct) && !Has(accSw) && Has(accAfter),
                                 "accordion header sits directly below Colour palette and hides its members while closed");
                    Show(accHdr!);
                    Press(p.List.X + p.Pad + 10f, p.List.ToScreen(accHdr!.Top) + accHdr.H * 0.5f);
                    accHdr = Find(RowKind.Accordion);
                    check.Expect(accHdr != null && accHdr.AccordionOpen && Has(accAct) && Has(accSw) && R(accAct).InAccordion && !R(accAct).Adv && R(accSw).InAccordion && R(accSw).Adv,
                                 "clicking accordion expands its tools and compact swatches inline with InAccordion set");
                    var avb2 = new VertexBatch(body.SolidU, body.SolidV);
                    p.Emit(avb2);
                    AllocMark ab0 = AllocMark.Start();
                    for (int i = 0; i < 60; i++) { avb2.Clear(); p.Emit(avb2); }
                    check.Expect(ab0.Delta() == 0, "60 draws with open accordion allocate nothing");

                    // Search: Ctrl+F focuses search, typing highlights matching categories & submenus with counts,
                    // auto-navigates to a matching section, filters the knob list to ONLY found knobs, keeps search
                    // active when switching categories/submenus, and Esc clears search before closing.
                    p.Category = 0; p.Relayout();
                    check.Expect(!p.SearchFocused && !p.SearchActive, "search starts inactive");
                    p.Key('f', CX.Engine.SdlKeymod.Ctrl);
                    check.Expect(p.SearchFocused && p.Editing, "Ctrl+F focuses the header search input");
                    p.EditInsert("commands");
                    check.Expect(p.SearchActive && p.SearchQuery == "commands" && p.SearchMatchCount >= 1
                                 && p.CatMatchCount(0) >= 1 && p.SubMatchCount(0) >= 1
                                 && p.Rows.Exists(r => r.K?.Key == "general.commands")
                                 && !p.Rows.Exists(r => r.Kind == RowKind.Advanced || r.Kind == RowKind.Accordion),
                                 $"typing 'commands' highlights General and filters knob list to matched knobs ({p.SearchMatchCount} matches)");
                    // Searching a term in another category auto-jumps to that category/submenu and finds accordion knobs too.
                    p.SetSearchQuery("palette");
                    int ifaceCat = Array.IndexOf(KnobCategories, "Interface");
                    check.Expect(p.SearchActive && p.Category == ifaceCat && p.CatMatchCount(ifaceCat) >= 5 && p.SubMatchCount(p.Sub) >= 5
                                 && p.Rows.Exists(r => r.K?.Key == "ui.palette") && p.Rows.Exists(r => r.K?.Key == "ui.customfrom")
                                 && !p.Rows.Exists(r => r.K?.Key == "ui.font"),
                                 $"searching 'palette' jumps to Interface » Theme & Fonts, surfaces custom palette knobs, and hides non-matching knobs ({p.SearchMatchCount} matches)");
                    // Clicking another category keeps search active (does not clear query).
                    p.MouseDown(p.Cats.X + 10f, p.CatTop(0) + 5f); p.MouseUp();
                    check.Expect(p.SearchActive && p.Category == 0 && p.SearchQuery == "palette",
                                 "clicking another category keeps search active while switching view");
                    // Zero-alloc draw while searching and animating.
                    var svb = new VertexBatch(body.SolidU, body.SolidV);
                    now += Stopwatch.Frequency / 60;
                    p.Emit(svb);
                    AllocMark sb0 = AllocMark.Start();
                    for (int i = 0; i < 60; i++) { now += Stopwatch.Frequency / 60; svb.Clear(); p.Emit(svb); }
                    long sd = sb0.Delta();
                    check.Expect(sd == 0, $"60 animated search draws allocate nothing ({sd} bytes)");

                    // Escape clears query first and keeps the panel open; second Escape closes.
                    p.Key(KeyEscape);
                    check.Expect(p.Open && !p.SearchActive && !p.SearchFocused, "first Escape clears search and keeps panel open");
                    p.Key('/');
                    check.Expect(p.SearchFocused, "'/' shortcut focuses search when idle");
                    p.EditInsert("zzz_nomatch_xyz");
                    check.Expect(p.SearchActive && p.SearchMatchCount == 0 && p.CatMatchCount(0) == 0, "unmatched query shows 0 results gracefully");
                    p.ClearSearch();
                    check.Expect(!p.SearchActive, "ClearSearch restores normal view");

                    // Mild animation check: toggle thumb and smooth wheel scroll ease smoothly over frames without allocating.
                    p._subs = new[] { new SubMenu(ag, sg) }; p.Sub = 0; p.LayoutRows();
                    Row srow = R(stockKnob);
                    Show(srow); p.List.SnapSmooth();
                    p.Emit(svb);
                    check.Expect(MathF.Abs(srow.AnimT - 1f) < 0.01f, "toggle starts settled at 1 when on");
                    stockKnob.Set(false);
                    now += Stopwatch.Frequency / 60; // 16.7ms
                    svb.Clear(); p.Emit(svb);
                    float midT = srow.AnimT;
                    check.Expect(midT > 0.05f && midT < 0.95f && p.List.Smooth, $"toggle pill eases smoothly mid-transition ({midT:0.00}) and live frames activate smooth scroll");
                    for (int i = 0; i < 30; i++) { now += Stopwatch.Frequency / 60; svb.Clear(); p.Emit(svb); }
                    check.Expect(srow.AnimT == 0f, $"toggle pill settles cleanly at 0 ({srow.AnimT})");

                    p._subs = new[] { new SubMenu(g) }; p.Sub = 0; p.LayoutRows();
                    p.List.Reset();
                    p.MouseMove(p.List.X + 10f, p.List.Y + 10f);
                    p.MouseWheel(-1);
                    float targetOff = p.List.Offset;
                    check.Expect(targetOff > 0f && p.List.DisplayOffset < targetOff, $"smooth wheel updates Offset immediately ({targetOff}) while DisplayOffset glides ({p.List.DisplayOffset})");
                    now += Stopwatch.Frequency / 60;
                    svb.Clear(); p.Emit(svb);
                    float midOff = p.List.DisplayOffset;
                    check.Expect(midOff > 0f && midOff < targetOff, $"one frame later DisplayOffset moved partway toward Offset ({midOff} / {targetOff})");
                    for (int i = 0; i < 40; i++) { now += Stopwatch.Frequency / 60; svb.Clear(); p.Emit(svb); }
                    check.Expect(MathF.Abs(p.List.DisplayOffset - targetOff) < 0.01f, $"smooth scroll settles cleanly on Offset ({p.List.DisplayOffset} == {targetOff})");
                    p.Close();
                }
                finally { AlloyKnobSource = realAlloySrc; AlloyRuntime = realAlloyRt; }
            }
        }
        finally { Clock = realClock; Tooltip.Clock = realTipClock; Tooltip.Timing = realTiming; CopyText = realCopy; }

        // Consumer mode: two columns, a modal panel with a header button, rows from a Source; every
        // edit reaches the consumer through its callbacks and never touches the registry.
        {
            var pressed = new List<Row>();
            var picked = new List<int>();
            float applied = float.NaN; string? committed = null; int layouts = 0;
            var toggle = new Row { Ctl = KnobKind.Toggle, Act = SetAct.ToggleBit, Text = "T", HelpText = "A help line long enough to wrap onto a second line at least once." };
            var slider = new Row { Ctl = KnobKind.Slider, Act = SetAct.SliderHold, Text = "S", Min = 0f, Max = 100f };
            var text = new Row { Ctl = KnobKind.Text, Act = SetAct.TabLabel, Text = "C", Value = "old" };
            var dd = new Row { Ctl = KnobKind.Dropdown, Act = SetAct.CycleAlign, Text = "Align", Choices = new[] { "Left", "Right", "Center" }, Selected = 1 };
            var btn = new Row { Ctl = KnobKind.Button, Act = SetAct.CopyFrom, Text = "Copy" };
            var p = new KnobPanel
            {
                Categories = new[] { "Window settings", "All", "Add new tab..." },
                WFrac = 0.52f, HFrac = 0.66f, CatFrac = 0.30f, SubFrac = 0f, Modal = true,
                HeaderAction = "Copy this window",
            };
            int headerFires = 0;
            p.HeaderActionPressed = () => headerFires++;
            p.Source = () =>
            {
                layouts++;
                p.Publish(p.Category == 0
                    ? new List<Row> { new Row { Kind = RowKind.Section, Text = "LOOK" }, toggle, slider, text, dd, btn }
                    : new List<Row> { text });
            };
            p.RowPressed = r => pressed.Add(r);
            p.CategoryPicked = c => { picked.Add(c); p.Category = c == 2 ? 1 : c; };
            p.ApplyValue = (r, v) => { applied = v; r.Norm = (v < 0f ? 0f : v > 100f ? 100f : v) / 100f; };
            p.CommitLabel = (r, t) => committed = t;
            void Press(float mx, float my) { p.MouseDown(mx, my); p.MouseUp(); }

            p.OpenAt(1280f, 800f, 20f, body, small);
            check.Expect(p.Open && p.Rows.Count == 6 && layouts == 1 && p.SubCol.W == 0f && p.Cats.W + p.List.W == p.W, "OpenAt lays out through the Source into two columns");
            // 0.52 of 1280 and 0.66 of 800, rounded to whole pixels: 666 x 528, written out rather than
            // recomputed through the rounding the layout under test applies.
            check.Expect(p.W == 666f && p.H == 528f, $"the consumer's size fractions size the panel ({p.W}x{p.H})");
            check.Expect(toggle.Help.Length >= 2 && toggle.H > slider.H && slider.H == p.RowPlainH && slider.Value == "0", "help wraps and grows its row; a plain row is compact; the slider's value text is laid out");
            check.Expect(p.MouseUp(), "a modal panel owns the press that opened it");
            Press(p.List.X + 5f, p.RowTop(toggle) + 2f);
            check.Expect(pressed.Count == 1 && pressed[0] == toggle && layouts == 2, "a toggle row press reaches the consumer and relays out");
            Press(p.List.X + 5f, p.RowTop(p.Rows[0]) + 2f);
            check.Expect(pressed.Count == 1, "a section header is inert");

            // Categories go through the consumer, which may redirect; a header button fires, the header around it drags.
            Press(p.Cats.X + 5f, p.NavTop(p.Cats, 2) + 2f);
            check.Expect(picked.Count == 1 && picked[0] == 2 && p.Category == 1 && p.Rows.Count == 1, "a category press is the consumer's pick (Add new tab... -> the new tab)");
            Press(p.Cats.X + 5f, p.NavTop(p.Cats, 0) + 2f);
            check.Expect(p.Category == 0 && p.Rows.Count == 6, "back to the first category");
            p.HeaderButtonRect(out float hbx0, out float hbx1, out float hby0, out float hby1);
            Press((hbx0 + hbx1) / 2f, (hby0 + hby1) / 2f);
            check.Expect(headerFires == 1 && p.Open && !p.Moving, "the header button fires its action, no drag, stays open");
            UiHost.Alone(() => KnobPanelService.NewWindow(p));
            float px = p.X;
            p.MouseDown(hbx0 - 2f, (hby0 + hby1) / 2f); p.MouseMove(hbx0 - 2f + 40f, (hby0 + hby1) / 2f);
            check.Expect(headerFires == 1 && p.Moving && MathF.Abs(p.X - (px + 40f)) < 0.5f, "left of the button is the drag handle");
            p.MouseUp();
            p.Mover!.Detach();

            // Slider: the track and the value box go through ApplyValue; a press elsewhere commits the edit.
            p.TrackRect(slider, p.RowTop(slider), out float sx0, out float sx1, out float scy);
            p.MouseDown(sx1 + 2f, scy);
            check.Expect(MathF.Abs(applied - 100f) < 0.5f && slider.Value == "100" && p.SliderDragging, "the track applies through the consumer and re-formats the value text");
            p.MouseMove((sx0 + sx1) / 2f, scy); p.MouseUp();
            check.Expect(MathF.Abs(applied - 50f) < 1f, "a drag applies per motion");
            p.ValueRect(slider, p.RowTop(slider), out float vx0, out float vx1, out float vy0, out float vy1);
            Press((vx0 + vx1) / 2f, (vy0 + vy1) / 2f); p.EditInsert("42");
            Press(p.List.X + 5f, p.RowTop(toggle) + 2f);
            check.Expect(!p.Editing && MathF.Abs(applied - 42f) < 0.01f && slider.Value == "42", "a press elsewhere commits the typed value through the consumer");
            applied = float.NaN;
            Press((vx0 + vx1) / 2f, (vy0 + vy1) / 2f); p.EditInsert("9"); p.CancelEdit();
            check.Expect(!p.Editing && float.IsNaN(applied), "cancel applies nothing");

            // Text: the box edits in place, the commit is the consumer's; a dropdown pick sets Selected first.
            p.BoxRect(text, p.RowTop(text), out float tx0, out float tx1, out float ty0, out float ty1);
            Press((tx0 + tx1) / 2f, (ty0 + ty1) / 2f);
            check.Expect(p.Editing && p.EditText == "old", "a text box press starts the edit seeded with the value");
            p.EditInsert("!"); p.Key(0x0D);
            check.Expect(committed == "old!" && !p.Editing, "Enter hands the text to CommitLabel");
            p.BoxRect(dd, p.RowTop(dd), out float dx0, out float dx1, out float dy0, out float dy1);
            Press((dx0 + dx1) / 2f, (dy0 + dy1) / 2f);
            check.Expect(p.Drop.Open && p.Drop.Selected == 1, "the dropdown box opens the list on the row's Selected");
            Press(p.Drop.X + 5f, p.Drop.ItemTop(2) + 2f);
            check.Expect(!p.Drop.Open && dd.Selected == 2 && pressed[^1] == dd, "a pick sets Selected and reaches the consumer");
            int n = pressed.Count;
            Press(p.List.X + 5f, p.RowTop(btn) + 2f);
            check.Expect(pressed.Count == n, "a press beside a button's box is nothing");
            p.BoxRect(btn, p.RowTop(btn), out float bx0, out float bx1, out float by0, out float by1);
            Press((bx0 + bx1) / 2f, (by0 + by1) / 2f);
            check.Expect(pressed[^1] == btn, "a press in the box fires the button");

            // A modal panel closes on an off-panel press and owns it; the draw allocates nothing.
            var vb = new VertexBatch(body.SolidU, body.SolidV);
            p.Emit(vb);
            AllocMark before = AllocMark.Start();
            for (int i = 0; i < 100; i++) { vb.Clear(); p.Emit(vb); }
            long delta = before.Delta();
            check.Expect(delta == 0, $"100 consumer-mode draws allocate nothing ({delta} bytes)");
            check.Expect(p.MouseDown(p.X + p.W + 5f, p.Y + 5f) && !p.Open && p.MouseUp(), "an off-panel press closes a modal panel and is owned");
        }

        // Given the settings panel open
        // When one of its rows shows a tooltip
        // Then its window draws in the popup band, so the tooltip draws over NUI, and leaves it when the tooltip goes
        {
            Func<long> clock = Tooltip.Clock;
            long t = 1_000_000;
            Tooltip.Clock = () => t;
            try
            {
                UiHost.Alone(() =>
                {
                    var p = new KnobPanel();
                    Window w = KnobPanelService.NewWindow(p);
                    UiLayer quiet = w.Band;
                    p.Tip.Hover("row", "Help", 50f, 50f, 70f);
                    t += System.Diagnostics.Stopwatch.Frequency * 5;
                    UiLayer shown = w.Band;
                    p.Tip.Cut();
                    check.Expect(quiet != UiLayer.Popup && shown == UiLayer.Popup && w.Band == quiet,
                        $"a shown settings tooltip lifts its window into the popup band and the window leaves it after: {quiet} -> {shown} -> {w.Band}");
                });
            }
            finally { Tooltip.Clock = clock; }
        }

        // Examples: none, because found work: a player adjusting settings lost the panel under a server's NUI window, with no setting to lift it
        // Given the settings panel open, with no tooltip or dropdown showing
        // When a server's NUI window is on screen
        // Then the settings window draws and takes clicks above NUI
        UiHost.Alone(() =>
        {
            Window w = KnobPanelService.NewWindow(new KnobPanel());
            check.Expect(w.Band == UiLayer.AboveNui && !w.CoveredByNui(true), $"the settings window draws above NUI: {w.Band}");
        });

        // Custom palette alpha: in flat look, PanelBg/HeaderBg/CatBg/SubBg/Border carry their role alphas into
        // disjoint chrome quads with no overlapping full-panel background rect behind them.
        {
            string savedLook = UiKnobs.Look.V, savedPal = UiKnobs.Palette.V;
            uint savedPanelBg = UiKnobs.CustomRgb[(int)Role.PanelBg].V;
            uint savedHeaderBg = UiKnobs.CustomRgb[(int)Role.HeaderBg].V;
            uint savedCatBg = UiKnobs.CustomRgb[(int)Role.CatBg].V;
            uint savedSubBg = UiKnobs.CustomRgb[(int)Role.SubBg].V;
            uint savedBorder = UiKnobs.CustomRgb[(int)Role.Border].V;
            try
            {
                UiKnobs.Look.V = Theme.LookFlat;
                UiKnobs.Palette.V = Theme.Custom;
                UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x10203080u;
                UiKnobs.CustomRgb[(int)Role.HeaderBg].V = 0x11223340u;
                UiKnobs.CustomRgb[(int)Role.CatBg].V = 0x20304060u;
                UiKnobs.CustomRgb[(int)Role.SubBg].V = 0x30405020u;
                UiKnobs.CustomRgb[(int)Role.Border].V = 0x405060c0u;
                Theme.Apply();

                var ap = new KnobPanel();
                var ag = new KnobGroup("cx-alphacheck", "Controls", "Alpha", null, null, true, Effect.Live, null, null, "", register: false);
                ap.Category = Array.IndexOf(KnobCategories, "Controls");
                ap.OpenAt(1280f, 720f, FacePx, body, small);
                ap._subs = new[] { new SubMenu(ag) }; ap.Sub = 0; ap.LayoutRows();
                var avb = new VertexBatch(body.SolidU, body.SolidV);
                ap.Emit(avb);

                int FindQuad(float x0, float y0, float x1, float y1, out float alpha)
                {
                    int hits = 0; alpha = -1f;
                    foreach (QuadVerts q in System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(avb.AsSpan()))
                    {
                        if (MathF.Abs(q[0].X - x0) < 0.01f && MathF.Abs(q[0].Y - y0) < 0.01f
                            && MathF.Abs(q[2].X - x1) < 0.01f && MathF.Abs(q[2].Y - y1) < 0.01f)
                        { hits++; alpha = q[0].A; }
                    }
                    return hits;
                }

                float hh = ap.HeaderH;
                check.Expect(FindQuad(ap.X, ap.Y, ap.X + ap.W, ap.Y + ap.H, out _) == 0,
                             "flat panel emits no full-panel background rect behind columns or header");
                check.Expect(FindQuad(ap.List.X, ap.Y + hh, ap.X + ap.W - 1f, ap.Y + ap.H - 1f, out float pA) == 1
                             && MathF.Abs(pA - 0.96f * (128f / 255f)) < 1e-4f,
                             "main body quad carries 0.96 * PanelBg.A");
                check.Expect(FindQuad(ap.X + 1f, ap.Y + 1f, ap.X + ap.W - 1f, ap.Y + hh - 1f, out float hA) == 1
                             && MathF.Abs(hA - 64f / 255f) < 1e-4f,
                             "header quad carries HeaderBg.A");
                check.Expect(FindQuad(ap.Cats.X + 1f, ap.Cats.Y, ap.Cats.X + ap.Cats.W - 1f, ap.Cats.Y + ap.Cats.H - 1f, out float cA) == 1
                             && MathF.Abs(cA - 96f / 255f) < 1e-4f,
                             "category column quad carries CatBg.A");
                if (ap.HasAlloyDock)
                {
                    ap.AlloyDockRect(out float adx0, out float adx1, out float ady0, out float ady1);
                    check.Expect(FindQuad(adx0 + 1f, ady0 - 1f, adx1 - 1f, ady1 - 1f, out float dA) == 1
                                 && MathF.Abs(dA - 96f / 255f) < 1e-4f,
                                 "Alloy dock CatBg quad abuts Cats at y0 - 1 with no 1px transparent seam");
                    check.Expect(FindQuad(adx1 - 1f, ady0 - 1f, adx1, ady1 - 1f, out _) == 1,
                                 "Alloy dock emits continuous right-edge ColBorder divider");
                }
                check.Expect(FindQuad(ap.SubCol.X, ap.SubCol.Y, ap.SubCol.X + ap.SubCol.W - 1f, ap.SubCol.Y + ap.SubCol.H - 1f, out float sA) == 1
                             && MathF.Abs(sA - 32f / 255f) < 1e-4f,
                             "submenu column quad carries SubBg.A");
                check.Expect(FindQuad(ap.X, ap.Y, ap.X + ap.W, ap.Y + 1f, out float bA) == 1
                             && MathF.Abs(bA - 192f / 255f) < 1e-4f,
                             "outer border quad carries Border.A");
                ap.Close();
            }
            finally
            {
                UiKnobs.Look.V = savedLook;
                UiKnobs.Palette.V = savedPal;
                UiKnobs.CustomRgb[(int)Role.PanelBg].V = savedPanelBg;
                UiKnobs.CustomRgb[(int)Role.HeaderBg].V = savedHeaderBg;
                UiKnobs.CustomRgb[(int)Role.CatBg].V = savedCatBg;
                UiKnobs.CustomRgb[(int)Role.SubBg].V = savedSubBg;
                UiKnobs.CustomRgb[(int)Role.Border].V = savedBorder;
                Theme.Apply();
            }
        }

        log.Info(check.Ok ? "KnobPanel.SelfCheck: passed" : "KnobPanel.SelfCheck: FAILED");
    }
}
