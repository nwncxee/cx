using CX.Alloy.Mdl;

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
}
