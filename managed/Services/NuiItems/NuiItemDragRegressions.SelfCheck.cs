using CX.Framework;
using CX.Services.Nui;

namespace CX.Services.NuiItems;

/// <summary>
/// The dragged item follows the pointer (approved example DD7) on a server that declares only <c>drag.</c> lines, and for as
/// long as the drag lasts. Oracle: the image names, ids and times typed here by hand.
/// </summary>
internal static class NuiItemDragRegressions
{
    public static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "NuiItemDragRegressions.SelfCheck");
        CarriedImage(check);
        CarryLasts(check);
        CancelPutsBack(check);
        log.Info(check.Ok ? "NuiItemDragRegressions.SelfCheck: passed" : "NuiItemDragRegressions.SelfCheck: FAILED");
    }

    /// <summary>The image carried is the one the pressed cell drew; a <c>held.pick.</c> line for the cell wins over it.</summary>
    private static void CarriedImage(Checker check)
    {
        HeldPicks.Reset();
        check.Expect(ItemDragService.CarryImage("cell_1", "iit_dagger") == "iit_dagger", "DD7 with no pick declared, the drag carries the image the pressed cell drew");
        HeldPicks.Set("cell_*", "@item:7f001234");
        check.Expect(ItemDragService.CarryImage("cell_1", "iit_dagger") == "@item:7f001234", "DD7 a held.pick line for the cell wins over the drawn image");
        HeldPicks.Reset();
    }

    /// <summary>The press that starts a drag reaches the server as a click, which picks the item; an abandoned drag tells the
    /// server so it puts the pick down (DD9, DD10), and says how it ended: over a window, over none, or by an Escape. Oracle: the wire text typed here by hand.</summary>
    private static void CancelPutsBack(Checker check)
    {
        var sent = new System.Collections.Generic.List<string>();
        var was = ServerPolicy.Send;
        ServerPolicy.Send = (minor, ascii) => sent.Add($"{minor:x2}:{ascii}");
        ItemDragService.Act(Dragged().Release("", ""));
        ItemDragService.Act(Dragged().Release("", "stash"));
        ItemDragService.Act(Dragged().Cancel());
        ItemDragService.Act(DragOutcome.Click("cell_1"));
        ServerPolicy.Send = was;
        check.Expect(sent.Count == 3, $"DD10 each abandoned drag is told, and a click is not ({string.Join(" | ", sent)})");
        if (sent.Count != 3) return;
        check.Expect(sent[0] == "48:drop;cell_1;;inv;", $"DD10 a release over no window is a drop on nothing ({sent[0]})");
        check.Expect(sent[1] == "48:drop;cell_1;;inv;stash", $"DD10 a release between a window's elements names the window ({sent[1]})");
        check.Expect(sent[2] == "48:drop;cell_1;;inv;!cancel", $"DD10 an Escape is told apart from both ({sent[2]})");
    }

    private static ItemDragModel Dragged()
    {
        var m = new ItemDragModel();
        m.Press("cell_1", 100, 100, "inv");
        m.Motion(140, 100);
        return m;
    }

    /// <summary>No confirm window, quiet NUI or policy line ends a carry; only the release does.</summary>
    private static void CarryLasts(Checker check)
    {
        var m = new HeldImageModel();
        m.Update(1, true, "", 10, true, 500);
        m.Carry("iit_dagger");
        check.Expect(m.Active && m.Carried && !m.Pending && m.Name == "iit_dagger", "DD7 the carried icon shows at once, at full strength");
        check.Expect(!m.Update(1, true, null, 10, true, 1000) && m.Active, "DD7 ...and stays up while the pointer moves");
        check.Expect(!m.Update(1, true, null, 10, true, 61_000) && m.Active, "DD7 a minute of carrying with no NUI drawn does not drop it");
        check.Expect(!m.Update(2, true, "", 10, true, 61_100) && m.Active, "DD7 a policy line that names no held image does not drop it");
        check.Expect(m.Release() && !m.Active && !m.Carried, "DD7 the release puts it down");

        var quiet = new HeldImageModel();
        quiet.Update(1, true, "", 10, true, 500);
        quiet.Carry("iit_dagger");
        quiet.Release();
        check.Expect(quiet.Stale(1, true), "DD7 once put down, the server's own held image is read again, even with no new line");

        var off = new HeldImageModel();
        off.Carry("iit_dagger");
        check.Expect(off.Update(1, false, "", 10, true, 1000) && !off.Active && !off.Carried, "the held-image knob turned off mid-drag puts the icon down");
    }
}
