using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using CX.Alloy.Mdl;

namespace CX.Graphics;

/// <summary>One file of CX's on-disk caches (SPIR-V modules, the pipeline cache, mesh charts, lightmap bakes), read
/// whole and written whole behind a header holding the payload's length and hash. A file whose payload no longer
/// matches is damaged: deleted, read as a miss, and named once in cx.log. Writes go through a temporary name, so a
/// cut-short write never sits under the real one.</summary>
internal static class CacheFile
{
    /// <summary>The disk seam and the damaged files not yet reported.</summary>
    internal sealed class CacheFileState
    {
        internal Func<string, Stream>? Sink;
        internal readonly List<string> Damaged = new();
        internal long LastDamage;
    }

    private static CacheFileState _st = new();

    /// <summary>"CXCF" little-endian: the first four bytes of every cache file this release writes.</summary>
    private const uint Magic = 0x46435843;   // not-an-offset: the file's first four bytes
    /// <summary>Bumped with the header's layout.</summary>
    private const uint Format = 1;
    /// <summary>Magic, format, payload length, payload hash.</summary>
    private const int HeaderBytes = 24;

    /// <summary>Magic and format: the part of the header that says which release wrote the file.</summary>
    private const int IdBytes = 8;

    /// <summary>What a file on disk is to this release.</summary>
    private enum Verdict { Whole, Older, Damaged }

    /// <summary>Opens a file for writing in place of the disk; null is the disk.</summary>
    internal static Func<string, Stream>? Sink { set => _st.Sink = value; }

    /// <summary>The payload at <paramref name="path"/>, or null when there is none, it was written by an older release
    /// (deleted, silently), or it is damaged (deleted, and counted for <see cref="Report"/>). Never throws.</summary>
    internal static byte[]? Read(string path)
    {
        Verdict v;
        byte[]? payload = null;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16, FileOptions.SequentialScan);
            long len = fs.Length;
            if (len > int.MaxValue) v = Verdict.Damaged;
            else if (len < HeaderBytes)
            {
                Span<byte> head = stackalloc byte[HeaderBytes];
                int got = ReadExact(fs, head[..(int)len]);
                v = Check(head[..got]);
            }
            else
            {
                Span<byte> head = stackalloc byte[HeaderBytes];
                int gotHead = ReadExact(fs, head);
                v = CheckHeader(head[..gotHead], len);
                if (v == Verdict.Whole)
                {
                    int payloadLen = (int)(len - HeaderBytes);
                    byte[] buf = payloadLen == 0 ? Array.Empty<byte>() : GC.AllocateUninitializedArray<byte>(payloadLen);
                    int got = ReadExact(fs, buf);
                    if (got == payloadLen && BinaryPrimitives.ReadUInt64LittleEndian(head[16..]) == MdlParser.ContentHash(buf))
                        payload = buf;
                    else
                        v = Verdict.Damaged;
                }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
        if (v == Verdict.Whole) return payload;
        HandleBadFile(path, v);
        return null;
    }

    /// <summary>Read and verify the payload at <paramref name="path"/> into a caller-owned reusable
    /// <paramref name="scratch"/> buffer so repeated large-blob reads avoid LOH churn. On true, the verified payload
    /// sits at <c>scratch[offset..(offset + length)]</c>. Never throws.</summary>
    internal static bool ReadInto(string path, ref byte[]? scratch, out int offset, out int length)
    {
        offset = 0; length = 0;
        Verdict v;
        int got = 0;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16, FileOptions.SequentialScan);
            long len = fs.Length;
            if (len > int.MaxValue) v = Verdict.Damaged;
            else if (len == 0) v = Verdict.Damaged;
            else
            {
                int need = (int)len;
                if (scratch == null || scratch.Length < need)
                {
                    int cap = need >= (1 << 16) ? (int)Math.Min(int.MaxValue, (long)need + (need >> 3)) : need;
                    scratch = GC.AllocateUninitializedArray<byte>(cap);
                }
                got = ReadExact(fs, scratch.AsSpan(0, need));
                v = Check(scratch.AsSpan(0, got));
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; }
        if (v == Verdict.Whole)
        {
            offset = HeaderBytes;
            length = got - HeaderBytes;
            return true;
        }
        HandleBadFile(path, v);
        return false;
    }

    private static int ReadExact(FileStream fs, Span<byte> dst)
    {
        int got = 0;
        while (got < dst.Length)
        {
            int k = fs.Read(dst[got..]);
            if (k <= 0) break;
            got += k;
        }
        return got;
    }

    private static Verdict CheckHeader(ReadOnlySpan<byte> head, long fileLen)
    {
        ReadOnlySpan<byte> id = head[..Math.Min(head.Length, IdBytes)];
        if (id.IndexOfAnyExcept((byte)0) < 0) return Verdict.Damaged;
        if (id.Length < IdBytes) return id.Length >= 4 && BinaryPrimitives.ReadUInt32LittleEndian(id) == Magic ? Verdict.Damaged : Verdict.Older;
        if (!Ours(id)) return Verdict.Older;
        if (head.Length < HeaderBytes || fileLen < HeaderBytes
            || BinaryPrimitives.ReadUInt64LittleEndian(head[8..]) != (ulong)(fileLen - HeaderBytes))
            return Verdict.Damaged;
        return Verdict.Whole;
    }

    private static void HandleBadFile(string path, Verdict v)
    {
        try { File.Delete(path); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        if (v == Verdict.Damaged)
        {
            var st = _st;
            lock (st.Damaged) { st.Damaged.Add(Path.GetFileName(path)); st.LastDamage = System.Diagnostics.Stopwatch.GetTimestamp(); }
        }
    }

    /// <summary>A file of this format whose length and hash still match its payload is whole. Zeros where the header
    /// should be (a placeholder a sync tool never filled), a file cut inside its magic and format, or this format's header
    /// over the wrong payload is damaged; anything else was written by another release.</summary>
    private static Verdict Check(ReadOnlySpan<byte> file)
    {
        Verdict hv = CheckHeader(file[..Math.Min(file.Length, HeaderBytes)], file.Length);
        if (hv != Verdict.Whole) return hv;
        return BinaryPrimitives.ReadUInt64LittleEndian(file[16..]) == MdlParser.ContentHash(file[HeaderBytes..]) ? Verdict.Whole : Verdict.Damaged;
    }

    /// <summary>Whether <paramref name="head"/> opens with this format's magic and format number.</summary>
    private static bool Ours(ReadOnlySpan<byte> head) =>
        BinaryPrimitives.ReadUInt32LittleEndian(head) == Magic && BinaryPrimitives.ReadUInt32LittleEndian(head[4..]) == Format;

    /// <summary>Whether <paramref name="s"/> opens with this format's header; on true it stands at the payload. For a
    /// reader that wants the start of a payload without the whole file (the bake index).</summary>
    internal static bool Framed(Stream s)
    {
        Span<byte> head = stackalloc byte[HeaderBytes];
        return s.Read(head) == HeaderBytes && Ours(head);
    }

    /// <summary>Put <paramref name="payload"/> at <paramref name="path"/> through a temporary beside it; false when it
    /// did not land, and then nothing of it is left behind.</summary>
    internal static bool Write(string path, ReadOnlySpan<byte> payload)
    {
        string tmp = $"{path}.{Environment.ProcessId}.tmp";
        Span<byte> head = stackalloc byte[HeaderBytes];
        BinaryPrimitives.WriteUInt32LittleEndian(head, Magic);
        BinaryPrimitives.WriteUInt32LittleEndian(head[4..], Format);
        BinaryPrimitives.WriteUInt64LittleEndian(head[8..], (ulong)payload.Length);
        BinaryPrimitives.WriteUInt64LittleEndian(head[16..], MdlParser.ContentHash(payload));
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            using (Stream s = _st.Sink?.Invoke(tmp) ?? new FileStream(tmp, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                s.Write(head);
                s.Write(payload);
            }
            File.Move(tmp, path, overwrite: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or NotSupportedException)
        {
            try { File.Delete(tmp); } catch (Exception d) when (d is IOException or UnauthorizedAccessException) { }
            return false;
        }
    }

    /// <summary>The cx.log line naming the damaged files thrown away since the last report, or null when there were none.</summary>
    internal static string? Report() => ReportSettled(long.MaxValue);

    /// <summary>How long the tally waits for more damage before it reports: an area's reads land over many frames,
    /// and one line names them all.</summary>
    private static readonly long Quiet = System.Diagnostics.Stopwatch.Frequency * 2;

    /// <summary>The line naming the damaged files thrown away since the last report, once none has turned up for
    /// <see cref="Quiet"/>; null before then or when there were none. Called every frame, so it allocates nothing while
    /// there is nothing to say.</summary>
    internal static string? ReportSettled(long now)
    {
        var st = _st;
        lock (st.Damaged)
        {
            if (st.Damaged.Count == 0 || now - st.LastDamage < Quiet) return null;
            string line = $"CacheFile: {st.Damaged.Count} damaged cache file(s) thrown away and rebuilt: {string.Join(", ", st.Damaged)}";
            st.Damaged.Clear();
            return line;
        }
    }

    /// <summary>Forget the seam and the tally.</summary>
    internal static void Reset() => _st = new();
}
