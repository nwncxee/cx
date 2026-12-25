using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>Requests for models whose parse is late, refused, replaced, evicted or reloaded, over chains of three and of
/// four. The expected answers were taken from the cache as it was before it remembered refused files.</summary>
public static partial class ModelCache
{
    /// <summary>Models k, m, t and u, each the supermodel of the one before it, and j below t. The parse of a file can be
    /// held, and its file broken.</summary>
    private sealed class LateSource : IModelSource
    {
        private readonly object _lock = new();
        private readonly Dictionary<string, int> _saved = new();
        private readonly HashSet<string> _broken = new();
        private readonly Dictionary<(string, int), int> _held = new();

        internal void Save(string name, bool broken)
        {
            lock (_lock)
            {
                _saved[name] = _saved.GetValueOrDefault(name) + 1;
                if (broken) _broken.Add(name); else _broken.Remove(name);
            }
        }

        /// <summary>Holds the parse of the file as it is now until that many waits have begun since it was asked for.</summary>
        internal void Hold(string name, int waits) { lock (_lock) _held[(name, _saved.GetValueOrDefault(name))] = waits; }

        internal void LetGo() { lock (_lock) _held.Clear(); }

        internal void WaitBegins(object asked)
        {
            var file = ((string, int))asked;
            lock (_lock) if (_held.ContainsKey(file) && --_held[file] == 0) _held.Remove(file);
        }

        internal bool Holds(object token) { lock (_lock) return _held.ContainsKey(((string, int))token); }

        public object? Locate(string resref, out string? why)
        {
            why = null;
            lock (_lock) return (resref, _saved.GetValueOrDefault(resref));
        }

        public ModelDef? Parse(object token, out string? why)
        {
            string name = (((string, int))token).Item1;
            bool broken;
            lock (_lock) broken = _broken.Contains(name);
            while (Holds(token)) BlockingWait.Sleep(1, "self-check: a parse that is late");
            why = broken ? "the fixture's file is no model" : null;
            string super = name switch { "k" => "m", "m" or "j" => "t", "t" => "u", _ => "" };
            return broken ? null : Fix(name, super, 1f, ["of_" + name]);
        }

        public bool StillRefused(object refused, object now) => refused.Equals(now);
    }

    private static void LateParses(Checker check)
    {
        // ask: an object is made. play: the object plays an animation of the last supermodel. drop: the object goes
        (string What, string Order, string Answers, int RanOut)[] orders =
        [
            ("a model is late for three objects", "late:t:2 ask:t ask:t ask:t play:t", "-+++", 1),
            ("a supermodel is late", "late:t:2 ask:j play:j", "++", 1),
            ("the last of four is late", "late:u:2 ask:k play:k", "+-", 1),
            ("the second of four is late", "late:m:2 ask:k play:k", "++", 1),
            ("a supermodel is late for longer than it is asked for", "late:t:9 ask:j play:j play:j go pump play:j", "+---", 3),
            ("two objects of one late supermodel", "late:t:2 ask:j ask:m play:j play:m", "++++", 1),
            ("a late supermodel comes between two requests", "late:t:9 ask:j go pump play:j", "++", 1),
            ("a late model is refused, then its file replaced", "break:t late:t:2 ask:t ask:t mend:t ask:t play:t", "--++", 1),
            ("a late supermodel is refused, then its file replaced", "break:t late:t:2 ask:j play:j mend:t play:j", "+-+", 1),
            ("the second is late, and the last refused, then its file replaced", "break:u late:m:9 ask:k go pump pump mend:u play:k", "++", 1),
            ("a refused supermodel is asked for until it is given up", "break:u ask:t play:t play:t mend:u play:t", "+---", 0),
            ("a model is evicted while its supermodel is late", "late:t:9 ask:j drop:j evict go pump ask:j play:j", "+++", 1),
            ("a late supermodel is reloaded", "late:t:9 ask:j reload:t play:j", "++", 1),
            ("the second is reloaded while the last is late", "late:u:9 ask:k reload:m go play:k ask:k play:k", "+-+-", 1),
            ("the module ends while a supermodel is late", "late:t:9 ask:j leave go play:j ask:j play:j", "++++", 1),
        ];
        (Action? Enter, Action? Exit, int? Ms) had = (_syncWait.Enter, _syncWait.Exit, _syncWait.Ms);
        try
        {
            foreach (var (what, order, answers, ranOut) in orders)
            {
                (string got, long waits) = Play(order);
                check.Expect(got == answers && waits == ranOut, $"{what}: {got} and {waits} waits that ran out, expected {answers} and {ranOut}");
            }
        }
        finally { (_syncWait.Enter, _syncWait.Exit, _syncWait.Ms) = had; }
    }

    /// <summary>Whether each object made got its model and each animation played was found, and how many waits ran out.</summary>
    private static (string Answers, long RanOut) Play(string order)
    {
        Clear(); ResetCounters();
        var files = new LateSource();
        _source = files;
        _syncWait.Ms = 20;
        // only a held parse outlasts the wait, however slow the machine is
        _syncWait.Enter = () =>
        {
            lock (Gate) foreach (Job j in _flight.Values) files.WaitBegins(j.Token);
            Settle(files);
        };
        var held = new List<ModelDef>();
        string answers = "";
        foreach (string step in order.Split(' '))
        {
            Settle(files);
            string[] word = step.Split(':');
            string name = word.Length > 1 ? word[1] : "";
            ModelDef? mine = held.FindLast(m => m.Name == name);
            switch (word[0])
            {
                case "late": files.Hold(name, int.Parse(word[2])); break;
                case "go": files.LetGo(); break;
                case "break": files.Save(name, broken: true); break;
                case "mend": files.Save(name, broken: false); break;
                case "ask":
                    ModelDef? made = Acquire(name);
                    if (made != null) held.Add(made);
                    answers += made != null ? '+' : '-';
                    break;
                case "play": answers += mine != null && Resolve(mine, "of_u").Anim != null ? '+' : '-'; break;
                case "drop": held.Remove(mine!); Release(mine!); break;
                case "evict": EvictLeastRecent(); break;
                case "reload": files.Save(name, broken: false); Invalidate(name); break;
                case "leave": ModuleEdge(); break;
                default: Pump(); break;
            }
        }
        files.LetGo();
        return (answers, _timeouts);
    }

    /// <summary>Until no parse is under way but those that are held.</summary>
    private static void Settle(LateSource files)
    {
        for (int i = 0; i < 5000; i++)
        {
            lock (Gate)
            {
                bool busy = false;
                foreach (Job j in _flight.Values) busy |= !j.Finished && !files.Holds(j.Token);
                if (!busy) return;
            }
            BlockingWait.Sleep(1, "self-check: wait for the loader thread");
        }
    }
}
