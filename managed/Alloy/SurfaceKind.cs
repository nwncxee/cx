using System;

namespace CX.Alloy;

/// <summary>What lit surfaces are beside their base, a bit for each kind (<c>cx_core::alloy::db::kind</c>). A surface is one kind, and
/// so is a pixel; a batch or a frame may hold several. Cloth is the kind of no record: only a stage that sets a sheen per pixel writes
/// it, for a material's own sheen is read off its draw's record.</summary>
[Flags]
internal enum SurfaceKind : byte
{
    None = 0, Cloth = 1, Skin = 2, Strand = 4,
}
