using System;

namespace CX.Engine;

public readonly unsafe partial struct CExoKeyTable
{
    /// <summary>The <c>CExoResFile*</c> for BIF <paramref name="bif"/>; the file array is sized to the table's
    /// BIF count, which the key file bounds.</summary>
    public IntPtr FileAt(uint bif) => ((IntPtr*)Files)[bif];
}

public readonly unsafe partial struct CQuickChat_Category
{
    /// <summary>The child category pointers, as many as <see cref="ChildCount"/> says; a child's index is what a click selects.</summary>
    public Span<IntPtr> ChildList => new((void*)Children, ChildCount);
}

public readonly unsafe partial struct CAurBehavior
{
    /// <summary>The dependency pointers, as many as <see cref="DepCount"/> says now; each points at a
    /// <c>SafePointer</c> whose first word is the dependency.</summary>
    public Span<IntPtr> DepList => new((void*)Deps, DepCount);
}

public readonly unsafe partial struct CNWSpellArray
{
    /// <summary>Spell <paramref name="id"/>, or a null view when out of range or unloaded.</summary>
    public CNWSpell SpellAt(int id) => Spells.IsNull || Count <= 0 || (uint)id >= (uint)Count ? default : Spells[id];
}

public readonly unsafe partial struct CNWSpell
{
    /// <summary>The sub-radial spell ids, as many as <see cref="SubRadialSpellCount"/> says; empty when none.</summary>
    public ReadOnlySpan<uint> SubRadialList => SubRadialSpells == IntPtr.Zero ? default : new((void*)SubRadialSpells, SubRadialSpellCount);
}
