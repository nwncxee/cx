using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Content-overridable GLSL: the Alloy pipeline asks for each of its shaders by
/// <c>cx_*</c> resref and gets whatever a hak, <c>override/</c> or NWSync supplies -- or null, which
/// means the caller builds from its embedded default. Cold by construction: a program builds once per
/// session, so the string this allocates never lands in a frame.</summary>
internal static unsafe class ShaderResource
{
    /// <summary>Resource type of a .shd, read off the client's own <c>CResHelper&lt;CResSHD, 2069&gt;</c>.</summary>
    internal const ushort ResTypeShd = 2069;
    /// <summary>A CResRef is 16 bytes of null-padded ASCII; longer names cannot address a resource.</summary>
    internal const int ResRefBytes = 16;

    private static readonly IntPtr _resManSym = Native.Sym(SymbolMap.ExoResMan);

    /// <summary>True once the engine's resource manager exists: before it, every resource reads as absent.</summary>
    internal static bool ChainUp => _resManSym != IntPtr.Zero && *(IntPtr*)_resManSym != IntPtr.Zero;

    /// <summary>The GLSL a content author supplied for <paramref name="resref"/>, or null when nothing in the
    /// resource chain provides it (the common case). <b>OUR resrefs only</b> -- <c>cx_*</c>: where no
    /// <c>CRes</c> exists this makes a BARE one, and the engine reads a <c>.shd</c> back as a <c>CResSHD</c>,
    /// so a resref the engine also loads kills the client at its next shader compile.</summary>
    internal static string? Override(string resref, ExtenderLog? log)
    {
        bool cacheable = FreshLooseOverride == null && ChainUp;
        if (cacheable && _fresh.OverrideCache.TryGetValue(resref, out string? cached))
            return cached;
        string? result = OverrideUncached(resref, log);
        if (cacheable && Volatile.Read(ref _fresh.TransientRetryNeeded) == 0)
            _fresh.OverrideCache[resref] = result;
        return result;
    }

    private static string? OverrideUncached(string resref, ExtenderLog? log)
    {
        byte[]? b = Blob(resref, ResTypeShd, log);
        if (b == null) return null;
        if (ShaderBinary.IsModule(b))
        {
            log?.Info($"shader override: {resref}.shd is a SPIR-V module, not text -- "
                    + (SpirvArmed ? "the stage's own text still answers for its interface"
                                  : "IGNORED, set alloy.spirv=1 in cx.cfg to accept it"));
            return null;
        }
        if (b.Length > ShaderSource.MaxExpandedChars)
        {
            log?.Always($"shader override: refused {resref}.shd ({b.Length} bytes > {ShaderSource.MaxExpandedChars} byte ceiling)");
            return null;
        }
        // A BOM ahead of #version is a compile error, and an editor on Windows writes one without asking.
        string text = Encoding.UTF8.GetString(b).TrimStart('\uFEFF');
        log?.Info($"shader override: {resref}.shd from resman ({b.Length} bytes)");
        // its includes spliced as an embedded stage's are: unspliced, a block it includes reads as members named with
        // no block declaring them, and the stage contracts refuse it
        return ShaderSource.TryExpand(text, resref, out string? expanded) ? expanded : null;
    }

    /// <summary>Discard the per-module override cache on a module/content edge or shader hot-reload.</summary>
    internal static void ClearCache() => _fresh.OverrideCache.Clear();

    /// <summary>The raw SPIR-V a content author supplied for <paramref name="resref"/>, or null when the resource
    /// is absent, is GLSL text, or the <c>spirv</c> capability gate is off. What may be read off it is checked in
    /// <see cref="ShaderBinary.Validate"/>; the text machinery -- tokens, library splice, the stage contracts --
    /// reaches no module, so the author owns the interface it declares.</summary>
    internal static byte[]? OverrideSpirv(string resref, ExtenderLog? log)
    {
        if (!SpirvArmed) return null;
        byte[]? b = Blob(resref, ResTypeShd, log);
        return b != null && ShaderBinary.IsModule(b) ? b : null;
    }

    /// <summary>Restart gate: a binary stage is opted into, because none of the text machinery can audit one --
    /// only what <see cref="ShaderBinary.Validate"/> reads off the module itself.</summary>
    internal static bool SpirvArmed => Renderer.Spirv.Boot;

    private sealed class FreshLooseState
    {
        public Func<string, ushort, byte[]?>? Read;
        public readonly object Gate = new();
        public readonly TexLoadRead.Handles Handles = new();
        public int TransientRetryNeeded;
        public readonly Dictionary<string, string?> OverrideCache = new(StringComparer.OrdinalIgnoreCase);
    }

    private static readonly FreshLooseState _fresh = new();

    /// <summary>Consume and clear the transient-read retry flag raised when a loose shader override failed to open.</summary>
    internal static bool TakeTransientRetry() => Interlocked.Exchange(ref _fresh.TransientRetryNeeded, 0) != 0;

    /// <summary>Self-check seam: when non-null, supplies fresh on-disk bytes for loose shader files without engine handles.</summary>
    internal static Func<string, ushort, byte[]?>? FreshLooseOverride
    {
        get => _fresh.Read;
        set => _fresh.Read = value;
    }

    /// <summary>Read loose or uncompressed archive on-disk bytes directly when <paramref name="resref"/> at <paramref name="resType"/>
    /// resolves in the resource chain, bypassing stale <c>CExoResMan</c> / <c>AurResGet</c> RAM caches.</summary>
    internal static byte[]? TryReadFreshLoose(string resref, ushort resType)
        => TryReadFreshLoose(resref, resType, out _, null);

    /// <inheritdoc cref="TryReadFreshLoose(string, ushort)"/>
    internal static byte[]? TryReadFreshLoose(string resref, ushort resType, out bool foundOnDisk, ExtenderLog? log = null)
    {
        if (FreshLooseOverride != null)
        {
            byte[]? ov = FreshLooseOverride(resref, resType);
            foundOnDisk = ov != null;
            return ov;
        }
        foundOnDisk = false;
        if (string.IsNullOrEmpty(resref) || resref.Length > ResRefBytes || !ResLocate.Attach(out _)) return null;
        ResRef name = ResRef.Of(resref);
        if (!ResLocate.Find(&name, resType, out IntPtr table, out IntPtr entry)) return null;
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        if (!ResLocate.Locate(table, entry, resId, out TexLoadRead.TexLocation loc, out _, out _, allowResident: true)) return null;
        if (loc.Compressed || string.IsNullOrEmpty(loc.Path)) return null;
        if (loc.Kind == TexLoadRead.KindNwSync)
        {
            if (!NwSyncReader.Armed) return null;
            Span<byte> res = stackalloc byte[loc.Path.Length];
            Encoding.ASCII.GetBytes(loc.Path, res);
            if (NwSyncReader.TryRead(res, loc.ResType, out byte* blob, out int size))
            {
                foundOnDisk = true;
                try
                {
                    byte[] raw = new byte[size];
                    Marshal.Copy((IntPtr)blob, raw, 0, size);
                    return raw;
                }
                finally { NativeMemory.Free(blob); }
            }
            // NWSync blobs are immutable content-addressed entries, so a reader miss (e.g. multiple active
            // manifests or a transient SQLite open failure) can safely fall back to CExoResMan / AurResGet.
            log?.Info($"ShaderResource: fresh NWSync read of '{resref}' missed -- falling back to CExoResMan");
            return null;
        }
        if (loc.Kind != TexLoadRead.KindLoose && loc.Kind != TexLoadRead.KindErf && loc.Kind != TexLoadRead.KindBif)
            return null;
        foundOnDisk = true;
        string? why;
        lock (_fresh.Gate)
        {
            if (_fresh.Handles.Read(loc, out ReadOnlySpan<byte> raw, out why)) return raw.ToArray();
        }
        if (loc.Kind == TexLoadRead.KindLoose) Volatile.Write(ref _fresh.TransientRetryNeeded, 1);
        log?.Always($"ShaderResource: fresh read of '{resref}' failed ({why ?? "unknown I/O error"}) -- refusing stale CExoResMan cache");
        return null;
    }

    /// <summary>The raw bytes behind <paramref name="resref"/> at <paramref name="type"/>, or null when nothing supplies
    /// it. Our own resrefs only (a <c>cx*</c> name the engine never loads): see <see cref="Override"/>. Main thread, cold.</summary>
    internal static byte[]? Blob(string resref, ushort type, ExtenderLog? log)
    {
        byte[]? fresh = TryReadFreshLoose(resref, type, out bool foundOnDisk, log);
        if (fresh != null) return fresh;
        if (foundOnDisk) return null;
        if (_resManSym == IntPtr.Zero || EngineFn.ResManExists == null || EngineFn.ResManGetResObject == null
            || EngineFn.ResManSetResObject == null || EngineFn.ResManDemand == null || EngineFn.ResManRelease == null
            || EngineFn.ResManReleaseObj == null || EngineFn.CResCtor == null || EngineFn.OperatorNew == null
            || resref.Length > ResRefBytes) return null;
        IntPtr resMan = *(IntPtr*)_resManSym;
        if (resMan == IntPtr.Zero) return null;

        ResRef name = ResRef.Of(resref);
        ResRef* rr = &name;
        if (EngineFn.ResManExists(resMan, rr, type, null) == 0) return null;   // size out-param is null-checked there

        IntPtr res = EngineFn.ResManGetResObject(resMan, rr, type);
        if (res == IntPtr.Zero)
        {
            // First ask for this resource: no CRes exists yet, so make one exactly as CResHelper does --
            // sizeof(CRes) is a SIZE, and there is no object to view until operator new has returned one.
            res = EngineFn.OperatorNew((nuint)EngineLayout.SizeOfCRes);
            if (res == IntPtr.Zero) return null;
            EngineFn.CResCtor(res);
            EngineFn.ResManSetResObject(resMan, rr, type, res);   // seeds the refcount at 1, like GetResObject's bump
        }
        EngineFn.ResManDemand(resMan, res);

        var cres = new CRes(res);
        byte* data = (byte*)cres.Data;
        int size = cres.Size;
        byte[]? bytes = null;
        if (data != null && size > 0) { bytes = new byte[size]; new Span<byte>(data, size).CopyTo(bytes); }

        EngineFn.ResManRelease(resMan, res);
        // Second arg is ReleaseResObject's "do not queue for freeing"; CResHelper::ClearResHelper passes
        // exactly this predicate -- GetData() == 0, i.e. nothing was ever serviced, so there is nothing to free.
        EngineFn.ResManReleaseObj(resMan, res, data == null ? (byte)1 : (byte)0);

        return bytes;
    }

    /// <summary>Expand the sizing tokens an Alloy pipeline source may carry, so a shipped .shd tracks the
    /// CPU-side constants rather than freezing a copy of them: lights per cluster, the cluster sort array,
    /// mover spheres per cube slot, cube slots, compute workgroup size, the engine's sRGB exponent, the SMAA
    /// preset and the hosted post chain's option mask and quality. Applied to every stage that compiles.</summary>
    internal static string Tokens(string src) => src
        .Replace("$CAP$", AlloyLights.ClusterCap.ToString())
        .Replace("$SORT$", AlloyLights.SortCap.ToString())
        .Replace("$DYNSPH$", CasterPass.DynSpheres.ToString())
        .Replace("$CUBES$", CasterPass.MaxCubes.ToString())
        .Replace("$GROUP$", AlloyLights.GroupSize.ToString())
        .Replace("$SRGB$", AlloyLights.SrgbGamma.ToString("0.0#", CultureInfo.InvariantCulture))
        .Replace("$AA$", SmaaStage.Level.ToString())
        .Replace("$POSTMASK$", FbPostStage.BuildMask.ToString())
        .Replace("$SQM$", FbPostStage.BuildQuality.ToString());
}
