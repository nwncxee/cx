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
        _ = cxrs_slots_file_ripple(j.Id.Value, j.Revision, j.Ripple.At);
        j.Ripple = default;
    }

    /// <summary>Off-device. Oracles: the shipped <c>tcn01_water01.txi</c> text and the two constructors' defaults, as
    /// hand-written literals.</summary>
    internal static bool ArturoSelfCheck(Checker check)
    {
        // Verbatim from data/xp2_tiles.bif, with no `distortangle` line -- so the default must survive it.
        ParseArturo("bumpyshinytexture ttr01__env\nbumpmaptexture shinywater\n\nproceduretype arturo\n"
                  + "distort 1\narturowidth 32\narturoheight 32\ndistortionamplitude 6\nspeed 20\n"
                  + "defaultheight 64\ndefaultwidth 64\n\nalphamean 0.999\n", out TexTxi.Ripple a);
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
        check.Expect(TxiIsProcedural("proceduretype arturo\ndistort 1\n"), "a declared ripple takes the uncompressed container");
        check.Expect(!TxiIsProcedural("envmaptexture tm_coinbase01\n") && TxiIsProcedural("envmaptexture tm_coinbase01\nnumx 4\nnumy 4\n"),
                     "a plain texture races for its container, a flipbook grid does not");

        return check.Ok;
    }

    /// <summary>The ripple clause of the registry's note.</summary>
    private static string ArturoNote()
    {
        int live = cxrs_slots_ripples_running();
        return $", {live} rippling ({_artState.Warps} warps)"
             + (_artState.Unbuilt > 0 ? $", {_artState.Unbuilt} ARTURO TEXTURE(S) NOT ANIMATED (compressed, a grid, or not a power of two)" : "")
             + (_artState.Huge > 0 ? $", {_artState.Huge} ARTURO GRID(S) CLAMPED to {ArturoGridMax}" : "")
             + (_artState.Flat > 0 ? $", {_artState.Flat} arturo without distort (vanilla draws those flat too)" : "");
    }
}
