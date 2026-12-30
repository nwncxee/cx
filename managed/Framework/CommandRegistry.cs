using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// The slash-command surface (bucket 1 of ADR 0013). Services register their own commands during
/// <see cref="IExtenderService.Initialize"/>; the chat input surface only hands text to
/// <see cref="TryDispatch"/> and echoes whatever comes back, so it knows nothing about any command.
/// </summary>
public sealed unsafe class CommandRegistry
{
    /// <summary>A command body. Takes the argument text after the name (lowercased, trimmed, may be empty) and returns
    /// the single line to echo back to the player, or null to stay silent.</summary>
    public delegate string? Handler(string args);

    /// <summary>One registered command, as enumeration sees it. <paramref name="Name"/> carries the leading slash,
    /// <paramref name="Aliases"/> dispatch to the same handler, <paramref name="Help"/> is the one line a listing
    /// prints, and <paramref name="Exempt"/> dispatches even while <see cref="Gate"/> is closed. While
    /// <paramref name="When"/> answers false the command is unknown, as if never registered.</summary>
    public sealed record Command(string Name, string[] Aliases, string Help, Handler Run, bool Exempt = false, Func<bool>? When = null);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_cmd_create();

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_cmd_destroy(nint h);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_cmd_norm(byte* rawPtr, nuint rawLen, byte* outBuf, nuint cap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cmd_register(
        nint h, byte* namePtr, nuint nameLen, byte* aliasesPackedPtr, nuint aliasesPackedLen, byte exempt,
        nuint* outSlot, byte* takenBuf, nuint takenCap, nuint* outTakenLen, byte* ownerBuf, nuint ownerCap, nuint* outOwnerLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cmd_lookup(
        nint h, byte* linePtr, nuint lineLen, byte gateOpen,
        nuint* outSlot, byte* fullBuf, nuint fullCap, nuint* outFullLen, nuint* outArgsStart, byte* outHasSpace);

    /// <summary>The one live registry every service registers into.</summary>
    public static readonly CommandRegistry Global = new();

    private readonly List<Command> _all = new();
    private nint _rust = cxrs_cmd_create();

    ~CommandRegistry()
    {
        if (_rust != 0)
        {
            cxrs_cmd_destroy(_rust);
            _rust = 0;
        }
    }

    /// <summary>Every registered command in registration order. Aliases are folded into their command, not
    /// listed separately.</summary>
    public IReadOnlyList<Command> Commands => _all;

    /// <summary>Log for refusals. Set once by the host; a refusal is an init-time collision between two
    /// services, and the command it costs would otherwise just not exist with no diagnostic anywhere.</summary>
    public ExtenderLog? Log;

    /// <summary>The command gate (<c>general.commands</c>): while it answers false, every command
    /// that is not <see cref="Command.Exempt"/> is unknown to <see cref="Lookup"/>, so BOTH entry points fall through.</summary>
    public Func<bool>? Gate;

    /// <summary>Register a command. Names are normalised: a leading slash is added if missing and the whole
    /// name is lowercased. Returns false and changes nothing if the name or any alias is already taken.</summary>
    public bool Register(string name, string help, Handler run, params string[] aliases)
        => Register(name, help, run, exempt: false, aliases);

    /// <summary><see cref="Register(string, string, Handler, string[])"/> with <paramref name="exempt"/>: the command
    /// dispatches even while <see cref="Gate"/> is closed.</summary>
    public bool Register(string name, string help, Handler run, bool exempt, params string[] aliases)
        => Register(name, help, run, exempt, null, aliases);

    /// <summary><see cref="Register(string, string, Handler, string[])"/> for a command that exists only while
    /// <paramref name="when"/> answers true.</summary>
    public bool Register(string name, string help, Handler run, Func<bool> when, params string[] aliases)
        => Register(name, help, run, exempt: false, when, aliases);

    private bool Register(string name, string help, Handler run, bool exempt, Func<bool>? when, string[] aliases)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(name);
        byte[] packedAliases = PackAliases(aliases);
        nuint slot = 0, takenLen = 0, ownerLen = 0;
        byte[] takenBuf = new byte[256];
        byte[] ownerBuf = new byte[256];
        byte ok;
        fixed (byte* np = nameBytes, ap = packedAliases, tb = takenBuf, ob = ownerBuf)
        {
            ok = cxrs_cmd_register(
                _rust, np, (nuint)nameBytes.Length, ap, (nuint)packedAliases.Length, exempt ? (byte)1 : (byte)0,
                &slot, tb, (nuint)takenBuf.Length, &takenLen, ob, (nuint)ownerBuf.Length, &ownerLen);
        }
        string canon = Norm(name);
        if (ok == 0)
        {
            string taken = takenLen <= (nuint)takenBuf.Length ? Encoding.UTF8.GetString(takenBuf, 0, (int)takenLen) : canon;
            string owner = ownerLen <= (nuint)ownerBuf.Length ? Encoding.UTF8.GetString(ownerBuf, 0, (int)ownerLen) : "";
            Log?.Info($"CommandRegistry: '{canon}' refused -- '{taken}' is already registered by "
                      + $"'{owner}' (first registration wins)");
            return false;
        }
        string[] alt = Array.ConvertAll(aliases, Norm);
        var cmd = new Command(canon, alt, help, run, exempt, when);
        while (_all.Count <= (int)slot) _all.Add(cmd);
        _all[(int)slot] = cmd;
        return true;
    }

    private static byte[] PackAliases(string[] aliases)
    {
        if (aliases.Length == 0) return Array.Empty<byte>();
        var list = new List<byte>(aliases.Length * 16);
        Span<byte> lb = stackalloc byte[4];
        foreach (string a in aliases)
        {
            byte[] ab = Encoding.UTF8.GetBytes(a);
            BinaryPrimitives.WriteUInt32LittleEndian(lb, (uint)ab.Length);
            list.Add(lb[0]); list.Add(lb[1]); list.Add(lb[2]); list.Add(lb[3]);
            list.AddRange(ab);
        }
        return list.ToArray();
    }

    /// <summary>Run the command named by the first token of <paramref name="text"/>. Returns false -- with no
    /// side effect -- when the text is not a slash command or names nothing registered.</summary>
    public bool TryDispatch(string text, out string? reply)
    {
        reply = null;
        if (!Lookup(text, out string cmd, out string args, out bool hasSpace, out Command? c)) return false;
        reply = c.Run(args);
        if (hasSpace && reply != null) Log?.Info($"[cmd] {cmd} -> {(reply.Length > 240 ? reply[..240] : reply)}");
        return true;
    }

    /// <summary>Whether <see cref="TryDispatch"/> WOULD handle <paramref name="text"/>, running nothing.</summary>
    public bool Knows(string text)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(text);
        nuint slot = 0, fullLen = 0, argsStart = 0;
        byte hasSpace = 0;
        byte gate = (Gate == null || Gate()) ? (byte)1 : (byte)0;
        fixed (byte* p = utf8)
            return cxrs_cmd_lookup(_rust, p, (nuint)utf8.Length, gate, &slot, null, 0, &fullLen, &argsStart, &hasSpace) != 0
                   && Exists(_all[(int)slot]);
    }

    private static bool Exists(Command c) => c.When == null || c.When();

    private bool Lookup(string text, out string cmd, out string args, out bool hasSpace, [NotNullWhen(true)] out Command? c)
    {
        cmd = ""; args = ""; hasSpace = false; c = null;
        byte[] utf8 = Encoding.UTF8.GetBytes(text);
        int cap = Math.Max(utf8.Length + 1, 256);
        byte[] fullBuf = new byte[cap];
        nuint slot = 0, fullLen = 0, argsStart = 0;
        byte sp = 0;
        byte gate = (Gate == null || Gate()) ? (byte)1 : (byte)0;
        byte found;
        fixed (byte* lp = utf8, fp = fullBuf)
            found = cxrs_cmd_lookup(_rust, lp, (nuint)utf8.Length, gate, &slot, fp, (nuint)cap, &fullLen, &argsStart, &sp);
        if (found == 0 || (int)slot >= _all.Count) return false;
        int fl = (int)fullLen;
        if (fl > cap)
        {
            fullBuf = new byte[fl];
            fixed (byte* lp = utf8, fp = fullBuf)
                cxrs_cmd_lookup(_rust, lp, (nuint)utf8.Length, gate, &slot, fp, (nuint)fl, &fullLen, &argsStart, &sp);
        }
        cmd = Encoding.UTF8.GetString(fullBuf, 0, fl);
        int aStart = (int)argsStart;
        args = sp != 0 && aStart < fl ? Encoding.UTF8.GetString(fullBuf, aStart, fl - aStart) : "";
        hasSpace = sp != 0;
        c = _all[(int)slot];
        return Exists(c);
    }

    private static string Norm(string n)
    {
        byte[] raw = Encoding.UTF8.GetBytes(n);
        Span<byte> buf = stackalloc byte[256];
        nuint need;
        fixed (byte* rp = raw, bp = buf)
            need = cxrs_cmd_norm(rp, (nuint)raw.Length, bp, 256);
        int len = (int)need;
        if (len <= 256) return Encoding.UTF8.GetString(buf[..len]);
        byte[] big = new byte[len];
        fixed (byte* rp = raw, bp = big)
            cxrs_cmd_norm(rp, (nuint)raw.Length, bp, (nuint)len);
        return Encoding.UTF8.GetString(big, 0, len);
    }

    /// <summary>Registration, lookup, case folding, argument passthrough, duplicate refusal and enumeration,
    /// off-device. Runs against a private instance so nothing it registers reaches the live surface.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var r = new CommandRegistry();
        string? seen = null;
        check.Expect(r.Register("/probe", "probe help", a => { seen = a; return "echo " + a; }, "/pb", "pb2"),
            "a fresh name registers");
        check.Expect(r.Register("/silent", "silent help", _ => null), "a second command registers");

        check.Expect(r.TryDispatch("/probe", out string? reply), "the canonical name dispatches");
        check.Expect(seen == "" && reply == "echo ", "no arguments means an empty argument string");
        check.Expect(r.TryDispatch("/pb x", out _) && seen == "x", "an alias dispatches to the same handler");
        check.Expect(r.TryDispatch("/pb2 x", out _) && seen == "x", "an alias without a slash is normalised");
        check.Expect(r.TryDispatch("/PROBE GAIN 2", out _) && seen == "gain 2",
            "the name is case-insensitive and the arguments arrive lowercased");
        check.Expect(r.TryDispatch("/probe  a  b  ", out _) && seen == "a  b",
            "the line is trimmed at the end; inner spacing is the handler's business");
        check.Expect(!r.TryDispatch("  /probe", out _), "a leading space means it was never a command (as before)");
        check.Expect(r.TryDispatch("/silent", out string? none) && none == null, "a handler may decline to echo");

        seen = null;
        check.Expect(!r.TryDispatch("/nosuch", out reply) && reply == null && seen == null,
            "an unknown command is not handled and runs nothing");
        check.Expect(!r.TryDispatch("/", out _), "a bare slash is not a command");
        check.Expect(!r.TryDispatch("hello", out _), "plain text is not a command");
        check.Expect(!r.TryDispatch("/probefoo", out _), "the name must match the whole first token");
        seen = null;
        check.Expect(r.Knows("/probe x") && r.Knows("/PB") && !r.Knows("/nosuch") && !r.Knows("hello") && seen == null,
            "Knows answers what TryDispatch would, and runs nothing");

        check.Expect(!r.Register("/probe", "dupe", _ => "stolen"), "a duplicate name is refused");
        check.Expect(!r.Register("/pb", "dupe", _ => "stolen"), "a duplicate alias is refused");
        check.Expect(!r.Register("/other", "dupe alias", _ => "stolen", "/probe"), "a new name with a taken alias is refused");
        check.Expect(r.TryDispatch("/probe", out reply) && reply == "echo ", "the first registration still owns the name");
        check.Expect(!r.TryDispatch("/other", out _), "the refused registration left nothing behind");

        check.Expect(r.Commands.Count == 2, "enumeration lists each command once, aliases folded in");
        check.Expect(r.Commands[0].Name == "/probe" && r.Commands[0].Help == "probe help", "enumeration carries name + help");
        check.Expect(r.Commands[0].Aliases.Length == 2 && r.Commands[0].Aliases[0] == "/pb"
            && r.Commands[0].Aliases[1] == "/pb2", "enumeration carries the normalised aliases");
        check.Expect(r.Commands[1].Name == "/silent", "enumeration is in registration order");

        bool open = false;
        r.Gate = () => open;
        check.Expect(r.Register("/door", "door help", _ => "opened", exempt: true), "an exempt command registers");
        seen = null;
        check.Expect(!r.TryDispatch("/probe x", out reply) && reply == null && seen == null && !r.Knows("/probe"),
            "a closed gate hides a command from both entry points and runs nothing");
        check.Expect(r.TryDispatch("/door", out reply) && reply == "opened" && r.Knows("/door"), "an exempt command passes a closed gate");
        open = true;
        check.Expect(r.TryDispatch("/probe x", out _) && seen == "x", "an open gate dispatches as before");
        check.Expect(r.Commands.Count == 3 && r.Commands[2].Exempt && !r.Commands[0].Exempt, "enumeration carries the exemption");

        bool there = false;
        check.Expect(r.Register("/tide", "tide help", _ => "in", () => there, "/td"), "a command with a condition registers");
        check.Expect(!r.TryDispatch("/tide", out reply) && reply == null && !r.Knows("/td"), "while its condition is false it is unknown");
        there = true;
        check.Expect(r.TryDispatch("/td", out reply) && reply == "in" && r.Knows("/tide"), "while its condition is true it dispatches");

        log.Info(check.Ok ? "CommandRegistry.SelfCheck: passed" : "CommandRegistry.SelfCheck: FAILED");
    }
}
