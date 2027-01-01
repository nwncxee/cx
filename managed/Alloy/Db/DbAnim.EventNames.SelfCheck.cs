using System;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>More animations than are kept when nobody plays them, one after another as a session of many modules has them: the last is heard
    /// like the first, the first is again when it comes back, and one that somebody plays all the while is never forgotten. Oracle: the names the
    /// animations were made with, and the limit that <c>cx_core::alloy::db::steps::clips</c> keeps to.</summary>
    private static void EventsOfAllAnimations(Checker check, ExtenderLog log)
    {
        const int Kept = 8192, All = Kept + 600;
        static AnimDef Tale(int k)
        {
            var marks = new AnimEvent[k % 5 == 0 ? 9 : 1];
            for (int m = 0; m < marks.Length; m++) marks[m] = new AnimEvent { Time = 0.05f * (m + 1), Name = $"mark{k}.{m}" };
            return new AnimDef { Name = $"tale{k}", Length = 1f, Events = marks };
        }

        DbId scene = SceneDb.Scenes.Alloc(), obj = Subject(Chain(), scene, out _), other = Subject(Chain(), scene, out _);
        nint shell = EventShell(check, log, obj, out bool freshTables);
        byte* any = stackalloc byte[2] { (byte)'*', 0 };
        Listen(shell, TestEvent, any);
        try
        {
            PlayAnimation(other, "wave", 1f, RunFlags.Loop | RunFlags.NoFadeIn, 0f);
            nint token = GetAnimation(other, "wave", out _, out _);
            byte* start = Names(Run(Slot(other.Index, 0)).Clip)!.Life(StartPrefix);
            check.Expect(token != 0 && Str(start) == "startwave", $"one that plays has a handle and its names, not `{Str(start)}`");

            AnimDef first = Tale(0);
            int missed = 0, rows = 0;
            string? wrong = null;
            for (int k = 0; k <= All; k++)
            {
                AnimDef one = k is 0 or All ? first : Tale(k);
                _evN = 0;
                FireEvents(obj, one, 0f, 0.075f, false);
                if (_evN == 1 && _ev[0] == one.Events[0].Name) continue;
                missed++;
                wrong ??= $"`{one.Events[0].Name}` was heard as `{(_evN == 0 ? "nothing" : _ev[0])}`";
            }
            rows = _steps.Head->ClipsN;
            check.Expect(missed == 0, $"each of {All} animations is heard, but {missed} were not: {wrong}");
            check.Expect(rows <= Kept + BlockRuns * 64, $"they take no more rows than are kept and in use: {rows}");
            check.Expect(GetAnimation(other, "wave", out _, out _) == token && Str(start) == "startwave",
                $"one that played all the while keeps its handle and the names it was heard by, not `{Str(start)}`");
        }
        finally
        {
            DropEventShell(obj.Index, shell, freshTables);
            Drop(other);
            Drop(obj);
            SceneDb.Scenes.Free(scene);
        }
    }
}
