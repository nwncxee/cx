using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Compiles Alloy's in-memory <see cref="ModelDef"/> trees back into NWN:EE's binary <c>.mdl</c> format
/// (backing <c>##compileloadedasciimodels</c>, <c>##compileloadedmodels</c>, <c>##compilemodel &lt;name&gt;</c>,
/// <c>##compileallasciimodels</c>, <c>##compileallmodels</c>, headless CLI batch mode, and the <c>/models compile*</c>
/// buttons). Serialization, CLI parsing, hook ownership, alias resolution, and atomic disk writes live in Rust
/// (<c>cx_core::formats::mdl_binary_write</c> and <c>cx_host::services::alloy::model_compile</c>); this file is
/// the thin <see cref="ModelDef"/> bridge.
/// </summary>
internal static unsafe class ModelCompile
{
    private const byte ModeNone = 255;
    private const byte ModeLoadedAscii = 0;
    private const byte ModeLoadedAll = 1;
    private const byte ModeSingle = 2;
    private const byte ModeAllAscii = 3;
    private const byte ModeAllVisible = 4;
    private const ushort ModelResType = 2002;
    private const int MaxRestHops = 256;
    private const int MaxSuperDepth = 16;
    private const int MaxSkinSlots = 64;
    private const int ErrBufBytes = 256;
    private const int PathBufBytes = 1024;
    private const int ModelsBufBytes = 16384;

    private sealed class CompileState
    {
        public ExtenderLog? Log;
        public bool HeadlessParsed;
        public byte HeadlessMode = ModeNone;
        public string? HeadlessOutDir;
        public string[] HeadlessModels = Array.Empty<string>();
    }

    private static readonly CompileState _st = new();

    /// <summary>True when the process was launched with headless model-compile CLI flags
    /// (<c>--compile-model</c>, <c>--compile-all-ascii</c>, <c>--compile-all</c>,
    /// <c>--compile-loaded-ascii</c>, <c>--compile-loaded</c>, or the bare command names).
    /// Lazily parsed on first check so <see cref="Renderer.Requested"/> and <see cref="CX.Graphics.NullGl"/>
    /// observe it before <see cref="Attach"/> runs.</summary>
    internal static bool HeadlessActive
    {
        get
        {
            EnsureHeadlessParsed();
            return _st.HeadlessMode != ModeNone;
        }
    }

    private static void EnsureHeadlessParsed()
    {
        if (_st.HeadlessParsed) return;
        _st.HeadlessParsed = true;

        byte[] fallbackArgv = Array.Empty<byte>();
        try
        {
            string[] args = Environment.GetCommandLineArgs();
            if (args.Length > 0)
            {
                var sb = new StringBuilder();
                for (int i = 0; i < args.Length; i++)
                {
                    sb.Append(args[i]);
                    sb.Append('\0');
                }
                fallbackArgv = Encoding.UTF8.GetBytes(sb.ToString());
            }
        }
        catch
        {
            // Linux NativeAOT shared libraries fall back to /proc/self/cmdline inside Rust.
        }

        byte[] dirBuf = new byte[PathBufBytes];
        byte[] modelsBuf = new byte[ModelsBufBytes];
        byte mode;
        fixed (byte* ap = fallbackArgv)
        fixed (byte* dp = dirBuf)
        fixed (byte* mp = modelsBuf)
        {
            mode = cxrs_mdl_compile_detect_headless(
                fallbackArgv.Length == 0 ? null : ap, (nuint)fallbackArgv.Length,
                dp, (nuint)dirBuf.Length,
                mp, (nuint)modelsBuf.Length);
        }

        _st.HeadlessMode = mode;
        if (mode == ModeNone) return;

        int dirLen = Array.IndexOf(dirBuf, (byte)0);
        if (dirLen < 0) dirLen = dirBuf.Length;
        _st.HeadlessOutDir = dirLen > 0 ? Encoding.UTF8.GetString(dirBuf, 0, dirLen) : null;

        var models = new List<string>();
        int pos = 0;
        while (pos < modelsBuf.Length && modelsBuf[pos] != 0)
        {
            int end = pos;
            while (end < modelsBuf.Length && modelsBuf[end] != 0) end++;
            if (end > pos) models.Add(Encoding.UTF8.GetString(modelsBuf, pos, end - pos));
            pos = end + 1;
        }
        _st.HeadlessModels = models.Count == 0 ? Array.Empty<string>() : models.ToArray();
    }

    // ---- Rust FFI structs matching rust/cx_ffi/src/formats/mdl_binary_write.rs ----

    [StructLayout(LayoutKind.Sequential)]
    private struct MeshHdr
    {
        public Vector3 BMin, BMax;
        public float Radius;
        public Vector3 Average, Diffuse, Ambient, Specular;
        public float Shininess;
        public int TransparencyHint, RenderHintId, TileFade;
        public float SurfaceArea;
        public byte Shadow, Beaming, Render, RotateTexture;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FaceRec
    {
        public Vector3 PlaneNormal;
        public float PlaneDistance;
        public int Surface;
        public short Adj0, Adj1, Adj2;
        public ushort V0, V1, V2;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BoneIdx4
    {
        public short B0, B1, B2, B3;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct AabbRec
    {
        public Vector3 BMin, BMax;
        public int Left, Right, Face, Plane;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct LightHdr
    {
        public float FlareRadius;
        public int Priority;
        public byte AmbientOnly, Dynamic, AffectDynamic, Shadow, GenerateFlare, Fading, Pad0, Pad1;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct EmitterHdr
    {
        public float DeadSpace, BlastRadius, BlastLength;
        public int XGrid, YGrid, SpawnType;
        public uint Flags;
        public short RenderOrder;
        public byte TwoSidedTex, LoopFlag;
    }

    // ---- Rust FFI imports ----

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mdl_compile_init(nint hooks, nint frames, nuint cb, nuint headlessCb);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mdl_compile_detect_headless(
        byte* fallbackNulArgv, nuint fallbackNulArgvLen,
        byte* outDirBuf, nuint outDirCap,
        byte* outModelsBuf, nuint outModelsCap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_mdl_compile_get_dir(byte* outBuf, nuint outCap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mdl_compile_write_file(
        byte* namePtr, nuint nameLen, byte* dataPtr, nuint dataLen,
        byte* dirPtr, nuint dirLen,
        byte* outPath, nuint outPathCap, byte* errBuf, nuint errCap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr cxrs_mdlw_new(
        byte* name, nuint nameLen, byte* superName, nuint superLen,
        byte classification, byte fog, float animScale,
        float* bmin, float* bmax, float radius, uint nodeIdNext);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_free(IntPtr b);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mdlw_add_anim(
        IntPtr b, byte* name, nuint nameLen, float length, float transTime, byte* animRoot, nuint animRootLen,
        uint nodeCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_add_anim_event(
        IntPtr b, int animIdx, float time, byte* name, nuint nameLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mdlw_add_node(
        IntPtr b, int animIdx, byte* name, nuint nameLen, byte inheritColor, int partNumber,
        uint contentFlags, int* children, nuint childCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_add_controller(
        IntPtr b, int animIdx, int nodeIdx, uint ctlType, byte columns, byte bezier,
        float* times, nuint keys, float* values, nuint valCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_mesh(
        IntPtr b, int animIdx, int nodeIdx, MeshHdr* hdr,
        byte* tex0, nuint tex0Len, byte* tex1, nuint tex1Len, byte* tex2, nuint tex2Len,
        byte* matName, nuint matLen,
        FaceRec* faces, nuint faceCount,
        Vector3* positions, nuint posCount,
        Vector3* normals, nuint nrmCount,
        Vector4* tangents, nuint tanCount,
        uint* colors, nuint colCount,
        uint* leftover, nuint leftoverCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_mesh_uv(
        IntPtr b, int animIdx, int nodeIdx, uint set, Vector2* uvs, nuint count);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_add_mesh_index_group(
        IntPtr b, int animIdx, int nodeIdx, ushort* indices, nuint count);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_skin(
        IntPtr b, int nodeIdx,
        Vector4* weights, nuint wCount,
        BoneIdx4* boneIndices, nuint biVertCount,
        short* boneMap, nuint bmCount,
        Quaternion* qbone, nuint qCount,
        Vector3* tbone, nuint tCount,
        int* constIdx, nuint cCount,
        short* slotToPart);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_dangly(
        IntPtr b, int nodeIdx, float* constraints, nuint count,
        float displacement, float tightness, float period);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_animmesh(
        IntPtr b, int animIdx, int nodeIdx, float samplePeriod, uint vertFrames, uint uvFrames,
        Vector3* flatVerts, nuint fvCount, Vector2* flatUvs, nuint fuCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_aabb(IntPtr b, int nodeIdx, AabbRec* nodes, nuint count);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_light(
        IntPtr b, int nodeIdx, LightHdr* hdr,
        float* sizes, nuint sizesN, float* pos, nuint posN, Vector3* colors, nuint colN);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_add_light_flare_tex(IntPtr b, int nodeIdx, byte* tex, nuint texLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_emitter(
        IntPtr b, int nodeIdx, EmitterHdr* hdr,
        byte* update, nuint updateLen, byte* render, nuint renderLen, byte* blend, nuint blendLen,
        byte* texture, nuint textureLen, byte* chunkName, nuint chunkLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_set_reference(
        IntPtr b, int nodeIdx, byte* model, nuint modelLen, byte reattachable);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mdlw_finish(IntPtr b, out IntPtr outBytes, byte* errBuf, nuint errCap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_mdlw_bytes_ptr(IntPtr buf);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_mdlw_bytes_len(IntPtr buf);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdlw_bytes_free(IntPtr buf);

    // ---- lifecycle ----

    /// <summary>Record the log, trigger headless CLI detection, and wire <c>/models compile*</c> buttons.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _st.Log = log;
        EnsureHeadlessParsed();
        ModelKnobs.WireCompileActions(
            static () => RunButtonLoaded(asciiOnly: true),
            static () => RunButtonLoaded(asciiOnly: false),
            static () => RunButtonVisible(asciiOnly: true),
            static () => RunButtonVisible(asciiOnly: false));
    }

    /// <summary>Install the Rust hooks on <c>FuncInterp</c> (all five <c>compile*</c> console commands)
    /// and <c>ExoLog::EmitStartupInfo</c> (headless CLI entry).</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _st.Log = log;
        EnsureHeadlessParsed();
        nint cb = (nint)(delegate* unmanaged[Cdecl]<byte, byte*, nuint, byte*, nuint, byte>)&OnCompileHook;
        nint headlessCb = (nint)(delegate* unmanaged[Cdecl]<void>)&OnHeadlessStartupInfo;
        if (cxrs_mdl_compile_init(
                hooks.RustHandle, FrameRegistry.Global.RustHandle,
                unchecked((nuint)cb), unchecked((nuint)headlessCb)) == 0)
            log.Info("ModelCompile: Rust hook initialization failed -- ##compile* commands stay vanilla");
    }

    private static void RunButtonLoaded(bool asciiOnly)
    {
        string reply = CompileLoaded(asciiOnly, dirOverride: null).TrimEnd('\r', '\n');
        _st.Log?.Always($"[models] {reply}");
        KnobGroup.Log?.Info($"[models] {reply}");
    }

    private static void RunButtonVisible(bool asciiOnly)
    {
        string reply = CompileAllVisible(asciiOnly, dirOverride: null, toStdout: false, out _).TrimEnd('\r', '\n');
        _st.Log?.Always($"[models] {reply}");
        KnobGroup.Log?.Info($"[models] {reply}");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnCompileHook(byte mode, byte* argPtr, nuint argLen, byte* replyBuf, nuint replyCap)
    {
        bool isExtra = mode is ModeAllAscii or ModeAllVisible;
        if (!Renderer.On && !HeadlessActive)
        {
            if (!isExtra) return 0;
            if (_st.Log != null && ModelCache.Source == null)
            {
                MtrFeed.Attach(_st.Log);
                ModelFeed.Attach(_st.Log);
            }
        }
        if (ModelCache.Source == null) return 0;
        try
        {
            string reply = mode switch
            {
                ModeLoadedAscii => CompileLoaded(asciiOnly: true, dirOverride: null),
                ModeLoadedAll => CompileLoaded(asciiOnly: false, dirOverride: null),
                ModeSingle => CompileSingle(ReadUtf8(argPtr, argLen), dirOverride: null, out _),
                ModeAllAscii => CompileAllVisible(asciiOnly: true, dirOverride: null, toStdout: false, out _),
                ModeAllVisible => CompileAllVisible(asciiOnly: false, dirOverride: null, toStdout: false, out _),
                _ => "",
            };
            WriteReply(reply, replyBuf, replyCap);
            return 1;
        }
        catch (Exception e)
        {
            string msg = $"Model compile error: {e.Message}\n";
            _st.Log?.Always($"ModelCompile: exception during mode {mode}: {e.Message}");
            WriteReply(msg, replyBuf, replyCap);
            return 1;
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnHeadlessStartupInfo()
    {
        int exitCode = 1;
        ExtenderLog log = _st.Log ?? new ExtenderLog();
        try
        {
            UserFolders.Settle(log);
            MtrFeed.Attach(log);
            ModelFeed.Attach(log);

            byte mode = _st.HeadlessMode;
            string? outDir = _st.HeadlessOutDir;
            log.Always($"ModelCompile: headless startup mode={mode} outDir={outDir ?? "<MODELCOMPILER>"}");

            switch (mode)
            {
                case ModeSingle:
                {
                    if (_st.HeadlessModels.Length == 0)
                    {
                        Console.Error.WriteLine("Syntax: --compile-model <name>");
                        exitCode = 1;
                        break;
                    }
                    int failures = 0;
                    var superCache = new Dictionary<string, ModelDef?>(StringComparer.OrdinalIgnoreCase);
                    foreach (string raw in _st.HeadlessModels)
                    {
                        string reply = CompileSingleHeadless(raw, outDir, superCache, out bool ok);
                        (ok ? Console.Out : Console.Error).Write(reply);
                        if (!reply.EndsWith('\n')) (ok ? Console.Out : Console.Error).WriteLine();
                        if (!ok) failures++;
                    }
                    exitCode = failures == 0 ? 0 : 1;
                    break;
                }
                case ModeAllAscii:
                case ModeAllVisible:
                {
                    string summary = CompileAllVisible(asciiOnly: mode == ModeAllAscii, outDir, toStdout: true, out bool ok);
                    Console.Out.Write(summary);
                    if (!summary.EndsWith('\n')) Console.Out.WriteLine();
                    exitCode = ok ? 0 : 1;
                    break;
                }
                case ModeLoadedAscii:
                case ModeLoadedAll:
                {
                    string summary = CompileLoaded(asciiOnly: mode == ModeLoadedAscii, outDir);
                    Console.Out.Write(summary);
                    if (!summary.EndsWith('\n')) Console.Out.WriteLine();
                    exitCode = 0;
                    break;
                }
                default:
                    exitCode = 1;
                    break;
            }
        }
        catch (Exception e)
        {
            log.Always($"ModelCompile: headless fatal error: {e}");
            Console.Error.WriteLine($"ModelCompile: fatal error: {e.Message}");
            exitCode = 1;
        }
        finally
        {
            Console.Out.Flush();
            Console.Error.Flush();
            ExtenderLog.FlushNow();
        }
        Environment.Exit(exitCode);
    }

    // ---- command handlers ----

    internal static string CompileLoaded(bool asciiOnly, string? dirOverride = null)
    {
        ModelDef[] resident = ModelCache.SnapshotResident();
        int compiled = 0, skipped = 0;
        string? outDir = string.IsNullOrEmpty(dirOverride) ? ResolveDir() : dirOverride;

        foreach (ModelDef def in resident)
        {
            if (def.Name.EndsWith(ModelFeed.WokSuffix, StringComparison.OrdinalIgnoreCase)) continue;
            if (asciiOnly && !def.FromAscii) continue;

            if (CompileAndWrite(def, dirOverride, out string? fullPath, out string? why))
            {
                compiled++;
                _st.Log?.Info($"ModelCompile: compiled {def.Name} -> {fullPath}");
            }
            else
            {
                skipped++;
                _st.Log?.Always($"ModelCompile: skipped {def.Name} -- {why}");
            }
        }

        string tail = skipped > 0 ? $" ({skipped} skipped; see cx.log)" : "";
        string where = string.IsNullOrEmpty(outDir) ? "" : $" -> {outDir}";
        string summary = $"Success: Compiled {compiled} models{tail}{where}.\n";
        _st.Log?.Always($"ModelCompile: {summary.TrimEnd()}");
        return summary;
    }

    internal static string CompileSingle(string rawArg, string? dirOverride, out bool succeeded)
    {
        succeeded = false;
        string name = rawArg.Trim();
        if (name.Length == 0) return "Syntax: compilemodel <name>";
        if (name.EndsWith(".mdl", StringComparison.OrdinalIgnoreCase) && name.Length > 4)
            name = name[..^4];

        bool acquired = false;
        ModelDef? def = ModelCache.FindModel(name);
        if (def == null)
        {
            def = ModelCache.Acquire(name, out _);
            acquired = def != null;
        }
        if (def == null) return "Error: Model could not be loaded";

        try
        {
            if (CompileAndWrite(def, dirOverride, out string? fullPath, out string? why))
            {
                succeeded = true;
                _st.Log?.Always($"ModelCompile: compiled {def.Name} -> {fullPath}");
                return $"Successfully compiled model {def.Name}.\n";
            }
            string msg = $"Model compile error: {def.Name} {why}\n";
            _st.Log?.Always($"ModelCompile: {msg.TrimEnd()}");
            return msg;
        }
        finally
        {
            if (acquired) ModelCache.Release(def);
        }
    }

    /// <summary>Synchronous main-thread single-model compile for headless CLI mode (avoids spinning up
    /// <see cref="ModelCache"/> worker threads before <see cref="Environment.Exit"/>).</summary>
    private static string CompileSingleHeadless(
        string rawArg, string? dirOverride, Dictionary<string, ModelDef?> superCache, out bool succeeded)
    {
        succeeded = false;
        string name = rawArg.Trim();
        if (name.Length == 0) return "Syntax: compilemodel <name>\n";
        if (name.EndsWith(".mdl", StringComparison.OrdinalIgnoreCase) && name.Length > 4)
            name = name[..^4];

        if (!ModelFeed.TryParseFresh(name, asciiOnly: false, out ModelDef? def, out _, out string? parseErr) || def == null)
        {
            string err = $"Error: Model '{name}' could not be loaded ({parseErr ?? "not found"}).\n";
            _st.Log?.Always($"ModelCompile: {err.TrimEnd()}");
            return err;
        }
        if (def.Name.Length == 0) def.Name = name.ToLowerInvariant();
        ResolveSuperChain(def, superCache, depth: 0);
        if (MtrFeed.Armed) MtrFeed.Pump(32);

        if (CompileAndWrite(def, dirOverride, out string? fullPath, out string? why))
        {
            succeeded = true;
            _st.Log?.Always($"ModelCompile: compiled {def.Name} -> {fullPath}");
            return $"Successfully compiled model {def.Name} -> {fullPath}.\n";
        }
        string msg = $"Model compile error: {def.Name} {why}\n";
        _st.Log?.Always($"ModelCompile: {msg.TrimEnd()}");
        return msg;
    }

    /// <summary>Enumerate every <c>.mdl</c> resource visible to <c>CExoResMan</c> (BIF, HAK, Override, Workshop,
    /// Development, NWSync) and compile each matching model directly without bloating <see cref="ModelCache"/>.</summary>
    internal static string CompileAllVisible(bool asciiOnly, string? dirOverride, bool toStdout, out bool ok)
    {
        ok = false;
        List<string> resrefs = ResLocate.OfType(ModelResType);
        if (resrefs.Count == 0)
        {
            const string none = "Error: No models visible in resource manager.\n";
            _st.Log?.Always($"ModelCompile: {none.TrimEnd()}");
            return none;
        }

        string? outDir = string.IsNullOrEmpty(dirOverride) ? ResolveDir() : dirOverride;
        var superCache = new Dictionary<string, ModelDef?>(StringComparer.OrdinalIgnoreCase);
        int compiled = 0, skippedBinary = 0, failed = 0;

        for (int i = 0; i < resrefs.Count; i++)
        {
            string resref = resrefs[i];
            if (resref.Length == 0 || resref.EndsWith(ModelFeed.WokSuffix, StringComparison.OrdinalIgnoreCase))
                continue;

            ModelDef? def = ModelCache.FindModel(resref);
            if (def != null)
            {
                if (asciiOnly && !def.FromAscii) { skippedBinary++; continue; }
            }
            else
            {
                if (!ModelFeed.TryParseFresh(resref, asciiOnly, out def, out bool wasBinary, out string? parseErr) || def == null)
                {
                    if (wasBinary) { skippedBinary++; continue; }
                    failed++;
                    _st.Log?.Always($"ModelCompile: skipped {resref} -- {parseErr ?? "parse failed"}");
                    continue;
                }
                if (def.Name.Length == 0) def.Name = resref;
                ResolveSuperChain(def, superCache, depth: 0);
                if (MtrFeed.Armed) MtrFeed.Pump(32);
            }

            if (CompileAndWrite(def, dirOverride, out string? fullPath, out string? why))
            {
                compiled++;
                _st.Log?.Info($"ModelCompile: compiled {def.Name} -> {fullPath}");
            }
            else
            {
                failed++;
                _st.Log?.Always($"ModelCompile: skipped {def.Name} -- {why}");
            }

            if (toStdout && ((i + 1) % 500 == 0))
                Console.Error.WriteLine($"ModelCompile: {i + 1}/{resrefs.Count} scanned ({compiled} compiled, {skippedBinary} binary, {failed} skipped)...");
        }

        ok = true;
        string binNote = asciiOnly && skippedBinary > 0 ? $", {skippedBinary} binary ignored" : "";
        string skipNote = failed > 0 ? $", {failed} skipped; see cx.log" : "";
        string detail = (binNote.Length > 0 || skipNote.Length > 0) ? $" ({(binNote + skipNote).TrimStart(',', ' ')})" : "";
        string where = string.IsNullOrEmpty(outDir) ? "" : $" -> {outDir}";
        string summary = $"Success: Compiled {compiled} of {resrefs.Count} visible models{detail}{where}.\n";
        _st.Log?.Always($"ModelCompile: {summary.TrimEnd()}");
        return summary;
    }

    private static void ResolveSuperChain(ModelDef def, Dictionary<string, ModelDef?> superCache, int depth)
    {
        if (depth >= MaxSuperDepth || def.Super != null) return;
        string supName = def.SuperName;
        if (string.IsNullOrEmpty(supName) || supName.Equals("NULL", StringComparison.OrdinalIgnoreCase)) return;
        if (supName.Equals(def.Name, StringComparison.OrdinalIgnoreCase)) return;

        if (!superCache.TryGetValue(supName, out ModelDef? sup))
        {
            superCache[supName] = null; // sentinel breaks supermodel cycles
            sup = ModelCache.FindModel(supName);
            if (sup == null && ModelFeed.TryParseFresh(supName, asciiOnly: false, out ModelDef? parsed, out _, out _) && parsed != null)
            {
                if (parsed.Name.Length == 0) parsed.Name = supName.ToLowerInvariant();
                ResolveSuperChain(parsed, superCache, depth + 1);
                sup = parsed;
            }
            superCache[supName] = sup;
        }

        if (sup != null)
        {
            def.Super = sup;
            if (!def.NodeIdsSynced) MdlNodes.Resync(def, sup);
        }
    }

    internal static string? ResolveDir()
    {
        byte* buf = stackalloc byte[PathBufBytes];
        nuint n = cxrs_mdl_compile_get_dir(buf, PathBufBytes);
        return n == 0 ? null : ReadUtf8(buf, n);
    }

    /// <summary>Serialize <paramref name="def"/> to binary MDL bytes and write atomically to disk.</summary>
    internal static bool CompileAndWrite(ModelDef def, string? dirOverride, out string? fullPath, out string? error)
    {
        fullPath = null;
        if (!Serialize(def, out byte[]? bytes, out error) || bytes == null) return false;
        return WriteFile(def.Name.Length > 0 ? def.Name : def.StatedName, bytes, dirOverride, out fullPath, out error);
    }

    internal static bool WriteFile(string modelName, byte[] data, string? dirOverride, out string? fullPath, out string? error)
    {
        fullPath = null;
        error = null;
        byte[] nameUtf8 = Encoding.UTF8.GetBytes(modelName);
        byte[] dirUtf8 = string.IsNullOrEmpty(dirOverride) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(dirOverride);
        byte* pathBuf = stackalloc byte[PathBufBytes];
        byte* errBuf = stackalloc byte[ErrBufBytes];
        pathBuf[0] = 0;
        errBuf[0] = 0;
        fixed (byte* np = nameUtf8)
        fixed (byte* dp = data)
        fixed (byte* dirp = dirUtf8)
        {
            byte ok = cxrs_mdl_compile_write_file(
                np, (nuint)nameUtf8.Length,
                dp, (nuint)data.Length,
                dirUtf8.Length == 0 ? null : dirp, (nuint)dirUtf8.Length,
                pathBuf, PathBufBytes,
                errBuf, ErrBufBytes);
            if (ok == 0)
            {
                error = ReadCString(errBuf, ErrBufBytes);
                return false;
            }
            fullPath = ReadCString(pathBuf, PathBufBytes);
            return true;
        }
    }

    // ---- ModelDef -> Rust MdlWriteBuilder -> binary .mdl bytes ----

    /// <summary>Serialize <paramref name="def"/> into NWN:EE's binary <c>.mdl</c> format via Rust.</summary>
    internal static bool Serialize(ModelDef def, out byte[]? bytes, out string? error)
    {
        bytes = null;
        error = null;
        if (def.Nodes.Length == 0) { error = "has no nodes."; return false; }

        string stated = def.StatedName.Length > 0 ? def.StatedName : def.Name;
        byte[] nameBytes = EncodeMdl(stated);
        byte[] superBytes = EncodeMdl(def.SuperName);
        float* bmin = stackalloc float[3];
        float* bmax = stackalloc float[3];
        bmin[0] = def.BMin.X; bmin[1] = def.BMin.Y; bmin[2] = def.BMin.Z;
        bmax[0] = def.BMax.X; bmax[1] = def.BMax.Y; bmax[2] = def.BMax.Z;

        IntPtr builder;
        fixed (byte* np = nameBytes)
        fixed (byte* sp = superBytes)
        {
            builder = cxrs_mdlw_new(
                np, (nuint)nameBytes.Length,
                sp, (nuint)superBytes.Length,
                def.Classification,
                def.Fog ? (byte)1 : (byte)0,
                def.AnimScale,
                bmin, bmax, def.Radius,
                (uint)Math.Max(0, def.NodeIdNext));
        }
        if (builder == IntPtr.Zero) { error = "builder allocation failed."; return false; }

        try
        {
            // Emit geometry nodes (same indices 0..Nodes.Length-1).
            for (int i = 0; i < def.Nodes.Length; i++)
            {
                NodeDef n = def.Nodes[i];
                uint flags = n.ContentFlags != 0 ? n.ContentFlags : MdlNodes.FlagsOf(n.Kind);
                int idx = AddNode(builder, -1, n.Name, n.InheritColor, n.PartNumber, flags, n.Children);
                if (idx < 0) { error = $"could not add node {n.Name}."; return false; }

                AddControllers(builder, -1, idx, n.Controllers);

                if (n.Kind != NodeKind.Trigger && n.Mesh != null)
                {
                    if (!SetMesh(builder, -1, idx, n.Mesh, out error)) return false;
                }
                if (n.Skin != null)
                {
                    if (!SetSkin(builder, def, i, n.Skin, n.Mesh?.Positions.Length ?? 0, out error)) return false;
                }
                if (n.Dangly != null) SetDangly(builder, idx, n.Dangly);
                if (n.AnimMesh != null) SetAnimMesh(builder, -1, idx, n.AnimMesh);
                if (n.Aabb != null) SetAabb(builder, idx, n.Aabb);
                if (n.Light != null) SetLight(builder, idx, n.Light);
                if (n.Emitter != null) SetEmitter(builder, idx, n.Emitter);
                if (n.Reference != null) SetReference(builder, idx, n.Reference);
            }

            // Emit animations + events + anim node trees.
            for (int a = 0; a < def.Anims.Length; a++)
            {
                AnimDef anim = def.Anims[a];
                byte[] aname = EncodeMdl(anim.Name);
                byte[] aroot = EncodeMdl(anim.AnimRoot);
                uint animNodeCount = (uint)(anim.RawNodeCount > 0 ? anim.RawNodeCount : anim.Nodes.Length);
                int animIdx;
                fixed (byte* anp = aname)
                fixed (byte* arp = aroot)
                {
                    animIdx = cxrs_mdlw_add_anim(
                        builder, anp, (nuint)aname.Length, anim.Length, anim.TransTime,
                        arp, (nuint)aroot.Length, animNodeCount);
                }
                if (animIdx < 0) { error = $"could not add animation {anim.Name}."; return false; }

                foreach (AnimEvent ev in anim.Events)
                {
                    byte[] en = EncodeMdl(ev.Name);
                    fixed (byte* ep = en)
                        cxrs_mdlw_add_anim_event(builder, animIdx, ev.Time, ep, (nuint)en.Length);
                }

                if (anim.Nodes.Length > 0)
                {
                    int[][] animChildren = BuildAnimChildren(anim.Nodes);
                    ResolveAnimNodes(def, anim.Nodes, animChildren, out int[] geomMatch, out int[] animPartNums);
                    for (int ni = 0; ni < anim.Nodes.Length; ni++)
                    {
                        AnimNode an = anim.Nodes[ni];
                        bool isAnimMesh = an.AnimMesh != null;
                        // MDL-NODE-041 / MDL-NODE-044: matched animation nodes take the geometry node's type;
                        // unmatched animation nodes keep their own declared type word.
                        NodeKind anKind = isAnimMesh ? NodeKind.AnimMesh
                                        : geomMatch[ni] >= 0 ? def.Nodes[geomMatch[ni]].Kind
                                        : an.Kind;
                        uint flags = MdlNodes.FlagsOf(anKind);
                        int partNum = !def.FromAscii && an.PartNumber != int.MinValue ? an.PartNumber : animPartNums[ni];
                        int idx = AddNode(builder, animIdx, an.Name, false, partNum, flags, animChildren[ni]);
                        if (idx < 0) { error = $"could not add animation node {an.Name}."; return false; }
                        AddControllers(builder, animIdx, idx, an.Controllers);
                        if (isAnimMesh && an.AnimMesh != null)
                        {
                            SetAnimMesh(builder, animIdx, idx, an.AnimMesh);
                            // Populate base positions/normals for frame 0 so vanilla readers see a valid vertex count.
                            int nv = an.AnimMesh.Positions.Length > 0 ? an.AnimMesh.Positions[0].Length
                                   : an.AnimMesh.Uvs.Length > 0 ? an.AnimMesh.Uvs[0].Length : 0;
                            if (nv > 0)
                            {
                                var stub = new MeshDef
                                {
                                    Positions = an.AnimMesh.Positions.Length > 0 ? an.AnimMesh.Positions[0] : new Vector3[nv],
                                    Normals = an.AnimMesh.Normals.Length > 0 ? an.AnimMesh.Normals[0] : Array.Empty<Vector3>(),
                                    Render = true,
                                    Shadow = true,
                                };
                                if (!SetMesh(builder, animIdx, idx, stub, out error)) return false;
                            }
                        }
                    }
                }
            }

            byte* errBuf = stackalloc byte[ErrBufBytes];
            errBuf[0] = 0;
            if (cxrs_mdlw_finish(builder, out IntPtr outBuf, errBuf, ErrBufBytes) == 0 || outBuf == IntPtr.Zero)
            {
                error = ReadCString(errBuf, ErrBufBytes);
                return false;
            }
            try
            {
                nuint len = cxrs_mdlw_bytes_len(outBuf);
                byte* ptr = cxrs_mdlw_bytes_ptr(outBuf);
                bytes = new byte[(int)len];
                if (len > 0 && ptr != null) Marshal.Copy((IntPtr)ptr, bytes, 0, (int)len);
                return true;
            }
            finally
            {
                cxrs_mdlw_bytes_free(outBuf);
            }
        }
        finally
        {
            cxrs_mdlw_free(builder);
        }
    }

    private static int[][] BuildAnimChildren(AnimNode[] nodes)
    {
        var lists = new List<int>[nodes.Length];
        for (int i = 0; i < nodes.Length; i++) lists[i] = new List<int>();
        for (int i = 1; i < nodes.Length; i++)
        {
            int p = nodes[i].Parent;
            if ((uint)p < (uint)nodes.Length && p != i) lists[p].Add(i);
            else lists[0].Add(i);
        }
        var res = new int[nodes.Length][];
        for (int i = 0; i < nodes.Length; i++) res[i] = lists[i].Count == 0 ? Array.Empty<int>() : lists[i].ToArray();
        return res;
    }

    /// <summary>MDL-NODE-040: walk an animation's node tree top-down against the model's geometry tree
    /// child by child (case-insensitive; roots always match). A matched path takes its geometry node's
    /// part number; an unmatched child of a matched parent gets -1; an unmatched descendant of an
    /// unmatched parent gets its pre-pruning declaration index in the animation.</summary>
    private static void ResolveAnimNodes(
        ModelDef def, AnimNode[] nodes, int[][] animChildren,
        out int[] geomMatch, out int[] partNums)
    {
        int n = nodes.Length;
        geomMatch = new int[n];
        partNums = new int[n];
        Array.Fill(geomMatch, -1);
        for (int i = 0; i < n; i++) partNums[i] = nodes[i].DeclaredIndex >= 0 ? nodes[i].DeclaredIndex : i;
        if (n == 0 || def.Nodes.Length == 0) return;

        geomMatch[0] = 0;
        partNums[0] = def.Nodes[0].PartNumber;
        var visited = new bool[n];
        var stack = new Stack<int>();
        stack.Push(0);
        visited[0] = true;

        while (stack.Count > 0)
        {
            int p = stack.Pop();
            int gp = geomMatch[p];
            ReadOnlySpan<int> gKids = gp >= 0 ? def.Nodes[gp].Children : Array.Empty<int>();
            int[] aKids = animChildren[p];
            for (int k = 0; k < aKids.Length; k++)
            {
                int c = aKids[k];
                if ((uint)c >= (uint)n || visited[c]) continue;
                visited[c] = true;
                if (gp >= 0)
                {
                    int found = -1;
                    string cname = nodes[c].Name;
                    for (int g = 0; g < gKids.Length; g++)
                    {
                        int gc = gKids[g];
                        if ((uint)gc < (uint)def.Nodes.Length
                            && string.Equals(def.Nodes[gc].Name, cname, StringComparison.OrdinalIgnoreCase))
                        {
                            found = gc;
                            break;
                        }
                    }
                    if (found >= 0)
                    {
                        geomMatch[c] = found;
                        partNums[c] = def.Nodes[found].PartNumber;
                    }
                    else
                    {
                        geomMatch[c] = -1;
                        partNums[c] = -1;
                    }
                }
                else
                {
                    geomMatch[c] = -1;
                    partNums[c] = nodes[c].DeclaredIndex >= 0 ? nodes[c].DeclaredIndex : c;
                }
                stack.Push(c);
            }
        }
    }

    private static int AddNode(IntPtr builder, int animIdx, string name, bool inheritColor, int partNumber,
                               uint contentFlags, ReadOnlySpan<int> children)
    {
        byte[] nb = EncodeMdl(name);
        fixed (byte* np = nb)
        fixed (int* cp = children)
        {
            return cxrs_mdlw_add_node(
                builder, animIdx, np, (nuint)nb.Length,
                inheritColor ? (byte)1 : (byte)0,
                partNumber, contentFlags,
                children.Length == 0 ? null : cp, (nuint)children.Length);
        }
    }

    private static void AddControllers(IntPtr builder, int animIdx, int nodeIdx, ControllerTrack[] tracks)
    {
        foreach (ControllerTrack t in tracks)
        {
            byte colByte = t.EmptySingle && !t.Bezier ? (byte)0xff : (byte)t.Columns;
            fixed (float* tp = t.Times)
            fixed (float* vp = t.Values)
            {
                cxrs_mdlw_add_controller(
                    builder, animIdx, nodeIdx,
                    (uint)t.Type, colByte, t.Bezier ? (byte)1 : (byte)0,
                    t.Times.Length == 0 ? null : tp, (nuint)t.Times.Length,
                    t.Values.Length == 0 ? null : vp, (nuint)t.Values.Length);
            }
        }
    }

    private static bool SetMesh(IntPtr builder, int animIdx, int nodeIdx, MeshDef m, out string? error)
    {
        error = null;
        if (m.Positions.Length > ushort.MaxValue)
        {
            error = $"mesh exceeds 65535 vertices ({m.Positions.Length}).";
            return false;
        }
        var hdr = new MeshHdr
        {
            BMin = m.BMin,
            BMax = m.BMax,
            Radius = m.Radius,
            Average = m.Average,
            Diffuse = m.Diffuse,
            Ambient = m.Ambient,
            Specular = m.Specular,
            Shininess = m.Shininess,
            TransparencyHint = m.TransparencyHint,
            RenderHintId = m.RenderHintId,
            TileFade = m.TileFade,
            SurfaceArea = m.SurfaceArea,
            Shadow = m.Shadow ? (byte)1 : (byte)0,
            Beaming = m.Beaming ? (byte)1 : (byte)0,
            Render = m.Render ? (byte)1 : (byte)0,
            RotateTexture = m.RotateTexture ? (byte)1 : (byte)0,
        };

        FaceRec[] faces = m.Faces.Length == 0 ? Array.Empty<FaceRec>() : new FaceRec[m.Faces.Length];
        for (int i = 0; i < faces.Length; i++)
        {
            FaceDef f = m.Faces[i];
            faces[i] = new FaceRec
            {
                PlaneNormal = f.PlaneNormal,
                PlaneDistance = f.PlaneDistance,
                Surface = f.Surface,
                Adj0 = (short)f.Adj0,
                Adj1 = (short)f.Adj1,
                Adj2 = (short)f.Adj2,
                V0 = (ushort)f.V0,
                V1 = (ushort)f.V1,
                V2 = (ushort)f.V2,
            };
        }

        byte[] t0 = EncodeMdl(m.Textures.Length > 0 ? m.Textures[0] : "");
        byte[] t1 = EncodeMdl(m.Textures.Length > 1 ? m.Textures[1] : "");
        byte[] t2 = EncodeMdl(m.Textures.Length > 2 ? m.Textures[2] : "");
        byte[] mat = EncodeMdl(m.MaterialName);

        fixed (byte* p0 = t0)
        fixed (byte* p1 = t1)
        fixed (byte* p2 = t2)
        fixed (byte* pm = mat)
        fixed (FaceRec* pf = faces)
        fixed (Vector3* ppos = m.Positions)
        fixed (Vector3* pnrm = m.Normals)
        fixed (Vector4* ptan = m.Tangents)
        fixed (uint* pcol = m.Colors)
        fixed (uint* pleft = m.LeftoverFaces)
        {
            cxrs_mdlw_set_mesh(
                builder, animIdx, nodeIdx, &hdr,
                p0, (nuint)t0.Length, p1, (nuint)t1.Length, p2, (nuint)t2.Length, pm, (nuint)mat.Length,
                faces.Length == 0 ? null : pf, (nuint)faces.Length,
                m.Positions.Length == 0 ? null : ppos, (nuint)m.Positions.Length,
                m.Normals.Length == 0 ? null : pnrm, (nuint)m.Normals.Length,
                m.Tangents.Length == 0 ? null : ptan, (nuint)m.Tangents.Length,
                m.Colors.Length == 0 ? null : pcol, (nuint)m.Colors.Length,
                m.LeftoverFaces.Length == 0 ? null : pleft, (nuint)m.LeftoverFaces.Length);
        }

        for (int s = 0; s < 4 && s < m.Uv.Length; s++)
        {
            ReadOnlySpan<Vector2> uv = m.Uv[s];
            if (uv.Length == 0) continue;
            fixed (Vector2* pu = uv)
                cxrs_mdlw_set_mesh_uv(builder, animIdx, nodeIdx, (uint)s, pu, (nuint)uv.Length);
        }

        if (m.VertexIndices.Length > 0)
        {
            for (int g = 0; g < m.VertexIndices.Length; g++)
            {
                ReadOnlySpan<uint> grp = m.VertexIndices[g];
                var u16 = new ushort[grp.Length];
                for (int i = 0; i < grp.Length; i++) u16[i] = (ushort)grp[i];
                fixed (ushort* pi = u16)
                    cxrs_mdlw_add_mesh_index_group(builder, animIdx, nodeIdx, u16.Length == 0 ? null : pi, (nuint)u16.Length);
            }
        }
        else if (m.Indices.Length > 0)
        {
            var u16 = new ushort[m.Indices.Length];
            for (int i = 0; i < m.Indices.Length; i++) u16[i] = (ushort)m.Indices[i];
            fixed (ushort* pi = u16)
                cxrs_mdlw_add_mesh_index_group(builder, animIdx, nodeIdx, pi, (nuint)u16.Length);
        }
        return true;
    }

    private static bool SetSkin(IntPtr builder, ModelDef def, int nodeIdx, SkinDef s, int verts, out string? error)
    {
        error = null;
        if (s.BoneNodesAreMap)
        {
            var boneMap = new short[s.BoneNodes.Length];
            short* s2p = stackalloc short[MaxSkinSlots];
            for (int i = 0; i < MaxSkinSlots; i++) s2p[i] = 0;
            for (int i = 0; i < boneMap.Length; i++)
            {
                int slot = s.BoneNodes[i];
                boneMap[i] = (short)slot;
                if ((uint)slot < MaxSkinSlots) s2p[slot] = (short)i;
            }
            var bi = new BoneIdx4[verts];
            int srcPos = 0;
            for (int v = 0; v < verts; v++)
            {
                bi[v] = new BoneIdx4
                {
                    B0 = srcPos < s.BoneIndices.Length ? unchecked((short)s.BoneIndices[srcPos++]) : (short)-1,
                    B1 = srcPos < s.BoneIndices.Length ? unchecked((short)s.BoneIndices[srcPos++]) : (short)-1,
                    B2 = srcPos < s.BoneIndices.Length ? unchecked((short)s.BoneIndices[srcPos++]) : (short)-1,
                    B3 = srcPos < s.BoneIndices.Length ? unchecked((short)s.BoneIndices[srcPos++]) : (short)-1,
                };
            }

            PushSkin(builder, nodeIdx, s.Weights, bi, boneMap, s.BindRotation, s.BindTranslation, s.BoneConstantIndices, s2p);
            return true;
        }

        // ASCII skin: resolve bone names and inverse bind poses from a live SceneDb instance (handling grafted
        // creature pieces whose bones live on the root skeleton), or directly from the model's own tree when
        // every bone is local.
        if (!TryBuildAsciiSkin(def, nodeIdx, s, verts,
                out Vector4[] weights, out BoneIdx4[] boneIndices, out short[] boneMapOut,
                out Quaternion[] qbone, out Vector3[] tbone, out int[] constIdx, out short[] slotToPart,
                out error))
        {
            return false;
        }

        fixed (short* s2p = slotToPart)
            PushSkin(builder, nodeIdx, weights, boneIndices, boneMapOut, qbone, tbone, constIdx, s2p);
        return true;
    }

    private static void PushSkin(IntPtr builder, int nodeIdx,
        ReadOnlySpan<Vector4> weights, BoneIdx4[] boneIndices, short[] boneMap,
        ReadOnlySpan<Quaternion> qbone, ReadOnlySpan<Vector3> tbone, ReadOnlySpan<int> constIdx, short* slotToPart)
    {
        fixed (Vector4* pw = weights)
        fixed (BoneIdx4* pbi = boneIndices)
        fixed (short* pbm = boneMap)
        fixed (Quaternion* pq = qbone)
        fixed (Vector3* pt = tbone)
        fixed (int* pc = constIdx)
        {
            cxrs_mdlw_set_skin(
                builder, nodeIdx,
                weights.Length == 0 ? null : pw, (nuint)weights.Length,
                boneIndices.Length == 0 ? null : pbi, (nuint)boneIndices.Length,
                boneMap.Length == 0 ? null : pbm, (nuint)boneMap.Length,
                qbone.Length == 0 ? null : pq, (nuint)qbone.Length,
                tbone.Length == 0 ? null : pt, (nuint)tbone.Length,
                constIdx.Length == 0 ? null : pc, (nuint)constIdx.Length,
                slotToPart);
        }
    }

    /// <summary>Resolve an ASCII skin's bone map and inverse bind poses into the compiled binary form, matching
    /// <c>PartSkin::PostProcess</c>: prefers a live <see cref="SceneDb"/> instance (required for grafted creature
    /// pieces), and falls back to the model's own rest skeleton for standalone rigs.</summary>
    private static bool TryBuildAsciiSkin(
        ModelDef def, int nodeIdx, SkinDef s, int verts,
        out Vector4[] weights, out BoneIdx4[] boneIndices, out short[] boneMap,
        out Quaternion[] qbone, out Vector3[] tbone, out int[] constIdx, out short[] slotToPart,
        out string? error)
    {
        weights = Array.Empty<Vector4>();
        boneIndices = Array.Empty<BoneIdx4>();
        boneMap = Array.Empty<short>();
        qbone = Array.Empty<Quaternion>();
        tbone = Array.Empty<Vector3>();
        constIdx = Array.Empty<int>();
        slotToPart = new short[MaxSkinSlots];
        error = null;

        int livePart = FindLiveSkinPart(def, nodeIdx);
        int partCount;
        Dictionary<string, int> nameToPart;
        Matrix4x4 meshRest;
        Matrix4x4[] boneRests;

        if (livePart >= 0 && TryGatherLiveSkeleton(livePart, out meshRest, out partCount, out nameToPart, out boneRests))
        {
            // Live instance found in SceneDb: use the composition root's inline part list.
        }
        else if (AllBonesLocal(def, s))
        {
            partCount = def.Nodes.Length;
            meshRest = RestWorldOfNode(def, nodeIdx);
            nameToPart = new Dictionary<string, int>(partCount, StringComparer.OrdinalIgnoreCase);
            boneRests = new Matrix4x4[partCount];
            for (int i = 0; i < partCount; i++)
            {
                nameToPart.TryAdd(def.Nodes[i].Name, i);
                boneRests[i] = RestWorldOfNode(def, i);
            }
        }
        else if (TryGatherSuperSkeleton(def, nodeIdx, s, out meshRest, out partCount, out nameToPart, out boneRests))
        {
            // Grafted ASCII piece not spawned in SceneDb: resolve bones and inverse bind poses from its supermodel skeleton.
        }
        else
        {
            error = "contains skinmeshes not yet initialized. Correct by calling the function with the skinmeshed model in view.";
            return false;
        }

        boneMap = new short[partCount];
        Array.Fill(boneMap, (short)-1);
        qbone = new Quaternion[partCount];
        tbone = new Vector3[partCount];
        constIdx = s.BoneConstantIndices.Length == partCount ? s.BoneConstantIndices.ToArray() : new int[partCount];

        bool useStatedBind = s.BindRotation.Length >= partCount && s.BindTranslation.Length >= partCount;
        for (int i = 0; i < partCount; i++)
        {
            if (useStatedBind)
            {
                qbone[i] = s.BindRotation[i];
                tbone[i] = s.BindTranslation[i];
            }
            else if (Matrix4x4.Invert(boneRests[i], out Matrix4x4 inv))
            {
                Matrix4x4 bind = meshRest * inv;
                qbone[i] = NormalizeQuat(Quaternion.CreateFromRotationMatrix(bind));
                tbone[i] = bind.Translation;
            }
            else
            {
                qbone[i] = Quaternion.Identity;
                tbone[i] = Vector3.Zero;
            }
        }

        // Map each ASCII slot to its part index in the resolved skeleton.
        var asciiSlotToPart = new int[s.BoneNames.Length];
        for (int i = 0; i < s.BoneNames.Length; i++)
        {
            string bname = s.BoneNames[i];
            if (string.IsNullOrEmpty(bname)) asciiSlotToPart[i] = -1;
            else if (string.Equals(bname, "root", StringComparison.OrdinalIgnoreCase)) asciiSlotToPart[i] = 0;
            else asciiSlotToPart[i] = nameToPart.TryGetValue(bname, out int pi) ? pi : -1;
        }

        weights = new Vector4[verts];
        boneIndices = new BoneIdx4[verts];
        short nextBinSlot = 0;
        int srcSlotPos = 0;
        for (int v = 0; v < verts; v++)
        {
            Vector4 w = v < s.Weights.Length ? s.Weights[v] : Vector4.Zero;
            int infl = v < s.Influences.Length ? s.Influences[v] : 4;
            Span<float> wv = [w.X, w.Y, w.Z, w.W];
            Span<float> outW = stackalloc float[4];
            Span<short> outBi = stackalloc short[4];
            outW.Clear();
            outBi.Fill(-1);
            int dstSlot = 0;
            for (int k = 0; k < 4; k++)
            {
                float wk = k < infl ? wv[k] : 0f;
                int asciiSlot = srcSlotPos < s.BoneIndices.Length ? s.BoneIndices[srcSlotPos] : -1;
                srcSlotPos++;
                if (wk == 0f) continue;
                int pIdx = (uint)asciiSlot < (uint)asciiSlotToPart.Length ? asciiSlotToPart[asciiSlot] : -1;
                // MDL-SKIN-014: drop influences whose bone matches no tree position without advancing slot.
                if ((uint)pIdx >= (uint)partCount) continue;
                short binSlot = boneMap[pIdx];
                if (binSlot < 0)
                {
                    binSlot = nextBinSlot++;
                    boneMap[pIdx] = binSlot;
                    if ((uint)binSlot < MaxSkinSlots) slotToPart[binSlot] = (short)pIdx;
                }
                outW[dstSlot] = wk;
                outBi[dstSlot] = binSlot;
                dstSlot++;
            }
            weights[v] = new Vector4(outW[0], outW[1], outW[2], outW[3]);
            boneIndices[v] = new BoneIdx4 { B0 = outBi[0], B1 = outBi[1], B2 = outBi[2], B3 = outBi[3] };
        }

        return true;
    }

    private static bool TryGatherSuperSkeleton(
        ModelDef def, int nodeIdx, SkinDef s,
        out Matrix4x4 meshRest, out int partCount,
        out Dictionary<string, int> nameToPart, out Matrix4x4[] boneRests)
    {
        meshRest = Matrix4x4.Identity;
        partCount = 0;
        nameToPart = null!;
        boneRests = Array.Empty<Matrix4x4>();

        for (ModelDef? sup = def.Super; sup != null; sup = sup.Super)
        {
            if (TryBuildSkeletonFromModel(def, nodeIdx, sup, s, out meshRest, out partCount, out nameToPart, out boneRests))
                return true;
        }

        // MDL-SKIN-012 / MDL-SKIN-040: body parts (`p<race><gender><pheno>_<slot><num>`, e.g. pmh0_chest001)
        // declare `setsupermodel ... NULL` and bind against their creature skeleton (`pmh0`).
        string nm = def.Name.Length > 0 ? def.Name : def.StatedName;
        int sep = nm.IndexOf('_');
        if (sep >= 3 && sep <= 8 && (nm[0] == 'p' || nm[0] == 'P'))
        {
            string skelName = nm[..sep];
            ModelDef? skel = ModelCache.FindModel(skelName);
            if (skel == null && ModelCache.Source != null
                && ModelFeed.TryParseFresh(skelName, asciiOnly: false, out ModelDef? parsed, out _, out _))
                skel = parsed;
            if (skel != null
                && TryBuildSkeletonFromModel(def, nodeIdx, skel, s, out meshRest, out partCount, out nameToPart, out boneRests))
                return true;
        }
        return false;
    }

    private static bool TryBuildSkeletonFromModel(
        ModelDef def, int nodeIdx, ModelDef skel, SkinDef s,
        out Matrix4x4 meshRest, out int partCount,
        out Dictionary<string, int> nameToPart, out Matrix4x4[] boneRests)
    {
        meshRest = Matrix4x4.Identity;
        partCount = 0;
        nameToPart = null!;
        boneRests = Array.Empty<Matrix4x4>();
        if (skel.Nodes.Length == 0 || !AllBonesLocal(skel, s)) return false;

        partCount = skel.Nodes.Length;
        meshRest = RestWorldOfNode(def, nodeIdx);
        nameToPart = new Dictionary<string, int>(partCount, StringComparer.OrdinalIgnoreCase);
        boneRests = new Matrix4x4[partCount];
        for (int i = 0; i < partCount; i++)
        {
            nameToPart.TryAdd(skel.Nodes[i].Name, i);
            boneRests[i] = RestWorldOfNode(skel, i);
        }
        return true;
    }

    private static bool AllBonesLocal(ModelDef def, SkinDef s)
    {
        for (int i = 0; i < s.BoneNames.Length; i++)
        {
            string b = s.BoneNames[i];
            if (string.IsNullOrEmpty(b) || string.Equals(b, "root", StringComparison.OrdinalIgnoreCase)) continue;
            if (def.Find(b) < 0) return false;
        }
        return true;
    }

    private static int FindLiveSkinPart(ModelDef def, int nodeIdx)
    {
        int high = SceneDb.Parts.High;
        for (int p = 1; p < high; p++)
        {
            if (SceneDb.Parts.LiveAt(p) && SceneDb.PartNode[p] == nodeIdx && ReferenceEquals(SceneDb.PartModel[p], def))
                return p;
        }
        return -1;
    }

    private static bool TryGatherLiveSkeleton(
        int skinPart, out Matrix4x4 meshRest, out int partCount,
        out Dictionary<string, int> nameToPart, out Matrix4x4[] boneRests)
    {
        meshRest = Matrix4x4.Identity;
        partCount = 0;
        nameToPart = null!;
        boneRests = Array.Empty<Matrix4x4>();

        DbId obj = SceneDb.PartObj[skinPart];
        if (!SceneDb.Objects.Valid(obj)) return false;
        DbId root = obj;
        for (int hop = 0; hop < 8 && (SceneDb.ObjSeamFlags[root.Index] & (uint)SeamFlag.Composed) != 0
                          && SceneDb.Objects.Valid(SceneDb.ObjAttachTo[root.Index]); hop++)
            root = SceneDb.ObjAttachTo[root.Index];

        int first = SceneDb.ObjPartFirst[root.Index];
        int count = SceneDb.ObjPartCount[root.Index];
        if (count <= 0 || first <= 0 || first + count > SceneDb.MaxParts) return false;
        if (!RestWorldOfPart(skinPart, out meshRest)) return false;

        partCount = count;
        nameToPart = new Dictionary<string, int>(count, StringComparer.OrdinalIgnoreCase);
        boneRests = new Matrix4x4[count];
        for (int k = 0; k < count; k++)
        {
            int p = first + k;
            ModelDef? pm = SceneDb.PartModel[p];
            int pn = SceneDb.PartNode[p];
            if (pm != null && (uint)pn < (uint)pm.Nodes.Length)
                nameToPart.TryAdd(pm.Nodes[pn].Name, k);
            boneRests[k] = RestWorldOfPart(p, out Matrix4x4 bw) ? bw : Matrix4x4.Identity;
        }
        return true;
    }

    private static bool RestWorldOfPart(int part, out Matrix4x4 world)
    {
        world = Matrix4x4.Identity;
        for (int p = part, hop = 0; hop < MaxRestHops; hop++)
        {
            if ((uint)p >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) return false;
            ModelDef? m = SceneDb.PartModel[p];
            int node = SceneDb.PartNode[p];
            if (m == null || (uint)node >= (uint)m.Nodes.Length) return false;
            NodeDef nd = m.Nodes[node];
            world *= Matrix4x4.CreateScale(nd.Scale) * Matrix4x4.CreateFromQuaternion(nd.Orientation)
                   * Matrix4x4.CreateTranslation(nd.Position);
            int up = SceneDb.PartParent[p];
            if (up >= 0) { p = up; continue; }
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj)
                || (SceneDb.ObjSeamFlags[obj.Index] & (uint)SeamFlag.Composed) == 0
                || !SceneDb.Objects.Valid(SceneDb.ObjAttachTo[obj.Index])) return true;
            int at = SceneDb.ObjAttachPart[obj.Index];
            if (at < 0) return true;
            p = at;
        }
        return false;
    }

    /// <summary>Where <paramref name="node"/> stands in <paramref name="model"/> at rest.</summary>
    internal static Matrix4x4 RestWorldOfNode(ModelDef model, int node)
    {
        Matrix4x4 w = Matrix4x4.Identity;
        for (int at = node, hop = 0; at >= 0 && at < model.Nodes.Length && hop < MaxRestHops; at = model.Nodes[at].Parent, hop++)
        {
            NodeDef nd = model.Nodes[at];
            w *= Matrix4x4.CreateScale(nd.Scale) * Matrix4x4.CreateFromQuaternion(nd.Orientation)
               * Matrix4x4.CreateTranslation(nd.Position);
        }
        return w;
    }

    private static Quaternion NormalizeQuat(Quaternion q)
    {
        float lsq = q.LengthSquared();
        if (lsq <= 0f) return Quaternion.Identity;
        float inv = 1f / MathF.Sqrt(lsq);
        return new Quaternion(q.X * inv, q.Y * inv, q.Z * inv, q.W * inv);
    }

    private static void SetDangly(IntPtr builder, int nodeIdx, DanglyDef d)
    {
        fixed (float* pc = d.Constraints)
            cxrs_mdlw_set_dangly(builder, nodeIdx, d.Constraints.Length == 0 ? null : pc,
                (nuint)d.Constraints.Length, d.Displacement, d.Tightness, d.Period);
    }

    private static void SetAnimMesh(IntPtr builder, int animIdx, int nodeIdx, AnimMeshDef am)
    {
        int vf = am.Positions.Length;
        int tf = am.Uvs.Length;
        int nv = vf > 0 ? am.Positions[0].Length : (tf > 0 ? am.Uvs[0].Length : 0);

        Vector3[] flatV = vf > 0 && nv > 0 ? new Vector3[nv * vf] : Array.Empty<Vector3>();
        if (flatV.Length > 0)
        {
            int dst = 0;
            for (int v = 0; v < nv; v++)
                for (int f = 0; f < vf; f++)
                    flatV[dst++] = v < am.Positions[f].Length ? am.Positions[f][v] : Vector3.Zero;
        }

        Vector2[] flatU = tf > 0 && nv > 0 ? new Vector2[nv * tf] : Array.Empty<Vector2>();
        if (flatU.Length > 0)
        {
            int dst = 0;
            for (int v = 0; v < nv; v++)
                for (int f = 0; f < tf; f++)
                    flatU[dst++] = v < am.Uvs[f].Length ? am.Uvs[f][v] : Vector2.Zero;
        }

        fixed (Vector3* pv = flatV)
        fixed (Vector2* pu = flatU)
        {
            cxrs_mdlw_set_animmesh(
                builder, animIdx, nodeIdx, am.SamplePeriod,
                (uint)vf, (uint)tf,
                flatV.Length == 0 ? null : pv, (nuint)flatV.Length,
                flatU.Length == 0 ? null : pu, (nuint)flatU.Length);
        }
    }

    private static void SetAabb(IntPtr builder, int nodeIdx, AabbDef aabb)
    {
        if (aabb.Tree.Length == 0) return;
        var recs = new AabbRec[aabb.Tree.Length];
        for (int i = 0; i < recs.Length; i++)
        {
            AabbNode n = aabb.Tree[i];
            recs[i] = new AabbRec { BMin = n.BMin, BMax = n.BMax, Left = n.Left, Right = n.Right, Face = n.Face, Plane = n.Plane };
        }
        fixed (AabbRec* pa = recs)
            cxrs_mdlw_set_aabb(builder, nodeIdx, pa, (nuint)recs.Length);
    }

    private static void SetLight(IntPtr builder, int nodeIdx, LightDef l)
    {
        var hdr = new LightHdr
        {
            FlareRadius = l.FlareRadius,
            Priority = l.Priority,
            AmbientOnly = l.AmbientOnly ? (byte)1 : (byte)0,
            Dynamic = l.Dynamic ? (byte)1 : (byte)0,
            AffectDynamic = l.AffectDynamic ? (byte)1 : (byte)0,
            Shadow = l.Shadow ? (byte)1 : (byte)0,
            GenerateFlare = l.GenerateFlare ? (byte)1 : (byte)0,
            Fading = l.Fading ? (byte)1 : (byte)0,
        };
        fixed (float* ps = l.FlareSizes)
        fixed (float* pp = l.FlarePositions)
        fixed (Vector3* pc = l.FlareColors)
        {
            cxrs_mdlw_set_light(
                builder, nodeIdx, &hdr,
                l.FlareSizes.Length == 0 ? null : ps, (nuint)l.FlareSizes.Length,
                l.FlarePositions.Length == 0 ? null : pp, (nuint)l.FlarePositions.Length,
                l.FlareColors.Length == 0 ? null : pc, (nuint)l.FlareColors.Length);
        }
        foreach (string tex in l.FlareTextures)
        {
            byte[] tb = EncodeMdl(tex);
            fixed (byte* pt = tb)
                cxrs_mdlw_add_light_flare_tex(builder, nodeIdx, pt, (nuint)tb.Length);
        }
    }

    private static void SetEmitter(IntPtr builder, int nodeIdx, EmitterDef e)
    {
        var hdr = new EmitterHdr
        {
            DeadSpace = e.DeadSpace,
            BlastRadius = e.BlastRadius,
            BlastLength = e.BlastLength,
            XGrid = e.XGrid,
            YGrid = e.YGrid,
            SpawnType = e.SpawnType,
            Flags = e.Flags,
            RenderOrder = (short)e.RenderOrder,
            TwoSidedTex = e.TwoSidedTex ? (byte)1 : (byte)0,
            LoopFlag = e.Loop ? (byte)1 : (byte)0,
        };
        byte[] u = EncodeMdl(e.Update);
        byte[] r = EncodeMdl(e.Render);
        byte[] bl = EncodeMdl(e.Blend);
        byte[] t = EncodeMdl(e.Texture);
        byte[] ch = EncodeMdl(e.ChunkName);
        fixed (byte* pu = u)
        fixed (byte* pr = r)
        fixed (byte* pbl = bl)
        fixed (byte* pt = t)
        fixed (byte* pch = ch)
        {
            cxrs_mdlw_set_emitter(
                builder, nodeIdx, &hdr,
                pu, (nuint)u.Length, pr, (nuint)r.Length, pbl, (nuint)bl.Length,
                pt, (nuint)t.Length, pch, (nuint)ch.Length);
        }
    }

    private static void SetReference(IntPtr builder, int nodeIdx, ReferenceDef r)
    {
        byte[] mb = EncodeMdl(r.Model);
        fixed (byte* pm = mb)
            cxrs_mdlw_set_reference(builder, nodeIdx, pm, (nuint)mb.Length, r.Reattachable ? (byte)1 : (byte)0);
    }

    /// <summary>Encode an MDL string to its 1-to-1 single-byte representation (Latin-1/CP1252, MDL-BIN-007),
    /// as <see cref="MdlBlock"/> reads one, without UTF-8 expansion.</summary>
    private static byte[] EncodeMdl(string? s) =>
        string.IsNullOrEmpty(s) ? Array.Empty<byte>() : Encoding.Latin1.GetBytes(s);

    // ---- byte-buffer helpers (CX0001-clean: indexed loads/stores, no raw pointer arithmetic) ----

    private static string ReadUtf8(byte* ptr, nuint len)
    {
        if (ptr == null || len == 0) return "";
        int n = (int)Math.Min(len, 4096u);
        var buf = new byte[n];
        for (int i = 0; i < n; i++) buf[i] = ptr[i];
        return Encoding.UTF8.GetString(buf);
    }

    private static string ReadCString(byte* ptr, int cap)
    {
        if (ptr == null || cap <= 0) return "";
        int n = 0;
        while (n < cap && ptr[n] != 0) n++;
        if (n == 0) return "";
        var buf = new byte[n];
        for (int i = 0; i < n; i++) buf[i] = ptr[i];
        return Encoding.UTF8.GetString(buf);
    }

    private static void WriteReply(string msg, byte* dst, nuint cap)
    {
        if (dst == null || cap == 0) return;
        byte[] bytes = Encoding.UTF8.GetBytes(msg);
        int max = (int)Math.Min((ulong)(cap - 1), (ulong)bytes.Length);
        for (int i = 0; i < max; i++) dst[i] = bytes[i];
        dst[max] = 0;
    }
}
