using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>How the panel renders a knob (ADR 0025). A Button has no value and is never persisted; a Link is
/// an address the row copies to the clipboard on press (spec §3), never persisted either. A List holds a
/// <see cref="TextList"/>: one text box per item and a trailing box that adds one. A Key row binds the key or thumb
/// button pressed while it waits, and reads Unbound when empty.</summary>
public enum KnobKind { Toggle, Slider, Dropdown, Swatch, Button, Text, Link, List, Key }

/// <summary>Who sees a knob: a User row (help mandatory), a collapsed Advanced row, a chat command and
/// <c>/knobs</c> line only, or persisted state with no surface at all.</summary>
public enum Tier { User, Advanced, ChatOnly, Hidden }

/// <summary>Live = a set applies now; Restart = readers take <c>Boot</c>, the panel shows the badge.</summary>
public enum Effect { Live, Restart }

/// <summary>Whether a remote server or area (<see cref="ServerPolicy"/>) may hold a knob for a session.
/// Every knob defaults to <see cref="Deny"/> and must opt in explicitly.</summary>
public enum ServerHoldPolicy : byte { Deny, Allow, DisableOnly }

/// <summary>Whether a setting depends on the Alloy Vulkan renderer to take effect. <see cref="Required"/> settings
/// do nothing on the stock OpenGL renderer; <see cref="Partial"/> settings have Alloy-dependent features alongside
/// stock-compatible behaviour (for example, Steam Audio raytraced walls and room reverb).</summary>
public enum AlloyRequirement : byte { None, Required, Partial }

/// <summary>Whether a copied setup (<see cref="SettingsShare"/>) carries a knob: <see cref="Rows"/>, the default, when
/// it is a User or Advanced row; <see cref="Always"/> for Hidden state that is part of a look, such as a window's
/// place; <see cref="Never"/> for what belongs to this player or computer.</summary>
public enum Sharing : byte { Rows, Always, Never }

/// <summary>
/// One declared knob: the metadata every view -- the panel row, the <c>cx.cfg</c> key, the
/// <c>/&lt;group&gt;</c> chat form and the <c>/knobs</c> line -- reads (spec §1). The typed half is
/// <see cref="Knob{T}"/>; a <see cref="KnobButton"/> is the valueless kind. Only <see cref="KnobGroup"/>
/// constructs these.
/// </summary>
public abstract class Knob
{
    /// <summary>The cfg key, <c>&lt;group&gt;.&lt;knob&gt;</c>; the chat form is <c>/&lt;group&gt; &lt;knob&gt;</c>.</summary>
    public string Key { get; }
    /// <summary>The knob segment of <see cref="Key"/>: what chat types after the group name.</summary>
    public string Name { get; }
    public KnobGroup Group { get; }
    public string Label { get; }
    public KnobKind Kind { get; }
    /// <summary>Demoted to Advanced at declaration when a User row carries no help.</summary>
    public Tier Tier { get; internal set; }
    public Effect Effect { get; }
    /// <summary>Optional header inside the submenu, "" when none.</summary>
    public string Section { get; }
    /// <summary>Row help / tooltip. "" when none.</summary>
    public string Help { get; }
    /// <summary>When set and false, the panel lays out no row for this knob; chat and cx.cfg still reach it. Read
    /// at each layout, which a press that changes it triggers.</summary>
    public Func<bool>? ShowIf;
    /// <summary>A line the panel shows under the row's label while it returns text, on any tier; null says nothing.
    /// Read at each layout, so a note never changes the knob's value or what the file keeps.</summary>
    public Func<string?>? Note;
    /// <summary>Where a <see cref="Note"/> breaks to a new line.</summary>
    public const char NoteBreak = '\n';
    /// <summary>The label the panel shows in place of <see cref="Label"/> while set, read at each layout.</summary>
    public Func<string>? Caption;
    /// <summary>Placeholder an empty box shows: a List's add box. "" when none.</summary>
    public string Hint { get; init; } = "";
    /// <summary>Layout-affecting: only the Dropdown factory can set it, so the panel never has to re-lay
    /// out under a slider drag.</summary>
    public bool Layout { get; }
    /// <summary>Side effect after a set (on the setter's thread); a Button's press.</summary>
    public Action? Changed;
    /// <summary>Whether a text row's value binds a press code: set on every key setting typed as text, so a key row can
    /// name the one already using a key. Null on a knob that binds no key and on a press-to-bind row.</summary>
    internal Func<string, int, bool>? BindsKey;
    /// <summary>Key rows sharing one non-null name bind one key between them with no clash: each camera mode's cursor
    /// key, as only the mode in use reads its own.</summary>
    internal string? KeyPeers;
    /// <summary>When non-null, a modal key scope (e.g. <c>"free"</c>) that only clashes with other keys in the same
    /// scope or the same <see cref="Group"/>, rather than normal-play keybinds.</summary>
    internal string? KeyScope;
    /// <summary>The key this knob had before its group was renamed (<see cref="KnobGroup.Formerly"/>), or null: a
    /// server's policy line may still name it.</summary>
    internal string? FormerKey;
    /// <summary>A press-to-bind row that takes keys only: a thumb button leaves it waiting, for a reader that reads no mouse button.</summary>
    internal bool KeysOnly;
    /// <summary>A press-to-bind row that accepts modifier chords (Ctrl/Shift/Alt + key or Mouse1-5): holding a modifier
    /// waits for a second key or mouse click; releasing a bare modifier binds the modifier itself.</summary>
    internal bool AllowChords;
    /// <summary>A row that exists but cannot be edited yet: the panel
    /// greys it and ignores its presses; chat and the file still read it.</summary>
    public bool Disabled;
    /// <summary>A server policy (<see cref="ServerPolicy"/>) holds this knob: <c>V</c> is the server's value, the
    /// player's own lives on underneath and is what the file keeps. The panel greys the row.</summary>
    public bool Enforced { get; private protected set; }
    /// <summary>Explicit opt-in for <see cref="ServerPolicy"/>: defaults to <see cref="ServerHoldPolicy.Deny"/>.</summary>
    public ServerHoldPolicy ServerHold { get; internal set; }
    /// <summary>Whether a copied setup carries this knob; see <see cref="Shared"/>.</summary>
    public Sharing Sharing { get; internal set; }
    /// <summary>A copied setup holds this knob and a pasted one may change it. Never in a group with a surface of its
    /// own (the mod manager), whose settings name this computer's folders.</summary>
    internal bool Shared => Persisted && !Group.OwnSurface
        && (Sharing == Sharing.Always || (Sharing == Sharing.Rows && Tier is Tier.User or Tier.Advanced));
    /// <summary>Whether this setting needs the Alloy renderer to work.</summary>
    public AlloyRequirement AlloyDep { get; internal set; }
    /// <summary>Optional collapsible accordion name this knob sits inside in the settings panel, or null.</summary>
    public string? Accordion { get; internal set; }
    /// <summary>When true, an accordion member renders in compact single-line form with its help behind the <c>(?)</c> tooltip.</summary>
    public bool AccordionCompact { get; internal set; }
    /// <summary>Optional settings-panel placement overrides when a single cfg group spans multiple submenus.</summary>
    public string? PanelCategory { get; internal set; }
    public string? PanelSubmenu { get; internal set; }
    public int? PanelOrder { get; internal set; }
    public string? PanelTitle { get; internal set; }
    public string? PanelSection { get; internal set; }
    /// <summary>Effective category, submenu, sort order, heading title and section in the settings panel.</summary>
    public string EffectiveCategory => PanelCategory ?? Group.Category;
    public string EffectiveSubmenu => PanelSubmenu ?? Group.Submenu;
    public int EffectiveOrder => PanelOrder ?? Group.Order;
    public string EffectiveTitle => PanelTitle ?? Group.Title;
    public string EffectiveSection => PanelSection ?? Section;

    private protected Knob(KnobGroup group, string name, string label, KnobKind kind, Tier tier, Effect effect,
                           string section, string help, bool layout)
    {
        Group = group; Name = name.ToLowerInvariant(); Key = group.Name + "." + Name; Label = label; Kind = kind;
        Tier = tier; Effect = effect; Section = section; Help = help; Layout = layout;
    }

    /// <summary>The live value in cfg / chat / <c>/knobs</c> form; "" for a Button.</summary>
    public abstract string Format();
    /// <summary>The default in the same form.</summary>
    public abstract string FormatDefault();
    /// <summary>The default in player-facing form: <c>on</c>/<c>off</c> for a toggle, the choice label for a dropdown,
    /// the unit appended for a slider, else <see cref="FormatDefault"/>.</summary>
    public virtual string FormatDefaultDisplay() => FormatDefault();
    /// <summary>The current choice's player-facing label for a dropdown, else <see cref="Format"/>.</summary>
    public virtual string FormatChoice() => Format();
    /// <summary>The boot value in the same form.</summary>
    public abstract string FormatBoot();
    /// <summary>Parse <paramref name="s"/> and set the live value (a set: runs <see cref="Changed"/>, arms the
    /// writer). False, and nothing changes, when the text is not a value of this knob.</summary>
    public abstract bool Parse(string s);
    /// <summary>True when the live value equals the default -- the key is then absent from the file.</summary>
    public abstract bool IsDefault { get; }
    /// <summary>True when the live value differs from what booted: the amber restart badge.</summary>
    public abstract bool BootMoved { get; }
    /// <summary>Back to the default, as a set.</summary>
    public abstract void Reset();
    /// <summary>Hold the live value at <paramref name="raw"/> for the session's server: the player's value is kept
    /// underneath, <see cref="Changed"/> runs, the writer is not armed. False when the text is no value of this knob,
    /// a slider's out of its range included.</summary>
    public abstract bool Enforce(string raw);
    /// <summary>Would <see cref="Enforce"/> refuse <paramref name="raw"/> because it is not in this machine's list
    /// (<see cref="Knob{T}.HoldsListedOnly"/>: a typeface not installed)? Such a refusal is not relayed to the server.</summary>
    internal virtual bool MissesLocalList(string raw) => false;
    /// <summary>Drop the server's hold: the player's value is live again.</summary>
    public abstract void Release();
    /// <summary>The player's value in cfg form -- what <see cref="KnobFile"/> writes, never the server's.</summary>
    public abstract string FormatStored();
    /// <summary>The player's value equals the default: its key is absent from the file.</summary>
    public abstract bool StoredIsDefault { get; }
    /// <summary>Persisted to <c>cx.cfg</c>: everything but a Button, a Link or a <see cref="SessionOnly"/> knob.</summary>
    public bool Persisted => Kind != KnobKind.Button && Kind != KnobKind.Link && !SessionOnly;
    /// <summary>Lives for one launch only (<see cref="Knob{T}.Session"/>): it starts at its default and is never saved.</summary>
    public bool SessionOnly { get; private protected set; }
    /// <summary>Human-readable range / choices for a usage line, "" when none.</summary>
    public abstract string RangeText();
    /// <summary>Index of the live value in a Dropdown's <c>Values</c>, -1 when it is none of them (or the knob has no
    /// choices). Alloc-free, so the panel may read it every frame.</summary>
    public abstract int ChoiceIndex { get; }
    /// <summary>How many choices a Dropdown has; 0 otherwise.</summary>
    public virtual int ChoiceCount => 0;
    /// <summary>The knobs whose default is a rung of this one's ladder (<see cref="Knob{T}.Ladder"/>): a set
    /// moves each to the rung of the new choice. Null when nothing ladders on it.</summary>
    internal List<Knob>? Members;
    /// <summary>The driver whose choice sets this knob's default rung (<see cref="Knob{T}.Ladder"/>), or null.</summary>
    public Knob? Driver { get; private protected set; }
    /// <summary>A driver that is a choice about the whole setup, not a quality preset. It moves switches on many pages, so a
    /// page's Reset leaves it alone, and what follows it resets to its default, not to a preset.</summary>
    internal bool WholeSetup;
    /// <summary>The driver picked choice <paramref name="i"/>: take that rung as the default, and set it.</summary>
    internal virtual void Rung(int i, bool persist = true) { }
    /// <summary>A rung of a quality preset's ladder: its value tracks the player's hardware, not a look.</summary>
    internal virtual bool OnLadder => false;

    /// <summary>Move every ladder member to the rung of this knob's current choice (a set, an enforce, a release).</summary>
    private protected void Cascade(bool persist = true)
    {
        if (Members == null) return;
        int ci = ChoiceIndex;
        for (int i = 0; i < Members.Count; i++) Members[i].Rung(ci, persist);
    }
    /// <summary>The SelfCheck's witness that <c>Boot</c> never moved: it is a public field by the spec's
    /// shape, so "immutable after a set" is checked rather than enforced.</summary>
    internal abstract bool BootIntact { get; }
    /// <summary>Slot index in the Rust live scalar knob store, or -1 if unbound / non-scalar.</summary>
    internal virtual int RustSlot => -1;
    /// <summary>True for registered scalar knobs mirrored into the Rust live knob store.</summary>
    internal virtual bool ExpectsRustSlot => false;
    /// <summary>True when this knob's Rust slot is bound and its live/boot bits match C#.</summary>
    internal virtual bool RustStoreSynced() => true;
    /// <summary>Captures this knob's live and persisted state for <see cref="SelfCheckGuard"/>.</summary>
    internal abstract object? CaptureState();
    /// <summary>Compares against <paramref name="saved"/>; restores silently and names any drift.</summary>
    internal abstract string? RestoreIfChanged(object? saved);

    /// <summary>The <c>/knobs</c> line: <c>key=value (default d) [tier] [restart]</c>, <c>(boot b)</c> when
    /// the boot value differs from the live one.</summary>
    public string Describe()
    {
        string tier = Tier.ToString().ToLowerInvariant();
        if (Kind == KnobKind.Button) return $"{Key} [button] [{tier}]";
        if (Kind == KnobKind.Link) return $"{Key} [link] {Format()} [{tier}]";
        string s = $"{Key}={Format()} (default {FormatDefault()}) [{tier}]";
        if (Effect == Effect.Restart) s += " [restart]";
        if (BootMoved) s += $" (boot {FormatBoot()})";
        if (Enforced) s += $" [server; yours {FormatStored()}]";
        return s;
    }

    /// <summary>Set from a set: Changed on the setter's thread, then the writer is armed when <paramref name="persist"/>. Never on a bind.</summary>
    private protected void AfterSet(bool persist = true)
    {
        Changed?.Invoke();
        if (!Enforced) Cascade(persist);
        if (persist && Persisted && Group.Registered) KnobFile.Arm();
    }
}

/// <summary>
/// The typed knob, and the storage: a feature reads <c>Grass.Density.V</c> as a plain field read, so it is
/// hot-path safe. <c>Boot</c> is bound at construction and never moves, which is what a Restart-effect reader
/// reads. Built-in <typeparamref name="T"/>: <c>bool</c>, <c>int</c>, <c>float</c>, <c>string</c>, <c>uint</c>
/// (swatch, <c>rrggbbaa</c>) and <see cref="TextList"/>; any other T supplies a format/parse pair.
/// </summary>
public sealed class Knob<T> : Knob
{
    private T _v = default!;
    private T _boot = default!;
    private readonly int _rustSlot = -1;

    /// <summary>The live value: what the panel edits and the cfg persists. Scalar knobs also mirror lock-free
    /// into Rust atomics via <see cref="RustHost.KnobStoreSetLive"/>.</summary>
    public T V
    {
        get => _v;
        set
        {
            _v = value;
            if (_rustSlot >= 0) RustHost.KnobStoreSetLive(_rustSlot, EncodeScalar(value));
        }
    }
    /// <summary>Bound at construction from the loaded file (re-bound once by <see cref="Ladder"/> when the key is unset),
    /// never changes after; Restart readers read this.</summary>
    public T Boot
    {
        get => _boot;
        set
        {
            _boot = value;
            if (_rustSlot >= 0) RustHost.KnobStoreSetBoot(_rustSlot, EncodeScalar(value));
        }
    }
    /// <summary>The default: fixed, or the rung of a <see cref="Ladder"/>'s driver (a quality preset). An unset
    /// key follows it, so a preset change moves every knob the player has not touched.</summary>
    public T Default { get; private set; }
    /// <summary>Slider range; the panel snaps to <see cref="Step"/>, chat accepts any in-range value.</summary>
    public readonly T Min, Max, Step;
    /// <summary>The panel's slider moves the value with the square of its position (<see cref="Taper"/>).</summary>
    public bool Tapered { get; private set; }
    public readonly string Unit;
    /// <summary>Dropdown: labels shown / values stored, index-aligned; an <see cref="Open"/> one may be re-offered.</summary>
    public string[] Choices { get; private set; }
    public T[] Values { get; private set; }
    /// <summary>A Dropdown whose values are found at runtime: any text its parser accepts is a value, listed or not
    /// (the file may name one before it is found), and <see cref="Offer"/> replaces the list.</summary>
    public bool Open { get; }
    /// <summary>A server may hold this dropdown only at a value it lists now, though the player's own file may name any.</summary>
    public bool HoldsListedOnly { get; internal set; }

    private T _bound;
    private T[]? _rungs;
    /// <summary>The player's value while <see cref="Knob.Enforced"/>; meaningless otherwise.</summary>
    private T _user = default!;
    private readonly Func<T, string> _fmt;
    private readonly Func<string, (bool Ok, T V)> _parse;

    internal Knob(KnobGroup group, string name, string label, KnobKind kind, Tier tier, Effect effect,
                  string section, string help, bool layout, T def, T min, T max, T step, string unit,
                  string[]? choices, T[]? values, Func<T, string>? fmt, Func<string, (bool, T)>? parse, bool open = false)
        : base(group, name, label, kind, tier, effect, section, help, layout)
    {
        Open = open;
        Default = def; Min = min; Max = max; Step = step; Unit = unit;
        Values = values ?? Array.Empty<T>();
        _fmt = fmt ?? KnobCodec<T>.Format ?? throw new ArgumentException($"{Key}: no Format for {typeof(T).Name}");
        _parse = parse ?? KnobCodec<T>.Parse ?? throw new ArgumentException($"{Key}: no Parse for {typeof(T).Name}");
        Choices = choices ?? Array.ConvertAll(Values, v => _fmt(v));
        T v = def;
        string? raw = Settings.Raw(Key);
        if (raw != null && TryParse(raw, out T p)) v = p;
        _v = _boot = _bound = v;
        if (group.Registered && TryEncodeScalarKind(out byte scalarKind))
        {
            _rustSlot = RustHost.KnobStoreBind(Key, scalarKind, EncodeScalar(_v), EncodeScalar(_boot));
            if (_rustSlot < 0)
                group.Refuse($"{Key}: Rust live knob store refused bind (used {RustHost.KnobStoreCount()}/{RustHost.KnobStoreCapacity()} slots)");
        }
    }

    private static bool TryEncodeScalarKind(out byte kind)
    {
        if (typeof(T) == typeof(bool)) { kind = 0; return true; }
        if (typeof(T) == typeof(int)) { kind = 1; return true; }
        if (typeof(T) == typeof(float)) { kind = 2; return true; }
        if (typeof(T) == typeof(uint)) { kind = 3; return true; }
        kind = 0;
        return false;
    }

    private static ulong EncodeScalar(T value)
    {
        if (typeof(T) == typeof(bool))
            return System.Runtime.CompilerServices.Unsafe.As<T, bool>(ref value) ? 1UL : 0UL;
        if (typeof(T) == typeof(int))
            return (uint)System.Runtime.CompilerServices.Unsafe.As<T, int>(ref value);
        if (typeof(T) == typeof(float))
            return BitConverter.SingleToUInt32Bits(System.Runtime.CompilerServices.Unsafe.As<T, float>(ref value));
        if (typeof(T) == typeof(uint))
            return System.Runtime.CompilerServices.Unsafe.As<T, uint>(ref value);
        return 0UL;
    }

    /// <summary>A set: clamp to the range, assign, run <see cref="Changed"/>, arm the writer. Under a server hold
    /// the player's value moves underneath and <c>V</c> stays the server's.</summary>
    public void Set(T v) => Set(v, persist: true);

    /// <summary>Assign the live value without running <see cref="Changed"/> or arming <see cref="KnobFile"/>.
    /// Reserved for live drag previews committed by <see cref="Set"/> on release, fault stand-downs, or clamp guards
    /// inside a <see cref="Changed"/> handler; every user setting change calls <see cref="Set"/> instead (CX0013).</summary>
    public void SetTransient(T v) => V = v;

    private void Set(T v, bool persist)
    {
        if (Enforced) { _user = Clamp(v); AfterSet(persist); return; }
        V = Clamp(v);
        AfterSet(persist);
    }

    public override bool Enforce(string raw)
    {
        if (!Persisted || !TryParse(raw, out T v)) return false;
        if (Unlisted(v)) return false;
        if (Kind == KnobKind.Slider && !RungFits(_parse(raw.Trim()).V)) return false;
        if (!Enforced) _user = V;
        Enforced = true;
        V = v;
        Changed?.Invoke();
        Cascade(persist: false);
        return true;
    }

    internal override bool MissesLocalList(string raw) => Persisted && TryParse(raw, out T v) && Unlisted(v);

    private bool Unlisted(T v) => HoldsListedOnly && Array.IndexOf(Values, v) < 0;

    public override void Release()
    {
        if (!Enforced) return;
        Enforced = false;
        V = _user;
        Changed?.Invoke();
        Cascade(persist: false);
    }

    public override string FormatStored() => _fmt(Own);
    /// <summary>The player's own value: the live one, or under a hold the one kept underneath.</summary>
    public T Own => Enforced ? _user : V;
    public override bool StoredIsDefault => EqualityComparer<T>.Default.Equals(Enforced ? _user : V, Default);

    public override bool Parse(string s)
    {
        if (!TryParse(s, out T v)) return false;
        Set(v);
        return true;
    }

    /// <summary>Text to value with the knob's rules: a Dropdown takes a stored value, a label, any number
    /// inside a numeric ladder's span (spec §1: chat is not held to the panel's steps), or an index; a Slider
    /// is clamped to its range. No side effect.</summary>
    public bool TryParse(string s, out T v)
    {
        s = s.Trim();
        if (Kind == KnobKind.Dropdown)
        {
            for (int i = 0; i < Values.Length; i++)
                if (string.Equals(_fmt(Values[i]), s, StringComparison.OrdinalIgnoreCase)) { v = Values[i]; return true; }
            for (int i = 0; i < Choices.Length; i++)
                if (string.Equals(Choices[i], s, StringComparison.OrdinalIgnoreCase)) { v = Values[i]; return true; }
            if (NumericSteps && _parse(s) is (true, T raw) && InSpan(raw)) { v = raw; return true; }
            if (Open && _parse(s) is (true, T any)) { v = any; return true; }
            if (int.TryParse(s, NumberStyles.Integer, CultureInfo.InvariantCulture, out int ix)
                && ix >= 0 && ix < Values.Length) { v = Values[ix]; return true; }
            v = Default;
            return false;
        }
        var (ok, p) = _parse(s);
        v = ok ? Clamp(p) : Default;
        return ok;
    }

    /// <summary>A numeric dropdown: the panel offers its steps, chat may name any value between them.</summary>
    private static bool NumericSteps => typeof(T) == typeof(int) || typeof(T) == typeof(float);

    private bool InSpan(T v)
    {
        var c = Comparer<T>.Default;
        bool inside = false;
        for (int i = 0; i < Values.Length; i++)
            for (int j = 0; j < Values.Length; j++)
                if (c.Compare(v, Values[i]) >= 0 && c.Compare(v, Values[j]) <= 0) inside = true;
        return inside;
    }

    private T Clamp(T v)
    {
        if (Kind != KnobKind.Slider) return v;
        if (typeof(T) == typeof(int))
            return (T)(object)KnobNative.ClampInt((int)(object)v!, (int)(object)Min!, (int)(object)Max!);
        if (typeof(T) == typeof(float))
            return (T)(object)KnobNative.ClampFloat((float)(object)v!, (float)(object)Min!, (float)(object)Max!);
        var c = Comparer<T>.Default;
        if (c.Compare(v, Min) < 0) return Min;
        if (c.Compare(v, Max) > 0) return Max;
        return v;
    }

    public override string Format() => _fmt(V);
    public override string FormatDefault() => _fmt(Default);
    public override string FormatDefaultDisplay()
    {
        if (Kind == KnobKind.Toggle && Default is bool b) return b ? "on" : "off";
        if (Kind == KnobKind.Dropdown)
        {
            int ix = Array.IndexOf(Values, Default);
            if ((uint)ix < (uint)Choices.Length) return Choices[ix];
        }
        string s = _fmt(Default);
        if (Kind == KnobKind.Slider && Unit.Length > 0) return s + " " + Unit;
        return s;
    }
    public override string FormatChoice()
    {
        int ci = ChoiceIndex;
        return (uint)ci < (uint)Choices.Length ? Choices[ci] : Format();
    }
    public override string FormatBoot() => _fmt(Boot);
    public override bool IsDefault => EqualityComparer<T>.Default.Equals(V, Default);
    public override bool BootMoved => !EqualityComparer<T>.Default.Equals(V, Boot);
    internal override bool BootIntact => EqualityComparer<T>.Default.Equals(Boot, _bound);
    internal override int RustSlot => _rustSlot;
    internal override bool ExpectsRustSlot => Group.Registered && TryEncodeScalarKind(out _);

    internal override bool RustStoreSynced()
    {
        if (!ExpectsRustSlot) return true;
        if (_rustSlot < 0) return false;
        if (RustHost.KnobStoreLookup(Key) != _rustSlot) return false;
        return RustHost.KnobStoreGetLive(_rustSlot, out ulong live)
            && RustHost.KnobStoreGetBoot(_rustSlot, out ulong boot)
            && live == EncodeScalar(_v)
            && boot == EncodeScalar(_boot);
    }

    private sealed record SavedState(T V, T User, bool Enforced, T Boot, T Default, bool Disabled, string[] Choices, T[] Values);

    internal override object CaptureState() => new SavedState(V, _user, Enforced, Boot, Default, Disabled, Choices, Values);

    internal override string? RestoreIfChanged(object? saved)
    {
        if (saved is not SavedState s) return null;
        var eq = EqualityComparer<T>.Default;
        bool vChanged = !eq.Equals(V, s.V);
        bool enfChanged = Enforced != s.Enforced;
        bool userChanged = (Enforced || s.Enforced) && !eq.Equals(_user, s.User);
        bool bootChanged = !eq.Equals(Boot, s.Boot);
        bool defChanged = !eq.Equals(Default, s.Default);
        bool disChanged = Disabled != s.Disabled;
        bool choicesChanged = !ReferenceEquals(Choices, s.Choices) && !Choices.AsSpan().SequenceEqual(s.Choices);
        bool valuesChanged = !ReferenceEquals(Values, s.Values) && !Values.AsSpan().SequenceEqual(s.Values);
        if (!vChanged && !enfChanged && !userChanged && !bootChanged && !defChanged && !disChanged && !choicesChanged && !valuesChanged)
            return null;

        var parts = new List<string>(4);
        if (vChanged) parts.Add($"V={FormatSafe(V)} (was {FormatSafe(s.V)})");
        if (enfChanged) parts.Add($"Enforced={Enforced} (was {s.Enforced})");
        if (userChanged) parts.Add($"User={FormatSafe(_user)} (was {FormatSafe(s.User)})");
        if (bootChanged) parts.Add($"Boot={FormatSafe(Boot)} (was {FormatSafe(s.Boot)})");
        if (defChanged) parts.Add($"Default={FormatSafe(Default)} (was {FormatSafe(s.Default)})");
        if (disChanged) parts.Add($"Disabled={Disabled} (was {s.Disabled})");
        if (choicesChanged || valuesChanged) parts.Add($"Choices={Choices.Length} (was {s.Choices.Length})");

        V = s.V;
        _user = s.User;
        Enforced = s.Enforced;
        Boot = s.Boot;
        Default = s.Default;
        Disabled = s.Disabled;
        Choices = s.Choices;
        Values = s.Values;
        return $"{Key}: {string.Join(", ", parts)}";
    }

    private string FormatSafe(T v) => v == null ? "<null>" : _fmt(v);
    public override void Reset() => Set(Default);
    public override int ChoiceIndex => Array.IndexOf(Values, V);

    /// <summary>An <see cref="Open"/> dropdown's new list, index-aligned; the live value is left alone. Cold.</summary>
    public void Offer(T[] values, string[] choices)
    {
        if (!Open || values.Length != choices.Length) { Group.Refuse($"{Key}: Offer needs an open dropdown and aligned lists"); return; }
        Values = values; Choices = choices;
    }
    public override int ChoiceCount => Values.Length;

    /// <summary>Make the default a rung of <paramref name="driver"/>'s ladder: <c>rungs[driver.ChoiceIndex]</c>.
    /// Declared right after the knob, before any reader: an unset key re-binds to the rung, and every later set of
    /// the driver moves this knob to the new rung (a preset pick drops the player's deviation, as a reset does).</summary>
    public Knob<T> Ladder(Knob driver, params T[] rungs)
    {
        if (driver.Kind != KnobKind.Dropdown || rungs.Length != driver.ChoiceCount)
        { Group.Refuse($"{Key}: ladder of {rungs.Length} rungs on {driver.Key} with {driver.ChoiceCount} choices"); return this; }
        for (int i = 0; i < rungs.Length; i++)
            if (!RungFits(rungs[i])) { Group.Refuse($"{Key}: rung {i} ({_fmt(rungs[i])}) is not a value of this knob"); return this; }
        _rungs = rungs;
        Driver = driver;
        (driver.Members ??= new()).Add(this);
        int ix = driver.ChoiceIndex;
        if ((uint)ix < (uint)rungs.Length)
        {
            Default = rungs[ix];
            if (Settings.Raw(Key) is not string raw || !TryParse(raw, out _)) V = Boot = _bound = Default;
        }
        return this;
    }

    /// <summary>Keep this knob out of <c>cx.cfg</c>: every launch starts at the default, and a line an older build saved
    /// is ignored and dropped at the next write. For a switch whose effect must not outlive the session that asked.</summary>
    public Knob<T> Session()
    {
        SessionOnly = true;
        V = Boot = _bound = Default;
        return this;
    }

    /// <summary>Spread the low end of a float slider over more of its track, for a value whose effect saturates early.
    /// Only the panel's grip changes: the file, chat and a server name the same values as before.</summary>
    public Knob<T> Taper()
    {
        Tapered = true;
        return this;
    }

    /// <summary>Opt this knob into <see cref="ServerPolicy"/> so a server or area may hold it for a session.</summary>
    public Knob<T> AllowServer()
    {
        ServerHold = ServerHoldPolicy.Allow;
        return this;
    }

    /// <summary>Opt this bool knob into <see cref="ServerPolicy"/> as disable-only: a server may hold it off or release it, never force it on.</summary>
    public Knob<T> AllowServerDisableOnly()
    {
        ServerHold = ServerHoldPolicy.DisableOnly;
        return this;
    }

    private bool RungFits(T v)
    {
        if (Kind == KnobKind.Dropdown) return Array.IndexOf(Values, v) >= 0;
        if (Kind != KnobKind.Slider) return true;
        var c = Comparer<T>.Default;
        return c.Compare(v, Min) >= 0 && c.Compare(v, Max) <= 0;
    }

    /// <summary>The default under the driver's choice <paramref name="i"/>, read without moving anything: the
    /// declared default when this knob is no ladder member.</summary>
    internal T RungValue(int i) => _rungs != null && (uint)i < (uint)_rungs.Length ? _rungs[i] : Default;

    internal override bool OnLadder => _rungs != null;

    internal override void Rung(int i, bool persist = true)
    {
        if (_rungs == null || (uint)i >= (uint)_rungs.Length) return;
        Default = _rungs[i];
        // An unchanged value skips the set (and its Changed: a rebake per member), but its own members still re-rung.
        if (!EqualityComparer<T>.Default.Equals(V, Default)) Set(Default, persist);
        else if (!Enforced) Cascade(persist);
    }

    public override string RangeText() => Kind switch
    {
        KnobKind.Slider => $"{_fmt(Min)}-{_fmt(Max)}{(Unit.Length > 0 ? " " + Unit : "")}",
        KnobKind.Dropdown => string.Join(", ", Choices),
        KnobKind.Toggle => "on/off",
        KnobKind.Swatch => "rrggbbaa",
        KnobKind.List => "items separated by |",
        _ => "",
    };
}

/// <summary>A knob with no value: nothing to persist, no default to drift from, no range and no boot to
/// move. A subclass says only what <see cref="Knob.Format"/> shows.</summary>
public abstract class ValuelessKnob : Knob
{
    private protected ValuelessKnob(KnobGroup group, string name, string label, KnobKind kind, Tier tier,
                                    string section, string help)
        : base(group, name, label, kind, tier, Effect.Live, section, help, layout: false) { }

    public override string FormatDefault() => Format();
    public override string FormatBoot() => Format();
    public override bool Parse(string s) => false;
    public override bool IsDefault => true;
    public override bool BootMoved => false;
    public override void Reset() { }
    public override string RangeText() => "";
    public override int ChoiceIndex => -1;
    internal override bool BootIntact => true;
    internal override object CaptureState() => Disabled;
    internal override string? RestoreIfChanged(object? saved)
    {
        if (saved is not bool was || Disabled == was) return null;
        bool now = Disabled;
        Disabled = was;
        return $"{Key}: Disabled={now} (was {was})";
    }
    public override bool Enforce(string raw) => false;
    public override void Release() { }
    public override string FormatStored() => Format();
    public override bool StoredIsDefault => true;
}

/// <summary>A valueless knob: pressing it runs <see cref="Knob.Changed"/>. Never persisted; tier decides row
/// vs command.</summary>
public sealed class KnobButton : ValuelessKnob
{
    /// <summary>The panel asks for a second press within <see cref="ConfirmSec"/> before it fires (the revoke
    /// rows, spec §4.5); chat presses straight away.</summary>
    public readonly bool Confirm;
    /// <summary>The window a confirming button's first press stays armed for.</summary>
    public const float ConfirmSec = 3f;
    /// <summary>When set and false, the panel greys the row and ignores its press (spec §4.5's Bind row outside a
    /// session); chat still presses, so the action guards itself. Read per frame: must not allocate.</summary>
    public Func<bool>? Enabled;
    /// <summary>The button is the panel's alone: <c>/&lt;group&gt; &lt;button&gt;</c> does not press it and no listing of
    /// the group's words names it. For an action with a command of its own.</summary>
    public bool PanelOnly;

    internal KnobButton(KnobGroup group, string name, string label, Tier tier, string section, string help, Action press, bool confirm)
        : base(group, name, label, KnobKind.Button, tier, section, help)
    { Changed = press; Confirm = confirm; }

    public void Press() => Changed?.Invoke();

    public override string Format() => "";
}

/// <summary>A knob-less element with a knob's place in the row order (spec §3 link row): an address the panel
/// shows under its label and copies to the clipboard on press; bare <c>/&lt;group&gt;</c> prints it after the
/// status line. No value, no default, never persisted; stays live under an off master like a Button.</summary>
public sealed class KnobLink : ValuelessKnob
{
    public readonly string Url;

    internal KnobLink(KnobGroup group, string name, string label, string url, Tier tier, string section)
        : base(group, name, label, KnobKind.Link, tier, section, "")
        => Url = url;

    public override string Format() => Url;
}

/// <summary>Fluent metadata helpers shared across every <see cref="Knob"/> kind (values, buttons and links).</summary>
public static class KnobExtensions
{
    /// <summary>Mark this knob as requiring the Alloy Vulkan renderer.</summary>
    public static K NeedsAlloy<K>(this K knob) where K : Knob
    {
        knob.AlloyDep = AlloyRequirement.Required;
        return knob;
    }

    /// <summary>Mark this knob as partially dependent on the Alloy renderer (core behaviour still works on stock GL).</summary>
    public static K PartialAlloy<K>(this K knob) where K : Knob
    {
        knob.AlloyDep = AlloyRequirement.Partial;
        return knob;
    }

    /// <summary>Set whether a copied setup carries this knob (<see cref="Knob.Shared"/>).</summary>
    public static K Share<K>(this K knob, Sharing sharing) where K : Knob
    {
        knob.Sharing = sharing;
        return knob;
    }

    /// <summary>Override where this knob appears in the settings panel without changing its <c>cx.cfg</c> key or chat group.</summary>
    public static K InPanel<K>(this K knob, string? category = null, string? submenu = null, int? order = null,
                               string? title = null, string? section = null) where K : Knob
    {
        if (category != null) knob.PanelCategory = category;
        if (submenu != null) knob.PanelSubmenu = submenu;
        if (order != null) knob.PanelOrder = order;
        if (title != null) knob.PanelTitle = title;
        if (section != null) knob.PanelSection = section;
        return knob;
    }
}

internal static unsafe class KnobNative
{
    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_knob_parse_bool(byte* ptr, nuint len, byte* outVal);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_knob_parse_swatch_hex8(byte* ptr, nuint len, uint* outRgba);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_knob_clamp_i32(int v, int lo, int hi);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_knob_clamp_f32(float v, float lo, float hi);

    public static bool TryParseBool(string s, out bool val)
    {
        byte[] kb = Encoding.UTF8.GetBytes(s);
        byte b = 0;
        fixed (byte* p = kb)
        {
            if (cxrs_knob_parse_bool(p, (nuint)kb.Length, &b) == 0) { val = false; return false; }
        }
        val = b != 0;
        return true;
    }

    public static bool TryParseSwatchHex8(string s, out uint rgba)
    {
        byte[] kb = Encoding.UTF8.GetBytes(s);
        uint u = 0;
        fixed (byte* p = kb)
        {
            if (cxrs_knob_parse_swatch_hex8(p, (nuint)kb.Length, &u) == 0) { rgba = 0; return false; }
        }
        rgba = u;
        return true;
    }

    public static int ClampInt(int v, int lo, int hi) => cxrs_knob_clamp_i32(v, lo, hi);
    public static float ClampFloat(float v, float lo, float hi) => cxrs_knob_clamp_f32(v, lo, hi);
}

/// <summary>The built-in Format/Parse per <typeparamref name="T"/> (spec §1 cx.cfg): Toggle <c>0/1</c>,
/// invariant float / int, Swatch <c>rrggbbaa</c>, Text raw, List <see cref="TextList.Format"/>. Null pair = the
/// T needs its own.</summary>
internal static class KnobCodec<T>
{
    public static readonly Func<T, string>? Format;
    public static readonly Func<string, (bool, T)>? Parse;

    static KnobCodec()
    {
        if (typeof(T) == typeof(bool))
        {
            Format = v => (bool)(object)v! ? "1" : "0";
            Parse = s => KnobNative.TryParseBool(s, out bool b) ? (true, (T)(object)b) : (false, default!);
        }
        else if (typeof(T) == typeof(int))
        {
            Format = v => ((int)(object)v!).ToString(CultureInfo.InvariantCulture);
            Parse = s => int.TryParse(s, NumberStyles.Integer, CultureInfo.InvariantCulture, out int i)
                ? (true, (T)(object)i) : (false, default!);
        }
        else if (typeof(T) == typeof(float))
        {
            Format = v => ((float)(object)v!).ToString("R", CultureInfo.InvariantCulture);
            Parse = s => float.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out float f) && float.IsFinite(f)
                ? (true, (T)(object)f) : (false, default!);
        }
        else if (typeof(T) == typeof(string))
        {
            Format = v => (string)(object)v!;
            Parse = s => (true, (T)(object)s);
        }
        else if (typeof(T) == typeof(uint))
        {
            Format = v => ((uint)(object)v!).ToString("x8", CultureInfo.InvariantCulture);
            Parse = s => KnobNative.TryParseSwatchHex8(s, out uint u) ? (true, (T)(object)u) : (false, default!);
        }
        else if (typeof(T) == typeof(TextList))
        {
            Format = v => ((TextList)(object)v!).Format();
            Parse = s => (true, (T)(object)TextList.Parse(s));
        }
    }
}
