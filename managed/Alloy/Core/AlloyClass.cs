using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Which Alloy pass a part draws in. The engine sorts nothing inside a draw bucket and survives on a 0.2
/// alpha cutout, so the Alloy pass PICKS an order rather than reproducing one -- and the pick is this enum.
/// Declaration order IS draw order, and the staging arrays are sorted on it, so each pass owns a contiguous
/// batch range.
/// </summary>
internal enum AlloyClass
{
    /// <summary>Genuinely opaque, and the tilefade caps -- the engine draws bucket 7 with blending and the
    /// alpha discard both off, so a cap is an opaque draw whatever its material declares.</summary>
    Opaque = 0,
    /// <summary>The 0.2-discard majority: non-opaque only because the diffuse texture carries an alpha
    /// channel. Draws WITH the opaque set -- depth-writing, unsorted, alpha-tested -- which is what makes it
    /// order-independent by construction rather than by luck.</summary>
    Cutout = 1,
    /// <summary>Genuine alpha: the material declares <c>transparency</c>, or the part carries an alpha
    /// multiplier below 1 (which is also what a fading tile becomes for the frames it fades). Sorted
    /// back-to-front per part, depth writes OFF.</summary>
    Blended = 2,
    /// <summary>Water -- not a blend mode but a SHADING class, the one the engine routes on
    /// <c>Material::HasBumpyShinyMap</c> or the <c>.mtr</c>'s <c>sample_framebuffer 2</c> (value 1 is the late
    /// class, a different thing). Drawn between blended and additive because that is where its INPUT, a copy
    /// of the frame, is ready; depth writes stay ON so additive can sit in front of the surface.</summary>
    Water = 3,
    /// <summary>Destination blend <c>GL_ONE</c> -- the engine's own bucket-4 test. No depth write, and no
    /// sort needed: addition commutes.</summary>
    Additive = 4,
    /// <summary>Glass: the material states <c>CxTransmission</c>, which no stock one does. A shading class like water, last
    /// because what a pane shows is a copy of everything drawn before it.</summary>
    Glass = 5,
}

internal static class AlloyClasses
{
    internal const int Count = 6;

    /// <summary>Classify a part from the terms the engine's own predicates read -- the destination blend
    /// factor, <c>PartTriMesh::GetIsOpaque</c>, the <c>transparency</c> keyword and a sub-1 alpha -- plus a
    /// declared <c>NWN_ALPHA_MODE 2</c>, which beats both opacity terms because such a shader may read its
    /// coverage from a map other than texture0. Water first, the engine's own precedence.</summary>
    internal static AlloyClass Of(bool water, bool additive, bool opaque, bool declaredTransparent,
                                  bool alphaBelowOne, bool coverage, bool stageBlends = false, bool punchthrough = false)
        => water ? AlloyClass.Water
         : additive ? AlloyClass.Additive
         // ...so filing it opaque takes it out of the layer's range and INTO the diffuse-only prepass.
         : coverage ? AlloyClass.Cutout
         // the engine reads the keyword before the diffuse, and here the alpha it blends is the stage's own --
         // unless the diffuse's .txi says `blending punchthrough`: that sets the material's blend pair to (ONE, ZERO)
         // (Material::ParseField @0x5c5850, its one writer past the constructor) and no .mtr keyword moves it, so
         // Material::SetBlendingMode @0x5c5c50 draws the stage's alpha unblended with depth on. A cutout.
         : stageBlends ? (punchthrough ? AlloyClass.Cutout : AlloyClass.Blended)
         : opaque ? AlloyClass.Opaque
         : declaredTransparent || alphaBelowOne ? AlloyClass.Blended
         : AlloyClass.Cutout;

    /// <summary>Does a part of this class blend for its diffuse's soft alpha alone (ADR-0065)? Blended by no stage of its
    /// own: <see cref="Of"/>'s only other blended terms are the stage's and a declared transparency, never the recipe's.</summary>
    internal static bool SoftAlphaOnly(AlloyClass cls, bool stageBlends) => cls == AlloyClass.Blended && !stageBlends;

    /// <summary>A slot's class once its instance's env map is known: a part blended for its soft alpha alone is a cutout
    /// again, as <c>Material::GetIsOpaque</c> @0x4c6190 answers opaque for an env-mapped gob without asking the texture. An
    /// <paramref name="unlit"/> one spends the alpha on its reflection, so there is nothing to cut it by.</summary>
    internal static byte EnvClass(byte cls, bool softAlphaOnly, bool envMapped, bool unlit = false)
        => !envMapped || cls != (byte)AlloyClass.Cutout && !(cls == (byte)AlloyClass.Blended && softAlphaOnly) ? cls
           : (byte)(unlit ? AlloyClass.Opaque : AlloyClass.Cutout);

    /// <summary>Does this part draw through <see cref="CoverageLayer"/>? A declared coverage material, and
    /// only in the cutout class: water and additive keep their own passes, where the alpha is not coverage
    /// at all. The one answer the layer's batch range, the prepass exclusion and the caster all read.</summary>
    internal static bool Covers(int cls, bool coverage) => coverage && cls == (int)AlloyClass.Cutout;

    /// <summary>Does this class draw with <c>GL_BLEND</c> on, using the material's own blend pair? Every
    /// class past it, and NOT cutout: a cutout keeps its depth write, and a graded texel that both blends and
    /// stamps depth punches sky-coloured holes through foliage. Graded foliage is blended, not cutout (ADR-0065).</summary>
    internal static bool Blends(int cls) => cls != (int)AlloyClass.Opaque && cls != (int)AlloyClass.Cutout;

    /// <summary>The coverage at which a split body's texel is solid (<c>CX_SOLID_ALPHA</c> in cx_ownlit_head): the depth
    /// prepass lays the interior with this as its cut, so it keeps no texel the colour pass's solid test drops.</summary>
    internal const float SolidCut = 0.99f;

    /// <summary>The engine's <c>fAlphaDiscardValue</c> for this class (<c>GLRender::SetUniforms</c> @0x4ccbf0:
    /// 0.2 under <c>Enable(1)</c>, -1.0 otherwise). Cutout and blended get the test -- a fading tile is a
    /// bucket-8 part, drawn under <c>Enable(1)</c> -- while opaque, additive, water and glass get none: water's alpha
    /// is coverage the shader computes, so a 0.2 test on it would punch holes in shallows, and a clear pane's is near 0.</summary>
    internal static float Discard(int cls) => cls == (int)AlloyClass.Opaque || cls == (int)AlloyClass.Additive
        || cls == (int)AlloyClass.Water || cls == (int)AlloyClass.Glass ? -1f : 0.2f;

    /// <summary>A scene-database slot's class from its recipe's. A ground decal, or a wash whose model's
    /// <c>transparencyhint</c> would blend it, draws blended; so does a graded cutout wash. Anything else, a
    /// hinted tree included, keeps the recipe's class: vanilla reads the hint only as a child draw order.</summary>
    internal static byte SlotClass(int recipeCls, bool hintBlended, bool graded, bool wash, bool decal)
        => decal || (wash && (hintBlended || (recipeCls == (int)AlloyClass.Cutout && graded)))
           ? (byte)AlloyClass.Blended : (byte)recipeCls;

    /// <summary>Off-device: the classifier's precedence (additive beats opacity, opacity beats both transparency
    /// terms, binary texture alpha alone is a cutout) and the slot rule. Oracle: hand-written tables of expected classes,
    /// never a call to the rule under test.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyClasses.SelfCheck");
        // Each row names only the terms it sets; the rest are false. Six adjacent bools spelled positionally
        // swap silently, and a swapped pair here would read as the classifier agreeing with the table.
        static AlloyClass Row(bool water = false, bool additive = false, bool opaque = false,
                              bool declaredTransparent = false, bool alphaBelowOne = false, bool coverage = false,
                              bool stageBlends = false, bool punchthrough = false)
            => Of(water, additive, opaque, declaredTransparent, alphaBelowOne, coverage, stageBlends, punchthrough);

        check.Expect(Row(water: true, additive: true, opaque: true, declaredTransparent: true,
                         alphaBelowOne: true, coverage: true) == AlloyClass.Water, "water beats every other term");
        check.Expect(Row(additive: true, opaque: true, coverage: true) == AlloyClass.Additive, "additive beats opaque and coverage");
        check.Expect(Row(additive: true, declaredTransparent: true, alphaBelowOne: true) == AlloyClass.Additive,
          "additive beats the transparency terms");
        check.Expect(Row(opaque: true, declaredTransparent: true, alphaBelowOne: true) == AlloyClass.Opaque,
          "an opaque part is opaque whatever it declares");
        check.Expect(Row(declaredTransparent: true) == AlloyClass.Blended, "declared transparency blends");
        check.Expect(Row(alphaBelowOne: true) == AlloyClass.Blended, "a sub-1 part alpha blends");
        check.Expect(Row() == AlloyClass.Cutout, "binary texture alpha alone is a cutout");

        // The coverage table, expected classes written out by hand: a declared NWN_ALPHA_MODE 2 reaches the
        // layer off ANY diffuse, nothing else does, and a material that declares nothing is unchanged.
        AlloyClass modeTwoOpaque = Row(opaque: true, coverage: true);
        check.Expect(modeTwoOpaque == AlloyClass.Cutout && Covers((int)modeTwoOpaque, true),
          "mode 2 over an OPAQUE diffuse must reach the coverage layer, not the opaque pass");
        check.Expect(Row(opaque: true) == AlloyClass.Opaque && !Covers((int)AlloyClass.Opaque, false),
          "an opaque diffuse with no mode 2 is a plain opaque part");
        check.Expect(Row() == AlloyClass.Cutout && !Covers((int)AlloyClass.Cutout, false),
          "a binary-alpha diffuse with no mode 2 stays the plain 0.2 cutout -- an unknown material never becomes coverage");
        check.Expect(Row(declaredTransparent: true, coverage: true) == AlloyClass.Cutout,
          "mode 2 beats a declared transparency: the keyword is the vanilla fallback for clients without the layer");
        check.Expect(!Covers((int)AlloyClass.Water, true) && !Covers((int)AlloyClass.Additive, true)
          && !Covers((int)AlloyClass.Blended, true),
          "only the cutout class draws through the layer");

        // A stage that blends its own alpha, expected classes written out by hand: vanilla reads the keyword before the
        // diffuse, so an opaque or palette diffuse does not make the part opaque, and only the explicit terms beat it.
        check.Expect(Row(stageBlends: true) == AlloyClass.Blended, "a declared transparency on a stage that writes its alpha blends");
        check.Expect(Row(opaque: true, stageBlends: true) == AlloyClass.Blended, "and blends over an OPAQUE diffuse: the alpha is the stage's, not the texture's");
        check.Expect(Row(stageBlends: true, coverage: true) == AlloyClass.Cutout, "mode 2 beats it: the author asked for the layer by name");
        check.Expect(Row(water: true, stageBlends: true) == AlloyClass.Water && Row(additive: true, stageBlends: true) == AlloyClass.Additive,
          "and so do water and additive");
        check.Expect(Row(stageBlends: true, punchthrough: true) == AlloyClass.Cutout
                     && Row(opaque: true, stageBlends: true, punchthrough: true) == AlloyClass.Cutout,
          "a punchthrough diffuse cuts the stage's alpha instead of blending it, as the engine's (ONE, ZERO) pair does");
        check.Expect(Row(punchthrough: true) == AlloyClass.Cutout && Row(opaque: true, punchthrough: true) == AlloyClass.Opaque,
          "and changes nothing for a material whose stage does not blend");

        check.Expect(!Blends((int)AlloyClass.Opaque), "plain opaque does not blend");
        check.Expect(!Blends((int)AlloyClass.Cutout), "#357: nor does a cutout -- it writes depth, so it must be opaque");
        check.Expect(Blends((int)AlloyClass.Blended) && Blends((int)AlloyClass.Additive), "blended and additive do");
        check.Expect(Blends((int)AlloyClass.Water), "and so does water -- the engine draws bucket 6 under Enable(0)");
        check.Expect(Discard((int)AlloyClass.Cutout) == 0.2f && Discard((int)AlloyClass.Blended) == 0.2f,
          "the engine's 0.2 cutout, on the two classes it draws under Enable(1)");
        check.Expect(Discard((int)AlloyClass.Opaque) < 0f && Discard((int)AlloyClass.Additive) < 0f
          && Discard((int)AlloyClass.Water) < 0f,
          "and no discard at all on the three it does not");
        check.Expect(Blends((int)AlloyClass.Glass) && Discard((int)AlloyClass.Glass) < 0f,
          "glass is no solid, and the clear part of a pane is still glass");
        // Draw order is the enum's own order, and the staging sort is what depends on it: opaque and cutout
        // share a pass, so they must be adjacent AND first.
        check.Expect((int)AlloyClass.Opaque == 0 && (int)AlloyClass.Cutout == 1 && (int)AlloyClass.Blended == 2
          && (int)AlloyClass.Water == 3 && (int)AlloyClass.Additive == 4 && (int)AlloyClass.Glass == 5, "declaration order IS draw order");
        // #129: and water sits BETWEEN them, which is the whole of its scheduling. The framebuffer copy it
        // reads is taken at this boundary: everything below it is in the copy, everything above is not.
        check.Expect((int)AlloyClass.Water > (int)AlloyClass.Blended && (int)AlloyClass.Water < (int)AlloyClass.Additive,
          "water draws after the blended class (fade is in its copy) and before additive (glow is not)");
        check.Expect(Count == System.Enum.GetValues<AlloyClass>().Length, "Count sizes the per-class arrays");

        // Named arguments for the same reason as Row: four adjacent bools swap silently.
        static AlloyClass Slot(AlloyClass cls, bool hint = false, bool graded = false, bool wash = false, bool decal = false)
            => (AlloyClass)SlotClass((int)cls, hintBlended: hint, graded: graded, wash: wash, decal: decal);

        check.Expect(Slot(AlloyClass.Cutout, hint: true, graded: true) == AlloyClass.Cutout, "a hinted cutout recipe is not blended for its hint, graded or not");
        check.Expect(Slot(AlloyClass.Cutout, hint: true) == AlloyClass.Cutout, "and so is a hinted binary-alpha part");
        check.Expect(Slot(AlloyClass.Cutout, hint: true, graded: true, decal: true) == AlloyClass.Blended,
          "a ground decal blends: the decal layer takes its batches from the blended range");
        check.Expect(Slot(AlloyClass.Cutout, hint: true, wash: true) == AlloyClass.Blended,
          "a hinted wash blends, graded or not");
        check.Expect(Slot(AlloyClass.Cutout, graded: true, wash: true) == AlloyClass.Blended,
          "an unhinted graded wash blends its edge");
        check.Expect(Slot(AlloyClass.Cutout, wash: true) == AlloyClass.Cutout, "an unhinted binary wash stays a cutout");
        check.Expect(Slot(AlloyClass.Cutout, graded: true) == AlloyClass.Cutout, "a plain graded cutout stays a cutout");
        check.Expect(Slot(AlloyClass.Opaque) == AlloyClass.Opaque, "an opaque part stays opaque");

        // ADR-0065's env-map half, expected classes written out by hand: only a part blended for its soft alpha alone
        // is solid again under an env map the game names on the instance.
        check.Expect(SoftAlphaOnly(AlloyClass.Blended, stageBlends: false), "a blended recipe with no stage of its own blends for its alpha");
        check.Expect(!SoftAlphaOnly(AlloyClass.Blended, stageBlends: true), "a stage that writes its alpha blends for the stage, not the texture");
        check.Expect(!SoftAlphaOnly(AlloyClass.Cutout, stageBlends: false) && !SoftAlphaOnly(AlloyClass.Additive, stageBlends: false),
          "a part that does not blend does not blend for its alpha");
        const byte B = (byte)AlloyClass.Blended, C = (byte)AlloyClass.Cutout, O = (byte)AlloyClass.Opaque;
        check.Expect(EnvClass(B, softAlphaOnly: true, envMapped: true) == C, "a soft-alpha part on an env-mapped instance is a cutout");
        check.Expect(EnvClass(B, softAlphaOnly: true, envMapped: false) == B, "and blends with no env map");
        check.Expect(EnvClass(B, softAlphaOnly: false, envMapped: true) == B, "a stage-blended part keeps blending under an env map");
        check.Expect(EnvClass(O, softAlphaOnly: true, envMapped: true) == O, "an opaque part is not made a cutout by an env map");
        check.Expect(EnvClass(B, softAlphaOnly: true, envMapped: true, unlit: true) == O && EnvClass(C, softAlphaOnly: false, envMapped: true, unlit: true) == O,
                     "an unlit part on an env-mapped instance is solid");
        check.Expect(EnvClass(C, softAlphaOnly: false, envMapped: false, unlit: true) == C && EnvClass(C, softAlphaOnly: false, envMapped: true) == C,
                     "an unlit cutout with no env map, or a lit one with it, is a cutout still");

        log.Info(check.Ok ? "AlloyClasses.SelfCheck: passed" : "AlloyClasses.SelfCheck: FAILED");
    }
}
