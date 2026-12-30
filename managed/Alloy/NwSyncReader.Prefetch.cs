using System;
using System.Buffers.Text;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using Microsoft.Win32.SafeHandles;

namespace CX.Alloy;

/// <summary>Reads a stored blob's pages from the shard in large requests just before SQLite steps the row, so SQLite's own
/// page-by-page walk of a multi-GB file is answered from the OS file cache and never sets off its read-ahead. The bytes are thrown away: SQLite stays the only
/// source of the resource, so a page read while the engine writes costs a slow read and never a wrong one.</summary>
internal static unsafe partial class NwSyncReader
{
    private const string RowidSql = "select rowid from resrefs where sha1 = ?";
    private const string RootSql = "select rootpage from sqlite_master where type = 'table' and name = 'resrefs'";

    private const int PrefetchBytes = 512 << 10;
    /// <summary>A shorter chain is left to SQLite: its few page reads cost no more than the lookup.</summary>
    private const uint PrefetchMinPages = 4;
    /// <summary>Requests spent on one blob: 32 MiB when its pages are in file order, and a bound when they are scattered.</summary>
    private const int PrefetchMaxRequests = 64;
    /// <summary>Deeper than any table SQLite can build at these page sizes; ends a walk through damaged pages.</summary>
    private const int MaxTreeDepth = 20;

    /// <summary>One shard file as the prefetch reads it.</summary>
    private sealed record ShardFile(SafeFileHandle Handle, uint PageSize, uint Usable);

    /// <summary>The open shard files, shared by every reading thread and kept for the life of the process: on Linux, closing
    /// any descriptor of a file drops the locks SQLite holds on it through the process's other descriptors.</summary>
    private sealed class PrefetchState
    {
        public readonly object Gate = new();
        public readonly Dictionary<string, ShardFile?> Files = new(StringComparer.Ordinal);
        public long Blobs, Bytes;
    }

    private static readonly PrefetchState _prefetch = new();

    /// <summary>Ready shard <paramref name="i"/> for <see cref="Prefetch"/>. A shard that cannot be prefetched is read through
    /// SQLite alone, as slowly as before.</summary>
    private static void BindPrefetch(Reader r, int i, IntPtr db, string path)
    {
        r.ShardFiles[i] = null;
        r.ShardRoot[i] = 0;
        ShardFile? f = OpenShardFile(path);
        if (f == null || !Prepare(db, RootSql, out IntPtr st)) return;
        long root = EngineFn.Sqlite3Step(st) == SqliteRow && ColumnLong(st, out long v) ? v : 0;
        EngineFn.Sqlite3Finalize(st);
        if (root is <= 0 or > uint.MaxValue || !Prepare(db, RowidSql, out r.RowidStmt[i])) return;
        r.PrefetchBuf ??= GC.AllocateUninitializedArray<byte>(PrefetchBytes);
        r.ShardRoot[i] = (uint)root;
        r.ShardFiles[i] = f;
    }

    private static ShardFile? OpenShardFile(string path)
    {
        PrefetchState st = _prefetch;
        lock (st.Gate)
        {
            if (st.Files.TryGetValue(path, out ShardFile? known)) return known;
            ShardFile? f = null;
            try
            {
                // RandomAccess turns the OS read-ahead off: with it on, every blob drags in megabytes past its own end.
                SafeFileHandle h = File.OpenHandle(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete,
                                                   FileOptions.RandomAccess);
                Span<byte> head = stackalloc byte[RustHost.P17AaSqliteHeaderBytes];
                if (RandomAccess.Read(h, head, 0) == head.Length
                    && RustHost.P17AaSqlitePageLayout(head, out uint pageSize, out uint usable))
                    f = new ShardFile(h, pageSize, usable);
                else
                    _log?.Info($"NwSyncReader: {path} has no readable SQLite header -- its blobs are read a page at a time");
                // A refused handle stays referenced too: see PrefetchState for why none is closed.
                st.Files[path] = f ?? new ShardFile(h, 0, 0);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                _log?.Info($"NwSyncReader: cannot open {path} for prefetch ({e.Message}) -- its blobs are read a page at a time");
                st.Files[path] = null;
            }
            return st.Files[path];
        }
    }

    /// <summary>Bring the blob stored for <paramref name="sha"/> in shard <paramref name="i"/> into the OS file cache.</summary>
    private static void Prefetch(Reader r, int i, byte* sha, bool background)
    {
        if (r.ShardFiles[i] is not { PageSize: > 0 } f || r.ShardRoot[i] == 0) return;
        IntPtr st = r.RowidStmt[i];
        EngineFn.Sqlite3Reset(st);
        EngineFn.Sqlite3BindText(st, 1, sha, HexLen, IntPtr.Zero);
        long rowid = 0;
        bool row = EngineFn.Sqlite3Step(st) == SqliteRow && ColumnLong(st, out rowid);
        EngineFn.Sqlite3Reset(st);
        if (!row) return;
        try
        {
            Span<byte> buf = r.PrefetchBuf;
            if (Locate(f, buf, r.ShardRoot[i], rowid, out uint first, out uint pages) && pages >= PrefetchMinPages)
                ReadChain(f, buf, first, pages, background);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            r.ShardFiles[i] = null;
            _log?.Info($"NwSyncReader: prefetch stopped for shard {i} on this thread ({e.Message}) -- its blobs are read a page at a time");
        }
    }

    private static bool Locate(ShardFile f, Span<byte> buf, uint root, long rowid, out uint first, out uint pages)
    {
        first = pages = 0;
        Span<byte> page = buf[..(int)f.PageSize];
        uint at = root;
        for (int depth = 0; depth < MaxTreeDepth; depth++)
        {
            int got = RandomAccess.Read(f.Handle, page, (at - 1L) * f.PageSize);
            RustP17AaSqlitePageStep s = RustHost.P17AaSqliteRowidStep(page[..got], at, f.Usable, rowid);
            if (s.Kind == RustHost.P17AaSqliteStepFound) { first = s.Page; pages = s.Pages; return true; }
            if (s.Kind != RustHost.P17AaSqliteStepChild) return false;
            at = s.Page;
        }
        return false;
    }

    /// <summary>A <paramref name="background"/> read gives way before each further request, its permit kept: no statement is open
    /// here, so nothing of the store is locked meanwhile, and a read the game waits for finds one request of this thread before
    /// it and not the rest of the blob.</summary>
    private static void ReadChain(ShardFile f, Span<byte> buf, uint first, uint pages, bool background)
    {
        long bytes = 0;
        uint at = first, left = pages, perRequest = PrefetchBytes / f.PageSize;
        for (int n = 0; n < PrefetchMaxRequests && left > 0 && at != 0; n++)
        {
            if (n > 0 && background) WaitBackgroundIo(acquirePermit: false);
            int got = RandomAccess.Read(f.Handle, buf[..(int)(Math.Min(left, perRequest) * f.PageSize)], (at - 1L) * f.PageSize);
            uint run = RustHost.P17AaSqliteOverflowRun(buf[..got], f.PageSize, at, out uint next);
            if (run == 0) break;
            bytes += got;
            left -= run;
            at = next;
        }
        Interlocked.Increment(ref _prefetch.Blobs);
        Interlocked.Add(ref _prefetch.Bytes, bytes);
    }

    // ---------------------------------------------------------------- self-check

    private const string LargeFixtureResRef = "cx_large";
    private const int LargeFixtureBytes = 100_000;
    private static readonly string LargeFixtureSha = new('d', HexLen);

    private static byte LargeFixtureByte(int i) => (byte)(i * 31 + (i >> 8));

    /// <summary>A framed blob long enough to need overflow pages. Its zstd frame holds one raw block, so the check needs no
    /// compressor: single segment, a four-byte content size, then the block marked last.</summary>
    private static byte[] LargeFixtureBlob()
    {
        const int FrameHeader = 12;
        const int Body = NsycHeader + ZstdSubHeader + FrameHeader;
        byte[] b = new byte[Body + LargeFixtureBytes];
        BitConverter.TryWriteBytes(b.AsSpan(0), NsycMagic);
        BitConverter.TryWriteBytes(b.AsSpan(4), NsycVersion);
        BitConverter.TryWriteBytes(b.AsSpan(8), ProviderZstd);
        BitConverter.TryWriteBytes(b.AsSpan(12), LargeFixtureBytes);
        BitConverter.TryWriteBytes(b.AsSpan(NsycHeader), 1);
        Span<byte> frame = b.AsSpan(NsycHeader + ZstdSubHeader);
        ReadOnlySpan<byte> magicAndDescriptor = [0x28, 0xb5, 0x2f, 0xfd, 0xa0];
        magicAndDescriptor.CopyTo(frame);
        BitConverter.TryWriteBytes(frame[5..], LargeFixtureBytes);
        int block = (LargeFixtureBytes << 3) | 1;
        frame[9] = (byte)block; frame[10] = (byte)(block >> 8); frame[11] = (byte)(block >> 16);
        for (int i = 0; i < LargeFixtureBytes; i++) b[Body + i] = LargeFixtureByte(i);
        return b;
    }

    /// <summary>The large fixture reads back whole, and its pages went through the prefetch.</summary>
    private static bool PrefetchSelfCheck(ExtenderLog log)
    {
        long blobs = Volatile.Read(ref _prefetch.Blobs), bytes = Volatile.Read(ref _prefetch.Bytes);
        bool ok = TryRead("cx_large"u8, FixtureResType, out byte* got, out int n) && n == LargeFixtureBytes;
        for (int i = 0; ok && i < n; i++) ok = got[i] == LargeFixtureByte(i);
        if (got != null) NativeMemory.Free(got);
        blobs = Volatile.Read(ref _prefetch.Blobs) - blobs;
        bytes = Volatile.Read(ref _prefetch.Bytes) - bytes;
        // All but the part the leaf page keeps, which is under one page.
        bool whole = blobs == 1 && bytes > LargeFixtureBytes - 4096;
        if (!ok || !whole)
            log.Always($"NwSyncReader.SelfCheck: FAILED -- the {LargeFixtureBytes}-byte fixture came back {(ok ? "whole" : "wrong")} "
                       + $"with {blobs} blob(s) / {bytes} byte(s) prefetched");
        return ok && whole;
    }

    /// <summary>Close the fixture store's files. No SQLite connection to them is left when this runs.</summary>
    private static void DropFixtureFiles(string dir)
    {
        PrefetchState st = _prefetch;
        lock (st.Gate)
        {
            foreach (string path in new List<string>(st.Files.Keys))
            {
                if (!path.StartsWith(dir, StringComparison.Ordinal)) continue;
                st.Files[path]?.Handle.Dispose();
                st.Files.Remove(path);
            }
            st.Blobs = st.Bytes = 0;
        }
    }

    /// <summary>Column 0 as an integer, through SQLite's own text conversion.</summary>
    private static bool ColumnLong(IntPtr st, out long value)
    {
        value = 0;
        byte* text = EngineFn.Sqlite3ColumnText(st, 0);
        int n = EngineFn.Sqlite3ColumnBytes(st, 0);
        return text != null && n > 0 && Utf8Parser.TryParse(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(text), out value, out _);
    }
}
