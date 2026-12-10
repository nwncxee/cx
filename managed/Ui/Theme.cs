using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>A colour every CX window draws with, by meaning. Its lowercase name is the identifier a server may write in
/// place of a colour (<c>@accent</c>), so server content renders in whatever the player's look resolves to.</summary>
public enum Role
{
    PanelBg, Border, HeaderBg, CatBg, SubBg, ColBorder, NavOn, Accent, Accent2, Input, Selected, Tx, Tx2, Tx3, Grip, Hi,
    ToggleOff, Frame, Frame2, Track, ListBg, MasterBg, StripBg, StripBorder, Warn, Off, BadgeFrame, Ok,
}

/// <summary>One named colour set: an <c>rrggbbaa</c> per <see cref="Role"/>.</summary>
public sealed record Palette(string Id, string Label, uint[] Rgba);

/// <summary>The one look every CX window follows: <c>ui.look</c> picks the game's own GUI art or flat colour, and
/// <c>ui.palette</c> picks the flat colours. Native carries its own palette for what the art does not cover (text,
/// highlights), so one switch decides everything. A server may hold either knob.</summary>
public static class Theme
{
    public const string LookNative = "native", LookFlat = "flat";
    /// <summary>The palette the player edits in <c>ui.custom_&lt;role&gt;</c>.</summary>
    public const string Custom = "custom";
    /// <summary>A content palette's resref prefix; the rest of the resref is its id.</summary>
    public const string FilePrefix = "cxpal_";

    private static readonly uint[] SlateRgb =
    {
        0x0d0f17, 0x2a3350, 0x1a1f29, 0x0a0c14, 0x0f121c, 0x1f2740, 0x192040, 0x335785, 0x4a78b4, 0x050508,  // not-an-offset: colours
        0x38669e, 0xd8dee9, 0x8a93a6, 0x5a6274, 0xb8c0cc, 0xeaf0f8, 0x2a2f3d, 0x3a4460, 0x2f3850, 0x1e2333,  // not-an-offset: colours
        0x05060a, 0x10141f, 0x1a160e, 0x3a3020, 0xd9a35a, 0x6c7385, 0x3a3f4d, 0x7fb87a,                      // not-an-offset: colours
    };

    /// <summary>Colours beside NWN's own GUI art, from the stock <c>nui_skin.tml</c>: black interiors, the
    /// <c>#AD8E60</c> border gold, <c>#F8F8F8</c> text, <c>#C8C8C8</c> header labels, <c>nui_header</c>'s blue.</summary>
    private static readonly uint[] NativeRgb =
    {
        0x000000, 0xad8e60, 0x1f4261, 0x000000, 0x0a0a0a, 0x522f13, 0x1a2333, 0xad8e60, 0xffcf64, 0x000000,  // not-an-offset: colours
        0x1f4261, 0xf8f8f8, 0xc8c8c8, 0x8a8070, 0xb38650, 0xffffff, 0x2e2618, 0xb38650, 0x815537, 0x000000,  // not-an-offset: colours
        0x000000, 0x0a0806, 0x1a160e, 0x3a3020, 0xd9a35a, 0x7a7060, 0x633e1e, 0x7fb87a,                      // not-an-offset: colours
    };

    private static readonly uint[] SlateRgba = Opaque(SlateRgb);
    private static readonly uint[] NativeRgba = Opaque(NativeRgb);

    private static uint[] Opaque(uint[] rgb)
    {
        var o = new uint[rgb.Length];
        for (int i = 0; i < rgb.Length; i++) o[i] = (rgb[i] << 8) | 0xFFu;
        return o;
    }

    /// <summary>The flat palettes, first = default: slate as drawn today, the rest its hue turned (ash drained).</summary>
    public static readonly Palette[] Palettes =
    {
        new("slate", "Slate", SlateRgba),
        new("ember", "Ember", Shift(SlateRgba, 30f, 1f)),
        new("moss", "Moss", Shift(SlateRgba, 120f, 0.75f)),
        new("wine", "Wine", Shift(SlateRgba, 340f, 1f)),
        new("ash", "Ash", Shift(SlateRgba, 0f, 0f)),
    };

    private sealed class ThemeState
    {
        public uint[] Rgba = SlateRgba;
        public bool Native;
        public int Epoch;
        /// <summary>Palettes the resource chain supplies (override, a hak, NWSync), by id.</summary>
        public Palette[] Found = Array.Empty<Palette>();
        /// <summary>The last non-custom palette chosen: what "start from the previous palette" copies.</summary>
        public string Previous = "slate";
        /// <summary>Next theme held for one frame while the renderer snapshots the pre-change screen.</summary>
        public ThemeState? Pending;
    }
    private static ThemeState _s = new();

    /// <summary>The <c>rrggbbaa</c> colour of every role in a set, built-in, custom or found; null for an unknown id.</summary>
    public static uint[]? RgbaOf(string id)
    {
        if (id == Custom) return CustomRgba();
        foreach (Palette p in Palettes) if (p.Id == id) return p.Rgba;
        foreach (Palette p in _s.Found) if (p.Id == id) return p.Rgba;
        return null;
    }

    /// <summary>The player's custom palette as the swatch rows hold it (<c>rrggbbaa</c>).</summary>
    public static uint[] CustomRgba()
    {
        var k = UiKnobs.CustomRgb;
        var o = new uint[k.Length];
        for (int i = 0; i < o.Length; i++) o[i] = k[i].V;
        return o;
    }

    /// <summary>The last non-custom palette chosen.</summary>
    public static string Previous => (_s.Pending ?? _s).Previous;

    /// <summary>Publish a new scan: re-offer <c>ui.palette</c> (built-ins, custom, then found) and re-resolve. Main thread, cold.</summary>
    internal static void SetFound(Palette[] found)
    {
        _s = new ThemeState { Native = _s.Native, Rgba = _s.Rgba, Epoch = _s.Epoch, Found = found, Previous = _s.Previous, Pending = _s.Pending };
        int n = Palettes.Length + 1 + found.Length;
        string[] ids = new string[n], labels = new string[n];
        for (int i = 0; i < Palettes.Length; i++) { ids[i] = Palettes[i].Id; labels[i] = Palettes[i].Label; }
        ids[Palettes.Length] = Custom; labels[Palettes.Length] = "Custom";
        for (int i = 0; i < found.Length; i++) { ids[Palettes.Length + 1 + i] = found[i].Id; labels[Palettes.Length + 1 + i] = found[i].Label; }
        UiKnobs.Palette.Offer(ids, labels);
        Apply();
    }

    /// <summary>A palette id as a file or a server names it: 1-10 of a-z, 0-9 and _ (the resref is <c>cxpal_</c> + id).</summary>
    public static bool ValidId(string id)
    {
        if (id.Length is 0 or > 10) return false;
        foreach (char c in id) if (c is not ((>= 'a' and <= 'z') or (>= '0' and <= '9') or '_')) return false;
        return true;
    }

    /// <summary>True while the native look is chosen; an owner whose art fails to arm still draws flat.</summary>
    public static bool IsNative => _s.Native;
    /// <summary>Bumps on every look or palette change; a window caching colours compares it per frame.</summary>
    public static int Epoch => _s.Epoch;

    /// <summary>The current 24-bit RGB for <paramref name="r"/>.</summary>
    public static uint Rgb(Role r) => _s.Rgba[(int)r] >> 8;
    /// <summary>The current palette alpha byte (0..255) for <paramref name="r"/>.</summary>
    public static byte Alpha(Role r) => (byte)(_s.Rgba[(int)r] & 0xFF);
    /// <summary>The current palette alpha (0..1) for <paramref name="r"/>.</summary>
    public static float AlphaF(Role r) => (_s.Rgba[(int)r] & 0xFF) / 255f;
    /// <summary>The current colour for <paramref name="r"/> as <c>rrggbbaa</c>, with <paramref name="a"/>
    /// scaled by the role's palette alpha (exact when either is 0xff).</summary>
    public static uint Rgba(Role r, byte a = 0xff)
    {
        uint c = _s.Rgba[(int)r];
        byte ra = (byte)(c & 0xFF);
        byte eff = a == 0xff ? ra : ra == 0xff ? a : (byte)((a * ra + 127) / 255);
        return (c & ~0xFFu) | eff;
    }
    /// <summary>The stock NUI skin's colour for <paramref name="r"/> as <c>rrggbbaa</c>, whatever look is chosen: for what draws
    /// in place of a server's NUI window and must look like one.</summary>
    public static uint NuiRgba(Role r, byte a = 0xff) => (NativeRgb[(int)r] << 8) | a;

    private static readonly Action CommitAction = CommitPending;

    /// <summary>Re-resolve from the two knobs; their change hook. When a live renderer is active and
    /// <c>ui.transition</c> is enabled, a visual change stages for one frame so the renderer can snapshot the screen
    /// before committing the new theme.</summary>
    internal static void Apply()
    {
        ThemeState cur = _s;
        bool native = UiKnobs.Look.V == LookNative;
        uint[] flat = RgbaOf(UiKnobs.Palette.V) ?? SlateRgba;
        uint[] rgba = native ? NativeRgba : flat;
        foreach (var k in UiKnobs.CustomRgb) k.Disabled = UiKnobs.Palette.V != Custom;
        string id = UiKnobs.Palette.V;
        string prev = id != Custom && RgbaOf(id) != null ? id : (cur.Pending ?? cur).Previous;
        var next = new ThemeState { Native = native, Rgba = rgba, Epoch = cur.Epoch + 1, Found = cur.Found, Previous = prev };
        bool visualChanged = !SameVisual(cur, next);
        bool held = UiKnobs.Look.Enforced || UiKnobs.Palette.Enforced;
        foreach (var k in UiKnobs.CustomRgb) held |= k.Enforced;
        if (ThemeTransition.ShouldDefer(visualChanged, held))
        {
            cur.Pending = next;
            ThemeTransition.Arm(rgba[(int)Role.Accent2], CommitAction);
            return;
        }
        bool hadPending = cur.Pending != null;
        cur.Pending = null;
        if (visualChanged || hadPending) ThemeTransition.Cancel();
        _s = next;
    }

    /// <summary>Commit the theme staged by <see cref="Apply"/> once the renderer has snapshotted the pre-change screen.</summary>
    private static void CommitPending()
    {
        ThemeState cur = _s;
        if (cur.Pending is not { } next) return;
        cur.Pending = null;
        _s = new ThemeState { Native = next.Native, Rgba = next.Rgba, Epoch = cur.Epoch + 1, Found = cur.Found, Previous = next.Previous };
    }

    private static bool SameVisual(ThemeState a, ThemeState b)
    {
        if (a.Native != b.Native || a.Rgba.Length != b.Rgba.Length) return false;
        if (ReferenceEquals(a.Rgba, b.Rgba)) return true;
        for (int i = 0; i < a.Rgba.Length; i++) if (a.Rgba[i] != b.Rgba[i]) return false;
        return true;
    }

    /// <summary>Resolve a role identifier (<c>@accent</c>, case-insensitive) to <c>rrggbbaa</c> with the role's palette alpha.</summary>
    public static bool TryRole(ReadOnlySpan<char> s, out uint rgba)
    {
        bool ok = TryRoleName(s, out Role r);
        rgba = ok ? Rgba(r) : 0;
        return ok;
    }

    /// <summary>The role a role identifier names, for a caller that keeps the role itself and resolves it per frame.</summary>
    public static bool TryRoleName(ReadOnlySpan<char> s, out Role role)
    {
        role = default;
        return s.Length >= 2 && s[0] == '@' && char.IsAsciiLetter(s[1]) && Enum.TryParse(s[1..], true, out role) && Enum.IsDefined(role);
    }

    private static uint[] Shift(uint[] src, float hue, float satMul)
    {
        var o = new uint[src.Length];
        for (int i = 0; i < src.Length; i++)
        {
            var role = (Role)i;
            o[i] = role is Role.Warn or Role.Ok or Role.StripBg or Role.StripBorder
                ? src[i]
                : (Rehue(src[i] >> 8, hue, satMul) << 8) | (src[i] & 0xFFu);
        }
        return o;
    }

    /// <summary>Keep lightness, set hue to <paramref name="hue"/> degrees, scale saturation.</summary>
    private static uint Rehue(uint rgb, float hue, float satMul)
    {
        float r = ((rgb >> 16) & 0xFF) / 255f, g = ((rgb >> 8) & 0xFF) / 255f, b = (rgb & 0xFF) / 255f;
        float max = MathF.Max(r, MathF.Max(g, b)), min = MathF.Min(r, MathF.Min(g, b)), l = (max + min) * 0.5f, d = max - min;
        float s = d == 0f ? 0f : d / (1f - MathF.Abs(2f * l - 1f));
        s = MathF.Min(1f, s * satMul);
        float c = (1f - MathF.Abs(2f * l - 1f)) * s, h = hue / 60f, x = c * (1f - MathF.Abs(h % 2f - 1f)), m = l - c * 0.5f;
        (float, float, float) t = (int)h switch { 0 => (c, x, 0f), 1 => (x, c, 0f), 2 => (0f, c, x), 3 => (0f, x, c), 4 => (x, 0f, c), _ => (c, 0f, x) };
        static uint B(float v) => (uint)Math.Clamp(MathF.Round(v * 255f), 0f, 255f);
        return (B(t.Item1 + m) << 16) | (B(t.Item2 + m) << 8) | B(t.Item3 + m);
    }

    /// <summary>Off-device. Oracles: hand-written literals -- slate restates today's chrome, ash is grey, the warning
    /// colour survives every hue turn, and a role identifier resolves case-insensitively.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(Palettes[0].Rgba[(int)Role.Accent] == 0x335785ffu && Palettes[0].Rgba[(int)Role.Tx] == 0xd8dee9ffu, "slate is today's chrome, opaque");
        check.Expect(SlateRgb.Length == Enum.GetValues<Role>().Length && NativeRgb.Length == SlateRgb.Length, "every palette covers every role");
        uint ash = RgbaOf("ash")![(int)Role.Accent] >> 8;
        check.Expect(((ash >> 16) & 0xFF) == (ash & 0xFF) && ((ash >> 8) & 0xFF) == (ash & 0xFF), "ash is grey");
        foreach (Palette p in Palettes) check.Expect(p.Rgba[(int)Role.Warn] == 0xd9a35affu, $"{p.Id} keeps the warning colour");
        uint ember = RgbaOf("ember")![(int)Role.Accent] >> 8;
        check.Expect(((ember >> 16) & 0xFF) > (ember & 0xFF), "ember's accent is warm");
        check.Expect(TryRole("@ACCENT", out _) && TryRole("@tx2", out _), "role identifiers resolve case-insensitively");
        check.Expect(ValidId("my_pal2") && !ValidId("") && !ValidId("Caps") && !ValidId("elevenchars") && !ValidId("a-b"), "palette ids are 1-10 of a-z0-9_");
        check.Expect(RgbaOf("nope") == null && RgbaOf(Custom)!.Length == SlateRgb.Length, "an unknown id has no colours; custom covers every role");
        check.Expect(!TryRole("@nope", out _) && !TryRole("accent", out _) && !TryRole("@7", out _), "a bad identifier is refused");

        string savedLook = UiKnobs.Look.V, savedPal = UiKnobs.Palette.V;
        uint savedBg = UiKnobs.CustomRgb[(int)Role.PanelBg].V;
        try
        {
            UiKnobs.Look.V = LookFlat;
            UiKnobs.Palette.V = Custom;
            UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x11223380u;
            Apply();
            check.Expect(Rgb(Role.PanelBg) == 0x112233u && Alpha(Role.PanelBg) == 0x80 && MathF.Abs(AlphaF(Role.PanelBg) - 128f / 255f) < 1e-6f,
                         "custom role exposes 24-bit RGB and palette alpha");
            check.Expect(Rgba(Role.PanelBg) == 0x11223380u && Rgba(Role.PanelBg, 0x80) == 0x11223340u && Rgba(Role.PanelBg, 0x00) == 0x11223300u,
                         "Rgba scales caller alpha by the role's palette alpha");
            check.Expect(TryRole("@panelbg", out uint tr) && tr == 0x11223380u && CustomRgba()[(int)Role.PanelBg] == 0x11223380u,
                         "TryRole and CustomRgba keep the role's palette alpha");

            UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x11223300u;
            Apply();
            check.Expect(Rgba(Role.PanelBg, 0xbd) == 0x11223300u, "zero role alpha keeps Rgba fully transparent");

            UiKnobs.Look.V = LookNative;
            Apply();
            check.Expect(Alpha(Role.PanelBg) == 0xff && Rgba(Role.PanelBg, 0xbd) == 0x000000bdu,
                         "native look ignores custom alpha and uses native palette");

            // Deferred transition path: when a live renderer is active and ui.transition is on, Apply() holds the old
            // theme for one frame until CompleteCapture commits the staged theme.
            bool savedTrans = UiKnobs.Transition.V;
            try
            {
                UiKnobs.Look.V = LookFlat;
                UiKnobs.Palette.V = "slate";
                Apply();
                int slateEpoch = Epoch;
                uint slateAccent = Rgb(Role.Accent);
                ThemeTransition.MarkLive();
                UiKnobs.Transition.V = true;
                UiKnobs.Palette.V = "ember";
                Apply();
                check.Expect(ThemeTransition.NeedsCapture && Rgb(Role.Accent) == slateAccent && Epoch == slateEpoch,
                             "live palette switch defers commit until capture");
                ThemeTransition.CompleteCapture(1280, 720);
                check.Expect(!ThemeTransition.NeedsCapture && ThemeTransition.IsRevealing
                          && Rgb(Role.Accent) == ember && Epoch == slateEpoch + 1,
                             "capture completion commits new palette and starts reveal");
                // Switching back to the already-active palette is a no-op and arms no capture.
                Apply();
                check.Expect(!ThemeTransition.NeedsCapture, "re-applying the active palette arms no capture");
            }
            finally
            {
                UiKnobs.Transition.V = savedTrans;
                ThemeTransition.Reset();
            }
        }
        finally
        {
            UiKnobs.Look.V = savedLook;
            UiKnobs.Palette.V = savedPal;
            UiKnobs.CustomRgb[(int)Role.PanelBg].V = savedBg;
            Apply();
        }

        log.Info(check.Ok ? "Theme.SelfCheck: passed" : "Theme.SelfCheck: FAILED");
    }
}
