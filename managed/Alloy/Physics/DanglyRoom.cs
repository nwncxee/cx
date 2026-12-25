using System;

namespace CX.Alloy.Physics;

/// <summary>What the rigs of one model may take, by the size of its file. A file may give thousands of nodes the same vertices, and
/// each node gets a rig of its own. What exporters write takes two bytes a byte of file at most, and is far below the floor
/// for a single cloth: that is 900,000 vertices.</summary>
internal struct DanglyRoom
{
    private const long BytesFloor = 32L << 20, BytesPerByte = 4;
    /// <summary>A step is about a nanosecond.</summary>
    private const long StepsFloor = 300_000_000, StepsPerByte = 16;
    /// <summary>What a rig keeps for a vertex: its mobility, and four weights and bones.</summary>
    private const int VertexBytes = 36;
    private const int VertexSteps = 120, FaceSteps = 100;

    private long _bytes, _steps;

    internal static DanglyRoom For(long fileBytes)
        => new() { _bytes = BytesFloor + BytesPerByte * fileBytes, _steps = StepsFloor + StepsPerByte * fileBytes };

    /// <summary>Room for a rig over so many vertices and faces, which has it from here on. False, and nothing taken, where there is
    /// none: a smaller one may still find it.</summary>
    internal bool Take(int vertices, int faces)
    {
        long bytes = (long)vertices * VertexBytes, steps = (long)vertices * VertexSteps + (long)faces * FaceSteps;
        if (bytes > _bytes || steps > _steps) return false;
        _bytes -= bytes;
        _steps -= steps;
        return true;
    }

    /// <summary>For the self-checks: how many times what was taken since <paramref name="full"/> goes into it.</summary>
    internal readonly double Times(DanglyRoom full)
        => Math.Min((double)full._bytes / Math.Max(1, full._bytes - _bytes), (double)full._steps / Math.Max(1, full._steps - _steps));
}
