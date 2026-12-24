using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The off-device checks: the PLT decode on synthetic files, the palette row/column arithmetic
/// against a hand-computed composite, the registry's dedup / refcount / arrival-dirty behaviour, and the
/// missing-texture state. No engine, no GL -- run-demo runs all of it.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>For the uniform oracle: a texture of mean colour <paramref name="mean"/> that landed, in the last slot, which no
    /// suite fills.</summary>
    internal static TexId UniformOracleTexture(UniformPins p, System.Numerics.Vector3 mean)
    {
        const int i = MaxSlots - 1;
        p.Hold((_state[i], _name[i], _mean[i], _meanOk[i]), v => (_state[i], _name[i], _mean[i], _meanOk[i]) = v, (TexState.Resident, 1u, mean, true));
        return TexId.Make(i, _gen[i]);
    }

    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = PltCheck(log) & PaletteCheck(log) & RegistryCheck(log) & PltColors.SelfCheck(log)
                & TexCoverageOf.SelfCheck(log) & MipChainApprovedExamples.SelfCheck(log) & SkyProfileApprovedExamplesSelfCheck(log) & UploadApprovedExamplesSelfCheck(log) & UploadHoldsTodaySelfCheck(log) & SkyProfileHoldsTodaySelfCheck(log) & DataTextureSelfCheck(log) & MipChain.SelfCheck(log) & TxiCheck(log) & TxiSelfCheck(new Checker(log, "TexRegistry.TxiSelfCheck"))
                & ArturoSelfCheck(new Checker(log, "TexRegistry.ArturoSelfCheck")) & ResidencyApprovedExamplesSelfCheck(log) & FullTableSelfCheck(log) & SlotsShortSelfCheck(log);
        log.Info(ok ? "TexRegistry.SelfCheck: passed" : "TexRegistry.SelfCheck: FAILED");
        return ok;
    }

    /// <summary>Every word the registry takes from a <c>.txi</c>, read off the one text the engine reads --
    /// the separate resource. Oracle: the stock <c>ttf01_water01.txi</c> and <c>fxpa_flame02.txi</c> blocks
    /// typed out here, plus a texture that has no <c>.txi</c> at all.</summary>
    private static bool TxiCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexRegistry.SelfCheck: {what}");
        }
        const string Water = "bumpyshinytexture ttr01__env\r\nbumpmaptexture shinywater\r\n\r\nproceduretype arturo\r\n";
        Expect(TxiBumpyShinyTarget(Water) == "ttr01__env", "the stock water .txi does not name its bumpyshinytexture target");
        Expect(!TxiNamesEnvMap(Water), "the stock water .txi reads as env-mapped as well");
        Expect(TxiNamesEnvMap("envmaptexture tm_coinbase01\r\nalphamean 0.75\r\n"), "an env-map .txi does not read as env-mapped");
        Expect(!TxiNamesEnvMap("#envmaptexture dlag__ref01\r\n"), "a commented envmaptexture line reads as env-mapped");
        Expect(!TxiNamesEnvMap("envmaptexture NULL\r\n"), "envmaptexture NULL reads as env-mapped");
        Expect(TxiBumpyShinyTarget("BumpyShinyTexture TM_Refl_Glass4\r\n") == "TM_Refl_Glass4",
               "the keyword is compared case-sensitively (the engine uses strcasecmp)");
        Expect(TxiBumpyShinyTarget("#bumpyshinytexture ttr01__env\r\n") == null,
               "a commented bumpyshinytexture line reads as active");
        Expect(TxiBumpyShinyTarget("bumpyshinytexture NULL\r\n") == null,
               "bumpyshinytexture NULL reads as active");
        Expect(TxiBumpyShinyTarget("bumpyshinytexture ttr01__env\r\nbumpyshinytexture NULL\r\n") == null,
               "a later bumpyshinytexture NULL does not clear an earlier target");
        Expect(TxiBumpyShinyTarget(null) == null, "a texture with no .txi at all reads as bumpy-shiny");
        Expect(!TxiNamesEnvMap(null), "a texture with no .txi at all reads as env-mapped");
        Expect(TxiIsCubeMap("cube 1\r\nfilerange 6\r\n") && TxiIsCubeMap("cube true\r\n")
            && !TxiIsCubeMap("cube 1\r\ncube 0\r\n") && !TxiIsCubeMap("#cube 1\r\n") && !TxiIsCubeMap(null),
            "cube parsing does not match CAurTextureBasic::ParseField");
        StandInRead? prevStandIn = ResourceStandIn;
        try
        {
            bool busy = true;
            ResourceStandIn = (string resref, ushort resType, out string? why) =>
            {
                why = null;
                if (resType != TextFontLoad.ResTxi) return null;
                if (resref.Equals("ttr01__env", StringComparison.OrdinalIgnoreCase))
                    return System.Text.Encoding.ASCII.GetBytes("cube 1\r\nfilerange 6\r\n");
                if (resref.Equals("tm_coinbase01", StringComparison.OrdinalIgnoreCase))
                    return System.Text.Encoding.ASCII.GetBytes("# 2D env map\r\nmipmap 0\r\n");
                if (resref.Equals("cx_busy_env", StringComparison.OrdinalIgnoreCase))
                {
                    if (busy) { why = "busy"; return null; }
                    return System.Text.Encoding.ASCII.GetBytes("cube 1\r\n");
                }
                return null;
            };
            Expect(IsCubeMapTarget(TxiBumpyShinyTarget(Water)),
                   "a bumpyshinytexture target whose .txi declares cube 1 does not resolve as water");
            Expect(!IsCubeMapTarget(TxiBumpyShinyTarget("BumpyShinyTexture TM_Refl_Glass4\r\n")),
                   "a 2D glass reflection target with no .txi resolves as a cubemap (water)");
            Expect(!IsCubeMapTarget("tm_coinbase01"),
                   "a target whose .txi lacks cube 1 resolves as a cubemap (water)");
            Expect(!IsCubeMapTarget("cx_busy_env"),
                   "a transient read failure resolves as a cubemap");
            busy = false;
            Expect(IsCubeMapTarget("cx_busy_env"),
                   "a transient read failure poisoned the cubemap cache");
        }
        finally { ResourceStandIn = prevStandIn; }
        // The ctor's state CAurTextureBasic starts every texture in: repeat, mipmapped, linear.
        bool clamp = false, nearest = false, mip = true;
        TxiSamplerWords("clamp 3\r\nmipmap 0\r\nfilter 0\r\n", ref clamp, ref nearest, ref mip);
        Expect(clamp && nearest && !mip, "the sampler words of a separate .txi do not reach the slot");
        clamp = false; nearest = false; mip = true;
        TxiSamplerWords("proceduretype cycle\r\nnumx 4\r\nnumy 4\r\nfps 32\r\nblending additive\r\ndecal 1\r\n",
                        ref clamp, ref nearest, ref mip);
        Expect(!clamp && !nearest && mip, "the stock flame .txi, which names no sampler word, moves the sampler");
        clamp = true; nearest = true; mip = false;
        TxiSamplerWords(null, ref clamp, ref nearest, ref mip);
        Expect(clamp && nearest && !mip, "no .txi at all does not leave the sampler where it was");
        log.Info(ok ? "TexRegistry.SelfCheck: the separate .txi reads as the engine reads it"
                    : "TexRegistry.SelfCheck: the separate .txi FAILED");
        return ok;
    }

    /// <summary>A synthetic PLT: header, flat pairs, the RLE form of the same pairs, the mip reduction, and
    /// every refusal (short file, wrong magic, impossible size, truncated pairs).</summary>
    private static bool PltCheck(ExtenderLog log)
    {
        bool ok = true;
        static byte[] Plt(int w, int h, int layers, bool rle, params byte[] body)
        {
            var b = new byte[PltImage.HeaderBytes + body.Length];
            BinaryPrimitives.WriteUInt32LittleEndian(b, PltImage.Magic);
            b[4] = (byte)'V'; b[5] = (byte)'1'; b[6] = b[7] = (byte)' ';
            BinaryPrimitives.WriteUInt32LittleEndian(b.AsSpan(PltImage.OffLayers), (uint)layers);
            BinaryPrimitives.WriteUInt32LittleEndian(b.AsSpan(PltImage.OffCompressed), rle ? 1u : 0u);
            BinaryPrimitives.WriteUInt32LittleEndian(b.AsSpan(PltImage.OffWidth), (uint)w);
            BinaryPrimitives.WriteUInt32LittleEndian(b.AsSpan(PltImage.OffHeight), (uint)h);
            body.CopyTo(b, PltImage.HeaderBytes);
            return b;
        }
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexRegistry.SelfCheck: {what}");
        }

        // 2x2, four pairs: (10,0) (20,1) (30,0) (40,0).
        byte[] flat = Plt(2, 2, 10, false, 10, 0, 20, 1, 30, 0, 40, 0);
        Expect(PltImage.Parse(flat, out int w, out int h, out int layers, out bool rle, out _)
            && w == 2 && h == 2 && layers == 10 && !rle, "the 2x2 header does not parse");
        byte* got = PltImage.Decode(flat, out w, out h, out int levels, out string? why);
        Expect(got != null, $"a flat 2x2 PLT was refused: {why}");
        if (got != null)
        {
            Expect(levels == 2, $"a 2x2 chain has {levels} levels, not 2");
            Expect(got[0] == 10 && got[1] == 0 && got[2] == 20 && got[3] == 1
                && got[4] == 30 && got[5] == 0 && got[6] == 40 && got[7] == 0,
                "the pairs did not survive the decode in (intensity, layer) order");
            // level 1: three children on layer 0 (10, 30, 40) win the majority; mean 26.67 -> 27 with the
            // engine-free rounding this reduction declares (sum + cnt/2) / cnt = (80 + 1) / 3 = 27.
            Expect(got[8] == 27 && got[9] == 0, $"the 2x2 reduction gave ({got[8]}, {got[9]}), not (27, 0)");
            NativeMemory.Free(got);
        }

        // The same pairs, RLE: a control byte's low seven bits are COUNT-1, its top bit means "repeat the
        // next byte". Four literals, a one-run, two literals, a one-run.
        byte[] packed = Plt(2, 2, 10, true, 0x03, 10, 0, 20, 1, 0x80, 30, 0x01, 0, 40, 0x80, 0);
        var dst = new byte[8];
        Expect(PltImage.Unrle(packed.AsSpan(PltImage.HeaderBytes), dst, out string? rw), $"the RLE stream was refused: {rw}");
        Expect(dst[0] == 10 && dst[1] == 0 && dst[2] == 20 && dst[3] == 1 && dst[4] == 30
            && dst[5] == 0 && dst[6] == 40 && dst[7] == 0, "the RLE stream decoded to the wrong pairs");
        // a repeat longer than one, and a run the output bound cuts short
        var five = new byte[5];
        Expect(PltImage.Unrle(new byte[] { 0x82, 9, 0x01, 1, 2 }, five, out _)
            && five[0] == 9 && five[1] == 9 && five[2] == 9 && five[3] == 1 && five[4] == 2,
            "a three-run followed by two literals did not decode -- the engine's runs straddle a pixel");
        var two = new byte[2];
        Expect(PltImage.Unrle(new byte[] { 0x8f, 7 }, two, out _) && two[0] == 7 && two[1] == 7,
            "a run past the output bound was not clipped");
        Expect(!PltImage.Unrle(new byte[] { 0x7f }, new byte[8], out _), "a truncated RLE literal run was accepted");
        Expect(!PltImage.Unrle(new byte[] { 0x80 }, new byte[8], out _), "an RLE stream ending on a run byte was accepted");
        Expect(!PltImage.Unrle(Array.Empty<byte>(), new byte[2], out _), "an empty RLE stream was accepted");

        Expect(!PltImage.Parse(new byte[8], out _, out _, out _, out _, out _), "an 8-byte file was accepted");
        byte[] bad = (byte[])flat.Clone(); bad[0] = (byte)'X';
        Expect(!PltImage.Parse(bad, out _, out _, out _, out _, out _), "a wrong magic was accepted");
        Expect(!PltImage.Parse(Plt(0, 2, 10, false, 0, 0), out _, out _, out _, out _, out _), "a zero width was accepted");
        Expect(!PltImage.Parse(Plt(PltImage.MaxSide + 1, 2, 10, false, 0, 0), out _, out _, out _, out _, out _),
            $"a width past {PltImage.MaxSide} was accepted");
        Expect(!PltImage.Parse(Plt(2, 2, PltImage.MaxFileLayers + 1, false, 0, 0), out _, out _, out _, out _, out _),
            $"a layer count past {PltImage.MaxFileLayers} was accepted");
        Expect(!PltImage.Parse(Plt(4, 4, 10, false, 1, 2, 3, 4), out _, out _, out _, out _, out _),
            "a 4x4 header with four bytes of pairs was accepted");
        Expect(PltImage.ChainBytes(4, 4, 3) == (16 + 4 + 1) * 2, "ChainBytes does not sum the chain");
        return ok;
    }

    /// <summary>The palette arithmetic, against a composite computed by hand. A slot owns 256 rows of 256 RGBA
    /// entries (<c>AurSetPalette</c>'s <c>slot &lt;&lt; 18</c>), a scheme integer is <c>slot*256 + colour</c>,
    /// and the composite of (intensity, layer) is <c>master[rows[layer]][intensity]</c> -- which is
    /// <c>ImageDecode</c>'s <c>palette[(rows[layer] &lt;&lt; 10) + intensity*4]</c>.</summary>
    private static bool PaletteCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexRegistry.SelfCheck: {what}");
        }
        Expect(PltPalettes.Height == 1792, $"the master palette is {PltPalettes.Height} rows, not the 1792 "
            + "Material::ReplaceTexturePLT divides a scheme integer by");
        Expect(PltPalettes.RowBytes == 1024, $"a palette row is {PltPalettes.RowBytes} bytes, not the 1024 "
            + "ImageDecode's `row << 10` assumes");

        // A 256x3 palette into slot 2 -- 256 wide because ImageCopy is a flat memcpy of w*h*bpp, so only a
        // full-width palette lands on the master's row boundaries (which every shipped one is). Stored
        // bottom-up, so after AurSetPalette's ImageFlipY master row 0 of the slot is the LAST stored row.
        const int Pw = PltPalettes.Width, Ph = 3;
        var src = new byte[Pw * Ph * 4];
        for (int y = 0; y < Ph; y++)
            for (int x = 0; x < Pw; x++)
                BinaryPrimitives.WriteUInt32LittleEndian(src.AsSpan((y * Pw + x) * 4), 0x01000000u | (uint)(y * 16 + x));
        var master = new byte[PltPalettes.Height * PltPalettes.RowBytes];
        PltPalettes.Compose(master, 2, src, Pw, Ph);
        int slotBase = 2 * PltPalettes.RowsPerSlot;
        Expect(BinaryPrimitives.ReadUInt32LittleEndian(master.AsSpan((slotBase + 0) * PltPalettes.RowBytes)) == 0x01000020u,
            "master row 0 of slot 2 is not the palette's LAST stored row (the ImageFlipY is missing or doubled)");
        Expect(BinaryPrimitives.ReadUInt32LittleEndian(master.AsSpan((slotBase + 2) * PltPalettes.RowBytes + 4)) == 0x01000001u,
            "master row 2, entry 1 of slot 2 is not the palette's first stored row, second column");
        // ...and a shorter re-SetPalette must not leave the taller one's rows behind.
        PltPalettes.Compose(master, 2, src, Pw, 1);
        Expect(BinaryPrimitives.ReadUInt32LittleEndian(master.AsSpan((slotBase + 1) * PltPalettes.RowBytes)) == 0,
            "a re-SetPalette with fewer rows left the previous palette's rows in the slot");
        PltPalettes.Compose(master, 2, src, Pw, Ph);
        Expect(BinaryPrimitives.ReadUInt32LittleEndian(master.AsSpan((slotBase + 1) * PltPalettes.RowBytes)) != 0,
            "the middle row did not land");
        Expect(BinaryPrimitives.ReadUInt32LittleEndian(master.AsSpan((slotBase + 3) * PltPalettes.RowBytes)) == 0,
            "a row past the palette's height is not zero (vanilla leaves it uninitialised; Alloy must not)");

        // The resolve: layer 1 names slot 2's row 2, intensity 1 -> the hand-computed entry above.
        var rows = new ushort[SceneDb.PltLayers];
        rows[1] = (ushort)(slotBase + 2);
        Expect(PltImage.Resolve(master, rows, 1, 1) == 0x01000001u,
            "the CPU resolve does not reproduce master[rows[layer]][intensity]");
        Expect(PltImage.Resolve(master, rows, 1, 9) == 0, "a layer with no row resolved non-zero");
        // RasterReader.DecodePlt is the engine's own arithmetic; the two must agree bit for bit.
        var pairs = new byte[] { 1, 1 };
        var outp = new uint[1];
        var intRows = new int[SceneDb.PltLayers];
        for (int l = 0; l < intRows.Length; l++) intRows[l] = rows[l];
        RasterReader.DecodePlt(pairs, master, intRows, outp);
        Expect(outp[0] == PltImage.Resolve(master, rows, 1, 1),
            "PltImage.Resolve and RasterReader.DecodePlt (ImageDecode's own arithmetic) disagree");
        return ok;
    }

    /// <summary>The registry: dedup on identity, the anagram families the engine's own hash cannot tell
    /// apart, refcounting, arrival marking the dependent part records, and the missing-texture state.</summary>
    private static bool RegistryCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexRegistry.SelfCheck: {what}");
        }
        // The check drives the real table, so its tallies must not reach the period line: a deliberate
        // Fail() reported as "2 FAILED (white stand-in)" in a live session is a counter that lies.
        (long sv_acq, long sv_hits, long sv_up, long sv_fail, long sv_evict, long sv_marks, long sv_full) =
            (_acquires, _hits, _uploads, _failed, _evicted, _marks, _full);
        long sv_cov = _covUnknown;
        long sv_depOverflow = _depOverflow;
        var sv_loud = new List<string>(_loudOnce);
        // Snapshot the whole Rust state machine plus the C# mirror arrays before the check runs.
        IntPtr sv_tbl;
        int sv_high;
        uint[] sv_gen;
        TexState[] sv_state;
        uint[] sv_name;
        ulong[] sv_handle;
        bool[] sv_preview;
        string?[] sv_resref;
        int[] sv_depHead;
        int[] sv_depPart;
        int[] sv_depNext;
        int sv_depFree, sv_depUsed;
        List<ulong> sv_depSeen;
        int sv_mints = (int)_mints;
        lock (_lock)
        {
            sv_tbl = cxrs_tex_table_clone(_tbl);
            sv_high = cxrs_tex_high(_tbl);
            sv_gen = (uint[])_gen.Clone();
            sv_state = (TexState[])_state.Clone();
            sv_name = (uint[])_name.Clone();
            sv_handle = (ulong[])_handle.Clone();
            sv_preview = (bool[])_preview.Clone();
            sv_resref = (string?[])_resref.Clone();
            sv_depHead = (int[])_depHead.Clone();
            sv_depPart = (int[])_depDedup.Part.Clone();
            sv_depNext = (int[])_depDedup.Next.Clone();
            sv_depFree = _depDedup.Free;
            sv_depUsed = _depDedup.Used;
            sv_depSeen = new List<ulong>(_depDedup.Seen);
        }
        var sv_grave = new List<uint>(_graveyard);
        var sv_dying = new List<ulong>(_dyingHandles);
        long sv_dropped = _handlesDropped;

        Expect(KeyOf("tex_core_0145_d", 0) != KeyOf("tex_core_0154_d", 0),
            "an anagram pair shares a key -- the engine's AurTextureCalculateHashID collision is back");
        Expect(KeyOf("TEX_CORE_0145_D", 0) == KeyOf("tex_core_0145_d", 0),
            "the key is case-sensitive, which AurTextureFind's strcasecmp is not");
        Expect(KeyOf("a", 1) != KeyOf("a", 0), "the atlas cell is not in the key");

        // The resref fold, which a signed `c - 'A' < 26` gets wrong for EVERY DIGIT: it made the live run's
        // resource lookups miss on "pmh0_head005" -> "pmhP_headPPU", and every body-part PLT is numbered.
        Span<byte> rr = stackalloc byte[ShaderResource.ResRefBytes + 1];
        ResRef("PMH0_Head005", rr);
        Expect(System.Text.Encoding.ASCII.GetString(rr[..12]) == "pmh0_head005",
            $"the resref fold gave \"{System.Text.Encoding.ASCII.GetString(rr[..12])}\", not \"pmh0_head005\"");
        Expect(rr[12] == 0 && rr[ShaderResource.ResRefBytes] == 0, "the resref is not null-padded");
        ResRef("a-very-long-resref-name-past-the-limit", rr);
        Expect(rr[ShaderResource.ResRefBytes] == 0, "an over-long resref overran the CResRef buffer");

        // Drive the table with no engine and no GL: Acquire would reach the resource manager, so the slots
        // are made by hand through the same paths the loader uses.
        int save = Watermark;
        TexId a = Insert("cx_selfcheck_a", TexKind.Plain);
        TexId b = Insert("cx_selfcheck_a", TexKind.Plain);
        Expect(a.Index == b.Index && cxrs_tex_slot_refs(_tbl, a.Index) == 2, "two acquires of one resref are not one slot with two references");
        TexId c = Insert("cx_selfcheck_b", TexKind.Plt);
        Expect(c.Index != a.Index, "two different resrefs share a slot");
        // One resref is one slot whatever kind is ASKED: the kind is a property of the resource, resolved at
        // the locate step, and keying on the asking made Acquire(n) and Acquire(n, Plt) two uploads of one
        // file (review r1 finding 13).
        TexId aPlt = Insert("cx_selfcheck_a", TexKind.Plt);
        Expect(aPlt.Index == a.Index, "asking for the same resref as a PLT made a second slot");
        Release(aPlt);

        // Real part records: a dependent that is not a live part is refused and counted, so the check cannot
        // use made-up indices.
        int p1 = SceneDb.Parts.Alloc().Index, p2 = SceneDb.Parts.Alloc().Index;
        int p3 = SceneDb.Parts.Alloc().Index, p4 = SceneDb.Parts.Alloc().Index;
        SceneDb.Parts.TakeDirty();
        AddDependent(a, p1);
        AddDependent(a, p2);
        AddDependent(c, p3);
        long refusedBefore = _depRefused;
        // Pre-claim the cause so the DELIBERATE refusal below does not print a line that reads, in a live
        // cx.log, as a caller handing out bad part indices. The cause set is restored at the end either way.
        LoudOnce("deppart");
        AddDependent(a, SceneDb.MaxParts + 7);
        Expect(_depRefused == refusedBefore + 1, "a part index past the table was accepted as a dependent");
        Land(a, 0xBEEF, 4096, 0);
        Expect(SceneDb.Parts.DirtyCount == 2, $"arrival marked {SceneDb.Parts.DirtyCount} part records, not 2");
        Expect((SceneDb.Parts.DirtyAt(p1) & Dirty.Texture) != 0 && (SceneDb.Parts.DirtyAt(p2) & Dirty.Texture) != 0,
            "arrival did not mark both dependent parts Dirty.Texture");
        Expect((SceneDb.Parts.DirtyAt(p3) & Dirty.Texture) == 0, "arrival marked another texture's dependent");
        Expect(TryResident(a, out uint name, out _) && name == 0xBEEF, "a landed texture is not resident");
        Expect(Coverage(c) == TexCoverage.Unknown, "a slot still loading claims a coverage verdict");
        Land(b, 0xFEED, 1024, 0, TexCoverage.Cutout);   // b shares a's slot, which already landed: refused
        Expect(Coverage(a) == TexCoverage.Unknown,
            "a second Land overwrote the slot's coverage -- the first upload is the one that counts");
        AddDependent(a, p4);
        Expect(SceneDb.Parts.DirtyCount == 2, "a dependent was recorded on a RESIDENT slot (the list must be closed)");

        SceneDb.Parts.TakeDirty();
        LoadFailedOnce(ResrefOf(c));   // ...and the deliberate failure below
        Fail(c.Index, "the self-check says so");
        Expect(StateOf(c) == TexState.Failed, "a failed load is not in the Failed state");
        Expect(!TryResident(c, out _, out _), "a failed load answers resident");
        Expect(SceneDb.Parts.DirtyCount == 1 && (SceneDb.Parts.DirtyAt(p3) & Dirty.Texture) != 0,
            "a failure did not tell its dependent part -- the white stand-in would never be replaced");
        SceneDb.Parts.TakeDirty();
        SceneDb.Parts.Free(SceneDb.Parts.IdAt(p1)); SceneDb.Parts.Free(SceneDb.Parts.IdAt(p2));
        SceneDb.Parts.Free(SceneDb.Parts.IdAt(p3)); SceneDb.Parts.Free(SceneDb.Parts.IdAt(p4));
        SceneDb.Parts.TakeDirty();

        Release(a);
        Expect(StateOf(a) == TexState.Resident, "the first release of two dropped the slot out of Resident");
        int invIdle0 = InvalidateSerial;
        Release(a);
        Expect(StateOf(a) == TexState.Idle, "the last release did not leave the slot Idle (ADR 0023)");
        Expect(InvalidateSerial == invIdle0, "a refcount-0 idle transition moved InvalidateSerial -- unrelated static batch caches would bust");
        TexId again = Insert("cx_selfcheck_a", TexKind.Plain);
        Expect(again.Index == a.Index && StateOf(again) == TexState.Resident,
            "an idle slot was not handed back warm -- ADR 0023's second sight costs nothing");
        Release(again);
        Release(b);

        // The Release-during-a-load race (review r1 finding 5): a slot released while its load is in flight
        // goes Idle with no name, and re-acquiring it has to re-OFFER it. Before the fix it was set back to
        // Loading and never offered again -- white for ever, with nothing logged.
        TexId d = Insert("cx_selfcheck_c", TexKind.Auto);
        Expect(cxrs_tex_get_pend(_tbl, d.Index) == PendNone, "the hand-built slot should not claim to be in flight");
        cxrs_tex_set_pend(_tbl, d.Index, PendFlight);       // pretend the worker has it
        Release(d);
        Expect(StateOf(d) == TexState.Idle && _name[d.Index] == 0,
            "a release during a load did not leave the slot idle-with-no-name");
        TexId d2 = Alloc("cx_selfcheck_c", TexKind.Auto, 0, out bool offer2);
        Expect(d2.Index == d.Index, "re-acquiring the released slot did not find it");
        Expect(!offer2, "a slot still IN FLIGHT was offered a second time");
        cxrs_tex_set_pend(_tbl, d.Index, PendNone);         // the job came back and settled nothing
        TexId d3 = Alloc("cx_selfcheck_c", TexKind.Auto, 0, out bool offer3);
        Expect(d3.Index == d.Index && offer3 && StateOf(d3) == TexState.Loading,
            "a nameless, idle, not-in-flight slot was not re-offered -- that is the forever-white bug");
        Release(d3); Release(d2);

        // the module edge: a held slot leaves the index, so the next module's acquire of the same name reads afresh,
        // and the held one retires at its last release instead of idling with the previous module's pixels
        TexId m1 = Insert("cx_selfcheck_m", TexKind.Auto);
        Detach(m1.Index);
        TexId m2 = Alloc("cx_selfcheck_m", TexKind.Auto, 0, out bool offerM);
        Expect(m2.Index != m1.Index && offerM, "a slot detached at the module edge still answered an acquire of its name");
        Release(m1);
        Expect(!Valid(m1), "a detached slot idled at its last release instead of retiring");
        Release(m2);

        // The dying-handle funnel. A DB record copies a slot's bindless handle at staging and holds it across
        // frames, so a drop the records never hear about is a non-resident handle under a live draw -- garbage
        // on NVIDIA, a GPU page fault on radeonsi. Every drop goes through DropHandle, so the queue is checked
        // on the two edges that reach it: a last release to idle, and a retire.
        const ulong fakeIdle = 0xC0FFEE01u, fakeRetire = 0xC0FFEE02u;   // not-an-offset: stand-in handle values, never dereferenced
        int dyingBefore = _dyingHandles.Count;
        TexId h1 = Insert("cx_selfcheck_h1", TexKind.Plain);
        _handle[h1.Index] = fakeIdle;
        cxrs_tex_set_handle_flag_for_check(_tbl, h1.Index, 1);
        Release(h1);
        Expect(_dyingHandles.Count == dyingBefore + 1 && _handle[h1.Index] == 0,
            "a last release did not queue its bindless handle -- every record still holding it samples a dead one");
        TexId h2 = Insert("cx_selfcheck_h2", TexKind.Plain);
        _handle[h2.Index] = fakeRetire;
        cxrs_tex_set_handle_flag_for_check(_tbl, h2.Index, 1);
        Retire(h2.Index);
        Expect(_dyingHandles.Count == dyingBefore + 2, "a retire did not queue its bindless handle");
        Expect(_dyingHandles.Contains(fakeIdle) && _dyingHandles.Contains(fakeRetire),
            "the queue holds something other than the two handles that died");
        long droppedBefore = _handlesDropped;
        ZeroDyingHandles();
        Expect(_dyingHandles.Count == 0 && _handlesDropped == droppedBefore + dyingBefore + 2,
            $"the bracket's drain left {_dyingHandles.Count} queued and counted "
          + $"{_handlesDropped - droppedBefore} drops -- the records keep the dead handles until it empties");

        // CX-188: every edge that can change what a record samples moves TableSerial. The renderer stamps it
        // per slot and skips re-resolving a part's textures while it holds still, so a missing bump IS a
        // record left sampling a dead handle -- which is why this asserts the bump on each edge rather than
        // trusting the writers to remember.
        int serial0 = TableSerial;
        int inv0 = InvalidateSerial;
        TexId t1 = Insert("cx_selfcheck_t", TexKind.Plain);
        Expect(TableSerial != serial0, "an acquire did not move TableSerial");
        Expect(InvalidateSerial == inv0, "a fresh acquire moved InvalidateSerial -- unrelated settled records would re-resolve");
        // CX-188: and the memo's FINALITY predicate, on the three states that reach it. A loading slot is
        // not final -- its arrival is what the memo waits for -- and getting that backwards freezes the white
        // stand-in on every part waiting for a texture; a null id and a failed load ARE final, and getting
        // THAT backwards re-resolves every texture-less part every frame for ever.
        Expect(Final(default), "a null texture id is not final, so a part with no diffuse re-resolves for ever");
        Expect(!Final(t1), "a LOADING slot is final, so its arrival would never repair the record");
        serial0 = TableSerial;
        inv0 = InvalidateSerial;
        Land(t1, 4242u, 16, cov: TexCoverage.Opaque);
        Expect(TableSerial != serial0, "an arrival did not move TableSerial");
        Expect(InvalidateSerial == inv0, "a streaming arrival moved InvalidateSerial -- every settled static batch would bust");
        Expect(!Final(t1), "a RESIDENT slot is final -- only a null id and a failed load are");
        serial0 = TableSerial;
        inv0 = InvalidateSerial;
        _handle[t1.Index] = 0xC0FFEE03u;   // not-an-offset: a stand-in handle value, never dereferenced
        cxrs_tex_set_handle_flag_for_check(_tbl, t1.Index, 1);
        DropHandle(t1.Index);
        Expect(TableSerial != serial0, "a dropped handle did not move TableSerial");
        Expect(InvalidateSerial != inv0, "a dropped handle did not move InvalidateSerial");
        serial0 = TableSerial;
        inv0 = InvalidateSerial;
        Fail(t1.Index, "the self-check's own failure");
        Expect(TableSerial != serial0, "a failed load did not move TableSerial");
        Expect(InvalidateSerial == inv0, "a streaming failure moved InvalidateSerial");
        Expect(Final(t1), "a FAILED slot is not final, so every part on it re-resolves for ever");
        serial0 = TableSerial;
        inv0 = InvalidateSerial;
        Retire(t1.Index);
        Expect(TableSerial != serial0, "a retire did not move TableSerial");
        Expect(InvalidateSerial != inv0, "a retire did not move InvalidateSerial");
        // A `.txi` word the table cannot see moves the serial through the table, so the table's own next transition
        // shows a serial nobody has seen yet. A bump kept only in the C# copy was repeated by the next one, and a
        // reader that stamped the bumped value read "unchanged" across a real change.
        TexId t2 = Insert("cx_selfcheck_txi_serial", TexKind.Plain);
        int stampTxi = TableSerial;
        TxiForCheck(t2, "blending punchthrough\r\n");
        int afterTxi = TableSerial;
        Expect(afterTxi != stampTxi, "a .txi blend change did not move TableSerial");
        Expect(afterTxi == cxrs_tex_table_serial(_tbl),
            $"TableSerial reads {afterTxi} after a .txi change but the table holds {cxrs_tex_table_serial(_tbl)}");
        Land(t2, 4243u, 16, cov: TexCoverage.Opaque);
        Expect(TableSerial != stampTxi && TableSerial != afterTxi,
            $"an arrival after a .txi change showed serial {TableSerial} again (shown since stamp {stampTxi}: {afterTxi})");
        Retire(t2.Index);

        // Streaming shadow mask watches: an opaque arrival causes zero shadow invalidation, while cutout and
        // anyArrival (blended/faded/coverage/content) arrivals report ONLY the changed TexId without tripping
        // explicit TakeMaskLanded (which drives blanket ShadowInvalidate).
        var streamMoved = new List<TexId>();
        TakeStreamMaskChanged(streamMoved);
        TakeMaskLanded();
        TexId smOpaque = Insert("cx_selfcheck_sm_opaque", TexKind.Plain);
        WatchStreamMask(smOpaque, anyArrival: false);
        Land(smOpaque, 0xB1u, 16, cov: TexCoverage.Opaque);
        Expect(!TakeMaskLanded() && !TakeStreamMaskChanged(streamMoved),
            "an opaque streaming arrival triggered shadow mask invalidation");
        // Already-resident slot must not re-arm a stream mask watch.
        WatchStreamMask(smOpaque, anyArrival: true);
        Expect(_streamMask.Watch[smOpaque.Index] == 0, "an already-resident texture armed a stream mask watch");
        TexId smCutout = Insert("cx_selfcheck_sm_cutout", TexKind.Plain);
        WatchStreamMask(smCutout, anyArrival: false);
        Land(smCutout, 0xB2u, 16, cov: TexCoverage.Cutout);
        Expect(!TakeMaskLanded() && TakeStreamMaskChanged(streamMoved) && streamMoved.Count == 1 && streamMoved[0] == smCutout,
            "a cutout streaming arrival did not route through localized stream mask notification");
        TexId smBlend = Insert("cx_selfcheck_sm_blend", TexKind.Plain);
        WatchStreamMask(smBlend, anyArrival: true);
        Land(smBlend, 0xB3u, 16, cov: TexCoverage.Opaque);
        Expect(!TakeMaskLanded() && TakeStreamMaskChanged(streamMoved) && streamMoved.Count == 1 && streamMoved[0] == smBlend,
            "an anyArrival streaming watch did not notify on opaque arrival");
        Retire(smOpaque.Index);
        Retire(smCutout.Index);
        Retire(smBlend.Index);
        TakeStreamMaskChanged(streamMoved);

        // Progressive streaming: a preview draws while the slot keeps LOADING, so the part waiting on it is told
        // twice -- once for the preview, once for the full chain that replaces it.
        long svPreviews = _previews;
        TexId pv = Insert("cx_selfcheck_pv", TexKind.Plain);
        int pp = SceneDb.Parts.Alloc().Index;
        SceneDb.Parts.TakeDirty();
        AddDependent(pv, pp);
        int graveBefore = _graveyard.Count;
        LandPreview(pv, 0xA1u, 0, TexCoverage.Cutout);
        Expect(TryDrawable(pv, out uint pn, out _) && pn == 0xA1u && StateOf(pv) == TexState.Loading,
            "a preview did not draw while its slot kept loading");
        Expect(!TryResident(pv, out _, out _) && !Resident(pv),
            "a preview answered RESIDENT -- a consumer that keeps the name (a font atlas) would hold one that dies");
        Expect((SceneDb.Parts.DirtyAt(pp) & Dirty.Texture) != 0, "a preview did not tell the part waiting on it");
        Expect(Coverage(pv) == TexCoverage.Cutout, "the preview's coverage verdict was not taken -- a leaf draws as a quad");
        Expect(!Final(pv), "a previewed slot reads final, so the full chain would never reach its records");
        SceneDb.Parts.TakeDirty();
        AddDependent(pv, pp);
        Land(pv, 0xA2u, 64, 0);
        Expect(TryResident(pv, out pn, out _) && pn == 0xA2u && StateOf(pv) == TexState.Resident && !_preview[pv.Index],
            "the full chain did not replace the preview");
        Expect(_graveyard.Count == graveBefore + 1, "the preview's name was not retired");
        Expect((SceneDb.Parts.DirtyAt(pp) & Dirty.Texture) != 0, "the full chain did not reach a part drawing the preview");
        SceneDb.Parts.TakeDirty();
        SceneDb.Parts.Free(SceneDb.Parts.IdAt(pp));
        SceneDb.Parts.TakeDirty();
        Retire(pv.Index);
        _previews = svPreviews;
        // ...and the tail starts at the first level within PreviewSide, past exactly the bytes above it.
        Expect(TailLevel(256, 128, 4, out int tl, out int tw, out int th, out long tskip) && tl == 2 && tw == 64 && th == 32
               && tskip == DdsReader.LevelSize(256, 128, 4) + DdsReader.LevelSize(128, 64, 4),
            $"a 256x128 chain's preview starts at level {tl} ({tw}x{th}, {tskip} bytes in)");
        Expect(!TailLevel(64, 64, 4, out _, out _, out _, out _), "a texture already within PreviewSide asked for a preview");
        // A single-mip DDS (an 8x4 DXT1, the DDS spec's header laid out by hand) uploads one level, not the padded chain.
        byte[] one = new byte[128 + 16];
        "DDS "u8.CopyTo(one);
        BinaryPrimitives.WriteUInt32LittleEndian(one.AsSpan(12), 4);
        BinaryPrimitives.WriteUInt32LittleEndian(one.AsSpan(16), 8);
        "DXT1"u8.CopyTo(one.AsSpan(84));
        var dj = new Job { Kind = TexKind.Plain };
        Decode(dj, one);
        Expect(dj.Compressed && dj.Levels == 1, $"a one-level DDS was given {dj.Levels} level(s) -- the padding is sampled");
        DdsReader.FreePrepared(dj.Data);
        // 4b: static mipped >=64px TGA transcodes to BC1 (opaque) / BC3 (alpha) on worker while keeping coverage exact.
        bool bcnBoot = Renderer.Bcn.Boot;
        try
        {
            Renderer.Bcn.Boot = true;
            var opaquePx = new Rgba8[64 * 64];
            Array.Fill(opaquePx, new Rgba8(100, 140, 180, 255));
            byte[] tgaOpaque = Tga(opaquePx, 64, 64);
            var jOpaque = new Job { Kind = TexKind.Plain, Resref = "cx_test_wall", Mip = true, Loc = new TexLoadRead.TexLocation(TexLoadRead.KindLoose, 0, "", 0, -1, tgaOpaque.Length, false, TgaResType) };
            Decode(jOpaque, tgaOpaque);
            Expect(jOpaque.Why == null && jOpaque.Compressed && jOpaque.NativeCompressed && jOpaque.GlFmt == DdsReader.GlFormat(DdsReader.Fmt.Bc1)
                   && jOpaque.Channels == 3 && jOpaque.Cov == TexCoverage.Opaque && jOpaque.Levels == 7,
                $"opaque 64x64 mipped TGA did not transcode to BC1 (fmt=0x{jOpaque.GlFmt:x}, comp={jOpaque.Compressed}, cov={jOpaque.Cov})");
            if (jOpaque.Data != null) NativeMemory.Free(jOpaque.Data);

            opaquePx[0] = new Rgba8(100, 140, 180, 0);
            byte[] tgaCut = Tga(opaquePx, 64, 64);
            var jCut = new Job { Kind = TexKind.Plain, Resref = "cx_test_leaf", Mip = true, Cuts = true, Loc = new TexLoadRead.TexLocation(TexLoadRead.KindLoose, 0, "", 0, -1, tgaCut.Length, false, TgaResType) };
            Decode(jCut, tgaCut);
            Expect(jCut.Why == null && jCut.Compressed && jCut.NativeCompressed && jCut.GlFmt == DdsReader.GlFormat(DdsReader.Fmt.Bc3)
                   && jCut.Channels == 4 && jCut.Cov == TexCoverage.Cutout && jCut.Levels == 7,
                $"cutout 64x64 mipped TGA did not transcode to BC3 with Cutout coverage (fmt=0x{jCut.GlFmt:x}, comp={jCut.Compressed}, cov={jCut.Cov})");
            if (jCut.Data != null) NativeMemory.Free(jCut.Data);
        }
        finally { Renderer.Bcn.Boot = bcnBoot; }

        // 4c: >1024px PBR companion DDS slices to <=1024px while diffuse stays full-res.
        Expect(SliceLevel(2048, 2048, 4, CompanionMaxSide, out int capLvl, out int capW, out int capH, out long capSkip)
               && capLvl == 1 && capW == 1024 && capH == 1024 && capSkip == DdsReader.LevelSize(2048, 2048, 4),
            $"2048x2048 companion slice math gave lvl={capLvl} {capW}x{capH} skip={capSkip}");
        Expect(!SliceLevel(1024, 1024, 4, CompanionMaxSide, out _, out _, out _, out _),
            "1024x1024 companion map should not be sliced");

        ok &= RuntimeOverrideCheck(log);
        ok &= DeviceLossCheck(log);
        ok &= SamplerOverrideCheck(log);
        ok &= DependentDedupAndRemintCheck(log);
        ok &= BusyRetryAndWorkerTxiCheck(log);
        ok &= SyncAndUrgentCheck(log);
        ok &= IdleAnimationCheck(log);
        ok &= RecycleDropsManagedBuffersCheck(log);

        // a handle to an evicted slot resolves to nothing: the whole reason no holder needs a death notice
        Retire(a.Index);
        Expect(!Valid(a) && !Valid(b) && !TryResident(a, out _, out _),
            "a handle to an evicted slot still resolves -- the generation did not move on");
        int endHigh = Watermark;
        for (int i = save; i < endHigh; i++) if (_state[i] != TexState.Free) Retire(i);

        // Restore the cloned Rust table and C# mirror arrays.
        lock (_lock)
        {
            cxrs_tex_table_restore(_tbl, sv_tbl);
            cxrs_tex_table_free(sv_tbl);
            sv_gen.CopyTo(_gen, 0);
            sv_state.CopyTo(_state, 0);
            sv_name.CopyTo(_name, 0);
            sv_handle.CopyTo(_handle, 0);
            sv_preview.CopyTo(_preview, 0);
            sv_resref.CopyTo(_resref, 0);
            sv_depHead.CopyTo(_depHead, 0);
            _depDedup.Part = sv_depPart;
            _depDedup.Next = sv_depNext;
            _depDedup.Free = sv_depFree;
            _depDedup.Used = sv_depUsed;
            _depDedup.Seen.Clear();
            foreach (ulong k in sv_depSeen) _depDedup.Seen.Add(k);
            SyncTableLocked();
        }
        _mints = sv_mints;
        _graveyard.Clear();
        foreach (uint n in sv_grave) _graveyard.Enqueue(n);
        // The check's own retires must not leave a dying handle for the next bracket to hunt through the
        // record table for. Headless they are all 0 and never queued; restore anyway, for the GL session.
        _dyingHandles.Clear();
        foreach (ulong v in sv_dying) _dyingHandles.Enqueue(v);
        _handlesDropped = sv_dropped;
        for (int i = sv_high; i < MaxSlots && _resref[i] != null; i++) _resref[i] = null;
        (_acquires, _hits, _uploads, _failed, _evicted, _marks, _full) =
            (sv_acq, sv_hits, sv_up, sv_fail, sv_evict, sv_marks, sv_full);
        _covUnknown = sv_cov;
        _depOverflow = sv_depOverflow;
        _loudOnce.Clear();
        foreach (string cause in sv_loud) _loudOnce.Add(cause);
        return ok;
    }

    /// <summary>A slot made without the resource manager: the REAL allocator, with the offer dropped. A hand
    /// copy of <see cref="Acquire"/> is a check of a second implementation (review r1 finding 19).</summary>
    private static TexId Insert(string resref, TexKind kind) => Alloc(resref, kind, 0, out _);

    /// <summary>A server's texture override reloads the slots that name it in place, and a reload read before the
    /// override never lands on the replacement.</summary>
    private static bool RuntimeOverrideCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.RuntimeOverride.SelfCheck");
        const string source = "cx_reset_floor";
        TexId floor = Insert(source, TexKind.Auto);
        TexId idleCell = Alloc(source, TexKind.Auto, 1, out _);
        TexId alias = Insert("cx_reset_other", TexKind.Plain);
        Land(floor, 10, 64, cov: TexCoverage.Opaque);
        Land(idleCell, 11, 64);
        Land(alias, 12, 64);
        Release(idleCell);
        var waiting = _waiting.ToArray();
        long resident = cxrs_tex_resident_bytes(_tbl), idle = cxrs_tex_idle_bytes(_tbl);
        uint oldRevision = cxrs_tex_slot_revision(_tbl, floor.Index);
        var late = new Landed(floor, oldRevision, 40, 41, 64, TexCoverage.Opaque, null, false, null);
        QueueReset("CX_RESET_FLOOR");
        QueueReset(source);
        ApplyResets();
        check.Expect(Valid(floor) && !TryDrawable(floor, out _, out _) && Coverage(floor) == TexCoverage.Unknown,
                     "a live floor still draws its old image, or its material lost its TexId");
        check.Expect(!Valid(idleCell) && cxrs_tex_idle_bytes(_tbl) == idle - 64 && cxrs_tex_resident_bytes(_tbl) == resident - 64,
                     "the idle atlas cell or its bytes survived the source reset");
        check.Expect(TryResident(alias, out uint other, out _) && other == 12,
                     "a different source lost its image in the same reset");
        check.Expect(_waiting.Count == waiting.Length + 1, "repeated resets queued more than one reload");
        FileArrival(late);
        FileArrival(late with { Why = "obsolete failure", Name = 0, Handle = 0 });
        check.Expect(StateOf(floor) == TexState.Loading && !TryDrawable(floor, out _, out _)
                     && _graveyard.Contains(40) && _dyingHandles.Contains(41),
                     "a stale upload or failure took over the slot, or its GPU allocation leaked");
        FileArrival(late with { Revision = cxrs_tex_slot_revision(_tbl, floor.Index), Name = 20, Handle = 0, Cov = TexCoverage.Cutout });
        check.Expect(TryResident(floor, out uint replacement, out _) && replacement == 20
                     && Coverage(floor) == TexCoverage.Cutout, "the original TexId did not draw the replacement");
        QueueReset(source);
        ApplyResets();
        Release(floor);
        FileArrival(late with { Revision = cxrs_tex_slot_revision(_tbl, floor.Index), Why = "missing replacement", Name = 0, Handle = 0 });
        check.Expect(!Valid(floor) && cxrs_tex_idle_head(_tbl) != floor.Index && cxrs_tex_idle_tail(_tbl) != floor.Index,
                     "a failed reload left an unreferenced texture in the idle list");
        _waiting.Clear();
        foreach (int slot in waiting) _waiting.Enqueue(slot);
        if (Valid(floor)) Retire(floor.Index);
        Retire(alias.Index);
        if (Valid(idleCell)) Retire(idleCell.Index);
        log.Info(check.Ok ? "TexRegistry.RuntimeOverride.SelfCheck: passed" : "TexRegistry.RuntimeOverride.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A device lost between an upload's result being published and <see cref="Tick"/> filing it: the result's
    /// image went with the device, so the slot waits for its reload and draws that one. The names are the oracle.</summary>
    private static bool DeviceLossCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.DeviceLoss.SelfCheck");
        int[] waiting = _waiting.ToArray();
        Landed[] landed;
        lock (_gate) landed = _landed.ToArray();
        TexId full = Insert("cx_loss_full", TexKind.Plain), tail = Insert("cx_loss_tail", TexKind.Plain), missing = Insert("cx_loss_miss", TexKind.Plain);
        uint revision = cxrs_tex_slot_revision(_tbl, full.Index);
        var dead = new Landed(full, revision, 40, 41, 64, TexCoverage.Opaque, null, false, null);
        Publish(dead);
        Publish(dead with { Id = tail, Revision = cxrs_tex_slot_revision(_tbl, tail.Index), Name = 42, Handle = 43, Preview = true });
        Publish(dead with { Id = missing, Revision = cxrs_tex_slot_revision(_tbl, missing.Index), Name = 0, Handle = 0, Why = "the device went" });
        ContextLost();
        FileLanded();
        foreach (TexId id in (ReadOnlySpan<TexId>)[full, tail, missing])
            check.Expect(StateOf(id) == TexState.Loading && !TryDrawable(id, out _, out _) && _name[id.Index] == 0
                         && cxrs_tex_get_pend(_tbl, id.Index) == PendWaiting && _waiting.Contains(id.Index),
                         $"\"{_resref[id.Index]}\" took a result of the lost device ({StateOf(id)}, name {_name[id.Index]}) or lost its reload");
        Publish(dead with { Revision = cxrs_tex_slot_revision(_tbl, full.Index), Name = 50, Handle = 51 });
        FileLanded();
        check.Expect(TryResident(full, out uint name, out ulong handle) && name == 50 && handle == 51,
                     $"the next device's upload did not land after the loss (name {name}, handle {handle})");
        foreach (TexId id in (ReadOnlySpan<TexId>)[full, tail, missing]) if (Valid(id)) Retire(id.Index);
        _waiting.Clear();
        foreach (int slot in waiting) _waiting.Enqueue(slot);
        lock (_gate) { _landed.Clear(); foreach (Landed l in landed) _landed.Enqueue(l); }
        log.Info(check.Ok ? "TexRegistry.DeviceLoss.SelfCheck: passed" : "TexRegistry.DeviceLoss.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>An object's sampler request outlives the texture's own <c>.txi</c> read again at a reload, and a
    /// sampler copy that a reset or the last release overtook is freed rather than drawn.</summary>
    private static bool SamplerOverrideCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.SamplerOverride.SelfCheck");
        const string source = "cx_reset_sampler";
        var queued = _samplerQ.ToArray();
        var waiting = _waiting.ToArray();
        TexId t = Insert(source, TexKind.Auto);
        int i = t.Index;
        Land(t, 50, 64);
        RequestSampler(t, true, null, null);
        TxiSampler(i, "clamp 0\nmipmap 0\n");
        check.Expect(_clamp[i] && !_mipmap[i], $"the .txi overwrote the requested clamp, or lost its own mipmap word (clamp {_clamp[i]}, mipmap {_mipmap[i]})");
        QueueReset(source);
        ApplyResets();
        check.Expect(_clamp[i] && _mipmap[i], $"a reset dropped the requested clamp, or kept the old .txi's mipmap (clamp {_clamp[i]}, mipmap {_mipmap[i]})");

        Land(t, 51, 64);
        bool took = PublishClone(i, 51, 52, 53);
        check.Expect(took && _name[i] == 52 && _handle[i] == 53 && _graveyard.Contains(51),
                     "a sampler copy of a live slot did not replace its image, or the old image leaked");
        QueueReset(source);
        ApplyResets();
        bool late = PublishClone(i, 52, 54, 55);
        check.Expect(!late && _name[i] == 0 && _graveyard.Contains(54) && _dyingHandles.Contains(55),
                     "a sampler copy finished after a reset took over the reloading slot, or its copy leaked");
        Land(t, 56, 64);
        Release(t);
        bool idle = PublishClone(i, 56, 57, 58);
        check.Expect(!idle && _name[i] == 56 && _graveyard.Contains(57) && _dyingHandles.Contains(58),
                     "a sampler copy of an idle slot was drawn, or its copy leaked");

        if (Valid(t)) Retire(i);
        _samplerQ.Clear();
        foreach (int q in queued) _samplerQ.Enqueue(q);
        _waiting.Clear();
        foreach (int w in waiting) _waiting.Enqueue(w);
        log.Info(check.Ok ? "TexRegistry.SamplerOverride.SelfCheck: passed" : "TexRegistry.SamplerOverride.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Repeated <see cref="AddDependent"/> calls for the same (slot, part) record a single edge, and
    /// parts waiting on a remint-pending resident slot (<c>_handle == 0 &amp;&amp; _samplerWish</c>) are recorded
    /// and woken when <see cref="MarkDependents"/> runs.</summary>
    private static bool DependentDedupAndRemintCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.DependentDedupAndRemint.SelfCheck");
        int[] queued;
        lock (_lock) queued = _samplerQ.ToArray();
        int p = SceneDb.Parts.Alloc().Index;
        SceneDb.Parts.TakeDirty();

        long over0 = _depOverflow;
        TexId loading = Insert("cx_dep_dedup", TexKind.Plain);
        for (int k = 0; k < 100; k++) AddDependent(loading, p);
        int edges = 0;
        lock (_lock) for (int e = _depHead[loading.Index]; e >= 0; e = _depDedup.Next[e]) edges++;
        check.Expect(edges == 1 && _depOverflow == over0,
            $"duplicate dependent edges did not deduplicate (edges {edges}, overflow {_depOverflow - over0})");
        Land(loading, 0xB1u, 64);
        check.Expect(_depHead[loading.Index] == -1 && !_depDedup.Seen.Contains(DepKey(loading.Index, p))
                     && (SceneDb.Parts.DirtyAt(p) & Dirty.Texture) != 0,
            "landing did not wake deduplicated dependent part and free its edge");

        SceneDb.Parts.TakeDirty();
        TexId remint = Insert("cx_dep_remint", TexKind.Plain);
        Land(remint, 0xB2u, 64, handle: 0xC0FFEE11u);
        Release(remint);
        TexId again = Insert("cx_dep_remint", TexKind.Plain);
        check.Expect(_state[again.Index] == TexState.Resident && _handle[again.Index] == 0 && _samplerWish[again.Index],
            "re-acquiring a previously handled idle slot did not arm sampler remint");
        AddDependent(again, p);
        AddDependent(again, p);
        edges = 0;
        lock (_lock) for (int e = _depHead[again.Index]; e >= 0; e = _depDedup.Next[e]) edges++;
        check.Expect(edges == 1, $"remint-pending dependent did not record once (edges {edges})");
        lock (_lock) MarkDependents(again.Index);
        check.Expect(_depHead[again.Index] == -1 && !_depDedup.Seen.Contains(DepKey(again.Index, p))
                     && (SceneDb.Parts.DirtyAt(p) & Dirty.Texture) != 0,
            "remint completion did not mark its dependent part Dirty.Texture or free its edge");

        // Pool growth past InitialDeps (65,536 edges) during large area transitions must not lose dependents.
        TexId growA = Insert("cx_dep_grow_a", TexKind.Plain);
        TexId growB = Insert("cx_dep_grow_b", TexKind.Plain);
        long overGrow = _depOverflow;
        const int PerTex = (InitialDeps / 2) + 128;
        for (int k = 0; k < PerTex; k++)
        {
            AddDependent(growA, k);
            AddDependent(growB, k);
        }
        int edgesA = 0, edgesB = 0;
        lock (_lock)
        {
            for (int e = _depHead[growA.Index]; e >= 0; e = _depDedup.Next[e]) edgesA++;
            for (int e = _depHead[growB.Index]; e >= 0; e = _depDedup.Next[e]) edgesB++;
        }
        check.Expect(edgesA == PerTex && edgesB == PerTex && _depOverflow == overGrow && _depDedup.Part.Length > InitialDeps,
            $"dependent pool did not grow past {InitialDeps} edges cleanly (edges {edgesA}+{edgesB}, cap {_depDedup.Part.Length}, overflow {_depOverflow - overGrow})");
        lock (_lock) { FreeDeps(growA.Index); FreeDeps(growB.Index); }
        if (Valid(growA)) Retire(growA.Index);
        if (Valid(growB)) Retire(growB.Index);

        SceneDb.Parts.TakeDirty();
        SceneDb.Parts.Free(SceneDb.Parts.IdAt(p));
        SceneDb.Parts.TakeDirty();
        if (Valid(loading)) Retire(loading.Index);
        if (Valid(remint)) Retire(remint.Index);
        if (Valid(again)) Retire(again.Index);
        lock (_lock)
        {
            _samplerQ.Clear();
            foreach (int q in queued) _samplerQ.Enqueue(q);
        }
        log.Info(check.Ok ? "TexRegistry.DependentDedupAndRemint.SelfCheck: passed" : "TexRegistry.DependentDedupAndRemint.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Transient NWSync <c>SQLITE_BUSY</c> failures stay in <see cref="TexState.Loading"/> with bounded
    /// backoff instead of permanently stranding on the white stand-in, and stale worker <c>.txi</c> parses do not
    /// overwrite a reset slot's sampler or material state.</summary>
    private static bool BusyRetryAndWorkerTxiCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.BusyRetryAndWorkerTxi.SelfCheck");
        Clock stepped = Clock.Stepped();
        Clock wasClk = UseRetryClock(stepped);
        var savedBusy = _busyRetry.Pending.ToArray();
        var savedWaiting = _waiting.ToArray();
        long savedUrgPromos = _urg.UrgentPromotions;
        _busyRetry.Pending.Clear();
        TexId t = Insert("cx_busy_retry", TexKind.Plain);
        TexId permFail = Insert("cx_busy_perm_fail", TexKind.Plain);
        int i = t.Index;
        try
        {
            uint rev = cxrs_tex_slot_revision(_tbl, i);
            for (int attempt = 1; attempt <= MaxBusyRetries; attempt++)
            {
                lock (_lock) cxrs_tex_set_pend(_tbl, i, PendFlight);
                FileArrival(new Landed(t, rev, 0, 0, 0, TexCoverage.Unknown, null, false,
                                       "NWSync store was locked (SQLITE_BUSY)", Retry: true, AutoRetry: true));
                check.Expect(StateOf(t) == TexState.Loading && _busyRetry.Pending.Count == 1 && _busyRetry.Scheduled[i],
                             $"busy attempt {attempt} should keep slot Loading and queue backoff retry");

                // Overlapping duplicate busy arrival while backoff is already scheduled must NOT burn another attempt.
                FileArrival(new Landed(t, rev, 0, 0, 0, TexCoverage.Unknown, null, false,
                                       "NWSync store was locked (SQLITE_BUSY)", Retry: true, AutoRetry: true));
                check.Expect(_busyRetry.Pending.Count == 1 && _busyRetry.Attempts[i] == attempt,
                             $"duplicate busy arrival on attempt {attempt} burned an extra retry ({_busyRetry.Attempts[i]}) or queued twice ({_busyRetry.Pending.Count})");

                // Calling PromoteUrgent every frame (as DbGui.Parts does for HUD portraits) must respect backoff
                // instead of burning MaxBusyRetries in 5 frames, and mark the pending retry urgent for when due.
                long promosBefore = _urg.UrgentPromotions;
                PromoteUrgent(t);
                check.Expect(_urg.UrgentPromotions == promosBefore && !_urg.Queued[i] && _busyRetry.Urgent[i],
                             $"PromoteUrgent bypassed busy backoff on attempt {attempt} (promos {_urg.UrgentPromotions - promosBefore}, queued {_urg.Queued[i]})");

                _busyRetry.Pending.Clear();
                lock (_lock) { _busyRetry.Scheduled[i] = false; _busyRetry.Urgent[i] = false; }
            }
            lock (_lock) cxrs_tex_set_pend(_tbl, i, PendFlight);
            FileArrival(new Landed(t, rev, 0, 0, 0, TexCoverage.Unknown, null, false,
                                   "NWSync store was locked (SQLITE_BUSY)", Retry: true, AutoRetry: true));
            check.Expect(StateOf(t) == TexState.Failed && _busyRetry.Attempts[i] == 0 && !_busyRetry.Scheduled[i],
                         "exhausted busy retries should transition to Failed (retryable)");

            // Already-mounted GUI portraits never re-Acquire: PromoteUrgent must respect RetryMs, then resurrect
            // the held retryable Failed slot back to Loading (preserving refs) instead of staying invisible forever.
            int refsBefore = cxrs_tex_slot_refs(_tbl, i);
            PromoteUrgent(t);
            check.Expect(StateOf(t) == TexState.Failed,
                         "PromoteUrgent resurrected a retryable Failed slot before RetryMs elapsed");
            stepped.Step(RetryMs);
            PromoteUrgent(t);
            check.Expect(StateOf(t) == TexState.Loading && cxrs_tex_slot_refs(_tbl, i) == refsBefore,
                         $"PromoteUrgent did not resurrect a held retryable Failed GUI slot after RetryMs (state={StateOf(t)}, refs={cxrs_tex_slot_refs(_tbl, i)}/{refsBefore})");

            // Non-retryable Failed slot (genuine missing resource) stays Failed even after RetryMs.
            LoadFailedOnce("cx_busy_perm_fail");
            Fail(permFail.Index, "genuine missing resource", retry: false);
            stepped.Step(RetryMs * 2);
            PromoteUrgent(permFail);
            check.Expect(StateOf(permFail) == TexState.Failed,
                         "PromoteUrgent resurrected a non-retryable permanently Failed slot");

            // Stale worker .txi parse after an override reset must not overwrite the new revision's sampler/material.
            QueueReset("cx_busy_retry");
            ApplyResets();
            var staleJob = new Job { Slot = i, Gen = t.Gen, Revision = rev };
            ApplyWorkerTxiText(staleJob, "clamp 3\nmipmap 0\nblending additive\ndecal 1\n");
            check.Expect(!_clamp[i] && _mipmap[i] && _txiBlend[i] == 0 && !_txiDecal[i],
                         "a stale worker .txi write corrupted a reset slot's sampler or material state");
        }
        finally
        {
            _urg.UrgentPromotions = savedUrgPromos;
            _busyRetry.Attempts[i] = 0;
            _busyRetry.Scheduled[i] = false;
            _busyRetry.Urgent[i] = false;
            _busyRetry.Pending.Clear();
            foreach (BusyRetryEntry e in savedBusy) _busyRetry.Pending.Add(e);
            _waiting.Clear();
            foreach (int w in savedWaiting) _waiting.Enqueue(w);
            if (Valid(t)) Retire(i);
            if (Valid(permFail)) Retire(permFail.Index);
            UseRetryClock(wasClk);
        }
        log.Info(check.Ok ? "TexRegistry.BusyRetryAndWorkerTxi.SelfCheck: passed" : "TexRegistry.BusyRetryAndWorkerTxi.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Synchronous GUI/loadscreen loading (<see cref="EnsureResidentSync"/>) decodes and lands a full
    /// image immediately (bypassing the 64 px preview tail, applying sampler overrides, replacing any existing
    /// preview), leaves slots loading when no device is up, fails missing resources cleanly, and fences off any
    /// concurrent slow worker job or late arrival without GPU leaks or state corruption. Oracle: hand-crafted
    /// 128x128 DXT1 DDS header+chain (> <see cref="PreviewSide"/>) and explicit synthetic texture/handle IDs.</summary>
    private static bool SyncAndUrgentCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.SyncAndUrgent.SelfCheck");
        // 128x128 DXT1 with 8 mip levels (128 -> 1): larger than PreviewSide (64) so async fast-path would tail-slice.
        const int Side = 128, LevelsCount = 8;
        int chainBytes = 0;
        for (int l = 0, s = Side; l < LevelsCount; l++, s = Math.Max(1, s >> 1))
            chainBytes += DdsReader.LevelSize(s, s, 3);
        byte[] dds128 = new byte[128 + chainBytes];
        "DDS "u8.CopyTo(dds128);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(4), 124);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(8), 0x21007u); // CAPS | HEIGHT | WIDTH | PIXELFORMAT | MIPMAPCOUNT
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(12), Side);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(16), Side);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(28), LevelsCount);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(76), 32);
        BinaryPrimitives.WriteUInt32LittleEndian(dds128.AsSpan(80), 4); // DDPF_FOURCC
        "DXT1"u8.CopyTo(dds128.AsSpan(84));

        StandInRead? savedRes = ResourceStandIn;
        Func<Job, (uint Name, ulong Handle, string? Why)>? savedUp = _urg.SyncUploadStandIn;
        long savedSyncLoads = _urg.SyncLoads;
        long savedUrgentPromos = _urg.UrgentPromotions;
        long savedPreviews = _previews;
        int[] savedSamplerQ;
        lock (_lock) savedSamplerQ = _samplerQ.ToArray();
        Landed[] savedLanded;
        lock (_gate) savedLanded = _landed.ToArray();

        TexId syncSlot = default, previewSlot = default, noDevSlot = default, missSlot = default, urgPrevSlot = default;
        int uploadCalls = 0, lastW = 0, lastH = 0, lastLevels = 0;
        bool lastTail = true, lastClamp = false, lastMip = true;
        uint nextName = 0x7100u;
        ulong nextHandle = 0xC0FF7100u;

        try
        {
            ResourceStandIn = (string resref, ushort rt, out string? why) =>
            {
                why = null;
                if (rt == DdsResType && (resref.Equals("cx_sync_dds", StringComparison.OrdinalIgnoreCase)
                                      || resref.Equals("cx_sync_pv", StringComparison.OrdinalIgnoreCase)))
                    return dds128;
                return null;
            };
            _urg.SyncUploadStandIn = j =>
            {
                uploadCalls++;
                lastW = j.W; lastH = j.H; lastLevels = j.Levels;
                lastTail = j.Tail; lastClamp = j.Clamp; lastMip = j.Mip;
                return (nextName++, nextHandle++, null);
            };

            // 1. Full immediate residency on a >64px DDS with pre-requested sampler overrides (loadscreens.txi).
            syncSlot = Insert("cx_sync_dds", TexKind.Plain);
            lock (_lock) cxrs_tex_set_pend(_tbl, syncSlot.Index, PendWaiting);
            RequestSampler(syncSlot, clamp: true, nearest: null, mipmap: false);
            bool ok1 = EnsureResidentSync(syncSlot);
            check.Expect(ok1 && Resident(syncSlot) && !_preview[syncSlot.Index],
                         "EnsureResidentSync did not make the >64px DDS immediately full-resident");
            check.Expect(TryResident(syncSlot, out uint syncName, out ulong syncHandle) && syncName == 0x7100u && syncHandle == 0xC0FF7100u,
                         $"TryResident returned ({syncName:x}, {syncHandle:x}), expected (7100, c0ff7100)");
            check.Expect(uploadCalls == 1 && !lastTail && lastW == Side && lastH == Side && lastLevels == LevelsCount,
                         $"sync upload decoded {lastW}x{lastH} L{lastLevels} tail={lastTail}, expected full {Side}x{Side} L{LevelsCount}");
            check.Expect(lastClamp && !lastMip && !_samplerWish[syncSlot.Index],
                         "sync upload did not honor RequestSampler or left a redundant sampler clone wish");
            check.Expect(cxrs_tex_get_pend(_tbl, syncSlot.Index) == PendNone,
                         "sync load did not clear PendWaiting so _waiting would skip it");

            // 2. Concurrent slow worker job / late arrivals for the already-landed slot are safely discarded.
            uint syncRev = cxrs_tex_slot_revision(_tbl, syncSlot.Index);
            var dupWork = new Job { Slot = syncSlot.Index, Gen = syncSlot.Gen, Revision = syncRev, Resref = "cx_sync_dds" };
            Work(dupWork);
            check.Expect(dupWork.Skipped, "Work() did not short-circuit an already-resident slot before disk I/O");
            int landedBefore;
            lock (_gate) landedBefore = _landed.Count;
            var lateFailJob = new Job { Slot = syncSlot.Index, Gen = syncSlot.Gen, Revision = syncRev, Why = "late worker busy" };
            Finish(lateFailJob);
            int landedAfter;
            lock (_gate) landedAfter = _landed.Count;
            check.Expect(landedAfter == landedBefore && StateOf(syncSlot) == TexState.Resident,
                         "Finish() published a late failure for an already-resident slot");

            long failedBefore = _failed;
            FileArrival(new Landed(syncSlot, syncRev, 0x7999u, 0xC0FF7999u, 1024, TexCoverage.Opaque, null, false, null));
            FileArrival(new Landed(syncSlot, syncRev, 0x799Au, 0xC0FF799Au, 0, TexCoverage.Opaque, null, false, null, Preview: true));
            FileArrival(new Landed(syncSlot, syncRev, 0, 0, 0, TexCoverage.Unknown, null, false, "late error", Retry: true));
            check.Expect(StateOf(syncSlot) == TexState.Resident && _name[syncSlot.Index] == syncName && _failed == failedBefore,
                         "late arrivals corrupted an already sync-landed slot or incremented _failed");
            check.Expect(_graveyard.Contains(0x7999u) && _graveyard.Contains(0x799Au)
                         && _dyingHandles.Contains(0xC0FF7999u) && _dyingHandles.Contains(0xC0FF799Au),
                         "late duplicate arrival GPU names or handles leaked instead of retiring");

            // 3. Replacing an already-landed 64px preview via EnsureResidentSync retires the preview cleanly.
            previewSlot = Insert("cx_sync_pv", TexKind.Plain);
            LandPreview(previewSlot, 0x7200u, 0xC0FF7200u, TexCoverage.Opaque);
            check.Expect(!Resident(previewSlot) && _preview[previewSlot.Index],
                         "preview precondition failed");
            bool ok3 = EnsureResidentSync(previewSlot);
            check.Expect(ok3 && Resident(previewSlot) && !_preview[previewSlot.Index]
                         && _name[previewSlot.Index] == 0x7101u
                         && _graveyard.Contains(0x7200u) && _dyingHandles.Contains(0xC0FF7200u),
                         "EnsureResidentSync did not replace an existing preview and retire its old image/handle");

            // 4. Missing resource fails cleanly without calling GPU upload, and stays cached Failed.
            LoadFailedOnce("cx_sync_missing");
            missSlot = Insert("cx_sync_missing", TexKind.Plain);
            int uploadsBeforeMiss = uploadCalls;
            bool ok4 = EnsureResidentSync(missSlot);
            check.Expect(!ok4 && StateOf(missSlot) == TexState.Failed && uploadCalls == uploadsBeforeMiss,
                         "missing resource did not fail cleanly without uploading");

            // 5. Missing Vulkan device (headless / pre-device) leaves the slot Loading rather than Failed.
            _urg.SyncUploadStandIn = null;
            noDevSlot = Insert("cx_sync_nodev", TexKind.Plain);
            // no log is no device to the mirror: on a box with a card, an earlier golden may have left the real one up
            ExtenderLog? logWas = _log;
            _log = null;
            bool ok5;
            try { ok5 = EnsureResidentSync(noDevSlot); }
            finally { _log = logWas; }
            check.Expect(!ok5 && StateOf(noDevSlot) == TexState.Loading,
                         "EnsureResidentSync failed a slot instead of leaving it Loading when no Vulkan device exists");

            // 6. Preview arrival while an urgent full job is already queued must not trigger a third Enqueue.
            urgPrevSlot = Insert("cx_urg_prev", TexKind.Plain);
            uint urgRev = cxrs_tex_slot_revision(_tbl, urgPrevSlot.Index);
            lock (_lock) { _urg.Queued[urgPrevSlot.Index] = true; cxrs_tex_set_pend(_tbl, urgPrevSlot.Index, PendFlight); }
            FileArrival(new Landed(urgPrevSlot, urgRev, 0x7300u, 0xC0FF7300u, 0, TexCoverage.Opaque, null, false, null, Preview: true));
            check.Expect(_preview[urgPrevSlot.Index] && _urg.Queued[urgPrevSlot.Index]
                         && cxrs_tex_get_pend(_tbl, urgPrevSlot.Index) == PendNone,
                         "preview arrival while urgent job was queued unexpectedly re-offered or dropped _urg.Queued");
        }
        finally
        {
            ResourceStandIn = savedRes;
            _urg.SyncUploadStandIn = savedUp;
            _urg.SyncLoads = savedSyncLoads;
            _urg.UrgentPromotions = savedUrgentPromos;
            _previews = savedPreviews;
            foreach (TexId t in (ReadOnlySpan<TexId>)[syncSlot, previewSlot, noDevSlot, missSlot, urgPrevSlot])
                if (Valid(t)) Retire(t.Index);
            lock (_lock)
            {
                _samplerQ.Clear();
                foreach (int q in savedSamplerQ) _samplerQ.Enqueue(q);
            }
            lock (_gate)
            {
                _landed.Clear();
                foreach (Landed l in savedLanded) _landed.Enqueue(l);
            }
        }
        log.Info(check.Ok ? "TexRegistry.SyncAndUrgent.SelfCheck: passed" : "TexRegistry.SyncAndUrgent.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Released (idle, zero-reference) flipbook and ripple slots pause without advancing state, allocating,
    /// or touching <see cref="VkTextures"/> (so evicted VRAM stays evicted), resume cleanly when re-acquired, and
    /// prune once retired. Oracle: explicit frame/sub-step transitions and synthetic parked mirror entries.</summary>
    private static bool IdleAnimationCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.IdleAnimation.SelfCheck");
        const uint cycName = 0x7FFF0001u, artName = 0x7FFF0002u, swName = 0x7FFF0003u;   // not-an-offset: synthetic GL texture names for self-check
        int[] savedCycling, savedRunning, savedSamplerQ;
        lock (_lock)
        {
            savedCycling = _cycling.ToArray();
            savedRunning = _artState.Running.ToArray();
            savedSamplerQ = _samplerQ.ToArray();
            _samplerQ.Clear();
        }
        long savedSteps = _cycleSteps, savedWarps = _artState.Warps;
        TexId cyc = default, art = default, sw = default;
        try
        {
            cyc = Insert("cx_idle_cycle", TexKind.Plain);
            Land(cyc, cycName, 64, handle: 0xC0FF8001u);
            var cycle = new Cycle
            {
                NumX = 2, NumY = 2, CellW = 2, CellH = 2, FullW = 4, Px = 4, Fps = 10f,
                Pixels = new byte[4 * 4 * 4], Cell = new byte[2 * 2 * 4],
            };
            lock (_lock)
            {
                _cycle[cyc.Index] = cycle;
                if (!_cycling.Contains(cyc.Index)) _cycling.Add(cyc.Index);
            }

            art = Insert("cx_idle_arturo", TexKind.Plain);
            Land(art, artName, 64, handle: 0xC0FF8002u);
            var arturo = new Arturo
            {
                W = 4, H = 4, Aw = 2, Ah = 2, Px = 4, Speed = 20f, Sub = 1, Rng = 1u,
                Cur = new float[4], Prev = new float[4], Next = new float[4],
                Src = new byte[64], Out = new byte[64],
            };
            lock (_lock)
            {
                _artState.Slots[art.Index] = arturo;
                if (!_artState.Running.Contains(art.Index)) _artState.Running.Add(art.Index);
            }

            VkTextures.ParkForCheck(cycName);
            VkTextures.ParkForCheck(artName);

            // Live resident slots advance, and touching a parked mirror never marks it Wanted for restore.
            StepCycles(0.2f);
            StepRipples(0.05f);
            check.Expect(cycle.Frame == 1 && !VkTextures.IsWantedForCheck(cycName),
                $"live flipbook stepped to frame {cycle.Frame} (wanted={VkTextures.IsWantedForCheck(cycName)}), expected frame 1 and wanted=false");
            check.Expect(arturo.Sub == 2 && !VkTextures.IsWantedForCheck(artName),
                $"live ripple stepped to sub {arturo.Sub} (wanted={VkTextures.IsWantedForCheck(artName)}), expected sub 2 and wanted=false");
            lock (_lock)
                check.Expect(LiveResidentNameLocked(cyc.Index) == cycName && LiveResidentNameLocked(art.Index) == artName,
                    "resident animated slots did not report active names");

            // Released (Idle, zero-ref) slots keep their cached name and registration, pause completely,
            // allocate zero bytes, and never resurrect parked VRAM mirrors.
            Release(cyc);
            Release(art);
            check.Expect(StateOf(cyc) == TexState.Idle && _name[cyc.Index] == cycName && cxrs_tex_slot_refs(_tbl, cyc.Index) == 0,
                "flipbook release did not leave slot idle with its cached name");
            check.Expect(StateOf(art) == TexState.Idle && _name[art.Index] == artName && cxrs_tex_slot_refs(_tbl, art.Index) == 0,
                "ripple release did not leave slot idle with its cached name");
            lock (_lock)
                check.Expect(LiveResidentNameLocked(cyc.Index) == 0 && LiveResidentNameLocked(art.Index) == 0,
                    "idle animated slots still reported active names");

            int cFrame = cycle.Frame;
            float cAcc = cycle.Acc;
            int aSub = arturo.Sub;
            float aAcc = arturo.Acc, aPhase = arturo.Phase;
            StepCycles(0.2f);
            StepRipples(0.05f);
            AllocMark idleMark = AllocMark.Start();
            StepCycles(0.2f);
            StepRipples(0.05f);
            long idleAlloc = idleMark.Delta();
            check.Expect(cycle.Frame == cFrame && cycle.Acc == cAcc,
                $"idle flipbook advanced (frame {cycle.Frame} vs {cFrame}, acc {cycle.Acc} vs {cAcc})");
            check.Expect(arturo.Sub == aSub && arturo.Acc == aAcc && arturo.Phase == aPhase,
                $"idle ripple advanced (sub {arturo.Sub} vs {aSub}, acc {arturo.Acc} vs {aAcc}, phase {arturo.Phase} vs {aPhase})");
            check.Expect(!VkTextures.IsWantedForCheck(cycName) && !VkTextures.IsWantedForCheck(artName),
                "idle animated slots marked parked VRAM mirrors wanted for restore");
            check.Expect(idleAlloc == 0, $"stepping idle animated slots allocated {idleAlloc} bytes");
            lock (_lock)
                check.Expect(_cycling.Contains(cyc.Index) && _artState.Running.Contains(art.Index),
                    "idle animated slots were dropped from their lists before retirement");

            // Re-acquiring the cached idle slots resumes both animations cleanly.
            TexId cyc2 = Insert("cx_idle_cycle", TexKind.Plain);
            TexId art2 = Insert("cx_idle_arturo", TexKind.Plain);
            check.Expect(cyc2.Index == cyc.Index && StateOf(cyc2) == TexState.Resident && cxrs_tex_slot_refs(_tbl, cyc2.Index) == 1,
                "re-acquiring idle flipbook did not restore Resident state");
            check.Expect(art2.Index == art.Index && StateOf(art2) == TexState.Resident && cxrs_tex_slot_refs(_tbl, art2.Index) == 1,
                "re-acquiring idle ripple did not restore Resident state");
            StepCycles(0.2f);
            StepRipples(0.05f);
            check.Expect(cycle.Frame == 2 && arturo.Sub == 0,
                $"re-acquired animations did not resume cleanly (cycle frame {cycle.Frame}, ripple sub {arturo.Sub})");

            // Retiring clears the controllers and prunes the slots on the next step.
            Retire(cyc2.Index);
            Retire(art2.Index);
            StepCycles(0.2f);
            StepRipples(0.05f);
            lock (_lock)
                check.Expect(_cycle[cyc2.Index] == null && !_cycling.Contains(cyc2.Index)
                          && _artState.Slots[art2.Index] == null && !_artState.Running.Contains(art2.Index),
                    "retired animated slots were not cleared and pruned");

            // ApplySamplerWishes defers idle slots without cloning or resurrecting parked mirrors, and re-acquire re-enqueues the wish.
            sw = Insert("cx_idle_sw", TexKind.Plain);
            Land(sw, swName, 64, handle: 0xC0FF8003u);
            VkTextures.ParkForCheck(swName);
            RequestSampler(sw, clamp: true, nearest: null, mipmap: null);
            Release(sw);
            ApplySamplerWishes();
            bool deferredIdle;
            lock (_lock) deferredIdle = _samplerWish[sw.Index] && _samplerQ.Count == 0;
            check.Expect(deferredIdle && !VkTextures.IsWantedForCheck(swName),
                "ApplySamplerWishes did not defer the idle slot's sampler wish without touching VkTextures");
            TexId sw2 = Insert("cx_idle_sw", TexKind.Plain);
            bool requeuedOnAcquire;
            lock (_lock) requeuedOnAcquire = sw2.Index == sw.Index && _samplerWish[sw2.Index] && _samplerQ.Contains(sw2.Index);
            check.Expect(requeuedOnAcquire,
                "re-acquiring an idle slot with a deferred sampler wish did not re-enqueue it");
        }
        finally
        {
            VkTextures.UnparkForCheck(cycName);
            VkTextures.UnparkForCheck(artName);
            VkTextures.UnparkForCheck(swName);
            if (Valid(cyc)) Retire(cyc.Index);
            if (Valid(art)) Retire(art.Index);
            if (Valid(sw)) Retire(sw.Index);
            lock (_lock)
            {
                _cycling.Clear();
                foreach (int s in savedCycling) _cycling.Add(s);
                _artState.Running.Clear();
                foreach (int s in savedRunning) _artState.Running.Add(s);
                _samplerQ.Clear();
                foreach (int q in savedSamplerQ) _samplerQ.Enqueue(q);
            }
            _cycleSteps = savedSteps;
            _artState.Warps = savedWarps;
        }
        log.Info(check.Ok ? "TexRegistry.IdleAnimation.SelfCheck: passed" : "TexRegistry.IdleAnimation.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Recycled jobs release their managed <c>Pixels</c>/<c>Ripple</c> references immediately without
    /// waiting for the next rent, while a live animation that took ownership of the buffer keeps it alive.</summary>
    private static bool RecycleDropsManagedBuffersCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.Recycle.SelfCheck");
        (WeakReference pixRef, WeakReference ripRef, WeakReference livePixRef, Cycle keepLive) = RecycleJobsForCheck();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
        check.Expect(!pixRef.IsAlive, "a recycled job's unowned Pixels array must be collectable without another rent");
        check.Expect(!ripRef.IsAlive, "a recycled job's unowned Ripple state must be collectable without another rent");
        check.Expect(livePixRef.IsAlive && keepLive.Pixels.Length == 4096,
            "a live Cycle that took ownership of a job's Pixels array must stay alive after Recycle");
        GC.KeepAlive(keepLive);
        Job rented = Rent();
        try
        {
            check.Expect(rented.Pixels == null && rented.Ripple == null,
                "a pooled job must hold null Pixels and Ripple references");
        }
        finally { Recycle(rented); }

        // #359: CutGrid keeps the full native sheet in j.Data and copies it into j.Pixels while shrinking j.Bytes
        // to one cell; queue backpressure must charge both retained buffers rather than one cell.
        byte[] tga = new byte[18 + 16 * 16 * 4];
        tga[2] = 2;
        BinaryPrimitives.WriteUInt16LittleEndian(tga.AsSpan(12), 16);
        BinaryPrimitives.WriteUInt16LittleEndian(tga.AsSpan(14), 16);
        tga[16] = 32;
        Job grid = Rent();
        try
        {
            ResetJob(grid, 0, 1, 1, "cx_grid_charge", TexKind.Plain, cuts: false, fast: true, urgent: false);
            grid.Loc = new TexLoadRead.TexLocation(0, 0, "cx_grid_charge", 0, tga.Length, tga.Length, false, TgaResType);
            grid.GridX = 4;
            grid.GridY = 4;
            Decode(grid, tga);
            check.Expect(grid.Why == null && grid.Bytes == 4 * 4 * 4,
                $"a 4x4 grid of a 16x16 RGBA TGA uploads one 64 B cell (why={grid.Why}, bytes={grid.Bytes})");
            check.Expect(QueueCharge(grid) == 2L * 16 * 16 * 4,
                $"a 4x4 grid charges both native and managed full-sheet buffers (2048 B, got {QueueCharge(grid)})");
        }
        finally { Recycle(grid); }

        Job plain = Rent();
        try
        {
            ResetJob(plain, 0, 1, 1, "cx_plain_charge", TexKind.Plain, cuts: false, fast: true, urgent: false);
            plain.Loc = new TexLoadRead.TexLocation(0, 0, "cx_plain_charge", 0, tga.Length, tga.Length, false, TgaResType);
            plain.Mip = false;
            Decode(plain, tga);
            check.Expect(plain.Why == null && plain.Bytes == 16 * 16 * 4 && QueueCharge(plain) == 16 * 16 * 4,
                $"a 1x1 16x16 RGBA TGA charges its 1024 B native buffer (why={plain.Why}, bytes={plain.Bytes}, charge={QueueCharge(plain)})");
        }
        finally { Recycle(plain); }

        Job empty = Rent();
        try
        {
            ResetJob(empty, 0, 1, 1, "cx_empty_charge", TexKind.Plain, cuts: false, fast: true, urgent: false);
            check.Expect(QueueCharge(empty) == 0, $"an empty/failed job charges 0 B (got {QueueCharge(empty)})");
        }
        finally { Recycle(empty); }

        log.Info(check.Ok ? "TexRegistry.Recycle.SelfCheck: passed" : "TexRegistry.Recycle.SelfCheck: FAILED");
        return check.Ok;
    }

    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static (WeakReference Pix, WeakReference Rip, WeakReference LivePix, Cycle KeepLive) RecycleJobsForCheck()
    {
        Job unowned = Rent();
        var unownedPixels = new byte[4096];
        var unownedRipple = new Arturo
        {
            W = 4, H = 4, Aw = 2, Ah = 2, Px = 4, Speed = 1f,
            Cur = new float[4], Prev = new float[4], Next = new float[4],
            Src = new byte[64], Out = new byte[64],
        };
        unowned.Pixels = unownedPixels;
        unowned.Ripple = unownedRipple;
        var pixRef = new WeakReference(unownedPixels);
        var ripRef = new WeakReference(unownedRipple);
        Recycle(unowned);

        Job owned = Rent();
        var livePixels = new byte[4096];
        owned.Pixels = livePixels;
        var keepLive = new Cycle { Pixels = livePixels };
        var livePixRef = new WeakReference(livePixels);
        Recycle(owned);

        return (pixRef, ripRef, livePixRef, keepLive);
    }
}
