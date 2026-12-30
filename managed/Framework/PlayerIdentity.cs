using System;
using System.Text;
using CX.Engine;

namespace CX.Framework;

/// <summary>Who is playing where, for per-character persisted state such as the radial layout: the connected server's
/// <c>ip:port</c> and the character's file on its vault, or its name when it has none. Cold reads through the app
/// object; the address call heap-allocates a CExoString. Empty parts when not in a game.</summary>
public static unsafe class PlayerIdentity
{
    private const int MaxNameLen = 128;
    /// <summary>The most roster entries a walk trusts; a count past it is not a roster.</summary>
    internal const int MaxPlayers = 256;
    private static readonly IntPtr _appMgr = Native.Sym(SymbolMap.AppManager);
    /// <summary>Present iff the client exports <see cref="SymbolMap.GetServerNetworkAddress"/>; the by-value call
    /// itself has no pointer to null-check, the generator hides the per-OS sret order behind it.</summary>
    private static readonly IntPtr _serverAddress = Native.Sym(SymbolMap.GetServerNetworkAddress);
    /// <summary>Present iff the client exports <see cref="SymbolMap.GetSessionName"/>.</summary>
    private static readonly IntPtr _sessionName = Native.Sym(SymbolMap.GetSessionName);
    private const byte TypeCreature = 5;

    /// <summary>The live CClientExoApp, or zero before the app exists.</summary>
    public static IntPtr App()
    {
        IntPtr app = ClientApi.LiveExoApp;
        if (app != IntPtr.Zero) return app;
        if (_appMgr == IntPtr.Zero) return IntPtr.Zero;
        IntPtr mgr = *(IntPtr*)_appMgr;
        return mgr != IntPtr.Zero ? *(IntPtr*)mgr : IntPtr.Zero;
    }

    /// <summary>The live app's internals, or a null view before the app exists.</summary>
    private static CClientExoAppInternal Internal()
    {
        IntPtr app = App();
        return app == IntPtr.Zero ? default : new CClientExoApp(app).Internal;
    }

    /// <summary>"a.b.c.d:port" of the connected server, "" when not connected (the main menu returns an empty
    /// string; through the master-server relay it is the relay's address).</summary>
    public static string ServerAddress()
    {
        CClientExoAppInternal intern = Internal();
        if (intern.IsNull || _serverAddress == IntPtr.Zero) return "";
        CNetLayer net = intern.NetLayer;
        if (net.IsNull) return "";
        byte* exo = stackalloc byte[16];
        for (int i = 0; i < 16; i++) exo[i] = 0;   // the dtor below frees whatever buffer lands here
        net.GetServerNetworkAddress(exo);
        string s = SanitizePart(Text(*(byte**)exo, *(uint*)(exo + 8)));
        Native.DestroyExoString((IntPtr)exo);
        return s;
    }

    /// <summary>Human-readable connected server/session name from <c>CNetLayer::GetSessionName</c>, falling back to
    /// <see cref="ServerAddress"/>, and <c>"Singleplayer"</c> when in a module with neither.</summary>
    public static string ServerName()
    {
        CClientExoAppInternal intern = Internal();
        if (!intern.IsNull && _sessionName != IntPtr.Zero)
        {
            CNetLayer net = intern.NetLayer;
            if (!net.IsNull)
            {
                byte* exo = stackalloc byte[16];
                for (int i = 0; i < 16; i++) exo[i] = 0;
                net.GetSessionName(exo);
                string s = SanitizePart(Text(*(byte**)exo, *(uint*)(exo + 8))).Trim();
                Native.DestroyExoString((IntPtr)exo);
                if (s.Length > 0) return s;
            }
        }
        string addr = ServerAddress();
        if (addr.Length > 0) return addr;
        return GameGate.InModule ? "Singleplayer" : "";
    }

    /// <summary>The local player's roster entry (CNWCPlayer*): the one whose creature id is the local creature's.
    /// Zero when there is no local creature (not in a module). Chat's tell resolver and the radial key share it.</summary>
    public static IntPtr LocalPlayer()
    {
        CClientExoAppInternal intern = Internal();
        if (intern.IsNull) return IntPtr.Zero;
        uint localObj = intern.PlayerCreatureId;
        return localObj == 0 ? IntPtr.Zero : PlayerOf(intern, localObj);
    }

    /// <summary>True when <paramref name="id"/> is a creature some player in the roster plays, the local one too: what
    /// the engine's GetPlayerByGameObjectID finds, which the default action on a creature refuses to talk to.</summary>
    public static bool IsPlayerCreature(uint id)
    {
        CClientExoAppInternal intern = Internal();
        return !intern.IsNull && PlayerOf(intern, id) != IntPtr.Zero;
    }

    /// <summary>The roster entry (CNWCPlayer*) that plays creature <paramref name="id"/>, or zero when none does or the
    /// roster does not read as one.</summary>
    private static IntPtr PlayerOf(CClientExoAppInternal intern, uint id)
    {
        IntPtr listBase = intern.Players;
        int count = intern.PlayerCount;
        if (listBase == IntPtr.Zero || count <= 0 || count > MaxPlayers) return IntPtr.Zero;
        for (int i = 0; i < count; i++)
        {
            var player = new CNWCPlayer(*(IntPtr*)(listBase + i * 8));
            if (!player.IsNull && player.CreatureId == id) return player.Ptr;
        }
        return IntPtr.Zero;
    }

    /// <summary>The local <c>CNWCCreature*</c> when it exists and carries a stats block (what the engine's own
    /// menu ctors gate on), else zero.</summary>
    public static IntPtr Creature()
    {
        IntPtr app = App();
        if (app == IntPtr.Zero || EngineFn.GetGameObject == null) return IntPtr.Zero;
        var exoApp = new CClientExoApp(app);
        CClientExoAppInternal intern = exoApp.Internal;
        if (intern.IsNull) return IntPtr.Zero;
        uint localObj = intern.PlayerCreatureId;
        if (localObj == 0) return IntPtr.Zero;
        var obj = new CNWCObject(exoApp.GetGameObject(localObj).Ptr);
        if (obj.IsNull || obj.Type != TypeCreature) return IntPtr.Zero;
        return new CNWCCreature(obj.Ptr).Stats.IsNull ? IntPtr.Zero : obj.Ptr;
    }

    /// <summary>The local creature's "First Last" (either half alone when the other is empty), "" when there is
    /// no local creature. The name others see: a disguise (<c>CNWCCreature::SetName</c>) overwrites both halves.</summary>
    public static string CharacterName()
    {
        IntPtr obj = Creature();
        if (obj == IntPtr.Zero) return "";
        CNWCCreatureStats stats = new CNWCCreature(obj).Stats;
        string first = SanitizePart(Text((byte*)stats.FirstName, stats.FirstNameLen)).Trim();
        string last = SanitizePart(Text((byte*)stats.LastName, stats.LastNameLen)).Trim();
        return first.Length == 0 ? last : last.Length == 0 ? first : first + " " + last;
    }

    /// <summary>Strip CR/LF and C0/DEL/C1 control characters from an engine identity component so neither
    /// <c>cx.cfg</c> values nor log lines can carry injected control bytes while preserving existing printable keys.</summary>
    public static string SanitizePart(string? raw)
    {
        if (string.IsNullOrEmpty(raw)) return "";
        bool clean = true;
        for (int i = 0; i < raw.Length; i++)
        {
            char c = raw[i];
            if (c < ' ' || c == '\u007F' || (c >= '\u0080' && c <= '\u009F')) { clean = false; break; }
        }
        if (clean) return raw;
        var sb = new StringBuilder(raw.Length);
        for (int i = 0; i < raw.Length; i++)
        {
            char c = raw[i];
            if (c >= ' ' && c != '\u007F' && !(c >= '\u0080' && c <= '\u009F')) sb.Append(c);
        }
        return sb.ToString();
    }

    /// <summary>Short non-reversible hash tag for logging an identity or player handle without exposing server
    /// IP/port or character names in public <c>cx.log</c> attachments.</summary>
    public static string LogTag(string? value)
    {
        if (string.IsNullOrEmpty(value)) return "none";
        byte[] digest = Sha256.HashData(Encoding.UTF8.GetBytes(value));
        return Convert.ToHexString(digest.AsSpan(0, 4)).ToLowerInvariant();
    }

    /// <summary>Server and character as one key: <c>server| ~file</c> for a character on the server's vault, which a
    /// disguise or rename leaves alone, else <c>server|name</c>. The character half is empty until the creature exists.</summary>
    public static string Key() => Key(out _);

    /// <summary><see cref="Key()"/>, and in <paramref name="nameKey"/> the <c>server|name</c> key of the name shown now.</summary>
    public static string Key(out string nameKey)
    {
        string server = ServerAddress();
        nameKey = server + Sep + CharacterName();
        return Creature() == IntPtr.Zero ? nameKey : KeyFor(server, SanitizePart(RustHost.LoginVaultFile(server)), nameKey);
    }

    internal static string KeyFor(string server, string vaultFile, string nameKey)
        => vaultFile.Length == 0 ? nameKey : server + Sep + VaultMark + vaultFile.ToLowerInvariant();

    /// <summary>True when a <see cref="Key()"/> names its character by vault file.</summary>
    internal static bool IsVaultKey(string key)
    {
        int sep = key.IndexOf(Sep, StringComparison.Ordinal);
        return sep >= 0 && key.AsSpan(sep + Sep.Length).StartsWith(VaultMark);
    }

    /// <summary>True when a <see cref="Key()"/> carries a character (the roster had the local player).</summary>
    public static bool HasCharacter(string key) => !key.EndsWith(Sep, StringComparison.Ordinal);
    internal const string Sep = "|";
    /// <summary>Marks a vault file. <see cref="CharacterName"/> trims its halves, so no name starts with this.</summary>
    internal const string VaultMark = " ~";

    /// <summary>Engine bytes as chars one-to-one, as the roster and the plate read them.</summary>
    private static string Text(byte* buf, uint len)
        => buf == null || len == 0 || len > MaxNameLen ? "" : Encoding.Latin1.GetString(buf, (int)len);
}
