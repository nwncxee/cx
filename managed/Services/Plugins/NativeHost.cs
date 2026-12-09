using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>The table sdk/cx_plugin.h calls <c>CxHost</c>, member for member: a native plugin reaches CX through it
/// and nothing else.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxHostTable
{
    public uint Abi, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, void> Log;
    public delegate* unmanaged[Cdecl]<int, byte*, int, delegate* unmanaged[Cdecl]<void*, void*, int>, void*, int> On;
    public delegate* unmanaged[Cdecl]<int, byte*, int> PointDeclare;
    public delegate* unmanaged[Cdecl]<int, void*, int> PointFire;
    public delegate* unmanaged[Cdecl]<int, void*, int> PointAfter;
    public delegate* unmanaged[Cdecl]<byte*, void*> EngineSymbol;
    public delegate* unmanaged[Cdecl]<int, byte*, void*, int, void**> EngineHook;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int, int, byte*, int> KnobToggle;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, float, float, float, float, int, byte*, int> KnobSlider;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int, int, int, int, byte*, int> KnobInt;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int*, byte**, int, int, int, byte*, int> KnobChoice;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, byte*, int, byte*, int> KnobText;
    public delegate* unmanaged[Cdecl]<int, int> KnobGetBool;
    public delegate* unmanaged[Cdecl]<int, float> KnobGetFloat;
    public delegate* unmanaged[Cdecl]<int, int> KnobGetInt;
    public delegate* unmanaged[Cdecl]<int, byte*, int, int> KnobGetText;
    public delegate* unmanaged[Cdecl]<int, delegate* unmanaged[Cdecl]<void*, int, void>, void*, int> KnobOnChange;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, delegate* unmanaged[Cdecl]<void*, byte*, byte*, int, void>, void*, int> Command;
    public delegate* unmanaged[Cdecl]<int, byte*, uint, void*> Service;
}

/// <summary>Native plugins (ADR 0900): loads each vouched library the player switched on, hands it the
/// <see cref="CxHostTable"/>, and keeps what it declared. A plugin registers only inside its <c>cx_plugin_init</c>;
/// after the last init the hook points close and the engine hooks commit with the rest of CX's.</summary>
internal static unsafe class NativeHost
{
    /// <summary>sdk/cx_plugin.h <c>CX_PLUGIN_ABI</c>.</summary>
    internal const uint Abi = 1;
    /// <summary>The one export a plugin defines.</summary>
    internal const string InitExport = "cx_plugin_init";
    /// <summary>A knob tier's flag bit (sdk/cx_plugin.h <c>CX_KNOB_PER_SERVER</c>): the row keeps a value per server.</summary>
    internal const int PerServerFlag = 0x100;  // not-an-offset: plugin ABI flag bits
    /// <summary>A knob tier's flag bit (sdk/cx_plugin.h <c>CX_KNOB_SERVER</c>): a server may hold the row through cx_policy.</summary>
    internal const int ServerHoldFlag = 0x200;  // not-an-offset: plugin ABI flag bits
    /// <summary>The most bytes a plugin library may weigh.</summary>
    internal const int MaxLibraryBytes = 64 * 1024 * 1024;
    /// <summary>The most bytes one helper file may weigh (an inference model can be large).</summary>
    internal const int MaxHelperBytes = 256 * 1024 * 1024;
    /// <summary>Where the checked copies of plugin libraries are loaded from, under the OS temp folder.</summary>
    internal const string CopyFolder = "cx-plugins";
    /// <summary>The per-server value list's key suffix and its separators: <c>addr=value;addr=value</c>.</summary>
    private const string ServersSuffix = "srv";
    private const char PairSep = ';', ValueSep = '=';
    /// <summary>Under the area-loaded hooks already chained (TexStream -10, Weather -20): the stock work is done.</summary>
    private const int AreaPriority = -30;

    /// <summary>One loaded plugin: its id, its settings group and what became of it.</summary>
    private sealed class Loaded
    {
        public required string Id;
        public required KnobGroup Group;
        public string Status = "";
    }

    /// <summary>One knob a plugin declared, by its handle; a per-server one carries its hidden value list.</summary>
    private sealed class PluginKnob
    {
        public required Knob Knob;
        public Knob<string>? Servers;
        public string Default = "";
    }

    private sealed class NativeHostState
    {
        public readonly List<Loaded> Plugins = [];
        public readonly List<PluginKnob> Knobs = [];
        public HookService? Hooks;
        public ExtenderLog? Log;
        /// <summary>The plugin whose init is running, or -1: only it may register.</summary>
        public int Initializing = -1;
        public CxHostTable* Table;
        public string Server = "";
        public bool Swapping;
        public IntPtr ServerUtf8;
        public SendAreaLoadedFn* AreaSlot;
    }

    private static readonly NativeHostState _s = new();

    /// <summary>A line per native plugin for the Plugins menu and <c>/plugins</c>.</summary>
    internal static IEnumerable<string> Report() => _s.Plugins.Select(p => $"{p.Id}: {p.Status}");

    /// <summary>Loads <paramref name="p"/> when its row is on; its settings group exists either way, so the player can
    /// switch it on. Writes what happened to <paramref name="report"/>.</summary>
    internal static void Start(LoadedPlugin p, KnobGroup group, HookService hooks, ExtenderLog log, List<string> report)
    {
        _s.Hooks = hooks;
        _s.Log = log;
        var loaded = new Loaded { Id = p.Manifest.Id, Group = group };
        int self = _s.Plugins.Count;
        _s.Plugins.Add(loaded);
        if (!group.Master!.Boot) { loaded.Status = "off (switch it on, then restart)"; return; }
        if (p.Library == null) { loaded.Status = "refused -- no library"; return; }
        string? path = CheckedCopy(p, out string why);
        if (path == null) { loaded.Status = "refused -- " + why; report.Add($"{p.Manifest.Id}: {loaded.Status}"); return; }
        if (!NativeLibrary.TryLoad(path, out IntPtr lib)) { loaded.Status = "failed -- the library does not load on this system"; report.Add($"{p.Manifest.Id}: {loaded.Status}"); return; }
        if (!NativeLibrary.TryGetExport(lib, InitExport, out IntPtr init))
        { loaded.Status = $"failed -- no {InitExport} export"; report.Add($"{p.Manifest.Id}: {loaded.Status}"); return; }
        _s.Initializing = self;
        int rc;
        try { rc = ((delegate* unmanaged[Cdecl]<CxHostTable*, int, int>)init)(Table(), self); }
        finally { _s.Initializing = -1; }
        loaded.Status = rc == 0 ? $"loaded, {p.Vouch}" : $"failed -- its init returned {rc}";
        report.Add($"{p.Manifest.Id}: {loaded.Status}");
    }

    /// <summary>After every plugin's init: closes the hook points and wires the built-in seams to the frame and to
    /// area loads. Nothing is wired when no plugin loaded.</summary>
    internal static void Finish(HookService hooks, ExtenderLog log)
    {
        HookPoints.Close();
        if (!_s.Plugins.Any(p => p.Status.StartsWith("loaded", StringComparison.Ordinal))) return;
        HookPoints.RegisterFrames(log);
        _s.AreaSlot = hooks.ChainSendAreaLoaded(&OnAreaLoaded, AreaPriority);
    }

    /// <summary>The library and its helpers written under their own names into a folder named by the hash of all
    /// their bytes, and the library's path there: CX loads the bytes it checked, never the plugin folder's files,
    /// which could change after the check, and a helper the library loads from beside itself is the checked one.</summary>
    private static string? CheckedCopy(LoadedPlugin p, out string why)
    {
        string[] names = [p.Manifest.Library, .. p.Manifest.Helpers ?? []];
        byte[][] files = [p.Library!, .. p.Helpers ?? []];
        try
        {
            var all = new System.IO.MemoryStream();
            for (int i = 0; i < files.Length; i++)
            {
                all.Write(System.Text.Encoding.ASCII.GetBytes(names[i] + "\n"));
                all.Write(Sha256.HashData(files[i]));
            }
            string hash = Convert.ToHexString(Sha256.HashData(all.ToArray()))[..16].ToLowerInvariant();
            string dir = Path.Combine(Path.GetTempPath(), CopyFolder, $"{p.Manifest.Id}-{hash}");
            Directory.CreateDirectory(dir);
            for (int i = 0; i < files.Length; i++)
            {
                string path = Path.Combine(dir, names[i]);
                if (!File.Exists(path) || !Sha256.HashData(File.ReadAllBytes(path)).AsSpan().SequenceEqual(Sha256.HashData(files[i])))
                    File.WriteAllBytes(path, files[i]);
            }
            why = "";
            return Path.Combine(dir, names[0]);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            why = "its checked copy could not be written: " + e.Message;
            return null;
        }
    }

    /// <summary>The table, filled once.</summary>
    private static CxHostTable* Table()
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxHostTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxHostTable));
        t->Abi = Abi;
        t->Size = (uint)sizeof(CxHostTable);
        t->Log = &HLog;
        t->On = &HOn;
        t->PointDeclare = &HPointDeclare;
        t->PointFire = &HPointFire;
        t->PointAfter = &HPointAfter;
        t->EngineSymbol = &HEngineSymbol;
        t->EngineHook = &HEngineHook;
        t->KnobToggle = &HKnobToggle;
        t->KnobSlider = &HKnobSlider;
        t->KnobInt = &HKnobInt;
        t->KnobChoice = &HKnobChoice;
        t->KnobText = &HKnobText;
        t->KnobGetBool = &HGetBool;
        t->KnobGetFloat = &HGetFloat;
        t->KnobGetInt = &HGetInt;
        t->KnobGetText = &HGetText;
        t->KnobOnChange = &HOnChange;
        t->Command = &HCommand;
        t->Service = &HService;
        _s.Table = t;
        return t;
    }

    // ---- the table's members ----

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    /// <summary>The id of <paramref name="self"/> while its init runs, else "": a service's registration gate.</summary>
    internal static string InitializingId(int self) => InInit(self) ? Of(self)!.Id : "";

    /// <summary>The caller is the plugin whose init is running.</summary>
    private static bool InInit(int self) => self >= 0 && self == _s.Initializing;

    private static Loaded? Of(int self) => (uint)self < (uint)_s.Plugins.Count ? _s.Plugins[self] : null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HLog(int self, byte* line) => _s.Log?.Info($"plugin {Of(self)?.Id ?? "?"}: {Str(line)}");

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HOn(int self, byte* point, int phase, delegate* unmanaged[Cdecl]<void*, void*, int> fn, void* user)
    {
        if (!InInit(self)) return -5;
        int id = HookPoints.Find(Str(point));
        return id < 0 ? -1 : HookPoints.On(id, phase, fn, user);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HPointDeclare(int self, byte* name)
    {
        string n = Str(name);
        return InInit(self) && PluginManifest.Word(n, 1, 24, digits: true) ? HookPoints.Declare($"{Of(self)!.Id}.{n}") : -1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HPointFire(int point, void* ctx)
        => HookPoints.PluginFires(point) && HookPoints.Before(point, ctx) ? 1 : 0;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HPointAfter(int point, void* ctx)
    {
        if (!HookPoints.PluginFires(point)) return -1;
        HookPoints.After(point, ctx);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void* HEngineSymbol(byte* name) => (void*)SymbolMap.Resolve(Str(name), _s.Log!);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void** HEngineHook(int self, byte* name, void* detour, int priority)
    {
        if (!InInit(self) || detour == null || _s.Hooks == null) return null;
        return (void**)_s.Hooks.Chain(Str(name), (IntPtr)detour, priority);
    }

    /// <summary>sdk/cx_plugin.h tiers: 0 user, 1 advanced, 2 chat only; the per-server bit is read apart.</summary>
    private static Tier TierOf(int tier) => (tier & 0xff) switch { 1 => Tier.Advanced, 2 => Tier.ChatOnly, _ => Tier.User };

    /// <summary>A knob key a plugin may use: the manifest's word rule, and not one the host derives.</summary>
    private static bool KeyOk(string key) => PluginManifest.Word(key, 1, 16, digits: true) && key != "enabled" && !key.EndsWith(ServersSuffix, StringComparison.Ordinal);

    private static int Add(int self, Knob? k, int tier)
    {
        if (k == null) return -1;
        if ((tier & ServerHoldFlag) != 0) AllowServer(k);
        var pk = new PluginKnob { Knob = k, Default = k.FormatStored() };
        if ((tier & PerServerFlag) != 0)
        {
            pk.Servers = Of(self)!.Group.Text(k.Key + ServersSuffix, k.Label + " (per server)", "", Tier.ChatOnly,
                                              help: "The value kept for each server, as address=value pairs.");
            k.Changed += () => SaveForServer(pk);
        }
        _s.Knobs.Add(pk);
        return _s.Knobs.Count - 1;
    }

    /// <summary>Opens <paramref name="k"/> to a server's hold, as a built-in knob's <c>.AllowServer()</c> does.</summary>
    private static void AllowServer(Knob k)
    {
        switch (k)
        {
            case Knob<bool> b: b.AllowServer(); break;
            case Knob<float> f: f.AllowServer(); break;
            case Knob<int> i: i.AllowServer(); break;
            case Knob<string> s: s.AllowServer(); break;
        }
    }

    private static KnobGroup? GroupFor(int self, string key) => InInit(self) && KeyOk(key) ? Of(self)!.Group : null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HKnobToggle(int self, byte* key, byte* label, int def, int tier, byte* help)
    {
        string k = Str(key);
        return GroupFor(self, k) is { } g ? Add(self, g.Toggle(k, Str(label), def != 0, TierOf(tier), help: Str(help)), tier) : -1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HKnobSlider(int self, byte* key, byte* label, float min, float max, float step, float def, int tier, byte* help)
    {
        string k = Str(key);
        if (!(min < max) || !(step > 0f) || def < min || def > max) return -1;
        return GroupFor(self, k) is { } g ? Add(self, g.Slider(k, Str(label), min, max, step, def, "", TierOf(tier), help: Str(help)), tier) : -1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HKnobInt(int self, byte* key, byte* label, int min, int max, int def, int tier, byte* help)
    {
        string k = Str(key);
        if (!(min < max) || def < min || def > max) return -1;
        return GroupFor(self, k) is { } g ? Add(self, g.Slider(k, Str(label), min, max, 1, def, "", TierOf(tier), help: Str(help)), tier) : -1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HKnobChoice(int self, byte* key, byte* label, int* values, byte** labels, int count, int def, int tier, byte* help)
    {
        string k = Str(key);
        if (count is < 1 or > 64 || values == null || labels == null) return -1;
        var vs = new int[count];
        var ls = new string[count];
        for (int i = 0; i < count; i++) { vs[i] = values[i]; ls[i] = Str(labels[i]); }
        if (Array.IndexOf(vs, def) < 0) return -1;
        return GroupFor(self, k) is { } g ? Add(self, g.Dropdown(k, Str(label), vs, def, ls, tier: TierOf(tier), help: Str(help)), tier) : -1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HKnobText(int self, byte* key, byte* label, byte* def, int tier, byte* help)
    {
        string k = Str(key);
        return GroupFor(self, k) is { } g ? Add(self, g.Text(k, Str(label), Str(def), TierOf(tier), help: Str(help)), tier) : -1;
    }

    private static Knob? KnobAt(int knob) => (uint)knob < (uint)_s.Knobs.Count ? _s.Knobs[knob].Knob : null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HGetBool(int knob) => KnobAt(knob) is Knob<bool> { V: true } ? 1 : 0;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float HGetFloat(int knob) => KnobAt(knob) switch { Knob<float> f => f.V, Knob<int> i => i.V, _ => 0f };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HGetInt(int knob) => KnobAt(knob) switch { Knob<int> i => i.V, Knob<bool> b => b.V ? 1 : 0, Knob<float> f => (int)f.V, _ => 0 };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HGetText(int knob, byte* output, int cap)
    {
        string text = KnobAt(knob) is Knob<string> s ? s.V : KnobAt(knob)?.FormatStored() ?? "";
        byte[] utf8 = Encoding.UTF8.GetBytes(text);
        if (output != null && cap > 0)
        {
            int n = Math.Min(utf8.Length, cap - 1);
            fixed (byte* src = utf8) Buffer.MemoryCopy(src, output, cap, n);
            output[n] = 0;
        }
        return utf8.Length;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HOnChange(int knob, delegate* unmanaged[Cdecl]<void*, int, void> fn, void* user)
    {
        if (KnobAt(knob) is not { } k || fn == null || _s.Initializing < 0) return -1;
        k.Changed += () => fn(user, knob);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HCommand(int self, byte* name, byte* help, delegate* unmanaged[Cdecl]<void*, byte*, byte*, int, void> fn, void* user)
    {
        string n = Str(name);
        if (!InInit(self) || fn == null || !PluginManifest.Word(n, 2, 24, digits: true)) return -1;
        return CommandRegistry.Global.Register("/" + n, Str(help), args => Run(fn, user, args)) ? 0 : -1;
    }

    /// <summary>Calls a plugin's command with a reply buffer it fills.</summary>
    private static string? Run(delegate* unmanaged[Cdecl]<void*, byte*, byte*, int, void> fn, void* user, string args)
    {
        const int Cap = 2048;
        byte[] a = Encoding.UTF8.GetBytes(args + "\0");
        byte* reply = stackalloc byte[Cap];
        reply[0] = 0;
        fixed (byte* pa = a) fn(user, pa, reply, Cap);
        string r = Str(reply);
        return r.Length == 0 ? null : r;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void* HService(int self, byte* name, uint version)
    {
        string n = Str(name);
        foreach (IPluginHostService s in PluginHostServices.All)
            if (s.Name == n) return version <= s.Version && Of(self) is { } p ? s.Table(p.Id) : null;
        return null;
    }

    // ---- self-check seams: a stand-in plugin with a throwaway group, never a library ----

    /// <summary>Registers a stand-in plugin owning <paramref name="group"/> and opens its init; returns its handle.</summary>
    internal static int BeginSelfCheck(KnobGroup group)
    {
        _s.Plugins.Add(new Loaded { Id = "selfcheck", Group = group, Status = "loaded, self-check" });
        _s.Initializing = _s.Plugins.Count - 1;
        return _s.Initializing;
    }

    /// <summary>Closes the stand-in's init, as the end of <c>cx_plugin_init</c> does.</summary>
    internal static void EndInitForSelfCheck() => _s.Initializing = -1;

    /// <summary>The host as a plugin sees it.</summary>
    internal static CxHostTable* TableForSelfCheck() => Table();

    /// <summary>Moves to <paramref name="server"/> as an area load would.</summary>
    internal static void ServerForSelfCheck(string server) { _s.Server = server; SwapToServer(); }

    /// <summary>Drops the stand-in and everything it declared.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Plugins.RemoveAll(p => p.Id == "selfcheck");
        _s.Knobs.Clear();
        _s.Initializing = -1;
        _s.Server = "";
    }

    // ---- per-server values ----

    /// <summary>After an area loads: a new server swaps every per-server row to the value kept for it, then the
    /// <c>area.loaded</c> point fires with the server's address.</summary>
    [UnmanagedCallersOnly]
    private static void OnAreaLoaded(IntPtr msg)
    {
        (*_s.AreaSlot)(msg);
        string server = PlayerIdentity.ServerAddress();
        if (server != _s.Server)
        {
            _s.Server = server;
            SwapToServer();
            if (_s.ServerUtf8 != IntPtr.Zero) Marshal.FreeHGlobal(_s.ServerUtf8);
            _s.ServerUtf8 = Marshal.StringToCoTaskMemUTF8(server);
        }
        if (!HookPoints.Hooked(HookPoints.AreaLoaded)) return;
        IntPtr ctx = _s.ServerUtf8;
        HookPoints.Before(HookPoints.AreaLoaded, &ctx);
        HookPoints.After(HookPoints.AreaLoaded, &ctx);
    }

    /// <summary>Every per-server row to its value for <see cref="NativeHostState.Server"/>, or its default when that
    /// server has none yet. Not a player's set, so <see cref="SaveForServer"/> stands aside.</summary>
    private static void SwapToServer()
    {
        _s.Swapping = true;
        try
        {
            foreach (PluginKnob pk in _s.Knobs)
                if (pk.Servers != null) pk.Knob.Parse(Lookup(pk.Servers.V, _s.Server) ?? pk.Default);
        }
        finally { _s.Swapping = false; }
    }

    /// <summary>The player moved a per-server row: keep the value under the server they are on.</summary>
    private static void SaveForServer(PluginKnob pk)
    {
        if (_s.Swapping || pk.Servers == null || _s.Server.Length == 0) return;
        pk.Servers.Set(Store(pk.Servers.V, _s.Server, pk.Knob.FormatStored()));
    }

    /// <summary>The value kept for <paramref name="server"/> in an <c>addr=value;...</c> list, or null.</summary>
    internal static string? Lookup(string list, string server)
    {
        foreach (string pair in list.Split(PairSep, StringSplitOptions.RemoveEmptyEntries))
        {
            int eq = pair.LastIndexOf(ValueSep);
            if (eq > 0 && pair[..eq] == server) return pair[(eq + 1)..];
        }
        return null;
    }

    /// <summary><paramref name="list"/> with <paramref name="server"/>'s value set to <paramref name="value"/>.</summary>
    internal static string Store(string list, string server, string value)
    {
        var pairs = list.Split(PairSep, StringSplitOptions.RemoveEmptyEntries)
                        .Where(p => { int eq = p.LastIndexOf(ValueSep); return eq <= 0 || p[..eq] != server; })
                        .ToList();
        pairs.Add(server + ValueSep + value);
        return string.Join(PairSep, pairs);
    }
}
