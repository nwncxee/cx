using System;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

/// <summary>The arena's DYNAMIC half -- a range whose vertices one instance owns, because a dangly mesh and an
/// animmesh move the vertices themselves and cannot share a content-keyed range with another instance of the
/// same model. <see cref="MeshArena.AcquireDynamic"/> takes a caller-chosen key so nothing dedups onto it; a solve patches
/// the POSITIONS in the host mirror and queues the range, which <see cref="MeshArena.Pump"/> uploads on the render thread.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>Patch <paramref name="range"/>'s positions from <paramref name="pos"/> (<c>3 * n</c> floats,
    /// model space) and, when <paramref name="uv"/> is given, its diffuse UV lane from it (<c>2 * n</c>
    /// floats); queue the range for the next upload. Its bound moves with them. Game thread. False = no such range, or its
    /// vertex count does not match (a mesh and a solve that disagree is a refusal, never a partial write).</summary>
    internal static bool WriteDynamic(int range, float* pos, float* uv, int n)
        => pos != null && n > 0 && cxrs_arena_write_moving(range, pos, uv, n) != 0;

    /// <summary>One clause for the arena's period line: how much the moving vertices cost.</summary>
    internal static string DynStats()
    {
        Sums s = Now;
        if (s.DynUploads == 0 && s.DynDropped == 0 && s.Rebuilt == 0) return "";
        cxrs_arena_clear_moving_counts();
        return $", dynamic: {s.DynUploads} upload(s) / {s.DynBytes >> 10} KiB"
             + (s.DynDropped == 0 ? "" : $", {s.DynDropped} DROPPED past the dirty cap (a frozen cloak)")
             + (s.Rebuilt == 0 ? "" : $", {s.Rebuilt} cached range(s) held another mesh and were rebuilt");
    }
}

/// <summary>A recipe whose geometry is ONE instance's: interned outside <c>DrawRecipe</c>'s per-(model, node)
/// table so it is never handed to another part, and carrying a range the pose step owns. A dangly part draws
/// its solved vertices with no change to the record feed -- the feed reads the part's recipe, and this is it.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>Give back the private recipe <see cref="InternDynamic"/> handed out as (<paramref name="r"/>,
    /// <paramref name="gen"/>), with its range. A slot its model's eviction already retired -- or retired and
    /// handed on -- took the range with it, so nothing is released twice; one a part still names waits for it.</summary>
    internal static void RetireDynamic(int r, uint gen)
    {
        if (cxrs_recipe_slots_retire_dynamic(_own.Slots, r, gen) == RetireNow)
            ReleaseSlotResources(r);
    }

    /// <summary>A private copy of node <paramref name="node"/>'s recipe pointing at <paramref name="range"/>;
    /// -1 when the node draws nothing or the table is full. Called from the game thread like the fold, so no
    /// second writer and the fixed-size table never reallocates.</summary>
    internal static int InternDynamic(ModelDef model, int node, int range, bool mtrOverride = false, MtrDef? overrideMtr = null, MeshDef? meshOverride = null)
    {
        if ((uint)node >= (uint)model.Nodes.Length || range < 0) return -1;
        NodeDef nd = model.Nodes[node];
        MeshDef? mesh = meshOverride ?? nd.Mesh;
        if (mesh == null || !mesh.Render || mesh.Indices.Length == 0) return -1;
        int r = Take();
        if (r < 0) return -1;
        // Deliberately NOT filed in _byNode: another instance of this model must get its own.
        _own.Dynamic[r] = true;
        _own.MtrOverridden[r] = mtrOverride;
        _own.MtrOverrideName[r] = mtrOverride ? (overrideMtr?.Name ?? "") : "";
        _model[r] = model; _node[r] = node; _mesh[r] = mesh;
        Fill(r, nd, mesh, mtrOverride, overrideMtr, existingRange: range);
        // A dangly part on a range of its own is the one drawing SOLVED vertices, which is the stock path: it
        // has no palette, whatever its node's rig would have given the shared recipe.
        if (nd.Kind == NodeKind.Dangly) _flags[r] &= ~RecipeFlag.Skinned;
        return r;
    }

    /// <summary>Is slot <paramref name="r"/> a per-instance dynamic recipe (<see cref="InternDynamic"/>)?</summary>
    internal static bool IsDynamic(int r) => (uint)r < Max && _own.Dynamic[r];

    /// <summary>Update a per-instance dynamic recipe's material in place (preserving its private arena range and
    /// <see cref="RecipeFlag.Skinned"/> state). Game thread.</summary>
    internal static void SetDynamicMaterial(int r, bool mtrOverride, MtrDef? overrideMtr)
    {
        if ((uint)r >= Max || !Held(r) || !_own.Dynamic[r]) return;
        ModelDef? model = _model[r];
        MeshDef? mesh = _mesh[r];
        if (model == null || mesh == null || (uint)_node[r] >= (uint)model.Nodes.Length) return;
        RecipeFlag skinned = _flags[r] & RecipeFlag.Skinned;
        ReleaseMaterial(r);
        _own.MtrOverridden[r] = mtrOverride;
        _own.MtrOverrideName[r] = mtrOverride ? (overrideMtr?.Name ?? "") : "";
        FillMaterial(r, model.Nodes[_node[r]], mesh, mtrOverride, overrideMtr);
        _flags[r] = (_flags[r] & ~RecipeFlag.Skinned) | skinned;
        TexRegistry.WatchMask(Tex(r, 0));
    }
}
