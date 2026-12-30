using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>Where an emitter's animated tracks land:</b> the sink <c>DbAnim.ChannelSink</c> calls for
/// emitter parts, read back by <see cref="EmitterSim"/>. Sparse -- an emitter declares ~35 channels
/// (<see cref="Ctl"/>'s <c>Em*</c> block, ids 80..472) and animates two or three, so a block is allocated on
/// its first write and freed with its part. Writes BLEND: <c>lerp(column, key, weight)</c> off the rest keys. The blocks are
/// <see cref="EmitterTable"/>'s.</summary>
internal static class DbEmitterChannels
{
    /// <summary>The controller ids this sink accepts, in order. Index into a block is the position here.</summary>
    private static readonly int[] _ids =
    {
        Ctl.EmAlphaEnd, Ctl.EmAlphaStart, Ctl.EmBirthRate, Ctl.EmBounceCo, Ctl.EmColorEnd,
        Ctl.EmColorStart, Ctl.EmCombineTime, Ctl.EmDrag, Ctl.EmFps, Ctl.EmFrameEnd,
        Ctl.EmFrameStart, Ctl.EmGrav, Ctl.EmLifeExp, Ctl.EmMass, Ctl.EmP2PBezier2,
        Ctl.EmP2PBezier3, Ctl.EmParticleRot, Ctl.EmRandVel, Ctl.EmSizeStart, Ctl.EmSizeEnd,
        Ctl.EmSizeStartY, Ctl.EmSizeEndY, Ctl.EmSpread, Ctl.EmThreshold, Ctl.EmVelocity,
        Ctl.EmXSize, Ctl.EmYSize, Ctl.EmBlurLength, Ctl.EmLightningDelay, Ctl.EmLightningRadius,
        Ctl.EmLightningScale, Ctl.EmDetonate, Ctl.EmAlphaMid, Ctl.EmColorMid,
    };

    /// <summary>Channel index for a controller id, or -1 when it is not an emitter channel.</summary>
    internal static int ChannelOf(int type) => RustHost.P19TailsEmitterChOfType(type);

    internal static int Blocks => EmitterTable.Now.Blocks;

    /// <summary>The sink seam-anim calls. Hot: one call, and one more for the first track of an emitter.
    /// <para>An Explosion emitter's BirthRate is an integer burst count sampled only on discrete detonate frames, and is not blended: crossfaded
    /// from rest 0 toward 1 during TransTime (as vff_explfire and vff_sumonmummy do) it truncates to 0 and drops both the burst and its
    /// wind/mist shockwave.</para></summary>
    internal static void Write(int part, int type, Vector4 value, float weight)
    {
        EmitterTable.Wrote did = EmitterTable.Write(part, type, value, weight);
        if (did == EmitterTable.Wrote.WantsBlock)
        {
            Open(part);
            did = EmitterTable.Write(part, type, value, weight);
        }
        if (did == EmitterTable.Wrote.Done) SceneDb.TouchPart(part, Dirty.Material);
    }

    /// <summary>This part's animated value for <paramref name="type"/>, or <paramref name="rest"/> when no
    /// animation has written it. The same gate shape the light columns keep: a block that does not exist
    /// means "unwritten", so a real value of zero is not mistaken for one.</summary>
    internal static Vector4 Value(int part, int type, Vector4 rest)
    {
        int ch = ChannelOf(type);
        if (ch < 0 || (uint)part >= SceneDb.MaxParts) return rest;
        int b = BlockOf(part);
        return b < 0 ? rest : At(b, ch);
    }

    /// <summary>This part's block index, or -1 when no animation has ever written it. The fill reads about
    /// thirty channels per emitter per frame; asked once here rather than per channel in <see cref="Value"/>
    /// (3,0% of the game thread), the whole unanimated case never touches this table.</summary>
    internal static int BlockOf(int part) => EmitterTable.BlockOf(part);

    /// <summary>One channel of a block <see cref="BlockOf"/> handed back, by channel INDEX -- the caller
    /// resolved the controller id once, so this is the array read with nothing in front of it. Out of range
    /// reads default, which is what a block cannot hold.</summary>
    internal static Vector4 At(int b, int ch) => EmitterTable.Read(b, ch);

    /// <summary>A fresh block starts from the node's own rest keys, so the first blended write lerps from the value the emitter actually had
    /// rather than from zero.</summary>
    private static void Open(int part)
    {
        ModelDef? m = SceneDb.PartModel[part];
        NodeDef? nd = m != null && (uint)SceneDb.PartNode[part] < (uint)m.Nodes.Length
                    ? m.Nodes[SceneDb.PartNode[part]] : null;
        EmitterTable.Block rest = default;
        if (nd != null) RestOf(nd, ref rest);
        EmitterTable.Open(part, in rest, nd != null && IsBurst(nd));
    }

    /// <summary>Does the emitter of this node count its particles by the burst?</summary>
    internal static bool IsBurst(NodeDef nd) => nd.Emitter != null && string.Equals(nd.Emitter.Update, "Explosion", StringComparison.OrdinalIgnoreCase);

    /// <summary>The node's rest keys, channel by channel; nothing for one it does not state.</summary>
    internal static void RestOf(NodeDef nd, ref EmitterTable.Block rest)
    {
        for (int ch = 0; ch < _ids.Length; ch++)
        {
            ControllerTrack? c = nd.Controller(_ids[ch]);
            rest[ch] = c == null || c.Values.Length == 0 ? default
                : new Vector4(c.Values[0],
                              c.Columns > 1 && c.Values.Length > 1 ? c.Values[1] : 0f,
                              c.Columns > 2 && c.Values.Length > 2 ? c.Values[2] : 0f,
                              c.Columns > 3 && c.Values.Length > 3 ? c.Values[3] : 0f);
        }
    }

    /// <summary>This part died or was re-tenanted: drop its block, so a recycled part index cannot inherit another emitter's animation.</summary>
    internal static void Forget(int part) => EmitterTable.Forget(part);

    /// <summary>Install the sink. Called at boot beside the feed's other lifetime wiring.</summary>
    internal static void Attach()
    {
        DbAnim.ChannelSink = Write;
    }

    /// <summary>The session edge <c>DbInputs.Reset</c> is: every block at once, because the part table that
    /// drives the per-part <see cref="Forget"/> is cleared in the same breath and a block left behind is one
    /// a re-tenanted part index inherits.</summary>
    internal static void ForgetAll() => EmitterTable.ForgetAll();

    /// <summary>For the period line.</summary>
    internal static string Stats()
    {
        ref readonly EmitterTable.Head now = ref EmitterTable.Now;
        return $"dbemit: {now.Blocks} animated, {now.Writes} writes" + (now.Refused > 0 ? $" REFUSED {now.Refused} write(s) of no part" : "")
             + (now.Unknown > 0 ? $", {now.Unknown} non-emitter channel(s)" : "");
    }

    /// <summary>Off-device: the sparse mapping, the blend, the rest-key seed and the recycle. An emitter
    /// whose block leaked to a reused part index would animate with a stranger's rates, which reads as a
    /// visual effect behaving differently each time it plays.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbEmitterChannels.SelfCheck");
        ForgetAll();

        check.Expect(ChannelOf(Ctl.EmBirthRate) >= 0, "an emitter channel maps");
        check.Expect(ChannelOf(Ctl.LightColor) < 0, "a light channel is not an emitter channel");
        check.Expect(ChannelOf(Ctl.Position) < 0, "...nor is a geometry one");
        check.Expect(ChannelOf(int.MaxValue) < 0, "...nor is an id past the table");

        ModelDef m = EmitterModel();
        DbId obj = SceneDb.Objects.Alloc();
        DbFeed.InitObject(obj.Index);
        DbId h = SceneDb.Parts.Alloc();
        int p = h.Index;
        DbFeed.InitPart(p);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = m;
        SceneDb.PartNode[p] = 1;

        // Unwritten reads the caller's rest value, not zero.
        check.Expect(Value(p, Ctl.EmBirthRate, new Vector4(9f, 0f, 0f, 0f)).X == 9f,
                     "an unwritten channel reads the caller's rest value");
        check.Expect(Blocks == 0, "...and allocates no block for asking");

        // A full-weight write lands exactly; the block seeds from the node's rest keys.
        SceneDb.Parts.TakeDirty();
        Write(p, Ctl.EmBirthRate, new Vector4(20f, 0f, 0f, 0f), 1f);
        check.Expect(Blocks == 1, "the first write allocates one block");
        check.Expect((SceneDb.Parts.DirtyAt(p) & Dirty.Material) != 0, "...and marks its part as changed");
        check.Expect(Value(p, Ctl.EmBirthRate, default).X == 20f, "a full-weight write lands exactly");
        // The seed is the node's own rest key (5), so a half-weight write from it lands halfway.
        check.Expect(Value(p, Ctl.EmVelocity, default).X == 5f,
                     "an untouched channel of an allocated block still reads its REST key, not zero");
        Write(p, Ctl.EmVelocity, new Vector4(15f, 0f, 0f, 0f), 0.5f);
        check.Expect(MathF.Abs(Value(p, Ctl.EmVelocity, default).X - 10f) < 1e-4f,
                     "a half-weight write blends from the value the emitter had (5 -> 15 at 0.5 = 10)");

        // A non-emitter channel is counted, not applied.
        long before = EmitterTable.Now.Unknown;
        Write(p, Ctl.LightColor, Vector4.One, 1f);
        check.Expect(EmitterTable.Now.Unknown == before + 1, "a non-emitter channel is counted rather than applied");

        // The recycle: a dead part's block must not reach its successor.
        Forget(p);
        check.Expect(Blocks == 0, "a destroyed emitter drops its block");
        check.Expect(Value(p, Ctl.EmBirthRate, new Vector4(7f, 0f, 0f, 0f)).X == 7f,
                     "...and the part index reads unwritten again, not the dead emitter's rate");

        // A node that states no emitter of its own is no emitter, and its tracks are played all the same.
        ModelDef bare = EmitterModel();
        bare.Nodes[1].Emitter = null;
        SceneDb.PartModel[p] = bare;
        DbInputs.PartCreated(p);
        Write(p, Ctl.EmBirthRate, new Vector4(30f, 0f, 0f, 0f), 1f);
        check.Expect(!EmitterTable.Has(p) && Blocks == 1, "a node without an emitter is driven and not filed");
        DbInputs.PartDestroyed(p);
        SceneDb.PartModel[p] = m;
        DbInputs.PartCreated(p);
        check.Expect(EmitterTable.Has(p) && Value(p, Ctl.EmBirthRate, new Vector4(7f, 0f, 0f, 0f)).X == 7f,
                     "...and the emitter that has its row next does not start at its rate");
        DbInputs.PartDestroyed(p);

        // the ceiling, over the emitter population a real area has
        const int Crowd = 300;
        var crowd = new DbId[Crowd];
        for (int k = 0; k < Crowd; k++)
        {
            crowd[k] = SceneDb.Parts.Alloc();
            int c = crowd[k].Index;
            DbFeed.InitPart(c);
            SceneDb.PartObj[c] = obj; SceneDb.PartModel[c] = m; SceneDb.PartNode[c] = 1;
            Write(c, Ctl.EmBirthRate, new Vector4(k + 1f, 0f, 0f, 0f), 1f);
        }
        check.Expect(Value(crowd[Crowd - 1].Index, Ctl.EmBirthRate, default).X == 300f,
                     "the 300th animated emitter of an area keeps its own birth rate rather than falling "
                     + "back to its node's rest key");
        check.Expect(!Stats().Contains("REFUSED", StringComparison.Ordinal),
                     "...with no block refused along the way");

        // the session edge releases every block at once, not through the per-part path
        ForgetAll();
        check.Expect(Blocks == 0, "a session edge releases every block");
        check.Expect(Value(crowd[0].Index, Ctl.EmBirthRate, new Vector4(4f, 0f, 0f, 0f)).X == 4f,
                     "...and every part reads unwritten again, not the dead area's rates");
        for (int k = 0; k < Crowd; k++) SceneDb.Parts.Free(crowd[k]);
        SceneDb.Parts.TakeDirty();

        // vdr_spellres's shape: rest alpha -0.4, lifted to 0.5 by its animation
        Write(p, Ctl.EmAlphaStart, new Vector4(0.5f, 0f, 0f, 0f), 1f);
        check.Expect(Value(p, Ctl.EmAlphaStart, default).X == 0.5f,
                     "an animated alpha reads the key, not the node's negative rest value");
        Forget(p);
        check.Expect(Value(p, Ctl.EmAlphaStart, new Vector4(-0.4f, 0f, 0f, 0f)).X == -0.4f,
                     "...and without a block it reads that rest value, which clamps to nothing drawn");

        // Explosion emitters snap discrete EmBirthRate/EmDetonate under crossfade so fractional weights do not
        // truncate integer burst counts to 0 (vff_explfire); Fountain emitters still blend BirthRate smoothly.
        ModelDef em = EmitterModel("Explosion", birthRateZero: true);
        Write(p, Ctl.EmBirthRate, Vector4.Zero, 1f);
        Write(p, Ctl.EmBirthRate, new Vector4(10f, 0f, 0f, 0f), 0.5f);
        check.Expect(MathF.Abs(Value(p, Ctl.EmBirthRate, default).X - 5f) < 1e-4f,
                     "a Fountain emitter still blends EmBirthRate under partial weight (0 -> 10 at 0.5 = 5)");
        DbId h2 = SceneDb.Parts.Alloc();
        int q = h2.Index;
        DbFeed.InitPart(q);
        SceneDb.PartObj[q] = obj; SceneDb.PartModel[q] = em; SceneDb.PartNode[q] = 1;
        Write(q, Ctl.EmBirthRate, new Vector4(1f, 0f, 0f, 0f), 0f);
        check.Expect(Value(q, Ctl.EmBirthRate, default).X == 0f,
                     "a zero-weight Explosion write leaves rest BirthRate untouched");
        Write(q, Ctl.EmBirthRate, new Vector4(1f, 0f, 0f, 0f), 0.01f);
        Write(q, Ctl.EmDetonate, new Vector4(1f, 0f, 0f, 0f), 0.01f);
        check.Expect(Value(q, Ctl.EmBirthRate, default).X == 1f && Value(q, Ctl.EmDetonate, default).X == 1f,
                     "an Explosion emitter snaps EmBirthRate and EmDetonate under positive crossfade weight");
        Write(q, Ctl.EmBirthRate, Vector4.Zero, 0.01f);
        check.Expect(Value(q, Ctl.EmBirthRate, default).X == 0f,
                     "...and snaps back to 0 when the key drops to 0");

        // Two blocks, drop the FIRST: swap-with-last keeps the survivor addressable and preserves its snap flag.
        check.Expect(Blocks == 2, "two animated emitters, two blocks");
        Forget(p);
        Write(q, Ctl.EmBirthRate, new Vector4(2f, 0f, 0f, 0f), 0.01f);
        check.Expect(Blocks == 1 && Value(q, Ctl.EmBirthRate, default).X == 2f,
                     "dropping the first block keeps the second addressable and preserves its Explosion snap flag");

        Forget(q);
        SceneDb.Parts.Free(h); SceneDb.Parts.Free(h2); SceneDb.Objects.Free(obj);
        SceneDb.Parts.TakeDirty(); SceneDb.Objects.TakeDirty();
        ForgetAll();

        log.Info(check.Ok ? "DbEmitterChannels.SelfCheck: passed"
                          : "DbEmitterChannels.SelfCheck: FAILED -- an emitter would animate with the wrong "
                          + "rates, or with a dead emitter's");
        return check.Ok;
    }

    private static ModelDef EmitterModel(string update = "fountain", bool birthRateZero = false)
    {
        var m = new ModelDef { Name = birthRateZero ? "cx_boomcheck" : "cx_emitcheck", ContentHash = birthRateZero ? 0xE817E9u : 0xE817E8u };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        var emit = new NodeDef
        {
            Name = "puff", Index = 1, Parent = 0, Kind = NodeKind.Emitter,
            Emitter = new EmitterDef { Update = update, Render = "normal" },
            Controllers = new[]
            {
                new ControllerTrack
                {
                    Type = birthRateZero ? Ctl.EmBirthRate : Ctl.EmVelocity,
                    Columns = 1, Times = new[] { 0f }, Values = new[] { birthRateZero ? 0f : 5f },
                },
            },
        };
        m.Nodes = new[] { root, emit };
        m.NodeByName["root"] = 0; m.NodeByName["puff"] = 1;
        return m;
    }
}
