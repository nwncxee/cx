using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

/// <summary>A texture's <c>.txi</c> beyond its sampler: the material words (<c>blending</c>, <c>decal</c>) and the
/// <c>numx</c>/<c>numy</c> grid with its <c>proceduretype cycle</c> flipbook. The engine cuts cell <c>k</c> at
/// <c>((k % numx) * w/numx, (k / numx) * h/numy)</c>; here one cell-sized texture per slot is re-uploaded as
/// <c>CycleTIDTextureController::Control</c> @0x5d6c90 steps the cell, so a record's bindless handle never moves.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary><c>blending</c> as <c>Material::ParseField</c> @0x5c5850 stores it: <c>additive</c> is the pair
    /// (SRC_ALPHA, ONE) and <c>punchthrough</c> the pair (ONE, ZERO), indices 0,2 and 2,3 of
    /// <c>blendTranslationTable</c>; <c>default</c> and any other word leave the material's (SRC_ALPHA, ONE_MINUS_SRC_ALPHA).</summary>
    private const byte TxiBlendAdditive = 1, TxiBlendPunchthrough = 2;

    /// <summary>One cycling grid: the whole decoded image kept on the CPU, its reusable packed cell buffer, and the
    /// step state of the engine's controller.</summary>
    private sealed class Cycle
    {
        public int NumX, NumY, CellW, CellH, FullW, Px, Frame;
        public float Fps, Acc;
        public bool Mip;
        public byte[] Pixels = [];
        public byte[] Cell = [];
    }

    private static readonly byte[] _txiBlend = new byte[MaxSlots];
    private static readonly bool[] _txiDecal = new bool[MaxSlots];
    /// <summary>The slot's cycle, set by the bracket at the upload; null for every texture that does not cycle.</summary>
    private static readonly Cycle?[] _cycle = new Cycle?[MaxSlots];
    /// <summary>Slots that may hold a cycle, walked by the bracket; a slot whose cycle is gone drops off at the walk.</summary>
    private static readonly List<int> _cycling = new();
    private static long _cycleLast;
    private static long _cycleSteps;
    private static int _gridCompressed;

    /// <summary>Does this texture's <c>.txi</c> say <c>blending additive</c>? The engine's material blends it
    /// (SRC_ALPHA, ONE), which is the additive class: no depth write, no shadow.</summary>
    internal static bool TxiAdditive(TexId id) => Valid(id) && _txiBlend[id.Index] == TxiBlendAdditive;

    /// <summary>Does this texture's <c>.txi</c> say <c>blending punchthrough</c>? The engine's material then writes
    /// (ONE, ZERO) with its depth mask on (<c>Material::SetBlendingMode</c> @0x5c5c50) under the 0.2 test: a cut-out,
    /// however soft the alpha.</summary>
    internal static bool TxiPunchthrough(TexId id) => Valid(id) && _txiBlend[id.Index] == TxiBlendPunchthrough;

    /// <summary>Does this texture's alpha blend: measured <see cref="TexCoverage.Blended"/> and not overruled by a
    /// <c>blending punchthrough</c>, which the engine draws unblended whatever the alpha holds.</summary>
    internal static bool Graded(TexId id) => Coverage(id) == TexCoverage.Blended && !TxiPunchthrough(id);

    /// <summary>Does this texture's <c>.txi</c> say <c>decal 1</c>? The material's +0x98 flag, which makes the
    /// engine draw the part fullbright.</summary>
    internal static bool TxiDecal(TexId id) => Valid(id) && _txiDecal[id.Index];

    /// <summary>The <c>.txi</c> words this file owns, parsed line by line as <c>CAurTextureBasic::ParseField</c>
    /// @0x5881e0 and <c>Material::ParseField</c> @0x5c5850 do: the first word is the key, so a <c>#</c> line is nothing. <c>fps</c>
    /// reaches the cycle only once a <c>proceduretype cycle</c> line has created it, and a later <c>proceduretype</c> replaces
    /// it. <c>data 1</c> is the extender's own word, which the engine skips: the texture holds values, not colour.</summary>
    internal static void ParseTxi(string? txi, out byte blend, out bool decal, out int numX, out int numY, out bool cycle, out float fps, out bool data)
    {
        blend = 0; decal = false; numX = 1; numY = 1; cycle = false; fps = 1f; data = false;
        if (txi == null) return;
        foreach (string raw in txi.Split('\n'))
        {
            ReadOnlySpan<char> line = raw.AsSpan().Trim();
            int sp = line.IndexOfAny(' ', '\t');
            if (sp < 0) continue;
            ReadOnlySpan<char> key = line[..sp], val = line[(sp + 1)..].Trim();
            int vsp = val.IndexOfAny(' ', '\t');
            if (vsp >= 0) val = val[..vsp];
            if (key.Equals("blending", StringComparison.OrdinalIgnoreCase))
                blend = val.SequenceEqual("additive") ? TxiBlendAdditive   // the value compare is byte-exact, unlike the key's
                      : val.SequenceEqual("punchthrough") ? TxiBlendPunchthrough : (byte)0;
            else if (key.Equals("decal", StringComparison.OrdinalIgnoreCase)) decal = int.TryParse(val, out int d) && d != 0;
            else if (key.Equals("data", StringComparison.OrdinalIgnoreCase)) data = int.TryParse(val, out int d) && d != 0;
            else if (key.Equals("numx", StringComparison.OrdinalIgnoreCase)) { if (int.TryParse(val, out int n)) numX = n; }
            else if (key.Equals("numy", StringComparison.OrdinalIgnoreCase)) { if (int.TryParse(val, out int n)) numY = n; }
            else if (key.Equals("proceduretype", StringComparison.OrdinalIgnoreCase))
            { cycle = val.SequenceEqual("cycle"); fps = 1f; }
            else if (cycle && key.Equals("fps", StringComparison.OrdinalIgnoreCase)
                     && float.TryParse(val, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out float f))
                fps = f;
        }
        // A grid side below one cell, or past any texture side, cuts nothing: the sheet draws whole.
        if (numX < 1 || numY < 1 || numX > MaxGridSide || numY > MaxGridSide) { numX = 1; numY = 1; }
    }

    /// <summary>The widest <c>numx</c>/<c>numy</c> read: a one-texel cell across the largest texture side, and
    /// <c>numx*numy</c> stays well inside an int.</summary>
    private const int MaxGridSide = 16384;

    /// <summary>Off-device: file <paramref name="txi"/>'s material words on a landed stand-in, as its offer would.</summary>
    internal static void TxiForCheck(TexId id, string? txi)
    {
        if (Valid(id)) TxiMaterial(id.Index, txi, new Job());
    }

    /// <summary>GAME thread, at the offer: file the material words on the slot and hand the grid to the job.</summary>
    private static void TxiMaterial(int i, string? txi, Job j)
    {
        ParseTxi(txi, out byte blend, out bool decal, out j.GridX, out j.GridY, out j.Cycle, out j.Fps, out j.DataTexture);
        j.Punchthrough = blend == TxiBlendPunchthrough;
        ParseArturo(txi, out j.Arturo);
        lock (_lock)
        {
            if (_txiBlend[i] == blend && _txiDecal[i] == decal) return;
            _txiBlend[i] = blend; _txiDecal[i] = decal;
            NoteCovChangedLocked(i);
            TableSerial++;
            if (_state[i] is TexState.Resident or TexState.Failed) BumpInvalidateLocked();
        }
    }

    /// <summary>WORKER: a decoded raster that is a grid keeps its whole image and becomes one cell's upload.
    /// A BCn grid stays whole -- the engine decodes those uncompressed, which this path does not.</summary>
    private static void CutGrid(Job j)
    {
        if (j.GridX * j.GridY <= 1 || j.Kind != TexKind.Plain) return;
        if (j.Compressed) { System.Threading.Interlocked.Increment(ref _gridCompressed); return; }
        int cw = j.W / Math.Max(j.GridX, 1), ch = j.H / Math.Max(j.GridY, 1);
        if (cw < 1 || ch < 1) return;
        j.Pixels = KeepWholeImage(j);
        j.FullW = j.W; j.W = cw; j.H = ch; j.Levels = Levels(cw, ch);
        j.Bytes = (long)cw * ch * j.Channels;
    }

    /// <summary>WORKER: the job's decoded raster as a managed copy, which is what a texture the registry
    /// re-uploads part of every frame is built out of. The length is the decode's own, not the caller's.</summary>
    private static byte[] KeepWholeImage(Job j)
    {
        var px = new byte[(long)j.W * j.H * j.Channels];
        new ReadOnlySpan<byte>(j.Data, px.Length).CopyTo(px);
        return px;
    }

    /// <summary>BRACKET, after the upload: file the slot's cycle (a grid with no <c>cycle</c> shows cell 0, as the engine's does).</summary>
    private static void FileCycle(Job j)
    {
        if (j.Pixels == null || !j.Cycle) return;
        int outPx = VkTextures.PackStride(j.Channels, nibbles: false, out _);
        var c = new Cycle
        {
            NumX = j.GridX, NumY = j.GridY, CellW = j.W, CellH = j.H, FullW = j.FullW, Px = j.Channels,
            Fps = j.Fps, Mip = j.GenMips, Pixels = j.Pixels, Cell = new byte[j.W * j.H * outPx],
        };
        lock (_lock)
        {
            if (!CurrentImage(j.Id, j.Revision)) return;
            _cycle[j.Slot] = c;
            if (!_cycling.Contains(j.Slot)) _cycling.Add(j.Slot);
        }
    }

    /// <summary>BRACKET, once a frame: step every actively referenced resident cycle the way
    /// <c>CycleTIDTextureController::Control</c> does -- the frame's time accumulates and, once past <c>1/fps</c>,
    /// resets to 0 and the cell advances by one, wrapping at <c>numx*numy</c>. Idle (zero-reference) slots pause
    /// without stepping or touching <see cref="VkTextures"/> and resume if re-acquired.
    /// ponytail: one clock for all; the engine's steps only while the texture is bound, so an unseen flipbook pauses there.</summary>
    private static void StepCycles()
    {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        float dt = _cycleLast == 0 ? 0f : (now - _cycleLast) / (float)System.Diagnostics.Stopwatch.Frequency;
        _cycleLast = now;
        StepCycles(dt);
    }

    private static void StepCycles(float dt)
    {
        int count;
        lock (_lock) count = _cycling.Count;
        if (count == 0) return;
        for (int k = count - 1; k >= 0; k--)
        {
            Cycle? c; uint name;
            lock (_lock)
            {
                if (k >= _cycling.Count) continue;
                int i = _cycling[k];
                c = _cycle[i];
                if (c == null) { _cycling.RemoveAt(k); continue; }
                name = LiveResidentNameLocked(i);
            }
            if (name == 0) continue;
            c.Acc += dt;
            if (!(1f / c.Fps < c.Acc)) continue;
            c.Acc = 0f;
            c.Frame = (c.Frame + 1) % (c.NumX * c.NumY);
            UploadCell(name, c);
        }
    }

    /// <summary>Cell <see cref="Cycle.Frame"/> out of the kept image into the slot's texture, mips regenerated.
    /// Skips parked/evicted mirrors without marking them drawn or wanted.</summary>
    private static void UploadCell(uint name, Cycle c)
    {
        ImageId img = VkTextures.ResidentImage(name);
        if (img.IsNull || VkTextures.Device(_log) is not VkBackend vk) return;
        int x = c.Frame % c.NumX * c.CellW, y = c.Frame / c.NumX * c.CellH;
        VkTextures.PackInto(c.Pixels, c.FullW, x, y, c.CellW, c.CellH, c.Px, nibbles: false, c.Cell, out _);
        if (vk.Upload(img, 0, 0, c.Cell) && c.Mip) vk.GenerateMips(img);
        _cycleSteps++;
    }

    /// <summary>The cycle clause of the registry's note.</summary>
    private static string CycleNote()
    {
        int live = 0;
        lock (_lock) foreach (int i in _cycling) if (_cycle[i] != null && LiveResidentNameLocked(i) != 0) live++;
        return $"{live} flipbook(s) cycling ({_cycleSteps} steps)"
             + (_gridCompressed > 0 ? $", {_gridCompressed} BCn GRID(S) DRAWN WHOLE" : "");
    }

    /// <summary>Off-device: the <c>.txi</c> words read as the engine reads them -- a commented line is nothing, <c>fps</c>
    /// before <c>proceduretype cycle</c> is lost, a stock flame grid reads whole, only <c>data 1</c> marks data. Oracle:
    /// hand-written <c>.txi</c> text.</summary>
    internal static bool TxiSelfCheck(Checker check)
    {
        ParseTxi("proceduretype cycle\r\nnumx 4\r\nnumy 4\r\nfps 32\r\nblending additive\r\ndecal 1\r\n",
                 out byte b, out bool d, out int nx, out int ny, out bool cy, out float fps, out _);
        check.Expect(b == TxiBlendAdditive && d && nx == 4 && ny == 4 && cy && fps == 32f, "fxpa_flame02.txi reads as a 4x4 additive decal cycling at 32");
        ParseTxi("fps 12\nproceduretype cycle\nnumy 8\n# blending additive\nblending default\n",
                 out b, out d, out nx, out ny, out cy, out fps, out _);
        check.Expect(b == 0 && !d && nx == 1 && ny == 8 && cy && fps == 1f, "a # line and an fps before the controller exists are nothing");
        ParseTxi("proceduretype cycle\nfps 8\nproceduretype arturo\n", out _, out _, out _, out _, out cy, out _, out _);
        check.Expect(!cy, "a later proceduretype replaces the cycle");
        ParseTxi("blending punchthrough\nmipmap 1\n", out b, out _, out _, out _, out _, out _, out _);
        check.Expect(b == TxiBlendPunchthrough, "nwp_bush01.txi reads as punchthrough");
        ParseTxi("BLENDING Punchthrough\n", out b, out _, out _, out _, out _, out _, out _);
        check.Expect(b == 0, "the blending value is byte-exact: Punchthrough is not punchthrough");
        ParseTxi("mipmap 0\nDATA 1\n", out _, out _, out _, out _, out _, out _, out bool data);
        check.Expect(data, "a data 1 line marks the texture as data, whatever the key's case");
        ParseTxi("data 0\n# data 1\n", out _, out _, out _, out _, out _, out _, out data);
        check.Expect(!data, "data 0 and a # line leave the texture colour");
        ParseTxi("proceduretype cycle\nnumx -1\nnumy -2\n", out _, out _, out nx, out ny, out _, out _, out _);
        check.Expect(nx == 1 && ny == 1, $"a negative grid read as {nx}x{ny}, not a whole sheet");
        ParseTxi("proceduretype cycle\nnumx 2147483647\nnumy 2\n", out _, out _, out nx, out ny, out _, out _, out _);
        check.Expect(nx == 1 && ny == 1, $"a grid past any texture side read as {nx}x{ny}, not a whole sheet");
        return check.Ok;
    }
}
