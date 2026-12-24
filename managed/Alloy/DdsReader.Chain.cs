using System;

namespace CX.Alloy;

/// <summary>The padded chain handed to the engine in place of a DDS whose stored mips stop short of 1x1, and the preview.</summary>
internal static unsafe partial class DdsReader
{
    /// <summary>Copy the chain into <paramref name="dst"/> (<see cref="Info.ChainBytes"/> long). The levels a partial
    /// chain lacks are built from the last stored one, box-filtered and re-encoded, for a 2D BC1 or BC3; any other
    /// format repeats that level's first block, so the engine's unbounded walk still reads memory we own.</summary>
    internal static void CopyChain(ReadOnlySpan<byte> raw, in Info info, Span<byte> dst)
    {
        NativeDdsInfo n = ToNative(in info);
        int ok;
        fixed (byte* rp = raw, dp = dst) ok = cxrs_dds_copy_chain(rp, (nuint)raw.Length, &n, dp, (nuint)dst.Length);
        if (ok == 0) throw new OutOfMemoryException();
    }

    /// <summary>The preview levels out of <paramref name="raw"/>, which starts <paramref name="origin"/> bytes into the file of
    /// <paramref name="info"/>. False when it holds none.</summary>
    internal static bool Preview(ReadOnlySpan<byte> raw, in Info info, int origin, out Db.TexDecode.Picture made)
    {
        NativeDdsInfo n = ToNative(in info);
        fixed (byte* p = raw)
        fixed (Db.TexDecode.Picture* to = &made)
            return cxrs_tex_preview(p, (nuint)raw.Length, &n, (ulong)origin, to) != 0;
    }
}
