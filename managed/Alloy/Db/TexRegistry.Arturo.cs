using System;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

/// <summary>The <c>.txi</c> procedural ripple's words. <c>proceduretype arturo</c> gives a texture an
/// <c>ArturoTextureController</c>, whose <c>Control</c> @0x5d83d0 warps the image by a wave field every third tick of
/// a 0.03 s clock and re-uploads level 0. Here too the warp is the CPU's: the stock images are 256 square at most,
/// and level 0 goes up through the path a flipbook cell takes, so a record's bindless handle never moves.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>The arturo words off one <c>.txi</c>. Defaults are the two constructors':
    /// <c>ArturoTextureController</c> @0x5d8960 writes the 15x15 grid, <c>TextureController</c> @0x5d70f0
    /// writes <c>distortangle</c> 1, <c>distortionamplitude</c> 5 and <c>speed</c> 1.</summary>
    internal struct ArturoTxi
    {
        public bool On;
        public int GridW, GridH, Distort, Angle;
        public float Amplitude, Speed;
    }

    /// <summary>The grid edge both <c>arturowidth</c> and <c>arturoheight</c> default to.</summary>
    private const int ArturoGrid = 15;

    /// <summary>The widest wave grid a <c>.txi</c> may ask for. The stock extreme is 128, and the grid is a square of
    /// floats, so this is the line past which content would be sizing the bracket's own memory.</summary>
    private const int ArturoGridMax = 512;

    /// <summary>What the ripples cost and refuse: the clock the bracket reads and the counters the registry's note prints. The
    /// ripples are the slots' (<c>TexSlots</c>).</summary>
    private sealed class ArturoState
    {
        public long Last, Warps;
        public int Unbuilt, Flat, Huge;
    }

    private static readonly ArturoState _artState = new();

    /// <summary>The arturo words, line by line as <c>CAurTextureBasic::ParseField</c> @0x5881e0 feeds them:
    /// a <c>proceduretype</c> line replaces the controller, so the words before it are lost and a later
    /// <c>proceduretype</c> of another kind takes the ripple away.</summary>
    internal static void ParseArturo(string? txi, out ArturoTxi a)
    {
        a = new ArturoTxi { GridW = ArturoGrid, GridH = ArturoGrid, Angle = 1, Amplitude = 5f, Speed = 1f };
        if (string.IsNullOrEmpty(txi)) return;
        byte[] utf8 = Encoding.UTF8.GetBytes(txi);
        if (!RustHost.P18SaTxiParseArturo(utf8, out RustSaArturoTxiParse r)) return;
        a = new ArturoTxi
        {
            GridW = r.GridW, GridH = r.GridH, Distort = r.Distort, Angle = r.Angle,
            Amplitude = r.Amplitude, Speed = r.Speed, On = r.On != 0,
        };
    }

    /// <summary>Does this <c>.txi</c> put a controller on the texture? <c>AurGetImageWrapper</c> @0x584cc0
    /// reaches for the compressed container only when the texture has neither a controller nor a grid, so
    /// a declared one is what makes the engine load the uncompressed image instead.</summary>
    private static bool TxiIsProcedural(in ArturoTxi a, int gridX, int gridY) => a.On || gridX * gridY > 1;

    /// <summary>WORKER: a rippling texture keeps its image and the buffers the step runs in, so the bracket allocates
    /// nothing. A BCn or grid image stands out, counted at the file: a controller is what sends vanilla's down the
    /// uncompressed path, so only a texture with no TGA at all lands there.</summary>
    private static void HoldRipple(Job j)
    {
        if (!j.Arturo.On || j.Arturo.Distort == 0 || !j.Sheet.IsNull || j.Compressed || j.Data == null || j.Channels < 1) return;
        var words = new TexMotion.Words
        {
            GridW = j.Arturo.GridW, GridH = j.Arturo.GridH, Angle = j.Arturo.Angle, Amplitude = j.Arturo.Amplitude, Speed = j.Arturo.Speed,
        };
        ReadOnlySpan<byte> px = Native.Bytes((nint)j.Data, (int)Math.Min(j.DataLen, (long)j.W * j.H * j.Channels));
        j.Ripple = TexMotion.Ripple.Of(px, j.W, j.H, j.Channels, words, j.Slot, j.GenMips);
        if (j.Ripple.IsNull) return;
        j.MotionBytes = 2L * j.Ripple.Seen.Bytes;
        if (words.GridW is < 1 or > ArturoGridMax || words.GridH is < 1 or > ArturoGridMax) System.Threading.Interlocked.Increment(ref _artState.Huge);
    }

    /// <summary>BRACKET, after the upload: file the slot's ripple, or count why it stands out.</summary>
    private static void FileArturo(Job j)
    {
        if (!j.Arturo.On || j.Tail) return;
        // Control returns on all three sub-steps before the height rows are written when there is no
        // `distort`, so vanilla has no ripple here either.
        if (j.Arturo.Distort == 0) { _artState.Flat++; return; }
        if (j.Ripple.IsNull) { _artState.Unbuilt++; return; }
        lock (_lock) _ = cxrs_slots_file_ripple(j.Id.Value, j.Revision, j.Ripple.At);
        j.Ripple = default;
    }

    /// <summary>BRACKET, once a frame: step every actively referenced resident ripple on the controller's own clock --
    /// one sub-step per 0.03 s, the phase advanced on the first of three and the warp on the third. Idle (zero-reference)
    /// slots pause without stepping or touching <see cref="VkTextures"/> and resume if re-acquired.
    /// ponytail: one clock per texture and at most one sub-step a frame, so under 33 fps the ripple slows with the
    /// frame; the engine shares one clock across all of them and steps it from every bind instead.</summary>
    private static void StepRipples()
    {
        long now = Ticks();
        float dt = _artState.Last == 0 ? 0f : (now - _artState.Last) / (float)System.Diagnostics.Stopwatch.Frequency;
        _artState.Last = now;
        StepRipples(dt);
    }

    private static void StepRipples(float dt)
    {
        int at;
        lock (_lock) at = cxrs_slots_rippling();
        while (at > 0)
        {
            RippleDue due;
            lock (_lock) if (cxrs_slots_next_ripple(&at, dt, &due) == 0) return;
            var ripple = new TexMotion.Ripple(due.Ripple);
            if (due.Wave != 0) ripple.Wave();
            if (due.Warp != 0) UploadWarp(due.Name, ripple);
        }
    }

    /// <summary>One warp into level 0 of the slot's own image, the one materials already sample, and its mips after.
    /// Skips parked/evicted mirrors without marking them drawn or wanted.</summary>
    private static void UploadWarp(uint name, TexMotion.Ripple ripple)
    {
        ImageId img = VkTextures.ResidentImage(name);
        if (img.IsNull || VkTextures.Device(_log) is not VkBackend vk) return;
        if (vk.Upload(img, 0, 0, ripple.Warp(out bool mip)) && mip) vk.GenerateMips(img);
        _artState.Warps++;
    }

    /// <summary>Off-device. Oracles: the shipped <c>tcn01_water01.txi</c> text and the two constructors' defaults, as
    /// hand-written literals.</summary>
    internal static bool ArturoSelfCheck(Checker check)
    {
        // Verbatim from data/xp2_tiles.bif, with no `distortangle` line -- so the default must survive it.
        ParseArturo("bumpyshinytexture ttr01__env\nbumpmaptexture shinywater\n\nproceduretype arturo\n"
                  + "distort 1\narturowidth 32\narturoheight 32\ndistortionamplitude 6\nspeed 20\n"
                  + "defaultheight 64\ndefaultwidth 64\n\nalphamean 0.999\n", out ArturoTxi a);
        check.Expect(a.On && a.GridW == 32 && a.GridH == 32 && a.Distort == 1 && a.Angle == 1
                     && a.Amplitude == 6f && a.Speed == 20f,
                     "the shipped water .txi reads as a 32x32 angled ripple at amplitude 6, speed 20");
        ParseArturo("proceduretype arturo\n", out a);
        check.Expect(a.On && a.GridW == 15 && a.GridH == 15 && a.Distort == 0 && a.Angle == 1
                     && a.Amplitude == 5f && a.Speed == 1f, "a bare arturo line takes the controllers' own defaults");
        ParseArturo("speed 9\nproceduretype arturo\narturowidth 4\nproceduretype cycle\narturoheight 7\n", out a);
        check.Expect(!a.On && a.GridH == 15, "a later proceduretype takes the ripple away");
        ParseArturo("arturowidth 4\nproceduretype arturo\n", out a);
        check.Expect(a.GridW == 15, "a word before the proceduretype line reaches the controller");

        // The term that sends a texture down the uncompressed path. Every stock arturo water ships a BCn DDS
        // beside its TGA, which is what the engine loads instead once no controller is declared.
        ParseArturo("proceduretype arturo\ndistort 1\n", out a);
        check.Expect(TxiIsProcedural(a, 1, 1), "a declared ripple takes the uncompressed container");
        ParseArturo("envmaptexture tm_coinbase01\n", out a);
        check.Expect(!TxiIsProcedural(a, 1, 1) && TxiIsProcedural(a, 4, 4),
                     "a plain texture races for its container, a flipbook grid does not");

        return check.Ok;
    }

    /// <summary>The ripple clause of the registry's note.</summary>
    private static string ArturoNote()
    {
        int live;
        lock (_lock) live = cxrs_slots_ripples_running();
        return $", {live} rippling ({_artState.Warps} warps)"
             + (_artState.Unbuilt > 0 ? $", {_artState.Unbuilt} ARTURO TEXTURE(S) NOT ANIMATED (compressed, a grid, or not a power of two)" : "")
             + (_artState.Huge > 0 ? $", {_artState.Huge} ARTURO GRID(S) CLAMPED to {ArturoGridMax}" : "")
             + (_artState.Flat > 0 ? $", {_artState.Flat} arturo without distort (vanilla draws those flat too)" : "");
    }
}
