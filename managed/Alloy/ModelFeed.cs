using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy;

/// <summary>The session's <see cref="IModelSource"/> -- the engine half of the model cache's read, so that
/// <c>Alloy/Mdl/</c> stays buildable with no client. <see cref="ResLocate"/> turns the engine's own
/// <c>GetKeyEntry</c> lookup into a value record on the MAIN thread (its precedence IS the engine's) and a worker
/// reads the bytes. A RESIDENT entry is the one refusal: its pointer is not one a worker may keep.</summary>
internal static unsafe partial class ModelFeed
{
    /// <summary>The model restype, as <c>CResHelper&lt;CResMDL, 2002&gt;</c> declares it.</summary>
    private const ushort MdlResType = 2002;
    /// <summary>A tile's walkmesh is a SEPARATE resource under the same resref: restype 2016 (<c>wok</c>,
    /// <c>0x7e0</c> in the engine's own extension table @0x4157b0). It is asked for as
    /// <c>&lt;resref&gt;.wok</c> so the model cache keys, refcounts and evicts it exactly like a model --
    /// one entry per distinct walkmesh, shared by every placement of that tile.</summary>
    internal const string WokSuffix = ".wok";
    private const ushort WokResType = 2016;

    /// <summary>Split a cache key into the resref the containers know and the restype to ask for.</summary>
    private static ushort TypeOf(string resref, out string name)
    {
        if (!string.IsNullOrEmpty(resref) && resref.Length <= 64)
        {
            Span<byte> buf = stackalloc byte[256];
            int n = Encoding.UTF8.GetBytes(resref, buf);
            if (RustHost.P18SaModelFeedSplitKey(buf[..n], out RustSaModelKeySplit sp))
            {
                name = sp.IsWok != 0 ? resref[..^WokSuffix.Length] : resref;
                return sp.ResType;
            }
        }
        if (resref.EndsWith(WokSuffix, StringComparison.OrdinalIgnoreCase))
        { name = resref[..^WokSuffix.Length]; return WokResType; }
        name = resref;
        return MdlResType;
    }
    private static ExtenderLog? _log;
    private static Source? _source;
    private static long _resident, _nwsyncOff, _refused, _bytes, _ascii, _moved;
    /// <summary>The engine-read fallback's tally: models it served, and models the engine could not find either.</summary>
    private sealed class RecoveryState { public long Reads, Misses; }
    private static RecoveryState _recovery = new();
    /// <summary>The extension the engine's own read (<see cref="ResLocate.EngineRead"/>) takes for a model. A
    /// walkmesh has none: <c>CAuroraInterface::GetResource</c> serves models, materials, shaders, textures and TXI.</summary>
    private const string MdlExt = ".mdl";

    /// <summary>Install the feed if the engine lookup can answer at all. A client where it cannot keeps the
    /// cache with NO source, which refuses every parse loudly rather than inventing one.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        // The cache takes the log FIRST and unconditionally: a session where the feed cannot attach is exactly
        // the session whose refusals have to be readable, and the cache's own log would be null below.
        ModelCache.Attach(log);
        FrameRegistry.Global.Register(FramePhase.Start, 21, ModelCache.FrameEdge, "ModelCache.frameEdge", log);
        if (!ResLocate.Attach(out string? why))
        {
            log.Always($"ModelFeed: stood down -- {why}; the model cache has no source this session, and every "
                     + "acquire is a counted refusal (nosource on the [models] line)");
            return;
        }
        _source ??= new Source();
        ModelCache.SetSource(_source);
        ModelCache.SetSyncWaitHooks(NwSyncReader.BeginForeground, NwSyncReader.EndForeground);
    }

    /// <summary>What <see cref="Source.Locate"/> hands the worker: a value record by construction, exactly as
    /// <see cref="TexLocation"/> is.</summary>
    private sealed class Token
    {
        /// <summary>The restype this token was located under: 2002 for a model, 2016 for a tile walkmesh.</summary>
        public ushort Type;
        public string Name = "";
        public TexLocation Loc;
        /// <summary>Optional matching <c>&lt;resref&gt;.mtr</c> located on the game thread so the <c>cx-model</c>
        /// worker reads it and builds tangents off the main thread before <see cref="MtrFeed.Warm"/> runs.</summary>
        public TexLocation MtrLoc;
        public int MtrGen;
        /// <summary>Speculative per-mesh <c>.mtr</c> and <c>.shd</c> payloads read off-thread from NWSync during
        /// <see cref="Source.Build"/>, validated against engine resource precedence on the game thread in
        /// <see cref="Source.StillValid"/> before committing into <see cref="MtrFeed"/>.</summary>
        public List<(string Name, byte[] Data)>? WorkerMtrs;
        public List<(string Name, string? Text)>? WorkerShds;
        public List<string>? WorkerAbsentMtrs;
        /// <summary>The <c>RESID</c> the location was taken from. <see cref="Source.StillValid"/> re-proves it
        /// on the main thread before the parsed model is filed, so a resref aliased or a key table rebuilt
        /// mid-read costs a counted miss and not stale bytes under the right name.</summary>
        public uint R0, R1, R2, R3;
        /// <summary>The resref in the engine's 17-byte shape, for the re-prove.</summary>
        public ResRef Ref;
        /// <summary><see cref="TexRegistry.LooseStamp"/> of a loose file, taken before the read: a file saved since is
        /// another file.</summary>
        public long Stamp;
        /// <summary>The parser had the file's bytes and refused them.</summary>
        public bool Refused;
        /// <summary>No worker can read it (an NWSync entry with the reader down): the parse refuses at once and
        /// <see cref="Source.Recover"/> reads it through the engine.</summary>
        public bool EngineOnly;
    }

    private sealed class Source : IModelSource
    {
        /// <summary>Main thread: the engine's own lookup, snapshotted.</summary>
        public object? Locate(string resref, out string? why)
        {
            ushort type = TypeOf(resref, out resref);
            why = null;
            ResRef name = ResRef.Of(resref);
            if (!ResLocate.Find(&name, type, out IntPtr table, out IntPtr entry))
            { why = "no key-table entry"; return null; }
            uint* resId = stackalloc uint[ResLocate.ResIdWords];
            if (!ResLocate.Locate(table, entry, resId, out TexLocation loc, out string? w, out ResLocate.Source src, allowResident: true))
            {
                if (src == ResLocate.Source.NwSync)
                {
                    _nwsyncOff++;
                    why = w ?? "NWSync reader unavailable";
                    if (type == MdlResType)
                        return new Token { Name = resref, Ref = name, Type = type, Loc = loc, EngineOnly = true,
                                           R0 = resId[0], R1 = resId[1], R2 = resId[2], R3 = resId[3] };
                }
                else { _refused++; why = w ?? "cannot locate"; }
                return null;
            }
            TexLocation mtrLoc = default;
            int mtrGen = type == MdlResType && MtrFeed.Armed ? MtrFeed.Generation : 0;
            if (type == MdlResType && MtrFeed.Armed && !MtrFeed.IsKnown(resref))
            {
                if (ResLocate.Find(&name, MtrFeed.MtrResType, out IntPtr mtrTable, out IntPtr mtrEntry))
                {
                    uint* mtrId = stackalloc uint[ResLocate.ResIdWords];
                    if (ResLocate.Locate(mtrTable, mtrEntry, mtrId, out TexLocation foundMtr, out _, out _, allowResident: true))
                        mtrLoc = foundMtr;
                }
                else
                {
                    MtrFeed.NoteAbsent(resref);
                }
            }
            return new Token { Name = resref, Ref = name, Type = type, Loc = loc, MtrLoc = mtrLoc, MtrGen = mtrGen,
                               Stamp = loc.Kind == KindLoose ? TexRegistry.LooseStamp(loc.Path) : 0,
                               R0 = resId[0], R1 = resId[1], R2 = resId[2], R3 = resId[3] };
        }

        /// <summary>Game thread, at the publish: ask the engine's lookup again and compare the <c>RESID</c>.
        /// <see cref="ResLocate.StillAt"/> is that comparison, and it is what turns a resref aliased under us
        /// (or a key table rebuilt) into a miss rather than the wrong model under the right name. Also validates
        /// and commits any speculative worker-read per-mesh <c>.mtr</c>/<c>.shd</c> files whose winning container
        /// in the engine's resource chain is NWSync.</summary>
        public bool StillValid(object token, out string? why)
        {
            var t = (Token)token;
            ResRef name = t.Ref;
            if (!ResLocate.StillAt(&name, t.Type, t.R0, t.R1, t.R2, t.R3))
            {
                t.WorkerMtrs = null;
                t.WorkerShds = null;
                t.WorkerAbsentMtrs = null;
                _moved++;
                why = "the resource lookup no longer lands on the RESID it was read from";
                return false;
            }
            CommitWorkerMtrs(t);
            why = null;
            return true;
        }

        private static void CommitWorkerMtrs(Token t)
        {
            if (t.WorkerShds != null)
            {
                for (int i = 0; i < t.WorkerShds.Count; i++)
                {
                    var (shdName, text) = t.WorkerShds[i];
                    if (MtrFeed.IsShaderKnown(shdName)) continue;
                    byte kind = ResLocate.WinningKind(shdName, ShaderResource.ResTypeShd);
                    if (text != null ? kind == KindNwSync : kind == 0)
                        MtrFeed.AcceptWorkerShader(shdName, text, t.MtrGen);
                }
                t.WorkerShds = null;
            }
            if (t.WorkerMtrs != null)
            {
                for (int i = 0; i < t.WorkerMtrs.Count; i++)
                {
                    var (matName, data) = t.WorkerMtrs[i];
                    if (MtrFeed.IsKnown(matName)) continue;
                    if (ResLocate.WinningKind(matName, MtrFeed.MtrResType) == KindNwSync)
                        MtrFeed.AcceptWorkerBytes(matName, data, t.MtrGen, allowWithCachedShaders: true);
                }
                t.WorkerMtrs = null;
            }
            if (t.WorkerAbsentMtrs != null)
            {
                for (int i = 0; i < t.WorkerAbsentMtrs.Count; i++)
                {
                    string matName = t.WorkerAbsentMtrs[i];
                    if (!MtrFeed.IsKnown(matName) && ResLocate.WinningKind(matName, MtrFeed.MtrResType) == 0)
                        MtrFeed.NoteAbsent(matName);
                }
                t.WorkerAbsentMtrs = null;
            }
        }

        /// <summary>Worker: read, parse. Touches no engine memory
        /// -- the location was copied for it -- and no GL.</summary>
        public ModelDef? Parse(object token, out string? why)
        {
            why = null;
            var t = (Token)token;
            ReadOnlySpan<byte> raw;
            if (t.EngineOnly) { why = "the NWSync reader is down"; return null; }
            if (!t.MtrLoc.IsNull && !MtrFeed.IsKnown(t.Name))
                LoadWorkerMtr(t);
            if (t.Loc.Kind == KindNwSync)
            {
                Span<byte> nm = stackalloc byte[t.Loc.Path.Length];
                System.Text.Encoding.ASCII.GetBytes(t.Loc.Path, nm);
                if (!NwSyncReader.TryRead(nm, t.Type, out byte* data, out int size, background: false))
                { why = "NWSync: no row"; return null; }
                try { return Build(t, new ReadOnlySpan<byte>(data, size), out why); }
                finally { NativeMemory.Free(data); }
            }
            if (!(_handles ??= new Handles()).Read(t.Loc, out raw, out why)) return null;
            return Build(t, raw, out why);
        }

        private static void LoadWorkerMtr(Token t)
        {
            if (t.MtrLoc.Kind == KindNwSync)
            {
                if (!NwSyncReader.Armed) return;
                Span<byte> nm = stackalloc byte[t.MtrLoc.Path.Length];
                System.Text.Encoding.ASCII.GetBytes(t.MtrLoc.Path, nm);
                if (!NwSyncReader.TryRead(nm, t.MtrLoc.ResType, out byte* blob, out int size, background: false)) return;
                byte[] copy = new byte[size];
                try { Marshal.Copy((IntPtr)blob, copy, 0, size); }
                finally { NativeMemory.Free(blob); }
                MtrFeed.AcceptWorkerBytes(t.Name, copy, t.MtrGen);
                return;
            }
            if ((_handles ??= new Handles()).Read(t.MtrLoc, out ReadOnlySpan<byte> raw, out _))
                MtrFeed.AcceptWorkerBytes(t.Name, raw.ToArray(), t.MtrGen);
        }

        /// <summary>Game thread: the engine's own model read, for a model the worker could not read -- an NWSync
        /// store CX cannot open, or a row its reader does not find. Walkmeshes stay refused, and so does a file whose
        /// bytes the parser had and refused: this thread does not read and parse them again.</summary>
        public ModelDef? Recover(object token, out string? why)
        {
            var t = (Token)token;
            if (t.Refused) { why = "the worker had its bytes"; return null; }
            if (t.Type != MdlResType) { why = "a walkmesh has no engine read to fall back on"; return null; }
            byte[]? bytes = ResLocate.EngineRead(t.Name, MdlExt);
            if (bytes == null) { _recovery.Misses++; why = "the engine's own read found nothing either"; return null; }
            _recovery.Reads++;
            return Build(t, bytes, out why);
        }

        /// <summary>A file the parser refused is refused for as long as the lookup lands on it and nobody saved it.</summary>
        public bool StillRefused(object refused, object now)
        {
            Token a = (Token)refused, b = (Token)now;
            return a.Refused && a.Type == b.Type && (a.R0, a.R1, a.R2, a.R3) == (b.R0, b.R1, b.R2, b.R3)
                && TexRegistry.SameSource(in a.Loc, a.Stamp, in b.Loc, b.Stamp);
        }

        private static ModelDef? Build(Token t, ReadOnlySpan<byte> raw, out string? why)
        {
            ModelDef? m = Build(t, raw, out why, out bool forGood);
            if (m != null) return m;
            t.Refused = forGood;
            // the cache keeps the token of a refusal, which needs none of what the worker read beside the model
            (t.WorkerMtrs, t.WorkerShds, t.WorkerAbsentMtrs) = (null, null, null);
            return null;
        }

        private static ModelDef? Build(Token t, ReadOnlySpan<byte> raw, out string? why, out bool forGood)
        {
            why = null;
            forGood = false;
            if (raw.Length == 0) { why = "no bytes"; return null; }
            if (raw.Length > MdlParser.MaxModelBytes)
            {
                forGood = true;
                why = $"model exceeds {MdlParser.MaxModelBytes} byte ceiling ({raw.Length} bytes)";
                return null;
            }
            System.Threading.Interlocked.Add(ref _bytes, raw.Length);
            if (Ascii(raw)) System.Threading.Interlocked.Increment(ref _ascii);
            // The name is NOT set here: the cache files the model under the resref it was asked for and
            // counts a file whose internal name disagrees (its Publish), so overwriting it here would hide
            // exactly the case the engine logs as "Model Names Differ".
            bool specMtr = t.Type == MdlResType && MtrFeed.Armed && NwSyncReader.Armed;
            if (!specMtr)
                return MdlParser.Parse(raw, t.Name, out why, out forGood);
            try
            {
                return MdlParser.Parse(raw, t.Name, out why, out forGood, names => SpeculativeReadMtrs(t, names));
            }
            finally
            {
                MtrFeed.SetWorkerHints(null);
            }
        }

        private static void SpeculativeReadMtrs(Token t, List<string> materials)
        {
            Dictionary<string, int>? hints = null;
            HashSet<string>? seen = null;
            foreach (string matName in materials)
            {
                if (matName.Length > ShaderResource.ResRefBytes) continue;
                if (MtrFeed.IsKnown(matName)) continue;
                seen ??= new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                if (!seen.Add(matName)) continue;

                Span<byte> ascii = stackalloc byte[matName.Length];
                System.Text.Encoding.ASCII.GetBytes(matName, ascii);
                if (!NwSyncReader.TryRead(ascii, MtrFeed.MtrResType, out byte* blob, out int size, background: false))
                {
                    (t.WorkerAbsentMtrs ??= new List<string>(4)).Add(matName);
                    continue;
                }
                byte[] copy;
                try
                {
                    if (size <= 0)
                    {
                        (t.WorkerAbsentMtrs ??= new List<string>(4)).Add(matName);
                        continue;
                    }
                    copy = new byte[size];
                    Marshal.Copy((IntPtr)blob, copy, 0, size);
                }
                finally { NativeMemory.Free(blob); }

                MtrDef parsed = MtrDef.Parse(copy, matName);
                (hints ??= new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase))[matName] = parsed.RenderHint;
                (t.WorkerMtrs ??= new List<(string, byte[])>(4)).Add((matName, copy));

                if (parsed.ShaderVs.Length > 0 && parsed.ShaderFs.Length > 0)
                {
                    SpeculativeReadShader(t, parsed.ShaderVs, seen);
                    SpeculativeReadShader(t, parsed.ShaderFs, seen);
                }
            }
            if (hints != null) MtrFeed.SetWorkerHints(hints);
        }

        private static void SpeculativeReadShader(Token t, string half, HashSet<string> seen)
        {
            if (StageResources.Fits(half))
                SpeculativeReadOneShader(t, StageResources.Prefix + half, seen);
            SpeculativeReadOneShader(t, half, seen);
        }

        private static void SpeculativeReadOneShader(Token t, string name, HashSet<string> seen)
        {
            if (name.Length == 0 || name.Length > ShaderResource.ResRefBytes || MtrFeed.IsShaderKnown(name)) return;
            if (!seen.Add("shd:" + name)) return;
            Span<byte> ascii = stackalloc byte[name.Length];
            System.Text.Encoding.ASCII.GetBytes(name, ascii);
            if (!NwSyncReader.TryRead(ascii, ShaderResource.ResTypeShd, out byte* blob, out int size, background: false))
            {
                (t.WorkerShds ??= new List<(string, string?)>(4)).Add((name, null));
                return;
            }
            string? text = null;
            try
            {
                if (size > 0)
                    text = System.Text.Encoding.UTF8.GetString(blob, size).TrimStart('\uFEFF');
            }
            finally { NativeMemory.Free(blob); }
            (t.WorkerShds ??= new List<(string, string?)>(4)).Add((name, text));
        }

        private static bool Ascii(ReadOnlySpan<byte> d)
            => d.Length < 4 || System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(d) != 0;
    }

    /// <summary>One set of open containers and one read buffer per reader thread: <see cref="Handles"/> is
    /// worker-thread-only state. The cache runs ONE parse thread, so this is its handle set.</summary>
    [ThreadStatic] private static Handles? _handles;

    /// <summary>Why a model could not be handed to the worker, for the period line. Each class is also logged
    /// once, by the cache, with the model's name.</summary>
    internal static string Note()
    {
        string s = $"feed {_bytes >> 20} MiB read";
        if (_ascii != 0) s += $", {_ascii} ASCII sources parsed directly";
        if (_resident != 0) s += $", {_resident} resident (engine-held)";
        if (_nwsyncOff != 0) s += $", {_nwsyncOff} nwsync-off";
        if (_refused != 0) s += $", {_refused} unlocatable";
        if (_moved != 0) s += $", {_moved} moved under the read";
        RecoveryState r = _recovery;
        if (r.Reads + r.Misses != 0) s += $", {r.Reads} read through the engine ({r.Misses} missed there too)";
        return s;
    }

    // ---- CX-112: the same two halves, reachable by name ----

    /// <summary>Game thread: where the model named <paramref name="resref"/> lives, or null with
    /// <paramref name="why"/> set. The live parse check (<c>MdlParseCheck</c>) needs the seam without going
    /// through the cache, so it does not disturb the cache's own accounting.</summary>
    internal static object? Locate(string resref, out string? why)
    {
        Source? src = Current(out why);
        return src == null ? null : ((IModelSource)src).Locate(resref, out why);
    }

    /// <summary>Game thread: does the engine's own lookup hold an entry for this model? The question the seam asks
    /// before it refuses, because "no such model" is an answer every caller null-checks while "CX could not read
    /// it" is CX's own failure and must not look like the first. The engine's own test, asked with
    /// <c>logMissing: false</c>; a lookup that cannot answer at all returns true, never a claimed absence.</summary>
    internal static bool Present(string resref)
    {
        if (!ResLocate.Ready && !ResLocate.Attach(out _)) return true;
        ushort type = TypeOf(resref, out string name);
        ResRef nm = ResRef.Of(name);
        return ResLocate.Find(&nm, type, out _, out _);
    }

    /// <summary>The one source, created on the GAME thread behind the same gate <see cref="Attach"/> uses --
    /// a lazy <c>??=</c> here raced the worker's own use of it, and skipped the gate that decides whether the
    /// engine's lookup can answer at all.</summary>
    private static Source? Current(out string? why)
    {
        why = null;
        if (_source != null) return _source;
        if (!ResLocate.Attach(out why)) return null;
        lock (Gate) return _source ??= new Source();
    }

    private static readonly object Gate = new();

    /// <summary>Worker thread: read and parse what <see cref="Locate"/> found.</summary>
    internal static ModelDef? ParseToken(object token, out string? why)
    {
        Source? src = _source;
        if (src == null) { why = "the model source is not attached"; return null; }
        return ((IModelSource)src).Parse(token, out why);
    }

    /// <summary>Main thread: read and parse one <c>.mdl</c> resource straight from the engine's resource chain
    /// without inserting it into <see cref="ModelCache"/> (used by <c>compileall*</c> batch compilation). When
    /// <paramref name="asciiOnly"/> is true, binary payloads (first dword zero) are skipped without parsing.</summary>
    internal static bool TryParseFresh(string resref, bool asciiOnly, out ModelDef? def, out bool skippedBinary, out string? why)
    {
        def = null;
        skippedBinary = false;
        Source? src = Current(out why);
        if (src == null) return false;
        object? tokObj = ((IModelSource)src).Locate(resref, out why);
        if (tokObj is not Token t) return false;

        ReadOnlySpan<byte> raw;
        byte* nwsyncPtr = null;
        byte[]? fallbackCopy = null;
        try
        {
            if (t.EngineOnly)
            {
                fallbackCopy = ResLocate.EngineRead(t.Name, MdlExt);
                if (fallbackCopy == null) { why = "engine read failed"; return false; }
                raw = fallbackCopy;
            }
            else if (t.Loc.Kind == KindNwSync)
            {
                Span<byte> nm = stackalloc byte[t.Loc.Path.Length];
                System.Text.Encoding.ASCII.GetBytes(t.Loc.Path, nm);
                if (!NwSyncReader.TryRead(nm, t.Type, out nwsyncPtr, out int size, background: false))
                {
                    fallbackCopy = ResLocate.EngineRead(t.Name, MdlExt);
                    if (fallbackCopy == null) { why = "NWSync and engine read failed"; return false; }
                    raw = fallbackCopy;
                }
                else
                {
                    // Copy out of raw pointer without constructing a span directly from a raw pointer outside Framework.
                    fallbackCopy = new byte[size];
                    if (size > 0) Marshal.Copy((IntPtr)nwsyncPtr, fallbackCopy, 0, size);
                    raw = fallbackCopy;
                }
            }
            else if (!(_handles ??= new Handles()).Read(t.Loc, out raw, out why))
            {
                fallbackCopy = ResLocate.EngineRead(t.Name, MdlExt);
                if (fallbackCopy == null) { why ??= "container and engine read failed"; return false; }
                raw = fallbackCopy;
            }

            if (asciiOnly && raw.Length >= 4 && System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(raw) == 0)
            {
                skippedBinary = true;
                return false;
            }

            bool prevSync = MtrFeed.SetThreadSyncHint(true);
            try { def = MdlParser.Parse(raw, t.Name, out why); }
            finally { MtrFeed.SetThreadSyncHint(prevSync); }
            return def != null;
        }
        finally
        {
            if (nwsyncPtr != null) NativeMemory.Free(nwsyncPtr);
        }
    }
}
