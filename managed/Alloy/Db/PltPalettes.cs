using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

/// <summary>The <b>master palette</b> -- one texture holding every PLT colour, built as <c>AurSetPalette</c>
/// @0x485190 builds it: one buffer of <c>(slot+1)*256</c> rows of <see cref="Width"/> RGBA entries, each palette
/// TGA flipped vertically and copied in at <c>slot &lt;&lt; 18</c>, so <b>a slot owns 256 rows whatever the
/// file's height</b>. A scheme entry is a GLOBAL row, <c>slot*256 + colour</c>, which the game layer computed.</summary>
internal static unsafe class PltPalettes
{
    /// <summary>Palette slots the engine declares, and the rows each one owns -- <c>slot &lt;&lt; 18</c>
    /// bytes at 256 entries of 4 bytes per row.</summary>
    internal const int Slots = 7, RowsPerSlot = 256, Width = 256, Bpp = 4;
    /// <summary>Rows of the whole buffer: <see cref="Slots"/> x <see cref="RowsPerSlot"/>, which is the 1792
    /// <c>ReplaceTexturePLT</c> divides by.</summary>
    internal const int Height = Slots * RowsPerSlot;
    internal const int RowBytes = Width * Bpp;
    /// <summary>The engine's own seven, in slot order. Only the names: whether a layer uses slot 2 or 3 is the
    /// game layer's business, and it tells us by the row it sets.</summary>
    internal static readonly string[] Default =
        { "pal_skin01", "pal_hair01", "pal_armor01", "pal_armor02", "pal_cloth01", "pal_leath01", "pal_tattoo01" };

    /// <summary>The master buffer, RGBA8, row-major, <see cref="Height"/> x <see cref="Width"/>. Zeroed, so
    /// the rows a palette file does not fill (176..255 of each slot, which the engine leaves as whatever
    /// <c>operator new[]</c> gave it) read black here instead of uninitialised heap.</summary>
    private static byte[] _master = Array.Empty<byte>();
    private static readonly bool[] _set = new bool[Slots];
    private static readonly string[] _slotNames = (string[])Default.Clone();
    private static uint _tex;
    private static bool _dirty;
    private static ExtenderLog? _log;
    private static readonly Handles _handles = new();
    private static long _loads, _uploads, _refused;
    private static bool _loudNoRes;

    /// <summary>Texture unit the lit stage reads the master palette on. Past the 0..15 budget for
    /// <c>LocalShadowRaw</c>'s reason -- every unit below is spent in the lit bracket -- and declared with
    /// <c>layout(binding)</c> in <c>cx_plt.glsl</c>, which IS the unit: nothing assigns it by name.</summary>
    internal const uint Unit = TextureSlots.PltPalette;

    internal static bool Ready => _tex != 0;
    /// <summary>The master-palette texture's name, 0 until <see cref="Create"/> has made one. A UI draw
    /// that resolves a PLT itself binds it on a unit of its own rather than through <see cref="Bind"/>.</summary>
    internal static uint Texture => _tex;
    internal static ReadOnlySpan<byte> Master => _master;
    /// <summary>Has any slot been read? False means every PLT in the scene would resolve black, which is the
    /// one state this class must not reach quietly.</summary>
    internal static bool Loaded => _loaded > 0;
    internal static ReadOnlySpan<string> SlotNames => _slotNames;
    private static int _loaded;
    private static bool _loudEmpty;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        if (_master.Length == 0) _master = new byte[Height * RowBytes];
    }

    /// <summary>The game's <c>AurSetPalette</c>: slot <paramref name="slot"/> takes the palette
    /// <paramref name="resref"/>. Game thread; reads the resource synchronously, as the engine does (seven
    /// 180 KiB TGAs at boot). False means the resource is missing, which is loud and counted -- a missing
    /// palette would otherwise be a silently black creature.</summary>
    internal static bool SetPalette(int slot, string resref)
    {
        if ((uint)slot >= Slots)
        {
            _refused++;
            _log?.Always($"PltPalettes: refuses slot {slot} (\"{resref}\") -- the engine declares {Slots}");
            return false;
        }
        _slotNames[slot] = string.IsNullOrEmpty(resref) ? Default[slot] : resref;
        if (_master.Length == 0) _master = new byte[Height * RowBytes];
        if (!ReadTga(resref, out byte[]? rgba, out int w, out int h, out string? why))
        {
            _refused++;
            _log?.Always($"PltPalettes: \"{resref}\" did not load into slot {slot} -- {why}. "
                       + (_set[slot] ? "That slot KEEPS ITS PREVIOUS PALETTE, so its PLT layers show the wrong colours"
                                     : "Every PLT layer whose rows fall in that slot resolves BLACK"));
            return false;
        }
        Compose(_master, slot, rgba!, w, h);
        MarkGraded(slot);
        if (!_set[slot]) _loaded++;
        _set[slot] = true;
        _loads++;
        _dirty = true;
        return true;
    }

    /// <summary>Copy a decoded palette image into <paramref name="master"/> at <paramref name="slot"/>, flipped
    /// vertically -- <c>AurSetPalette</c>'s <c>ImageFlipY</c> then <c>ImageCopy</c> at <c>slot &lt;&lt; 18</c>.
    /// The shipped files are stored bottom-up (TGA descriptor 0x08), so after the flip master row 0 of a slot
    /// is the TOP row of the image. Pure: the off-device check calls it.</summary>
    internal static void Compose(Span<byte> master, int slot, ReadOnlySpan<byte> rgba, int w, int h)
    {
        int baseOff = slot * RowsPerSlot * RowBytes;
        Span<byte> dstSlot = master.Slice(baseOff, RowsPerSlot * RowBytes);
        // The whole slot first: a re-SetPalette with a shorter or narrower file must not leave the previous
        // one's rows behind. (Vanilla does -- ImageCopy is a flat memcpy into a buffer operator new[] never
        // zeroed, and the grow path copies the old contents forward.)
        dstSlot.Clear();
        // ImageCopy is a flat memcpy of w*h*bpp, not a row-by-row blit, so the destination stride IS the
        // source width. Only a 256-wide palette lands on the master's row boundaries, which every shipped
        // one is; a narrower file would shear in the engine exactly as it shears here.
        int rows = Math.Min(h, RowsPerSlot * RowBytes / Math.Max(w * Bpp, 1));
        int rowSrc = w * Bpp;
        for (int y = 0; y < rows; y++)
        {
            int src = (h - 1 - y) * rowSrc;                 // ImageFlipY: master row 0 is the LAST stored row
            int dst = y * rowSrc;
            if (dst + rowSrc > dstSlot.Length) break;
            rgba.Slice(src, rowSrc).CopyTo(dstSlot.Slice(dst, rowSrc));
        }
    }

    /// <summary>The engine's <c>AurCreatePaletteTexture</c>: one texture out of the buffer. Called again
    /// whenever a slot changed; the old name is dropped, because a bindless-handled texture is immutable and
    /// Alloy's samplers read this one by unit, not by handle.</summary>
    internal static void Create()
    {
        if (!_dirty && _tex != 0) return;
        if (_master.Length == 0) return;
        if (_loaded == 0)
        {
            if (!_loudEmpty)
            {
                _loudEmpty = true;
                _log?.Always("PltPalettes: asked to upload a master palette with NO slot loaded -- every PLT "
                           + "would resolve black. Refusing; PltPalettes.LoadDefaults has not run or every "
                           + "palette resource was missing (its own lines say which)");
            }
            return;
        }
        // Vulkan sends the bytes through Sent; the name is the identity a GUI draw names the palette by
        if (_tex == 0) _tex = VkTextures.NewName();
        _dirty = false;
        _uploads++;
    }

    /// <summary>The master palette as last sent, RGBA8 <see cref="Width"/> x <see cref="Height"/>, and how many sends
    /// there have been: a second backend re-sends it when the count moves.</summary>
    internal static ReadOnlySpan<byte> Sent => _tex != 0 ? _master : default;

    /// <inheritdoc cref="Sent"/>
    internal static long Sends => _uploads;

    /// <summary>Bind the master palette for a pass that resolves PLTs: the Vulkan frame binds its own.</summary>
    internal static void Bind() { }

    /// <summary>Load the engine's seven defaults. Alloy mode calls this where the engine's own init does.
    /// Resource reads only -- the upload is <see cref="Create"/>'s, in Alloy's bracket, because a GL call
    /// from the game thread's context is not this class's to make.</summary>
    internal static void LoadDefaults()
    {
        for (int s = 0; s < Slots; s++) SetPalette(s, Default[s]);
        if (_loaded == 0 && !_loudEmpty)
        {
            _loudEmpty = true;
            _log?.Always("PltPalettes: not one of the seven palettes loaded -- every PLT resolves BLACK. The "
                       + "per-slot lines above say why");
        }
    }

    /// <summary>Bitmask (bits 0..<see cref="Slots"/>-1) of slots whose active resref appears in
    /// <paramref name="changedTex"/>, or all slots when <paramref name="all"/> is true.</summary>
    internal static int MatchingSlotsMask(IReadOnlyCollection<string>? changedTex, bool all, ReadOnlySpan<string> slotNames)
    {
        int n = Math.Min(Slots, slotNames.Length);
        if (all) return (1 << n) - 1;
        if (changedTex == null || changedTex.Count == 0) return 0;
        int mask = 0;
        bool fastIgnoreCase = changedTex is HashSet<string> hs && ReferenceEquals(hs.Comparer, StringComparer.OrdinalIgnoreCase);
        for (int s = 0; s < n; s++)
        {
            string name = slotNames[s];
            if (string.IsNullOrEmpty(name)) continue;
            if (fastIgnoreCase)
            {
                if (((HashSet<string>)changedTex).Contains(name)) mask |= 1 << s;
                continue;
            }
            foreach (string c in changedTex)
            {
                if (string.Equals(c, name, StringComparison.OrdinalIgnoreCase))
                {
                    mask |= 1 << s;
                    break;
                }
            }
        }
        return mask;
    }

    /// <summary>Re-read every loaded palette slot affected by a live mod/dev reload (<paramref name="changedTex"/>,
    /// or all slots when <paramref name="all"/> is true). The next Alloy frame uploads the updated master palette
    /// to the GPU and reclassifies graded PLT rows.</summary>
    internal static int ReloadMatching(IReadOnlyCollection<string>? changedTex, bool all)
    {
        if (!Loaded) return 0;
        int mask = MatchingSlotsMask(changedTex, all, _slotNames);
        if (mask == 0) return 0;
        int reloaded = 0;
        for (int s = 0; s < Slots; s++)
            if ((mask & (1 << s)) != 0 && SetPalette(s, _slotNames[s]))
                reloaded++;
        return reloaded;
    }

    /// <summary>Is master row <paramref name="row"/> graded, any shade's alpha between the 0.2 cut and solid? Where the
    /// palette alpha is coverage (a gob with no env map) a part wearing one blends, as vanilla's does.</summary>
    internal static ReadOnlySpan<bool> GradedRows => _graded;
    private static readonly bool[] _graded = new bool[Height];

    /// <summary>Palette loads so far: <see cref="GradedRows"/> changes only when this does.</summary>
    internal static long Loads => _loads;

    /// <summary>Does one RGBA8 master row hold a shade the 0.2 cut keeps and the split's 0.99 solid test does not, an
    /// alpha of 52..252?</summary>
    internal static bool GradedRow(ReadOnlySpan<byte> rgba)
    {
        for (int x = AlphaByte; x < rgba.Length; x += Bpp)
            if (rgba[x] is > CutAlpha and < SolidAlpha) return true;
        return false;
    }
    private const int AlphaByte = 3;
    private const byte CutAlpha = 51, SolidAlpha = 253;

    private static void MarkGraded(int slot)
    {
        for (int r = slot * RowsPerSlot; r < (slot + 1) * RowsPerSlot; r++)
            _graded[r] = GradedRow(_master.AsSpan(r * RowBytes, RowBytes));
    }

    internal static void ContextLost() { _tex = 0; _dirty = true; }

    /// <summary>One palette TGA, decoded to RGBA8 in memory order (the engine's own TGA read swaps R and B,
    /// which <see cref="RasterReader.PrepareTga"/> reproduces). Game thread.</summary>
    private static bool ReadTga(string resref, out byte[]? rgba, out int w, out int h, out string? why)
    {
        rgba = null; w = h = 0;
        if (!ResLocate.Ready && !ResLocate.Attach(out why))
        {
            why ??= "the resource manager is not attached";
            if (!_loudNoRes)
            {
                _loudNoRes = true;
                _log?.Always($"PltPalettes: the resource manager is not attached ({why}) -- no palette can be "
                           + "read, so every PLT layer resolves BLACK until it is");
            }
            return false;
        }
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        TexRegistry.ResRef(resref, name);
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        TexLocation loc;
        fixed (byte* p = name)
        {
            if (!ResLocate.Find(p, PaletteResType, out IntPtr table, out IntPtr entry))
            { why = "no TGA of that name in the resource tables"; return false; }
            if (!ResLocate.Locate(table, entry, resId, out loc, out why, out ResLocate.Source src, allowResident: true))
            { why ??= $"the resource is {src}"; return false; }
        }
        if (loc.Kind != KindNwSync)
        {
            if (!_handles.Read(loc, out ReadOnlySpan<byte> raw, out why)) return false;
            return Decode(raw, out why, out rgba, out w, out h);
        }
        // a server's palette override lives in the NWSync store, not a file: Path is the bare resref there
        Span<byte> key = stackalloc byte[loc.Path.Length];
        System.Text.Encoding.ASCII.GetBytes(loc.Path, key);
        if (!NwSyncReader.TryRead(key, loc.ResType, out byte* data, out int size))
        { why = "NWSync has no row for it (counted on the nwsync note)"; return false; }
        try
        {
            if (!Decode(new ReadOnlySpan<byte>(data, size), out why, out rgba, out w, out h)) return false;
            _log?.Always($"PltPalettes: \"{resref}\" read from NWSync ({w}x{h}) -- the server's own palette");
            return true;
        }
        finally { NativeMemory.Free(data); }
    }

    /// <summary>A palette TGA's bytes as RGBA8, or false with <paramref name="why"/> set.</summary>
    private static bool Decode(ReadOnlySpan<byte> raw, out string? why, out byte[]? rgba, out int w, out int h)
    {
        rgba = null; w = h = 0;
        byte* px = RasterReader.PrepareTga(raw, out RasterReader.Raster r, out why);
        if (px == null) return false;
        try
        {
            if (r.Px != Bpp) { why = $"{r.Px} bytes/pixel, not {Bpp} -- a palette must carry alpha"; return false; }
            w = r.W; h = r.H;
            rgba = new byte[r.Bytes];
            new ReadOnlySpan<byte>(px, r.Bytes).CopyTo(rgba);
            return true;
        }
        finally { NativeMemory.Free(px); }
    }

    private const ushort PaletteResType = 3;   // not-an-offset: restype id (TGA)

    internal static string Note()
    {
        int set = 0;
        for (int s = 0; s < Slots; s++) if (_set[s]) set++;
        return $"pltpal: {set}/{Slots} slots ({_loads} loads, {_uploads} uploads"
             + (_refused == 0 ? "" : $", {_refused} REFUSED") + $"), master {Width}x{Height}"
             + (_tex == 0 ? " NOT UPLOADED" : "");
    }
}
