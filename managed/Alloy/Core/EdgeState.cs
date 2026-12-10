namespace CX.Alloy;

/// <summary>Last frame's view of the session edges a lifecycle tick compares against: in a module, the render
/// device available, and the active resource-chain edge (NWSync manifest + module state). A tick acts on the
/// change, not on the level.</summary>
internal sealed class EdgeState
{
    public bool InModule, Available, SunDark;
    public long ContentEdge = long.MinValue;
}
