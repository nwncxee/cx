using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Long sessions of the set of the bake, against a model that knows which lamps there are.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>A lamp of the model: the row it has, whose turn it is to have it, the spot it stands on and its colour.</summary>
    private record struct ChurnLamp(int Row, int Turn, int Spot, Vector3 Colour)
    {
        public readonly IntPtr Id => (IntPtr)(Row | (long)Turn << 32);
        public readonly Vector3 At => new(16f * (Spot % 8), 16f * (Spot / 8), 2f);
    }

    /// <summary>Lamps are made, destroyed, made anew in the row of the last, moved and recoloured, until an area has spent most of what it may.
    /// Two walks later the set is what stands there (late in an area, but for the places a lamp has gone from), only the surfaces next to what changed
    /// are keyed anew, and what did not change cost no re-close, nor one that went what an area may spend on lamps that change. Oracle: the model's own list.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ChurnSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.ChurnSelfCheck");
        using var bake = new LightsForCheck(static _ => { });
        LightsForCheck.Charted = true;
        int closes = 0, taken = 0, live = 0;
        for (int seed = 0; seed < ChurnSeeds && check.Ok; seed++)
        {
            var dice = new Random(seed);
            var lamps = new List<ChurnLamp>();
            var free = new Stack<int>(Enumerable.Range(1, ChurnRows).Reverse());
            int[] turns = new int[ChurnRows + 1];
            var budged = new HashSet<IntPtr>();
            // the spots of the area a lamp has gone from, and which lamps went
            var left = new HashSet<int>();
            var gone = new HashSet<IntPtr>();
            LightsForCheck.Loaded = false;
            for (int area = 0; area < 4 && check.Ok; area++)
            {
                _edgePending = true;
                LightsForCheck.Loaded = true;
                left.Clear();
                gone.Clear();
                Frames(3);
                Same($"seed {seed}, area {area}, loaded");
                // the lamps that go are let go of 64 times in an area, and every other change 8 times
                for (int n = 0; n < 200 && _drift.RemovalCloses < MaxRemovalCloses - 2 && _drift.Closes < MaxDriftCloses - 1 && check.Ok; n++)
                {
                    ulong[] keys = Keys();
                    List<ChurnLamp> was = [.. lamps.Where(Baked)];
                    (int, int) spent = (_drift.Closes, _drift.RemovalCloses);
                    string did = Event();
                    // one that goes as a tile changes is not missed: the set is open then
                    foreach (ChurnLamp l in was)
                        if (did != "made elsewhere" && !lamps.Exists(o => o.Spot == l.Spot && (o.Id == l.Id || o.Colour == l.Colour)) && gone.Add(l.Id)) left.Add(l.Spot);
                    Frames(3);
                    string when = $"seed {seed}, area {area}, change {n} ({did})";
                    Same(when);
                    List<ChurnLamp> stand = [.. lamps.Where(Baked)];
                    live += lamps.Count - stand.Count;
                    ChurnLamp[] other = [.. was.Where(l => !stand.Exists(o => o.Spot == l.Spot && o.Colour == l.Colour)), .. stand.Where(l => !was.Exists(o => o.Spot == l.Spot && o.Colour == l.Colour))];
                    ulong[] now = Keys();
                    for (int s = 0; s < now.Length; s++)
                        if (keys[s] != now[s] != Array.Exists(other, l => (l.At - Surface(s)).Length() <= ChurnReach + 1f)) { check.Expect(false, $"{when}: surface {s} is keyed {(keys[s] != now[s] ? "anew" : "as before")}"); break; }
                    if (other.Length == 0)
                    {
                        check.Expect(spent == (_drift.Closes, _drift.RemovalCloses), $"{when}: nothing changed, and it cost a re-close");
                        if (did == "anew") taken++;
                    }
                    // one that goes for the first time is let go of, also where the next has its row and stands in its place
                    ChurnLamp[] went = [.. was.Where(l => !lamps.Exists(o => o.Id == l.Id))];
                    if (did is "gone" or "anew in another colour" && other.Length > 0 && !budged.Contains(went[0].Id))
                        check.Expect(spent == (_drift.Closes, _drift.RemovalCloses - 1), $"{when}: a lamp that went is counted as one that changed ({spent} -> {(_drift.Closes, _drift.RemovalCloses)})");
                    closes += _drift.Closes + _drift.RemovalCloses - spent.Item1 - spent.Item2;
                }
            }

            string Event()
            {
                int k = lamps.Count == 0 ? -1 : dice.Next(lamps.Count);
                int spot = dice.Next(ChurnRows * 2);
                bool taken = lamps.Exists(l => l.Spot == spot);
                switch (dice.Next(12))
                {
                    case < 3 when !taken && free.Count > 0: lamps.Add(Made(spot, Colour())); LightmapBake.OnTileChanged(); return "made";
                    case < 5 when k >= 0: Gone(k); return "gone";
                    case < 8 when k >= 0 && !taken:   // the campfire: the next has the row of the last
                    {
                        Vector3 c = lamps[k].Colour;
                        Gone(k); lamps.Add(Made(spot, c));
                        LightmapBake.OnTileChanged();
                        return "made elsewhere";
                    }
                    case 8 when k >= 0: { ChurnLamp l = lamps[k]; Gone(k); lamps.Add(Made(l.Spot, l.Colour)); return "anew"; }
                    case 9 when k >= 0: { ChurnLamp l = lamps[k]; Gone(k); lamps.Add(Made(l.Spot, Colour())); return "anew in another colour"; }
                    case 10 when k >= 0 && !taken && Baked(lamps[k]) && dice.Next(4) == 0: budged.Add(lamps[k].Id); lamps[k] = lamps[k] with { Spot = spot }; return "moved";
                    case 11 when k >= 0 && dice.Next(4) == 0: lamps[k] = lamps[k] with { Colour = Colour() }; return "recoloured";
                    default: return "nothing";
                }
            }

            bool Baked(ChurnLamp l) => _drift.RemovalCloses < SwitchedCloses || !left.Contains(l.Spot);
            Vector3 Colour() => new(0.25f * dice.Next(1, 5), 0.25f * dice.Next(1, 5), 1f);
            ChurnLamp Made(int spot, Vector3 colour) { int row = free.Pop(); return new ChurnLamp(row, ++turns[row], spot, colour); }
            void Gone(int k) { free.Push(lamps[k].Row); lamps.RemoveAt(k); }

            void Frames(int n)
            {
                for (int f = 0; f < n; f++)
                {
                    BeginWalkDb(1, 0);
                    foreach (ChurnLamp l in lamps) RecordDb(l.Id, l.At, ChurnReach, l.Colour, false, true, out _);
                    EndWalk();
                }
            }

            void Same(string when)
            {
                string want = string.Join(", ", lamps.Where(Baked).OrderBy(static l => l.Spot).Select(static l => $"{l.At} {l.Colour}"));
                string have = string.Join(", ", Enumerable.Range(0, _setN).Select(static i => (At: new Vector3(_setPosR[i].X, _setPosR[i].Y, _setPosR[i].Z), Colour: _setCol[i]))
                                                          .OrderBy(static l => l.At.Y).ThenBy(static l => l.At.X).Select(static l => $"{l.At} {l.Colour}"));
                check.Expect(have == want, $"{when}: the bake has {have}, and there stand {want}");
                BeginWalkDb(1, 0);
                foreach (ChurnLamp l in lamps)
                {
                    bool baked = RecordDb(l.Id, l.At, ChurnReach, l.Colour, false, true, out int at);
                    if (baked != Baked(l)) check.Expect(false, $"{when}: the lamp in row {l.Row} at {l.At} is {(baked ? "baked" : "lit live")}");
                    else if (baked && (at < 0 || new Vector3(_setPosR[at].X, _setPosR[at].Y, _setPosR[at].Z) != l.At))
                        check.Expect(false, $"{when}: the lamp in row {l.Row} at {l.At} is not entry {at} of the set");
                }
                EndWalk();
                check.Expect(!NeedsWalk(1), $"{when}: the set still asks for a walk");
            }
        }
        check.Expect(closes > 100 && taken > 10 && live > 100, $"the sessions re-close the set, give a lamp's row and place to its like, and go on till a lamp is lit live ({closes}, {taken}, {live})");
        log.Info(check.Ok ? $"LightmapBake.ChurnSelfCheck: passed ({closes} re-closes)" : "LightmapBake.ChurnSelfCheck: FAILED");

        static Vector3 Surface(int s) => new(8f * (s % 16) + 3f, 8f * (s / 16) + 3f, 0f);
        static ulong[] Keys() => [.. Enumerable.Range(0, 128).Select(static s => TouchingLights(Surface(s), 1f))];
    }

    private const int ChurnRows = 24, ChurnSeeds = 20;
    private const float ChurnReach = 10f;
}
