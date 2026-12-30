using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>Where a font resource's winning copy lives: loose in <c>override/</c>, in the base game's own data, or in
/// a hak, the module or NWSync.</summary>
public enum FontSource { Loose, Game, Server }

/// <summary>The fonts a scan found, grouped into families by typographic family name and width, and the face a
/// family offers nearest a weight and a style.</summary>
public sealed class FontCatalog
{
    /// <summary>One font: a file, or one font inside a collection at <see cref="Index"/>. <see cref="Weight"/> is its
    /// OS/2 weight, a variable font's default; its weight axis runs <see cref="VarMin"/> to <see cref="VarMax"/>, both 0
    /// for a static font. A resource of the module's content carries its <see cref="Bytes"/>, and its resref as the path.</summary>
    public sealed record Face(string Family, int Weight, bool Italic, int Width, string Path, int Index, int VarMin, int VarMax, byte[]? Bytes = null)
    {
        /// <summary>The image resource a font CX ships is read from; null for any other.</summary>
        public string? Resource { get; init; }
        public bool Variable => VarMax > VarMin;
    }

    /// <summary>A catalog of no fonts.</summary>
    public static readonly FontCatalog Empty = new(new List<Face>(), new Dictionary<string, Face>());

    /// <summary>The fonts CX ships as one <paramref name="family"/>, each named by its image resource and read when first drawn.</summary>
    internal static FontCatalog Shipped(string family, IEnumerable<(string Resource, int Weight, bool Italic)> files)
        => new(files.Select(f => new Face(family, f.Weight, f.Italic, NormalWidth, $"embedded {f.Resource}", 0, 0, 0) { Resource = f.Resource }).ToList(),
               new Dictionary<string, Face>());

    /// <summary>The OS/2 width class of normal letters; any other width is a family of its own.</summary>
    internal const int NormalWidth = 5;
    /// <summary>Words a family's own name uses for a width, kept in a family name that is not normal width.</summary>
    private static readonly string[] WidthWords = { "Condensed", "SemiCondensed", "Narrow", "Compressed", "Expanded", "Extended", "Wide" };
    /// <summary>The OS/2 width classes 1 to 9, named for a family whose name says no width of its own.</summary>
    private static readonly string[] WidthNames = { "", "UltraCondensed", "ExtraCondensed", "Condensed", "SemiCondensed", "", "SemiExpanded", "Expanded", "ExtraExpanded", "UltraExpanded" };
    private static readonly string[] Extensions = { ".ttf", ".otf", ".ttc", ".otc" };

    private readonly List<Face> _faces;
    private readonly Dictionary<string, List<Face>> _families = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<string, Face> _byFullName;

    private FontCatalog(List<Face> faces, Dictionary<string, Face> byFullName, string[]? gameFamilies = null)
    {
        GameFamilies = gameFamilies ?? Array.Empty<string>();
        _faces = faces;
        foreach (Face f in faces)
        {
            if (!_families.TryGetValue(f.Family, out List<Face>? l)) _families[f.Family] = l = new List<Face>();
            l.Add(f);
        }
        _byFullName = byFullName;
        Families = _families.Keys.Order(StringComparer.OrdinalIgnoreCase).ToArray();
    }

    /// <summary>Every family, sorted, each once.</summary>
    public string[] Families { get; }

    /// <summary>The families the base game's own data supplies, sorted: the top of every Typeface list.</summary>
    public string[] GameFamilies { get; }

    /// <summary>True when <paramref name="family"/> is a family of this catalog.</summary>
    public bool Holds(string family) => _families.ContainsKey(family);

    /// <summary>The fonts <paramref name="fcList"/> names (one path per line, fontconfig's own list; null when there is
    /// no fontconfig), else the fonts under <paramref name="dirs"/>; <paramref name="skipped"/> hears each folder it could not
    /// walk. Cold: it opens every font file it finds.</summary>
    public static FontCatalog Scan(string? fcList, IEnumerable<string> dirs, Action<string>? skipped = null)
    {
        var paths = new SortedSet<string>(StringComparer.Ordinal);
        if (fcList != null)
            foreach (string line in fcList.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
                paths.Add(line);
        else
        {
            var opt = new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, MaxRecursionDepth = 8 };
            foreach (string dir in dirs)
            {
                if (dir.Length == 0 || !Directory.Exists(dir)) continue;
                try { foreach (string f in Directory.EnumerateFiles(dir, "*", opt)) paths.Add(f); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { skipped?.Invoke($"{dir} ({ex.GetType().Name})"); }
            }
        }
        var faces = new List<Face>();
        var byFull = new Dictionary<string, Face>(StringComparer.OrdinalIgnoreCase);
        foreach (string p in paths)
        {
            if (!Extensions.Contains(Path.GetExtension(p), StringComparer.OrdinalIgnoreCase)) continue;
            byte[] bytes;
            try { bytes = File.ReadAllBytes(p); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { continue; }
            Add(faces, byFull, p, bytes, keep: false);
        }
        return new FontCatalog(faces, byFull);
    }

    /// <summary>Each drawable font in <paramref name="bytes"/>, read from <paramref name="path"/>, onto the lists; with
    /// <paramref name="keep"/> each face holds the bytes, for a font no file holds.</summary>
    private static void Add(List<Face> faces, Dictionary<string, Face> byFull, string path, byte[] bytes, bool keep)
    {
        if (RustHost.BitmapFontIs(bytes))
        {
            // One face, whatever weight or style is asked; its resref is all the name a bitmap font has.
            string family = RustHost.BitmapFontFamily(Path.GetFileNameWithoutExtension(path));
            faces.Add(new Face(family, FontRegistry.Regular, false, NormalWidth, path, 0, 0, 0, keep ? bytes : null));
            return;
        }
        int count = Sfnt.Count(bytes);
        for (int i = 0; i < count; i++)
            if (Sfnt.Read(bytes, i) is Sfnt.Info info && info.Drawable)
            {
                var face = new Face(FamilyOf(info), info.Weight, info.Italic, info.Width, path, i, info.VarMin, info.VarMax, keep ? bytes : null);
                faces.Add(face);
                if (info.FullName != null) byFull.TryAdd(info.FullName, face);
            }
    }

    /// <summary>The fonts of the game's own data and the loaded module's content, each read from its own bytes (a
    /// <c>.ttf</c>'s, or a bitmap font's as <see cref="RustHost.BitmapFontBuild"/> packed them); a loose override file is
    /// left out, and a family a hak, the module or NWSync supplies draws from that content alone.</summary>
    public static FontCatalog FromContent(IEnumerable<(string ResRef, FontSource Source, byte[] Bytes)> resources)
    {
        var game = new List<Face>();
        var server = new List<Face>();
        var byFull = new Dictionary<string, Face>(StringComparer.OrdinalIgnoreCase);
        var gameFull = new Dictionary<string, Face>(StringComparer.OrdinalIgnoreCase);
        foreach ((string resref, FontSource source, byte[] bytes) in resources)
        {
            if (!RustHost.UiFontSourceAcceptedInContent((byte)source)) continue;
            string path = resref + (RustHost.BitmapFontIs(bytes) ? ".txi" : ".ttf");
            if (source == FontSource.Server) Add(server, byFull, path, bytes, keep: true);
            else if (source == FontSource.Game) Add(game, gameFull, path, bytes, keep: true);
        }
        var served = new HashSet<string>(server.Select(f => f.Family), StringComparer.OrdinalIgnoreCase);
        var faces = new List<Face>(server);
        faces.AddRange(game.Where(f => !served.Contains(f.Family)));
        foreach (var (name, f) in gameFull) byFull.TryAdd(name, f);
        string[] gameFamilies = game.Select(f => f.Family).Distinct(StringComparer.OrdinalIgnoreCase).Order(StringComparer.OrdinalIgnoreCase).ToArray();
        return new FontCatalog(faces, byFull, gameFamilies);
    }

    /// <summary>This catalog laid over <paramref name="under"/>: a family both hold is this one's alone.</summary>
    public FontCatalog Over(FontCatalog under)
    {
        var faces = new List<Face>(_faces);
        faces.AddRange(under._faces.Where(f => !_families.ContainsKey(f.Family)));
        var byFull = new Dictionary<string, Face>(_byFullName, StringComparer.OrdinalIgnoreCase);
        foreach (var (name, f) in under._byFullName) byFull.TryAdd(name, f);
        return new FontCatalog(faces, byFull, GameFamilies);
    }

    /// <summary>The family a font belongs to: its typographic family name (id 16, else 1), plus its width when the
    /// letters are not normal width -- in its own words when its name says one, else the width class's.</summary>
    private static string FamilyOf(Sfnt.Info f)
    {
        string family = f.Typographic ?? f.Family ?? "";
        int normWidth = RustHost.UiFontNormalizeWidthClass(f.Width);
        if (normWidth == NormalWidth) return family;
        string own = f.Family != null && f.Family.StartsWith(family, StringComparison.OrdinalIgnoreCase) ? f.Family[family.Length..] : "";
        string[] kept = own.Split(' ', StringSplitOptions.RemoveEmptyEntries).Where(w => WidthWords.Contains(w, StringComparer.OrdinalIgnoreCase)).ToArray();
        string width = kept.Length > 0 ? string.Join(' ', kept) : WidthNames[normWidth];
        return width.Length == 0 || family.EndsWith(width, StringComparison.OrdinalIgnoreCase) ? family : $"{family} {width}";
    }

    /// <summary>The face <paramref name="family"/> draws <paramref name="weight"/> and <paramref name="italic"/> with,
    /// and the weight it draws at: a variable face at the weight clamped to its axis, else the nearest static weight; an
    /// italic asked of a family with none is its upright letters. Null for a family the catalog does not hold.</summary>
    public (Face Face, int Weight)? Pick(string family, int weight, bool italic)
    {
        if (!_families.TryGetValue(family, out List<Face>? all) || all.Count == 0) return null;
        int n = all.Count;
        Span<int> weights = n <= 64 ? stackalloc int[n] : new int[n];
        Span<byte> italics = n <= 64 ? stackalloc byte[n] : new byte[n];
        Span<int> varMins = n <= 64 ? stackalloc int[n] : new int[n];
        Span<int> varMaxs = n <= 64 ? stackalloc int[n] : new int[n];
        for (int i = 0; i < n; i++)
        {
            Face f = all[i];
            weights[i] = f.Weight;
            italics[i] = f.Italic ? (byte)1 : (byte)0;
            varMins[i] = f.VarMin;
            varMaxs[i] = f.VarMax;
        }
        int idx = RustHost.UiFontPickCatalogFace(weights, italics, varMins, varMaxs, weight, italic, out int resolvedWeight);
        return idx >= 0 && idx < n ? (all[idx], resolvedWeight) : null;
    }

    /// <summary>The face whose full name (name id 4) is <paramref name="fullName"/>, as an older CX stored a typeface.</summary>
    public Face? ByFullName(string fullName) => _byFullName.GetValueOrDefault(fullName);

    /// <summary>The weight of <paramref name="have"/> a web browser draws <paramref name="want"/> at: from 400 to 500 the
    /// weights up to 500 first, then lighter, then heavier; below 400 lighter first; above 500 heavier first.</summary>
    public static int Nearest(IReadOnlyList<int> have, int want)
    {
        int n = have.Count;
        if (n == 0) return want;
        Span<int> buf = n <= 64 ? stackalloc int[n] : new int[n];
        for (int i = 0; i < n; i++) buf[i] = have[i];
        return RustHost.UiFontNearestWeight(buf, want);
    }
}

/// <summary>P/Invoke bindings for the Verus-verified SFNT directory, gvar, and glyf decoders in <c>cxrs</c>.</summary>
internal static unsafe class VarFontNative
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct TableRec { public uint Tag; public int Off, Len; }

    [StructLayout(LayoutKind.Sequential)]
    internal struct CompositePart { public int Flags, Glyph, A1, A2, TransformOff, TransformLen; }

    [StructLayout(LayoutKind.Sequential)]
    internal struct HeaderParams { public ushort NumTables, SearchRange, EntrySelector, RangeShift; }

    [DllImport("cxrs")] internal static extern int cxrs_sfnt_count(byte* b, nuint len);
    [DllImport("cxrs")] internal static extern byte cxrs_sfnt_validate_for_stb(byte* b, nuint len, int index);
    [DllImport("cxrs")] internal static extern uint cxrs_sfnt_stb_refusal(byte* b, nuint len, int index);
    [DllImport("cxrs")] internal static extern byte* cxrs_sfnt_refusal_text(uint code, out nuint len);
    [DllImport("cxrs")] internal static extern int cxrs_sfnt_refusal_glyph(uint code);
    [DllImport("cxrs")] internal static extern byte cxrs_sfnt_validate_untrusted_for_stb(byte* b, nuint len);
    [DllImport("cxrs")] internal static extern long cxrs_sfnt_font_offset(byte* b, nuint len, int index);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_sfnt_tables_new(byte* b, nuint len, int index, out nuint count);
    [DllImport("cxrs")] internal static extern TableRec* cxrs_sfnt_tables_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_sfnt_tables_free(IntPtr v);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_gvar_points_new(byte* b, nuint len, nuint startP, out nuint nextP, out byte isAll, out nuint count);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_gvar_deltas_new(byte* b, nuint len, nuint startP, nuint n, out nuint nextP);
    [DllImport("cxrs")] internal static extern int* cxrs_i32_vec_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_i32_vec_free(IntPtr v);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_glyf_simple_new(byte* b, nuint len, nuint at, int contours, out nuint pts);
    [DllImport("cxrs")] internal static extern int* cxrs_glyf_simple_ends(IntPtr g);
    [DllImport("cxrs")] internal static extern int* cxrs_glyf_simple_xs(IntPtr g);
    [DllImport("cxrs")] internal static extern int* cxrs_glyf_simple_ys(IntPtr g);
    [DllImport("cxrs")] internal static extern byte* cxrs_glyf_simple_on(IntPtr g);
    [DllImport("cxrs")] internal static extern void cxrs_glyf_simple_free(IntPtr g);
    [DllImport("cxrs")] internal static extern IntPtr cxrs_glyf_composite_new(byte* b, nuint len, nuint startP, out nuint count);
    [DllImport("cxrs")] internal static extern CompositePart* cxrs_glyf_composite_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_glyf_composite_free(IntPtr v);
    [DllImport("cxrs")] internal static extern uint cxrs_sfnt_checksum(byte* table, nuint len);
    [DllImport("cxrs")] internal static extern byte cxrs_sfnt_header_params(ushort numTables, out HeaderParams p);
}

/// <summary>What the font list reads from one sfnt font: names, OS/2 weight, width and style, its weight axis, and
/// whether stb_truetype can draw it. Three small reads per table, never the outlines.</summary>
internal static unsafe class Sfnt
{
    /// <summary>One font's facts; <see cref="Drawable"/> is false for a font with neither <c>glyf</c> nor <c>CFF </c>
    /// outlines, such as a CFF2 font, which stb_truetype cannot draw.</summary>
    internal sealed record Info(string? Family, string? Typographic, string? FullName, int Weight, int Width, bool Italic, int VarMin, int VarMax, bool Drawable);

    /// <summary>The weight axis's tag in <c>fvar</c>.</summary>
    internal const string WeightAxis = "wght";

    /// <summary>Maximum font file size accepted before passing to <c>stb_truetype</c> (96 MiB): the player's own installed
    /// fonts, whose CJK collections run to tens of MiB.</summary>
    internal const int MaxFontBytes = 96 * 1024 * 1024;
    /// <summary>Maximum size of a font a server, hak, module or override supplies (16 MiB); the Rust check refuses more too.</summary>
    internal const int MaxUntrustedFontBytes = 16 * 1024 * 1024;

    /// <summary>The fonts in <paramref name="b"/>: a collection's count, 1 for a single font, 0 for anything else.</summary>
    internal static int Count(byte[] b)
    {
        fixed (byte* p = b)
            return VarFontNative.cxrs_sfnt_count(p, (nuint)b.Length);
    }

    /// <summary>Structural SFNT/TTF validation via the Verus-verified Rust reader before handing bytes to
    /// <c>stb_truetype</c> (which takes no buffer length). For a font file on the player's own machine; the caller
    /// starts <c>stb_truetype</c> at <see cref="Offset"/>. Bytes a server can supply go through
    /// <see cref="ValidateUntrustedForStb(byte[])"/>.</summary>
    internal static bool ValidateForStb(byte[]? b, int index = 0)
    {
        if (b == null || b.Length < 12 || b.Length > MaxFontBytes) return false;
        fixed (byte* p = b)
            return VarFontNative.cxrs_sfnt_validate_for_stb(p, (nuint)b.Length, index) != 0;
    }

    /// <summary>Why <see cref="ValidateForStb(byte[], int)"/> refuses the font, or null when it passes: the step that
    /// failed in the Rust reader's own fixed words, and the glyph when the step is about one. No text of the font's.</summary>
    internal static string? RefusalForStb(byte[]? b, int index = 0)
    {
        if (b == null) return "it has no bytes";
        fixed (byte* p = b)
        {
            uint code = VarFontNative.cxrs_sfnt_stb_refusal(p, (nuint)b.Length, index);
            if (code == 0) return null;
            byte* words = VarFontNative.cxrs_sfnt_refusal_text(code, out nuint len);
            string text = System.Text.Encoding.UTF8.GetString(words, (int)len);
            int glyph = VarFontNative.cxrs_sfnt_refusal_glyph(code);
            return glyph < 0 ? text : $"glyph {glyph}: {text}";
        }
    }

    /// <summary>The check for font bytes a hak, the module, NWSync, or a local override can supply:
    /// <see cref="ValidateForStb(byte[], int)"/> narrowed to a single TrueType or OpenType/CFF v1 font at offset 0,
    /// with full CFF structure/CharString validation and glyph budgets. Collections and CFF2 are refused.</summary>
    internal static bool ValidateUntrustedForStb(byte[]? b)
    {
        if (b == null || b.Length < 12 || b.Length > MaxUntrustedFontBytes) return false;
        fixed (byte* p = b)
            return VarFontNative.cxrs_sfnt_validate_untrusted_for_stb(p, (nuint)b.Length) != 0;
    }

    /// <summary>Native-buffer overload of <see cref="ValidateUntrustedForStb(byte[])"/> for engine font hooks.</summary>
    internal static bool ValidateUntrustedForStb(byte* b, int len)
        => b != null && len >= 12 && len <= MaxUntrustedFontBytes
        && VarFontNative.cxrs_sfnt_validate_untrusted_for_stb(b, (nuint)len) != 0;

    /// <summary>Where font <paramref name="index"/> of <paramref name="b"/> starts: its offset table's position.</summary>
    internal static int Offset(byte[] b, int index)
    {
        fixed (byte* p = b)
        {
            long off = VarFontNative.cxrs_sfnt_font_offset(p, (nuint)b.Length, index);
            if (off < 0) throw new ArgumentOutOfRangeException(nameof(index));
            return (int)off;
        }
    }

    /// <summary>Font <paramref name="index"/>'s table directory: each table's tag, offset into the file, and length.</summary>
    internal static Dictionary<string, (int Off, int Len)> Tables(byte[] b, int index)
    {
        IntPtr vec;
        nuint count;
        fixed (byte* p = b)
            vec = VarFontNative.cxrs_sfnt_tables_new(p, (nuint)b.Length, index, out count);
        if (vec == IntPtr.Zero) throw new ArgumentOutOfRangeException(nameof(index));
        try
        {
            var tables = new Dictionary<string, (int, int)>((int)count, StringComparer.Ordinal);
            VarFontNative.TableRec* recs = VarFontNative.cxrs_sfnt_tables_ptr(vec);
            Span<char> tag = stackalloc char[4];
            for (int i = 0; i < (int)count; i++)
            {
                uint t = recs[i].Tag;
                tag[0] = (char)((t >> 24) & 0xFF);
                tag[1] = (char)((t >> 16) & 0xFF);
                tag[2] = (char)((t >> 8) & 0xFF);
                tag[3] = (char)(t & 0xFF);
                tables[new string(tag)] = (recs[i].Off, recs[i].Len);
            }
            return tables;
        }
        finally
        {
            VarFontNative.cxrs_sfnt_tables_free(vec);
        }
    }

    /// <summary>The facts of font <paramref name="index"/> in <paramref name="b"/>, or null when it is no readable font.</summary>
    internal static Info? Read(byte[] b, int index)
    {
        try
        {
            Dictionary<string, (int Off, int Len)> tables = Tables(b, index);
            if (!tables.TryGetValue("name", out var nameTable)) return null;
            int name = nameTable.Off;
            int os2 = tables.TryGetValue("OS/2", out var o) ? o.Off : -1, fvar = tables.TryGetValue("fvar", out var v) ? v.Off : -1;
            bool outlines = tables.ContainsKey("glyf") || tables.ContainsKey("CFF ");
            if (os2 >= 0 && (os2 > b.Length || b.Length - os2 < 64)) return null;
            ReadOnlySpan<byte> os2Span = os2 >= 0 ? b.AsSpan(os2) : default;
            ReadOnlySpan<byte> fvarSpan = fvar >= 0 && fvar <= b.Length ? b.AsSpan(fvar) : default;
            RustSfntMetrics metrics = RustHost.UiFontSfntParseOs2Fvar(os2Span, fvarSpan);
            ReadOnlySpan<byte> t = b.AsSpan(name);
            return new Info(Name(t, 1), Name(t, 16), Name(t, 4), metrics.Weight, metrics.Width, metrics.Italic != 0, metrics.VarMin, metrics.VarMax, outlines);
        }
        catch (ArgumentOutOfRangeException) { return null; }   // a table directory pointing past the file
    }

    /// <summary>Name record <paramref name="id"/>: Windows English first, then any Windows, Unicode, and Mac Roman.</summary>
    internal static string? Name(ReadOnlySpan<byte> t, int id)
    {
        RustNameRecordSpan span = RustHost.UiFontSfntFindNameRecord(t, (ushort)id);
        if (span.Encoding == RustHost.UiFontNameEncNone) return null;
        ReadOnlySpan<byte> bytes = t.Slice((int)span.Off, (int)span.Len);
        string raw = span.Encoding == RustHost.UiFontNameEncUtf16Be
            ? Encoding.BigEndianUnicode.GetString(bytes)
            : Encoding.Latin1.GetString(bytes);
        string name = raw.Trim();
        return string.IsNullOrEmpty(name) || name.Contains('\0') ? null : name;
    }
}
