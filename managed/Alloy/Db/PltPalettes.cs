using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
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
    internal const int RowBytes = Width * Bpp, MasterBytes = Height * RowBytes;
    /// <summary>The engine's own seven, in slot order. Only the names: whether a layer uses slot 2 or 3 is the
    /// game layer's business, and it tells us by the row it sets.</summary>
    internal static readonly string[] Default =
        { "pal_skin01", "pal_hair01", "pal_armor01", "pal_armor02", "pal_cloth01", "pal_leath01", "pal_tattoo01" };

    /// <summary>The master buffer and what is known of it, Rust's (<c>cx_alloy::tex_device::palette</c>): one address for good.
    /// Zeroed, so the rows a palette file does not fill (176..255 of each slot, which the engine leaves as whatever
    /// <c>operator new[]</c> gave it) read black here instead of uninitialised heap.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Table
    {
        public fixed byte Master[MasterBytes];
        public fixed bool Graded[Height];
        public fixed bool Set[Slots];
        private byte _dirty;
        public int Loaded;
        public uint Name;
        public long Loads, Sends;
    }

    [DllImport("cxrs")] private static extern Table* cxrs_tex_palette_table();
    [DllImport("cxrs")] private static extern void cxrs_tex_palette_fill(int slot, byte* rgba, nuint len, int w, int h);
    [DllImport("cxrs")] private static extern byte cxrs_tex_palette_make();
    [DllImport("cxrs")] private static extern void cxrs_tex_palette_lost();

    private static readonly Table* _t = cxrs_tex_palette_table();
    private static readonly string[] _slotNames = (string[])Default.Clone();
    private static ExtenderLog? _log;
    private static readonly Handles _handles = new();
    private static long _refused;
    private static bool _loudNoRes;

    /// <summary>The master-palette texture's name, 0 until <see cref="Create"/> has made one. A pass
    /// that resolves a PLT binds it itself.</summary>
    internal static uint Texture => _t->Name;
    internal static ReadOnlySpan<byte> Master => Native.Bytes((nint)_t->Master, MasterBytes);
    /// <summary>Has any slot been read? False means every PLT in the scene would resolve black, which is the
    /// one state this class must not reach quietly.</summary>
    internal static bool Loaded => _t->Loaded > 0;
    private static bool _loudEmpty;

    internal static void Attach(ExtenderLog log) => _log = log;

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
        if (!ReadTga(resref, out byte[]? rgba, out int w, out int h, out string? why))
        {
            _refused++;
            _log?.Always($"PltPalettes: \"{resref}\" did not load into slot {slot} -- {why}. "
                       + (_t->Set[slot] ? "That slot KEEPS ITS PREVIOUS PALETTE, so its PLT layers show the wrong colours"
                                     : "Every PLT layer whose rows fall in that slot resolves BLACK"));
            return false;
        }
        fixed (byte* p = rgba) cxrs_tex_palette_fill(slot, p, (nuint)rgba!.Length, w, h);
        return true;
    }

    /// <summary>Copy a decoded palette image into <paramref name="master"/> at <paramref name="slot"/>, flipped
    /// vertically -- <c>AurSetPalette</c>'s <c>ImageFlipY</c> then <c>ImageCopy</c> at <c>slot &lt;&lt; 18</c>.
    /// The shipped files are stored bottom-up (TGA descriptor 0x08), so after the flip master row 0 of a slot
    /// is the TOP row of the image. Pure: the off-device check calls it.</summary>
    internal static void Compose(Span<byte> master, int slot, ReadOnlySpan<byte> rgba, int w, int h)
    {
        RustHost.P18SaPltComposeSlot(master, slot, rgba, w, h);
    }

    /// <summary>The engine's <c>AurCreatePaletteTexture</c>: one texture out of the buffer. Called again
    /// whenever a slot changed; the old name is dropped, because a bindless-handled texture is immutable and
    /// Alloy's samplers read this one by unit, not by handle.</summary>
    internal static void Create()
    {
        if (cxrs_tex_palette_make() != 0 || _loudEmpty) return;
        _loudEmpty = true;
        _log?.Always("PltPalettes: asked to upload a master palette with NO slot loaded -- every PLT "
                   + "would resolve black. Refusing; PltPalettes.LoadDefaults has not run or every "
                   + "palette resource was missing (its own lines say which)");
    }

    /// <summary>A Vulkan copy of the master palette: its image, the send it holds and the send refused last
    /// (-1 none), and the device frame the refused one is tried again at.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct VkCopy()
    {
        internal ImageId Image;
        internal long Sends = -1, Refused = -1, RetryAt;
    }

    /// <summary>Bring <paramref name="copy"/> up to the master palette. Costs one compare while it is.</summary>
    internal static void SendVk(VkBackend vk, ref VkCopy copy, string label)
    {
        if (_t->Sends != copy.Sends && _t->Name != 0) VkTextures.SendPalette(vk, ref copy, label, default, 0);
    }

    /// <summary>Send <paramref name="rgba"/>, send number <paramref name="sends"/>, into <paramref name="copy"/>. Refused
    /// (the device logged why), the copy keeps the colours it had and the send is tried again a move-back period on; a
    /// newer one waits for nothing. A check's own; <see cref="SendVk(VkBackend, ref VkCopy, string)"/> sends the palette.</summary>
    internal static void SendVk(VkBackend vk, ref VkCopy copy, string label, ReadOnlySpan<byte> rgba, long sends)
        => VkTextures.SendPalette(vk, ref copy, label, rgba, sends);

    /// <summary>Load the engine's seven defaults. Alloy mode calls this where the engine's own init does.
    /// Resource reads only -- the upload is <see cref="Create"/>'s, in Alloy's bracket, because a GL call
    /// from the game thread's context is not this class's to make.</summary>
    internal static void LoadDefaults()
    {
        for (int s = 0; s < Slots; s++) SetPalette(s, Default[s]);
        if (!Loaded && !_loudEmpty)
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
    internal static ReadOnlySpan<bool> GradedRows => MemoryMarshal.Cast<byte, bool>(Native.Bytes((nint)_t->Graded, Height));

    /// <summary>Palette loads so far: <see cref="GradedRows"/> changes only when this does.</summary>
    internal static long Loads => _t->Loads;

    /// <summary>Does one RGBA8 master row hold a shade the 0.2 cut keeps and the split's 0.99 solid test does not, an
    /// alpha of 52..252?</summary>
    internal static bool GradedRow(ReadOnlySpan<byte> rgba) => RustHost.P18SaPltRowIsGraded(rgba);

    internal static void ContextLost() => cxrs_tex_palette_lost();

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
        for (int s = 0; s < Slots; s++) if (_t->Set[s]) set++;
        return $"pltpal: {set}/{Slots} slots ({_t->Loads} loads, {_t->Sends} uploads"
             + (_refused == 0 ? "" : $", {_refused} REFUSED") + $"), master {Width}x{Height}"
             + (_t->Name == 0 ? " NOT UPLOADED" : "");
    }
}
