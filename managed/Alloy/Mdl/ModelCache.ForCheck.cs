using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>What the recorded script (<c>StoreOracle</c>) reads of the model cache beside its answers, and how it sets a
/// session's cache aside.</summary>
public static partial class ModelCache
{
    /// <summary>An empty cache over <paramref name="source"/> whose lines go to <paramref name="log"/> and whose workers wait for
    /// the script; the session's comes back, without what it held, when this is disposed.</summary>
    internal sealed class SetAsideForCheck : IDisposable
    {
        private readonly IModelSource? _had = Source;
        private readonly long? _budget = BudgetOverride;
        private readonly Action<ModelDef>? _evicting = Evicting, _after = EvictingAfter;
        private readonly (Action?, Action?) _waits = (_syncWait.Enter, _syncWait.Exit);
        private readonly ExtenderLog? _line = _log;

        internal SetAsideForCheck(IModelSource source, ExtenderLog log)
        {
            Clear();
            SetSource(source);
            (Evicting, EvictingAfter) = (null, null);
            BudgetOverride = long.MaxValue;
            _log = log;
            ByHand(true);
            ResetCensus();
            ResetCounters();
        }

        public void Dispose()
        {
            (Evicting, EvictingAfter) = (null, null);
            Clear();
            ByHand(false);
            ResetCensus();
            ResetCounters();
            SetWaitForCheck(null);
            SetSyncWaitHooks(_waits.Item1, _waits.Item2);
            (Evicting, EvictingAfter, BudgetOverride) = (_evicting, _after, _budget);
            _log = _line;
            SetSource(_had);
        }
    }

    /// <summary>How long the game thread waits for a parse, in milliseconds; null for the session's own limit.</summary>
    internal static void SetWaitForCheck(int? ms) => _syncWait.Ms = ms;

    /// <summary>Every model the cache holds, those a lookup finds first and in their order: references, depth, supermodel.</summary>
    internal static List<(ModelDef Model, bool Found, int Refs, int Depth)> HeldForCheck()
    {
        List<ModelDef> found = [.. Residents()];
        IEnumerable<ModelDef> gone = Enumerable.Range(0, cxrs_models_slots(Store)).Select(i => cxrs_models_in_slot(Store, i)).Where(id => !id.IsNone).Select(Model).Where(m => !found.Contains(m));
        return [.. found.Select(m => (m, true, RefsOf(m), DepthOf(m))), .. gone.Select(m => (m, false, RefsOf(m), DepthOf(m)))];
    }

    /// <summary>The cache's sums and counters, but for the time spent waiting.</summary>
    internal static string BooksForCheck()
    {
        string clause = Regex.Replace(Stats(1), @" waitms \S+", "");
        return string.Create(CultureInfo.InvariantCulture,
            $"{cxrs_models_bytes(Store)} bytes, {cxrs_models_idle_bytes(Store)} idle, {cxrs_models_unasked(Store)} unasked; done {Finished}; memos {_resolved.Count} {_animKids.Count} {_under.Count}; {clause}");
    }
}
