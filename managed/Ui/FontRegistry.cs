using System.Buffers.Binary;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// The typefaces the UI may ask for by short name: <c>font.&lt;name&gt;=&lt;path&gt;</c> in <c>cx.cfg</c>, plus
/// every font installed on the machine under its full name from the <c>name</c> table. <c>default</c> is the
/// game's own font (<see cref="UseGameFonts"/>), and the embedded DejaVu Sans until the game's content has been read or
/// when it has no such font; <c>font.default=</c> in the file or <c>ui.typeface</c> (<see cref="Bind"/>) rebinds
/// it. A name that fails to load is a logged refusal resolving to the default face, never a missing-text frame.
/// </summary>
public static class FontRegistry
{
    public const string DefaultName = "default";
    /// <summary>The reserved name of the font the game's own chat draws in: <see cref="GameLargeFont"/> while the game's
    /// Large Font option is on, <see cref="GameFont"/> while it is off, and <see cref="DefaultName"/> until the game's content
    /// has been read or when it has neither. Use it at <see cref="StockChatPx"/> to draw as the game's chat does.</summary>
    public const string ChatName = "game chat";
    /// <summary>What the Typeface lists call <see cref="ChatName"/>.</summary>
    public const string ChatLabel = "Game chat font";
    /// <summary>The resrefs of the game's two text fonts: the one its edit boxes, small dialog text and every unnamed font
    /// use, and the one its Large Font option puts on chat and conversations.</summary>
    internal const string GameFont = "fnt_default", GameLargeFont = "fnt_default_hr";
    /// <summary>The family of the fonts CX ships, a choice on every machine: an installed copy wins over them.</summary>
    internal const string ShippedFamily = "DejaVu Sans";
    /// <summary>The weight of regular letters: a font that says no weight is this one.</summary>
    public const int Regular = 400;
    /// <summary>The embedded DejaVuSans under its own reserved name: always loaded, never overridable from the
    /// cfg, because it is the chrome's icon source whatever <c>default</c> is bound to.</summary>
    public const string EmbeddedName = "embedded";
    /// <summary>The system's monospace face, the console's (<see cref="SystemMonospace"/>); <c>font.monospace=</c>
    /// in the cfg overrides it like any declared name.</summary>
    public const string MonospaceName = "monospace";
    private const string EmbeddedResource = "DejaVuSans";
    /// <summary>The built-in DejaVu Sans files CX ships, each with its weight and whether it slants: the family
    /// <see cref="ShippedFamily"/>, and the bold, light and slanted faces of <c>default</c> while no <c>font.default=</c>
    /// line rebinds it, since the game's own font is one upright weight. The first is the embedded regular.</summary>
    private static readonly (string Resource, int Weight, bool Italic)[] BuiltIn =
    {
        (EmbeddedResource, Regular, false), ("DejaVuSans-Bold", 700, false), ("DejaVuSans-ExtraLight", 200, false),
        ("DejaVuSans-Oblique", Regular, true), ("DejaVuSans-BoldOblique", 700, true),
    };
    private const string Prefix = "font.";

    /// <summary>One declared typeface: where it came from and why it was refused, if it was.</summary>
    public sealed class Entry
    {
        public string Name = "", Source = "";
        public byte[]? Bytes;
        public string? Refusal;
        /// <summary>The font's index inside a collection; 0 for a single font.</summary>
        public int Index;
        /// <summary>How the game draws this font; null for a font that is not the game's chat's.</summary>
        internal GameText? Look;
    }

    private static readonly Dictionary<string, Entry> _entries = new(StringComparer.OrdinalIgnoreCase);
    private static bool _loaded;
    private static ExtenderLog? _log;
    /// <summary>What <c>default</c> is bound to while <c>ui.typeface</c> names no other: <see cref="_loadTime"/>, or the game's font.</summary>
    private static Entry? _boot;
    /// <summary>What <c>default</c> was bound to at load: the embedded font or the <c>font.default=</c> file.</summary>
    private static Entry? _loadTime;

    private sealed class GameFontState
    {
        /// <summary>A <c>font.default=</c> line loaded, and wins over the game's font.</summary>
        public bool Declared;
        /// <summary>The game's fonts under their face names, null while the content has none that can be drawn.</summary>
        public Entry? Plain, Large;
        /// <summary>The game's Large Font option, on by default as in the game.</summary>
        public bool LargeOn = true;
        public Entry? Chat => (LargeOn ? Large : Plain) ?? Plain ?? Large;
    }

    private static readonly GameFontState _game = new();
    /// <summary>The fonts CX ships, under every installed font.</summary>
    private static readonly FontCatalog _shippedFonts = FontCatalog.Shipped(ShippedFamily, BuiltIn);
    /// <summary>The installed fonts, scanned once on first ask (or handed in by <see cref="UseCatalog"/>).</summary>
    private static FontCatalog? _catalog;
    private static string[]? _names;
    /// <summary>The fonts a hak, the module or NWSync supply, while that content is loaded.</summary>
    private static FontCatalog _content = FontCatalog.Empty;
    /// <summary><see cref="_content"/> over the installed fonts, made on first ask after either changes.</summary>
    private static FontCatalog? _merged;
    /// <summary>Every Typeface row made, offered the new list whenever the fonts change; a row nothing holds drops out.</summary>
    private static readonly List<WeakReference<Knob<string>>> _lists = new();
    /// <summary>The entries of installed families' faces, by face name; a new catalog drops them.</summary>
    private static readonly Dictionary<string, Entry> _faces = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Each face name once made, so a frame that asks again allocates nothing; a new catalog or declaration drops them.</summary>
    private static readonly Dictionary<(string Family, int Weight, int Style), string> _keys = new();
    /// <summary>Separates a face name's family, weight and style: no family name holds it.</summary>
    private const char KeySep = '|';

    /// <summary>Every declared name, default first.</summary>
    public static IEnumerable<Entry> All { get { lock (_entries) return _entries.Values.OrderBy(e => e.Name != DefaultName).ThenBy(e => e.Name).ToArray(); } }

    private sealed class ScanState
    {
        public Thread? Worker;
        public bool Started;
    }

    private static readonly ScanState _scan = new();

    /// <summary>The <c>ui.typeface</c> choices: <c>default</c>, then <see cref="ChatName"/> once the game's fonts are read, then
    /// the base game's own families, sorted, then every other cfg-declared name and family, sorted; a cfg name shadows a
    /// family of the same name. Rebuilt whenever the fonts change.</summary>
    public static string[] Names
    {
        get
        {
            if (_names != null) return _names;
            var set = new SortedSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach ((string key, string path) in Settings.Prefixed(Prefix))
            {
                string n = key.Substring(Prefix.Length);
                if (n.Length > 0 && !n.Equals(DefaultName, StringComparison.OrdinalIgnoreCase) && !n.Equals(EmbeddedName, StringComparison.OrdinalIgnoreCase)
                    && Resolve(path) != null) set.Add(n);   // a declared file that is not there is no choice
            }
            FontCatalog fonts;
            if (_catalog == null && !SelfCheckGuard.Enabled)
            {
                StartInstalledScan();
                fonts = _content.Over(_shippedFonts);
            }
            else
            {
                fonts = Catalog();
            }
            foreach (string n in fonts.Families) set.Add(n);
            string[] game = fonts.GameFamilies.Where(set.Remove).ToArray();
            string[] first = _game.Chat != null ? [DefaultName, ChatName] : [DefaultName];
            return _names = first.Concat(game).Concat(set).ToArray();
        }
    }

    /// <summary>What the lists call each of <see cref="Names"/>, index-aligned.</summary>
    public static string[] Labels => Array.ConvertAll(Names, LabelOf);

    /// <summary>What a list calls <paramref name="name"/>.</summary>
    public static string LabelOf(string name) => name == ChatName ? ChatLabel : name;

    private static void StartInstalledScan()
    {
        lock (_scan)
        {
            if (_scan.Started || _catalog != null) return;
            _scan.Started = true;
            var t = new Thread(static () =>
            {
                FontCatalog scanned = FontCatalog.Scan(Fontconfig("fc-list", "--format", FcListFormat), FontDirs(), d => _log?.Info($"FontRegistry: {d} not walked"));
                bool updated = false;
                lock (_entries)
                {
                    if (_catalog == null)
                    {
                        _catalog = scanned;
                        Forget();
                        updated = true;
                    }
                }
                if (updated) Offer();
            })
            { Name = "cx-fonts", IsBackground = true };
            _scan.Worker = t;
            t.Start();
        }
    }

    /// <summary>The OS font directories: Linux's fontconfig defaults, Windows' system and per-user folders
    /// (under Proton the process is the Windows build, so it walks the prefix's <c>C:\windows\Fonts</c>).</summary>
    private static IEnumerable<string> FontDirs()
    {
        if (OperatingSystem.IsWindows())
        {
            yield return Environment.GetFolderPath(Environment.SpecialFolder.Fonts);
            yield return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "Windows", "Fonts");
            yield break;
        }
        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        string data = HostEnv.DataHome;
        yield return "/usr/share/fonts";
        yield return "/usr/local/share/fonts";
        yield return Path.Combine(data, "fonts");
        yield return Path.Combine(home, ".fonts");
    }

    /// <summary>The installed fonts, read once, cold, on first ask: every font fontconfig lists, or the font folders
    /// walked where there is no fontconfig (Windows, Proton, a bare Linux).</summary>
    private static FontCatalog Installed()
    {
        if (_catalog != null) return _catalog;
        Thread? worker;
        lock (_scan) worker = _scan.Worker;
        if (worker != null && worker != Thread.CurrentThread) worker.Join();
        return _catalog ??= FontCatalog.Scan(Fontconfig("fc-list", "--format", FcListFormat), FontDirs(), d => _log?.Info($"FontRegistry: {d} not walked"));
    }

    /// <summary>The fonts a name may draw: the loaded module's content laid over the installed fonts, over those CX ships.</summary>
    private static FontCatalog Catalog() => _merged ??= _content.Over(Installed()).Over(_shippedFonts);

    /// <summary>The entry for <paramref name="name"/>: declared, or an installed font read on this first ask
    /// (a read failure is its refusal). Null for a name nobody knows.</summary>
    private static Entry? Find(string name)
    {
        lock (_entries)
        {
            if (name == ChatName || name.StartsWith(ChatName + KeySep, StringComparison.Ordinal)) return ChatEntry(name);
            if (_entries.TryGetValue(name, out Entry? e) || _faces.TryGetValue(name, out e)) return e;
            if (name.Equals(MonospaceName, StringComparison.OrdinalIgnoreCase)) return _entries[MonospaceName] = LoadSystemMonospace();
            if (Settings.Raw(Prefix + name) is string declared && name != EmbeddedName) return _entries[name] = Declared(name, declared);
            if (name.StartsWith(DefaultName + KeySep, StringComparison.Ordinal)) return _faces[name] = Shipped(name, name[(DefaultName.Length + 1)..]);
            if (Face(name) is not (FontCatalog.Face face, int weight)) return null;
            if (face.Resource is string shipped) return _faces[name] = Shipped(name, shipped);
            e = new Entry { Name = name, Source = face.Path, Index = face.Index };
            try { e.Bytes = face.Bytes ?? File.ReadAllBytes(face.Path); } catch (Exception ex) { e.Refusal = ex.GetType().Name; }
            if (e.Bytes != null && face.Variable && weight != face.Weight)
            {
                if (VarFont.Instance(e.Bytes, face.Index, weight) is byte[] inst) { e.Bytes = inst; e.Index = 0; e.Source = $"{face.Path} at {weight}"; }
                else { e.Refusal = $"its weight {weight} could not be made"; e.Bytes = null; }
            }
            _faces[name] = e;
            _log?.Info(e.Refusal == null ? $"FontRegistry: {name} = {e.Source} ({e.Bytes!.Length} bytes)"
                                         : $"FontRegistry: {name} = {e.Source} REFUSED ({e.Refusal}); falls back to {DefaultName}");
            return e;
        }
    }

    /// <summary>The game font behind <see cref="ChatName"/> or one of its two face names; null while the content has none.</summary>
    private static Entry? ChatEntry(string name)
        => name == ChatName ? _game.Chat
         : name == _game.Plain?.Name ? _game.Plain
         : name == _game.Large?.Name ? _game.Large : null;

    /// <summary>The installed face a face name stands for, and the weight it draws at; null for any other name.</summary>
    private static (FontCatalog.Face, int)? Face(string name)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(name);
        if (!RustHost.UiFontParseFaceKey(utf8, out int famLen, out int weight, out bool italic)) return null;
        return Catalog().Pick(Encoding.UTF8.GetString(utf8, 0, famLen), weight, italic);
    }

    /// <summary>Takes the game's two text fonts from the content just read, whatever file won for each resref; null for one
    /// the content lacks or CX cannot draw. <c>default</c> draws <paramref name="plain"/> from the next <see cref="Bind"/> on
    /// unless a <c>font.default=</c> line named a font, and CX's own again when it is null.</summary>
    internal static void UseGameFonts(byte[]? plain, byte[]? large, GameText? plainLook = null, GameText? largeLook = null)
    {
        lock (_entries)
        {
            _game.Plain = GameEntry(GameFont, plain, plainLook);
            _game.Large = GameEntry(GameLargeFont, large, largeLook);
            _boot = plain == null || _game.Declared ? _loadTime
                  : new Entry { Name = DefaultName, Source = $"{GameFont}.ttf, the game's font", Bytes = plain };
            Forget();
        }
        Offer();
    }

    private static Entry? GameEntry(string resref, byte[]? bytes, GameText? look)
        => bytes == null ? null : new Entry { Name = $"{ChatName}{KeySep}{resref}", Source = resref + ".ttf", Bytes = bytes, Look = look };

    /// <summary>How the game draws the font behind <paramref name="name"/>, when it is <see cref="ChatName"/> or one of its two
    /// face names; null for every other font.</summary>
    internal static GameText? LookOf(string name)
    {
        lock (_entries) return ChatEntry(name)?.Look;
    }

    /// <summary>Follows the game's Large Font option. True when <see cref="ChatName"/> now draws another font or size.</summary>
    internal static bool UseLargeChat(bool on)
    {
        lock (_entries)
        {
            if (_game.LargeOn == on) return false;
            _game.LargeOn = on;
            _keys.Clear();
            return _game.Chat != null;
        }
    }

    /// <summary>The size in px at GUI scale 1 the game's own chat draws at, in <see cref="ChatName"/>.</summary>
    public static int StockChatPx => _game.LargeOn ? LargePx : PlainPx;

    /// <summary>The heights the game's chat asks its two fonts at.</summary>
    internal const int LargePx = 16, PlainPx = 14;

    /// <summary>Never draw the font behind the face name <paramref name="name"/> again, which the bake refused: the name falls
    /// back as an unknown one does, and <c>default</c> to the font it was bound to at load.</summary>
    internal static void Refuse(string name)
    {
        const string why = "its glyphs could not be drawn";
        lock (_entries)
        {
            if (name == DefaultName)
            {
                if (_entries.TryGetValue(name, out Entry? now) && ReferenceEquals(now, _boot)) _boot = _loadTime;
                if (_boot != null) _entries[name] = _boot;
                return;
            }
            if (Find(name) is not { Bytes: not null } e) return;
            e.Refusal = why;
            e.Bytes = null;
        }
    }

    /// <summary>Bind <c>default</c> to <paramref name="name"/> (<c>ui.typeface</c>); <c>default</c> itself restores
    /// the game's font, or the load-time binding. False, and nothing moves, for an unknown or refused name.</summary>
    public static bool Bind(string name)
    {
        Entry? e = name.Equals(DefaultName, StringComparison.OrdinalIgnoreCase) ? _boot : Find(name);
        if (e == null || e.Bytes == null || _boot == null) return false;
        lock (_entries)
            _entries[DefaultName] = ReferenceEquals(e, _boot) ? _boot
                                  : new Entry { Name = DefaultName, Source = $"{e.Source} (ui.typeface {e.Name})", Bytes = e.Bytes, Index = e.Index };
        return true;
    }

    /// <summary>Read <c>font.*</c> once (cold) and load every file; the embedded default stands in when unset or refused.</summary>
    public static void Load(ExtenderLog log)
    {
        if (_loaded) return;
        _loaded = true;
        _log = log;
        foreach ((string key, string path) in Settings.Prefixed(Prefix))
        {
            string name = key.Substring(Prefix.Length);
            if (name.Length == 0) continue;
            if (name.Equals(EmbeddedName, StringComparison.OrdinalIgnoreCase)) { log.Info($"FontRegistry: {EmbeddedName} is reserved for the embedded font; {key} ignored"); continue; }
            if (name.Equals(ChatName, StringComparison.OrdinalIgnoreCase)) { log.Info($"FontRegistry: {ChatName} is reserved for the game's font; {key} ignored"); continue; }
            _entries[name] = Declared(name, path);
        }
        var emb = new Entry { Name = EmbeddedName, Source = "embedded " + EmbeddedResource };
        using (Stream? font = typeof(FontRegistry).Assembly.GetManifestResourceStream(EmbeddedResource))
        {
            if (font == null) emb.Refusal = "resource missing from the image";
            else { emb.Bytes = new byte[font.Length]; font.ReadExactly(emb.Bytes); }
        }
        _entries[EmbeddedName] = emb;
        if (!_entries.TryGetValue(DefaultName, out Entry? d) || d.Refusal != null)
        {
            // The default shares the embedded array: Bake tells "default IS the embedded font" by reference.
            var e = new Entry { Name = DefaultName, Source = emb.Source, Bytes = emb.Bytes, Refusal = emb.Refusal };
            if (d != null) { log.Info($"FontRegistry: {DefaultName} override refused ({d.Refusal}); using the embedded font"); e.Source = $"{e.Source} ({d.Source} REFUSED: {d.Refusal})"; }
            _entries[DefaultName] = e;
        }
        else _game.Declared = true;
        _boot = _loadTime = _entries[DefaultName];
    }

    /// <summary>The entry of a font CX ships, read from the image: one of the built-in DejaVu Sans files.</summary>
    private static Entry Shipped(string name, string resource)
    {
        var e = new Entry { Name = name, Source = $"embedded {resource}" };
        if (resource == EmbeddedResource && _entries.TryGetValue(EmbeddedName, out Entry? regular)) { e.Bytes = regular.Bytes; e.Refusal = regular.Refusal; return e; }
        using Stream? s = typeof(FontRegistry).Assembly.GetManifestResourceStream(resource);
        if (s == null) e.Refusal = "resource missing from the image";
        else { e.Bytes = new byte[s.Length]; s.ReadExactly(e.Bytes); }
        return e;
    }

    /// <summary>The entry a <c>font.&lt;name&gt;=&lt;path&gt;</c> line declares: the file read whole, or the reason it was refused.</summary>
    private static Entry Declared(string name, string path)
    {
        var e = new Entry { Name = name, Source = path };
        string? full = Resolve(path);
        if (full == null) e.Refusal = "not found";
        else
        {
            e.Source = full;
            try { e.Bytes = File.ReadAllBytes(full); } catch (Exception ex) { e.Refusal = ex.GetType().Name; }
        }
        _log?.Info(e.Refusal == null ? $"FontRegistry: {name} = {e.Source} ({e.Bytes!.Length} bytes)"
                                     : $"FontRegistry: {name} = {e.Source} REFUSED ({e.Refusal}); falls back to {DefaultName}");
        return e;
    }

    /// <summary>Declares <paramref name="name"/> from bytes the caller read, such as a font the game's own resources hold.
    /// Replaces an earlier declaration of the name.</summary>
    public static void Declare(string name, byte[] bytes, string source)
    {
        lock (_entries) { _entries[name] = new Entry { Name = name, Source = source, Bytes = bytes }; _keys.Clear(); }
        _log?.Info($"FontRegistry: {name} = {source} ({bytes.Length} bytes)");
    }

    /// <summary>Forgets a name <see cref="Declare"/> declared; a self-check's stand-ins leave the player's registry as it was.</summary>
    internal static void Undeclare(string name)
    {
        lock (_entries) { _entries.Remove(name); _keys.Clear(); }
    }

    /// <summary>Bytes for <paramref name="name"/>, or the default's when unknown or refused. Null only when the
    /// embedded default itself is missing from the image.</summary>
    public static byte[]? Bytes(string name)
    {
        if (Find(name) is { Bytes: not null } e) return e.Bytes;
        lock (_entries) return _entries.TryGetValue(DefaultName, out Entry? d) ? d.Bytes : null;
    }

    /// <summary>The name that actually backs <paramref name="name"/>: itself when loaded, else the default.</summary>
    public static string Effective(string name) => Find(name) is { Bytes: not null } e ? e.Name : DefaultName;

    private static readonly string[] WinMonospaceCandidates =
    {
        "CascadiaMono.ttf", "consola.ttf", "cour.ttf", "lucon.ttf",
        "LiberationMono-Regular.ttf", "DejaVuSansMono.ttf",
    };

    private static readonly string[] LinuxMonospaceCandidates =
    {
        "DejaVuSansMono.ttf", "truetype/dejavu/DejaVuSansMono.ttf", "dejavu/DejaVuSansMono.ttf", "TTF/DejaVuSansMono.ttf",
        "LiberationMono-Regular.ttf", "truetype/liberation/LiberationMono-Regular.ttf", "liberation/LiberationMono-Regular.ttf", "TTF/LiberationMono-Regular.ttf",
        "NotoSansMono-Regular.ttf", "truetype/noto/NotoSansMono-Regular.ttf", "noto/NotoSansMono-Regular.ttf",
    };

    /// <summary>The OS's own default monospace file: fontconfig's <c>monospace</c> alias on Linux (with a folder-path
    /// fallback when <c>fc-match</c> is absent or returns a bitmap font), and on Windows/Proton the console hosts'
    /// defaults across both system and per-user font folders. Cold, once on first ask.</summary>
    private static Entry LoadSystemMonospace()
    {
        var e = new Entry { Name = MonospaceName, Source = "system monospace" };
        if (SystemMonospace() is not var (mono, index)) e.Refusal = "none found";
        else
        {
            e.Source = index == 0 ? mono : $"{mono} font {index}";
            e.Index = index;
            try { e.Bytes = File.ReadAllBytes(mono); } catch (Exception ex) { e.Refusal = ex.GetType().Name; }
        }
        _log?.Info(e.Refusal == null ? $"FontRegistry: {MonospaceName} = {e.Source} ({e.Bytes!.Length} bytes)"
                                     : $"FontRegistry: {MonospaceName} REFUSED ({e.Refusal}); falls back to {DefaultName}");
        return e;
    }

    private static (string Path, int Index)? SystemMonospace()
    {
        if (OperatingSystem.IsWindows())
            return FindMonospaceInDirs(FontDirs(), WinMonospaceCandidates);
        if (Fontconfig("fc-match", "-f", FcMatchFormat, "monospace") is string answer && ParseFcMatch(answer) is { } matched)
            return matched;
        return FindMonospaceInDirs(FontDirs(), LinuxMonospaceCandidates);
    }

    /// <summary>First readable, drawable font matching <paramref name="relativeCandidates"/> across <paramref name="dirs"/>.</summary>
    internal static (string Path, int Index)? FindMonospaceInDirs(IEnumerable<string> dirs, string[] relativeCandidates)
    {
        foreach (string dir in dirs)
        {
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) continue;
            foreach (string rel in relativeCandidates)
            {
                string path = Path.Combine(dir, rel);
                if (File.Exists(path) && IsDrawableFont(path, 0)) return (path, 0);
            }
        }
        return null;
    }

    private static bool IsDrawableFont(string path, int index)
    {
        byte[] bytes;
        try { bytes = File.ReadAllBytes(path); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return false; }
        return index >= 0 && index < Sfnt.Count(bytes) && Sfnt.Read(bytes, index) is { Drawable: true };
    }

    /// <summary>fc-match's answer: the file and the font's index in it, so a font inside a collection is found.</summary>
    internal const string FcMatchFormat = "%{file}:%{index}";

    /// <summary>One file per line, every font fontconfig knows.</summary>
    internal const string FcListFormat = "%{file}\\n";

    /// <summary>What a fontconfig tool printed, or null when there is no fontconfig (Windows, Proton, a bare
    /// Linux), it failed, exceeded <see cref="MaxFcChars"/>, or had not exited <see cref="FcWaitMs"/> after its output closed. Cold, once per question.</summary>
    private static string? Fontconfig(string tool, params string[] args)
    {
        if (OperatingSystem.IsWindows()) return null;
        try
        {
            var psi = new System.Diagnostics.ProcessStartInfo(tool) { RedirectStandardOutput = true, UseShellExecute = false };
            foreach (string a in args) psi.ArgumentList.Add(a);
            using var p = System.Diagnostics.Process.Start(psi);
            if (p == null) return null;
            var sb = new System.Text.StringBuilder();
            char[] buf = new char[4096];
            int n;
            while ((n = p.StandardOutput.Read(buf, 0, buf.Length)) > 0)
            {
                if (sb.Length + n > MaxFcChars) { try { p.Kill(); } catch { } return null; }
                sb.Append(buf, 0, n);
            }
            if (!p.WaitForExit(FcWaitMs)) { try { p.Kill(); } catch { } return null; }
            return p.ExitCode == 0 ? sb.ToString() : null;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { return null; }   // no such tool
    }

    /// <summary>How long a fontconfig tool may linger after its output closed before CX walks the font folders itself.</summary>
    private const int FcWaitMs = 5000;
    /// <summary>Generous upper bound on <c>fc-list</c>/<c>fc-match</c> stdout characters (4 MiB).</summary>
    private const int MaxFcChars = 4 * 1024 * 1024;

    /// <summary>A rooted path as given; a relative one beside the extender (the process directory, where nwmain
    /// sits next to the proxy DLL or the <c>.so</c>) and then in the user directory beside <c>cx.cfg</c> -- the
    /// form that survives Proton, where an absolute Linux path names nothing. Null when neither exists.</summary>
    private static string? Resolve(string path)
    {
        if (Path.IsPathRooted(path)) return File.Exists(path) ? path : null;
        string? exe = Path.GetDirectoryName(Environment.ProcessPath);
        if (exe != null && File.Exists(Path.Combine(exe, path))) return Path.GetFullPath(Path.Combine(exe, path));
        string user = EngineLink.ConfigPath(path);
        return File.Exists(user) ? user : null;
    }

    /// <summary>The style rows' values: as UI (an element's row only), upright, italic.</summary>
    public const int StyleAsUi = 0, StyleNormal = 1, StyleItalic = 2;

    /// <summary>Where a face name draws from: the file, the font's index in it, the weight it draws at, and whether it is italic.</summary>
    public readonly record struct Place(string Path, int Index, int Weight, bool Italic);

    /// <summary>Draw the loaded module's fonts from <paramref name="content"/> from now on; the content it replaces comes back.</summary>
    internal static FontCatalog UseContent(FontCatalog content)
    {
        FontCatalog was;
        lock (_entries)
        {
            was = _content;
            _content = content;
            Forget();
        }
        Offer();
        return was;
    }

    /// <summary>Drops every list, face and face name the old fonts made. Under the entries' lock.</summary>
    private static void Forget()
    {
        _merged = null;
        _names = null;
        _faces.Clear();
        _keys.Clear();
    }

    /// <summary>Makes <paramref name="row"/> a Typeface row: an open dropdown of <see cref="Names"/>, offered the new list
    /// whenever the fonts change, that a server may hold only at a listed name.</summary>
    internal static Knob<string> Lists(Knob<string> row)
    {
        row.HoldsListedOnly = true;
        lock (_lists) _lists.Add(new WeakReference<Knob<string>>(row));
        return row;
    }

    /// <summary>Offers <see cref="Names"/> to every Typeface row still alive.</summary>
    private static void Offer()
    {
        string[] names = Names, labels = Array.ConvertAll(names, LabelOf);
        lock (_lists)
        {
            _lists.RemoveAll(w => !w.TryGetTarget(out _));
            foreach (WeakReference<Knob<string>> w in _lists)
                if (w.TryGetTarget(out Knob<string>? k)) k.Offer(names, labels);
        }
    }

    /// <summary>Draw installed fonts from <paramref name="catalog"/> from now on; the catalog it replaces comes back.</summary>
    internal static FontCatalog UseCatalog(FontCatalog catalog)
    {
        FontCatalog was;
        lock (_entries)
        {
            was = Installed();
            _catalog = catalog;
            Forget();
        }
        Offer();
        return was;
    }

    /// <summary>The registry name of <paramref name="family"/> at <paramref name="weight"/> and <paramref name="style"/>: a face
    /// name for an installed family, else <paramref name="family"/> itself -- a declared name, <c>default</c> or a font a hak
    /// supplies is one face, drawn as it is. <see cref="ChatName"/>'s says which of the game's fonts it is, or is
    /// <c>default</c>'s regular face while there is none, so a move of either asks for a new face.</summary>
    public static string FaceKey(string family, int weight, int style)
    {
        lock (_entries)
        {
            if (family == ChatName) return _game.Chat?.Name ?? DefaultName;
            if (_keys.TryGetValue((family, weight, style), out string? key)) return key;
            bool isDefault = family == DefaultName;
            bool declaredOrEntry = !isDefault && (_entries.ContainsKey(family) || Settings.Raw(Prefix + family) != null);
            bool inCatalog = !isDefault && !declaredOrEntry && Catalog().Holds(family);
            byte mode = RustHost.UiFontClassifyFaceKey(isDefault, BuiltInDefault, declaredOrEntry, inCatalog);
            key = mode == RustHost.UiFontFaceKeyBuiltIn ? BuiltInKey(weight, style)
                : mode == RustHost.UiFontFaceKeyPlain ? family
                : $"{family}{KeySep}{weight}{KeySep}{(style == StyleItalic ? 'i' : 'n')}";
            _keys[(family, weight, style)] = key;
            return key;
        }
    }

    /// <summary>True when <paramref name="name"/> is an installed family, or the built-in one, so a weight or a style can pick its face.</summary>
    public static bool IsFamily(string name)
    {
        bool isDefault = name == DefaultName;
        if (isDefault) return RustHost.UiFontIsFamilySelectable(true, BuiltInDefault, false, false);
        if (name == ChatName) return false;
        lock (_entries)
        {
            bool declaredOrEntry = _entries.ContainsKey(name) || Settings.Raw(Prefix + name) != null;
            bool inCatalog = !declaredOrEntry && Catalog().Holds(name);
            return RustHost.UiFontIsFamilySelectable(false, BuiltInDefault, declaredOrEntry, inCatalog);
        }
    }

    /// <summary>True while no <c>font.default=</c> line names a font: <c>default</c>'s other weights and slants are then DejaVu Sans's.</summary>
    private static bool BuiltInDefault => Settings.Raw(Prefix + DefaultName) == null;

    /// <summary>The face of <c>default</c> a weight and style pick: <c>default</c> itself for the regular, else a DejaVu Sans file's name.</summary>
    private static string BuiltInKey(int weight, int style)
    {
        if (!BuiltInDefault) return DefaultName;
        int idx = RustHost.UiFontPickBuiltInFace(weight, style == StyleItalic);
        string resource = BuiltIn[idx].Resource;
        return resource == EmbeddedResource ? DefaultName : $"{DefaultName}{KeySep}{resource}";
    }

    /// <summary>The family a row names: an empty or <c>default</c> typeface follows <c>ui.typeface</c>.</summary>
    public static string UiFamily(string typeface) => typeface.Length == 0 || typeface == DefaultName ? UiKnobs.Typeface.V : typeface;

    /// <summary>The face name of rows set over the UI's: a typeface <see cref="UiFamily"/> resolves, and a weight or style
    /// of 0 that follows <c>ui.weight</c> or <c>ui.style</c>.</summary>
    public static string UiFace(string typeface = "", int weight = 0, int style = 0)
    {
        (int w, int s) = RustHost.UiFontEffectiveWeightStyle(UiKnobs.FontWeight.V, UiKnobs.FontStyle.V, weight, style);
        return FaceKey(UiFamily(typeface), w, s);
    }

    /// <summary><see cref="RunFace"/> over the UI's own rows: a run of text in a card or on the main menu.</summary>
    public static string UiRunFace(int runWeight, int runStyle, bool runSlant, out bool slant)
        => RunFace(UiKnobs.Typeface.V, UiKnobs.FontWeight.V, UiKnobs.FontStyle.V, runWeight, runStyle, runSlant, out slant);

    /// <summary>Where <paramref name="name"/> draws from, an installed family's face or a declared name's file; null for a name nobody knows.</summary>
    public static Place? Where(string name)
    {
        if (Face(name) is (FontCatalog.Face f, int w)) return new Place(f.Path, f.Index, w, f.Italic);
        if (Find(name) is not { Bytes: byte[] b } e) return null;
        Sfnt.Info? info = Sfnt.Read(b, e.Index);
        return new Place(e.Source, e.Index, info?.Weight ?? Regular, info?.Italic ?? false);
    }

    /// <summary>The face a run of text draws with: its own weight and style when it asks (non-zero), else the window's.
    /// <paramref name="slant"/> is true when the run is slanted (<paramref name="runSlant"/>) and the face drawn is upright.</summary>
    public static string RunFace(string family, int weight, int style, int runWeight, int runStyle, bool runSlant, out bool slant)
    {
        (int w, int s) = RustHost.UiFontEffectiveWeightStyle(weight, style, runWeight, runStyle);
        string key = FaceKey(family, w, s);
        slant = RustHost.UiFontNeedsSyntheticSlant(runSlant, Where(key) is { Italic: true });
        return key;
    }

    /// <summary>The family, weight and style an older stored typeface (a font's full name) stands for; null when it names
    /// no installed font, or names a family already.</summary>
    public static (string Family, int Weight, int Style)? Migrate(string stored)
    {
        if (Catalog().Holds(stored) || Catalog().ByFullName(stored) is not FontCatalog.Face f) return null;
        return (f.Family, f.Weight, f.Italic ? StyleItalic : StyleNormal);
    }

    /// <summary>Rewrites an older stored typeface under <paramref name="typefaceKey"/> as its family, and writes its weight and
    /// style under the two keys beside it when the file sets none. Cold; before the rows bind.</summary>
    internal static void MigrateStored(string typefaceKey, string weightKey, string styleKey)
    {
        if (Settings.Raw(typefaceKey) is not string raw || Catalog().Holds(raw) || Migrate(raw) is not var (family, weight, style)) return;
        var sb = new StringBuilder($"{typefaceKey}={family}\n");
        if (Settings.Raw(weightKey) == null) sb.Append($"{weightKey}={weight}\n");
        if (Settings.Raw(styleKey) == null) sb.Append($"{styleKey}={(style == StyleItalic ? "Italic" : "Normal")}\n");
        Settings.Read(sb.ToString());
    }

    /// <summary>The file and the index in it of fontconfig's <c>%{file}:%{index}</c> answer; null for anything else.</summary>
    internal static (string Path, int Index)? ParseFcMatch(string output)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(output);
        if (!RustHost.UiFontParseFcMatch(utf8, out int pathStart, out int pathEnd, out int index)) return null;
        string path = Encoding.UTF8.GetString(utf8, pathStart, pathEnd - pathStart);
        return IsDrawableFont(path, index) ? (path, index) : null;
    }

    /// <summary>The font's index inside a collection that backs <paramref name="name"/>; 0 for a single font or an unknown name.</summary>
    public static int Index(string name) => Find(name) is { Bytes: not null } e ? e.Index : 0;

    /// <summary>What <c>/knobs</c> prints: each name, its source, and its state.</summary>
    public static string Report(Func<string, int> facesOf)
    {
        var sb = new System.Text.StringBuilder("fonts:");
        foreach (Entry e in All)
            sb.Append($"\n  {e.Name} = {e.Source}")
              .Append(e.Refusal == null ? $" ({facesOf(e.Name)} face(s))" : $" REFUSED: {e.Refusal} -> {DefaultName}");
        return sb.ToString();
    }

    /// <summary>Off-device: unknown names fall to the default, a rooted missing path is refused.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Load(log);
        check.Expect(_entries.ContainsKey(DefaultName), "default is always declared");
        check.Expect(Effective("no-such-face") == DefaultName, "an unknown name resolves to the default");
        check.Expect(Resolve("/nonexistent/cx-selfcheck.ttf") == null, "a rooted missing path is refused");
        check.Expect(Bytes("no-such-face") == Bytes(DefaultName), "unknown-name bytes are the default's");
        check.Expect(_entries.ContainsKey(EmbeddedName), "the embedded font is always declared");

        // the name-table read on the embedded DejaVu, the choice list, and the default rebinding.
        if (Bytes(EmbeddedName) is byte[] emb)
            check.Expect(Sfnt.Read(emb, 0)?.FullName == "DejaVu Sans", $"the embedded font's full name reads back ({Sfnt.Read(emb, 0)?.FullName})");
        check.Expect(Sfnt.Count(Encoding.ASCII.GetBytes("not a font, not at all")) == 0, "a non-sfnt file holds no font");
        string[] names = Names;
        check.Expect(names.Length >= 1 && names[0] == DefaultName && names.Distinct(StringComparer.OrdinalIgnoreCase).Count() == names.Length,
          $"the choices start with {DefaultName} and repeat nothing ({names.Length} names, {Catalog().Families.Length} installed families)");
        check.Expect(!names.Contains(EmbeddedName, StringComparer.OrdinalIgnoreCase), "the reserved embedded name is not a choice");
        byte[]? boot = Bytes(DefaultName);
        check.Expect(!Bind("no-such-face"), "binding an unknown name is refused");
        check.Expect(ReferenceEquals(Bytes(DefaultName), boot), "a refused bind leaves the default alone");
        check.Expect(Bind(DefaultName) && ReferenceEquals(Bytes(DefaultName), boot), "binding default keeps the load-time face");
        log.Info(check.Ok ? "FontRegistry.SelfCheck OK" : "FontRegistry.SelfCheck FAILED");
    }
}
