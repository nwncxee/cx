namespace CX.Framework;

/// <summary>Where the fields of a struct lie that Rust reads or writes in place: what an <c>Open</c> tells it, and Rust refuses
/// when it lays them out in another way.</summary>
internal static unsafe class StructPlace
{
    /// <summary>The offset of <paramref name="field"/> in <paramref name="whole"/>.</summary>
    internal static int At(void* whole, void* field) => (int)((byte*)field - (byte*)whole);
}
