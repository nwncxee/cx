using System;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Why a compose ran. <see cref="Other"/> is what no bracket names: a getter, an appended piece.</summary>
internal enum ComposeCause : byte { Other, Stepped, DirtyList, PartMark, Child, Parent, Count }

/// <summary>The period's population counts for the animate step. Replaced whole by the period line.</summary>
internal sealed class AnimCensusState
{
    public int WorldAnimates, PanelAnimates, WorldSteps, WorldStepsHeld, UngatedWalks;
}

public static unsafe partial class DbAnim
{
    private static AnimCensusState _census = new();

    /// <summary>Count one step of object <paramref name="i"/>.</summary>
    private static void CensusStep(int i)
    {
        DbId scene = SceneDb.ObjScene[i];
        if (SceneDb.Scenes.Valid(scene) && SceneDb.SceneIsWorld[scene.Index]) _census.WorldSteps++;
    }

    /// <summary>The composes of the period by <see cref="ComposeCause"/>.</summary>
    private static Span<int> ComposesBy => new Col<int>(_head->ByCause, (int)ComposeCause.Count).AsSpan();

    /// <summary>The census clause of the period line, and its reset.</summary>
    private static string CensusPeriod()
    {
        AnimCensusState c = _census;
        _census = new AnimCensusState();
        Span<int> by = ComposesBy;
        string s = $" | census: {c.WorldAnimates} world/{c.PanelAnimates} panel animate(s), "
             + $"{c.WorldSteps} world step(s) ({c.WorldStepsHeld} held out of view, {c.UngatedWalks} walk(s) with the view gate down), "
             + $"composes {by[(int)ComposeCause.Stepped]} stepped, {by[(int)ComposeCause.DirtyList]} dirty list, "
             + $"{by[(int)ComposeCause.PartMark]} part mark, {by[(int)ComposeCause.Child]} child, "
             + $"{by[(int)ComposeCause.Parent]} parent, {by[(int)ComposeCause.Other]} other";
        by.Clear();
        return s;
    }
}
