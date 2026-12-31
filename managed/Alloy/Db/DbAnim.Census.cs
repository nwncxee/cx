using System;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Why a compose ran. <see cref="Other"/> is what no bracket names: a getter, an appended piece.</summary>
internal enum ComposeCause : byte { Other, Stepped, DirtyList, PartMark, Child, Parent, Count }

public static unsafe partial class DbAnim
{
    /// <summary>The period's population counts for the animate step, which are Rust's but for the one.</summary>
    private sealed class AnimCensusState
    {
        internal int UngatedWalks;
        internal static ref int WorldAnimates => ref _steps.Head->WorldWalks;
        internal static ref int PanelAnimates => ref _steps.Head->PanelWalks;
        internal static ref int WorldSteps => ref _steps.Head->WorldSteps;
        internal static ref int WorldStepsHeld => ref _steps.Head->WorldHeld;
        internal void Clear() => UngatedWalks = WorldAnimates = PanelAnimates = WorldSteps = WorldStepsHeld = 0;
    }
    private static readonly AnimCensusState _census = new();

    /// <summary>The composes of the period by <see cref="ComposeCause"/>.</summary>
    private static Span<int> ComposesBy => new Col<int>(_head->ByCause, (int)ComposeCause.Count).AsSpan();

    /// <summary>The census clause of the period line, and its reset.</summary>
    private static string CensusPeriod()
    {
        Span<int> by = ComposesBy;
        string s = $" | census: {AnimCensusState.WorldAnimates} world/{AnimCensusState.PanelAnimates} panel animate(s), "
             + $"{AnimCensusState.WorldSteps} world step(s) ({AnimCensusState.WorldStepsHeld} held out of view, {_census.UngatedWalks} walk(s) with the view gate down), "
             + $"composes {by[(int)ComposeCause.Stepped]} stepped, {by[(int)ComposeCause.DirtyList]} dirty list, "
             + $"{by[(int)ComposeCause.PartMark]} part mark, {by[(int)ComposeCause.Child]} child, "
             + $"{by[(int)ComposeCause.Parent]} parent, {by[(int)ComposeCause.Other]} other";
        by.Clear();
        _census.Clear();
        return s;
    }
}
