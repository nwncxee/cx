using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>The trigger highlight golden's fixture: the frame's highlighted triggers staged as <see cref="Enroll"/> would
/// have staged them, without a trigger table to read.</summary>
internal static partial class TriggerHighlight
{
    /// <summary>One more highlighted trigger: its <paramref name="outline"/> in world xy, the world z it spans (its height
    /// already added) and its colour. False when the caps are reached.</summary>
    internal static bool EnrollFixture(ReadOnlySpan<Vector2> outline, float zLo, float zHi, Vector4 colour)
    {
        int np = outline.Length;
        if (_count >= MaxTriggers || np < 3 || _points + np > MaxPoints) return false;
        for (int p = 0; p < np; p++) _stage[PointBase + _points + p] = new Vector4(outline[p], 0f, 0f);
        _stage[_count] = new Vector4(_points, np, zLo, zHi);
        _stage[MaxTriggers + _count] = colour;
        _points += np;
        _count++;
        return true;
    }

    /// <summary>No trigger highlighted: what the frames after the golden see.</summary>
    internal static void ClearFixture() => _count = _points = 0;
}
