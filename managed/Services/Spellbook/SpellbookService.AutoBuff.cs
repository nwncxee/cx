using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>The loaded character's auto-buff sequences, and the run in progress if there is one. The run holds
/// its own copy of the steps, so editing a sequence never changes what is already being cast.</summary>
internal sealed class AutoBuffState
{
    public readonly List<string> Names = new();
    public string Active = "";
    public readonly List<CxBuffStep> Steps = new(SpellbookStore.MaxBuffSteps);
    public CxBuffRun Run;
    public readonly CxBuffStep[] RunSteps = new CxBuffStep[SpellbookStore.MaxBuffSteps];
    public string RunName = "";
    public string RunCharKey = "";
    public long NextPollMs;

    public bool Running => Run.Phase != 0;

    /// <summary>The step being cast when the running sequence is the selected one, else -1.</summary>
    public int RunningStep
        => Running && string.Equals(RunName, Active, StringComparison.OrdinalIgnoreCase) ? Run.Step : -1;
}

/// <summary>Auto-buff: named sequences of spells cast on the caster one after the other. The pacing and the stored
/// form are <c>cx_core::services::autobuff</c>; this is the store, cast, and notice glue around them.</summary>
public sealed partial class SpellbookService
{
    /// <summary>How often a run reads the character's remaining uses.</summary>
    private const long BuffPollMs = 200;
    /// <summary>How long a sent cast may stay unspent before the run gives up: the round already in progress, the
    /// cast's own round, and a margin for a slow server. Moving cancels the queued cast, so this is also how a
    /// player's own interruption ends the run.</summary>
    private const long BuffStallMs = 15000;
    private const string DefaultBuffSeq = "Buffs";

    internal sealed record BuffAddTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, bool Spontaneous);

    private static void WireBuffCallbacks()
    {
        _s.Book.Buffs = _s.Buffs;
        _s.Book.OnBuffSelect = BuffSelect;
        _s.Book.OnBuffNew = name => BuffNew(name, quiet: false);
        _s.Book.OnBuffDelete = BuffDelete;
        _s.Book.OnBuffRunToggle = BuffRunToggle;
        _s.Book.OnBuffMove = BuffMove;
        _s.Book.OnBuffRemove = BuffRemove;
    }

    /// <summary>The key sequences are filed under, or "" while the roster has not named the character yet.</summary>
    private static string BuffCharKey()
    {
        string ck = _s.Snap.CharacterKey;
        return !string.IsNullOrEmpty(ck) && PlayerIdentity.HasCharacter(ck) ? ck : "";
    }

    private static void BuffReload()
    {
        AutoBuffState b = _s.Buffs;
        b.Names.Clear();
        b.Steps.Clear();
        b.Active = "";
        string ck = BuffCharKey();
        if (ck.Length == 0) return;
        b.Names.AddRange(SpellbookStore.ListBuffSeqs(ck));
        b.Active = FindBuffName(b.Names, SpellbookStore.LoadActiveBuffSeq(ck)) ?? (b.Names.Count > 0 ? b.Names[0] : "");
        BuffLoadSteps(ck);
    }

    internal static string? FindBuffName(List<string> names, string name)
    {
        if (name.Length == 0) return null;
        string safe = SpellbookStore.SafeKey(name);
        for (int i = 0; i < names.Count; i++)
            if (string.Equals(names[i], name, StringComparison.OrdinalIgnoreCase)
                || string.Equals(names[i], safe, StringComparison.OrdinalIgnoreCase))
                return names[i];
        return null;
    }

    private static void BuffLoadSteps(string ck)
    {
        AutoBuffState b = _s.Buffs;
        b.Steps.Clear();
        if (b.Active.Length == 0) return;
        Span<CxBuffStep> buf = stackalloc CxBuffStep[SpellbookStore.MaxBuffSteps];
        int n = SpellbookStore.LoadBuffSeq(ck, b.Active, buf);
        for (int i = 0; i < n; i++) b.Steps.Add(buf[i]);
    }

    private static void BuffSaveSteps(string ck)
    {
        AutoBuffState b = _s.Buffs;
        if (b.Active.Length == 0) return;
        Span<CxBuffStep> buf = stackalloc CxBuffStep[SpellbookStore.MaxBuffSteps];
        int n = Math.Min(b.Steps.Count, buf.Length);
        for (int i = 0; i < n; i++) buf[i] = b.Steps[i];
        SpellbookStore.SaveBuffSeq(ck, b.Active, buf[..n]);
    }

    private static void BuffSelect(string name)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        string? found = FindBuffName(b.Names, name);
        if (ck.Length == 0 || found == null) return;
        b.Active = found;
        SpellbookStore.SaveActiveBuffSeq(ck, found);
        BuffLoadSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.Button);
    }

    private static bool BuffNew(string name, bool quiet)
    {
        AutoBuffState b = _s.Buffs;
        EnsureCharLoaded();
        string ck = BuffCharKey();
        if (ck.Length == 0)
        {
            Notice.Show(_s.Log, "Auto-buff: no character is loaded yet");
            return false;
        }
        string safe = SpellbookStore.SafeKey(name);
        string? existing = FindBuffName(b.Names, safe);
        if (existing != null)
        {
            BuffSelect(existing);
            return true;
        }
        b.Names.Add(safe);
        b.Names.Sort(StringComparer.OrdinalIgnoreCase);
        b.Active = safe;
        b.Steps.Clear();
        BuffSaveSteps(ck);
        SpellbookStore.SaveActiveBuffSeq(ck, safe);
        if (!quiet)
        {
            SpellbookNative.PlaySound(SpellSounds.LearnSpell);
            Notice.Show(_s.Log, $"Auto-buff: created sequence '{safe}'");
        }
        return true;
    }

    private static void BuffDelete()
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        if (ck.Length == 0 || b.Active.Length == 0)
        {
            SpellbookNative.PlaySound(SpellSounds.Empty);
            return;
        }
        string gone = b.Active;
        if (b.Running && string.Equals(b.RunName, gone, StringComparison.OrdinalIgnoreCase)) BuffStop("stopped");
        SpellbookStore.DeleteBuffSeq(ck, gone);
        b.Names.Remove(gone);
        b.Active = b.Names.Count > 0 ? b.Names[0] : "";
        SpellbookStore.SaveActiveBuffSeq(ck, b.Active);
        BuffLoadSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.SpellErase);
        Notice.Show(_s.Log, $"Auto-buff: deleted sequence '{gone}'");
    }

    private static void BuffAddStep(uint spellId, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
        AutoBuffState b = _s.Buffs;
        EnsureCharLoaded();
        string ck = BuffCharKey();
        SpellInfo? info = SpellbookNative.GetSpellInfo(spellId);
        string spell = MetaMagicDef.FormatSpellName(info?.Name ?? $"Spell #{spellId}", meta);
        if (ck.Length == 0 || info is { Hostile: true } || !MetaMagicDef.IsValidSingle(meta))
        {
            SpellbookNative.PlaySound(SpellSounds.Empty);
            Notice.Show(_s.Log, ck.Length == 0
                ? "Auto-buff: no character is loaded yet"
                : $"Auto-buff: {spell} is not a spell to cast on yourself");
            return;
        }
        if (b.Active.Length == 0 && !BuffNew(DefaultBuffSeq, quiet: true)) return;
        if (b.Steps.Count >= SpellbookStore.MaxBuffSteps)
        {
            SpellbookNative.PlaySound(SpellSounds.Empty);
            Notice.Show(_s.Log, $"Auto-buff: '{b.Active}' is full ({SpellbookStore.MaxBuffSteps} spells)");
            return;
        }
        b.Steps.Add(new CxBuffStep
        {
            SpellId = spellId,
            ClassIdx = classIdx,
            DomainLevel = domainLevel,
            Meta = meta,
            Flags = spontaneous ? (byte)1 : (byte)0,
        });
        BuffSaveSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.QuickAdd);
        Notice.Show(_s.Log, $"Auto-buff: added {spell} to '{b.Active}' ({b.Steps.Count})");
    }

    private static void BuffRemove(int index)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        if (ck.Length == 0 || (uint)index >= (uint)b.Steps.Count) return;
        b.Steps.RemoveAt(index);
        BuffSaveSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.SpellErase);
    }

    private static void BuffMove(int index, int delta)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        int to = index + delta;
        if (ck.Length == 0 || (uint)index >= (uint)b.Steps.Count || (uint)to >= (uint)b.Steps.Count) return;
        (b.Steps[index], b.Steps[to]) = (b.Steps[to], b.Steps[index]);
        BuffSaveSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.Button);
    }

    private static void BuffRunToggle()
    {
        if (_s.Buffs.Running) { BuffStop("stopped"); return; }
        string msg = BuffStart("");
        if (msg.Length > 0) Notice.Show(_s.Log, msg);
    }

    /// <summary>Start running sequence <paramref name="name"/>, or the selected one for ""; the answer is what to tell
    /// the player.</summary>
    private static string BuffStart(string name)
    {
        AutoBuffState b = _s.Buffs;
        if (!SpellbookKnobs.Enabled.V || !GameGate.InGame) return "Auto-buff: the spellbook is off (spellbook.enabled)";
        SpellbookNative.FillSnapshot(_s.Snap);
        EnsureCharLoaded();
        string ck = BuffCharKey();
        if (ck.Length == 0 || !SpellbookNative.CastReady || _s.Snap.PlayerOid == TargetSnapshot.Invalid)
            return "Auto-buff: casting is not available right now";
        string? seq = name.Length == 0 ? (b.Active.Length > 0 ? b.Active : null) : FindBuffName(b.Names, name);
        if (seq == null)
            return name.Length == 0
                ? "Auto-buff: no sequence yet -- right-click a spell and choose Add to Buff Sequence"
                : $"Auto-buff: no sequence named '{name}'";
        if (b.Running) BuffStop("stopped");

        int n;
        if (string.Equals(seq, b.Active, StringComparison.OrdinalIgnoreCase))
        {
            n = b.Steps.Count;
            b.Steps.CopyTo(b.RunSteps);
        }
        else
        {
            n = SpellbookStore.LoadBuffSeq(ck, seq, b.RunSteps);
        }
        if (n == 0) return $"Auto-buff: '{seq}' is empty -- right-click a spell and choose Add to Buff Sequence";

        b.Run = RustHost.SpellBuffRunStart(n);
        b.RunName = seq;
        b.RunCharKey = ck;
        b.NextPollMs = 0;
        SpellbookNative.PlaySound(SpellSounds.Cast);
        return $"Auto-buff: running '{seq}' ({n} spells)";
    }

    private static void BuffStop(string why)
    {
        AutoBuffState b = _s.Buffs;
        if (!b.Running) return;
        int cast = b.Run.Cast;
        b.Run = default;
        Notice.Show(_s.Log, $"Auto-buff: '{b.RunName}' {why} ({cast} cast)");
    }

    /// <summary>Advance the run in progress. Called from the frame's draw roll-call, so it does nothing but compare
    /// a flag while no run is on, and reads the character at most every <see cref="BuffPollMs"/> while one is.</summary>
    private static void BuffTick()
    {
        AutoBuffState b = _s.Buffs;
        if (!b.Running) return;
        long now = Environment.TickCount64;
        if (now < b.NextPollMs) return;
        b.NextPollMs = now + BuffPollMs;
        if (!SpellbookKnobs.Enabled.V || !GameGate.InGame) { BuffStop("stopped"); return; }
        if (!SpellbookNative.FillSnapshot(_s.Snap)) return;
        if (!string.Equals(_s.Snap.CharacterKey, b.RunCharKey, StringComparison.Ordinal)) { BuffStop("stopped"); return; }

        CxBuffStep st = default;
        SpellInfo? info = null;
        byte uses = 0;
        if (b.Run.Step < b.Run.Count)
        {
            st = b.RunSteps[b.Run.Step];
            info = SpellbookNative.GetSpellInfo(st.SpellId);
            uses = _s.Snap.UsesLeftFor(st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta,
                info?.EffectiveMasterId ?? uint.MaxValue, info?.AllowedMeta ?? (byte)0);
        }

        switch (RustHost.SpellBuffRunTick(ref b.Run, now, uses, BuffStallMs))
        {
            case RustHost.BuffAct.Cast:
                SpellbookNative.CastSpell(_s.Snap, st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta,
                    spontaneous: (st.Flags & 1) != 0, forceSelf: true);
                break;
            case RustHost.BuffAct.Done:
                Notice.Show(_s.Log, b.Run.Skipped > 0
                    ? $"Auto-buff: '{b.RunName}' finished ({b.Run.Cast} cast, {b.Run.Skipped} had no uses left)"
                    : $"Auto-buff: '{b.RunName}' finished ({b.Run.Cast} cast)");
                break;
            case RustHost.BuffAct.Stalled:
                SpellbookNative.PlaySound(SpellSounds.Empty);
                Notice.Show(_s.Log,
                    $"Auto-buff: '{b.RunName}' stopped at {info?.Name ?? $"Spell #{st.SpellId}"}, which was not cast ({b.Run.Cast} cast)");
                break;
        }
    }

    private static CascadeItem[] BuildBuffAddSubItems(SpellInfo parent, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
        uint[] subs = parent.SubSpells;
        var items = new CascadeItem[subs.Length];
        for (int i = 0; i < subs.Length; i++)
        {
            SpellInfo? sub = SpellbookNative.GetSpellInfo(subs[i]);
            items[i] = new CascadeItem(sub?.Name ?? $"Spell #{subs[i]}", icon: sub?.Icon ?? "",
                disabled: sub is { Hostile: true },
                tag: new BuffAddTag(subs[i], classIdx, domainLevel, meta, spontaneous));
        }
        return items;
    }

    private static string BuffCommand(string args)
    {
        if (!SpellbookKnobs.Enabled.V) return "Enable spellbook.enabled first (/spellbook enabled on)";
        string arg = args.Trim();
        if (arg.Equals("stop", StringComparison.OrdinalIgnoreCase))
        {
            if (!_s.Buffs.Running) return "Auto-buff: nothing is running";
            BuffStop("stopped");
            return "";
        }
        if (arg.Equals("list", StringComparison.OrdinalIgnoreCase))
        {
            SpellbookNative.FillSnapshot(_s.Snap);
            EnsureCharLoaded();
            return _s.Buffs.Names.Count == 0
                ? "Auto-buff: no sequences yet -- right-click a spell and choose Add to Buff Sequence"
                : "Auto-buff sequences: " + string.Join(", ", _s.Buffs.Names);
        }
        return BuffStart(arg);
    }
}
