using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Chat;
using CX.Ui;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>Approved examples for toggling every individual Air engine sub-setting: ground volumes (floor dust,
/// forest haze, ground &amp; night mist), wind effects (wind wisps, wind streaks, wind waves), airborne particles
/// (motes, pollen, leaves, sand, frost, embers, spores, sea spray), and the settings panel accordion &amp; policy
/// contract. Oracle, by hand: each layer's density/pack output and the settings panel row list.</summary>
internal static class AirSubSettingsApprovedExamples
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirSubSettingsApprovedExamples.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        foreach (var test in new Action<Checker>[]
                 {
                     FloorDustToggle, HazeToggle, MistToggle,
                     WindWispsAndStreaksToggles, WindWavesToggle,
                     MotesPollenLeavesToggles, BiomeAmbientToggles,
                     PanelAccordionAndPolicy,
                 })
        {
            test(check);
            Unhold();
            Air.Enabled.V = true;
            for (int i = 0; i < Air.EffectToggles.Length; i++) Air.EffectToggles[i].V = true;
        }
        log.Info(check.Ok ? "AirSubSettingsApprovedExamples.SelfCheck: passed" : "AirSubSettingsApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    private static int CountKind(Span<AirPartRec> buf, int count, int kind)
    {
        int n = 0;
        for (int i = 0; i < count; i++)
            if ((int)MathF.Round(buf[i].VelKind.W) == kind) n++;
        return n;
    }

    private static GroundMist.Cell PackFeetCell(ref int gen, out int bytes)
    {
        bytes = GroundMist.Pack(ref gen, Sent);
        Vector4 head = MemoryMarshal.Read<Vector4>(Sent);
        if (bytes < GroundMist.PackedBytes) return default;
        int ox = (int)head.X, oy = (int)head.Y;
        return MemoryMarshal.Cast<byte, GroundMist.Cell>(Sent.AsSpan(GroundMist.Head))[(0 - oy) * GroundMist.Side + (0 - ox)];
    }

    private static void FloorDustToggle(Checker check)
    {
        EnterWith(Crypt, Room(), 0f, false, trunks: false, lamp: true);
        Go(1f, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Cell onCell = PackFeetCell(ref gen, out _);
        bool onLies = AirScene.Lies;

        Air.FloorDust.Set(false);
        Go(Frame, Vector2.Zero);
        bool offLies = AirScene.Lies;
        float offDensity = Near(AirLayer.Dust, 0f, 0f, 4f);
        float offShown = AirScene.Shown(0.5f, 0.5f).Depth;
        int offMotes = AirScene.Particles(AirLayer.Motes).Length;

        Air.FloorDust.Set(true);
        Go(Frame, Vector2.Zero);
        GroundMist.Cell backCell = PackFeetCell(ref gen, out int backBytes);
        check.Expect(onLies && onCell.Dust > 0f && !offLies && offDensity == 0f && offShown == 0f && offMotes > 0
                  && AirScene.Lies && backBytes == GroundMist.PackedBytes && backCell.Dust > 0f,
            $"air.floordust hides crypt floor dust (offLies={offLies}, dens={offDensity:F3}, shown={offShown:F3}) while keeping {offMotes} motes, and repacks on re-enable ({backCell.Dust:F4})");
    }

    private static void HazeToggle(Checker check)
    {
        var wetForest = new AirLook(AirPlace.Forest, false, true, false);
        EnterWith(wetForest, Stream(), 0f, night: true, trunks: true, lamp: false);
        Go(2f, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Cell onCell = PackFeetCell(ref gen, out _);
        float hazeOn = Near(AirLayer.Haze, -4f, 0f, 2f);

        Air.Haze.Set(false);
        Go(Frame, Vector2.Zero);
        GroundMist.Cell offCell = PackFeetCell(ref gen, out int offBytes);
        float hazeOff = Near(AirLayer.Haze, -4f, 0f, 2f);
        float mistStill = Near(AirLayer.NightMist, 0f, 0f, 0.5f);
        bool leavesStill = AirScene.Falling;

        Air.Haze.Set(true);
        Go(Frame, Vector2.Zero);
        float hazeBack = Near(AirLayer.Haze, -4f, 0f, 2f);
        check.Expect(hazeOn > 0f && onCell.Mist > 0f && hazeOff == 0f && mistStill > 0f && leavesStill
                  && offBytes == GroundMist.PackedBytes && offCell.Dust == 0f && offCell.Mist > 0f && hazeBack > 0f,
            $"air.haze disables forest haze (off={hazeOff:F4}, packedDust={offCell.Dust:F4}) while keeping night mist ({mistStill:F3}) and leaves ({leavesStill}), and restores ({hazeBack:F4})");
    }

    private static void MistToggle(Checker check)
    {
        var ship = LookOf(Plain("tss13", 0, "Water"));
        Enter(ship, Quay(), 0f, night: true);
        GroundMist.Place(new Vector3(-2f, 0f, 0f), 4f, 1f);
        GroundMist.Step(Frame, Vector2.Zero);
        Go(2f, Vector2.Zero);
        float mistOn = Near(AirLayer.NightMist, 2f, 0f, 1f);
        bool showsOn = GroundMist.Shows();
        int gen = int.MinValue;
        GroundMist.Cell onCell = PackFeetCell(ref gen, out _);

        Air.Mist.Set(false);
        Go(Frame, Vector2.Zero);
        float mistOff = Near(AirLayer.NightMist, 2f, 0f, 1f);
        float mistAtOff = AirScene.MistAt(2.5f, 0.5f);
        bool showsOff = GroundMist.Shows();
        GroundMist.Cell offCell = PackFeetCell(ref gen, out int offBytes);
        float veilStill = Near(AirLayer.Dust, -2f, 0f, 1f);

        Air.FloorDust.Set(false);
        Go(Frame, Vector2.Zero);
        bool bothOffLies = AirScene.Lies;

        Air.Mist.Set(true);
        Air.FloorDust.Set(true);
        Go(Frame, Vector2.Zero);
        float mistBack = Near(AirLayer.NightMist, 2f, 0f, 1f);
        check.Expect(mistOn > 0f && showsOn && onCell.Mist > 0f && mistOff == 0f && mistAtOff == 0f && !showsOff
                  && offBytes == GroundMist.PackedBytes && offCell.Mist == 0f && veilStill > 0f && !bothOffLies && mistBack > 0f,
            $"air.mist hides night & placed mist (off={mistOff:F4}, shows={showsOff}, packedMist={offCell.Mist:F4}) while keeping sea veil ({veilStill:F3}), stops Lies when dust also off ({bothOffLies}), and restores ({mistBack:F4})");
    }

    private static void WindWispsAndStreaksToggles(Checker check)
    {
        Lay(Flat(), Vector3.Zero, true, 0f);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Go(3f, Strong);
        Span<AirRibbonSeg> segs = stackalloc AirRibbonSeg[AirScene.MaxRibbonSegs];
        Span<AirPartRec> parts = stackalloc AirPartRec[AirScene.MaxPackedParts];
        int ribsOn = AirScene.PackRibbons(segs);
        int partsOn = AirScene.PackAllParticles(parts);
        int streaksOn = CountKind(parts, partsOn, 4);

        Air.Wisps.Set(false);
        Go(0.1f, Strong);
        int ribsOff = AirScene.PackRibbons(segs);
        bool hasRibsOff = AirScene.HasRibbons;
        bool hasDriftWhileWispsOff = AirScene.HasDrift;
        bool hasPollenWhileWispsOff = AirScene.Glinting;

        Air.Wisps.Set(true);
        Air.Streaks.Set(false);
        Go(1.5f, Strong);
        int ribsBack = AirScene.PackRibbons(segs);
        int partsNoStreaks = AirScene.PackAllParticles(parts);
        int streaksOff = CountKind(parts, partsNoStreaks, 4);
        bool hasDriftOff = AirScene.HasDrift;

        Air.Streaks.Set(true);
        Go(1.5f, Strong);
        int partsBack = AirScene.PackAllParticles(parts);
        int streaksBack = CountKind(parts, partsBack, 4);

        check.Expect(ribsOn > 0 && streaksOn > 0 && !hasRibsOff && ribsOff == 0 && hasDriftWhileWispsOff && hasPollenWhileWispsOff,
            $"air.wisps=0 stops ribbons (on={ribsOn}, off={ribsOff}) while streaks ({hasDriftWhileWispsOff}) and pollen ({hasPollenWhileWispsOff}) continue");
        check.Expect(ribsBack > 0 && !hasDriftOff && streaksOff == 0 && streaksBack > 0,
            $"air.streaks=0 stops spindrift (off={streaksOff}) while ribbons return ({ribsBack}), and restores streaks ({streaksBack})");
    }

    private static void WindWavesToggle(Checker check)
    {
        Lay(Flat(), Vector3.Zero, true, 0f);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Go(3f, Strong);
        float ampOn = AirScene.GustUniform.W;

        Air.WindWaves.Set(false);
        Go(5f, Strong);
        float ampOff = AirScene.GustUniform.W;
        float surgeOff = AirScene.WaveSurgeAt(Vector2.Zero);
        Vector2 dirOff = AirScene.WindDir;
        bool wispsStill = AirScene.HasRibbons;

        Air.WindWaves.Set(true);
        Go(2f, Strong);
        float ampBack = AirScene.GustUniform.W;
        check.Expect(ampOn > 0.05f && ampOff == 0f && surgeOff == 0f && dirOff.X > 0.9f && wispsStill && ampBack > 0.05f,
            $"air.windwaves=0 decays wave amp ({ampOn:F3} -> {ampOff:F4}, surge={surgeOff:F4}) while preserving wind heading {dirOff} and wisps ({wispsStill}), and restores ({ampBack:F3})");
    }

    private static void MotesPollenLeavesToggles(Checker check)
    {
        Span<AirPartRec> parts = stackalloc AirPartRec[AirScene.MaxPackedParts];

        // Motes in crypt
        Air.Motes.Set(false);
        EnterWith(Crypt, Room(), 0f, false, trunks: false, lamp: true);
        Go(0.5f, Vector2.Zero);
        bool motesOff = AirScene.Floats || AirScene.Particles(AirLayer.Motes).Length > 0
                     || CountKind(parts, AirScene.PackAllParticles(parts), 0) > 0;
        Air.Motes.Set(true);
        Go(0.5f, Vector2.Zero);
        bool motesBack = AirScene.Floats && AirScene.Particles(AirLayer.Motes).Length > 0
                      && CountKind(parts, AirScene.PackAllParticles(parts), 0) > 0;
        check.Expect(!motesOff && motesBack, $"air.motes toggles lamp dust motes live even when seated while off (off={motesOff}, back={motesBack})");

        // Pollen in daytime meadow
        Air.Pollen.Set(false);
        Enter(Meadow, Flat(), 0f, night: false);
        Go(0.5f, Vector2.Zero);
        int nPolOff = AirScene.PackAllParticles(parts);
        bool pollenOff = AirScene.Glinting || AirScene.Particles(AirLayer.Pollen).Length > 0
                      || CountKind(parts, nPolOff, 1) > 0 || CountKind(parts, nPolOff, 2) > 0;
        Air.Pollen.Set(true);
        Go(0.5f, Vector2.Zero);
        int nPolOn = AirScene.PackAllParticles(parts);
        bool pollenBack = AirScene.Glinting && AirScene.Particles(AirLayer.Pollen).Length > 0
                       && (CountKind(parts, nPolOn, 1) + CountKind(parts, nPolOn, 2)) > 0;
        check.Expect(!pollenOff && pollenBack, $"air.pollen toggles pollen & seed fluff live (off={pollenOff}, back={pollenBack})");

        // Leaves & ground skitter in windy forest
        EnterWith(Forest, Flat(), 0f, night: false, trunks: true, lamp: false);
        Go(3f, Strong);
        bool leavesOn = AirScene.Falling && AirScene.HasSkitter && CountKind(parts, AirScene.PackAllParticles(parts), 3) > 0;
        Air.Leaves.Set(false);
        Go(0.2f, Strong);
        bool leavesOff = AirScene.Falling || AirScene.HasSkitter || AirScene.Particles(AirLayer.Leaves).Length > 0
                      || CountKind(parts, AirScene.PackAllParticles(parts), 3) > 0;
        float hazeStill = Near(AirLayer.Haze, -4f, 0f, 2f);
        Air.Leaves.Set(true);
        Go(3f, Strong);
        bool leavesBack = AirScene.Falling && AirScene.Particles(AirLayer.Leaves).Length > 0;
        check.Expect(leavesOn && !leavesOff && hazeStill > 0f && leavesBack,
            $"air.leaves toggles falling & skittering leaves live (on={leavesOn}, off={leavesOff}, back={leavesBack}) while keeping forest haze ({hazeStill:F4})");
    }

    private static void BiomeAmbientToggles(Checker check)
    {
        (AirLook Look, AirLayer Layer, Knob<bool> Toggle, string Name)[] cases =
        [
            (new AirLook(AirPlace.Desert, false, false, false), AirLayer.Sand, Air.Sand, "desert sand"),
            (new AirLook(AirPlace.Frost, false, false, false), AirLayer.Frost, Air.Frost, "frost crystals"),
            (new AirLook(AirPlace.Ash, false, false, false), AirLayer.Embers, Air.Embers, "embers & ash"),
            (new AirLook(AirPlace.Swamp, false, false, false), AirLayer.Spores, Air.Spores, "swamp spores & fireflies"),
            (new AirLook(AirPlace.Coastal, false, false, false), AirLayer.Spray, Air.Spray, "coastal sea spray"),
        ];
        Span<AirPartRec> parts = stackalloc AirPartRec[AirScene.MaxPackedParts];
        foreach (var (look, layer, toggle, name) in cases)
        {
            Enter(look, Flat(), 0f, night: true);
            Go(0.5f, Vector2.Zero);
            bool on = AirScene.HasAmbient && AirScene.Particles(layer).Length > 0;
            toggle.Set(false);
            Go(0.1f, Vector2.Zero);
            int packedOff = AirScene.PackAllParticles(parts);
            bool off = AirScene.HasAmbient || AirScene.Particles(layer).Length > 0 || packedOff > 0;
            bool groundStill = AirScene.Lies;
            toggle.Set(true);
            Go(0.5f, Vector2.Zero);
            bool back = AirScene.HasAmbient && AirScene.Particles(layer).Length > 0;
            check.Expect(on && !off && groundStill && back,
                $"{toggle.Key} toggles {name} live (on={on}, off={off}, back={back}) while preserving ground layer ({groundStill})");
        }
    }

    private static void PanelAccordionAndPolicy(Checker check)
    {
        // All 14 effect toggles are User tier, default true, persisted, server-holdable, and inside the "Air effects" accordion.
        check.Expect(Air.EffectToggles.Length == 14, $"all 14 Air effect sub-settings declared (got {Air.EffectToggles.Length})");
        bool allValid = true;
        foreach (Knob<bool> k in Air.EffectToggles)
            if (k.Tier != Tier.User || !k.Default || !k.Persisted || !ServerPolicy.Holdable(k) || k.Accordion != "Air effects")
                allValid = false;
        check.Expect(allValid, "every Air effect toggle is User tier, default on, persisted, server-holdable, and grouped in 'Air effects'");

        // Panel layout: collapsed accordion emits no leaked inner section headers; opening it shows all 14 toggles + 3 inner sections.
        var p = new KnobPanel();
        p.OpenAt(1280f, 720f, 24f, ChatExamplesKit.PanelFace(), ChatExamplesKit.PanelFace());
        p._subs = new[] { new KnobPanel.SubMenu(Air.G) };
        p.Sub = 0;
        p.LayoutRows();
        KnobPanel.Row? acc = p.Rows.Find(r => r.Kind == KnobPanel.RowKind.Accordion && r.AccordionKey == "Air effects");
        bool leakedSection = p.Rows.Exists(r => r.Kind == KnobPanel.RowKind.Section);
        bool hiddenClosed = !p.Rows.Exists(r => ReferenceEquals(r.K, Air.Wisps));
        check.Expect(acc != null && !acc.AccordionOpen && !leakedSection && hiddenClosed,
            $"closed 'Air effects' accordion hides its toggles with no leaked section headers (acc={acc != null}, leaked={leakedSection})");

        if (acc != null)
        {
            p.MouseDown(p.List.X + 40f, p.List.ToScreen(acc.Top) + acc.H * 0.5f);
            p.MouseUp();
        }
        int openToggles = 0, innerSections = 0;
        bool allLiveWhenOn = true;
        foreach (KnobPanel.Row r in p.Rows)
        {
            if (r.Kind == KnobPanel.RowKind.Section && r.InAccordion) innerSections++;
            if (r.Kind == KnobPanel.RowKind.Knob && r.InAccordion && r.K is Knob<bool>)
            {
                openToggles++;
                if (p.Greyed(r)) allLiveWhenOn = false;
            }
        }
        check.Expect(openToggles == 14 && innerSections == 3 && allLiveWhenOn,
            $"expanded accordion displays all {openToggles} toggles under {innerSections} inner sections, live when Air is on ({allLiveWhenOn})");

        // Master off greys every toggle inside the expanded accordion.
        Air.Enabled.V = false;
        p.LayoutRows();
        bool allGreyedWhenOff = true;
        foreach (KnobPanel.Row r in p.Rows)
            if (r.Kind == KnobPanel.RowKind.Knob && r.InAccordion && !p.Greyed(r))
                allGreyedWhenOff = false;
        Air.Enabled.V = true;
        check.Expect(allGreyedWhenOff, "turning Air master off greys every sub-setting inside the accordion");

        // Area / server hold enforces air.wisps=0 without overwriting the player's stored preference.
        Air.Wisps.Set(true);
        Hold((Air.Wisps.Key, "0"));
        p.LayoutRows();
        KnobPanel.Row? wispRow = p.Rows.Find(r => ReferenceEquals(r.K, Air.Wisps));
        bool heldOk = !Air.Wisps.V && Air.Wisps.Enforced && Air.Wisps.FormatStored() == "1" && wispRow != null && p.Greyed(wispRow);
        Unhold();
        bool releasedOk = Air.Wisps.V && !Air.Wisps.Enforced;
        check.Expect(heldOk && releasedOk, $"cx.air.wisps=0 enforces off and greys row while keeping stored=1, then restores on release (held={heldOk}, released={releasedOk})");

        // Search finds wind wisps directly from the full registry.
        p.Close();
        p.OpenAt(1280f, 720f, 24f, ChatExamplesKit.PanelFace(), ChatExamplesKit.PanelFace());
        p.SetSearchQuery("wisps");
        bool searchHit = p.SearchActive && p.Rows.Exists(r => ReferenceEquals(r.K, Air.Wisps));
        p.ClearSearch();
        check.Expect(searchHit, "settings search for 'wisps' surfaces air.wisps directly");
    }
}
