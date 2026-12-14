using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nameplate;

/// <summary>
/// Server-sent <c>nameplatestyle</c> policy storage and per-frame resolution against the live <see cref="Theme"/>
/// palette and <see cref="NameplateKnobs"/>. All parsing and resolution runs in Rust (<c>cx_core::services::nameplate_style</c>);
/// <see cref="Resolve"/> allocates nothing on the render thread.
/// </summary>
internal static class NameplateStyleRegistry
{
    public const string StyleKey = "nameplatestyle";

    public const byte LookAuto = 0;
    public const byte LookNative = 1;
    public const byte LookFlat = 2;
    public const byte LookMinimal = 3;

    public const byte PadCompact = 0;
    public const byte PadNormal = 1;
    public const byte PadSpacious = 2;

    public const byte BgDirVertical = 0;
    public const byte BgDirHorizontal = 1;
    public const byte BgDirDiagonal = 2;

    private sealed class StyleState
    {
        public RustNameplateStyleSpec Spec = RustHost.NameplateStyleDefault();
        public string Raw = "";
        public ExtenderLog? Log;
    }

    private static StyleState _s = new();

    /// <summary>Hooks <c>nameplatestyle</c> into <see cref="ServerPolicy"/> and keeps the log for refusals.</summary>
    public static void Init(ExtenderLog log)
    {
        _s.Log = log;
        ServerPolicy.Handle(StyleKey, SetStyle, ReleaseStyle,
            () => $"nameplate style: {(_s.Raw.Length == 0 ? "default" : "set")}");
    }

    /// <summary>The <c>nameplatestyle</c> policy line. Empty restores defaults. Refused JSON records a
    /// <see cref="RefusalKind.Style"/> refusal and reverts to defaults.</summary>
    public static bool SetStyle(string rest, string value)
    {
        if (rest.Length != 0)
        {
            PolicyRefusals.Add(RefusalKind.Style, StyleKey + rest, value, "the style line takes no key after it");
            return false;
        }
        if (value.Length == 0)
        {
            _s.Spec = RustHost.NameplateStyleDefault();
            _s.Raw = "";
            return true;
        }
        if (!RustHost.NameplateStyleParse(value, out RustNameplateStyleSpec parsed, out string why))
        {
            PolicyRefusals.Add(RefusalKind.Style, StyleKey, value, why);
            _s.Log?.Info($"Nameplate: refused nameplatestyle: {why}; the defaults apply");
            _s.Spec = RustHost.NameplateStyleDefault();
            _s.Raw = "";
            return false;
        }
        _s.Spec = parsed;
        _s.Raw = value;
        return true;
    }

    private static void ReleaseStyle(string prefix)
    {
        if (StyleKey.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) SetStyle("", "");
    }

    private static byte KnobLookByte(string v) => v switch
    {
        NameplateKnobs.LookNative => LookNative,
        NameplateKnobs.LookFlat => LookFlat,
        NameplateKnobs.LookMinimal => LookMinimal,
        _ => LookAuto,
    };

    private static byte KnobPadByte(string v) => v switch
    {
        NameplateKnobs.PadCompact => PadCompact,
        NameplateKnobs.PadSpacious => PadSpacious,
        _ => PadNormal,
    };

    private static RustNameplateKnobStyle SnapshotKnobs() => new()
    {
        KnobLook = KnobLookByte(NameplateKnobs.Look.V),
        PaddingPreset = KnobPadByte(NameplateKnobs.Padding.V),
        Shadow = NameplateKnobs.Shadow.V ? (byte)1 : (byte)0,
        PortraitFrame = NameplateKnobs.PortraitFrame.V ? (byte)1 : (byte)0,
        BgOpacity = NameplateKnobs.BgOpacity.V,
    };

    /// <summary>True when the current style + knobs + theme wants the native nine-slice skin armed. Zero-alloc.</summary>
    public static bool WantsNative()
    {
        RustNameplateKnobStyle knobs = SnapshotKnobs();
        RustResolvedNameplateStyle probe = RustHost.NameplateStyleResolve(
            in _s.Spec, in knobs, Theme.CurrentRgba, Theme.IsNative, skinArmed: true);
        return probe.EffectiveLook == LookNative;
    }

    /// <summary>Resolve the active style for this frame against the live <see cref="Theme"/> palette. Zero-alloc.</summary>
    public static RustResolvedNameplateStyle Resolve(bool skinArmed)
    {
        RustNameplateKnobStyle knobs = SnapshotKnobs();
        return RustHost.NameplateStyleResolve(
            in _s.Spec, in knobs, Theme.CurrentRgba, Theme.IsNative, skinArmed);
    }

    /// <summary>Off-device self-check: verifies <c>nameplatestyle</c> policy parse/refuse/release, live <c>@role</c>
    /// reactivity across palette switches, look precedence, motion scaling, and zero-alloc per-frame resolution.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "NameplateStyleRegistry.SelfCheck");
        string savedLook = UiKnobs.Look.V, savedPal = UiKnobs.Palette.V;
        string savedNpLook = NameplateKnobs.Look.V, savedNpPad = NameplateKnobs.Padding.V;
        bool savedShadow = NameplateKnobs.Shadow.V, savedFrame = NameplateKnobs.PortraitFrame.V;
        float savedOp = NameplateKnobs.BgOpacity.V;
        try
        {
            ServerPolicy.Clear();

            // 1. Default auto look follows Theme.IsNative and live palette roles.
            NameplateKnobs.Look.SetTransient(NameplateKnobs.LookAuto);
            NameplateKnobs.Padding.SetTransient(NameplateKnobs.PadNormal);
            NameplateKnobs.Shadow.SetTransient(true);
            NameplateKnobs.PortraitFrame.SetTransient(true);
            NameplateKnobs.BgOpacity.SetTransient(0.80f);

            UiKnobs.Look.SetTransient(Theme.LookFlat);
            UiKnobs.Palette.SetTransient("slate");
            Theme.Apply();
            RustResolvedNameplateStyle slate = Resolve(skinArmed: true);
            check.Expect(slate.EffectiveLook == LookFlat && slate.Bevel == 1 && slate.Shadow == 1
                      && slate.TextRgb == Theme.Rgb(Role.Tx) && slate.BorderRgba == Theme.Rgba(Role.Border),
                         "flat slate default uses Theme roles, bevel, and drop shadow");

            UiKnobs.Look.SetTransient(Theme.LookNative);
            Theme.Apply();
            check.Expect(WantsNative(), "auto look wants native when ui.look=native");
            RustResolvedNameplateStyle nat = Resolve(skinArmed: true);
            RustResolvedNameplateStyle natFallback = Resolve(skinArmed: false);
            check.Expect(nat.EffectiveLook == LookNative && nat.Bevel == 0 && natFallback.EffectiveLook == LookFlat,
                         "native look resolves to Native when skin armed and falls back to Flat when unarmed");

            // 2. Minimal knob strips border, bevel, shadow.
            NameplateKnobs.Look.SetTransient(NameplateKnobs.LookMinimal);
            RustResolvedNameplateStyle min = Resolve(skinArmed: true);
            check.Expect(min.EffectiveLook == LookMinimal && min.BorderW == 0f && min.Bevel == 0 && min.Shadow == 0,
                         "minimal look omits border, bevel, and drop shadow");
            NameplateKnobs.Look.SetTransient(NameplateKnobs.LookAuto);

            // 3. Server nameplatestyle with @role tokens reacts live to Theme.Apply().
            check.Expect(ServerPolicy.Apply("nameplatestyle={\"look\":\"flat\",\"border\":\"@accent\",\"text\":\"@hi\",\"pad\":7,\"corners\":\"@accent2/aa\"}") == 1,
                         "valid nameplatestyle applies through ServerPolicy");
            UiKnobs.Look.SetTransient(Theme.LookFlat);
            UiKnobs.Palette.SetTransient("slate");
            Theme.Apply();
            RustResolvedNameplateStyle styledSlate = Resolve(skinArmed: true);
            UiKnobs.Palette.SetTransient("ember");
            Theme.Apply();
            RustResolvedNameplateStyle styledEmber = Resolve(skinArmed: true);
            check.Expect(styledSlate.EffectiveLook == LookFlat && styledSlate.Pad == 7f
                      && styledSlate.BorderRgba != styledEmber.BorderRgba
                      && styledEmber.BorderRgba == Theme.Rgba(Role.Accent)
                      && styledEmber.TextRgb == Theme.Rgb(Role.Hi)
                      && (styledEmber.CornersRgba & 0xFFu) == 0xAAu,
                         "@role tokens in nameplatestyle update immediately on palette change");

            // 4. Bad nameplatestyle refuses under RefusalKind.Style and resets to defaults.
            ServerPolicy.Apply("nameplatestyle={\"look\":\"crystal\"}");
            PolicyRefusal[] refusals = PolicyRefusals.All();
            check.Expect(refusals.Length == 1 && refusals[0].Kind == RefusalKind.Style && refusals[0].Key == StyleKey,
                         "invalid nameplatestyle records RefusalKind.Style refusal");
            RustResolvedNameplateStyle afterRefuse = Resolve(skinArmed: true);
            check.Expect(afterRefuse.Pad == 4f, "refused nameplatestyle reverts to knob defaults");

            // 5. Release clears refusal and restores defaults.
            ServerPolicy.Apply("nameplatestyle=");
            check.Expect(PolicyRefusals.All().Length == 0, "releasing nameplatestyle clears its refusal");

            // 6. Motion duration scaling.
            check.Expect(RustHost.NameplateEffectiveAnim(180, 2) == 180
                      && RustHost.NameplateEffectiveAnim(180, 1) == 90
                      && RustHost.NameplateEffectiveAnim(180, 0) == 0,
                         "ui.motion scales nameplate.anim cleanly across Full / Crisp / Off");

            // 7. Zero-alloc hot path.
            AllocMark mark = AllocMark.Start();
            for (int i = 0; i < 100; i++)
            {
                _ = WantsNative();
                _ = Resolve(skinArmed: true);
            }
            check.Expect(mark.Delta() == 0, "WantsNative and Resolve allocate nothing on the frame");
        }
        finally
        {
            ServerPolicy.Clear();
            NameplateKnobs.Look.SetTransient(savedNpLook);
            NameplateKnobs.Padding.SetTransient(savedNpPad);
            NameplateKnobs.Shadow.SetTransient(savedShadow);
            NameplateKnobs.PortraitFrame.SetTransient(savedFrame);
            NameplateKnobs.BgOpacity.SetTransient(savedOp);
            UiKnobs.Look.SetTransient(savedLook);
            UiKnobs.Palette.SetTransient(savedPal);
            Theme.Apply();
        }
        log.Info(check.Ok ? "NameplateStyleRegistry.SelfCheck: passed" : "NameplateStyleRegistry.SelfCheck: FAILED");
    }
}
