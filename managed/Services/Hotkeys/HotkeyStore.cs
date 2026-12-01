using CX.Framework;

namespace CX.Services.Hotkeys;

/// <summary>
/// The consent list and its persistence, a capability scoped PER SERVER by a client-minted token: on consent
/// the client mints one, records {token -> keys} and hands it over; a later login restores exactly that
/// server's keys when it presents the token back. A server granted none (including one replaying another's
/// list) arms nothing. Cfg is <see cref="Path"/>, SDL keycodes (SDLK, NOT Windows VK: f=102, F1=1073741882).
/// </summary>
public static class HotkeyStore
{
    /// <summary>The keys captured right now: what the server last asked for, narrowed to what the
    /// player has consented to. Read on the hot path; swapped atomically.</summary>
    public static volatile HashSet<int> Armed = new();

    /// <summary>
    /// What the player has consented to for the ACTIVE server - the persisted list, and the only
    /// thing a prompt is measured against. A server asking for fewer keys arms fewer keys; it does
    /// not un-consent the rest, or a character with no bindings would wipe the consent every other
    /// one relies on. Only the player shrinks this, through the manager window.
    /// </summary>
    public static volatile HashSet<int> Consented = new();

    public static string Path => EngineLink.ConfigPath("cx-hotkeys.cfg");

    private static bool _loaded;

    internal static void SyncSessionFromRust()
    {
        Consented = RustHost.HotkeyConsented();
        Armed = RustHost.HotkeyArmed();
    }

    /// <summary>Load the cfg on first real use, gated by <see cref="ConfigFile.Ready"/>.</summary>
    private static void EnsureLoaded(ExtenderLog log)
    {
        if (_loaded || !ConfigFile.Ready) return;
        Load(log);
        _loaded = true;
    }

    public static void Load(ExtenderLog log)
    {
        string text = "";
        try
        {
            string readPath = ConfigFile.ReadPath("cx-hotkeys.cfg", log);
            if (File.Exists(readPath)) text = File.ReadAllText(readPath);
        }
        catch (Exception e) { log.Info($"HotkeyStore: load failed: {e.Message}"); }

        var (sections, legacy, malformed) = RustHost.HotkeyLoadCfg(text);
        Armed = new HashSet<int>();
        Consented = new HashSet<int>();

        if (legacy > 0)
            log.Info($"HotkeyStore: dropped {legacy} legacy global armed key(s) -- consent is now per-server; " +
                     "reconnect to each server to re-consent (they re-push their key set on login)");
        if (malformed > 0)
            log.Always($"HotkeyStore: dropped {malformed} section(s) whose token is not one this client mints");
        log.Info($"HotkeyStore: {sections} server section(s) loaded from {Path}; none active until a token is presented");
    }

    /// <summary>Read cfg lines into <paramref name="into"/> via Rust parser; returns legacy bare-keycode count.</summary>
    private static int Parse(IEnumerable<string> lines, Dictionary<string, HashSet<int>> into, out int malformed)
        => RustHost.HotkeyParseCfg(string.Join('\n', lines), into, out malformed);

    /// <summary>True for 32 lowercase hex characters matching <see cref="Mint"/>.</summary>
    public static bool IsToken(string tok) => RustHost.HotkeyIsToken(tok);

    /// <summary>A token's length in hex characters: 128 bits.</summary>
    private const int TokenLength = 32;

    /// <summary>A new login: forget the previous server's consent. Armed goes empty until a recognised token is presented.</summary>
    public static void BeginSession()
    {
        RustHost.HotkeyBeginSession();
        Armed = new HashSet<int>();
        Consented = new HashSet<int>();
    }

    /// <summary>Activate a server's presented token, or fail closed if unknown/malformed.</summary>
    public static bool Activate(string tokenHex, ExtenderLog log)
    {
        EnsureLoaded(log);
        byte outcome = RustHost.HotkeyActivate(tokenHex);
        SyncSessionFromRust();
        bool known = outcome == 0;
        log.Info(known
            ? $"HotkeyStore: token recognised -- restored {Consented.Count} consented key(s)"
            : outcome == 1
                ? "HotkeyStore: token not recognised -- armed set empty, awaiting fresh consent"
                : "HotkeyStore: presented token is malformed -- ignored, armed set empty");
        return known;
    }

    /// <summary>Add player-consented keys to the active server's set and persist.</summary>
    public static string Grant(HashSet<int> keys, ExtenderLog log)
    {
        EnsureLoaded(log);
        bool hadActive = RustHost.HotkeyHasActiveToken();
        string tok = RustHost.HotkeyGrant(keys, hadActive ? "" : Mint());
        if (!hadActive && tok.Length > 0)
            log.Info("HotkeyStore: no server token this session -- minted a fresh consent token");
        SyncSessionFromRust();
        Save(log);
        log.Info($"HotkeyStore: player armed {keys.Count} new key(s) for this server; {Consented.Count} total");
        return tok;
    }

    /// <summary>Replace the active server's consent wholesale and persist (no active token -> no-op).</summary>
    public static void Set(HashSet<int> keys, ExtenderLog log)
    {
        EnsureLoaded(log);
        if (!RustHost.HotkeyHasActiveToken()) return;
        RustHost.HotkeySetActive(keys);
        SyncSessionFromRust();
        Save(log);
    }

    /// <summary>Wipe every token section and empty the active session key sets.</summary>
    public static void Forget(ExtenderLog log)
    {
        EnsureLoaded(log);
        RustHost.HotkeyForgetAll();
        SyncSessionFromRust();
        Save(log);
        log.Info("HotkeyStore: forgot every server -- every token section wiped");
    }

    /// <summary>Session-only armed set narrowed to consented keys by the caller.</summary>
    public static void Capture(HashSet<int> keys)
    {
        RustHost.HotkeyCapture(keys);
        Armed = RustHost.HotkeyArmed();
    }

    private static string Mint() => Guid.NewGuid().ToString("N");

    /// <summary>Leak-critical invariants verified before login services start.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        var heard = new List<string>();
        var ear = new ExtenderLog { Tap = heard.Add };
        string ghost = new string('f', TokenLength);
        check.Expect(!Activate(ghost, ear) && Armed.Count == 0 && Consented.Count == 0,
                     "an ungranted token restored keys");
        check.Expect(!RustHost.HotkeyHasActiveToken(), "an ungranted token was adopted as the storage key");

        check.Expect(!Activate("x]\n102\n[token=y", ear) && !RustHost.HotkeyHasActiveToken() && Armed.Count == 0,
                     "a token carrying a newline was adopted");
        check.Expect(heard.Count == 2 && heard[0].Contains("not recognised") && heard[1].Contains("malformed"),
                     $"the probe logins said {string.Join(" | ", heard)}; expected not-recognised then malformed");
        check.Expect(!IsToken("0123456789abcdef0123456789abcde") && !IsToken("0123456789abcdef0123456789abcdeg")
                     && !IsToken("0123456789ABCDEF0123456789ABCDEF") && IsToken("0123456789abcdef0123456789abcdef"),
                     "the token shape accepts the wrong strings");

        var parsed = new Dictionary<string, HashSet<int>>();
        int legacy = Parse(new[]
        {
            "[token=x]", "102",
            "[token=0123456789abcdef0123456789abcdef]", "1073741882",
            "[token=y]", "103",
        }, parsed, out int malformed);
        check.Expect(parsed.Count == 1 && parsed.TryGetValue("0123456789abcdef0123456789abcdef", out var only)
                     && only.Count == 1 && only.Contains(1073741882), "a malformed cfg section was read as consent");
        check.Expect(malformed == 2 && legacy == 0, $"malformed={malformed} legacy={legacy}, expected 2 and 0");

        BeginSession();
        check.Expect(Armed.Count == 0 && Consented.Count == 0 && !RustHost.HotkeyHasActiveToken(), "a fresh session is not empty");
        string t1 = Mint(), t2 = Mint();
        check.Expect(IsToken(t1) && IsToken(t2) && t1 != t2, "a minted token is malformed or repeated");
        if (check.Ok) log.Info("HotkeyStore.SelfCheck passed: consent fails closed");
    }

    public static void Save(ExtenderLog log)
    {
        if (!ConfigFile.Ready) return;
        try
        {
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(Path)!);
            File.WriteAllText(Path, RustHost.HotkeyFormatCfg());
        }
        catch (Exception e) { log.Info($"HotkeyStore: save failed: {e.Message}"); }
    }
}
