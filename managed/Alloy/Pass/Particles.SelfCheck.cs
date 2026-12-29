using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

internal static unsafe partial class Particles
{
    /// <summary>Off-device: the parts of this file that are decisions rather than transcription -- the
    /// interpolation domain, the UV-grid stepping and its wrap, the quaternion algebra the billboard basis
    /// stands on, and the blend classifier. All of it is pure arithmetic over synthetic input, so it runs on
    /// a machine with no client.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // ---- the byte scale. 255.99, not 255: the engine truncates, so 255 would make a full-bright
        // channel come out 254 on every particle in the game.
        check.Expect((uint)(long)(1f * ByteScale) == 255 && (uint)(long)(0.5f * ByteScale) == 127,
          "a 1.0 channel truncates to 255 under the engine's 255.99 scale");

        // ---- the quaternion axes. Getting one of these transposed points every billboard the wrong way,
        // and the failure looks like "particles face oddly" rather than like a bug.
        Vector3 x = AxisX(1f, 0f, 0f, 0f), z = AxisZ(1f, 0f, 0f, 0f);
        check.Expect(x == new Vector3(1f, 0f, 0f) && z == new Vector3(0f, 0f, 1f),
          "the identity quaternion leaves the unit axes alone");
        // 90 degrees about Z: X -> Y, Z stays put
        float h = MathF.Sqrt(0.5f);
        Vector3 rx = AxisX(h, 0f, 0f, h), rz = AxisZ(h, 0f, 0f, h);
        check.Expect(MathF.Abs(rx.Y - 1f) < 1e-5f && MathF.Abs(rx.X) < 1e-5f && MathF.Abs(rz.Z - 1f) < 1e-5f,
          "a quarter turn about Z carries X onto Y and leaves Z alone -- (w,x,y,z) order, not (x,y,z,w)");
        // the product is Hamilton and in that order: rolling by nothing must leave the basis untouched
        Vector4 id = QMul(new Vector4(1f, 0f, 0f, 0f), new Vector4(h, 0f, 0f, h));
        check.Expect(MathF.Abs(id.X - h) < 1e-6f && MathF.Abs(id.W - h) < 1e-6f,
          "a zero roll composes to the camera quaternion unchanged");

        // ---- the UV grid, including the wrap in both directions.
        var pt = stackalloc byte[0x80];
        for (int i = 0; i < 0x80; i++) pt[i] = 0;
        var q = new Particle((IntPtr)pt);
        float u0, u1, v0, v1;
        q.Frame = 5;                                    // 4x2 grid: frame 5 = column 1, row 1
        Frame(q, 0f, 0f, 0f, 0.25f, 0.5f, 4, 8, out u0, out u1, out v0, out v1);
        // the inset is deliberately included in the tolerance: the cell is right, the read is pulled inside it
        float ins = 0.25f * CellInset, insV = 0.5f * CellInset;
        check.Expect(MathF.Abs(u0 - (0.25f + ins)) < 1e-6f && MathF.Abs(u1 - (0.5f - ins)) < 1e-6f
          && MathF.Abs(v1 - (0.5f - insV)) < 1e-6f && MathF.Abs(v0 - insV) < 1e-6f,
          "frame 5 of a 4x2 grid is column 1, row 1, V counting DOWN from 1 -- pulled inside its own cell");
        check.Expect(u0 > 0.25f && u1 < 0.5f && v0 > 0f && v1 < 0.5f,
          "...strictly INSIDE, on every edge: a read that touches a cell border reaches the frame beside it");

        // Containment: an index outside the frames the emitter declared can never select a cell. This is the
        // "no foreign artwork, whatever the index says" guarantee, and it has to hold in both orientations
        // and against the atlas size as well as against the declared range.
        q.Frame = 900;                                  // far past anything a 4x2 atlas could hold
        Frame(q, 0f, 2f, 5f, 0.25f, 0.5f, 4, 8, out u0, out u1, out v0, out v1);
        check.Expect(u0 >= 0.25f && u1 <= 0.5f && v0 >= 0f && v1 <= 0.5f,
          "a wild frame index lands on the emitter's LAST declared cell, never outside the atlas");
        q.Frame = -7;
        Frame(q, 0f, 2f, 5f, 0.25f, 0.5f, 4, 8, out u0, out u1, out v0, out v1);
        check.Expect(u0 >= 0.5f && u1 <= 0.75f && v0 >= 0.5f && v1 <= 1.0f,
          "...and a negative one lands on the FIRST, which for start=2 is column 2 of the top row");
        // ...but an emitter that declares NO range keeps its per-particle index, bounded only by the atlas.
        q.Frame = 6;
        Frame(q, 0f, 0f, 0f, 0.25f, 0.5f, 4, 8, out u0, out u1, out v0, out v1);
        check.Expect(u0 >= 0.5f && u1 <= 0.75f && v0 >= 0f && v1 <= 0.5f,
          "equal frame ends mean NO animation, not one frame -- the index still picks the cell");
        q.Frame = 900;
        Frame(q, 0f, 0f, 0f, 0.25f, 0.5f, 4, 8, out u0, out u1, out v0, out v1);
        check.Expect(u0 >= 0.75f && u1 <= 1.0f && v0 >= 0f && v1 <= 0.5f,
          "...and it is still bounded by the ATLAS, which is the guarantee that matters");
        q.Frame = 3; q.Age = 1f; q.FrameTime = 0f;
        Frame(q, 0.5f, 0f, 3f, 0.25f, 0.5f, 4, 8, out _, out _, out _, out _);
        check.Expect(q.Frame == 0, "an ascending grid past its end frame wraps back to the start frame");
        check.Expect(q.FrameTime == 1f, "...and the step stamps the age, or it advances every frame");
        q.Frame = 1; q.Age = 1f; q.FrameTime = 0f;
        Frame(q, 0.5f, 3f, 0f, 0.25f, 0.5f, 4, 8, out _, out _, out _, out _);
        check.Expect(q.Frame == 3, "a descending grid past its end frame wraps the other way");
        q.Frame = 2; q.Age = 0.1f; q.FrameTime = 0f;
        Frame(q, 0.5f, 0f, 3f, 0.25f, 0.5f, 4, 8, out _, out _, out _, out _);
        check.Expect(q.Frame == 2, "a particle that has not held its frame long enough does not advance");

        // ---- the zero-motion guard. rsqrt(0) is +inf, and inf * a direction is a NaN quad: the particle
        // silently vanishes rather than standing still.
        check.Expect(Rsqrt(0f) == 0f && Rsqrt(4f) == 0.5f, "a stationary motion-blurred particle normalises to zero, not NaN");

        // ---- #148's softness curve, through the stage's own SoftnessFor. The two engine branches meet at
        // S = 1, and the collapsed form has to agree with both of them or every quad either never softens
        // or softens over its whole length. The expectations are the engine's two branches written out by
        // hand: 1/(0.2*S) below S = 1, a flat 5.0 at and above it.
        check.Expect(SoftnessFor(false, 0, 0.5f) == 1f / (0.2f * 0.5f),
          "below S = 1 the curve is the engine's 1/(0.2*S)");
        check.Expect(SoftnessFor(false, 0, 4f) == 5f && SoftnessFor(false, 0, 1f) == 5f,
          "at and above S = 1 it is the engine's flat 5.0");
        check.Expect(1f / SoftnessFor(false, 0, 0.5f) == 0.1f && 1f / SoftnessFor(false, 0, 2f) == 0.2f,
          "...which is a fade distance that grows with the quad and caps at 0.2 world units");
        check.Expect(SoftnessFor(true, 0, 1f) == 0f && SoftnessFor(false, 1, 1f) == 0f
          && SoftnessFor(false, 2, 1f) == 0f && SoftnessFor(false, 0, 1f) != 0f
          && SoftnessFor(false, 6, 1f) != 0f && SoftnessFor(false, 0, 0f) == 0f,
          "splats, render types 1 and 2 and a zero-extent emitter soften not at all; nothing else is exempt");
        check.Expect(Norm(Vector3.Zero) == Vector3.Zero, "a degenerate axis normalises to zero rather than to NaN");
        // #261: the corner table, which is the CPU winding this stage replaced. A/B ride the NEAR centre
        // and C/D the far one -- get that pairing backwards and a motion-blurred streak fades across itself
        // instead of along, which reads as "particles look wrong" and nothing narrower.
        check.Expect(ParticleVsMain.Contains("vec2( 1.0,  1.0), vec2(-1.0,  1.0), vec2( 1.0, -1.0)")
          && ParticleVsMain.Contains("vec2( 1.0, -1.0), vec2(-1.0,  1.0), vec2(-1.0, -1.0)")
          && ParticleVsMain.Contains("bool near = sg.y > 0.0"),
          "the expansion keeps the engine's winding: (A, B, C) then (C, B, D), near end on +up");

        // ---- #148: the fragment stage's ORDER, which is the half of this that no arithmetic check can
        // reach. Every one of these is a real failure with a plausible-looking frame behind it: lighting a
        // fragment before the discard shades texels that are about to be thrown away; fading softness before
        // the discard makes a punch-through cutout dissolve instead of cut; fogging before either applies
        // distance twice.
        int iDiscard = ParticleFsMain.IndexOf("if (uAlphaCut >= 0.0", StringComparison.Ordinal);
        int iLit = ParticleFsMain.IndexOf("albedo *= vLight;", StringComparison.Ordinal);
        int iSoft = ParticleFsMain.IndexOf("if (uSoftOn != 0", StringComparison.Ordinal);
        int iEmis = ParticleFsMain.IndexOf("c.rgb *= uEmissive;", StringComparison.Ordinal);
        int iFog = ParticleFsMain.IndexOf("CxFogFactor(vWorld, vViewZ)", StringComparison.Ordinal);
        check.Expect(iDiscard >= 0 && iLit > iDiscard && iSoft > iLit && iEmis > iSoft && iFog > iEmis,
          "the fragment stage runs discard -> light -> soften -> emit -> fog, in that order");
        // Given the three particle classes: additive, alpha-blended and punch-through
        // When the pass picks the layer each class draws into
        // Then the additive class alone draws into the display-space glow layer, as the stock client adds it to its
        // 8-bit target, and the other two draw into the linear scene
        check.Expect(VkInGlow(VkAdd) && !VkInGlow(VkBlend) && !VkInGlow(VkPunch),
          "glow G6: the additive class alone draws into the glow layer");
        // Given FSR, which upscales the scene before the glow layer joins it
        // When the particle groups write the reactive mask and the velocity
        // Then the additive sprites write neither, as their colour never reaches FSR, and under TAA every class writes both
        check.Expect(!VkFeedsUpscaler(VkAdd, true) && VkFeedsUpscaler(VkBlend, true) && VkFeedsUpscaler(VkPunch, true)
                     && VkFeedsUpscaler(VkAdd, false),
          "glow G7: under FSR the additive class feeds the upscaler no reactive and no velocity; every other case does");
        // ...and the decode, by layer and never by lighting: the scene is linear and the glow layer is display
        // space, so what CxPartAlbedo answers per layer (the glow golden runs it) is the only decode there is.
        check.Expect(ParticleFsMain.Contains("vec3 albedo = CxPartAlbedo(c.rgb, uAdditive);")
          && !ParticleFsMain.Contains("CxRevert"),
          "the stage decodes through CxPartAlbedo once, for every particle, and never re-encodes");
        // The three libraries the composed stage stands on. A rename upstream would otherwise surface as a
        // shader that fails to link at the first emitter, on the user's machine and not here.
        // #336: the rig runs in the vertex stage, which has no gl_FragCoord -- it must hand the cluster lookup
        // its own tile coordinate BEFORE the library that reads it composes in, and the library must take it.
        check.Expect(ParticleVsHead.Contains("#define CX_CLUSTER_XY cxClusterXY")
          && ParticleVsMain.Contains("if (uLit != 0)") && ParticleVsMain.Contains("cxClusterXY = (cc.xy")
          && ParticleVsMain.Contains("CxClusteredDiffuse(") && ParticleVsMain.Contains("CxSunShadow(")
          && ParticleVsMain.Contains("CxPartLight(") && ParticleVsMain.Contains("p.centre.w > 0.5")
          && AlloyLights.FragmentLib.Contains("#ifndef CX_CLUSTER_XY")
          && !ParticleFsMain.Contains("CxClusteredDiffuse(") && !ParticleFsMain.Contains("gl_FragCoord.xy - uTile"),
          "the light rig runs per vertex, on a cluster tile the vertex stage computes from its own NDC, passing m_isTinted via p.centre.w");
        check.Expect(AlloyLights.FragmentLib.Contains("vec3 CxClusteredDiffuse(")
          && AlloyLights.FragmentLib.Contains("vec3 CxLinear(")
          && AlloyLights.SunShadowLib.Contains("CxSunShadow(")
          && AlloyLights.SunShadowLib.Contains("(1.0 - uSunMedia)")
          && AlloyLights.LocalShadowLib.Contains("(1.0 - uLocalMedia)"),
          "the composed light libraries still declare what this stage calls");
        // #261: the stage expands from the record buffer, so what has to hold is the BINDINGS and the
        // record size -- a stage that names a different binding than the C# side binds draws nothing, and a
        // layout that drifts from RecFloats reads every particle's fields out of its neighbour.
        check.Expect(ParticleVsHead.Contains($"binding = {BindRecs}) readonly buffer CxParticleBuf")
          && ParticleVsHead.Contains($"binding = {BindIdx}) readonly buffer CxParticleIdx")
          && ParticleVsMain.Contains("gl_VertexID / 6"),
          "the vertex stage expands from the record and index buffers this pass binds");

        // ---- the classifier, and with it the ticket's punch-through requirement.
        check.Expect(ClsPunch < ClsBlend && ClsBlend < ClsAdd,
          "punch-through draws FIRST: it writes depth, so the blended classes get to test against it");

        // #131's ordering rule rests on exactly two things: groups are single-class, and their ranges
        // disjoint. Staged on the batching path: particles.batch=0 walks the capture order instead, so the
        // player's dial would otherwise decide whether these assertions run at all.
        bool batch0 = Batch.Boot;
        Batch.Boot = true;
        int[] cls0 = { ClsAdd, ClsBlend, ClsPunch, ClsBlend, ClsAdd, ClsPunch };
        PartTableState st = _st;
        for (int i = 0; i < cls0.Length; i++)
        {
            st.SCls[i] = cls0[i]; st.STexObj[i] = (IntPtr)(1 + i); st.SCull[i] = 0; st.SEmis[i] = 1f;
            st.STaken[i] = false; st.Wrote[i] = 4 + i;
        }
        int gN = Group(cls0.Length);
        bool single = true, partition = true, monotone = true, flagged = true;
        int cur = 0, placed = 0, prevCls = -1;
        for (int gi = 0; gi < gN; gi++)
        {
            int gp = 0;
            for (int j = 0; j < st.GCount[gi]; j++)
            {
                if (st.SCls[st.Draw[st.GFirst[gi] + j]] != st.GCls[gi]) single = false;
                gp += st.Wrote[st.GFirst[gi] + j];
            }
            // The index range, derived exactly as Draw derives it.
            if (st.GFirst[gi] != placed) partition = false;
            placed += st.GCount[gi];
            if (WillSort(st.GCls[gi], gp) && st.GCls[gi] != ClsBlend) flagged = false;
            if (st.GCls[gi] < prevCls) monotone = false;
            prevCls = st.GCls[gi];
            cur += gp;
        }
        check.Expect(single, "every draw group holds exactly one blend class -- a workgroup cannot mix additive with alpha-over");
        check.Expect(partition && placed == cls0.Length && cur > 0,
          "the groups partition the draw list: consecutive, disjoint, and covering every placed emitter");
        check.Expect(flagged
          && !WillSort(ClsPunch, 100) && !WillSort(ClsAdd, 100)
          && WillSort(ClsBlend, 2) && WillSort(ClsBlend, SortCap)
          && !WillSort(ClsBlend, 1) && !WillSort(ClsBlend, SortCap + 1),
          "only an alpha-blended group is ever reordered, and only up to the shared-memory cap -- "
          + "additive and punch-through keep their issue order, which is #131's whole ordering rule");
        check.Expect(monotone, "the groups come out class-major: punch, then blended, then additive");
        Batch.Boot = batch0;
        st.DrawN = 0; st.OrderN = 0;
        Array.Clear(st.Wrote, 0, cls0.Length);

        // ---- the toggle (#180). Two flags on purpose: the chat toggle must not be able to arm a client
        // where the pass never resolved, and collapsing them back into one would draw from unresolved
        // pointers.
        bool on0 = Enabled.V, off0 = _off;
        check.Expect(Enabled.Default, "the particle pass boots ON, as a plain launch did before the knob triage");
        check.Expect(Describe().Contains("grid") && Describe().Contains("guard"),
          "the bisect dials for the open bug are still reachable and reported");
        check.Expect(G.Get("nosuch") == null, "an unknown knob is refused rather than silently taken");
        _off = true; Enabled.V = true;
        check.Expect(_off && Stats(1).StartsWith("no particles (Alloy pass unavailable)"), "arming from chat cannot clear the resolution latch");
        _off = off0; Enabled.V = on0;

        // ---- the record's seventh vec4 (CX-48). The GLSL struct and the C# stride are one contract, and
        // the oracle for each is the other artifact: RecordSafe counts the declaration in the embedded
        // stage text against the stride the build writes. The negative case is a hand-written six-vec4
        // struct -- the record as it was before the previous centre joined it.
        check.Expect(ShaderContract.RecordSafe(ShaderSource.Get("cx_partrec.glsl"), "CxParticle", RecFloats),
          "the particle record's GLSL declaration adds up to the stride the build stages");
        check.Expect(RecFloats == 32, "...and that stride is eight vec4: the six the quad is expanded from, last frame's centre, and a look's lanes");
        check.Expect(!ShaderContract.RecordSafe(
            "struct CxParticle\n{\n vec4 a; vec4 b; vec4 c; vec4 d; vec4 e; vec4 f;\n};\n", "CxParticle", RecFloats),
          "a six-vec4 override is refused: it would read every record one vec4 short of the stride");
        // Last frame's centre, off hand-written positions: a slot with no previous frame behind it, a step,
        // and a step too large to be one particle's own movement (a recycled pool slot).
        check.Expect(PrevCentre(true, new Vector3(0f), new Vector3(5f, 6f, 7f)) == new Vector3(5f, 6f, 7f),
          "an emitter not built last frame takes this frame's centre: a zero step, not a jump from another frame's particles");
        check.Expect(PrevCentre(false, new Vector3(1f, 2f, 3f), new Vector3(1f, 2f, 4f)) == new Vector3(1f, 2f, 3f),
          "...a slot that was built last frame keeps the centre it held");
        check.Expect(PrevCentre(false, new Vector3(100f, 0f, 0f), new Vector3(1f, 2f, 3f)) == new Vector3(1f, 2f, 3f),
          "...and a step no particle could have taken is a recycled slot, which takes a zero step too");

        VkUploadCheck(check);
        TintCheck(check);
        TintedRecordCheck(check);
        RecordAllocatorCheck(check);

        log.Info(check.Ok ? "Particles.SelfCheck: passed" : "Particles.SelfCheck: FAILED");
        EmissiveSelfCheck(log);
        EffectsSelfCheck(log);
        EmissiveResetApprovedExamplesSelfCheck(log);
    }

    /// <summary>Two draw groups reference slots 13, 2 and 7 in that order. The expected bytes are the
    /// three corresponding history records, including their previous centres for the motion pass.</summary>
    private static void VkUploadCheck(Checker check)
    {
        Span<ParticleRec> history = stackalloc ParticleRec[16];
        Span<float> fields = MemoryMarshal.Cast<ParticleRec, float>(history);
        for (int i = 0; i < fields.Length; i++) fields[i] = i;
        Span<uint> order = [13, 2, 7];
        Span<ParticleRec> scratch = stackalloc ParticleRec[8];
        ReadOnlySpan<ParticleRec> expected = [history[13], history[2], history[7]];
        ReadOnlySpan<ParticleRec> upload = PackVkRecords(history, order, scratch);
        check.Expect(MemoryMarshal.AsBytes(upload).SequenceEqual(MemoryMarshal.AsBytes(expected)),
            "the upload contains exactly the three complete records in draw order");
        check.Expect(order.SequenceEqual((ReadOnlySpan<uint>)[0, 1, 2]),
            "the colour and motion draws index their packed records");

        order[0] = 2;
        upload = PackVkRecords(history, order[..1], scratch);
        check.Expect(MemoryMarshal.AsBytes(upload).SequenceEqual(MemoryMarshal.AsBytes(expected.Slice(1, 1)))
                     && order[0] == 0, "one survivor uploads one record with its original motion history");
        check.Expect(PackVkRecords(history, Span<uint>.Empty, scratch).IsEmpty, "an empty draw list uploads no records");
    }

    /// <summary>The emitter tint over a synthetic light rig. Oracle: RGB literals worked out by hand from the
    /// engine's own curve -- <c>1 - d / reach</c> per light, the area pair unattenuated, the sum clamped to 1.
    /// </summary>
    private static void TintCheck(Checker check)
    {
        bool amb0 = FrameInputs.HasAreaAmbient, dif0 = FrameInputs.HasAreaDiffuse;
        Vector3 ambWas = FrameInputs.AreaAmbient, difWas = FrameInputs.AreaDiffuse;
        FrameInputs.HasAreaAmbient = false; FrameInputs.HasAreaDiffuse = false;

        // One lamp 10 units away with 20 of reach: half its colour reaches the sample point.
        FrameInputs.BeginAreaLights();
        FrameInputs.RecordAreaLight((IntPtr)1, new Vector3(10f, 0f, 0f), 20f, new Vector3(0.5f, 0.25f, 0.125f));
        Vector3 t = SceneTint(Vector3.Zero);
        check.Expect(Near(t, new Vector3(0.25f, 0.125f, 0.0625f)),
          $"a lamp at half its reach tints with half its colour ({t})");

        // ...and one past its reach contributes nothing, which is what keeps a whole area's lamps off the sum.
        FrameInputs.RecordAreaLight((IntPtr)2, new Vector3(30f, 0f, 0f), 20f, new Vector3(1f, 1f, 1f));
        t = SceneTint(Vector3.Zero);
        check.Expect(Near(t, new Vector3(0.25f, 0.125f, 0.0625f)),
          $"a lamp past its own reach adds nothing ({t})");

        // The sum is clamped, not averaged: two lamps on top of the sample point cannot drive it past white.
        FrameInputs.BeginAreaLights();
        FrameInputs.RecordAreaLight((IntPtr)1, Vector3.Zero, 20f, new Vector3(0.8f, 0.8f, 0.8f));
        FrameInputs.RecordAreaLight((IntPtr)2, Vector3.Zero, 20f, new Vector3(0.8f, 0.8f, 0.8f));
        t = SceneTint(Vector3.Zero);
        check.Expect(Near(t, Vector3.One), $"two lamps at the sample point clamp to white rather than summing past it ({t})");

        // A reachless light: 0.9999 at its own position, and 0.01 of reach anywhere else.
        FrameInputs.BeginAreaLights();
        FrameInputs.RecordAreaLight((IntPtr)1, Vector3.Zero, 0f, new Vector3(1f, 0f, 0f));
        t = SceneTint(Vector3.Zero);
        check.Expect(MathF.Abs(t.X - 0.9999f) < 1e-4f, $"a reachless light at the sample point is all but full ({t.X})");
        t = SceneTint(new Vector3(0.005f, 0f, 0f));
        check.Expect(MathF.Abs(t.X - 0.5f) < 1e-3f, $"...and falls off over a hundredth of a unit ({t.X})");

        // the area ambient rides in unattenuated and authored: a linear 0.25 is 0.25^(1/2.2) = 0.5326
        FrameInputs.BeginAreaLights();
        FrameInputs.AreaAmbient = new Vector3(0.25f, 0f, 0f);
        FrameInputs.HasAreaAmbient = true;
        t = SceneTint(new Vector3(500f, 500f, 500f));
        check.Expect(MathF.Abs(t.X - 0.5326f) < 1e-3f && t.Y == 0f,
          $"the area ambient tints everywhere, at the authored value behind the rig's linear one ({t})");

        FrameInputs.BeginAreaLights();
        FrameInputs.AreaAmbient = ambWas; FrameInputs.AreaDiffuse = difWas;
        FrameInputs.HasAreaAmbient = amb0; FrameInputs.HasAreaDiffuse = dif0;

        TintGridCheck(check);
    }

    /// <summary>Spatial grid binning parity against brute-force linear tint over a 128+ light area rig,
    /// covering normal lamps, reachless lights, global huge-reach lights, out-of-bounds queries, saturated
    /// daylight early-out, and subtractive darkness lights.</summary>
    private static void TintGridCheck(Checker check)
    {
        bool amb0 = FrameInputs.HasAreaAmbient, dif0 = FrameInputs.HasAreaDiffuse;
        Vector3 ambWas = FrameInputs.AreaAmbient, difWas = FrameInputs.AreaDiffuse;
        int tintWas = _tintLights;
        try
        {
            FrameInputs.HasAreaAmbient = true;
            FrameInputs.AreaAmbient = new Vector3(0.02f, 0.02f, 0.03f);
            FrameInputs.HasAreaDiffuse = true;
            FrameInputs.AreaDiffuse = new Vector3(0.04f, 0.03f, 0.02f);

            const int N = 128;
            FrameInputs.BeginAreaLights();
            uint rng = 0x51A7BEEFu;
            float Next01()
            {
                rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5;
                return (rng & 0xFFFFu) / 65535f;
            }
            for (int i = 0; i < 120; i++)
            {
                var p = new Vector3(Next01() * 200f, Next01() * 200f, Next01() * 6f);
                float r = 5f + Next01() * 13f;
                var c = new Vector3(Next01() * 0.6f, Next01() * 0.6f, Next01() * 0.6f);
                FrameInputs.RecordAreaLight((IntPtr)(i + 1), p, r, c);
            }
            // Two reachless lights (r = 0).
            FrameInputs.RecordAreaLight((IntPtr)201, new Vector3(50f, 50f, 1f), 0f, new Vector3(0.5f, 0.2f, 0.1f));
            FrameInputs.RecordAreaLight((IntPtr)202, new Vector3(120f, 80f, 2f), 0f, new Vector3(0.1f, 0.4f, 0.3f));
            // Two huge-radius lights routed to the global list.
            FrameInputs.RecordAreaLight((IntPtr)203, new Vector3(100f, 100f, 2f), 160f, new Vector3(0.12f, 0.08f, 0.05f));
            FrameInputs.RecordAreaLight((IntPtr)204, new Vector3(20f, 180f, 2f), 180f, new Vector3(0.05f, 0.09f, 0.11f));
            // Four clustered lights at a cell edge to exercise clamping and boundary padding.
            FrameInputs.RecordAreaLight((IntPtr)205, new Vector3(30f, 30f, 0f), 10f, new Vector3(0.6f, 0.6f, 0.6f));
            FrameInputs.RecordAreaLight((IntPtr)206, new Vector3(30f, 30f, 0f), 10f, new Vector3(0.6f, 0.6f, 0.6f));
            FrameInputs.RecordAreaLight((IntPtr)207, new Vector3(10f, 10f, 0f), 10f, new Vector3(0.4f, 0.1f, 0.2f));
            FrameInputs.RecordAreaLight((IntPtr)208, new Vector3(199.9f, 199.9f, 0f), 12f, new Vector3(0.3f, 0.5f, 0.2f));

            Vector3[] queries =
            {
                new(0f, 0f, 0f), new(10f, 10f, 0f), new(20f, 10f, 0f), new(30f, 30f, 0f),
                new(50f, 50f, 1f), new(50.005f, 50f, 1f), new(75f, 125f, 2f), new(100f, 100f, 2f),
                new(120f, 80f, 2f), new(150f, 40f, 1f), new(199.9f, 199.9f, 0f), new(205f, 205f, 0f),
                new(-5f, -5f, 0f), new(500f, 500f, 0f), new(64.5f, 99.999f, 3f), new(133.3f, 177.7f, 1f),
            };

            _tintLights = 0;
            bool parity = true;
            BeginTintPass();
            try
            {
                for (int q = 0; q < queries.Length; q++)
                {
                    Vector3 got = SceneTint(queries[q]);
                    Vector3 want = RefSceneTint(queries[q]);
                    if ((got - want).Length() > 1e-4f) parity = false;
                }
            }
            finally { EndTintPass(); }
            int samples = _tintLights;
            check.Expect(parity, "spatial tint grid matches brute-force linear walk across 128 lights, cell edges, reachless, global, and out-of-bounds points");
            check.Expect(samples < queries.Length * N / 3,
                $"spatial tint grid inspects only local cell + global lights ({samples} vs {queries.Length * N} linear)");

            // Saturated daylight early-out skips point-light walks when no subtractive light exists.
            FrameInputs.AreaAmbient = new Vector3(1f, 1f, 1f);
            FrameInputs.AreaDiffuse = new Vector3(1f, 1f, 1f);
            _tintLights = 0;
            BeginTintPass();
            Vector3 day;
            try { day = SceneTint(new Vector3(100f, 100f, 2f)); }
            finally { EndTintPass(); }
            check.Expect(day == Vector3.One && _tintLights == 0,
                $"saturated daylight skips point-light sampling when no subtractive light is present ({day}, samples {_tintLights})");

            // Subtractive Darkness light disables early-out and reduces tint below white.
            FrameInputs.RecordAreaLight((IntPtr)209, new Vector3(100f, 100f, 2f), 20f, new Vector3(-2.5f, -2.5f, -2.5f));
            Vector3 darkGot = SceneTint(new Vector3(100f, 100f, 2f));
            Vector3 darkWant = RefSceneTint(new Vector3(100f, 100f, 2f));
            check.Expect(darkGot.X < 0.9f && (darkGot - darkWant).Length() < 1e-4f,
                $"subtractive light bypasses daylight early-out and matches brute-force tint ({darkGot} vs {darkWant})");
        }
        finally
        {
            EndTintPass();
            FrameInputs.BeginAreaLights();
            FrameInputs.AreaAmbient = ambWas; FrameInputs.AreaDiffuse = difWas;
            FrameInputs.HasAreaAmbient = amb0; FrameInputs.HasAreaDiffuse = dif0;
            _tintLights = tintWas;
        }
    }

    private static Vector3 RefSceneTint(Vector3 origin)
    {
        int n = FrameInputs.LightCount;
        Col<Vector4> posRange = FrameInputs.AreaLightPosRange;
        Col<Vector3> colour = FrameInputs.AreaLightColor;
        Vector3 t = Vector3.Zero;
        for (int i = 0; i < n; i++)
        {
            Vector4 pr = posRange[i];
            float dx = pr.X - origin.X, dy = pr.Y - origin.Y, dz = pr.Z - origin.Z;
            float d = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
            float r = pr.W, a;
            if (d == 0f) a = r != 0f ? 1f - TintZeroDistance / r : TintPointAtten;
            else
            {
                a = 1f - d / (r != 0f ? r : TintPointRange);
                if (a < 0f) continue;
            }
            t += a * colour[i];
        }
        if (FrameInputs.HasAreaDiffuse) t += AsStored(FrameInputs.AreaDiffuse);
        if (FrameInputs.HasAreaAmbient) t += AsStored(FrameInputs.AreaAmbient);
        return Vector3.Min(t, Vector3.One);
    }

    private static void RecordAllocatorCheck(Checker check)
    {
        ContextLost();
        try
        {
            _st.Tab[0].RecCap = 0; _st.Tab[0].RecBase = 0; _st.Tab[0].Part = 50; _st.Tab[0].PartRoom = 16;
            _st.Tab[1].RecCap = 0; _st.Tab[1].RecBase = 0; _st.Tab[1].Part = 51; _st.Tab[1].PartRoom = 16;
            _st.Tab[2].RecCap = 0; _st.Tab[2].RecBase = 0; _st.Tab[2].Part = 52; _st.Tab[2].PartRoom = 16;
            _st.SlotOfPart[50] = 1; _st.SlotOfPart[51] = 2; _st.SlotOfPart[52] = 3;
            _st.TabN = 3;
            check.Expect(EnsureBlock(ref _st.Tab[0], 16) && EnsureBlock(ref _st.Tab[1], 16) && EnsureBlock(ref _st.Tab[2], 16),
                         "record blocks bump cleanly");
            check.Expect(_recTop == 48 && _st.RecFreeN == 0, $"three 16-rec blocks sit at top 48 (got {_recTop})");

            // Release middle then left -> coalesces into single [0, 32) span.
            ReturnRecSpan(16, 16);
            ReturnRecSpan(0, 16);
            check.Expect(_st.RecFreeN == 1 && _st.RecFree[0].At == 0 && _st.RecFree[0].Len == 32,
                         $"adjacent returned record spans coalesce ({_st.RecFreeN}, len {_st.RecFree[0].Len})");

            // Take 16 reuses [0, 16), leaving [16, 16); returning [32, 16) coalesces through to top and shrinks _recTop to 16.
            int reused = TakeRecSpan(16);
            check.Expect(reused == 0 && _st.RecFreeN == 1 && _st.RecFree[0].At == 16 && _st.RecFree[0].Len == 16,
                         "first-fit take splits coalesced free span without bumping _recTop");
            ReturnRecSpan(32, 16);
            check.Expect(_recTop == 16 && _st.RecFreeN == 0,
                         $"returning tail span coalesces and shrinks _recTop back to 16 (got {_recTop}, free {_st.RecFreeN})");

            // Dynamic emitter/group growth past initial capacities + InvalidatePtrs / ForgetPart.
            EnsureEmitterCap(InitialEmitters + 32);
            EnsureGroupCap(InitialGroups + 16);
            check.Expect(_st.Tab.Length > InitialEmitters && _st.GFirst.Length > InitialGroups,
                         $"emitter and group tables grow dynamically ({_st.Tab.Length}, {_st.GFirst.Length})");

            uint one = 1;
            _st.Tab[0].Parts = new ParticleList((ParticleList.Record*)0x1234, &one);
            _st.Tab[0].PartCount = 4;
            int r0Base = _st.Tab[0].RecBase, r0Cap = _st.Tab[0].RecCap;
            InvalidatePtrs();
            check.Expect(_st.Tab[0].Parts.IsNone && _st.Tab[0].PartCount == 0
                         && _st.Tab[0].RecBase == r0Base && _st.Tab[0].RecCap == r0Cap,
                         "InvalidatePtrs clears raw Parts pointers while preserving record history slice");
            ForgetPart(50);
            check.Expect(_st.Tab[0].Part == -1 && _st.Tab[0].RecCap == 0 && _st.SlotOfPart[50] == 0,
                         "ForgetPart clears slot identity, part map entry, and releases its record block");
        }
        finally
        {
            ContextLost();
        }
    }

    /// <summary>Verifies <see cref="BuildEmitter"/> routes <c>m_isTinted</c> to <see cref="ParticleRec.CentreW"/>
    /// when <c>drawsLit</c> is true (without double-tinting on the CPU), applies CPU <see cref="SceneTint"/> when
    /// <c>drawsLit</c> is false, and keeps untinted emitters at <c>CentreW == 0</c>.</summary>
    private static void TintedRecordCheck(Checker check)
    {
        bool amb0 = FrameInputs.HasAreaAmbient, dif0 = FrameInputs.HasAreaDiffuse;
        Vector3 ambWas = FrameInputs.AreaAmbient, difWas = FrameInputs.AreaDiffuse;
        var ptBuf = stackalloc byte[0x80];
        for (int i = 0; i < 0x80; i++) ptBuf[i] = 0;
        IntPtr ptPtr = (IntPtr)ptBuf;
        uint first = 1;
        var ptList = new ParticleList((ParticleList.Record*)ptPtr, &first);
        var mut = default(EmitMut);
        mut.Pos = Vector3.Zero;
        mut.Orient = new Quat { W = 1f };

        int part = 0;
        float partFadeWas = SceneDb.PartFade[part];
        Vector4 objTintWas = SceneDb.ObjTint[0];
        SceneDb.PartFade[part] = 1f;
        SceneDb.ObjTint[0] = Vector4.One;
        try
        {
            FrameInputs.BeginAreaLights();
            FrameInputs.HasAreaAmbient = true;
            FrameInputs.AreaAmbient = new Vector3(MathF.Pow(0.2f, AlloyLights.SrgbGamma));
            FrameInputs.HasAreaDiffuse = false;

            Emit slot = new() { Part = part, Ident = true, Parts = ptList, PartCount = 1 };
            Emitter em = new()
            {
                Part = part,
                Obj = new DbId(0),
                Type = 2,
                Life = 1.5f,
                LifeInterp = 1,
                Scale = 1f,
                ColorStart = new Vector3(0.5f, 0.4f, 0.3f),
                ColorEnd = new Vector3(0.5f, 0.4f, 0.3f),
                AlphaStart = 0.7f,
                AlphaEnd = 0f,
                SizeStartX = 0.35f,
                SizeEndX = 0.30f,
                M = mut,
                Tinted = true,
            };

            Span<ParticleRec> dst = stackalloc ParticleRec[1];
            Vector4 camQ = new(1f, 0f, 0f, 0f);
            int nLit = BuildEmitter(ref slot, in em, dst, 1, Vector3.UnitZ, camQ, Vector3.UnitY, Vector3.UnitX, Vector3.UnitZ, drawsLit: true);
            uint litCol = BitConverter.SingleToUInt32Bits(dst[0].Col);
            uint litR = litCol & 0xffu;
            check.Expect(nLit == 1 && dst[0].CentreW == 1f && litR == (uint)(long)(0.5f * ByteScale),
                         $"lit m_isTinted emitter sets CentreW=1 and leaves CPU colour un-darkened (n={nLit}, w={dst[0].CentreW}, r={litR})");

            int nUnlit = BuildEmitter(ref slot, in em, dst, 1, Vector3.UnitZ, camQ, Vector3.UnitY, Vector3.UnitX, Vector3.UnitZ, drawsLit: false);
            uint unlitCol = BitConverter.SingleToUInt32Bits(dst[0].Col);
            uint unlitR = unlitCol & 0xffu;
            uint wantDarkR = (uint)(long)(0.5f * 0.2f * ByteScale);
            check.Expect(nUnlit == 1 && unlitR == wantDarkR,
                         $"unlit m_isTinted emitter applies CPU SceneTint (n={nUnlit}, r={unlitR}, want={wantDarkR})");

            em.Tinted = false;
            int nPlain = BuildEmitter(ref slot, in em, dst, 1, Vector3.UnitZ, camQ, Vector3.UnitY, Vector3.UnitX, Vector3.UnitZ, drawsLit: true);
            check.Expect(nPlain == 1 && dst[0].CentreW == 0f,
                         $"untinted emitter sets CentreW=0 so vertex lighting keeps the 1.0 floor (n={nPlain}, w={dst[0].CentreW})");

            // A look's lanes: 0.3 s into a life of 1.5, of a book of four frames in a row at 4 a second. Frame 1, which it came to
            // at 0.25 s, has shown for a fifth of its quarter, and frame 2 starts at half the width, less the cells' guard.
            check.Expect(dst[0].Fx == Vector4.Zero && dst[0].NextCell == 0f, "an emitter without a look has lanes of one");
            (em.GridX, em.GridY, em.Fps, em.FrameStart, em.FrameEnd) = (4, 1, 4f, 0f, 3f);
            var pt = new Particle(ptPtr);
            (pt.Age, pt.Frame, pt.FrameTime) = (0.3f, 1, 0.25f);
            int look = _st.Looks.Number(new Db.EffectLook { Frames = 1, Size = Vector2.One });
            BuildEmitter(ref slot, in em, dst, 1, Vector3.UnitZ, camQ, Vector3.UnitY, Vector3.UnitX, Vector3.UnitZ, drawsLit: true, look);
            Vector4 fx = dst[0].Fx;
            uint cell = BitConverter.SingleToUInt32Bits(dst[0].NextCell);
            check.Expect(MathF.Abs(fx.X - 0.2f) < 1e-4f && fx.Y == 0.3f && fx.Z is >= 0f and < 1f && MathF.Abs(fx.W - 0.2f) < 1e-3f && (cell & 0xffff) is >= 32767u and < 33100u && cell >> 16 < 700u,
                         $"a look's particle carries {fx} and the cell {cell:x8}");
            // Twice its size all its life, and it fades over four metres.
            float was = dst[0].Right.Length();
            look = _st.Looks.Number(new Db.EffectLook { Frames = 1, Size = new Vector2(2f), Soft = 4f });
            BuildEmitter(ref slot, in em, dst, 1, Vector3.UnitZ, camQ, Vector3.UnitY, Vector3.UnitX, Vector3.UnitZ, drawsLit: true, look);
            check.Expect(MathF.Abs(dst[0].Right.Length() - 2f * was) < 1e-4f && dst[0].Soft == 0.25f,
                         $"a look's particle is {dst[0].Right.Length() / was} times its size, soft {dst[0].Soft}");
            _st.Looks.Clear();
        }
        finally
        {
            SceneDb.PartFade[part] = partFadeWas;
            SceneDb.ObjTint[0] = objTintWas;
            FrameInputs.BeginAreaLights();
            FrameInputs.AreaAmbient = ambWas;
            FrameInputs.AreaDiffuse = difWas;
            FrameInputs.HasAreaAmbient = amb0;
            FrameInputs.HasAreaDiffuse = dif0;
        }
    }

    private static bool Near(Vector3 a, Vector3 b) => (a - b).Length() < 1e-4f;

    /// <summary>Whether the pass has particles of <paramref name="part"/> to read.</summary>
    internal static bool HoldsForCheck(int part) => _st.SlotOfPart[part] is int i and > 0 && !_st.Tab[i - 1].Parts.IsNone;
}
