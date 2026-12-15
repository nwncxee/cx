using System;
using System.Collections.Generic;
using System.IO;
using Microsoft.Win32.SafeHandles;

namespace CX.Alloy;

/// <summary>A resource's <b>location</b> and the read of it, the pure half: no engine memory, no engine call, no
/// GL. It all runs on the <c>cx-load</c> worker off a record the main thread filled in for it, which is what
/// makes the read safe off the main thread at all -- <c>CExoResMan</c> is not thread-safe: its <c>Malloc</c>
/// evicts from a shared budget and every container shares one seekable <c>CExoFile*</c>.</summary>
internal static class TexLoadRead
{
    /// <summary><c>RESID[0]</c>, the source kind the engine's own <c>Demand</c> and <c>ReadRaw</c> switch on.
    /// Written by the four <c>AddKey</c> literals in <c>CExoKeyTable::Add*Contents</c>.</summary>
    internal const byte KindBif = 1, KindErf = 2, KindLoose = 3, KindNwSync = 5;

    /// <summary>Largest resource this reader will pull in one go: past any shipped texture, and a wall against a
    /// corrupt size field turning into a multi-gigabyte allocation on a worker.</summary>
    internal const int MaxBytes = 256 << 20;

    /// <summary>Where a resource's bytes live, resolved from the ResMan tables without reading them. A VALUE
    /// record by construction: a <c>CKeyTableEntry*</c> is not a stable handle (<c>AllocateTable</c> reallocates
    /// the array on any rebuild), so nothing here may point into engine memory.</summary>
    internal readonly struct TexLocation
    {
        /// <summary><see cref="KindBif"/>, <see cref="KindErf"/>, <see cref="KindLoose"/>, or <see cref="KindNwSync"/>
        /// (then <see cref="Path"/> is the lowercase resref).</summary>
        public readonly byte Kind;
        /// <summary>The owning table's id (<c>RESID[2]</c>), re-checked before a finished read is published.</summary>
        public readonly uint TableId;
        /// <summary>Absolute filename, from <c>CExoAliasList::ResolveFileName</c> on the main thread.</summary>
        public readonly string Path;
        /// <summary>Byte offset of the stored resource; 0 for a loose file.</summary>
        public readonly long Offset;
        /// <summary>Bytes on disk, compressed if <see cref="Compressed"/>; -1 means "the whole file".</summary>
        public readonly int StoredSize;
        /// <summary>Bytes after decompression -- what <c>GetResourceSize</c> answers.</summary>
        public readonly int PlainSize;
        /// <summary>The entry is XRES/zstd-packed, which this reader refuses (see <see cref="Read"/>).</summary>
        public readonly bool Compressed;
        /// <summary>The restype actually found, off the key entry.</summary>
        public readonly ushort ResType;

        public TexLocation(byte kind, uint tableId, string path, long offset, int storedSize, int plainSize, bool compressed, ushort resType)
        {
            Kind = kind; TableId = tableId; Path = path; Offset = offset;
            StoredSize = storedSize; PlainSize = plainSize; Compressed = compressed; ResType = resType;
        }

        public bool IsNull => Path == null;
    }

    /// <summary>One worker's open files: one long-lived handle per BIF and per hak, which is what turns the
    /// engine's <c>fopen</c>/<c>fclose</c> pair per resource into a single positional read. A loose file is
    /// opened and closed per read, as the engine opens a fresh <c>CExoFile</c> for one. Worker-thread only.</summary>
    internal sealed class Handles : IDisposable
    {
        private sealed class HandleGenState
        {
            public long Gen;
            public readonly object RegistryGate = new();
            public readonly List<WeakReference<Handles>> Live = new();
        }
        private static readonly HandleGenState _gen = new();

        private readonly bool _registered;
        private readonly object _gate = new();
        private readonly Dictionary<string, SafeFileHandle?> _open = new(StringComparer.Ordinal);
        /// <summary>The one read buffer, grown to the largest resource seen: a managed array per texture would put
        /// large-object allocations on the worker, and NativeAOT's GC stops the main thread for them.</summary>
        private byte[] _buf = Array.Empty<byte>();
        private long _seenGen = System.Threading.Volatile.Read(ref _gen.Gen);

        public Handles() : this(register: true) { }

        internal Handles(bool register)
        {
            _registered = register;
            if (!register) return;
            lock (_gen.RegistryGate)
            {
                PruneDeadLocked();
                _gen.Live.Add(new WeakReference<Handles>(this));
            }
        }

        private static void PruneDeadLocked()
        {
            for (int i = _gen.Live.Count - 1; i >= 0; i--)
                if (!_gen.Live[i].TryGetTarget(out _)) _gen.Live.RemoveAt(i);
        }

        /// <summary>Invalidate every worker's cached archive file handles and immediately close idle handles so
        /// Windows does not leave deleted or replaced <c>.hak</c>/<c>.erf</c> paths in <c>STATUS_DELETE_PENDING</c>.</summary>
        internal static void InvalidateAll()
        {
            System.Threading.Interlocked.Increment(ref _gen.Gen);
            List<Handles> snapshot;
            lock (_gen.RegistryGate)
            {
                PruneDeadLocked();
                snapshot = new List<Handles>(_gen.Live.Count);
                for (int i = 0; i < _gen.Live.Count; i++)
                    if (_gen.Live[i].TryGetTarget(out Handles? target)) snapshot.Add(target);
            }
            for (int i = 0; i < snapshot.Count; i++) snapshot[i].CloseOpenHandles();
        }

        /// <summary>Cap on long-lived handles: a session sees a few dozen containers, and a table rebuild can
        /// walk the set. ponytail: past it ALL are closed and reopened on demand; an LRU if that ever churns.</summary>
        private const int MaxOpen = 128;

        private SafeFileHandle? Open(string path, bool keep, out bool uncached, out bool addedRef)
        {
            uncached = !keep;
            addedRef = false;
            if (keep)
            {
                lock (_gate)
                {
                    if (_open.TryGetValue(path, out SafeFileHandle? cached) && cached != null && !cached.IsInvalid && !cached.IsClosed)
                    {
                        try
                        {
                            cached.DangerousAddRef(ref addedRef);
                            return cached;
                        }
                        catch (ObjectDisposedException)
                        {
                            addedRef = false;
                            _open.Remove(path);
                        }
                    }
                }
            }
            long genBefore = System.Threading.Volatile.Read(ref _gen.Gen);
            SafeFileHandle? fresh = null;
            try { fresh = File.OpenHandle(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            catch (ArgumentException) { }
            if (!keep || fresh == null) return fresh;   // a failed open is retried next time, not cached
            if (System.Threading.Volatile.Read(ref _gen.Gen) != genBefore)
            {
                uncached = true;
                return fresh;
            }
            lock (_gate)
            {
                if (System.Threading.Volatile.Read(ref _gen.Gen) != genBefore)
                {
                    uncached = true;
                    return fresh;
                }
                if (_open.Count >= MaxOpen) CloseOpenLocked();
                if (_open.TryGetValue(path, out SafeFileHandle? prev) && prev != null && !ReferenceEquals(prev, fresh))
                    prev.Dispose();
                _open[path] = fresh;
                try
                {
                    fresh.DangerousAddRef(ref addedRef);
                }
                catch (ObjectDisposedException)
                {
                    addedRef = false;
                    uncached = true;
                    _open.Remove(path);
                }
            }
            return fresh;
        }

        /// <summary>The resource's bytes (valid until the next read), or false with <paramref name="why"/> set.
        /// Every refusal is a reason a caller logs and counts: nothing here falls back quietly.</summary>
        internal bool Read(in TexLocation loc, out ReadOnlySpan<byte> bytes, out string? why)
        {
            bytes = default;
            byte[]? got = ReadInto(loc, out int n, out why, 0, out _, out _);
            if (got == null) return false;
            bytes = new ReadOnlySpan<byte>(got, 0, n);
            return true;
        }

        // A second positional read only pays off for substantial DDS entries in local archives.
        // Never range-read NWSync blobs, loose files, compressed entries or other formats.
        internal bool ReadPreview(in TexLocation loc, int side, out ReadOnlySpan<byte> bytes,
                                  out DdsReader.Info info, out int origin)
        {
            bytes = default; info = default; origin = 0;
            if ((loc.Kind != KindErf && loc.Kind != KindBif) || loc.Compressed || loc.StoredSize < (512 << 10) || side <= 0) return false;
            byte[]? got = ReadInto(loc, out int n, out _, side, out info, out origin);
            if (got == null) return false;
            bytes = got.AsSpan(0, n);
            return true;
        }

        private byte[]? ReadInto(in TexLocation loc, out int want, out string? why, int side,
                                 out DdsReader.Info info, out int origin)
        {
            why = null; want = 0; info = default; origin = 0;
            Span<byte> header = side > 0 ? stackalloc byte[DdsReader.Dx10Header] : default;
            long curGen = System.Threading.Volatile.Read(ref _gen.Gen);
            if (_seenGen != curGen)
            {
                _seenGen = curGen;
                CloseOpenHandles();
            }
            if (loc.IsNull) { why = "no location"; return null; }
            if (loc.Compressed)
            {
                // ponytail: XRES (ReadNWCompressedBuffer @0x533a90) refused; no shipped BIF/hak sets the flag.
                why = "XRES/zstd-packed";
                return null;
            }
            bool keep = loc.Kind != KindLoose;
            const int MaxAttempts = 3;
            for (int attempt = 0; attempt < MaxAttempts; attempt++)
            {
                SafeFileHandle? h = Open(loc.Path, keep, out bool uncached, out bool addedRef);
                if (h == null || h.IsInvalid || h.IsClosed)
                {
                    if (addedRef && h != null) h.DangerousRelease();
                    else if (h != null && (!keep || uncached)) h.Dispose();
                    if (keep && attempt + 1 < MaxAttempts) { if (h != null) RemoveOpen(loc.Path, h); continue; }
                    why = $"cannot open {loc.Path}";
                    return null;
                }
                bool disposeAfter = !addedRef && (!keep || uncached);
                try
                {
                    long len;
                    try { len = RandomAccess.GetLength(h); }
                    catch (ObjectDisposedException)
                    {
                        RemoveOpen(loc.Path, h);
                        if (keep && attempt + 1 < MaxAttempts) continue;
                        why = "handle closed";
                        return null;
                    }
                    catch (IOException e) { why = e.Message; if (keep) RemoveOpen(loc.Path, h); return null; }
                    want = loc.StoredSize >= 0 ? loc.StoredSize : (int)Math.Min(len, MaxBytes + 1L);
                    if (want <= 0 || want > MaxBytes)
                    {
                        why = $"stored size {want}";
                        if (keep) RemoveOpen(loc.Path, h);
                        if (keep && attempt + 1 < MaxAttempts && len > 0) continue;
                        return null;
                    }
                    if (loc.Offset < 0 || loc.Offset > len - want)
                    {
                        why = $"{loc.Path} is {len} bytes, entry wants {want} at {loc.Offset}";
                        if (keep) RemoveOpen(loc.Path, h);
                        if (keep && attempt + 1 < MaxAttempts) continue;
                        return null;
                    }
                    int got;
                    try
                    {
                        // Header and payload use the very same retained handle. A short read or
                        // unavailable preview returns to the original full-resource path.
                        if (side > 0)
                        {
                            if (RandomAccess.Read(h, header, loc.Offset) != header.Length
                                || !DdsReader.PreviewWindow(header, want, side, out info, out origin, out int window))
                                return null;
                            want = window;
                        }
                        if (_buf.Length < want) _buf = new byte[want];
                        got = RandomAccess.Read(h, _buf.AsSpan(0, want), loc.Offset + origin);
                    }
                    catch (ObjectDisposedException)
                    {
                        RemoveOpen(loc.Path, h);
                        if (keep && attempt + 1 < MaxAttempts) continue;
                        why = "handle closed";
                        return null;
                    }
                    catch (IOException e) { why = e.Message; if (keep) RemoveOpen(loc.Path, h); return null; }
                    if (got != want)
                    {
                        if (keep)
                        {
                            RemoveOpen(loc.Path, h);
                            if (attempt + 1 < MaxAttempts) continue;
                        }
                        why = $"read {got} of {want} bytes at {loc.Offset}";
                        return null;
                    }
                    return _buf;
                }
                finally
                {
                    if (addedRef) h.DangerousRelease();
                    else if (disposeAfter) h.Dispose();
                }
            }
            why = $"cannot open {loc.Path}";
            return null;
        }

        private void RemoveOpen(string path, SafeFileHandle expected)
        {
            lock (_gate)
            {
                if (_open.TryGetValue(path, out SafeFileHandle? cur) && ReferenceEquals(cur, expected))
                {
                    _open.Remove(path);
                    cur.Dispose();
                }
            }
        }

        private void CloseOpenHandles()
        {
            lock (_gate) CloseOpenLocked();
        }

        private void CloseOpenLocked()
        {
            foreach (var kv in _open) kv.Value?.Dispose();
            _open.Clear();
        }

        public void Dispose()
        {
            CloseOpenHandles();
            if (!_registered) return;
            lock (_gen.RegistryGate)
            {
                for (int i = _gen.Live.Count - 1; i >= 0; i--)
                    if (!_gen.Live[i].TryGetTarget(out Handles? t) || ReferenceEquals(t, this))
                        _gen.Live.RemoveAt(i);
            }
        }
    }
}
