using System;
using System.IO;
using System.Threading;
using CX.Framework;
using CX.Alloy.Db;
using CX.Ui;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy;

/// <summary>The look the player builds on photo mode's Color tab, drawn in place of the LUT the frame would have, and the
/// LUT files a player saves while the game runs. The look itself is Rust's (<c>cx_host::services::alloy::color_look</c>).</summary>
internal static unsafe partial class LutPass
{
    /// <summary>What the frame draws: the resolved LUT, the player's look, or the picture with no LUT to compare with.</summary>
    internal enum LookShown : byte { Off, Look, Plain }

    private sealed class LutLookState { public LookShown Show; }
    private static readonly LutLookState _look = new();

    /// <summary>Called each frame photo mode is on, and once with <see cref="LookShown.Off"/> as it ends.</summary>
    internal static void ShowLook(LookShown show) => _look.Show = show;

    /// <summary>The LUT normal play draws now, whatever photo mode shows.</summary>
    internal static LutTarget InPlay => Volatile.Read(ref _cpu.Published);

    /// <summary>Whether a LUT can reach the screen this session.</summary>
    internal static bool Works => PostChain.Configured && !PostChain.Failed;

    /// <summary>The look's terms in place of <paramref name="f"/>'s while photo mode shows it. A change shows at once: the fade
    /// is for walking from area to area.</summary>
    private static void TakeLook(ref RustAlloyLutFrame f)
    {
        if (_look.Show != LookShown.Off)
        {
            f.Want = _look.Show == LookShown.Look ? RustHost.cxrs_color_bake() : 0;
            f.Strength = Lut.Strength.V;
            f.Fade = 0f;
        }
        // photo mode's own strength over any LUT, keyed on its timeline: a fade would trail behind it
        float look = Lut.Strength.Enforced ? 1f : PhotoPicture.Look;
        if (look >= 1f) return;
        f.Strength *= look;
        f.Fade = 0f;
    }

    /// <summary>Drops what is kept of LUT <paramref name="resref"/>: its file was saved over or deleted.</summary>
    internal static void Forget(string resref)
    {
        LutCpuState s = _cpu;
        if (s.Cache.Remove(resref, out CpuCacheEntry? gone))
        {
            s.CacheOrder.Remove(resref);
            if (gone.Cube != null) RustHost.cxrs_alloy_lut_drop(gone.Cube.Id);
        }
        s.LoggedErrors.Remove(resref);
        s.Dirty = true;
    }

    /// <summary>LUT <paramref name="resref"/>'s bytes as the game would load it, and whether they are a TGA's; null when there is
    /// none. Game thread, cold.</summary>
    internal static byte[]? ReadAsset(string resref, out bool tga)
    {
        tga = false;
        byte[]? txt = OwnFile(resref) ?? TexRegistry.ReadResourceBytes(resref, ResTypes.Txt, out _);
        if (txt != null && txt.AsSpan().IndexOf("LUT_3D_SIZE"u8) >= 0) return txt;
        tga = true;
        return TexRegistry.ReadResourceBytes(resref, ResTypes.Tga, out _);
    }

    /// <summary><c>override/</c>'s <c>.cube</c> of that name, read from disk: the engine lists the folder once, at startup, so
    /// it does not find a file saved since, nor the new length of one saved over. Null when another file of the name comes
    /// first, which wins as it does in the engine.</summary>
    private static byte[]? OwnFile(string resref)
        => PaletteShare.OverrideDir() is { } dir && !Shadowed(resref, dir) ? RustHost.ColorReadFile(dir, resref) : null;

    /// <summary>The game finds another <c>.txt</c> of that name before <c>override/</c>'s: the module's, a hak's, NWSync's, or
    /// one in a loose folder that outranks it (<c>development/</c>).</summary>
    internal static bool Shadowed(string resref) => PaletteShare.OverrideDir() is { } dir && Shadowed(resref, dir);

    private static bool Shadowed(string resref, string dir)
    {
        if (ResLocate.WinningKind(resref, ResTypes.Txt) == 0) return false;
        byte* name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        for (int i = 0; i <= ShaderResource.ResRefBytes; i++) name[i] = i < resref.Length ? (byte)resref[i] : (byte)0;
        uint* id = stackalloc uint[ResLocate.ResIdWords];
        return !ResLocate.Find(name, ResTypes.Txt, out IntPtr table, out IntPtr entry)
            || !ResLocate.Locate(table, entry, id, out TexLocation at, out _, out _, allowResident: true)
            || at.Kind != KindLoose || !SameFolder(Path.GetDirectoryName(at.Path), dir);
    }

    /// <summary>Two spellings of one folder: <c>.</c>, doubled or trailing separators, and on Windows the letters' case.</summary>
    internal static bool SameFolder(string? a, string b)
        => a != null && string.Equals(Path.TrimEndingDirectorySeparator(Path.GetFullPath(a)), Path.TrimEndingDirectorySeparator(Path.GetFullPath(b)),
                                      OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal);

}
