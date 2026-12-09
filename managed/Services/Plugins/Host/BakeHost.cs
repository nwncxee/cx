using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_bake.h <c>CxBakeService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxBakeTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, int> Claim;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, int> SetParam;
    public delegate* unmanaged[Cdecl]<int, ulong, int> SetKey;
}

/// <summary>The <c>cx.bake</c> service: one plugin's say in the lightmap bake. It owns the bake shader's
/// <c>uBakePlug</c> vec4, which the <c>cx_plug_bake.glsl</c> slot reads (the bake draws through its own loose uniform
/// block, not the frame's <c>uCxPlug</c> array), and a 64-bit look value. Both fold into the bake cache key, so a change
/// re-bakes; with no owner nothing folds and the keys are the ones CX makes alone.</summary>
internal sealed unsafe class BakeHost : IPluginHostService
{
    public string Name => "cx.bake";
    public uint Version => 1;

    private sealed class BakeHostState
    {
        public int Owner = -1;
        public Vector4 Param;
        public ulong Key;
        public CxBakeTable* Table;
    }

    private static readonly BakeHostState _s = new();

    /// <summary>A plugin owns the bake's look: <see cref="Param"/> and <see cref="Key"/> belong in the cache key.</summary>
    internal static bool Claimed => _s.Owner >= 0;
    /// <summary>The bake shader's <c>uBakePlug</c>; zero until the owner sets it.</summary>
    internal static Vector4 Param => _s.Param;
    /// <summary>The owner's look value.</summary>
    internal static ulong Key => _s.Key;

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxBakeTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxBakeTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxBakeTable);
        t->Claim = &HClaim;
        t->SetParam = &HSetParam;
        t->SetKey = &HSetKey;
        _s.Table = t;
        return t;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HClaim(int self)
    {
        if (NativeHost.InitializingId(self).Length == 0) return -5;
        if (_s.Owner >= 0) return _s.Owner == self ? 0 : -4;   // one plugin owns the bake
        _s.Owner = self;   // during init nothing is keyed yet: the first keys already carry the claim
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSetParam(int self, float x, float y, float z, float w)
    {
        if (self != _s.Owner || _s.Owner < 0) return -4;
        var v = new Vector4(x, y, z, w);
        if (v == _s.Param) return 0;
        _s.Param = v;
        Rekey(self);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSetKey(int self, ulong key)
    {
        if (self != _s.Owner || _s.Owner < 0) return -4;
        if (key == _s.Key) return 0;
        _s.Key = key;
        Rekey(self);
        return 0;
    }

    /// <summary>Re-keys the bake after init; during init no key exists yet, and the bake's statics stay untouched.</summary>
    private static void Rekey(int self)
    {
        if (NativeHost.InitializingId(self).Length == 0) LightmapBake.RekeyAll();
    }

    /// <summary>For the self-check: no owner, zero look.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Owner = -1;
        _s.Param = default;
        _s.Key = 0;
    }
}
