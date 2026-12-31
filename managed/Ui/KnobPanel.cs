using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>
/// The settings panel: one centred window with a header and three independently scrolling columns --
/// categories, the chosen category's submenus (one <see cref="KnobGroup"/> each, declaration order), the chosen
/// submenu's rows under their section headers. Every edit is a registry set, applied at once. Pure: pixels and
/// keys in, sets and geometry out, no native refs, so it self-checks off-device.
/// </summary>
public sealed partial class KnobPanel
{
    public static readonly string[] KnobCategories = { "General", "Interface", "Camera", "Controls", "Audio", "Graphics" };
    /// <summary>The footer's action: resets the active submenu's User and Advanced rows after a two-click confirm.</summary>
    public const string ResetText = "Reset section";
    /// <summary>The disclosure row Advanced-tier rows sit behind, collapsed by default.</summary>
    public const string AdvancedClosed = "▸ Advanced", AdvancedOpen = "▾ Advanced";
    /// <summary>Worn by a Restart-tier row, amber once its value has left the one it booted with.</summary>
    public const string BadgeText = "↻ restart";
    /// <summary>Drawn in place of a row's off-default dot while hovered, signalling click-to-reset.</summary>
    public const string ResetGlyph = "↻";
    /// <summary>A confirming button's caption after its first press; it fires on a second press within
    /// <see cref="KnobButton.ConfirmSec"/>.</summary>
    public const string ConfirmText = "Click again to confirm";
    /// <summary>Flashed by a link row, which copies its address on press.</summary>
    public const string CopiedText = "copied";
    /// <summary>Design face heights before the GUI scale: the body face, and the small face help / sections / the
    /// submenu path draw in (the prototype's 0.82 em).</summary>
    public const float FacePx = 20f, SmallPx = 16f;
    /// <summary>Window size as a fraction of the viewport, and the nav column widths as fractions of it;
    /// <see cref="SubFrac"/> 0 = no submenu column (a consumer's two-column panel).</summary>
    public float WFrac = 0.70f, HFrac = 0.75f, CatFrac = 0.18f, SubFrac = 0.22f;
    /// <summary>Background opacity multiplier (0.25..1; 1 = default chrome alpha).</summary>
    public float BgAlpha = 1f;
    /// <summary>Rows one wheel notch scrolls a column by, in em.</summary>
    public const float WheelEm = 3.3f;
    /// <summary>Opacity of a value row under an off master -- the group's own or any ancestor's through
    /// <c>parent:</c> -- which is also inert; action and link rows stay live.</summary>
    public const float OffAlpha = 0.42f;
    /// <summary>How long a link row shows "copied" after a press.</summary>
    public const float CopiedSec = 1.5f;

    /// <summary>Time source for the confirm window and the copied flash; the self-check substitutes a fake clock.
    /// Stopwatch ticks.</summary>
    internal static Func<long> Clock = Stopwatch.GetTimestamp;
    /// <summary>The clipboard: SDL on both platforms through <see cref="SelectableText.Copy"/> and
    /// <see cref="SelectableText.Paste"/>; the self-check substitutes recorders.</summary>
    internal static Func<string, bool> CopyText = SelectableText.Copy;
    internal static Func<string?> PasteText = SelectableText.Paste;
    /// <summary>A group's parent master; the self-check's throwaway groups are not in the registry, so it
    /// resolves them itself.</summary>
    internal Func<KnobGroup, Knob<bool>?> ResolveParent = g => g.Parent;

    // ---- rows ----
    public enum RowKind { Note, Section, Knob, Status, Strip, Advanced, Accordion, Channel, Item, Heading }

    /// <summary>One laid-out line of the knob column: a section header, a note (the group's header text), the
    /// status line, the parent-off strip, the Advanced disclosure, a control row (a knob's, or a consumer's with
    /// <see cref="K"/> null), one channel of an expanded swatch, or one entry of a list. Geometry is in
    /// list-content px -- the column's scroll offset and origin are added at draw and hit-test.</summary>
    public sealed class Row
    {
        /// <summary>A consumer's row is a control unless it says otherwise.</summary>
        public RowKind Kind = RowKind.Knob;
        public Knob? K;
        /// <summary>The control a <see cref="RowKind.Knob"/> / <see cref="RowKind.Channel"/> row draws and
        /// hit-tests, right-aligned past the label and its wrapped help: the knob's kind -- toggle, slider with an
        /// inline value box that applies per motion, dropdown, text, swatch (which expands to R/G/B/A channel rows
        /// in place), list, or an action button whose press runs <see cref="KnobButton.Press"/>.</summary>
        public KnobKind Ctl;
        /// <summary>The label (a knob's, or the consumer's), section / note text, a button's caption, or a channel's letter.</summary>
        public string Text = "";
        /// <summary>The label word-wrapped to the label column at layout (a button carries its caption in
        /// <see cref="Text"/> instead).</summary>
        public string[] Label = Array.Empty<string>();
        /// <summary>Help (or a status / strip / link address), word-wrapped at layout.</summary>
        public string[] Help = Array.Empty<string>();
        /// <summary>A consumer row's help before wrapping; "" = none.</summary>
        public string HelpText = "";
        /// <summary>A consumer text row whose box may be committed empty (<see cref="CommitLabel"/> then gets ""); without
        /// it an empty commit keeps the old value.</summary>
        public bool AllowEmpty;
        /// <summary>A consumer toggle row's side button: its caption, drawn left of the toggle ("" = none). A press on
        /// it goes to <see cref="SidePressed"/> and leaves the toggle alone. <see cref="SideOn"/> draws it accented;
        /// <see cref="SideW"/> is its width, set at layout.</summary>
        public string Side = "";
        public bool SideOn;
        public float SideW;
        // A consumer row's identity + extras: the panel never interprets them beyond Min/Max/Choices.
        public SetAct Act;
        public string Key = "";
        public uint Bit;
        public float Min, Max;
        public string[]? Choices;
        public float Top, H;
        /// <summary>Control width, laid out once so the label clip is known.</summary>
        public float CtlW;
        /// <summary>The boxed master row.</summary>
        public bool Master;
        /// <summary>Which group of a shared submenu the row belongs to: its index into the panel's gates.</summary>
        public int Slot;
        /// <summary>An Advanced-tier row: compact, its help behind the marker.</summary>
        public bool Adv;
        /// <summary>The <c>(?)</c> marker (an Advanced row with help) and the ↻ badge (a Restart row).</summary>
        public bool HasMark, Restart;
        /// <summary>Alloy dependency badge shown beside the label on cross-cutting and search-result rows.</summary>
        public AlloyRequirement AlloyBadge;
        /// <summary>True when an Advanced-tier knob is surfaced inline while searching (shows an Advanced tag).</summary>
        public bool SearchAdv;
        /// <summary>Identifier and open state on a <see cref="RowKind.Accordion"/> disclosure row.</summary>
        public string? AccordionKey;
        public bool AccordionOpen;
        /// <summary>True on rows laid out inside an expanded inline accordion (indented with a left guide bar).</summary>
        public bool InAccordion;
        /// <summary>Smooth toggle pill animation progress (0 = off, 1 = on).</summary>
        public float AnimT;
        public bool AnimSeeded;
        /// <summary>Width reserved after the label's first line for markers and badges.</summary>
        public float ExtraW;
        /// <summary>A swatch channel row: 0 R, 1 G, 2 B, 3 A; -1 otherwise.</summary>
        public int Channel = -1;
        /// <summary>A list item row: its index in the list, or the list's count on the trailing box that appends
        /// (<see cref="Adds"/>); -1 otherwise. <see cref="Value"/> holds the item's text as laid out, <see cref="Text"/>
        /// the knob's placeholder.</summary>
        public int Item = -1;
        public bool Adds;
        // The value cache: what the draw shows without formatting anything per frame.
        public string Value = "";
        public int Selected = -1;
        public float Norm;
        public bool On;
        public uint Rgba;
        public byte Byte;
        public bool OffDefault, Moved;
        /// <summary>The help lines hold a waiting key row's clash warning, drawn in the warning colour.</summary>
        public bool Warned;
        private bool _seeded;
        private bool _cb; private int _ci; private float _cf; private string? _cs; private uint _cu;
        /// <summary>Set by a panel edit of a knob whose T the cache cannot compare (a Custom knob).</summary>
        public bool Dirty;

        /// <summary>Bring the cache up to the knob's live value. Alloc-free unless the value moved (then one Format).</summary>
        public void Refresh()
        {
            if (K == null) return;
            OffDefault = !K.IsDefault; Moved = K.BootMoved;
            switch (K)
            {
                case Knob<bool> kb:
                    if (_seeded && kb.V == _cb && !Dirty) return;
                    _cb = kb.V; On = kb.V; break;
                case Knob<float> kf:
                    if (_seeded && kf.V == _cf && !Dirty) return;
                    _cf = kf.V; Norm = RustHost.KpSliderNormF32(kf.V, kf.Min, kf.Max, kf.Tapered); break;
                case Knob<int> ki:
                    if (_seeded && ki.V == _ci && !Dirty) return;
                    _ci = ki.V; Norm = RustHost.KpSliderNormI32(ki.V, ki.Min, ki.Max); break;
                case Knob<string> ks:
                    if (_seeded && ReferenceEquals(ks.V, _cs) && !Dirty) return;
                    _cs = ks.V; break;
                case Knob<uint> ku:
                    if (_seeded && ku.V == _cu && !Dirty) return;
                    _cu = ku.V; Rgba = ku.V; break;
                default:
                    if (_seeded && !Dirty) return;
                    break;
            }
            _seeded = true; Dirty = false;
            if (Channel >= 0)
            {
                Byte = RustHost.KpUnpackRgbaChannel(Rgba, Channel);
                Value = ByteText[Byte]; Norm = Byte / 255f; Selected = -1;
                return;
            }
            Value = K.Format();
            if (K.Kind == KnobKind.Key && Value.Length == 0) Value = UnboundText;
            Selected = K.ChoiceIndex;
        }
    }

    /// <summary>Every channel value's text, so a channel row never formats at draw.</summary>
    private static readonly string[] ByteText = BuildByteText();
    private static string[] BuildByteText()
    {
        var t = new string[256];
        for (int i = 0; i < 256; i++) t[i] = i.ToString(System.Globalization.CultureInfo.InvariantCulture);
        return t;
    }
    private static readonly string[] ChannelNames = { "R", "G", "B", "A" };

    // ---- state ----
    public bool Open { get; private set; }
    public float X, Y, W, H;
    /// <summary>Where a fresh open puts the panel: the saved drag place, clamped to the viewport. Null (self-check
    /// panels, consumers) opens centred.</summary>
    internal WindowPlacement? Placement;
    /// <summary>True while the host's hold-to-peek key is down: the panel draws nothing and takes no pointer or key,
    /// and comes back as it was (category, scroll, focus, place) when it ends.</summary>
    public bool Peeking { get; private set; }
    /// <summary>The footer's hold-to-peek note, "" for none. The host rebuilds it when the key setting changes.</summary>
    public string PeekHint = "";
    /// <summary>While a slider or channel is dragged, fade everything but the title bar and the dragged row.</summary>
    public bool SeeThroughDrag = true;
    /// <summary>The viewport the panel was laid out for.</summary>
    public float VpW, VpH;
    /// <summary>The body face height in px -- design <see cref="FacePx"/> times the game's GUI scale, never
    /// <c>ui.font</c>. Every panel metric is a multiple of it.</summary>
    public float Em { get; private set; } = FacePx;
    /// <summary>The faces the layout measured with; the host re-fetches them by atlas epoch.</summary>
    public GlyphAtlas? Body, Small;
    /// <summary>Title-bar caption.</summary>
    public string Title = "CX settings";
    /// <summary>A button in the header, left of the close ×; "" = none. Its press runs <see cref="HeaderActionPressed"/>.</summary>
    public string HeaderAction = "";
    public Action? HeaderActionPressed;
    /// <summary>A modal panel owns the press that opened it and the off-panel press that closes it (the host's
    /// release bookkeeping fires); the main panel leaves an off-panel press to whatever is under it.</summary>
    public bool Modal;

    /// <summary>The category column's entries: the registry's, or the consumer's.</summary>
    public string[] Categories = KnobCategories;
    public int Category;
    public int Sub = -1;
    /// <summary>The Advanced disclosure; closes when the submenu changes. Its rows draw compact, with the
    /// <c>(?)</c> marker and a <see cref="Tooltip"/> where they have help.</summary>
    public bool AdvOpen;
    /// <summary>One group's slice of a submenu: either all of its knobs (default) or the subset placed here via
    /// <see cref="KnobGroup.Place"/> / <see cref="KnobExtensions.InPanel{K}"/>.</summary>
    public sealed class SubSlice
    {
        public readonly KnobGroup Group;
        public readonly Knob[] Knobs;
        public readonly string Title;
        public readonly int Order;
        /// <summary>True for the group's primary slice (owns its header note, panel status line and Viewed callback).</summary>
        public readonly bool OwnsChrome;

        public SubSlice(KnobGroup group, Knob[] knobs, string title, int order, bool ownsChrome)
        {
            Group = group; Knobs = knobs; Title = title; Order = order; OwnsChrome = ownsChrome;
        }
    }

    /// <summary>One submenu: every slice placed under this submenu name, in <see cref="SubSlice.Order"/>.</summary>
    public sealed class SubMenu
    {
        public readonly string Name;
        public readonly KnobGroup[] Groups;
        public readonly SubSlice[] Slices;

        public SubMenu(params KnobGroup[] groups)
        {
            Groups = groups;
            Name = groups.Length > 0 ? groups[0].Submenu : "";
            Slices = new SubSlice[groups.Length];
            for (int i = 0; i < groups.Length; i++)
            {
                KnobGroup g = groups[i];
                var ks = new Knob[g.Knobs.Count];
                for (int j = 0; j < ks.Length; j++) ks[j] = g.Knobs[j];
                Slices[i] = new SubSlice(g, ks, g.Title, g.Order, ownsChrome: true);
            }
        }

        internal SubMenu(string name, SubSlice[] slices)
        {
            Name = name;
            Slices = slices;
            var seen = new List<KnobGroup>(slices.Length);
            for (int i = 0; i < slices.Length; i++)
                if (!seen.Contains(slices[i].Group)) seen.Add(slices[i].Group);
            Groups = seen.ToArray();
        }
    }
    internal SubMenu[] _subs = Array.Empty<SubMenu>();
    /// <summary>The laid-out rows; the draw walks these, hit-testing reads them. A layout swaps in a fresh list
    /// (never mutates in place), so a reader on another thread iterates a stable snapshot.</summary>
    private volatile List<Row> _rows = new();
    private string _khTitle = "", _khPath = "", _statusText = "";
    /// <summary>Per group of the submenu (a row's <see cref="Row.Slot"/>): the switches that grey its value rows --
    /// its own master and every ancestor's. Slot 0 is the lead group's.</summary>
    private Knob<bool>[][] _gates = Array.Empty<Knob<bool>[]>();
    /// <summary>The switches a strip was laid for, and whether each was off at layout: a flip from chat re-lays.</summary>
    private Knob<bool>[] _stripGates = Array.Empty<Knob<bool>>();
    private bool[] _stripWasOff = Array.Empty<bool>();
    private bool _resettable;
    private Knob? _expanded;
    private readonly HashSet<string> _openAccordions = new(StringComparer.OrdinalIgnoreCase);
    private Row? _confirm; private long _confirmAt;
    private Row? _copied; private long _copiedAt;
    public IReadOnlyList<SubMenu> Subs => _subs;
    public List<Row> Rows => _rows;

    // ---- consumer contract (rows from a Source instead of the registry) ----

    /// <summary>Rebuild the rows from the consumer's model, ending in <see cref="Publish"/>. Set, it replaces
    /// the registry layout: after every category press and row edit so the change shows next frame.</summary>
    public Action? Source;
    /// <summary>A category entry was pressed. The consumer sets <see cref="Category"/> (unset: the pressed
    /// index) and mutates its model; the panel then re-lays out.</summary>
    public Action<int>? CategoryPicked;
    /// <summary>A press landed on a consumer row that is not a slider or a text box (a toggle, a swatch, a
    /// button's box, or a dropdown after its pick with <see cref="Row.Selected"/> set): the consumer mutates
    /// its model.</summary>
    public Action<Row>? RowPressed;
    /// <summary>A press on a consumer toggle row's side button (<see cref="Row.Side"/>); the consumer relays out after.</summary>
    public Action<Row>? SidePressed;
    /// <summary>Write a raw value for a consumer slider / channel row (in the row's Min..Max units) onto the
    /// consumer's model, and mirror it back onto the row's <see cref="Row.Norm"/>.</summary>
    public Action<Row, float>? ApplyValue;
    /// <summary>Commit a consumer text row's edit (never empty, unless <see cref="Row.AllowEmpty"/>), or a list item's, where an
    /// empty text removes it; the consumer decides what it means.</summary>
    public Action<Row, string>? CommitLabel;

    public readonly ScrollColumn Cats = new(), SubCol = new(), List = new();
    public readonly Tooltip Tip = new();

    public KnobPanel()
    {
        Drop.Animate = true;
    }

    /// <summary>The framework mover that drags the panel by its header: set by <see cref="KnobPanelService.NewWindow"/>
    /// (null for a panel with no window, which does not move). Its window carries the panel's rect, written at each press.</summary>
    internal WindowFrame? Mover;
    private Row? _grab;
    private Row? _editRow; private string _editText = "";
    private int _editCaret, _editAnchor, _editScroll;
    private int _hoverCat = -1, _hoverSub = -1;
    private Row? _hoverRow, _hoverDot, _pressBtn;
    private bool _hoverClose, _hoverCollapse, _hoverHeaderBtn;
    private bool _pressClose, _pressCollapse, _pressHeaderBtn, _pressReset, _pressResetWasArmed;
    private Row? _pressBtnWasArmed;
    private string _hoverDotTip = "";
    private float _lastMx, _lastMy;
    private bool _pressed;

    // ---- em metrics ----
    private float HeaderH => 2.7f * Em;
    private float Pad => 1.2f * Em;
    private float NavPadX => 1f * Em;
    private float NavH => BodyLh + 1.2f * Em;
    /// <summary>The row column's head: the title line, plus the path line when there are submenus.</summary>
    private float KHeadH => BodyLh + (SubFrac > 0f ? SmallLh : 0f) + 1.2f * Em;
    private float RowMinH => 3.3f * Em;
    /// <summary>A row without help lines (or an Advanced row) is compact.</summary>
    private float RowPlainH => 2.4f * Em;
    private float ChanH => 2f * Em;
    private float ItemH => 2.2f * Em;
    private float RowPadY => 0.4f * Em;
    private float SecH => SmallLh + 1.3f * Em;
    private float BodyLh => Body?.LineHeight ?? Em * 1.2f;
    private float SmallLh => Small?.LineHeight ?? Em;
    private float CloseW => 1.7f * Em;
    private float HeaderBtnH => 1.7f * Em;
    private float HeaderBtnW => (Body != null ? UiText.Measure(Body, HeaderAction) : 6f * Em) + 1.8f * Em;
    private float ToggleW => 2.6f * Em;
    private float ToggleH => 1.3f * Em;
    private float TrackW => 6.9f * Em;
    private float ValueW => 3.3f * Em;
    private float UnitW => 1.4f * Em;
    /// <summary>Single fixed width for the right-hand control column (sliders, dropdowns, text, key binds, and the
    /// wrap reserve for toggles and swatches), matching a slider with its unit slot so every row lines up vertically.</summary>
    internal float ControlColW => TrackW + Gap + ValueW + 0.3f * Em + UnitW;
    private float SwatchW => 2.4f * Em;
    private float HexW => 5f * Em;
    private float CtlH => 1.6f * Em;
    private float Gap => 0.6f * Em;
    private float MasterPadX => 0.9f * Em;
    private float MasterTop => 0.3f * Em;
    private float MasterBottom => 0.6f * Em;
    private float DotR => 0.2f * Em;
    private float ChanIndent => 1.4f * Em;
    private float AccIndent => 0.7f * Em;
    private float BadgeW => (Small != null ? UiText.Measure(Small, BadgeText) : 4f * Em) + 0.9f * Em;

    // ---- open / close / place ----

    /// <summary>Open centred in a <paramref name="vpW"/>×<paramref name="vpH"/> viewport with the faces the host
    /// baked at <paramref name="em"/>. Keeps the last category / submenu selection.</summary>
    public void OpenAt(float vpW, float vpH, float em, GlyphAtlas? body, GlyphAtlas? small)
    {
        Open = true; _pressed = Modal; _grab = null; Mover?.Cancel(); ClearEdit(); Collapsed = false; ResetKeyCapture(); Peeking = false; _seeT = 0f;
        _confirm = null; _copied = null; _openAccordions.Clear(); DisarmReset();
        ResetSearchState();
        _hoverAlloy = false; _hoverReset = false; _hoverSearchClear = false;
        _hoverClose = false; _hoverCollapse = false; _hoverHeaderBtn = false;
        _pressBtn = null; _pressBtnWasArmed = null;
        _pressClose = false; _pressCollapse = false; _pressHeaderBtn = false; _pressReset = false; _pressResetWasArmed = false;
        Drop.Close(); Tip.Cut();
        Measure(vpW, vpH, em, body, small);
        float cx = MathF.Round((vpW - W) / 2f), cy = MathF.Round((vpH - H) / 2f);
        if (Placement != null)
        {
            Placement.EnsureAnchored((int)vpW, (int)vpH, W, H);
            Placement.ResolvePosition((int)vpW, (int)vpH, W, H, cx, cy, out X, out Y);
        }
        else { X = cx; Y = cy; }
        Place();
        Relayout();
        ResetAnim();
        UiSound.PlayOpen();
    }

    /// <summary>Re-measure for a new viewport or face (the host calls it when either changed while open).</summary>
    public void Rebase(float vpW, float vpH, float em, GlyphAtlas? body, GlyphAtlas? small)
    {
        Measure(vpW, vpH, em, body, small);
        // A placed panel keeps its distance to its anchor point across a resize (Auto takes the nearest of the nine);
        // one never moved, or one mid-drag, only stays on the screen.
        if (Placement is { IsPlaced: true } p && Mover is not { Active: true })
        {
            p.EnsureAnchored((int)vpW, (int)vpH, W, H);
            p.ResolvePosition((int)vpW, (int)vpH, W, H, X, Y, out X, out Y);
        }
        else { X = Window.ClampAxis(X, W, vpW); Y = Window.ClampAxis(Y, H, vpH); }
        Place();
        Relayout();
    }

    /// <summary>Compute the largest body/small face sizes (up to the requested scale) that keep every column legible
    /// inside <paramref name="vpW"/>×<paramref name="vpH"/>.</summary>
    public void FitFacePx(float vpW, float vpH, float scale, out float bodyPx, out float smallPx)
        => RustHost.KpWindowFitFacePx(vpW, vpH, scale, WFrac, HFrac, CatFrac, SubFrac, TextRig.MinFontPx, TextRig.AtlasMaxPx, out bodyPx, out smallPx);

    private void Measure(float vpW, float vpH, float em, GlyphAtlas? body, GlyphAtlas? small)
    {
        VpW = vpW; VpH = vpH; Em = em; Body = body; Small = small;
        RustHost.KpWindowMeasure(vpW, vpH, em, WFrac, HFrac, CatFrac, SubFrac, out W, out H);
    }

    /// <summary>Centre the open panel in the viewport it was laid out for (the reset-position button).</summary>
    internal void Recentre()
    {
        X = MathF.Round((VpW - W) / 2f); Y = MathF.Round((VpH - H) / 2f);
        Place();
    }

    /// <summary>Start a hold-to-peek: every drag and press ends where it stands (no release fires a button or saves), the
    /// tooltip goes, and the panel stops drawing and taking input until <see cref="EndPeek"/>.</summary>
    public void BeginPeek()
    {
        CancelDrags();
        _pressed = false;
        Tip.Cut();
        _seeT = 0f;
        Peeking = true;
    }

    /// <summary>End a hold-to-peek: the panel draws again exactly as it was.</summary>
    public void EndPeek() => Peeking = false;

    public void Close()
    {
        bool wasOpen = Open;
        Open = false; _pressed = false; _grab = null; Peeking = false; _seeT = 0f; Mover?.Cancel(); ClearEdit(); ResetKeyCapture();
        _confirm = null; _copied = null; _hoverRow = null; _hoverDot = null; _hoverDotTip = "";
        _pressBtn = null; _pressBtnWasArmed = null;
        _pressClose = false; _pressCollapse = false; _pressHeaderBtn = false; _pressReset = false; _pressResetWasArmed = false;
        _hoverClose = false; _hoverCollapse = false; _hoverHeaderBtn = false;
        DisarmReset(); _searchFocused = false; _search.MouseUp(); _hoverAlloy = false; _hoverReset = false; _hoverSearchClear = false;
        Drop.Close(); Tip.Cut(); Cats.MouseUp(); SubCol.MouseUp(); List.MouseUp();
        if (wasOpen) UiSound.PlayClose();
    }

    /// <summary>Seat the columns under the header for the current X/Y.</summary>
    internal void Place()
    {
        SyncColumnLook();
        float top = Y + HeaderH, h = H - HeaderH;
        float cw = MathF.Round(W * CatFrac), sw = SubFrac > 0f ? MathF.Round(W * SubFrac) : 0f;
        Cats.SetRect(X, top, cw, MathF.Max(0f, h - AlloyDockH));
        SubCol.SetRect(X + cw, top, sw, h);
        List.SetRect(X + cw + sw, top + KHeadH, W - cw - sw, MathF.Max(0f, h - KHeadH - FooterH));
    }

    public bool Contains(float mx, float my)
        => RustHost.KpPanelContains(Open, mx, my, X, Y, W, ShownH, Drop.Contains(mx, my));

    // ---- layout (cold) ----

    /// <summary>Rebuild the submenu list for the category from the registry, then the rows -- or, with a
    /// <see cref="Source"/>, the consumer's rows.</summary>
    public void Relayout()
    {
        if (Source != null) { Source(); return; }
        RebuildSubs();
        LayoutRows();
    }

    /// <summary>Rebuild <see cref="_subs"/> for the active <see cref="Category"/> and project any active search
    /// match counts onto the resulting submenu array.</summary>
    internal void RebuildSubs()
    {
        string cat = (uint)Category < (uint)Categories.Length ? Categories[Category] : "";
        var sliceMap = new Dictionary<(KnobGroup Group, string Sub, string Title, int Order), List<Knob>>();
        var sliceOrder = new List<(KnobGroup Group, string Sub, string Title, int Order, bool OwnsChrome, int Seq)>();
        int seq = 0;
        foreach (KnobGroup g in KnobGroup.All)
        {
            if (g.OwnSurface) continue;
            bool hadPrimary = false;
            IReadOnlyList<Knob> ks = g.Knobs;
            for (int i = 0; i < ks.Count; i++)
            {
                Knob k = ks[i];
                if (k.Tier != Tier.User && k.Tier != Tier.Advanced) continue;
                if (!string.Equals(k.EffectiveCategory, cat, StringComparison.OrdinalIgnoreCase)) continue;
                bool owns = string.Equals(k.EffectiveCategory, g.Category, StringComparison.OrdinalIgnoreCase)
                         && string.Equals(k.EffectiveSubmenu, g.Submenu, StringComparison.OrdinalIgnoreCase)
                         && k.EffectiveOrder == g.Order;
                if (owns) hadPrimary = true;
                var key = (g, k.EffectiveSubmenu, k.EffectiveTitle, k.EffectiveOrder);
                if (!sliceMap.TryGetValue(key, out List<Knob>? list))
                {
                    sliceMap[key] = list = new List<Knob>();
                    sliceOrder.Add((g, k.EffectiveSubmenu, k.EffectiveTitle, k.EffectiveOrder, owns, seq++));
                }
                list.Add(k);
            }
            if (!hadPrimary && g.PanelStatus != null && string.Equals(g.Category, cat, StringComparison.OrdinalIgnoreCase))
            {
                var key = (g, g.Submenu, g.Title, g.Order);
                if (!sliceMap.ContainsKey(key))
                {
                    sliceMap[key] = new List<Knob>();
                    sliceOrder.Add((g, g.Submenu, g.Title, g.Order, true, seq++));
                }
            }
        }
        sliceOrder.Sort((a, b) => a.Order != b.Order ? a.Order.CompareTo(b.Order) : a.Seq.CompareTo(b.Seq));
        var names = new List<string>();
        var members = new Dictionary<string, List<SubSlice>>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < sliceOrder.Count; i++)
        {
            var e = sliceOrder[i];
            if (!members.TryGetValue(e.Sub, out var m)) { members[e.Sub] = m = new(); names.Add(e.Sub); }
            m.Add(new SubSlice(e.Group, sliceMap[(e.Group, e.Sub, e.Title, e.Order)].ToArray(), e.Title, e.Order, e.OwnsChrome));
        }
        var subs = new SubMenu[names.Count];
        for (int i = 0; i < subs.Length; i++) subs[i] = new SubMenu(names[i], members[names[i]].ToArray());
        _subs = subs;
        SyncSubMatchCounts();
    }

    /// <summary>A group earns a place in the panel with a User or Advanced row or a player-facing status line;
    /// a diagnostics-only group lives in chat and <c>/knobs</c>.</summary>
    internal static bool Shown(KnobGroup g)
    {
        bool hasUserOrAdv = false;
        foreach (Knob k in g.Knobs)
            if (k.Tier == Tier.User || k.Tier == Tier.Advanced) { hasUserOrAdv = true; break; }
        return RustHost.KpGroupShown(g.OwnSurface, g.PanelStatus != null, hasUserOrAdv);
    }

    /// <summary>A submenu change: disclosures, accordions and any expanded swatch fold.</summary>
    private void SelectSub(int s)
    {
        Sub = s; AdvOpen = false; _openAccordions.Clear(); _expanded = null; List.Reset();
    }

    /// <summary>Lay out the chosen submenu's rows for the current geometry and faces, then publish the list. While
    /// <see cref="SearchActive"/>, emits only matching knobs in the active submenu (surfacing Advanced and accordion
    /// matches inline). Otherwise lays out strips, header notes, status lines, User rows with sections and inline
    /// accordions, and the collapsed Advanced disclosure.</summary>
    internal void LayoutRows()
    {
        SyncColumnLook();
        if (Source != null) { Source(); return; }
        Sub = RustHost.KpClampSubIndex(Sub, _subs.Length);
        Cats.ContentH = 0.4f * Em + Categories.Length * NavH + (HasAlloyDivider ? CatDividerH : 0f);
        SubCol.ContentH = 0.4f * Em + _subs.Length * NavH;
        Cats.Clamp(); SubCol.Clamp();
        SyncSubMatchCounts();

        var rows = new List<Row>();
        float y = 0.4f * Em;
        float noteW = ListInnerW();
        SubMenu? sub = Sub >= 0 ? _subs[Sub] : null;
        SubSlice[] slices = sub?.Slices ?? Array.Empty<SubSlice>();
        bool shared = slices.Length > 1;
        _khTitle = sub?.Name ?? Categories[Category];
        _khPath = sub == null ? "" : Categories[Category] + " » " + sub.Name;
        _resettable = false; _statusText = "";
        var gates = new Knob<bool>[slices.Length][];
        var stripGates = new List<Knob<bool>>();
        var stripOff = new List<bool>();

        if (SearchActive)
        {
            string q = _search.Text.Trim();
            if (_searchMatchCount == 0)
            {
                _khTitle = q.Length > 0 ? $"Search: \"{q}\"" : _khTitle;
                _khPath = "No matching settings";
                AddNote(rows, ref y, "No settings match that search. Try a shorter keyword such as shadow, font, camera, chat, alloy, or audio.", noteW);
                _gates = gates;
                _stripGates = Array.Empty<Knob<bool>>();
                _stripWasOff = Array.Empty<bool>();
                Publish(rows, y);
                RefreshRestartSummary();
                return;
            }

            int subMatches = 0;
            bool anyAlloyReqSearch = false;
            int matchedSlices = 0;
            for (int slot = 0; slot < slices.Length; slot++)
            {
                bool sliceHad = false;
                Knob[] sk = slices[slot].Knobs;
                for (int j = 0; j < sk.Length; j++)
                {
                    Knob k = sk[j];
                    if ((k.Tier != Tier.User && k.Tier != Tier.Advanced) || Hides(k) || !_searchHits.Contains(k)) continue;
                    subMatches++;
                    sliceHad = true;
                    if (k.AlloyDep == AlloyRequirement.Required) anyAlloyReqSearch = true;
                }
                if (sliceHad) matchedSlices++;
            }

            _khPath = (sub == null ? Categories[Category] : Categories[Category] + " » " + sub.Name)
                    + $"  ·  {subMatches} match{(subMatches == 1 ? "" : "es")} ({_searchMatchCount} total)";

            if (subMatches == 0)
            {
                AddNote(rows, ref y, "No matching settings in this section. Select a highlighted category or submenu on the left, or clear search.", noteW);
                _gates = gates;
                _stripGates = Array.Empty<Knob<bool>>();
                _stripWasOff = Array.Empty<bool>();
                Publish(rows, y);
                RefreshRestartSummary();
                return;
            }

            if (anyAlloyReqSearch)
            {
                Knob<bool>? ak = AlloyKnobSource();
                if (ak != null) { stripGates.Add(ak); stripOff.Add(!ak.V); }
                if (AlloyBannerText(out bool alloyClick) is { } alloyBanner)
                {
                    AddLines(rows, ref y, RowKind.Strip, alloyBanner, noteW - 1.6f * Em, 0.6f * Em + 1f * Em);
                    Row st = rows[rows.Count - 1];
                    if (alloyClick) st.K = ak;
                }
            }

            bool showSliceHeading = matchedSlices > 1;
            for (int slot = 0; slot < slices.Length; slot++)
            {
                SubSlice sl = slices[slot];
                KnobGroup g = sl.Group;
                bool hasHit = false;
                for (int j = 0; j < sl.Knobs.Length; j++)
                {
                    Knob k = sl.Knobs[j];
                    if ((k.Tier == Tier.User || k.Tier == Tier.Advanced) && !Hides(k) && _searchHits.Contains(k))
                    { hasHit = true; break; }
                }
                if (!hasHit) continue;

                var anc = new List<Knob<bool>>();
                for (Knob<bool>? p = ResolveParent(g); p != null && anc.Count < 8; p = ResolveParent(p.Group)) anc.Add(p);
                var gate = new List<Knob<bool>>(anc);
                if (g.Master != null) gate.Insert(0, g.Master);
                gates[slot] = gate.ToArray();
                Knob<bool>? hidden = g.Master != null && g.Master.Tier != Tier.User && g.Master.Tier != Tier.Advanced ? g.Master : null;
                Knob<bool>? off = null;
                foreach (Knob<bool> a in anc) if (!a.V) { off = a; break; }
                if (off == null && hidden != null && !hidden.V) off = hidden;
                foreach (Knob<bool> sg in anc) { stripGates.Add(sg); stripOff.Add(!sg.V); }
                if (hidden != null) { stripGates.Add(hidden); stripOff.Add(!hidden.V); }
                // A slice placed in another submenu has no master row beside it: its group's off master is named like an ancestor.
                Knob<bool>? away = hidden == null && !sl.OwnsChrome ? g.Master : null;
                if (off == null && away != null && !away.V) off = away;
                if (away != null) { stripGates.Add(away); stripOff.Add(!away.V); }

                if (showSliceHeading) AddHeading(rows, ref y, sl.Title);
                if (off != null)
                {
                    string restart = off.Effect == Effect.Restart ? " (restart)" : "";
                    string text = ReferenceEquals(off, hidden)
                        ? $"{off.Label} is off ({off.Key}=0 in cx.cfg) — click here to turn it back on{restart}."
                        : $"{off.Label} is off — these settings apply once it is enabled in {off.EffectiveCategory} » {off.EffectiveSubmenu}{restart}.";
                    AddLines(rows, ref y, RowKind.Strip, text, noteW - 1.6f * Em, 0.6f * Em + 1f * Em);
                    Row st = rows[rows.Count - 1];
                    st.Slot = slot;
                    if (ReferenceEquals(off, hidden)) st.K = hidden;
                }
                string section = "";
                for (int j = 0; j < sl.Knobs.Length; j++)
                {
                    Knob k = sl.Knobs[j];
                    if ((k.Tier != Tier.User && k.Tier != Tier.Advanced) || Hides(k) || !_searchHits.Contains(k)) continue;
                    AddSection(rows, ref y, k, ref section);
                    AddKnobRow(rows, ref y, k, k == g.Master, adv: false, slot, searchAdv: k.Tier == Tier.Advanced);
                }
            }

            _stripGates = stripGates.ToArray();
            _stripWasOff = stripOff.ToArray();
            _gates = gates;
            Publish(rows, y);
            RefreshRestartSummary();
            return;
        }

        if (slices.Length == 0)
            AddNote(rows, ref y, "Nothing here yet.", noteW);

        bool anyAlloyReq = false;
        for (int slot = 0; slot < slices.Length && !anyAlloyReq; slot++)
        {
            Knob[] sk = slices[slot].Knobs;
            for (int j = 0; j < sk.Length; j++)
                if ((sk[j].Tier == Tier.User || sk[j].Tier == Tier.Advanced) && sk[j].AlloyDep == AlloyRequirement.Required)
                { anyAlloyReq = true; break; }
        }
        if (anyAlloyReq)
        {
            Knob<bool>? ak = AlloyKnobSource();
            if (ak != null) { stripGates.Add(ak); stripOff.Add(!ak.V); }
            if (AlloyBannerText(out bool alloyClick) is { } alloyBanner)
            {
                AddLines(rows, ref y, RowKind.Strip, alloyBanner, noteW - 1.6f * Em, 0.6f * Em + 1f * Em);
                Row st = rows[rows.Count - 1];
                if (alloyClick) st.K = ak;
            }
        }

        int adv = 0;
        for (int slot = 0; slot < slices.Length; slot++)
        {
            SubSlice sl = slices[slot];
            KnobGroup g = sl.Group;
            var anc = new List<Knob<bool>>();
            for (Knob<bool>? p = ResolveParent(g); p != null && anc.Count < 8; p = ResolveParent(p.Group)) anc.Add(p);
            var gate = new List<Knob<bool>>(anc);
            if (g.Master != null) gate.Insert(0, g.Master);
            gates[slot] = gate.ToArray();
            bool headed = !shared;
            void Head(ref float yy) { if (!headed) { AddHeading(rows, ref yy, sl.Title); headed = true; } }
            Knob<bool>? hidden = g.Master != null && g.Master.Tier != Tier.User && g.Master.Tier != Tier.Advanced ? g.Master : null;
            Knob<bool>? off = null;
            foreach (Knob<bool> a in anc) if (!a.V) { off = a; break; }
            if (off == null && hidden != null && !hidden.V) off = hidden;
            foreach (Knob<bool> sg in anc) { stripGates.Add(sg); stripOff.Add(!sg.V); }
            if (hidden != null) { stripGates.Add(hidden); stripOff.Add(!hidden.V); }
            // A slice placed in another submenu has no master row beside it: its group's off master is named like an ancestor.
            Knob<bool>? away = hidden == null && !sl.OwnsChrome ? g.Master : null;
            if (off == null && away != null && !away.V) off = away;
            if (away != null) { stripGates.Add(away); stripOff.Add(!away.V); }
            if (off != null)
            {
                Head(ref y);
                string restart = off.Effect == Effect.Restart ? " (restart)" : "";
                string text = ReferenceEquals(off, hidden)
                    ? $"{off.Label} is off ({off.Key}=0 in cx.cfg) — click here to turn it back on{restart}."
                    : $"{off.Label} is off — these settings apply once it is enabled in {off.EffectiveCategory} » {off.EffectiveSubmenu}{restart}.";
                AddLines(rows, ref y, RowKind.Strip, text, noteW - 1.6f * Em, 0.6f * Em + 1f * Em);
                Row st = rows[rows.Count - 1];
                st.Slot = slot;
                if (ReferenceEquals(off, hidden)) st.K = hidden;
            }
            string status = "";
            if (sl.OwnsChrome)
            {
                g.Viewed?.Invoke();
                status = g.PanelStatus?.Invoke() ?? "";
            }
            _statusText += status + ShowSig(g) + "\u0001";
            bool userRows = false;
            foreach (Knob k in sl.Knobs) if (k.Tier == Tier.User) { userRows = true; break; }
            if (sl.OwnsChrome && g.Header.Length > 0 && (userRows || status.Length > 0 || !shared)) { Head(ref y); AddNote(rows, ref y, g.Header, noteW); }
            if (status.Length > 0) { Head(ref y); AddLines(rows, ref y, RowKind.Status, status, noteW - 0.6f * Em, 0.8f * Em); }
            string section = "";
            Knob[] sk = sl.Knobs;
            for (int ki = 0; ki < sk.Length; ki++)
            {
                Knob k = sk[ki];
                if (k.Tier == Tier.Advanced) { adv += Hides(k) ? 0 : 1; continue; }
                if (k.Tier != Tier.User || Hides(k)) continue;
                if (k.Accordion != null)
                {
                    string accName = k.Accordion;
                    var accKnobs = new List<Knob>();
                    bool anyOffDef = false;
                    int j = ki;
                    for (; j < sk.Length && string.Equals(sk[j].Accordion, accName, StringComparison.OrdinalIgnoreCase); j++)
                    {
                        Knob ak = sk[j];
                        if (ak.Tier == Tier.Advanced) { adv += Hides(ak) ? 0 : 1; continue; }
                        if (ak.Tier != Tier.User || Hides(ak)) continue;
                        if (RustHost.KpKnobIsResettable((byte)ak.Kind)) _resettable = true;
                        if (!ak.IsDefault) anyOffDef = true;
                        accKnobs.Add(ak);
                    }
                    ki = j - 1;
                    if (accKnobs.Count == 0) continue;
                    Head(ref y);
                    bool accOpen = _openAccordions.Contains(accName);
                    var hdr = new Row
                    {
                        Kind = RowKind.Accordion,
                        AccordionKey = accName,
                        AccordionOpen = accOpen,
                        Text = (accOpen ? CollapseGlyph : ExpandGlyph) + " " + accName,
                        Value = accKnobs.Count == 1 ? "1 setting" : $"{accKnobs.Count} settings",
                        OffDefault = anyOffDef,
                        Top = y,
                        H = BodyLh + 1.2f * Em,
                    };
                    rows.Add(hdr);
                    y += hdr.H;
                    if (accOpen)
                    {
                        string accSec = section;
                        for (int ai = 0; ai < accKnobs.Count; ai++)
                        {
                            Knob ak = accKnobs[ai];
                            AddSection(rows, ref y, ak, ref accSec, inAccordion: true);
                            AddKnobRow(rows, ref y, ak, false, ak.AccordionCompact, slot, searchAdv: false, inAccordion: true);
                        }
                    }
                    continue;
                }
                if (RustHost.KpKnobIsResettable((byte)k.Kind)) _resettable = true;
                Head(ref y);
                AddSection(rows, ref y, k, ref section);
                AddKnobRow(rows, ref y, k, k == g.Master, false, slot);
            }
        }
        _stripGates = stripGates.ToArray(); _stripWasOff = stripOff.ToArray();
        if (adv > 0)
        {
            _resettable = true;
            rows.Add(new Row { Kind = RowKind.Advanced, Text = AdvOpen ? AdvancedOpen : AdvancedClosed, Top = y, H = 0.8f * Em + 1.2f * Em + SmallLh });
            y += rows[rows.Count - 1].H;
            if (AdvOpen)
                for (int slot = 0; slot < slices.Length; slot++)
                {
                    SubSlice sl = slices[slot];
                    string section = "";
                    bool headed = !shared;
                    foreach (Knob k in sl.Knobs)
                    {
                        if (k.Tier != Tier.Advanced || Hides(k)) continue;
                        if (!headed) { AddHeading(rows, ref y, sl.Title); headed = true; }
                        AddSection(rows, ref y, k, ref section);
                        AddKnobRow(rows, ref y, k, false, true, slot);
                    }
                }
        }
        _gates = gates;
        Publish(rows, y);
        RefreshRestartSummary();
    }

    /// <summary>Lay a consumer's rows out top to bottom for the current faces (control widths, wrapped label
    /// and help, row heights, a slider's value text) and publish the list; the consumer's <see cref="Source"/>
    /// ends here. A <see cref="RowKind.Section"/> row is a header; a <see cref="RowKind.Note"/> row is text across the
    /// column; a <see cref="RowKind.Channel"/> row is a compact 0..255 slider; a <see cref="RowKind.Item"/> row is an entry
    /// of a list, or its add box (<see cref="Row.Adds"/>), whose edit and removal reach <see cref="CommitLabel"/>; every
    /// other row is a control of its <see cref="Row.Ctl"/>.</summary>
    public void Publish(List<Row> rows)
    {
        Cats.ContentH = 0.4f * Em + Categories.Length * NavH;
        Cats.Clamp();
        _khTitle = (uint)Category < (uint)Categories.Length ? Categories[Category] : ""; _khPath = "";
        float y = 0.4f * Em;
        for (int i = 0; i < rows.Count; i++)
        {
            Row r = rows[i];
            r.Top = y;
            if (r.Kind == RowKind.Section) r.H = SecH;
            else if (r.Kind == RowKind.Item) r.H = ItemH;
            else if (r.Kind == RowKind.Note) WrapNote(r, ListInnerW());
            else if (r.Kind == RowKind.Channel) { r.Ctl = KnobKind.Slider; r.H = ChanH; r.CtlW = ControlColW; r.Value = FormatValue(r); }
            else
            {
                r.Kind = RowKind.Knob;
                r.SideW = r.Side.Length > 0 && Small != null ? UiText.Measure(Small, r.Side) + 1.1f * Em : 0f;
                r.CtlW = ControlW(r);
                float labelW = LabelW(r);
                if (r.Ctl != KnobKind.Button) r.Label = Wrap(Body, r.Text, labelW);
                r.Help = r.HelpText.Length > 0 ? Wrap(Small, r.HelpText, labelW) : Array.Empty<string>();
                r.H = RowH(r, false);
                if (r.Ctl == KnobKind.Slider) r.Value = FormatValue(r);
            }
            y += r.H;
        }
        Publish(rows, y);
    }

    /// <summary>Swap the laid-out list in, dropping every half-owned row interaction.</summary>
    private void Publish(List<Row> rows, float contentY)
    {
        List.ContentH = contentY + 1.5f * Em;
        List.Clamp();
        _rows = rows;
        _grab = null; ClearEdit(); _hoverRow = null; _hoverDot = null; _hoverDotTip = ""; _confirm = null;
        Tip.Cut();
    }

    /// <summary>A control row's height: its label and help lines with padding, at least the plain or the
    /// helped minimum (an Advanced row is always compact).</summary>
    private float RowH(Row r, bool adv)
        => RustHost.KpRowHeight(r.Label.Length, r.Help.Length, adv, false, Em, BodyLh, SmallLh);

    /// <summary>A consumer slider / channel row's value-box text (a channel reads as a 0..255 integer).</summary>
    private static string FormatValue(Row r)
    {
        float v = r.Min + r.Norm * (r.Max - r.Min);
        return r.Channel >= 0
            ? ((int)(v + 0.5f)).ToString(System.Globalization.CultureInfo.InvariantCulture)
            : v.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture);
    }

    private void AddSection(List<Row> rows, ref float y, Knob k, ref string section, bool inAccordion = false)
    {
        string eff = k.EffectiveSection;
        if (eff == section) return;
        section = eff;
        if (section.Length == 0) return;
        rows.Add(new Row { Kind = RowKind.Section, Text = section.ToUpperInvariant(), Top = y, H = SecH, InAccordion = inAccordion });
        y += SecH;
    }

    /// <summary>A shared submenu's group title: the body face over the group's rows.</summary>
    private void AddHeading(List<Row> rows, ref float y, string title)
    {
        rows.Add(new Row { Kind = RowKind.Heading, Text = title, Top = y, H = BodyLh + 1.4f * Em });
        y += rows[rows.Count - 1].H;
    }

    private void AddKnobRow(List<Row> rows, ref float y, Knob k, bool master, bool adv, int slot = 0, bool searchAdv = false, bool inAccordion = false)
    {
        var r = new Row { Kind = RowKind.Knob, K = k, Ctl = k.Kind, Text = k.Caption?.Invoke() ?? k.Label, Top = y, Master = master, Adv = adv, Slot = slot, SearchAdv = searchAdv, InAccordion = inAccordion };
        r.HasMark = adv && k.Help.Length > 0;
        r.Restart = RustHost.KpRowHasRestartBadge((byte)k.Effect, (byte)k.Kind);
        bool inAlloyCat = (uint)Category < (uint)Categories.Length
                       && string.Equals(Categories[Category], AlloyCategory, StringComparison.OrdinalIgnoreCase);
        r.AlloyBadge = (AlloyRequirement)RustHost.KpAlloyRowBadge((byte)k.AlloyDep, inAlloyCat);
        r.CtlW = ControlW(r);
        r.ExtraW = (r.HasMark && Small != null ? 0.4f * Em + Tooltip.MarkerW(Small) : 0f)
                 + AlloyRowBadgeSpan(r)
                 + (searchAdv ? 0.45f * Em + AdvTagW : 0f)
                 + (r.Restart ? 0.5f * Em + BadgeW : 0f);
        float labelW = LabelW(r);
        if (k.Kind != KnobKind.Button) r.Label = Wrap(Body, k.Label, labelW);
        if (k is KnobLink link) r.Help = Wrap(Small, link.Url, labelW + r.ExtraW);
        else r.Help = [.. (!adv && k.Help.Length > 0 ? k.Help : null) is { } h ? Wrap(Small, h, labelW + r.ExtraW) : [], .. k.Note?.Invoke() is { Length: > 0 } note ? note.Split(Knob.NoteBreak).SelectMany(l => Wrap(Small, l, labelW + r.ExtraW)) : []];
        if (k.Kind == KnobKind.Key) KeyRowHelp(r, labelW + r.ExtraW);
        r.H = RowH(r, adv) + (master ? MasterTop + MasterBottom : 0f);
        r.Refresh();
        r.AnimT = r.On ? 1f : 0f;
        r.AnimSeeded = true;
        y += r.H;
        rows.Add(r);
        if (k.Kind == KnobKind.Swatch && ReferenceEquals(k, _expanded))
            for (int ch = 0; ch < 4; ch++)
            {
                var c = new Row { Kind = RowKind.Channel, K = k, Ctl = KnobKind.Slider, Channel = ch, Slot = slot, Text = ChannelNames[ch], Top = y, H = ChanH, CtlW = ControlColW, InAccordion = inAccordion };
                c.Refresh();
                y += ChanH;
                rows.Add(c);
            }
        if (k is Knob<TextList> kl)
        {
            TextList items = kl.V;
            for (int i = 0; i <= items.Count; i++)
            {
                bool adds = i == items.Count;
                rows.Add(new Row { Kind = RowKind.Item, K = k, Slot = slot, Item = i, Adds = adds, Value = adds ? "" : items[i], Text = k.Hint, Top = y, H = ItemH, InAccordion = inAccordion });
                y += ItemH;
            }
        }
    }

    /// <summary>The width a row's label wraps to: the column less the fixed control column (or wider button), the gap,
    /// the master / accordion inset, and the marker / badge reserve.</summary>
    internal float LabelW(Row r)
        => RustHost.KpLabelWidth(ListInnerW(), (byte)r.Ctl, r.CtlW, ControlColW, Gap, r.ExtraW, r.Master, r.InAccordion, Em);

    private void AddNote(List<Row> rows, ref float y, string text, float w)
    {
        var r = new Row { Kind = RowKind.Note, Text = text, Top = y };
        WrapNote(r, w);
        rows.Add(r);
        y += r.H;
    }

    private void WrapNote(Row r, float w)
    {
        r.Help = Wrap(Small, r.Text, w);
        r.H = 0.6f * Em + r.Help.Length * SmallLh;
    }

    /// <summary>A multi-line element (status, strip): each <c>\n</c> line wrapped in the small face, all lines
    /// in one row of <paramref name="chrome"/> extra height.</summary>
    private void AddLines(List<Row> rows, ref float y, RowKind kind, string text, float w, float chrome)
    {
        var lines = new List<string>();
        foreach (string line in text.Split('\n'))
            lines.AddRange(Wrap(Small, line.Length > 0 ? line : " ", w));
        var r = new Row { Kind = kind, Text = text, Top = y, Help = lines.ToArray() };
        r.H = chrome + r.Help.Length * SmallLh;
        rows.Add(r);
        y += r.H;
    }

    /// <summary>The knob column's inner width: side pads and the gutter off.</summary>
    private float ListInnerW() => List.W - 2f * Pad - List.Width;

    /// <summary>Fixed control width per kind, at layout: sliders (with or without a unit), dropdowns, text boxes and
    /// key binds share <see cref="ControlColW"/> so controls and text columns align vertically across rows.</summary>
    private float ControlW(Row r)
    {
        Knob? k = r.K;
        switch (r.Ctl)
        {
            case KnobKind.Toggle: return r.SideW > 0f ? ToggleW + Gap + r.SideW : ToggleW;
            case KnobKind.Slider:
            case KnobKind.Dropdown:
            case KnobKind.Text:
            case KnobKind.Key:
                return ControlColW;
            // A consumer swatch is the colour box alone; a knob's carries the hex field beside it.
            case KnobKind.Swatch: return k != null ? SwatchW + 0.4f * Em + HexW : SwatchW;
            case KnobKind.Button:
            {
                float w = Body != null ? UiText.Measure(Body, r.Text) : 6f * Em;
                if (k is KnobButton { Confirm: true } && Body != null) { float cw = UiText.Measure(Body, ConfirmText); if (cw > w) w = cw; }
                return MathF.Max(ControlColW, w + 1.8f * Em);
            }
            case KnobKind.Link: return Small != null ? UiText.Measure(Small, CopiedText) + 0.6f * Em : 4f * Em;
            case KnobKind.List: return 0f;
            default: return ControlColW;
        }
    }

    private static string UnitOf(Knob? k) => k switch { Knob<float> f => f.Unit, Knob<int> i => i.Unit, _ => "" };

    /// <summary>A Dropdown row's labels: the knob's whatever its T (the typed field is on <see cref="Knob{T}"/>),
    /// or the consumer's array.</summary>
    private static string[] ChoicesOf(Row r) => r.K switch
    {
        Knob<int> i => i.Choices, Knob<float> f => f.Choices, Knob<string> s => s.Choices, Knob<bool> b => b.Choices,
        Knob<uint> u => u.Choices, null => r.Choices ?? Array.Empty<string>(), _ => Array.Empty<string>(),
    };

    /// <summary>Greedy word wrap in <paramref name="face"/> (cold: substrings are allocated once per layout).</summary>
    internal static string[] Wrap(GlyphAtlas? face, string s, float maxW)
    {
        if (face == null) return new[] { s };
        var lines = new List<string>();
        string[] words = s.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        float space = face.SpaceAdvance > 0f ? face.SpaceAdvance : UiText.Measure(face, " ");
        int start = 0; float lineW = 0f;
        var sb = new System.Text.StringBuilder();
        for (int i = 0; i < words.Length; i++)
        {
            float w = UiText.Measure(face, words[i]);
            if (i > start && lineW + space + w > maxW)
            {
                lines.Add(sb.ToString()); sb.Clear(); start = i; lineW = 0f;
            }
            if (sb.Length > 0) { sb.Append(' '); lineW += space; }
            sb.Append(words[i]); lineW += w;
        }
        if (sb.Length > 0) lines.Add(sb.ToString());
        return lines.ToArray();
    }

    // ---- master state (read per frame: fields only) ----

    /// <summary>Group <paramref name="slot"/>'s value rows are inert: its own master or an ancestor's is off.</summary>
    private bool SlotOff(int slot)
    {
        Knob<bool>[][] gates = _gates;
        if ((uint)slot >= (uint)gates.Length) return false;
        Knob<bool>[] g = gates[slot];
        if (g == null) return false;
        for (int i = 0; i < g.Length; i++) if (!g[i].V) return true;
        return false;
    }

    /// <summary>The lead group's value rows are inert.</summary>
    public bool MasterOff => SlotOff(0);

    /// <summary>A switch a strip was laid for flipped since the layout (from chat): the strips are stale.</summary>
    private bool StripsStale()
    {
        int n = Math.Min(_stripGates.Length, _stripWasOff.Length);
        if (n <= 0) return false;
        Span<byte> live = n <= 64 ? stackalloc byte[n] : new byte[n];
        Span<byte> was = n <= 64 ? stackalloc byte[n] : new byte[n];
        for (int i = 0; i < n; i++)
        {
            live[i] = _stripGates[i].V ? (byte)1 : (byte)0;
            was[i] = _stripWasOff[i] ? (byte)1 : (byte)0;
        }
        return RustHost.KpStripsStale(live, was);
    }

    /// <summary>A row drawn at <see cref="OffAlpha"/> and ignoring presses: a <see cref="Knob.Disabled"/> or held row
    /// always (the master only when held), an Alloy-required knob while Alloy is disabled or unavailable, a button
    /// whose own <see cref="KnobButton.Enabled"/> says no, else a value row (never an action or a link) while its
    /// group's gate is off.</summary>
    public bool Greyed(Row r)
    {
        Knob? k = r.K;
        bool hasKnob = k != null;
        bool alloyDis = hasKnob && k!.AlloyDep == AlloyRequirement.Required && AlloyDisabledForRows;
        bool btnEn = k is not KnobButton { Enabled: { } en } || en();
        return RustHost.KpRowIsGreyed(
            (byte)(k?.Kind ?? r.Ctl),
            (byte)r.Kind,
            hasKnob,
            r.Master,
            hasKnob && k!.Disabled,
            hasKnob && k!.Enforced,
            (byte)(k?.AlloyDep ?? AlloyRequirement.None),
            alloyDis,
            btnEn,
            SlotOff(r.Slot));
    }

    /// <summary>A submenu holding an off-default User or Advanced row (the nav dot). Per frame: a field compare
    /// per knob in its slices, nothing allocated.</summary>
    public static bool SubDirty(SubMenu s)
    {
        for (int i = 0; i < s.Slices.Length; i++)
        {
            Knob[] ks = s.Slices[i].Knobs;
            for (int j = 0; j < ks.Length; j++)
            {
                Knob k = ks[j];
                if ((k.Tier == Tier.User || k.Tier == Tier.Advanced) && !k.IsDefault) return true;
            }
        }
        return false;
    }

    /// <summary>One group's half of <see cref="SubDirty(SubMenu)"/>.</summary>
    public static bool SubDirty(KnobGroup g)
    {
        IReadOnlyList<Knob> ks = g.Knobs;
        for (int i = 0; i < ks.Count; i++)
        {
            Knob k = ks[i];
            if ((k.Tier == Tier.User || k.Tier == Tier.Advanced) && !k.IsDefault) return true;
        }
        return false;
    }

    private bool ConfirmArmed(Row r)
        => RustHost.KpIsWindowActive(ReferenceEquals(_confirm, r), Clock(), _confirmAt, (long)(KnobButton.ConfirmSec * Stopwatch.Frequency));
    private bool CopiedShown(Row r)
        => RustHost.KpIsWindowActive(ReferenceEquals(_copied, r), Clock(), _copiedAt, (long)(CopiedSec * Stopwatch.Frequency));

    // ---- geometry shared by draw and hit-test ----

    private float NavTop(ScrollColumn col, int i) => col.ToScreen(0.4f * Em + i * NavH);

    private int NavAt(ScrollColumn col, int count, float mx, float my)
    {
        if (!col.Contains(mx, my) || col.OverBar(mx, my)) return -1;
        return RustHost.KpNavHit(col.ToContent(my), Em, NavH, count);
    }

    /// <summary>Screen y a row's top is drawn at.</summary>
    public float RowTop(Row r) => List.ToScreen(r.Top);

    /// <summary>The row under the pointer, with its screen top.</summary>
    private Row? RowAt(float mx, float my, out float top)
    {
        top = 0f;
        if (!List.Contains(mx, my) || List.OverBar(mx, my)) return null;
        float cy = List.ToContent(my);
        var rows = _rows;
        for (int i = 0; i < rows.Count; i++)
            if (cy >= rows[i].Top && cy < rows[i].Top + rows[i].H) { top = RowTop(rows[i]); return rows[i]; }
        return null;
    }

    /// <summary>Left edge of a row's label: the master inset, accordion indent, or channel indent applied.</summary>
    private float RowLeft(Row r)
        => List.X + Pad + (r.Master ? MasterPadX : (r.Kind == RowKind.Channel ? ChanIndent : 0f) + (r.InAccordion ? AccIndent : 0f));

    /// <summary>Right edge of a row's control span and its vertical centre (the label's first line, or the
    /// channel row's middle).</summary>
    private void ControlAnchor(Row r, float top, out float right, out float cy)
    {
        right = List.X + List.W - Pad - List.Width - (r.Master ? MasterPadX : 0f);
        cy = r.Kind == RowKind.Channel ? top + r.H * 0.5f : top + (r.Master ? MasterTop : 0f) + RowPadY + BodyLh * 0.5f;
    }

    internal void TrackRect(Row r, float top, out float x0, out float x1, out float cy)
    {
        ControlAnchor(r, top, out float right, out cy);
        x1 = right - r.CtlW + TrackW; x0 = right - r.CtlW;
    }

    internal void ValueRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out float cy);
        x0 = right - r.CtlW + TrackW + Gap; x1 = x0 + ValueW;
        y0 = cy - CtlH * 0.5f; y1 = cy + CtlH * 0.5f;
    }

    /// <summary>The one box of a dropdown / text / button / swatch control (the right-aligned span; a knob
    /// swatch's is its hex field).</summary>
    internal void BoxRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out float cy);
        x1 = right; x0 = right - r.CtlW;
        if (r.Ctl == KnobKind.Swatch && r.K != null) x0 = right - HexW;
        y0 = cy - CtlH * 0.5f; y1 = cy + CtlH * 0.5f;
    }

    /// <summary>A toggle row's side button (<see cref="Row.Side"/>), left of the toggle.</summary>
    internal void SideRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out float cy);
        x1 = right - ToggleW - Gap; x0 = x1 - r.SideW;
        y0 = cy - CtlH * 0.5f; y1 = cy + CtlH * 0.5f;
    }

    /// <summary>The colour box left of a swatch's hex field: its press expands the channels.</summary>
    private void SwatchRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out float cy);
        x1 = right - HexW - 0.4f * Em; x0 = x1 - SwatchW;
        y0 = cy - 0.7f * Em; y1 = cy + 0.7f * Em;
    }

    /// <summary>A list item row's text box: indented like a channel row, running to the remove × (the add box keeps
    /// the same width so the boxes line up).</summary>
    internal void ItemRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out _);
        float cy = top + r.H * 0.5f;
        x0 = List.X + Pad + ChanIndent; x1 = right - CtlH - 0.4f * Em;
        y0 = cy - CtlH * 0.5f; y1 = cy + CtlH * 0.5f;
    }

    /// <summary>A list item row's remove ×: a square at the column's right edge.</summary>
    internal void RemoveRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out float right, out _);
        float cy = top + r.H * 0.5f;
        x0 = right - CtlH; x1 = right;
        y0 = cy - CtlH * 0.5f; y1 = cy + CtlH * 0.5f;
    }

    /// <summary>Hit box for a row's off-default dot in the left margin gutter, centred on the dot.</summary>
    internal void DotRect(Row r, float top, out float x0, out float x1, out float y0, out float y1)
    {
        ControlAnchor(r, top, out _, out float cy);
        x0 = List.X + 0.05f * Em;
        x1 = List.X + 0.95f * Em;
        float hy = 0.52f * Em;
        y0 = cy - hy;
        y1 = cy + hy;
    }

    private bool CanResetDot(Row r)
        => RustHost.KpCanResetDot((byte)r.Kind, r.K != null, r.K?.IsDefault ?? true, Greyed(r));

    /// <summary>Tooltip for an off-default row's reset dot: names the preset rung when the knob ladders on a
    /// quality driver, else the knob's declared default.</summary>
    internal static string ResetTip(Knob k)
    {
        string def = k.FormatDefaultDisplay();
        if (k.Kind == KnobKind.Key && def.Length == 0) def = UnboundText;
        if (k.Driver is { WholeSetup: false } driver)
        {
            string preset = driver.FormatChoice();
            if (preset.Length > 0)
                return def.Length > 0 && !string.Equals(preset, def, StringComparison.OrdinalIgnoreCase)
                    ? $"Reset to {preset} preset ({def})"
                    : $"Reset to {preset} preset";
            return def.Length > 0 ? $"Reset to preset default ({def})" : "Reset to preset default";
        }
        return def.Length > 0 ? $"Reset to default ({def})" : "Reset to default";
    }

    /// <summary>The <c>(?)</c> marker's left edge on an Advanced row (after the label's first line).</summary>
    private float MarkX(Row r)
        => RowLeft(r) + (Body != null && r.Label.Length > 0 ? UiText.Measure(Body, r.Label[0]) : 0f) + 0.4f * Em;

    private bool In(float mx, float my, float x0, float x1, float y0, float y1)
        => RustHost.KpRectContains(mx, my, x0, x1, y0, y1);

    // ---- input (cold) ----

    /// <summary>Press. Consumed when it landed on the panel (or its open list); a press elsewhere is not ours --
    /// unless <see cref="Modal"/>, where it closes the panel and is ours.</summary>
    public bool MouseDown(float mx, float my)
    {
        _lastMx = mx; _lastMy = my;
        if (!Open) return false;
        if (Drop.Open)
        {
            object? tag = Drop.Tag;
            Drop.MouseDown(mx, my, out int picked);
            if (picked >= 0 && tag is Row dr) PickChoice(dr, picked);
            else if (picked >= 0 && ReferenceEquals(tag, HeaderChoiceTag)) { HeaderChoice = picked; HeaderChoicePicked?.Invoke(picked); }
            _pressed = true;
            return true;
        }
        if (!Contains(mx, my))
        {
            if (!Modal) return false;
            Close(); _pressed = true;
            return true;
        }
        _pressed = true; _grab = null; Mover?.Cancel();
        _pressBtn = null; _pressBtnWasArmed = null;
        _pressClose = false; _pressCollapse = false; _pressHeaderBtn = false; _pressReset = false; _pressResetWasArmed = false;
        Row? armed = _confirm; _confirm = null;
        bool wasResetArmed = ResetConfirmArmed; DisarmReset();
        if (KeyDismissed()) return true;
        Tip.Cut();
        if (_editRow != null && ClickInEditBox(mx, my)) return true;
        bool moved = _editRow != null && Commit();
        if (OverClose(mx, my)) { _pressClose = true; return true; }
        if (OverCollapse(mx, my)) { _pressCollapse = true; return true; }
        if (OverHeaderButton(mx, my)) { _pressHeaderBtn = true; return true; }
        if (OverHeaderChoice(mx, my)) { OpenHeaderChoice(); return true; }
        if (ClickSearch(mx, my)) return true;
        if (my < Y + HeaderH) { BeginMove(mx, my); return true; }
        if (ClickAlloyDock(mx, my)) { UiSound.PlayCheck(); return true; }
        if (HasFooter && mx >= List.X && my >= Y + H - FooterH)
        {
            if (OverReset(mx, my)) { _pressReset = true; _pressResetWasArmed = wasResetArmed; }
            return true;
        }
        if (Cats.MouseDown(mx, my) || SubCol.MouseDown(mx, my) || List.MouseDown(mx, my)) return true;
        int c = CatAt(mx, my);
        if (c >= 0)
        {
            int routed = RustHost.KpRouteCategoryClick(c, Category, Categories.Length, CategoryPicked != null);
            if (routed < 0) return true;
            if (CategoryPicked != null) CategoryPicked(routed);
            else Category = routed;
            UiSound.PlaySelect();
            if (SearchActive)
            {
                _searchInteracted = true;
                RebuildSubs();
                int first = FirstMatchingSub();
                SelectSub(first >= 0 ? first : 0);
                SubCol.Reset();
                LayoutRows();
                TriggerContentAnim();
                return true;
            }
            SelectSub(0); SubCol.Reset(); Relayout(); TriggerContentAnim();
            return true;
        }
        int s = NavAt(SubCol, _subs.Length, mx, my);
        if (s >= 0)
        {
            if (s != Sub)
            {
                UiSound.PlaySelect();
                if (SearchActive) _searchInteracted = true;
                SelectSub(s); LayoutRows(); TriggerContentAnim();
            }
            return true;
        }
        SubMenu? g0 = Sub >= 0 && Sub < _subs.Length ? _subs[Sub] : null;
        // A parent flipped from chat since the layout: the strip is stale, re-lay out before hit-testing.
        if (StripsStale()) LayoutRows();
        if (moved) return true;   // a list gained or lost an item: every row under it moved since the press was aimed
        Row? r = RowAt(mx, my, out float top);
        if (r == null) return true;
        if (r.Kind == RowKind.Accordion && r.AccordionKey != null)
        {
            UiSound.PlayButton();
            bool openNow = RustHost.KpAccordionToggle(_openAccordions.Contains(r.AccordionKey));
            if (openNow) _openAccordions.Add(r.AccordionKey); else _openAccordions.Remove(r.AccordionKey);
            LayoutRows();
            TriggerContentAnim();
            return true;
        }
        if (r.Kind == RowKind.Advanced) { UiSound.PlayButton(); AdvOpen = !AdvOpen; LayoutRows(); TriggerContentAnim(); return true; }
        if (r.Kind == RowKind.Strip && r.K is Knob<bool> sw) { UiSound.PlayCheck(); sw.Set(true); RefreshRestartSummary(); LayoutRows(); return true; }
        if (r.Kind != RowKind.Knob && r.Kind != RowKind.Channel && r.Kind != RowKind.Item) return true;
        if (Greyed(r)) return true;
        if (SearchActive) _searchInteracted = true;
        if (CanResetDot(r))
        {
            DotRect(r, top, out float dx0, out float dx1, out float dy0, out float dy1);
            if (In(mx, my, dx0, dx1, dy0, dy1)) { UiSound.PlayButton(); ResetRow(r, g0); return true; }
        }
        if (r.Kind == RowKind.Item) { ItemPress(r, top, mx, my); return true; }
        if (r.Ctl == KnobKind.Slider) { SliderPress(r, top, mx, my); return true; }
        if (r.Ctl == KnobKind.Dropdown) { DropPress(r, top, mx, my); return true; }
        if (r.K == null)
        {
            if (r.Ctl == KnobKind.Button)
            {
                BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) _pressBtn = r;
                return true;
            }
            ConsumerPress(r, top, mx, my);
            return true;
        }
        Knob k = r.K;
        switch (k.Kind)
        {
            case KnobKind.Toggle:
                UiSound.PlayCheck();
                if (k is Knob<bool> kb) kb.Set(!kb.V); else { k.Parse(r.On ? "0" : "1"); r.Dirty = true; }
                RefreshRestartSummary();
                if (ReferenceEquals(k, AlloyKnobSource()) || StripsStale()) LayoutRows();
                else RefreshStatus(g0);
                break;
            case KnobKind.Text:
            {
                BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { UiSound.PlayButton(); BeginEdit(r, k.Format()); }
                break;
            }
            case KnobKind.Swatch:
            {
                BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { UiSound.PlayButton(); BeginEdit(r, k.Format()); break; }
                SwatchRect(r, top, out float sx0, out float sx1, out float sy0, out float sy1);
                if (In(mx, my, sx0, sx1, sy0, sy1)) { UiSound.PlayButton(); _expanded = ReferenceEquals(_expanded, k) ? null : k; LayoutRows(); }
                break;
            }
            case KnobKind.Button:
            {
                BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                if (!In(mx, my, bx0, bx1, by0, by1) || k is not KnobButton) break;
                _pressBtn = r;
                _pressBtnWasArmed = armed;
                break;
            }
            case KnobKind.Link:
            {
                if (k is KnobLink link && CopyText(link.Url)) { UiSound.PlaySelect(); _copied = r; _copiedAt = Clock(); }
                break;
            }
            case KnobKind.Key: KeyPress(r, top, mx, my); break;
        }
        return true;
    }

    /// <summary>A press on a slider or channel row: the value box starts an edit, the track (with a margin)
    /// starts the drag and applies at once.</summary>
    private void SliderPress(Row r, float top, float mx, float my)
    {
        ValueRect(r, top, out float vx0, out float vx1, out float vy0, out float vy1);
        if (In(mx, my, vx0, vx1, vy0, vy1)) { BeginEdit(r, ""); return; }
        TrackRect(r, top, out float tx0, out float tx1, out float cy);
        if (mx >= tx0 - 0.4f * Em && mx < tx1 + 0.4f * Em && my >= cy - Em && my < cy + Em) { _grab = r; SetSliderFromX(r, mx); }
    }

    /// <summary>A press on a list item row: its box starts an edit seeded with the item (the add box, empty); the ×
    /// removes the item.</summary>
    private void ItemPress(Row r, float top, float mx, float my)
    {
        ItemRect(r, top, out float x0, out float x1, out float y0, out float y1);
        if (In(mx, my, x0, x1, y0, y1)) { BeginEdit(r, r.Value); return; }
        RemoveRect(r, top, out x0, out x1, out y0, out y1);
        if (r.Adds || !In(mx, my, x0, x1, y0, y1)) return;
        if (r.K is not Knob<TextList> kl) CommitLabel?.Invoke(r, "");
        else if (r.Item < kl.V.Count) kl.Set(kl.V.RemoveAt(r.Item));
        LayoutRows();
    }

    /// <summary>A press on a dropdown row: its box opens the list on the current choice.</summary>
    private void DropPress(Row r, float top, float mx, float my)
    {
        BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
        string[] choices = ChoicesOf(r);
        if (In(mx, my, bx0, bx1, by0, by1) && choices.Length > 0)
            Drop.OpenAt(choices, r.Selected, r, bx0, by0, by1, bx1 - bx0, CtlH, VpH, search: choices.Length > Dropdown.MaxVisible);
    }

    /// <summary>A press on a consumer row that is neither slider nor dropdown: a text box starts its edit, a
    /// button fires only from its box, anything else (toggle, swatch) anywhere -- then the consumer relays out.</summary>
    private void ConsumerPress(Row r, float top, float mx, float my)
    {
        if (r.SideW > 0f)
        {
            SideRect(r, top, out float sx0, out float sx1, out float sy0, out float sy1);
            if (In(mx, my, sx0, sx1, sy0, sy1)) { UiSound.PlayButton(); SidePressed?.Invoke(r); Relayout(); return; }
        }
        if (r.Ctl == KnobKind.Text || r.Ctl == KnobKind.Button)
        {
            BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
            if (!In(mx, my, bx0, bx1, by0, by1)) return;
            if (r.Ctl == KnobKind.Text) { BeginEdit(r, r.Value); return; }
        }
        RowPressed?.Invoke(r);
        Relayout();
    }

    /// <summary>Reset one knob row back to its default (or current preset rung), re-laying out when it owns
    /// child rows or ladder members, or when a status line / strip / ShowIf predicate changed.</summary>
    private void ResetRow(Row r, SubMenu? g0)
    {
        if (r.K == null) return;
        Knob k = r.K;
        k.Reset();
        r.Dirty = true;
        _hoverDot = null;
        _hoverDotTip = "";
        RefreshRestartSummary();
        if (k.Members != null || k.Kind == KnobKind.List || ReferenceEquals(k, AlloyKnobSource()) || StripsStale())
        {
            if (SearchActive) ApplySearch(autoNavigate: false); else LayoutRows();
        }
        else
        {
            r.Refresh();
            RefreshStatus(g0);
        }
    }

    /// <summary>After a press that may have changed the group's status line: re-lay out when it did.</summary>
    private void RefreshStatus(SubMenu? g0)
    {
        if (g0 == null) return;
        if (SearchActive) { ApplySearch(autoNavigate: false); return; }
        string now = "";
        foreach (KnobGroup g in g0.Groups) now += (g.PanelStatus?.Invoke() ?? "") + ShowSig(g) + "\u0001";
        if (now != _statusText) LayoutRows();
    }

    /// <summary>Motion: a header drag moves the panel, a grabbed slider or thumb tracks, the open list hovers;
    /// otherwise the nav hover, the row hover and the marker hover for the tooltip. True when consumed (a drag)
    /// or something to redraw changed.</summary>
    public bool MouseMove(float mx, float my)
    {
        _lastMx = mx; _lastMy = my;
        if (!Open) return false;
        if (Mover is { Active: true } mover)
        {
            mover.Motion(mx, my);
            X = mover.Window.X; Y = mover.Window.Y;
            Place();
            return true;
        }
        if (Collapsed || Drop.Open)
        {
            if (Collapsed)
            {
                bool hc2 = OverClose(mx, my), hcol2 = OverCollapse(mx, my), hhb2 = OverHeaderButton(mx, my);
                bool ch2 = hc2 != _hoverClose || hcol2 != _hoverCollapse || hhb2 != _hoverHeaderBtn;
                _hoverClose = hc2; _hoverCollapse = hcol2; _hoverHeaderBtn = hhb2;
                return ch2 && Contains(mx, my);
            }
            return Drop.MouseMove(mx, my);
        }
        if (MoveSearch(mx, my) && _search.Dragging) return true;
        if (Cats.MouseMove(mx, my) || SubCol.MouseMove(mx, my) || List.MouseMove(mx, my)) return true;
        if (_grab != null) { SetSliderFromX(_grab, mx); return true; }
        bool hcl = OverClose(mx, my), hco = OverCollapse(mx, my), hhb = OverHeaderButton(mx, my);
        int hc = CatAt(mx, my), hs = NavAt(SubCol, _subs.Length, mx, my);
        bool changed = hc != _hoverCat || hs != _hoverSub || hcl != _hoverClose || hco != _hoverCollapse || hhb != _hoverHeaderBtn;
        _hoverCat = hc; _hoverSub = hs; _hoverClose = hcl; _hoverCollapse = hco; _hoverHeaderBtn = hhb;
        if (HoverAlloyDock(mx, my)) return true;
        if (HoverFooter(mx, my)) changed = true;
        Row? r = RowAt(mx, my, out float top);
        if (!ReferenceEquals(r, _hoverRow)) { _hoverRow = r; changed = true; }
        Row? hd = null;
        if (r != null && CanResetDot(r))
        {
            DotRect(r, top, out float dx0, out float dx1, out float dy0, out float dy1);
            if (In(mx, my, dx0, dx1, dy0, dy1)) hd = r;
        }
        if (!ReferenceEquals(hd, _hoverDot))
        {
            _hoverDot = hd;
            _hoverDotTip = hd?.K != null ? ResetTip(hd.K) : "";
            changed = true;
        }
        if (hd != null && hd.K != null)
        {
            DotRect(hd, top, out float dx0, out _, out float dy0, out float dy1);
            Tip.Hover(hd.K, _hoverDotTip, dx0, dy0, dy1);
            return true;
        }
        if (r != null && r.HasMark && Small != null && r.K != null)
        {
            float x0 = MarkX(r), x1 = x0 + Tooltip.MarkerW(Small);
            if (mx >= x0 && mx < x1) { Tip.Hover(r, r.K.Help, x0, top, top + r.H); return true; }
        }
        if (r != null && HoverAlloyBadge(r, top, mx)) return true;
        if (HasFooter && _restartPending > 0 && Small != null && mx >= List.X && my >= Y + H - FooterH
            && mx < List.X + Pad + UiText.Measure(Small, _restartLabel))
            return true;
        if (Tip.Leave()) changed = true;
        return changed && Contains(mx, my);
    }

    /// <summary>Wheel: the open list, else whichever column is under the last pointer position.</summary>
    public bool MouseWheel(int dy)
    {
        if (!Open || Collapsed) return false;
        if (Drop.Open) return Drop.MouseWheel(dy);
        float step = WheelEm * Em;
        if (Cats.Contains(_lastMx, _lastMy)) { Cats.MouseWheel(dy, step); return true; }
        if (SubCol.Contains(_lastMx, _lastMy)) { SubCol.MouseWheel(dy, step); return true; }
        if (List.Contains(_lastMx, _lastMy) || Contains(_lastMx, _lastMy)) { List.MouseWheel(dy, step); _hoverDot = null; _hoverDotTip = ""; Tip.Cut(); return true; }
        return false;
    }

    /// <summary>Release: consumed iff the press was ours. Ends every drag and commits any armed button press if
    /// released inside its hit box.</summary>
    public bool MouseUp()
    {
        bool c = _pressed;
        bool pClose = _pressClose, pCol = _pressCollapse, pHdr = _pressHeaderBtn, pReset = _pressReset, pResetArmed = _pressResetWasArmed;
        Row? pBtn = _pressBtn, pBtnArmed = _pressBtnWasArmed;
        _pressed = false; _grab = null; Mover?.Release();
        _pressClose = false; _pressCollapse = false; _pressHeaderBtn = false; _pressReset = false; _pressResetWasArmed = false;
        _pressBtn = null; _pressBtnWasArmed = null;
        _search.MouseUp();
        Cats.MouseUp(); SubCol.MouseUp(); List.MouseUp(); Drop.MouseUp();
        if (!Open) return c;
        if (pClose && OverClose(_lastMx, _lastMy)) { Close(); return c; }
        if (pCol && OverCollapse(_lastMx, _lastMy)) { UiSound.PlayButton(); ToggleCollapse(); return c; }
        if (pHdr && OverHeaderButton(_lastMx, _lastMy)) { UiSound.PlayButton(); HeaderActionPressed?.Invoke(); return c; }
        if (pReset && OverReset(_lastMx, _lastMy)) { UiSound.PlayButton(); ClickFooter(_lastMx, _lastMy, pResetArmed); return c; }
        if (pBtn != null && !Collapsed)
        {
            Row? cur = RowAt(_lastMx, _lastMy, out float top);
            if (ReferenceEquals(cur, pBtn))
            {
                BoxRect(pBtn, top, out float bx0, out float bx1, out float by0, out float by1);
                if (In(_lastMx, _lastMy, bx0, bx1, by0, by1))
                {
                    if (pBtn.K == null) { UiSound.PlayButton(); RowPressed?.Invoke(pBtn); Relayout(); }
                    else if (pBtn.K is KnobButton kb2)
                    {
                        UiSound.PlayButton();
                        if (kb2.Confirm && !(ReferenceEquals(pBtnArmed, pBtn) && Clock() - _confirmAt < (long)(KnobButton.ConfirmSec * Stopwatch.Frequency)))
                        {
                            _confirm = pBtn; _confirmAt = Clock();
                        }
                        else
                        {
                            kb2.Press();
                            if (kb2.Note != null) Relayout();   // the press may have changed the line under its row
                            RefreshRestartSummary();
                            RefreshStatus(Sub >= 0 && Sub < _subs.Length ? _subs[Sub] : null);
                        }
                    }
                }
            }
        }
        return c;
    }

    public bool Moving => Mover is { Placing: true };

    /// <summary>A header press: the mover grabs the panel at the pointer. The frame clamps and snaps with its window's
    /// own rect, so that is made the panel's first.</summary>
    private void BeginMove(float mx, float my)
    {
        if (Mover is not { } mover) return;
        Window w = mover.Window;
        w.X = X; w.Y = Y; w.W = W; w.H = ShownH;
        mover.Press(mx, my);
    }

    /// <summary>The window lost focus (an Alt-Tab with a button held): every drag ends where it stands, with no release to
    /// fire a button or save anything. The press stays ours, so the late release is still swallowed.</summary>
    public void CancelDrags()
    {
        Mover?.Cancel(); _grab = null;
        _pressClose = false; _pressCollapse = false; _pressHeaderBtn = false; _pressReset = false; _pressResetWasArmed = false;
        _pressBtn = null; _pressBtnWasArmed = null;
        _search.MouseUp();
        Cats.MouseUp(); SubCol.MouseUp(); List.MouseUp(); Drop.MouseUp();
    }

    /// <summary>True while a slider is being dragged: a consumer's model changes per motion.</summary>
    public bool SliderDragging => _grab != null;

    /// <summary>A pick from the open list: a consumer row takes the index and the consumer relays out; a knob's
    /// choice label round-trips through <see cref="Knob.Parse"/>, which takes a label for any T.</summary>
    private void PickChoice(Row r, int i)
    {
        string[] choices = ChoicesOf(r);
        if (i < 0 || i >= choices.Length) return;
        if (r.K == null) { r.Selected = i; RowPressed?.Invoke(r); Relayout(); return; }
        switch (r.K)
        {
            case Knob<int> ki: ki.Set(ki.Values[i]); break;
            case Knob<float> kf: kf.Set(kf.Values[i]); break;
            case Knob<string> ks: ks.Set(ks.Values[i]); break;
            case Knob<bool> kb: kb.Set(kb.Values[i]); break;
            case Knob<uint> ku: ku.Set(ku.Values[i]); break;
            default: r.K!.Parse(choices[i]); r.Dirty = true; break;
        }
        // A ladder driver moved its members' defaults (and maybe a status line): every row's dot is stale.
        RefreshRestartSummary();
        if (SearchActive) ApplySearch(autoNavigate: false);
        else if (r.K.Members != null) LayoutRows();
        else RefreshStatus(Sub >= 0 && Sub < _subs.Length ? _subs[Sub] : null);
    }

    /// <summary>The slider: pointer x to a value snapped to the knob's step, applied as a set per motion. A
    /// channel row sets its byte of the swatch; a consumer row goes through <see cref="ApplyValue"/>.</summary>
    private void SetSliderFromX(Row r, float mx)
    {
        TrackRect(r, RowTop(r), out float x0, out float x1, out _);
        float norm = RustHost.KpSliderXToNorm(mx, x0, x1);
        if (r.K == null) { Apply(r, r.Min + norm * (r.Max - r.Min)); return; }
        if (r.Kind == RowKind.Channel) { SetChannel(r, (int)MathF.Round(norm * 255f)); return; }
        switch (r.K)
        {
            case Knob<float> kf:
            {
                float v = RustHost.KpSliderSnapF32(norm, kf.Min, kf.Max, kf.Step, kf.Tapered);
                if (v != kf.V) { kf.Set(v); if (kf.Effect == Effect.Restart) RefreshRestartSummary(); }
                break;
            }
            case Knob<int> ki:
            {
                int v = RustHost.KpSliderSnapI32(norm, ki.Min, ki.Max, ki.Step);
                if (v != ki.V) { ki.Set(v); if (ki.Effect == Effect.Restart) RefreshRestartSummary(); }
                break;
            }
        }
    }

    /// <summary>A consumer slider's value: the consumer writes it and mirrors Norm; the value text follows.</summary>
    private void Apply(Row r, float v)
    {
        ApplyValue?.Invoke(r, v);
        r.Value = FormatValue(r);
    }

    /// <summary>One byte of the swatch (0 R … 3 A) as a set of the whole colour.</summary>
    private static void SetChannel(Row r, int v)
    {
        if (r.K is not Knob<uint> ku || r.Channel < 0) return;
        uint next = RustHost.KpPackRgbaChannel(ku.V, r.Channel, v);
        if (next != ku.V)
        {
            ThemeTransition.BeginSuppress();
            try { ku.Set(next); }
            finally { ThemeTransition.EndSuppress(); }
        }
    }

    // ---- draw (hot, zero-alloc) ----

    /// <summary>Draw the whole panel: chrome, the columns clipped to their boxes, their scrollbars, then the open
    /// dropdown list and the tooltip on top. The flat look is one batch for the caller to upload; the native look
    /// is two passes over one skin, so the body art lands under the body and the overlay art over it -- the body
    /// pass is uploaded here and <paramref name="b"/> comes back holding the overlay alone. Allocates nothing.</summary>
    public void Emit(VertexBatch b)
    {
        if (!Open || Body == null || Small == null) return;
        bool wasNative = NativeArt;
        Skin? skin = Art();
        if (NativeArt != wasNative) { Place(); Relayout(); }
        Skin? rowArt = RowArt(skin);
        skin?.Begin();
        rowArt?.Begin();
        EmitBody(b, skin, rowArt);
        if (skin == null) { EmitOver(b, null); return; }
        skin.Flush();
        if (rowArt != null) FlushRowArt(rowArt);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        b.Clear();
        skin.Begin();
        EmitOver(b, skin);
        skin.Flush();
    }

    /// <summary>The open dropdown list and the tooltip, over everything the body pass drew.</summary>
    private void EmitOver(VertexBatch b, Skin? skin)
    {
        GlyphAtlas? body = Body, small = Small;
        if (body == null || small == null) return;
        Drop.Draw(b, body, body.Ascent, C(ListBg), C(Selected), Tx, skin);
        Tip.Draw(b, small, small.Ascent, C(ListBg), Tx, VpW, VpH, skin);
    }

    /// <summary>The panel itself: chrome, the three columns and their rows. <paramref name="rowArt"/> is the art of
    /// everything inside the scrolling row column; <paramref name="skin"/> the window's own.</summary>
    private void EmitBody(VertexBatch b, Skin? skin, Skin? rowArt)
    {
        GlyphAtlas body = Body!, small = Small!;
        float x = X, y = Y, w = W, h = ShownH, em = Em;
        StepAnim();
        StepSeeThrough();
        SyncColumnLook();
        SeeMark(b, skin, rowArt);

        float bgA = Math.Clamp(BgAlpha, 0.25f, 1f);
        if (!Collapsed) DropShadow(b, x, y, x + w, y + h, bgA);
        if (!Art(skin, NativeChrome.Frame, x, y, x + w, y + h, bgA))
        {
            if (!Collapsed)
            {
                float mainX0 = System.MathF.Max(List.X, x + 1f);
                Fill(b, mainX0, y + HeaderH, x + w - 1f, y + h - 1f, PanelBg, 0.96f * bgA);
            }
            Outline(b, x, y, x + w, y + h, Border);
        }
        SeeFade(b, skin, rowArt);
        // header: title, search box (registry mode), header controls, collapse, close ×
        if (!Art(skin, NativeChrome.Header, x + 1f, y + 1f, x + w - 1f, y + HeaderH, bgA))
        {
            Fill(b, x + 1f, y + 1f, x + w - 1f, y + HeaderH - 1f, HeaderBg, bgA);
            if (!Collapsed) Fill(b, x + 1f, y + HeaderH - 1f, x + w - 1f, y + HeaderH, Border);
        }
        float hbase = y + (HeaderH - body.LineHeight) * 0.5f + body.Ascent;
        float closeX1 = x + w - Pad + 0.2f * em, closeX0 = closeX1 - CloseW;
        bool closeHot = _hoverClose, closePr = _pressClose && closeHot;
        float cpo = UiChrome.PressOffset(closePr);
        if (!Art(skin, NativeChrome.Close, closeX0 + cpo, y + (HeaderH - CloseW) * 0.5f + cpo, closeX1 + cpo, y + (HeaderH + CloseW) * 0.5f + cpo))
        {
            if (closeHot || closePr) Fill(b, closeX0, y + 2f, closeX1, y + HeaderH - 2f, closePr ? Warn : Accent, 0.55f);
            UiText.Draw(b, body, "×", closeX0 + (CloseW - UiText.Measure(body, "×")) * 0.5f + cpo, hbase + cpo, closeHot || closePr ? Hi : Grip, closeX1);
        }
        DrawCollapse(b, body, closeX0, hbase);
        float titleClip1 = DrawHeaderChoice(b, body, hbase, DrawHeaderButton(b, body, skin, hbase, closeX0 - CollapseSpan - 0.6f * em));
        titleClip1 = DrawSearchBox(b, skin, body, small, hbase, titleClip1);
        if (Collapsed) UiText.Draw(b, body, Title, x + Pad, hbase, Tx, titleClip1);
        else UiText.DrawShadowed(b, body, Title, x + Pad, hbase, Tx, titleClip1);
        if (Collapsed) return;
        SeeMark(b, skin, rowArt);

        // categories (+ ALLOY ONLY divider & always-visible Alloy dock)
        ColumnBg(b, skin, Cats, CatBg, insetLeft: true, bgAlpha: bgA);
        b.ClipY(Cats.Y, Cats.Y + Cats.H);
        DrawAlloyCatDivider(b, small);
        int alloyIdx = AlloyCatIndex;
        bool dimAlloyCat = AlloyDisabledForRows;
        bool searching = SearchActive;
        for (int i = 0; i < Categories.Length; i++)
        {
            bool isAlloy = i == alloyIdx;
            bool sel = i == Category;
            int mc = searching ? CatMatchCount(i) : 0;
            bool hit = searching && mc > 0;
            float a = searching
                ? (hit ? (isAlloy && dimAlloyCat ? 0.72f : 1f) : (sel ? 0.65f : OffAlpha))
                : (isAlloy && dimAlloyCat ? 0.6f : 1f);
            NavCat(b, body, small, i, Categories[i], sel, i == _hoverCat, isAlloy, a, highlight: hit, badge: searching ? CatMatchBadge(i) : "");
        }
        if (!float.IsNaN(_catBarY) && (uint)Category < (uint)Categories.Length)
            Fill(b, Cats.X, _catBarY, Cats.X + 3f, _catBarY + NavH, Accent2, searching && CatMatchCount(Category) == 0 ? 0.5f : 1f);
        b.ClearClip();
        Cats.Draw(b, C(Accent), skin);
        DrawAlloyDock(b, skin, body, small);

        // submenus, each with its dot when a row is off-default (and search highlight/count while searching)
        if (SubFrac > 0f)
        {
            ColumnBg(b, skin, SubCol, SubBg, bgAlpha: bgA);
            b.ClipY(SubCol.Y, SubCol.Y + SubCol.H);
            var subs = _subs;
            for (int i = 0; i < subs.Length; i++)
            {
                bool sel = i == Sub;
                int mc = searching ? SubMatchCount(i) : 0;
                bool hit = searching && mc > 0;
                float a = searching ? (hit ? 1f : (sel ? 0.65f : OffAlpha)) : 1f;
                Nav(b, body, small, SubCol, i, subs[i].Name, sel, i == _hoverSub, SubDirty(subs[i]), a, drawBar: false, highlight: hit, badge: searching ? SubMatchBadge(i) : "");
            }
            if (!float.IsNaN(_subBarY) && (uint)Sub < (uint)subs.Length)
                Fill(b, SubCol.X, _subBarY, SubCol.X + 3f, _subBarY + NavH, Accent2, searching && SubMatchCount(Sub) == 0 ? 0.5f : 1f);
            b.ClearClip();
            SubCol.Draw(b, C(Accent), skin);
        }

        // knob column head: submenu title + its path (reset moved safely to the bottom footer)
        float kx = List.X, khTop = List.Y - KHeadH;
        float titleClip = kx + List.W - Pad;
        UiText.Draw(b, body, _khTitle, kx + Pad, khTop + 0.6f * em + body.Ascent, Tx, titleClip);
        if (_khPath.Length > 0) UiText.Draw(b, small, _khPath, kx + Pad, khTop + 0.6f * em + body.LineHeight + small.Ascent, Tx3, titleClip);
        Fill(b, kx, List.Y - 1f, kx + List.W, List.Y, ColBorder);

        // rows
        float clip0 = List.Y, clip1 = List.Y + List.H;
        float colRight = kx + List.W - Pad - List.Width;
        float ca = _contentAlpha, slideY = _contentSlideY;
        b.ClipY(clip0, clip1);
        var rows = _rows;
        bool seeAfter = false;
        for (int i = 0; i < rows.Count; i++)
        {
            Row r = rows[i];
            if (seeAfter) { SeeMark(b, skin, rowArt); seeAfter = false; }
            float top = RowTop(r) + slideY;
            if (top + r.H <= clip0 || top >= clip1) continue;
            if (_seeT > 0f && ReferenceEquals(r, _grab))
            {
                // The dragged row stays whole on its own backdrop; what came before it fades.
                SeeFade(b, skin, rowArt);
                SeeBackdrop(b, skin, r, top, bgA);
                seeAfter = true;
            }
            if (r.InAccordion)
                Fill(b, kx + Pad + 0.15f * em, top, kx + Pad + 0.15f * em + 2f, top + r.H, ColBorder, ca);
            switch (r.Kind)
            {
                case RowKind.Section:
                    UiText.Draw(b, small, r.Text, kx + Pad + (r.InAccordion ? AccIndent : 0f), top + 1f * em + small.Ascent, Tx3, colRight, ca);
                    continue;
                case RowKind.Heading:
                {
                    UiText.Draw(b, body, r.Text, kx + Pad, top + 1f * em + body.Ascent, Tx, colRight, ca);
                    Fill(b, kx + Pad, top + r.H - 0.2f * em - 1f, colRight, top + r.H - 0.2f * em, ColBorder, ca);
                    continue;
                }
                case RowKind.Accordion:
                {
                    float ay0 = top + 0.25f * em, ay1 = top + r.H - 0.2f * em;
                    bool ahot = ReferenceEquals(r, _hoverRow);
                    if (!Art(rowArt, ahot ? NativeChrome.ButtonHot : NativeChrome.Frame, kx + Pad, ay0, colRight, ay1, ca))
                    {
                        Fill(b, kx + Pad, ay0, colRight, ay1, ahot ? NavOn : MasterBg, ca);
                        Outline(b, kx + Pad, ay0, colRight, ay1, ahot || r.AccordionOpen ? Accent2 : ColBorder, ca);
                    }
                    if (r.AccordionOpen)
                        Fill(b, kx + Pad, ay0, kx + Pad + 3f, ay1, Accent2, ca);
                    float acy = (ay0 + ay1) * 0.5f;
                    float countClip = colRight - 0.7f * em;
                    if (r.Value.Length > 0)
                    {
                        float vw = UiText.Measure(small, r.Value);
                        UiText.Draw(b, small, r.Value, colRight - 0.7f * em - vw, acy - small.LineHeight * 0.5f + small.Ascent, Tx3, colRight - 0.3f * em, ca);
                        countClip = colRight - 1.2f * em - vw;
                    }
                    float penAcc = UiText.Draw(b, body, r.Text, kx + Pad + 0.7f * em, acy - body.LineHeight * 0.5f + body.Ascent,
                                               ahot || r.AccordionOpen ? Hi : Tx, countClip, ca);
                    if (r.OffDefault && !r.AccordionOpen && penAcc + 0.6f * em + 2f * DotR < countClip)
                        Dot(b, penAcc + 0.55f * em + DotR, acy, ca);
                    continue;
                }
                case RowKind.Note:
                    for (int l = 0; l < r.Help.Length; l++)
                        UiText.Draw(b, small, r.Help[l], kx + Pad, top + 0.3f * em + l * small.LineHeight + small.Ascent, Tx2, colRight, ca);
                    continue;
                case RowKind.Status:
                {
                    Fill(b, kx + Pad, top + 0.4f * em, colRight, top + r.H - 0.4f * em, 0xFFFFFF, 0.03f * ca);
                    Fill(b, kx + Pad, top + 0.4f * em, kx + Pad + 3f, top + r.H - 0.4f * em, Accent2, ca);
                    for (int l = 0; l < r.Help.Length; l++)
                        UiText.Draw(b, small, r.Help[l], kx + Pad + 0.6f * em, top + 0.4f * em + l * small.LineHeight + small.Ascent, Tx, colRight, ca);
                    continue;
                }
                case RowKind.Strip:
                {
                    float sy0 = top + 0.6f * em;
                    bool clickable = r.K != null && ReferenceEquals(r, _hoverRow);
                    Fill(b, kx + Pad, sy0, colRight, top + r.H, StripBg, ca);
                    Outline(b, kx + Pad, sy0, colRight, top + r.H, clickable ? Warn : StripBorder, ca);
                    for (int l = 0; l < r.Help.Length; l++)
                        UiText.Draw(b, small, r.Help[l], kx + Pad + 0.8f * em, sy0 + 0.5f * em + l * small.LineHeight + small.Ascent, Warn, colRight - 0.8f * em, ca);
                    continue;
                }
                case RowKind.Advanced:
                {
                    Fill(b, kx + Pad, top + 0.8f * em, colRight, top + 0.8f * em + 1f, ColBorder, ca);
                    UiText.Draw(b, small, r.Text, kx + Pad, top + 1.4f * em + small.Ascent, ReferenceEquals(r, _hoverRow) ? Hi : Tx2, colRight, ca);
                    continue;
                }
                case RowKind.Channel:
                {
                    r.Refresh();
                    float a = (Greyed(r) ? OffAlpha : 1f) * ca;
                    ControlAnchor(r, top, out _, out float ccy);
                    UiText.Draw(b, body, r.Text, RowLeft(r), ccy - body.LineHeight * 0.5f + body.Ascent, Tx2, colRight, a);
                    Slider(b, rowArt, body, small, r, top, ccy, "", a);
                    continue;
                }
                case RowKind.Item:
                    Item(b, rowArt, body, r, top, colRight);
                    continue;
            }
            Knob? k = r.K;
            r.Refresh();
            bool greyed = Greyed(r);
            float alpha = (greyed ? OffAlpha : 1f) * ca;
            bool dotHot = r.OffDefault && !greyed && ReferenceEquals(r, _hoverDot);
            bool rowHot = !greyed && ReferenceEquals(r, _hoverRow);
            float left = RowLeft(r);
            ControlAnchor(r, top, out float right, out float cy);
            float rowTop = top + (r.Master ? MasterTop : 0f);
            if (r.Master && !Art(rowArt, NativeChrome.Frame, kx + Pad, top + MasterTop, colRight, top + r.H - MasterBottom, alpha))
            {
                Fill(b, kx + Pad, top + MasterTop, colRight, top + r.H - MasterBottom, MasterBg, ca);
                Outline(b, kx + Pad, top + MasterTop, colRight, top + r.H - MasterBottom, rowHot ? Accent2 : ColBorder, ca);
            }
            else if (r.Ctl != KnobKind.List)
            {
                if (rowHot && r.Ctl != KnobKind.Link) Fill(b, kx + Pad - 0.3f * em, top, colRight + 0.3f * em, top + r.H - 1f, 0xFFFFFF, 0.025f * ca);
                Fill(b, kx + Pad, top + r.H - 1f, colRight, top + r.H, 0xFFFFFF, 0.03f * ca);
            }
            if (r.OffDefault) RowDot(b, small, r, top, cy, alpha, dotHot);
            float ctlX0 = right - r.CtlW;
            float labelClip = r.Ctl == KnobKind.Button ? right : ctlX0 - Gap;
            ChromeCol labelRgb = r.OffDefault ? Hi : Tx;
            float pen = left;
            for (int l = 0; l < r.Label.Length; l++)
            {
                float lb = rowTop + RowPadY + l * body.LineHeight + body.Ascent;
                float end = UiText.Draw(b, body, r.Label[l], left, lb, labelRgb, labelClip, alpha);
                if (r.Master) UiText.Draw(b, body, r.Label[l], left + 1f, lb, labelRgb, labelClip, alpha);
                if (l == 0) pen = end;
            }
            float base0 = rowTop + RowPadY + body.Ascent;
            if (r.HasMark)
            {
                pen += 0.4f * em;
                Tooltip.DrawMarker(b, small, pen, base0, ReferenceEquals(Tip.Key, r) ? Hi : Tx2);
                pen += Tooltip.MarkerW(small);
            }
            DrawAlloyBadge(b, small, r, cy, alpha, ref pen);
            if (r.SearchAdv)
            {
                float ax0 = pen + 0.45f * em, ax1 = ax0 + AdvTagW, ay0 = cy - small.LineHeight * 0.5f, ay1 = cy + small.LineHeight * 0.5f;
                Outline(b, ax0, ay0, ax1, ay1, BadgeFrame, alpha);
                UiText.Draw(b, small, AdvTagText, ax0 + 0.35f * em, cy - small.LineHeight * 0.5f + small.Ascent, Tx3, ax1, alpha);
                pen = ax1;
            }
            if (r.Restart)
            {
                float bx0 = pen + 0.5f * em, bx1 = bx0 + BadgeW, by0 = cy - small.LineHeight * 0.5f, by1 = cy + small.LineHeight * 0.5f;
                ChromeCol bc = r.Moved ? Warn : Off;
                Outline(b, bx0, by0, bx1, by1, r.Moved ? Warn : BadgeFrame, alpha);
                UiText.Draw(b, small, BadgeText, bx0 + 0.45f * em, cy - small.LineHeight * 0.5f + small.Ascent, bc, bx1, alpha);
            }
            float helpBase = rowTop + RowPadY + (r.Label.Length > 0 ? r.Label.Length : 1) * body.LineHeight + 0.1f * em + small.Ascent;
            ChromeCol helpRgb = r.Warned ? Warn : r.Ctl == KnobKind.Link ? Accent2 : Tx2;
            for (int l = 0; l < r.Help.Length; l++)
                UiText.Draw(b, small, r.Help[l], left, helpBase + l * small.LineHeight, helpRgb, colRight, alpha);

            switch (r.Ctl)
            {
                case KnobKind.Toggle:
                {
                    float tx0 = right - ToggleW, ty0 = cy - ToggleH * 0.5f, ty1 = cy + ToggleH * 0.5f;
                    bool thot = ReferenceEquals(r, _hoverRow) && !dotHot;
                    float tt = StepToggle(r);
                    if (!Art(rowArt, r.On ? thot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn
                                        : thot ? NativeChrome.ButtonHot : NativeChrome.Button, tx0, ty0, right, ty1, alpha))
                    {
                        FillLerp(b, tx0, ty0, right, ty1, ToggleOff, Accent, tt, alpha);
                        OutlineLerp(b, tx0, ty0, right, ty1, Frame, Accent2, tt, alpha);
                    }
                    float kd = ToggleH - 0.35f * em;
                    float offX = tx0 + 0.17f * em, onX = right - 0.17f * em - kd;
                    float kx0 = offX + tt * (onX - offX);
                    FillLerp(b, kx0, cy - kd * 0.5f, kx0 + kd, cy + kd * 0.5f, Grip, Hi, tt, alpha);
                    if (r.SideW > 0f)
                    {
                        SideRect(r, top, out float sx0, out float sx1, out float sy0, out float sy1);
                        Fill(b, sx0, sy0, sx1, sy1, MasterBg, alpha);
                        Outline(b, sx0, sy0, sx1, sy1, r.SideOn ? Accent2 : Frame2, alpha);
                        UiText.Draw(b, small, r.Side, sx0 + 0.55f * em, cy - small.LineHeight * 0.5f + small.Ascent, r.SideOn ? Hi : Tx2, sx1, alpha);
                    }
                    break;
                }
                case KnobKind.Slider:
                    Slider(b, rowArt, body, small, r, top, cy, UnitOf(k), alpha);
                    break;
                case KnobKind.Dropdown:
                {
                    BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                    bool open = Drop.Open && ReferenceEquals(Drop.Tag, r);
                    string[] choices = ChoicesOf(r);
                    string cur = (uint)r.Selected < (uint)choices.Length ? choices[r.Selected] : r.Value;
                    bool dart = Art(rowArt, NativeChrome.Edit, bx0, by0, bx1, by1, alpha);
                    Dropdown.DrawBox(b, body, bx0, by0, bx1, by1, cy - body.LineHeight * 0.5f + body.Ascent, cur,
                                     dart ? C(Input, 0f) : C(Input), Tx, alpha);
                    if (!dart) Outline(b, bx0, by0, bx1, by1, open ? Accent2 : Frame2, alpha);
                    break;
                }
                case KnobKind.Key:
                    DrawKeyBox(b, rowArt, body, r, top, cy, em, alpha);
                    break;
                case KnobKind.Text:
                case KnobKind.Swatch:
                {
                    if (r.Ctl == KnobKind.Swatch)
                    {
                        if (k == null)
                        {
                            // A consumer swatch: the colour box is the whole control; its press is the consumer's.
                            BoxRect(r, top, out float cx0, out float cx1, out float cy0, out float cy1);
                            Fill(b, cx0, cy0, cx1, cy1, r.Rgba >> 8, (r.Rgba & 0xFF) / 255f * ca);
                            Outline(b, cx0, cy0, cx1, cy1, Frame, ca);
                            break;
                        }
                        SwatchRect(r, top, out float swx0, out float swx1, out float swy0, out float swy1);
                        Fill(b, swx0, swy0, swx1, swy1, r.Rgba >> 8, (r.Rgba & 0xFF) / 255f * alpha);
                        Outline(b, swx0, swy0, swx1, swy1, ReferenceEquals(_expanded, k) ? Accent2 : Frame, alpha);
                    }
                    BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                    bool editing = EditingRow(r);
                    if (!Art(rowArt, NativeChrome.Edit, bx0, by0, bx1, by1, alpha))
                    {
                        Fill(b, bx0, by0, bx1, by1, Input, alpha);
                        Outline(b, bx0, by0, bx1, by1, editing ? Accent2 : Frame2, alpha);
                    }
                    float tx0 = bx0 + 0.4f * em, tclip = bx1 - 0.3f * em, tbase = cy - body.LineHeight * 0.5f + body.Ascent;
                    if (editing) DrawEditText(b, body, tx0, tclip, by0, by1, tbase, alpha);
                    else UiText.DrawTyped(b, body, r.Value, 0, tx0, tbase, Tx, tclip, alpha);
                    break;
                }
                case KnobKind.Button:
                {
                    BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
                    bool armed = ConfirmArmed(r), bhot = ReferenceEquals(r, _hoverRow);
                    bool bpress = ReferenceEquals(r, _pressBtn) && bhot;
                    float po = UiChrome.PressOffset(bpress);
                    if (!Art(rowArt, bpress ? NativeChrome.ButtonOn : bhot ? NativeChrome.ButtonHot : NativeChrome.Button, bx0, by0, bx1, by1, alpha))
                    {
                        Fill(b, bx0, by0, bx1, by1, bpress ? Input : NavOn, alpha);
                        Outline(b, bx0, by0, bx1, by1, armed ? Warn : (bhot || bpress) ? Accent2 : Frame2, alpha);
                        Bevel(b, bx0, by0, bx1, by1, raised: !bpress, alpha);
                    }
                    else if (bpress) Bevel(b, bx0, by0, bx1, by1, raised: false, alpha * 0.85f);
                    string bcap = armed ? ConfirmText : r.Text;
                    float bw = UiText.Measure(body, bcap);
                    float btx = MathF.Max(bx0 + 0.5f * em, (bx0 + bx1 - bw) * 0.5f) + po;
                    UiText.DrawShadowed(b, body, bcap, btx, cy - body.LineHeight * 0.5f + body.Ascent + po, armed ? Warn : Tx, bx1 - 0.4f * em, alpha);
                    break;
                }
                case KnobKind.Link:
                {
                    if (CopiedShown(r))
                        UiText.Draw(b, small, CopiedText, right - UiText.Measure(small, CopiedText), cy - small.LineHeight * 0.5f + small.Ascent, Ok, right, ca);
                    else if (ReferenceEquals(r, _hoverRow))
                        Fill(b, kx + Pad, top, colRight, top + r.H, 0xFFFFFF, 0.03f * ca);
                    break;
                }
            }
        }
        if (seeAfter) SeeMark(b, skin, rowArt);
        b.ClearClip();
        List.Draw(b, C(Accent), skin);
        DrawFooter(b, skin, small);
        SeeFade(b, skin, rowArt);
    }

}
