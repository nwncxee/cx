using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using System.Threading;

namespace CX.Framework;

/// <summary>What a UI action does when the player takes it: the engine's own path, nothing, or a
/// <see cref="ServerPolicy.EventMinor"/> message the server answers.</summary>
public enum PolicyRoute { Engine, Deny, Server }

/// <summary>
/// The session's server policy (<c>docs/ui-policy-contract.md</c>): the server sends <c>key=value</c> lines, a key
/// naming a declared knob HOLDS it (<see cref="Knob.Enforce"/>), and any other key is a component property a window
/// reads through <see cref="Bool"/> / <see cref="Float"/> / <see cref="Str"/>. All of it is session state: it dies
/// at the next login and never reaches <c>cx.cfg</c>.
/// </summary>
public static class ServerPolicy
{
    /// <summary>The CX device major (the hotkeys family's; AGENTS.md: reuse an opcode).</summary>
    public const byte DeviceMajor = 0x36;   // not-an-offset: a message opcode
    /// <summary>Server to client: the policy lines.</summary>
    public const byte PolicyMinor = 0x47;   // not-an-offset: a message opcode
    /// <summary>Client to server: an action routed <see cref="PolicyRoute.Server"/>, <c>action;arg;arg</c>.</summary>
    public const byte EventMinor = 0x48;    // not-an-offset: a message opcode
    /// <summary>Bounds one message's line count; a pathological payload is refused whole.</summary>
    public const int MaxLines = 512;
    /// <summary>Generous upper bound on one policy message's UTF-8 byte length (2 MiB).</summary>
    public const int MaxPayloadBytes = 2 * 1024 * 1024;
    /// <summary>Maximum UTF-8 byte length for any single policy value (64 KiB), enforced before prefix dispatch.</summary>
    public const int MaxValueBytes = 64 * 1024;
    /// <summary>The most component properties held at once; a new key past it is refused.</summary>
    public const int MaxProps = 4096;
    /// <summary>Distinct (place, exception type) pairs <see cref="Contain"/> logs; far above the handful of places and
    /// exception types there are, so a hostile server cannot grow the set or flood the log.</summary>
    private const int MaxContainedKinds = 64;
    /// <summary>SDL's Escape key code, which <see cref="IsReservedServerKey"/> also refuses.</summary>
    private const int EscapeCode = 27;   // not-an-offset: an SDL key code

    private static readonly List<Knob> _held = new();
    private static readonly object _lock = new();
    private static readonly List<(string Prefix, Func<string, string, bool> Set, Action<string> Release, Func<string> Report)> _handlers = new();
    private static readonly List<Action> _onClear = new();
    /// <summary>Prefixes whose lines a server sends often (a weather script's): a message of only these lines writes no
    /// "applied" log line. Refusals still reach <c>/policy</c>.</summary>
    private static readonly List<string> _quiet = new();
    private static readonly HashSet<string> _contained = new();

    /// <summary>Bumps on every change; a window re-reads its properties when it moves (a field compare per frame).</summary>
    public static int Epoch => RustHost.PolicyEpoch;
    /// <summary>Bumps at every <see cref="Clear"/>, a new session: a cache of one server's content starts over when it moves.</summary>
    public static int Session => RustHost.PolicySession;
    /// <summary>Refusals and applications go here.</summary>
    public static ExtenderLog? Log;
    /// <summary>The outbound half, set by the service owning the wire: <c>(minor, ascii)</c>. Null off-session.</summary>
    public static Action<byte, string>? Send;

    /// <summary>Explicitly allow servers to hold live, persisted, non-hidden knobs matching <paramref name="prefix"/>.</summary>
    public static void AllowKnobs(string prefix) => RustHost.PolicyAllowKnobs(prefix);

    /// <summary>Undo <see cref="AllowKnobs"/>: a self-check's throwaway prefix leaves no trace in the session.</summary>
    internal static void ForbidKnobs(string prefix) => RustHost.PolicyForbidKnobs(prefix);

    /// <summary>Run <paramref name="callback"/> whenever <see cref="Clear"/> ends a session (login or module exit).</summary>
    public static void OnClear(Action callback)
    {
        lock (_lock) { if (!_onClear.Contains(callback)) _onClear.Add(callback); }
    }

    internal static void RemoveOnClear(Action callback)
    {
        lock (_lock) _onClear.Remove(callback);
    }

    internal static void Unhandle(string prefix)
    {
        lock (_lock) _handlers.RemoveAll(h => h.Prefix == prefix);
    }

    /// <summary>A message holding only lines under <paramref name="prefix"/> is applied without its log line (see
    /// <see cref="_quiet"/>).</summary>
    internal static void Quiet(string prefix)
    {
        lock (_lock)
            if (!_quiet.Contains(prefix)) _quiet.Add(prefix);
    }

    /// <summary>Is every key of the message under a <see cref="Quiet"/> prefix? Cold: once per message, before the log.</summary>
    private static bool AllQuiet(List<string> keys)
    {
        lock (_lock)
        {
            if (_quiet.Count == 0 || keys.Count == 0) return false;
            foreach (string k in keys)
                if (!_quiet.Exists(p => k.StartsWith(p, StringComparison.OrdinalIgnoreCase))) return false;
            return true;
        }
    }

    /// <summary>Hands every key under <paramref name="prefix"/> to a feature that parses its own values (<c>card.</c>). <paramref name="set"/>
    /// gets the rest of the key and the value, an empty value meaning release, and returns false when it refused; <paramref name="release"/>
    /// gets the prefix of a wildcard release or a new session; <paramref name="report"/> is one line of <c>/policy</c>.</summary>
    public static void Handle(string prefix, Func<string, string, bool> set, Action<string> release, Func<string> report)
    {
        lock (_lock) { _handlers.RemoveAll(h => h.Prefix == prefix); _handlers.Add((prefix, set, release, report)); }
    }

    /// <summary>May a policy hold <paramref name="key"/>: only a live, persisted, non-hidden knob explicitly opted in
    /// via <see cref="Knob{T}.AllowServer"/> / <see cref="Knob{T}.AllowServerDisableOnly"/> or <see cref="AllowKnobs"/>.</summary>
    internal static bool Holdable(string key)
        => KnobGroup.Find(key) is { } k ? Holdable(k) : RustHost.PolicyIsHoldable(key);

    /// <summary>May a policy hold <paramref name="k"/> regardless of target value.</summary>
    internal static bool Holdable(Knob k) => Holdable(k, null, out _);

    /// <summary>May a policy hold <paramref name="k"/> at <paramref name="value"/> (null/empty = release).</summary>
    internal static bool Holdable(Knob k, string? value, out string reason)
    {
        if (!k.Persisted || k.Tier == Tier.Hidden)
        {
            reason = "not a knob a server may hold";
            return false;
        }
        if (k.Effect == Effect.Restart)
        {
            reason = "restart-only knob cannot be held for a session";
            return false;
        }
        bool allowed = k.ServerHold != ServerHoldPolicy.Deny || RustHost.PolicyIsHoldable(k.Key);
        if (!allowed)
        {
            reason = "not a knob a server may hold";
            return false;
        }
        if (k.ServerHold == ServerHoldPolicy.DisableOnly
            && value is { Length: > 0 }
            && k is Knob<bool> kb && kb.TryParse(value, out bool on) && on)
        {
            reason = $"{k.Key} can only be held off by a server";
            return false;
        }
        if (k.Kind == KnobKind.Key && value is { Length: > 0 } && IsReservedServerKey(value))
        {
            reason = $"{k.Key} cannot be bound to Escape or Mouse1-3 by a server";
            return false;
        }
        if (k.BindsKey is { } binds && value is { Length: > 0 } && RowBindsReservedKey(value, binds))
        {
            reason = $"{k.Key} cannot bind Escape or Mouse1-3 for a server";
            return false;
        }
        reason = "";
        return true;
    }

    /// <summary>True when a text key row (<see cref="Knob.BindsKey"/>, e.g. <c>quickbar.keys</c>) binds Escape or
    /// Mouse1-Mouse3 in any of its space-separated chords. Cold: a server hold.</summary>
    private static bool RowBindsReservedKey(string row, Func<string, int, bool> binds)
    {
        if (binds(row, EscapeCode)) return true;
        foreach (string tok in row.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries))
            if (tok != "-" && IsReservedServerKey(tok)) return true;
        return false;
    }

    /// <summary>True when <paramref name="spec"/> binds Escape or Mouse1-Mouse3 (LMB/MMB/RMB), which a server
    /// must not hijack via a KeyBind policy hold.</summary>
    internal static bool IsReservedServerKey(string spec)
    {
        string trimmed = spec.Trim();
        if (trimmed.Length == 0) return false;
        int plus = trimmed.LastIndexOf('+');
        string tail = (plus >= 0 ? trimmed[(plus + 1)..] : trimmed).Trim();
        if (tail.Equals("Escape", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("Esc", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("Mouse1", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("Mouse2", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("Mouse3", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("LMB", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("MMB", StringComparison.OrdinalIgnoreCase)
            || tail.Equals("RMB", StringComparison.OrdinalIgnoreCase))
            return true;
        KeyNames.ParseChord(trimmed, out int code, out _);
        return code is 27 or -1 or -2 or -3;
    }

    /// <summary>Apply one policy message: lines of <c>key=value</c>. An empty value releases the key, <c>prefix.*=</c>
    /// releases every key under the prefix, <c>family.window!*=</c> every key of that window, <c>*=</c> everything. Returns the lines applied.</summary>
    public static int Apply(string payload)
    {
        if (Encoding.UTF8.GetByteCount(payload) > MaxPayloadBytes)
        {
            Refuse(RefusalKind.Line, "(whole message)", $"{payload.Length} chars", $"more than {MaxPayloadBytes} bytes");
            return 0;
        }
        byte[] utf8 = Encoding.UTF8.GetBytes(payload);
        if (!RustHost.PolicyScanLines(utf8, out var spans, out int total))
        {
            Refuse(RefusalKind.Line, "(whole message)", $"{total} lines", $"more than {MaxLines} lines");
            return 0;
        }
        int n = 0;
        var keys = new List<string>(spans.Length);
        foreach (var s in spans)
        {
            if (s.HasEq == 0)
            {
                string line = Encoding.UTF8.GetString(utf8, (int)s.LineStart, (int)s.LineLen);
                Refuse(RefusalKind.Line, line, "", "no '=' in the line");
                continue;
            }
            string key = Encoding.UTF8.GetString(utf8, (int)s.KeyStart, (int)s.KeyLen);
            string val = Encoding.UTF8.GetString(utf8, (int)s.ValStart, (int)s.ValLen);
            keys.Add(key);
            if (Set(key, val)) n++;
        }
        if (!AllQuiet(keys))
            Log?.Info($"ServerPolicy: applied {n}/{spans.Length} line(s); {Count} key(s) held");
        return n;
    }

    /// <summary>One key. False when a knob refused the value.</summary>
    public static bool Set(string key, string value)
    {
        if (Encoding.UTF8.GetByteCount(value) > MaxValueBytes)
            return Refuse(RefusalKind.Property, key, $"{value.Length} chars", $"value exceeds {MaxValueBytes} byte ceiling");
        // With a value, a "window!*" key declares something for every element of that window.
        if (key == "*" || key.EndsWith(".*", StringComparison.Ordinal) || (value.Length == 0 && key.EndsWith("!*", StringComparison.Ordinal)))
        {
            ReleasePrefix(key[..^1]);
            return true;
        }
        (string Prefix, Func<string, string, bool> Set, Action<string> Release, Func<string> Report)[] handlers;
        lock (_lock) handlers = _handlers.ToArray();
        foreach (var h in handlers)
            if (key.StartsWith(h.Prefix, StringComparison.OrdinalIgnoreCase))
            {
                bool ok;
                // A handler that throws on what the server sent (a lone surrogate escape in its JSON, say) refuses
                // that line alone: the exception must not reach the [UnmanagedCallersOnly] caller and end the process.
                try { ok = h.Set(key[h.Prefix.Length..], value); }
                catch (Exception e) { Contain("ServerPolicy.Set", e); return Refuse(PolicyRefusals.KindOf(key), key, value, Unreadable(e)); }
                if (ok) PolicyRefusals.Forget(key);
                return ok;
            }
        if (KnobGroup.Find(key) is { } k)
        {
            lock (_lock)
            {
                try
                {
                    if (!Holdable(k, value, out string why)) return Refuse(RefusalKind.Knob, key, value, why);
                    if (value.Length == 0) { k.Release(); _held.Remove(k); }
                    else if (!k.Enforce(value))
                        return k.MissesLocalList(value)
                            ? Refuse(RefusalKind.Knob, key, value, "not a value this client lists (kept local: not sent to the server)", localOnly: true)
                            : Refuse(RefusalKind.Knob, key, value, "the knob does not take that value");
                    else if (!_held.Contains(k)) _held.Add(k);
                    RustHost.PolicyBumpEpoch();
                }
                catch (Exception e)
                {
                    // A knob that took the hold before its side effect threw stays tracked, so the session's end releases it.
                    if (k.Enforced && !_held.Contains(k)) _held.Add(k);
                    Contain("ServerPolicy.Set", e);
                    return Refuse(RefusalKind.Knob, key, value, Unreadable(e));
                }
            }
            PolicyRefusals.Forget(key);
            return true;
        }
        lock (_lock)
        {
            if (!RustHost.PolicySetProp(key, value))
                return Refuse(RefusalKind.Property, key, value, $"property limit or size ceiling exceeded ({MaxProps} keys)");
        }
        PolicyRefusals.Forget(key);
        return true;
    }

    /// <summary>A line the client did not take: logged and listed by <c>/policy</c>. Always false, for the caller to return.
    /// <paramref name="localOnly"/>: the cause is the player's machine, so it is not relayed to the server
    /// (<see cref="PolicyRefusals.Add"/>).</summary>
    private static bool Refuse(RefusalKind kind, string key, string value, string reason, bool localOnly = false)
    {
        // A server's key can be any length; the log line keeps its head (64 chars).
        Log?.Info($"ServerPolicy: refused '{(key.Length > 64 ? key[..64] + "..." : key)}': {reason}");
        PolicyRefusals.Add(kind, key, value, reason, localOnly);
        return false;
    }

    /// <summary>A refusal's reason for a line whose reader threw: the exception's type, never its message.</summary>
    private static string Unreadable(Exception e) => $"the client could not read it ({e.GetType().Name})";

    /// <summary>Swallow an exception thrown while applying what a server sent, at an [UnmanagedCallersOnly] entry point
    /// or a handler dispatch: logged once per <paramref name="where"/> and exception type (the type only, no
    /// server text), so a server can neither end the process through the policy channel nor flood the log.</summary>
    internal static void Contain(string where, Exception e)
    {
        string kind = where + ": " + e.GetType().Name;
        lock (_contained)
        {
            if (_contained.Count >= MaxContainedKinds || !_contained.Add(kind)) return;
        }
        RustHost.LogAlways($"{kind} thrown while applying server policy; the line was refused (logged once)");
    }

    /// <summary>Stamps kept now, held keys and released ones. For the self-check only.</summary>
    internal static int Stamps => RustHost.PolicyStampCount;

    private static void ReleasePrefix(string prefix)
    {
        (string Prefix, Func<string, string, bool> Set, Action<string> Release, Func<string> Report)[] handlers;
        lock (_lock) handlers = _handlers.ToArray();
        foreach (var h in handlers) h.Release(prefix);
        lock (_lock)
        {
            for (int i = _held.Count - 1; i >= 0; i--)
                if (_held[i].Key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)
                    || (prefix.Length > 0 && _held[i].FormerKey?.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) == true))
                { _held[i].Release(); _held.RemoveAt(i); }
            RustHost.PolicyReleasePrefix(prefix);
        }
    }

    /// <summary>A new session or module exit: every hold released, every property and handler cleared.</summary>
    public static void Clear()
    {
        ReleasePrefix("");
        RustHost.PolicyBumpSession();
        Action[] cbs;
        lock (_lock) cbs = _onClear.ToArray();
        foreach (Action cb in cbs) cb();
    }

    /// <summary>Keys held right now (knobs and properties).</summary>
    public static int Count { get { lock (_lock) return _held.Count + RustHost.PolicyPropCount; } }

    /// <summary>Does any component property start with <paramref name="prefix"/>? Cold: a scan of the held properties.</summary>
    public static bool HasPrefix(string prefix) => RustHost.PolicyHasPrefix(prefix);

    public static bool TryGet(string key, out string value) => RustHost.PolicyTryGetProp(key, out value);

    /// <summary>The <see cref="Epoch"/> at which a line last set or released the property <paramref name="key"/>, or 0 when none ever has.
    /// A reader that waits on one key compares it, so another key's change does not look like an answer.</summary>
    public static int Stamp(string key) => RustHost.PolicyStamp(key);

    /// <summary>The whole number at <paramref name="key"/>, or <paramref name="def"/> when it is absent or not one.</summary>
    public static int Int(string key, int def)
        => TryGet(key, out string v) ? int.TryParse(v, NumberStyles.Integer, CultureInfo.InvariantCulture, out int i) ? i : Bad(key, v, "not a whole number", def) : def;

    /// <summary><see cref="Int(string, int)"/> held to <paramref name="lo"/>..<paramref name="hi"/>.</summary>
    public static int Int(string key, int def, int lo, int hi) => Math.Clamp(Int(key, def), lo, hi);

    public static string Str(string key, string def) => TryGet(key, out string v) ? v : def;

    public static bool Bool(string key, bool def) => RustHost.PolicyBool(key, def);

    public static float Float(string key, float def)
        => TryGet(key, out string v) ? float.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out float f) && float.IsFinite(f) ? f : Bad(key, v, "not a number", def) : def;

    /// <summary><see cref="Float(string, float)"/> held to <paramref name="lo"/>..<paramref name="hi"/>.</summary>
    public static float Float(string key, float def, float lo, float hi) => Math.Clamp(Float(key, def), lo, hi);

    /// <summary>A held property a reader could not use: record why, and give the reader its default.</summary>
    private static T Bad<T>(string key, string value, string reason, T def)
    {
        PolicyRefusals.Add(PolicyRefusals.KindOf(key), key, value, reason);
        return def;
    }

    /// <summary>The route for <paramref name="action"/> (<c>&lt;action&gt;.route</c> = engine | deny | server).</summary>
    public static PolicyRoute Route(string action) => RustHost.PolicyParseRoute(Str(action + ".route", "engine"));

    /// <summary>Hand an action to the server (<see cref="EventMinor"/>). False when no wire is up or an argument contains a delimiter.</summary>
    public static bool Emit(string action, params string[] args)
    {
        if (HasUnsafeEventChar(action)) return false;
        foreach (string a in args) if (HasUnsafeEventChar(a)) return false;
        var sb = new StringBuilder(action);
        foreach (string a in args) sb.Append(';').Append(a);
        if (Services.Nui.NuiKnobs.HitDebug.V) Log?.Info($"ServerPolicy: event {sb}");
        if (Send == null) return false;
        Send(EventMinor, sb.ToString());
        return true;
    }

    private static bool HasUnsafeEventChar(string s)
    {
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c is ';' or '\r' or '\n' or '\0') return true;
        }
        return false;
    }

    /// <summary>The <c>/policy</c> report: every held key.</summary>
    public static string Report()
    {
        var sb = new StringBuilder();
        lock (_lock)
        {
            sb.Append($"server policy: {_held.Count} knob(s) held, {RustHost.PolicyPropCount} propert(ies)");
            foreach (Knob k in _held) sb.Append('\n').Append("  ").Append(k.Key).Append('=').Append(k.Format()).Append(" (yours ").Append(k.FormatStored()).Append(')');
            RustHost.PolicyAppendPropsReport(sb);
            foreach (var h in _handlers) sb.Append('\n').Append("  ").Append(h.Report());
            PolicyRefusals.Report(sb);
        }
        return sb.ToString();
    }

    /// <summary>Off-device: holds apply and release on a throwaway knob, properties read typed, prefix and total
    /// release work, and the player's value survives a hold without the file ever seeing the server's.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        PolicyRefusals.SelfCheck(log);
        var check = new Checker(log);
        _ = General.Commands;
        var g = new KnobGroup("cx-policy-selfcheck", "Test", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var t = g.Toggle("gold", "gold", true, help: "x");
        check.Expect(!Set("general.commands", "1"), "a General knob cannot be held");

        var gfxG = new KnobGroup("cx-policy-gfx", "Graphics", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var gfxDefault = gfxG.Toggle("def", "def", true, help: "x");
        var gfxOptIn = gfxG.Toggle("live", "live", true, help: "x").AllowServer();
        var gfxRestart = gfxG.Toggle("res", "res", true, effect: Effect.Restart, help: "x").AllowServer();
        var uiG = new KnobGroup("cx-policy-ui", "Interface", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var uiHidden = uiG.Toggle("hid", "hid", false, Tier.Hidden, help: "x").AllowServer();
        var uiOptIn = uiG.Toggle("uiok", "uiok", true, help: "x").AllowServer();
        var ctrlG = new KnobGroup("cx-policy-ctrl", "Controls", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var ctrlOptIn = ctrlG.Toggle("act", "act", true, help: "x").AllowServer();
        var ctrlBtn = ctrlG.Button("btn", "btn", () => { }, help: "x");
        var hkG = new KnobGroup("cx-policy-hk", "Controls", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var hkEnabled = hkG.Toggle("enabled", "enabled", true, help: "x").AllowServerDisableOnly();
        var hkDiag = hkG.Toggle("keydiag", "keydiag", false, help: "x");

        check.Expect(!Holdable(gfxDefault) && !Holdable(hkDiag), "knobs are denied by default unless opted in");
        check.Expect(Holdable(gfxOptIn) && Holdable(uiOptIn) && Holdable(ctrlOptIn),
            "live, persisted, non-hidden opted-in knobs are holdable");
        check.Expect(!Holdable(gfxRestart, "0", out string whyR) && whyR.Contains("restart", StringComparison.Ordinal), "restart-only knob refused even if opted in");
        check.Expect(!Holdable(uiHidden) && !Holdable(ctrlBtn), "hidden knobs and buttons are not holdable");
        check.Expect(Holdable(hkEnabled, "0", out _) && Holdable(hkEnabled, "", out _)
            && !Holdable(hkEnabled, "1", out string whyHk) && whyHk.Contains("off", StringComparison.Ordinal),
            "disable-only knobs accept 0 or release and refuse 1");
        check.Expect(!Holdable(t), "unregistered test knob is refused before AllowKnobs");
        AllowKnobs("cx-policy-selfcheck.");
        check.Expect(Holdable(t), "AllowKnobs permits prefix");
        ForbidKnobs("cx-policy-selfcheck.");
        check.Expect(!Holdable(t), "ForbidKnobs revokes prefix");
        check.Expect(t.Enforce("0") && !t.V && t.Enforced, "a hold sets V");
        t.Set(true);
        check.Expect(!t.V && t.FormatStored() == "1", "a player set under a hold moves the stored value only");
        t.Release();
        check.Expect(t.V && !t.Enforced, "release restores the player's value");
        check.Expect(!t.Enforce("banana") && !t.Enforced, "a bad value is refused");

        Action<byte, string>? savedSend = Send;
        string? emitted = null;
        Send = (_, s) => emitted = s;
        check.Expect(Emit("act", "a", "b") && emitted == "act;a;b", "Emit joins safe args with ';'");
        emitted = null;
        check.Expect(!Emit("act;bad", "a") && !Emit("act", "a;b") && !Emit("act", "a\nb") && emitted == null,
            "Emit refuses ';' and control delimiters in action or args");
        Send = savedSend;

        // Real UI knobs declared by UiCategory.Declare(): verify dangerous ones stay refused and safe ones opt in.
        foreach (string denied in new[] { "chat.histsave", "chat.notify", "snippets.list", "ui.customname", "nui.cardfile", "nui.hitdebug", "chatlog.enabled", "chatlog.layout", "chatlog.split", "chatlog.dir", "chatlog.combat", "chatlog.areas", "chatlog.maxmb", "chatlog.keepdays", "chatlog.maxtotalmb", "chatlog.key" })
            check.Expect(KnobGroup.Find(denied) is { } dk && !Holdable(dk), $"{denied} must not be server-holdable");
        if (KnobGroup.Find("snippets.enabled") is { } snipEn)
            check.Expect(Holdable(snipEn, "0", out _) && !Holdable(snipEn, "1", out _), "snippets.enabled is disable-only");
        foreach (string safe in new[] { "ui.look", "inventory.mode", "chat.markup" })
            check.Expect(KnobGroup.Find(safe) is { } sk && Holdable(sk), $"{safe} is server-holdable");

        // Clear() releases held knobs, calls handler Release(""), and fires OnClear callbacks.
        string? releasedPrefix = null;
        int clearCalls = 0;
        bool handlerSawOversized = false;
        Action onClearCb = () => clearCalls++;
        Handle("cx-sc-h.", (_, v) => { if (v.Length > MaxValueBytes) handlerSawOversized = true; return true; }, p => releasedPrefix = p, () => "");
        OnClear(onClearCb);
        try
        {
            check.Expect(!Set("cx-sc-h.big", new string('a', MaxValueBytes + 1)) && !handlerSawOversized,
                "ServerPolicy.Set enforces 64 KiB value cap before prefix handler dispatch");
            var bindKnob = ctrlG.KeyBind("actkey", "actkey", help: "x").AllowServer();
            check.Expect(Holdable(bindKnob, "F", out _) && Holdable(bindKnob, "", out _)
                && !Holdable(bindKnob, "Escape", out _) && !Holdable(bindKnob, "Ctrl+Escape", out _)
                && !Holdable(bindKnob, "Mouse1", out _) && !Holdable(bindKnob, "Shift+Mouse2", out _)
                && !Holdable(bindKnob, "Mouse3", out _) && !Holdable(bindKnob, "RMB", out _),
                "KeyBind server holds refuse Escape and Mouse1-3 while allowing normal keys");
            var row = ctrlG.Text("row", "row", "F1 F2", help: "x",
                keys: static (text, code) => code == EscapeCode && text.Contains("Escape", StringComparison.OrdinalIgnoreCase)).AllowServer();
            check.Expect(Holdable(row, "F3 F4 -", out _) && Holdable(row, "", out _)
                && !Holdable(row, "F1 Escape -", out _) && !Holdable(row, "F1 Ctrl+Escape", out _)
                && !Holdable(row, "Mouse1 F2", out _) && !Holdable(row, "F1 Shift+RMB", out _),
                "a text key row (quickbar.keys) held by a server refuses Escape and Mouse1-3 in any chord");

            Handle("cx-sc-throw.", static (_, _) => throw new InvalidOperationException("lone surrogate"), static _ => { }, static () => "");
            try
            {
                check.Expect(!Set("cx-sc-throw.a", "1")
                    && Array.Exists(PolicyRefusals.All(), r => r.Key == "cx-sc-throw.a" && r.Reason.Contains(nameof(InvalidOperationException), StringComparison.Ordinal)),
                    "a handler that throws refuses its line instead of escaping ServerPolicy.Set");
                check.Expect(Apply("cx-sc-throw.b=1\ncx-sc-h.ok=1") == 1, "a throwing line is refused alone and the rest of the message applies");
            }
            finally { Unhandle("cx-sc-throw."); }

            var face = uiG.Dropdown("face", "face", new[] { "Alpha", "Beta" }, "Alpha", help: "x", open: true).AllowServer();
            face.HoldsListedOnly = true;
            check.Expect(face.MissesLocalList("NotInstalled") && !face.MissesLocalList("Beta") && !face.Enforce("NotInstalled") && face.Enforce("Beta"),
                "a listed-only knob tells a miss on the local list apart");
            face.Release();
            if (KnobGroup.Find("ui.typeface") is Knob<string> { HoldsListedOnly: true } typeface && Holdable(typeface))
                check.Expect(!Set("ui.typeface", "cx-selfcheck-no-such-family")
                    && Array.Exists(PolicyRefusals.All(), r => r.Key == "ui.typeface" && r.Reason.Contains("kept local", StringComparison.Ordinal)),
                    "a typeface this client does not list is refused as local-only (never relayed to the server)");
            Set("ui.look", "flat");
            check.Expect(KnobGroup.Find("ui.look")!.Enforced, "ui.look held before Clear");
            Clear();
            check.Expect(!KnobGroup.Find("ui.look")!.Enforced && releasedPrefix == "" && clearCalls == 1,
                "Clear releases held knobs, notifies handlers, and fires OnClear");
        }
        finally
        {
            Unhandle("cx-sc-h.");
            RemoveOnClear(onClearCb);
        }

        var windowKeys = new HashSet<string>();
        releasedPrefix = null;
        Handle("cx-sc-w.", (k, v) => v.Length == 0 ? windowKeys.Remove(k) : windowKeys.Add(k), p =>
        {
            releasedPrefix = p;
            windowKeys.RemoveWhere(k => ("cx-sc-w." + k).StartsWith(p, StringComparison.OrdinalIgnoreCase));
        }, () => "");
        try
        {
            Apply("cx-sc-w.inv!*=1\ncx-sc-w.inv!a=1\ncx-sc-w.inv2!a=1\ncx-sc-w.a=1");
            check.Expect(windowKeys.Count == 4 && releasedPrefix == null, "a window's '!*' key with a value reaches its handler and releases nothing");
            check.Expect(Apply("cx-sc-w.INV!*=") == 1 && releasedPrefix == "cx-sc-w.INV!" && windowKeys.SetEquals(["inv2!a", "a"]),
                "an empty '!*' key releases every key of that window and of no other");
        }
        finally { Unhandle("cx-sc-w."); }

        lock (_lock) { RustHost.PolicyResetPropsAndEpoch(); }
        int n = Apply("inv.gold.visible=0\ninv.title=Pack\nbad line\nother.x=2.5\n");
        check.Expect(n == 3 && Epoch > 0, "three lines applied, the malformed one skipped");
        check.Expect(!Bool("inv.gold.visible", true) && Str("inv.title", "") == "Pack" && Float("other.x", 0f) == 2.5f, "typed reads");
        check.Expect(Route("inv.drop") == PolicyRoute.Engine, "no route key = engine");
        Set("inv.drop.route", "server");
        check.Expect(Route("inv.drop") == PolicyRoute.Server, "route key read");
        Set("inv.*", "");
        check.Expect(!TryGet("inv.title", out _) && TryGet("other.x", out _), "prefix release");
        Set("*", "");
        check.Expect(Count == 0, "total release");
        int took = 0;
        for (int i = 0; i < 4097; i++) if (Set("p" + i, "1")) took++;
        check.Expect(took == 4096 && Count == 4096 && Set("p0", "2"), "4096 properties are held, the next new one is refused, a held one still changes");
        Set("*", "");
        for (int i = 0; i < 10_000; i++) { Set("q" + i, "1"); Set("q" + i, ""); }
        check.Expect(Stamps <= 8192, "the stamps of released keys stop growing at twice the property limit");
        Clear();
        log.Info(check.Ok ? "ServerPolicy.SelfCheck: passed" : "ServerPolicy.SelfCheck: FAILED");
    }
}
