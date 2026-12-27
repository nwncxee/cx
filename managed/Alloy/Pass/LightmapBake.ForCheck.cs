using System;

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

        public void Dispose() => _was.CopyTo(_rec, 0);
    }
}
