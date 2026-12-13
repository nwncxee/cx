using System;
using System.Globalization;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Alloy.Mdl;

/// <summary>P/Invoke bindings for the Verus-verified Phase 17 MDL lexer, ASCII validator/graph helpers,
/// and post-process primitives in <c>cxrs</c>. Declared inside <c>CX.Alloy.Mdl</c> (matching
/// <see cref="MdlBinaryNative"/>) so <c>tools/mdlcheck</c> builds standalone without <c>CX.Framework</c>.</summary>
internal static unsafe class MdlAssetsNative
{
    internal const byte CmdNone = 0, CmdNewModel = 1, CmdSetSuperModel = 2, CmdClassification = 3,
                        CmdSetAnimationScale = 4, CmdIgnoreFog = 5, CmdBeginModelGeom = 6,
                        CmdBeginWalkmeshGeom = 7, CmdNewAnim = 8;

    [StructLayout(LayoutKind.Sequential)]
    internal struct LineSpan
    {
        public nuint Start, End, NextAt;
        public byte Dropped;
        private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct WordSpan
    {
        public nuint Start, End;
        public byte Found;
        private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct IntScan
    {
        public int Value;
        public byte Matched;
        private byte _p0, _p1, _p2;
        public nuint NextAt;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct CapResult
    {
        public int Count;
        public byte Clamped;
        private byte _p0, _p1, _p2;
    }

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_is_sep(byte c);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_is_space(byte c);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_cstr_len(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_next_line(byte* ptr, nuint len, nuint at, LineSpan* outSpan);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_first_word_end(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_skip_blanks(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_eq_ascii_icase(byte* aPtr, nuint aLen, byte* bPtr, nuint bLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_starts_with_exact(byte* sPtr, nuint sLen, byte* pPtr, nuint pLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_scan_word(byte* ptr, nuint len, nuint at, WordSpan* outSpan);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_word_at(byte* ptr, nuint len, int idx, WordSpan* outSpan);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_count_words(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_scan_int(byte* ptr, nuint len, nuint at, int oldVal, IntScan* outScan);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_parse_int_or_bool(byte* ptr, nuint len, int oldVal);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_parse_bool(byte* ptr, nuint len, byte oldVal);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_float_prefix_end(byte* ptr, nuint len, nuint at);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_node_kind(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_model_type(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_classify_render_hint(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_top_command(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_cap_elements(int declared, nuint remaining, int stride, byte isBlob, CapResult* outRes);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_blob_slice_fits(nuint at, nuint dataLen, int count, int stride, nuint* outBytes);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_track_fits(int ctlType, int columns, byte bezier, nuint keyCount, nuint valueCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_break_parent_cycles(int* parents, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_prune_to_anim_root(
        int* parents, nuint len, int rootIdx, byte* outKeep, byte* outClearCtl, int* outRemap, nuint* outKept);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_reorder_children(
        int* children, nuint childLen, byte* isMesh, int* transHint, nuint nodeCount);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_build_touch_counts(
        int* v0, int* v1, int* v2, nuint faceCount, nuint verts, int* outAt, nuint outAtLen, nuint* outTotal);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_build_touch_fill(
        int* v0, int* v1, int* v2, nuint faceCount, nuint verts, int* at, nuint atLen, int* outList, nuint listLen);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_purge_degenerate_faces(
        int* v0, int* v1, int* v2, nuint faceCount, int* outKeep, nuint outKeepCap, nuint* outKept);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_skin_bone_slot_index(int vertIdx, int slot, nuint boneIndicesLen, nuint* outIdx);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_normalize_vec3(float x, float y, float z, float* outXyz);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_derive_aabb_plane(float* c0Min, float* c0Max, float* c1Min, float* c1Max);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_axis_angle_to_quat(float x, float y, float z, float angle, float* outXyzw);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_aa_mdl_pack_color_rgb(float r, float g, float b);

    internal static bool IsSep(byte c) => cxrs_p17_aa_mdl_is_sep(c) != 0;
    internal static bool IsSpace(byte c) => cxrs_p17_aa_mdl_is_space(c) != 0;

    internal static int CstrLen(ReadOnlySpan<byte> s)
    {
        fixed (byte* p = s) return (int)cxrs_p17_aa_mdl_cstr_len(p, (nuint)s.Length);
    }

    internal static LineSpan NextLine(ReadOnlySpan<byte> data, int at)
    {
        LineSpan span = default;
        fixed (byte* p = data)
            _ = cxrs_p17_aa_mdl_next_line(p, (nuint)data.Length, at < 0 ? 0 : (nuint)at, &span);
        return span;
    }

    internal static int FirstWordEnd(ReadOnlySpan<byte> line)
    {
        fixed (byte* p = line) return (int)cxrs_p17_aa_mdl_first_word_end(p, (nuint)line.Length);
    }

    internal static int SkipBlanks(ReadOnlySpan<byte> s)
    {
        fixed (byte* p = s) return (int)cxrs_p17_aa_mdl_skip_blanks(p, (nuint)s.Length);
    }

    internal static bool EqAsciiIcase(ReadOnlySpan<byte> word, string key)
    {
        if (word.Length != key.Length) return false;
        Span<byte> kb = key.Length <= 64 ? stackalloc byte[key.Length] : new byte[key.Length];
        for (int i = 0; i < key.Length; i++) kb[i] = (byte)key[i];
        fixed (byte* wp = word)
        fixed (byte* kp = kb)
            return cxrs_p17_aa_mdl_eq_ascii_icase(wp, (nuint)word.Length, kp, (nuint)kb.Length) != 0;
    }

    internal static bool StartsWithExact(ReadOnlySpan<byte> s, string lit)
    {
        if (s.Length < lit.Length) return false;
        Span<byte> pb = lit.Length <= 64 ? stackalloc byte[lit.Length] : new byte[lit.Length];
        for (int i = 0; i < lit.Length; i++) pb[i] = (byte)lit[i];
        fixed (byte* sp = s)
        fixed (byte* pp = pb)
            return cxrs_p17_aa_mdl_starts_with_exact(sp, (nuint)s.Length, pp, (nuint)pb.Length) != 0;
    }

    internal static WordSpan ScanWord(ReadOnlySpan<byte> s, int at)
    {
        WordSpan span = default;
        fixed (byte* p = s)
            _ = cxrs_p17_aa_mdl_scan_word(p, (nuint)s.Length, at < 0 ? 0 : (nuint)at, &span);
        return span;
    }

    internal static WordSpan WordAt(ReadOnlySpan<byte> s, int idx)
    {
        WordSpan span = default;
        fixed (byte* p = s)
            _ = cxrs_p17_aa_mdl_word_at(p, (nuint)s.Length, idx, &span);
        return span;
    }

    internal static int CountWords(ReadOnlySpan<byte> s)
    {
        fixed (byte* p = s) return (int)cxrs_p17_aa_mdl_count_words(p, (nuint)s.Length);
    }

    internal static IntScan ScanInt(ReadOnlySpan<byte> s, int at, int oldVal)
    {
        IntScan res = default;
        fixed (byte* p = s)
            _ = cxrs_p17_aa_mdl_scan_int(p, (nuint)s.Length, at < 0 ? 0 : (nuint)at, oldVal, &res);
        return res;
    }

    internal static int ParseIntOrBool(ReadOnlySpan<byte> s, int oldVal)
    {
        fixed (byte* p = s) return cxrs_p17_aa_mdl_parse_int_or_bool(p, (nuint)s.Length, oldVal);
    }

    internal static bool ParseBool(ReadOnlySpan<byte> s, bool oldVal)
    {
        fixed (byte* p = s) return cxrs_p17_aa_mdl_parse_bool(p, (nuint)s.Length, oldVal ? (byte)1 : (byte)0) != 0;
    }

    internal static int FloatPrefixEnd(ReadOnlySpan<byte> s, int at)
    {
        fixed (byte* p = s) return (int)cxrs_p17_aa_mdl_float_prefix_end(p, (nuint)s.Length, at < 0 ? 0 : (nuint)at);
    }

    internal static NodeKind ClassifyNodeKind(ReadOnlySpan<byte> t)
    {
        fixed (byte* p = t) return (NodeKind)cxrs_p17_aa_mdl_classify_node_kind(p, (nuint)t.Length);
    }

    internal static byte ClassifyModelType(ReadOnlySpan<byte> args)
    {
        fixed (byte* p = args) return cxrs_p17_aa_mdl_classify_model_type(p, (nuint)args.Length);
    }

    internal static int ClassifyRenderHint(ReadOnlySpan<byte> word)
    {
        fixed (byte* p = word) return cxrs_p17_aa_mdl_classify_render_hint(p, (nuint)word.Length);
    }

    internal static byte ClassifyTopCommand(ReadOnlySpan<byte> cmd)
    {
        fixed (byte* p = cmd) return cxrs_p17_aa_mdl_classify_top_command(p, (nuint)cmd.Length);
    }

    internal static CapResult CapElements(int declared, int remainingBytes, int stride, bool isBlob)
    {
        CapResult res = default;
        nuint rem = remainingBytes > 0 ? (nuint)remainingBytes : 0;
        _ = cxrs_p17_aa_mdl_cap_elements(declared, rem, stride, isBlob ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static bool BlobSliceFits(int at, int dataLen, int count, int stride, out int bytes)
    {
        bytes = 0;
        if (at < 0 || dataLen < 0) return false;
        nuint outBytes = 0;
        bool ok = cxrs_p17_aa_mdl_blob_slice_fits((nuint)at, (nuint)dataLen, count, stride, &outBytes) != 0;
        bytes = ok ? (int)outBytes : 0;
        return ok;
    }

    internal static bool TrackFits(int ctlType, int columns, bool bezier, int keyCount, int valueCount)
        => keyCount >= 0 && valueCount >= 0
           && cxrs_p17_aa_mdl_track_fits(ctlType, columns, bezier ? (byte)1 : (byte)0, (nuint)keyCount, (nuint)valueCount) != 0;

    internal static int BreakParentCycles(Span<int> parents)
    {
        fixed (int* p = parents) return (int)cxrs_p17_aa_mdl_break_parent_cycles(p, (nuint)parents.Length);
    }

    internal static int PruneToAnimRoot(
        ReadOnlySpan<int> parents, int rootIdx, Span<byte> outKeep, Span<byte> outClearCtl, Span<int> outRemap)
    {
        int n = Math.Min(parents.Length, Math.Min(outKeep.Length, Math.Min(outClearCtl.Length, outRemap.Length)));
        if (n <= 0) return 0;
        nuint kept = 0;
        fixed (int* pp = parents, rp = outRemap)
        fixed (byte* kp = outKeep, cp = outClearCtl)
            _ = cxrs_p17_aa_mdl_prune_to_anim_root(pp, (nuint)n, rootIdx, kp, cp, rp, &kept);
        return (int)kept;
    }

    internal static bool ReorderChildren(Span<int> children, ReadOnlySpan<byte> isMesh, ReadOnlySpan<int> transHint)
    {
        int nodes = Math.Min(isMesh.Length, transHint.Length);
        fixed (int* cp = children, tp = transHint)
        fixed (byte* mp = isMesh)
            return cxrs_p17_aa_mdl_reorder_children(cp, (nuint)children.Length, mp, tp, (nuint)nodes) != 0;
    }

    internal static bool BuildTouch(
        ReadOnlySpan<int> v0, ReadOnlySpan<int> v1, ReadOnlySpan<int> v2, int verts,
        out int[] at, out int[] list)
    {
        int fcount = Math.Min(v0.Length, Math.Min(v1.Length, v2.Length));
        if (verts < 0 || verts == int.MaxValue)
        {
            at = Array.Empty<int>();
            list = Array.Empty<int>();
            return false;
        }
        at = new int[verts + 1];
        nuint total = 0;
        bool ok;
        fixed (int* p0 = v0, p1 = v1, p2 = v2, pa = at)
            ok = cxrs_p17_aa_mdl_build_touch_counts(p0, p1, p2, (nuint)fcount, (nuint)verts, pa, (nuint)at.Length, &total) != 0;
        if (!ok || total > (nuint)int.MaxValue) { list = Array.Empty<int>(); return false; }
        list = new int[(int)total];
        fixed (int* p0 = v0, p1 = v1, p2 = v2, pa = at, pl = list)
            return cxrs_p17_aa_mdl_build_touch_fill(p0, p1, p2, (nuint)fcount, (nuint)verts, pa, (nuint)at.Length, pl, (nuint)list.Length) != 0;
    }

    internal static int PurgeDegenerateFaces(
        ReadOnlySpan<int> v0, ReadOnlySpan<int> v1, ReadOnlySpan<int> v2, Span<int> outKeep)
    {
        int fcount = Math.Min(v0.Length, Math.Min(v1.Length, v2.Length));
        if (fcount <= 0 || outKeep.Length < fcount) return 0;
        nuint kept = 0;
        fixed (int* p0 = v0, p1 = v1, p2 = v2, pk = outKeep)
            _ = cxrs_p17_aa_mdl_purge_degenerate_faces(p0, p1, p2, (nuint)fcount, pk, (nuint)outKeep.Length, &kept);
        return (int)kept;
    }

    internal static bool SkinBoneSlotIndex(int vertIdx, int slot, int boneIndicesLen, out int index)
    {
        index = 0;
        if (boneIndicesLen < 0) return false;
        nuint outIdx = 0;
        bool ok = cxrs_p17_aa_mdl_skin_bone_slot_index(vertIdx, slot, (nuint)boneIndicesLen, &outIdx) != 0;
        index = ok ? (int)outIdx : 0;
        return ok;
    }

    internal static Vector3 NormalizeVec3(Vector3 v)
    {
        float* o = stackalloc float[3];
        _ = cxrs_p17_aa_mdl_normalize_vec3(v.X, v.Y, v.Z, o);
        return new Vector3(o[0], o[1], o[2]);
    }

    internal static int DeriveAabbPlane(Vector3 c0Min, Vector3 c0Max, Vector3 c1Min, Vector3 c1Max)
    {
        float* a0 = stackalloc float[3];
        float* a1 = stackalloc float[3];
        float* b0 = stackalloc float[3];
        float* b1 = stackalloc float[3];
        a0[0] = c0Min.X; a0[1] = c0Min.Y; a0[2] = c0Min.Z;
        a1[0] = c0Max.X; a1[1] = c0Max.Y; a1[2] = c0Max.Z;
        b0[0] = c1Min.X; b0[1] = c1Min.Y; b0[2] = c1Min.Z;
        b1[0] = c1Max.X; b1[1] = c1Max.Y; b1[2] = c1Max.Z;
        return cxrs_p17_aa_mdl_derive_aabb_plane(a0, a1, b0, b1);
    }

    internal static Vector4 AxisAngleToQuat(float x, float y, float z, float angle)
    {
        float* o = stackalloc float[4];
        _ = cxrs_p17_aa_mdl_axis_angle_to_quat(x, y, z, angle, o);
        return new Vector4(o[0], o[1], o[2], o[3]);
    }

    internal static uint PackColorRgb(Vector3 c)
        => cxrs_p17_aa_mdl_pack_color_rgb(c.X, c.Y, c.Z);
}

/// <summary>The ASCII side's lexer, backed by the Verus-verified Rust core (<c>cxrs_p17_aa_mdl_*</c>) so a line
/// reads exactly as the engine reads it; span-based and allocation-free. <c>AurResGetNextLine</c> @0x432fa0 breaks
/// on <c>\r</c> or <c>\n</c>, folding <c>\r\n</c>; <c>dofile</c> @0x434930 left-trims spaces and tabs only and
/// drops a line then empty or starting with <c>#</c>; <c>firstword</c> @0x446630 splits only on NUL, tab, LF, CR
/// and space.</summary>
internal static class MdlTok
{
    /// <summary>The separators <c>firstword</c> stops on: NUL, tab, LF, CR, space (the engine's
    /// <c>0x100002601</c> bit set over bytes &lt;= 0x20).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsSep(byte c) => MdlAssetsNative.IsSep(c);

    /// <summary>The whitespace <c>sscanf</c> skips before a conversion, and that <c>%s</c> stops on.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsSpace(byte c) => MdlAssetsNative.IsSpace(c);

    /// <summary>Everything up to the first NUL: where a C string ends, and where every scan must stop.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static ReadOnlySpan<byte> Cstr(ReadOnlySpan<byte> s) => s[..MdlAssetsNative.CstrLen(s)];

    /// <summary>The next line of <paramref name="data"/> from <paramref name="at"/>, already trimmed as
    /// <c>dofile</c> trims it; <paramref name="at"/> advances past the break. An empty return is a line
    /// <c>dofile</c> would have dropped (blank or a <c>#</c> comment), and the caller skips it.</summary>
    internal static ReadOnlySpan<byte> NextLine(ReadOnlySpan<byte> data, ref int at)
    {
        MdlAssetsNative.LineSpan span = MdlAssetsNative.NextLine(data, at);
        at = (int)span.NextAt;
        return span.Dropped != 0 ? default : data[(int)span.Start..(int)span.End];
    }

    /// <summary>The line's first word -- the engine's <c>firstword</c>.</summary>
    internal static ReadOnlySpan<byte> First(ReadOnlySpan<byte> line)
        => line[..MdlAssetsNative.FirstWordEnd(line)];

    /// <summary>Case-insensitive ASCII compare against a literal keyword -- the engine's <c>strcasecmp</c>.</summary>
    internal static bool Is(ReadOnlySpan<byte> word, string key)
        => MdlAssetsNative.EqAsciiIcase(word, key);

    /// <summary>One <c>sscanf</c> call, field by field: the cursor is shared, conversions stop dead at the
    /// first failure, and <see cref="Matched"/> is sscanf's return value.</summary>
    internal ref struct Scan
    {
        private readonly ReadOnlySpan<byte> _s;
        private int _at;
        private bool _dead;

        internal Scan(ReadOnlySpan<byte> s)
        {
            _s = Cstr(s);
            _at = 0;
            _dead = false;
            Matched = 0;
        }

        /// <summary>How many conversions have succeeded: <c>sscanf</c>'s return value.</summary>
        internal int Matched;

        private void Space() { while (_at < _s.Length && IsSpace(_s[_at])) _at++; }

        /// <summary><c>%f</c>: the longest valid numeric prefix of the field.</summary>
        internal float Flt(float old)
        {
            if (_dead) return old;
            Space();
            int start = _at, end = MdlAssetsNative.FloatPrefixEnd(_s, start);
            if (end == start
                || !float.TryParse(_s[start..end], NumberStyles.Float, CultureInfo.InvariantCulture, out float v))
            { _dead = true; return old; }
            _at = end;
            Matched++;
            return v;
        }

        /// <summary><c>%d</c>: an optional sign then the longest run of digits.</summary>
        internal int Int(int old)
        {
            if (_dead) return old;
            MdlAssetsNative.IntScan res = MdlAssetsNative.ScanInt(_s, _at, old);
            if (res.Matched == 0) { _dead = true; return old; }
            _at = (int)res.NextAt;
            Matched++;
            return res.Value;
        }

        /// <summary><c>%s</c>: the next run of non-whitespace bytes. Empty means the conversion failed, which
        /// kills the rest of the call as sscanf does.</summary>
        internal ReadOnlySpan<byte> Word()
        {
            if (_dead) return default;
            MdlAssetsNative.WordSpan res = MdlAssetsNative.ScanWord(_s, _at);
            if (res.Found == 0) { _dead = true; return default; }
            _at = (int)res.End;
            Matched++;
            return _s[(int)res.Start..(int)res.End];
        }
    }

    /// <summary>Word <paramref name="i"/> of <paramref name="s"/> (0-based), or empty. Independent of any
    /// scan cursor: for a keyword test or a field count, never for a value sscanf reads sequentially.</summary>
    internal static ReadOnlySpan<byte> Word(ReadOnlySpan<byte> s, int i)
    {
        MdlAssetsNative.WordSpan res = MdlAssetsNative.WordAt(s, i);
        return res.Found == 0 ? default : s[(int)res.Start..(int)res.End];
    }

    /// <summary>How many whitespace-separated words <paramref name="s"/> holds.</summary>
    internal static int Words(ReadOnlySpan<byte> s) => MdlAssetsNative.CountWords(s);

    /// <summary><c>Parse(char const*, float&amp;)</c> @0x446770: one <c>sscanf("%f")</c>.</summary>
    internal static float Flt(ReadOnlySpan<byte> s, float old)
    {
        var sc = new Scan(s);
        return sc.Flt(old);
    }

    /// <summary><c>Parse(char const*, int&amp;)</c> @0x446790: <c>sscanf("%d")</c>, and when that matches
    /// nothing the field is re-read as a word and <c>TRUE</c>/<c>FALSE</c> accepted (case-insensitively).
    /// Anything else leaves the field alone.</summary>
    internal static int Int(ReadOnlySpan<byte> s, int old) => MdlAssetsNative.ParseIntOrBool(s, old);

    /// <summary><c>Parse(char const*, Vector&amp;)</c> @0x4466a0: <c>sscanf("%f %f %f")</c>, which stops at
    /// the first field that does not convert and leaves the rest of the vector alone.</summary>
    internal static Vector3 Vec3(ReadOnlySpan<byte> s, Vector3 old)
    {
        var sc = new Scan(s);
        float x = sc.Flt(old.X), y = sc.Flt(old.Y), z = sc.Flt(old.Z);
        return new Vector3(x, y, z);
    }

    /// <summary><c>Parse(char const*, Vector4&amp;)</c> @0x4466c0: <c>sscanf("%f %f %f %f")</c>.</summary>
    internal static Vector4 Vec4(ReadOnlySpan<byte> s, Vector4 old)
    {
        var sc = new Scan(s);
        float x = sc.Flt(old.X), y = sc.Flt(old.Y), z = sc.Flt(old.Z), w = sc.Flt(old.W);
        return new Vector4(x, y, z, w);
    }

    /// <summary><c>Parse(char const*, char*)</c> @0x446740: <c>sscanf("%s")</c>, lower-cased. The engine
    /// writes an EMPTY string when the conversion matches nothing, so this does too.</summary>
    internal static string Str(ReadOnlySpan<byte> s)
    {
        var sc = new Scan(s);
        ReadOnlySpan<byte> w = sc.Word();
        return w.Length == 0 ? "" : Text(w);
    }

    /// <summary>A word as a lower-cased ASCII string.</summary>
    internal static string Text(ReadOnlySpan<byte> w)
    {
        Span<char> buf = w.Length <= 128 ? stackalloc char[w.Length] : new char[w.Length];
        for (int i = 0; i < w.Length; i++)
        {
            int c = w[i];
            buf[i] = (char)(c >= 'A' && c <= 'Z' ? c + 32 : c);
        }
        return new string(buf);
    }

    /// <summary>A word as an ASCII string with its case kept (a node name, which the engine compares
    /// case-insensitively but stores verbatim).</summary>
    internal static string TextRaw(ReadOnlySpan<byte> w)
    {
        Span<char> buf = w.Length <= 128 ? stackalloc char[w.Length] : new char[w.Length];
        for (int i = 0; i < w.Length; i++) buf[i] = (char)w[i];
        return new string(buf);
    }

    /// <summary><c>Parse(char const*, bool&amp;)</c> @0x446900: FOUR spellings only -- <c>true</c>,
    /// <c>false</c>, <c>1</c>, <c>0</c>, compared case-insensitively as whole words. <c>yes</c>, <c>on</c> and
    /// <c>2</c> all leave the field at its previous value.</summary>
    internal static bool Bool(ReadOnlySpan<byte> s, bool old) => MdlAssetsNative.ParseBool(s, old);
}
