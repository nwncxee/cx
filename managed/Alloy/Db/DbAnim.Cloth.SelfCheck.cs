using System;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What checks ask of the cloth in Rust.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>What is known of part <paramref name="p"/>, good until the next call that changes anything.</summary>
    private static ClothSeen SeenOf(int p) { ClothSeen s; cxrs_cloths_seen(_cloths, p, &s); return s; }

    private static ClothStore StoreNow() { ClothStore s; cxrs_cloths_store(_cloths, &s); return s; }

    /// <summary>The cloth of <paramref name="obj"/> goes on by <paramref name="dt"/>, and nothing else of it does.</summary>
    private static void Swings(DbId obj, float dt)
    {
        SkinNeed need;
        SayAir();
        _clothView->Dt = dt;
        while (cxrs_cloths_walk(_stepper, obj.Index, _frame, &need) < 0) StateBones(need);
        if (_clothView->ToldN != 0) HearCloths();
    }

    /// <summary>The private arena range holding <paramref name="part"/>'s solved vertices, or -1.</summary>
    private static int DynRange(int part) { ClothSeen s = SeenOf(part); return s.Form != 0 ? s.Got.Range : -1; }

    /// <summary>Is part <paramref name="p"/> a danglymesh node's?</summary>
    private static bool IsDanglyPart(int p)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        return m != null && (uint)node < (uint)m.Nodes.Length && m.Nodes[node].Kind == NodeKind.Dangly;
    }

    /// <summary>Off-device only: <paramref name="part"/>, while it holds any <paramref name="bones"/>, swings <paramref name="reach"/> far.</summary>
    internal static void DanglyReachForCheck(int part, int bones, float reach) => _clothView->Reaches[part] = bones != 0 ? reach : 0f;

    /// <summary>What one model is stated with is kept for the next, and nothing of the last may be in it: a node that swings but says not how would
    /// hang as the last one did, by numbers that lie where they no longer are.</summary>
    private static void StatesItsOwn(Checker check)
    {
        ModelDef banner = Physics.DanglySelfCheck.Banner(), bare = Physics.DanglySelfCheck.Banner();
        banner.Nodes[0].Rig ??= Physics.DanglySelfCheck.Rig(banner);
        (bare.Nodes[0].Mesh, bare.Nodes[0].Dangly) = (null, null);
        StateCloth(banner, 0);   // (0 is nobody's id: Rust keeps nothing of it)
        check.Expect(_clothWords.Hangs.Count == 1 && _clothWords.Nodes[0].Places.N != 0, "a banner is stated with its cloth");
        StateCloth(bare, 0);
        ClothNode to = _clothWords.Nodes[0];
        check.Expect(_clothWords.Hangs.Count == 0 && !to.Drawn && to.Places.N == 0 && to.Uv.N == 0, "one without a mesh that comes after it is stated with nothing of it");
        check.Expect(_clothWords.Held.Count == 0, "and nothing is held once it is stated");
    }
}
