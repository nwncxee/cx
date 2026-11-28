namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The class a non-wash, non-decal slot of <paramref name="part"/> draws in, for the see-through
    /// approved examples (ADR-0065).</summary>
    internal static AlloyClass SelfCheckSlotClass(int part)
        => (AlloyClass)DbClsOf(part, Db.SceneDb.PartRecipe[part], wash: false, decal: false);
}
