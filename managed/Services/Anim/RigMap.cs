using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Which node is which pose bone on a body, backed by Rust (`cx_host::services::rig_map`).
/// </summary>
internal static unsafe partial class RigMap
{
    private const int HeadSlot = 8;
    internal const int MaxChain = 16;

    private static readonly string[] StockNames = ["rthigh_g", "rshin_g", "rfoot_g", "lthigh_g", "lshin_g", "lfoot_g", "torso_g", "neck_g",
                                                   "head_g", "pelvis_g", "rbicep_g", "rforearm_g", "rhand_g", "lbicep_g", "lforearm_g", "lhand_g"];
    internal static readonly byte[][] Stock = Terminated(StockNames);

    private sealed class RigMapState
    {
        public ulong Gen;
        public bool DbSet;
        public readonly Dictionary<(ulong, ulong, int), byte[][]> Rigs = new();
        public readonly Dictionary<int, (byte[] Name, string Text)> Heads = new();
    }

    private static readonly RigMapState _s = new();

    private static void PushDbCallbacks()
    {
        _s.DbSet = true;
        RustHost.AnimRigSetDb(
            CX.Alloy.Renderer.On || PoseRig.Db,
            (nuint)(delegate* unmanaged[Cdecl]<nint, ulong*, ulong*, void>)&DbModelKeyCb,
            (nuint)(delegate* unmanaged[Cdecl]<nint, byte*, nuint, nuint>)&DbModelChainCb);
    }

    private static void EnsureDbCallbacks()
    {
        if (_s.DbSet) return;
        PushDbCallbacks();
    }

    internal static void Init(ExtenderLog log)
    {
        _ = log;
        PushDbCallbacks();
        RustHost.AnimRigInit();
    }

    internal static byte[][] Of(IntPtr body, int row)
    {
        EnsureDbCallbacks();
        SyncGen();
        (ulong lo, ulong hi) = PoseRig.ModelKey(body);
        if (_s.Rigs.TryGetValue((lo, hi, row), out byte[][]? rig)) return rig;
        string packed = RustHost.AnimRigOfPacked(body, row, PoseRig.Db || CX.Alloy.Renderer.On, out bool cacheable);
        string[] parts = packed.Split('\n');
        rig = parts.Length == StockNames.Length ? Terminated(parts) : Stock;
        if (cacheable) _s.Rigs[(lo, hi, row)] = rig;
        return rig;
    }

    internal static (byte[] Name, string Text) Head(int row)
    {
        SyncGen();
        if (_s.Heads.TryGetValue(row, out var head)) return head;
        string text = RustHost.AnimRigHeadText(row, out bool cacheable);
        head = (Terminated(text), text);
        if (cacheable) _s.Heads[row] = head;
        return head;
    }

    internal static int Appearance(IntPtr creature) => RustHost.AnimRigAppearance(creature);

    internal static byte[][] Build(List<string> chain, string head, Dictionary<string, string[]> rows)
    {
        string[]? row = null;
        foreach (string model in chain)
            if (rows.TryGetValue(model, out row)) break;
        string[] names = (string[])(row ?? StockNames).Clone();
        names[HeadSlot] = head;
        return Terminated(names);
    }

    internal static (ulong, ulong) Key(byte* s) => RustHost.AnimRigKey(s);

    internal static (ulong, ulong) Key(string s) => RustHost.AnimRigKey(s);

    /// <summary>A 2DA cell as text, or null when the engine refuses it: a blank (<c>****</c>) cell, or no such row or column.</summary>
    internal static string? Cell(IntPtr table, int row, string column) => RustHost.AnimRigCell(table, row, column);

    private static void SyncGen()
    {
        ulong g = RustHost.AnimRigCacheGen();
        if (g == _s.Gen) return;
        _s.Gen = g;
        _s.Rigs.Clear();
        _s.Heads.Clear();
    }

    private static byte[][] Terminated(string[] names)
    {
        var rig = new byte[names.Length][];
        for (int i = 0; i < names.Length; i++) rig[i] = Terminated(names[i]);
        return rig;
    }

    private static byte[] Terminated(string name)
        => name.Length == 0 ? [] : Encoding.Latin1.GetBytes(name.ToLowerInvariant() + "\0");

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbModelKeyCb(nint gob, ulong* outLo, ulong* outHi)
    {
        (ulong lo, ulong hi) = PoseRig.ModelKey(gob);
        *outLo = lo;
        *outHi = hi;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nuint DbModelChainCb(nint gob, byte* outBuf, nuint cap)
        => RustHost.AnimWriteLines(PoseRig.ModelChain(gob), outBuf, cap);
}
