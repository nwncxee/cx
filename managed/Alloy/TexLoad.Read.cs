using System;
using System.Collections.Generic;
using System.IO;
using CX.Framework;
using Microsoft.Win32.SafeHandles;

namespace CX.Alloy;

/// <summary>A resource's <b>location</b> and the read of it, the pure half: no engine memory, no engine call, no
/// GL. Preview eligibility and read-window bounds delegate to Verus-verified Rust.</summary>
internal static class TexLoadRead
{
    internal const byte KindBif = 1, KindErf = 2, KindLoose = 3, KindNwSync = 5;
    internal const int MaxBytes = 256 << 20;

    internal readonly struct TexLocation
    {
        public readonly byte Kind;
        public readonly uint TableId;
        public readonly string Path;
        public readonly long Offset;
        public readonly int StoredSize;
        public readonly int PlainSize;
        public readonly bool Compressed;
        public readonly ushort ResType;

        public TexLocation(byte kind, uint tableId, string path, long offset, int storedSize, int plainSize, bool compressed, ushort resType)
        {
            Kind = kind; TableId = tableId; Path = path; Offset = offset;
            StoredSize = storedSize; PlainSize = plainSize; Compressed = compressed; ResType = resType;
        }

        public bool IsNull => Path == null;
    }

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
            if (!keep || fresh == null) return fresh;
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

        internal bool Read(in TexLocation loc, out ReadOnlySpan<byte> bytes, out string? why)
        {
            bytes = default;
            byte[]? got = ReadInto(loc, out int n, out why, 0, out _, out _);
            if (got == null) return false;
            bytes = new ReadOnlySpan<byte>(got, 0, n);
            return true;
        }

        internal bool ReadPreview(in TexLocation loc, int side, out ReadOnlySpan<byte> bytes,
                                  out DdsReader.Info info, out int origin)
        {
            bytes = default; info = default; origin = 0;
            if (!RustHost.P19TexLoadPreviewEligible(loc.Kind, loc.Compressed, loc.StoredSize, side)) return false;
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
                    want = RustHost.P19TexLoadValidateReadWindow(len, loc.Offset, loc.StoredSize);
                    if (want <= 0)
                    {
                        int rawWant = loc.StoredSize >= 0 ? loc.StoredSize : (int)Math.Min(len, MaxBytes + 1L);
                        why = rawWant <= 0 || rawWant > MaxBytes
                            ? $"stored size {rawWant}"
                            : $"{loc.Path} is {len} bytes, entry wants {rawWant} at {loc.Offset}";
                        if (keep) RemoveOpen(loc.Path, h);
                        if (keep && attempt + 1 < MaxAttempts && len > 0) continue;
                        return null;
                    }
                    int got;
                    try
                    {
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
