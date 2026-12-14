using System;
using System.Collections.Generic;
using System.Text;
using System.Threading;

namespace CX.Framework;

/// <summary>Which part of the policy a refused line was meant for.</summary>
public enum RefusalKind { Line, Knob, Window, Card, Style, Model, Held, Property }

/// <summary>One refused policy line: what the server sent and why the client did not take it.</summary>
public sealed record PolicyRefusal(int Seq, RefusalKind Kind, string Key, string Value, string Reason);

/// <summary>
/// Every policy line the client refused this session, kept for <c>/policy</c> (<c>docs/ui-policy-contract.md</c>). One entry per key, the
/// latest reason. Bounded in count and bytes: the oldest entry goes first and <see cref="Dropped"/> counts them, so a hostile server cannot
/// grow it. A key set again to a good value, or released, loses its entry.
/// </summary>
public static class PolicyRefusals
{
    /// <summary>Most entries held.</summary>
    public const int MaxEntries = 64;
    /// <summary>Most UTF-8 bytes of key, value and reason held in total.</summary>
    public const int MaxBytes = 8192;
    /// <summary>Longest key, value and reason kept, in characters; the rest is cut.</summary>
    public const int MaxKey = 96, MaxValue = 64, MaxReason = 160;

    /// <summary>The number of the newest refusal; it starts again from 0 in a new session.</summary>
    internal static int LastSeq => RustHost.PolicyRefusalLastSeq;

    /// <summary>Appends to <paramref name="into"/> each refusal still held whose number is above <paramref name="seq"/>.</summary>
    internal static void Since(int seq, List<PolicyRefusal> into)
    {
        foreach (PolicyRefusal e in RustHost.PolicyRefusalAll())
            if (e.Seq > seq) into.Add(e);
    }

    /// <summary>Entries older than the ceiling allows, gone.</summary>
    public static int Dropped => RustHost.PolicyRefusalDropped;

    /// <summary>Record that <paramref name="key"/> was refused. The same key, value and reason again changes nothing.
    /// <paramref name="localOnly"/>: the cause is the player's own machine, so the refusal is listed here but never relayed
    /// to the server as a <c>refused</c> event, which would let it probe local state one line at a time.</summary>
    public static void Add(RefusalKind kind, string key, string value, string reason, bool localOnly = false)
        => RustHost.PolicyRefusalAdd(kind, key, value, reason, localOnly);

    /// <summary>The key was set to something good or released: its refusal no longer stands.</summary>
    public static void Forget(string key) => RustHost.PolicyRefusalForget(key);

    /// <summary>Drops every refusal whose key starts with <paramref name="prefix"/>; an empty prefix is a new session.</summary>
    public static void ForgetPrefix(string prefix) => RustHost.PolicyRefusalForgetPrefix(prefix);

    /// <summary>The refusals held, oldest first.</summary>
    public static PolicyRefusal[] All() => RustHost.PolicyRefusalAll();

    /// <summary>The <c>/policy</c> lines for the refusals: nothing when there are none.</summary>
    public static void Report(StringBuilder sb)
    {
        PolicyRefusal[] all = All();
        int dropped = Dropped;
        if (all.Length == 0 && dropped == 0) return;
        sb.Append("\nrefused: ").Append(all.Length).Append(" line(s)");
        if (dropped > 0) sb.Append(", ").Append(dropped).Append(" older one(s) dropped");
        foreach (PolicyRefusal e in all)
            sb.Append("\n  [").Append(e.Kind.ToString().ToLowerInvariant()).Append("] ").Append(e.Key).Append('=').Append(e.Value).Append(" -- ").Append(e.Reason);
    }

    /// <summary>The part of the policy a key belongs to, by its prefix.</summary>
    public static RefusalKind KindOf(string key) => RustHost.PolicyRefusalKindOf(key);

    /// <summary>
    /// Oracle: hand-written expected refusals for a hand-written payload, and the ceilings as literals. Mutates and then clears the
    /// session's policy, as <see cref="ServerPolicy.SelfCheck"/> does.
    /// </summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        ServerPolicy.Clear();
        ServerPolicy.Apply("no equals sign\nheld.opacity=abc\ninv.ok=1");
        PolicyRefusal[] got = All();
        check.Expect(got.Length == 1 && got[0].Kind == RefusalKind.Line && got[0].Key == "no equals sign" && got[0].Reason == "no '=' in the line",
                     "a line with no = is refused whole, the other two are kept");
        ServerPolicy.Float("held.opacity", 0.9f);
        got = All();
        check.Expect(got.Length == 2 && got[1].Kind == RefusalKind.Held && got[1].Value == "abc" && got[1].Reason == "not a number",
                     "a held key that is not a number is refused when read");
        ServerPolicy.Float("held.opacity", 0.9f);
        check.Expect(All().Length == 2 && All()[1].Seq == got[1].Seq, "the same refusal read again adds nothing");
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 100; i++) Add(RefusalKind.Held, "HELD.opacity", "abc", "not a number");
        check.Expect(before.Delta() == 0, "the same refusal again allocates nothing");
        ServerPolicy.Set("held.opacity", "0.5");
        check.Expect(All().Length == 1, "a good value clears the key's refusal");
        var text = new StringBuilder();
        PolicyRefusals.Report(text);
        check.Expect(text.ToString() == "\nrefused: 1 line(s)\n  [line] no equals sign= -- no '=' in the line", "the report lists them");
        ServerPolicy.Clear();
        ServerPolicy.Apply("card.t={\"blocks\":{}}\ncardstyle={\"glow\":\"#12345\"}");
        got = All();
        check.Expect(got.Length == 2 && got[0].Kind == RefusalKind.Card && got[0].Key == "card.t" && got[0].Value == "{\"blocks\":{}}" && got[0].Reason.Length > 0
                     && got[1].Kind == RefusalKind.Style && got[1].Key == "cardstyle" && got[1].Value == "{\"glow\":\"#12345\"}" && got[1].Reason.Length > 0,
                     "a card that does not parse and a style that does not parse are refused, each under its own kind");
        ServerPolicy.Apply("card.t={\"blocks\":[]}\ncardstyle={\"glow\":\"#12345678\"}");
        check.Expect(All().Length == 0, "a good card and a good style clear their refusals");
        ServerPolicy.Apply("card.t={\"blocks\":{}}\ncardstyle={\"glow\":\"#12345\"}\ncard.*=");
        got = All();
        check.Expect(got.Length == 1 && got[0].Kind == RefusalKind.Style, "releasing the cards clears the card refusal and leaves the style's");
        ServerPolicy.Apply("cardstyle=");
        check.Expect(All().Length == 0, "releasing the style clears its refusal");
        check.Expect(KindOf("nameplatestyle") == RefusalKind.Style, "nameplatestyle classifies under RefusalKind.Style");
        ServerPolicy.Set("model.k.fitzone", "x");
        ServerPolicy.Float("model.k.fitzone", 0f);
        ServerPolicy.Set("nui.w.opacity", "y");
        ServerPolicy.Float("nui.w.opacity", 1f);
        got = All();
        check.Expect(got.Length == 2 && got[0].Kind == RefusalKind.Model && got[0].Key == "model.k.fitzone" && got[1].Kind == RefusalKind.Window && got[1].Key == "nui.w.opacity",
                     "a model key and a window key a reader could not use are recorded under their kinds");
        ServerPolicy.Set("model.k.fitzone", "0.5");
        check.Expect(All().Length == 1 && All()[0].Kind == RefusalKind.Window, "a good re-send of a model key clears its refusal");
        ServerPolicy.Set("model.k.fitzone", "x");
        ServerPolicy.Float("model.k.fitzone", 0f);
        ServerPolicy.Apply("model.k.*=\nnui.w.*=");
        check.Expect(All().Length == 0, "releasing a model's keys and a window's keys clears their refusals");
        ServerPolicy.Clear();
        ServerPolicy.Apply(string.Join('\n', System.Linq.Enumerable.Repeat("a=1", 513)));
        check.Expect(All().Length == 1 && All()[0].Key == "(whole message)" && All()[0].Reason == "more than 512 lines", "a message over 512 lines is refused whole");
        ServerPolicy.Clear();
        check.Expect(All().Length == 0, "a new session holds none");
        for (int i = 0; i < 1000; i++) Add(RefusalKind.Property, "k" + i, "v", "r");
        check.Expect(All().Length == 64 && Dropped == 936 && All()[0].Key == "k936", "1000 refusals keep the newest 64");
        ServerPolicy.Clear();
        string big = new('x', 5000);
        for (int i = 0; i < 100; i++) Add(RefusalKind.Property, big + i, big, big);
        PolicyRefusal[] fat = All();
        int bytes = 0;
        foreach (PolicyRefusal e in fat) bytes += Encoding.UTF8.GetByteCount(e.Key + e.Value + e.Reason);
        check.Expect(bytes <= 8192 && fat.Length <= 64 && fat[0].Key.Length == 96 && fat[0].Value.Length == 64 && fat[0].Reason.Length == 160,
                     "long text is cut and the total stays under 8192 bytes");
        ServerPolicy.Clear();
        log.Info(check.Ok ? "PolicyRefusals.SelfCheck: passed" : "PolicyRefusals.SelfCheck: FAILED");
    }
}
