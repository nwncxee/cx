using System;
using System.Linq;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class LightmapBake
{
    /// <summary>The bake as a session has it that found where an area is loaded, and no static light yet: charted draws are counted and none
    /// is baked.</summary>
    internal sealed class ArmedForCheck : IDisposable
    {
        private readonly bool _wasNoEdge = _noLoadEdge, _wasClosed = _closed, _wasPending = _edgePending;
        private readonly ulong _wasHash = SetHash;

        internal ArmedForCheck() => (_noLoadEdge, _closed, SetHash) = (false, false, 0);

        public void Dispose() => (_noLoadEdge, _closed, _edgePending, SetHash) = (_wasNoEdge, _wasClosed, _wasPending, _wasHash);

        /// <summary>The census of the area's lights is done and found none, or is open.</summary>
        internal static bool NoLights { set => (_closed, _edgePending) = (value, false); }

        /// <summary>Somebody else's enrolment: what a kept bucket counted no longer holds.</summary>
        internal static void Enrolled() => TouchEnrolEpoch();
    }

    /// <summary>The records of the seats go back at the end to what they were: a seat that was handed out and given back reads as one
    /// nothing is baked for, and one that never was does not, which the recorded rows of a later suite count.</summary>
    internal sealed class RecordsForCheck : IDisposable
    {
        private readonly float[] _was = [.. _rec];
        private readonly int[] _wasOf = [.. _recRect];

        public void Dispose()
        {
            _was.CopyTo(_rec, 0);
            _wasOf.CopyTo(_recRect, 0);
        }
    }

    /// <summary>The area's set of static lights by itself: no page, no rect, charts offered or not, and an area that is loaded when the
    /// check says so. What the session had goes back at the end.</summary>
    internal sealed class LightsForCheck : IDisposable
    {
        private readonly ExtenderLog? _wasLog = _log;
        private readonly int _wasRects = _rectN, _wasOffered = MeshChart.Offered;
        private readonly bool _wasPending = _rekeyPending;

        internal LightsForCheck(Action<string> heard)
        {
            Empty();
            _rectN = 0;
            _log = new ExtenderLog { Tap = heard };
        }

        private static void Empty()
        {
            (_clsArea, _reopen, _edgePending, _areaChanged, _loadArmed, _drift) = (0, false, false, false, false, new());
            Reopen();
            (_setN, _stN, _regCountSeen) = (0, 0, -1);
            _seen.Clear(); _seenPtr.Clear();
            SetHash = 0;
            (CensusStatic, CensusDynamic, CensusUnsettled) = (0, 0, 0);
        }

        public void Dispose()
        {
            Empty();
            (_log, _rectN, _rekeyPending) = (_wasLog, _wasRects, _wasPending);
            MeshChart.OfferedForCheck = _wasOffered;
        }

        /// <summary>The game's load of an area begins, or has ended with every light in place.</summary>
        internal static bool Loaded { set { _loadArmed = value; if (!value) _edgePending = true; } }
        internal static bool Charted { set => MeshChart.OfferedForCheck = value ? 1 : 0; }

        /// <summary>The census of the walk, the set as it closed, and what a re-close was spent on.</summary>
        internal static string Said()
        {
            string set = string.Join(", ", Enumerable.Range(0, _setN).Select(static i => $"{Num(_setPosR[i])} {_setCol[i].X} {_setCol[i].Y} {_setCol[i].Z}"));
            return $"static {CensusStatic} dynamic {CensusDynamic} unsettled {CensusUnsettled}, {(_closed ? "closed" : $"open {_walks}")}, set {_setN} {SetHash:x}{(_setN is > 0 and <= 12 ? $": {set}" : "")}, "
                 + $"re-closed {_drift.Closes}+{_drift.RemovalCloses}{(_rekeyPending ? ", all keyed again" : "")}{(NeedsWalk(_clsArea) ? ", asks for a walk" : "")}";
            static string Num(Vector4 v) => $"{v.X} {v.Y} {v.Z} r{v.W}";
        }
    }
}
