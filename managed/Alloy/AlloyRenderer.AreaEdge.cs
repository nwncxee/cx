namespace CX.Alloy;

/// <summary>THE area edge: the world scene was destroyed (<c>DbScene</c>), so every pass's captured world and
/// every per-area diagnostic budget goes with it. The scene database's own tables are keyed on handles and
/// content, so nothing in them needs invalidating here.
/// <para>See docs/owned-resource-lifetimes.md.</para></summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Cold -- once a transition -- so the line it writes may allocate.</summary>
    internal static void AreaEdge(string why)
    {
        // ORDER: the hold IS this edge. LightmapBake.Revoke runs inside RevokeAll, and on its own it would
        // forward the very send the hold is sitting on (DropHold) and clear the edge marks the static set
        // closes against -- so the drop stands down across the revoke and the edge is re-armed after it,
        // leaving the baseline bake to start from the new area's inputs rather than the old area's.
        LightmapBake.BeginAreaEdge();
        Db.TileHlod.Revoke();              // release merged distant tile-chunk proxies before world revoke
        RevokeAll(why);                    // every pass's captured world
        CasterPass.ForgetLocalShadows();
        Db.MeshArena.ReclaimAtEdge();      // finish departed GPU flight so freed ranges return before LoadArea starts
        Db.TexRegistry.RefusedAnew();      // ...and a texture that found no memory is soon tried again
        InvalidateRecords(RecordWhole.AreaEdge);   // ...and the per-slot draw-arg range cache (_cIdx/_cOff/_cBase)
        FrameDiffAreaEdge();               // the diff's pass count is per AREA, not per session
        CreatureParityAreaEdge();          // ...and so is the creature dump's
        Unseen.Reset();                    // the perception list is the new area's
        ResetPlayerRoot();                 // the player object id belongs to the departing area
        DbBlackProbeAreaEdge();            // ...and so is the black probe's budget
        if (AlloyDevice.VulkanMade is CX.Graphics.Rhi.VkBackend vk)
        {
            vk.DeviceLocalBytes(out long usage, out long budget, out _, out _);
            VramLadder.AreaChanged(usage >> 20, budget >> 20, LightmapBake.PoolHeldMib);
        }
        LightmapBake.EndAreaEdge();
        _log?.Info($"AlloyRenderer: [areaedge] {why} -- every persistent record unstamped. "
                 + "Kept (content-keyed): the texture cache, the bake blob cache, the pool tables");
    }
}
