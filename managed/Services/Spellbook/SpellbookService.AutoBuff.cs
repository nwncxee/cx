using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Interact;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>The loaded character's auto-buff sequences, and the run in progress if there is one. The run holds
/// its own copy of the steps, so editing a sequence never changes what is already being cast.</summary>
internal sealed class AutoBuffState
{
    /// <summary>One sequence's hotkey: the stored chord and what it parses to.</summary>
    internal readonly record struct KeyBind(string Name, string Chord, int Code, int Mods);

    public readonly List<string> Names = new();
    /// <summary>The sequences that have a hotkey; one without is not listed.</summary>
    public readonly List<KeyBind> Keys = new();
    public string Active = "";
    public readonly List<CxBuffStep> Steps = new(SpellbookStore.MaxBuffSteps);
    public CxBuffRun Run;
    public readonly CxBuffStep[] RunSteps = new CxBuffStep[SpellbookStore.MaxBuffSteps];
    public string RunName = "";
    public string RunCharKey = "";
    public long NextPollMs;

    public bool Running => Run.Phase != 0;

    /// <summary>The selected sequence's hotkey as stored, or "" when it has none.</summary>
    public string ActiveKey
    {
        get
        {
            foreach (KeyBind k in Keys)
                if (string.Equals(k.Name, Active, StringComparison.OrdinalIgnoreCase)) return k.Chord;
            return "";
        }
    }

    /// <summary>The step being cast when the running sequence is the selected one, else -1.</summary>
    public int RunningStep
        => Running && string.Equals(RunName, Active, StringComparison.OrdinalIgnoreCase) ? Run.Step : -1;
}

/// <summary>Auto-buff: named sequences of spells, feats and spell-like abilities used on the caster one after the other. The pacing and the stored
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

    /// <summary>Add this spell to sequence <see cref="Seq"/>; "" asks for a new sequence.</summary>
    internal sealed record BuffAddTag(string Seq, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, bool Spontaneous);
    /// <summary>A feat or spell-like ability picked from the Buffs tab's add menu.</summary>
    internal sealed record BuffActionTag(byte Kind, uint Id, byte CasterLevel, ushort Sub = 0);
    /// <summary>A sequence picked for a spell that still has to say which of its sub-spells is meant.</summary>
    internal sealed record BuffSeqPickTag(string Seq, SpellInfo Parent, byte ClassIdx, byte DomainLevel, byte Meta, bool Spontaneous);

    private static void WireBuffCallbacks()
    {
        _s.Book.Buffs = _s.Buffs;
        _s.Book.OnBuffSelect = BuffSelect;
        _s.Book.OnBuffNew = name => BuffNew(name, quiet: false);
        _s.Book.OnBuffDelete = BuffDelete;
        _s.Book.OnBuffRunToggle = BuffRunToggle;
        _s.Book.OnBuffMove = BuffMove;
        _s.Book.OnBuffReorder = BuffReorder;
        _s.Book.OnBuffMoveToSeq = BuffMoveToSeq;
        _s.Book.OnBuffDropSpell = BuffDropSpell;
        _s.Book.OnBuffRemove = BuffRemove;
        _s.Book.OnBuffKey = BuffSetKey;
        _s.Book.OnBuffAddMenu = BuffOpenAddMenu;
        _s.Book.BuffStepInfo = BuffStepInfo;
        _s.Book.BuffStepUses = static st => BuffStepUses(st, BuffStepInfo(st));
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
        b.Keys.Clear();
        b.Steps.Clear();
        b.Active = "";
        string ck = BuffCharKey();
        if (ck.Length == 0) return;
        b.Names.AddRange(SpellbookStore.ListBuffSeqs(ck));
        BuffReloadKeys(ck);
        b.Active = FindBuffName(b.Names, SpellbookStore.LoadActiveBuffSeq(ck)) ?? (b.Names.Count > 0 ? b.Names[0] : "");
        BuffLoadSteps(ck);
    }

    private static void BuffReloadKeys(string ck)
    {
        AutoBuffState b = _s.Buffs;
        b.Keys.Clear();
        foreach (string name in b.Names)
        {
            string chord = SpellbookStore.LoadBuffKey(ck, name);
            if (chord.Length == 0) continue;
            KeyNames.ParseChord(chord, out int code, out int mods);
            if (code != 0) b.Keys.Add(new AutoBuffState.KeyBind(name, chord, code, mods));
        }
    }

    /// <summary>The sequence whose hotkey is this press, or null.</summary>
    private static string? BuffSeqForKey(int code, int sdlMods)
    {
        foreach (AutoBuffState.KeyBind k in _s.Buffs.Keys)
            if (k.Code == code && KeyNames.ModsMatch(sdlMods, k.Mods)) return k.Name;
        return null;
    }

    private static bool BuffHasKeyCode(int code)
    {
        foreach (AutoBuffState.KeyBind k in _s.Buffs.Keys)
            if (k.Code == code) return true;
        return false;
    }

    /// <summary>Give the selected sequence hotkey <paramref name="chord"/>, or take its hotkey away for "". A chord
    /// another sequence had moves here; one a Spellbook key setting holds is refused.</summary>
    private static void BuffSetKey(string chord)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        if (ck.Length == 0 || b.Active.Length == 0) return;
        if (chord.Length > 0)
        {
            KeyNames.ParseChord(chord, out int code, out int mods);
            if (code == 0) return;
            if ((code == _s.QcKeyCode && mods == _s.QcKeyMods) || (code == _s.RadialKeyCode && mods == _s.RadialKeyMods)
                || (code == _s.BuffKeyCode && mods == _s.BuffKeyMods))
            {
                SpellbookNative.PlaySound(SpellSounds.Empty);
                Notice.Show(_s.Log, $"Auto-buff: {chord} is already a Spellbook key");
                return;
            }
            foreach (AutoBuffState.KeyBind k in b.Keys)
            {
                if (k.Code != code || k.Mods != mods || string.Equals(k.Name, b.Active, StringComparison.OrdinalIgnoreCase)) continue;
                SpellbookStore.SaveBuffKey(ck, k.Name, "");
                Notice.Show(_s.Log, $"Auto-buff: {chord} moved from '{k.Name}' to '{b.Active}'");
                break;
            }
        }
        SpellbookStore.SaveBuffKey(ck, b.Active, chord);
        BuffReloadKeys(ck);
        SpellbookNative.PlaySound(SpellSounds.Button);
    }

    /// <summary>A hotkey press for sequence <paramref name="name"/>, or for the selected one for "": it starts the
    /// sequence, stops it when it is the one running, and is refused in red while another one runs.</summary>
    private static void BuffHotkey(string name)
    {
        AutoBuffState b = _s.Buffs;
        string target = name.Length == 0 ? b.Active : name;
        bool same = b.Running && string.Equals(b.RunName, target, StringComparison.OrdinalIgnoreCase);
        switch (RustHost.SpellBuffKeyAction(b.Running, same))
        {
            case RustHost.BuffKeyAct.Stop:
                BuffStop("stopped");
                break;
            case RustHost.BuffKeyAct.Busy:
                SpellbookNative.PlaySound(SpellSounds.Empty);
                _s.Log?.Info($"[notice] Auto-buff: '{target}' not started, '{b.RunName}' is still running");
                FeedbackLine.Show($"Buff sequence '{b.RunName}' is still running");
                break;
            default:
                string msg = BuffStart(name);
                if (msg.Length > 0) Notice.Show(_s.Log, msg);
                break;
        }
    }

    /// <summary>The name a sequence made from a spell's menu gets: the default one, numbered when it is taken.</summary>
    internal static string NextBuffSeqName(List<string> names)
    {
        if (FindBuffName(names, DefaultBuffSeq) == null) return DefaultBuffSeq;
        for (int i = 2; ; i++)
        {
            string name = DefaultBuffSeq + "_" + i.ToString(System.Globalization.CultureInfo.InvariantCulture);
            if (FindBuffName(names, name) == null) return name;
        }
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
        BuffReloadKeys(ck);
        b.Active = b.Names.Count > 0 ? b.Names[0] : "";
        SpellbookStore.SaveActiveBuffSeq(ck, b.Active);
        BuffLoadSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.SpellErase);
        Notice.Show(_s.Log, $"Auto-buff: deleted sequence '{gone}'");
    }

    /// <summary>What a step shows: a spell's own info, or a feat's name and icon. Null when the rules have none.</summary>
    private static SpellInfo? BuffStepInfo(CxBuffStep st)
        => st.Kind == CxBuffStep.KindFeat
            ? SpellbookNative.GetFeatInfo((ushort)st.SpellId, st.Sub)
            : SpellbookNative.GetSpellInfo(st.SpellId);

    private static string BuffStepName(CxBuffStep st, SpellInfo? info)
        => info?.Name ?? (st.Kind == CxBuffStep.KindFeat ? $"Feat #{st.SpellId}" : $"Spell #{st.SpellId}");

    /// <summary>The live uses left of a step, the one number the runner paces every kind by.</summary>
    private static byte BuffStepUses(CxBuffStep st, SpellInfo? info) => st.Kind switch
    {
        CxBuffStep.KindFeat => SpellbookNative.FeatUsesLeft((ushort)st.SpellId),
        CxBuffStep.KindAbility => SpellbookNative.AbilityUsesLeft(st.SpellId, st.CasterLevel),
        _ => _s.Snap.UsesLeftFor(st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta,
            info?.EffectiveMasterId ?? uint.MaxValue, info?.AllowedMeta ?? (byte)0),
    };

    private static void BuffStepSend(CxBuffStep st)
    {
        switch (st.Kind)
        {
            case CxBuffStep.KindFeat:
                SpellbookNative.UseFeatOnSelf(_s.Snap, (ushort)st.SpellId, st.Sub);
                break;
            case CxBuffStep.KindAbility:
                SpellbookNative.CastAbilityOnSelf(_s.Snap, st.SpellId, st.CasterLevel);
                break;
            default:
                SpellbookNative.CastSpell(_s.Snap, st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta,
                    spontaneous: (st.Flags & 1) != 0, forceSelf: true);
                break;
        }
    }

    /// <summary>Append a spell to sequence <paramref name="seq"/>, which need not be the selected one; "" makes a
    /// new sequence for it.</summary>
    private static void BuffAddStep(string seq, uint spellId, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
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
        BuffAppend(ck, seq, spell, new CxBuffStep
        {
            SpellId = spellId,
            ClassIdx = classIdx,
            DomainLevel = domainLevel,
            Meta = meta,
            Flags = spontaneous ? (byte)1 : (byte)0,
        });
    }

    /// <summary>Append a feat or spell-like ability to the selected sequence, or to a new one when there is none.</summary>
    private static void BuffAddAction(BuffActionTag pick)
    {
        EnsureCharLoaded();
        string ck = BuffCharKey();
        if (ck.Length == 0) return;
        var step = new CxBuffStep { Kind = pick.Kind, SpellId = pick.Id, CasterLevel = pick.CasterLevel, Sub = pick.Sub };
        SpellInfo? info = BuffStepInfo(step);
        if (info is { Hostile: true })
        {
            SpellbookNative.PlaySound(SpellSounds.Empty);
            Notice.Show(_s.Log, $"Auto-buff: {BuffStepName(step, info)} is not something to use on yourself");
            return;
        }
        BuffAppend(ck, _s.Buffs.Active, BuffStepName(step, info), step);
    }

    /// <summary>Append <paramref name="step"/> to sequence <paramref name="seq"/>, making the sequence when it
    /// does not exist ("" takes the next free default name).</summary>
    private static bool BuffAppend(string ck, string seq, string label, CxBuffStep step)
    {
        AutoBuffState b = _s.Buffs;
        string? target = seq.Length == 0 ? null : FindBuffName(b.Names, seq);
        if (target == null)
        {
            if (!BuffNew(seq.Length == 0 ? NextBuffSeqName(b.Names) : seq, quiet: true)) return false;
            target = b.Active;
        }
        int count;
        if (string.Equals(target, b.Active, StringComparison.OrdinalIgnoreCase))
        {
            count = b.Steps.Count + 1;
            if (count <= SpellbookStore.MaxBuffSteps)
            {
                b.Steps.Add(step);
                BuffSaveSteps(ck);
            }
        }
        else
        {
            Span<CxBuffStep> buf = stackalloc CxBuffStep[SpellbookStore.MaxBuffSteps + 1];
            count = SpellbookStore.LoadBuffSeq(ck, target, buf[..SpellbookStore.MaxBuffSteps]) + 1;
            if (count <= SpellbookStore.MaxBuffSteps)
            {
                buf[count - 1] = step;
                SpellbookStore.SaveBuffSeq(ck, target, buf[..count]);
            }
        }
        if (count > SpellbookStore.MaxBuffSteps)
        {
            SpellbookNative.PlaySound(SpellSounds.Empty);
            Notice.Show(_s.Log, $"Auto-buff: '{target}' is full ({SpellbookStore.MaxBuffSteps} steps)");
            return false;
        }
        SpellbookNative.PlaySound(SpellSounds.QuickAdd);
        Notice.Show(_s.Log, $"Auto-buff: added {label} to '{target}' ({count})");
        return true;
    }

    /// <summary>The Buffs tab's add menu: the feats and spell-like abilities a sequence can take. A feat that
    /// offers a choice opens onto its choices. Spells are added from their own menus or by dragging.</summary>
    private static void BuffOpenAddMenu(float x, float y)
    {
        SpellbookNative.PlaySound(SpellSounds.Button);
        SpellbookNative.FillSnapshot(_s.Snap);
        OpenCtxMenu(x, y,
            new[]
            {
                new CascadeItem("Feats", hasChildren: true, tag: "feats"),
                new CascadeItem("Spell-like Abilities", hasChildren: true, tag: "abilities"),
            },
            onPick: tag => { if (tag is BuffActionTag pick) BuffAddAction(pick); },
            onChildren: tag => tag switch
            {
                string s => BuildBuffActionItems(s == "feats"),
                BuffFeatSubsTag f => BuildBuffFeatSubItems(f.Feat),
                _ => null,
            });
    }

    /// <summary>A feat in the add menu that opens onto its choices.</summary>
    internal sealed record BuffFeatSubsTag(ushort Feat);

    private static CascadeItem[] BuildBuffFeatSubItems(ushort feat)
    {
        var subs = new List<(ushort Sub, SpellInfo Info)>();
        SpellbookNative.ListFeatSubs(feat, subs);
        var items = new CascadeItem[subs.Count];
        for (int i = 0; i < items.Length; i++)
            items[i] = new CascadeItem(subs[i].Info.Name, icon: subs[i].Info.Icon, disabled: subs[i].Info.Hostile,
                tag: new BuffActionTag(CxBuffStep.KindFeat, feat, 0, subs[i].Sub));
        return items;
    }

    private static CascadeItem[] BuildBuffActionItems(bool feats)
    {
        var items = new List<CascadeItem>();
        if (feats)
        {
            var ids = new List<ushort>();
            var subs = new List<(ushort Sub, SpellInfo Info)>();
            SpellbookNative.ListSelfFeats(ids);
            foreach (ushort id in ids)
            {
                SpellInfo? info = SpellbookNative.GetFeatInfo(id);
                SpellbookNative.ListFeatSubs(id, subs);
                items.Add(new CascadeItem(info?.Name ?? $"Feat #{id}", icon: info?.Icon ?? "",
                    hasChildren: subs.Count > 0,
                    count: "x" + SpellbookNative.FeatUsesLeft(id).ToString(System.Globalization.CultureInfo.InvariantCulture),
                    tag: subs.Count > 0 ? new BuffFeatSubsTag(id) : new BuffActionTag(CxBuffStep.KindFeat, id, 0)));
            }
        }
        else
        {
            var list = new List<(uint Spell, byte Level)>();
            SpellbookNative.ListAbilities(list);
            foreach ((uint spell, byte level) in list)
            {
                SpellInfo? info = SpellbookNative.GetSpellInfo(spell);
                items.Add(new CascadeItem(info?.Name ?? $"Spell #{spell}", icon: info?.Icon ?? "",
                    disabled: info is { Hostile: true },
                    count: "x" + SpellbookNative.AbilityUsesLeft(spell, level).ToString(System.Globalization.CultureInfo.InvariantCulture),
                    tag: new BuffActionTag(CxBuffStep.KindAbility, spell, level)));
            }
        }
        if (items.Count == 0)
            items.Add(new CascadeItem(feats ? "No feats with uses to use on yourself" : "No spell-like abilities", disabled: true));
        return items.ToArray();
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

    /// <summary>A step dragged to the gap before row <paramref name="slot"/> (the row count for the end).</summary>
    private static void BuffReorder(int from, int slot)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        if (ck.Length == 0 || (uint)from >= (uint)b.Steps.Count || (uint)slot > (uint)b.Steps.Count) return;
        int to = slot > from ? slot - 1 : slot;
        if (to == from) return;
        CxBuffStep step = b.Steps[from];
        b.Steps.RemoveAt(from);
        b.Steps.Insert(to, step);
        BuffSaveSteps(ck);
        SpellbookNative.PlaySound(SpellSounds.Button);
    }

    /// <summary>A step dragged onto another sequence's pill: it leaves the selected sequence for the end of that one.</summary>
    private static void BuffMoveToSeq(int index, string seq)
    {
        AutoBuffState b = _s.Buffs;
        string ck = BuffCharKey();
        string? target = FindBuffName(b.Names, seq);
        if (ck.Length == 0 || target == null || (uint)index >= (uint)b.Steps.Count
            || string.Equals(target, b.Active, StringComparison.OrdinalIgnoreCase)) return;
        CxBuffStep step = b.Steps[index];
        if (!BuffAppend(ck, target, BuffStepName(step, BuffStepInfo(step)), step)) return;
        b.Steps.RemoveAt(index);
        BuffSaveSteps(ck);
    }

    /// <summary>A spell dragged from the book onto the Buffs tab: it joins the selected sequence, or a new one.
    /// A spell with sub-spells asks which of them where it was dropped.</summary>
    private static void BuffDropSpell(float x, float y, uint spellId, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
        string seq = _s.Buffs.Active;
        SpellInfo? info = SpellbookNative.GetSpellInfo(spellId);
        if (info is not { HasSubSpells: true })
        {
            BuffAddStep(seq, spellId, classIdx, domainLevel, meta, spontaneous);
            return;
        }
        OpenCtxMenu(x, y, BuildBuffAddSubItems(new BuffSeqPickTag(seq, info, classIdx, domainLevel, meta, spontaneous)),
            onPick: tag =>
            {
                if (tag is BuffAddTag bt) BuffAddStep(bt.Seq, bt.SpellId, bt.ClassIdx, bt.DomainLevel, bt.Meta, bt.Spontaneous);
            });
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
        return $"Auto-buff: running '{seq}' ({n} steps)";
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
            info = BuffStepInfo(st);
            uses = BuffStepUses(st, info);
        }

        switch (RustHost.SpellBuffRunTick(ref b.Run, now, uses, BuffStallMs))
        {
            case RustHost.BuffAct.Cast:
                BuffStepSend(st);
                break;
            case RustHost.BuffAct.Done:
                Notice.Show(_s.Log, b.Run.Skipped > 0
                    ? $"Auto-buff: '{b.RunName}' finished ({b.Run.Cast} cast, {b.Run.Skipped} had no uses left)"
                    : $"Auto-buff: '{b.RunName}' finished ({b.Run.Cast} cast)");
                break;
            case RustHost.BuffAct.Stalled:
                SpellbookNative.PlaySound(SpellSounds.Empty);
                Notice.Show(_s.Log,
                    $"Auto-buff: '{b.RunName}' stopped at {BuffStepName(st, info)}, which was not used ({b.Run.Cast} cast)");
                break;
        }
    }

    /// <summary>The "Add to Buff Sequence" submenu: every sequence, then a new one. A spell with sub-spells asks
    /// which of them under the sequence picked.</summary>
    private static CascadeItem[] BuildBuffSeqItems(SpellInfo? info, uint spellId, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
        List<string> names = _s.Buffs.Names;
        bool subs = info is { HasSubSpells: true };
        var items = new CascadeItem[names.Count + 1];
        for (int i = 0; i <= names.Count; i++)
        {
            string seq = i < names.Count ? names[i] : "";
            object tag = subs
                ? new BuffSeqPickTag(seq, info!, classIdx, domainLevel, meta, spontaneous)
                : new BuffAddTag(seq, spellId, classIdx, domainLevel, meta, spontaneous);
            items[i] = new CascadeItem(i < names.Count ? seq : "New Sequence", hasChildren: subs, tag: tag)
            {
                RuleAbove = i == names.Count && i > 0,
            };
        }
        return items;
    }

    private static CascadeItem[] BuildBuffAddSubItems(BuffSeqPickTag pick)
    {
        uint[] subs = pick.Parent.SubSpells;
        var items = new CascadeItem[subs.Length];
        for (int i = 0; i < subs.Length; i++)
        {
            SpellInfo? sub = SpellbookNative.GetSpellInfo(subs[i]);
            items[i] = new CascadeItem(sub?.Name ?? $"Spell #{subs[i]}", icon: sub?.Icon ?? "",
                disabled: sub is { Hostile: true },
                tag: new BuffAddTag(pick.Seq, subs[i], pick.ClassIdx, pick.DomainLevel, pick.Meta, pick.Spontaneous));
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
        if (arg.Equals("feats", StringComparison.OrdinalIgnoreCase)) return BuffListActions();
        if (arg.StartsWith("add ", StringComparison.OrdinalIgnoreCase)) return BuffAddByName(arg[4..].Trim());
        return BuffStart(arg);
    }

    /// <summary><c>/autobuff feats</c>: the feats and spell-like abilities a sequence can take, with their uses left.</summary>
    private static string BuffListActions()
    {
        SpellbookNative.FillSnapshot(_s.Snap);
        var sb = new System.Text.StringBuilder("Auto-buff feats: ");
        var feats = new List<ushort>();
        var subs = new List<(ushort Sub, SpellInfo Info)>();
        SpellbookNative.ListSelfFeats(feats);
        for (int i = 0; i < feats.Count; i++)
        {
            sb.Append(i > 0 ? ", " : "").Append(SpellbookNative.GetFeatInfo(feats[i])?.Name ?? $"Feat #{feats[i]}")
              .Append(" x").Append(SpellbookNative.FeatUsesLeft(feats[i]));
            SpellbookNative.ListFeatSubs(feats[i], subs);
            for (int k = 0; k < subs.Count; k++)
                sb.Append(k == 0 ? " (" : " | ").Append(subs[k].Info.Name).Append(k == subs.Count - 1 ? ")" : "");
        }
        if (feats.Count == 0) sb.Append("none");
        sb.Append("; spell-like abilities: ");
        var abilities = new List<(uint Spell, byte Level)>();
        SpellbookNative.ListAbilities(abilities);
        for (int i = 0; i < abilities.Count; i++)
            sb.Append(i > 0 ? ", " : "").Append(SpellbookNative.GetSpellInfo(abilities[i].Spell)?.Name ?? $"Spell #{abilities[i].Spell}")
              .Append(" x").Append(SpellbookNative.AbilityUsesLeft(abilities[i].Spell, abilities[i].Level));
        if (abilities.Count == 0) sb.Append("none");
        return sb.ToString();
    }

    /// <summary><c>/autobuff add &lt;name&gt;</c>: add the feat, feat choice or spell-like ability of that name to the selected sequence.</summary>
    private static string BuffAddByName(string name)
    {
        SpellbookNative.FillSnapshot(_s.Snap);
        var feats = new List<ushort>();
        SpellbookNative.ListSelfFeats(feats);
        var subs = new List<(ushort Sub, SpellInfo Info)>();
        foreach (ushort id in feats)
        {
            SpellbookNative.ListFeatSubs(id, subs);
            foreach ((ushort sub, SpellInfo choice) in subs)
            {
                if (!string.Equals(choice.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
                BuffAddAction(new BuffActionTag(CxBuffStep.KindFeat, id, 0, sub));
                return "";
            }
            if (!string.Equals(SpellbookNative.GetFeatInfo(id)?.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
            if (subs.Count > 0) return $"Auto-buff: {name} needs one of its choices named (see /autobuff feats)";
            BuffAddAction(new BuffActionTag(CxBuffStep.KindFeat, id, 0));
            return "";
        }
        var abilities = new List<(uint Spell, byte Level)>();
        SpellbookNative.ListAbilities(abilities);
        foreach ((uint spell, byte level) in abilities)
        {
            if (!string.Equals(SpellbookNative.GetSpellInfo(spell)?.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
            BuffAddAction(new BuffActionTag(CxBuffStep.KindAbility, spell, level));
            return "";
        }
        return $"Auto-buff: no feat or spell-like ability named '{name}' to add (see /autobuff feats)";
    }
}
