using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_look.h <c>CxLookRecipe</c>: what CX knows of a recipe when it asks the classifier.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxLookRecipe
{
    public uint Size;
    public int Recipe;
    public uint Flags;
    public float MeanR, MeanG, MeanB;
    public float CentreX, CentreY, CentreZ, Radius;
    public float Rise;
    public byte* Texture, Node, Model;
}

/// <summary>sdk/services/cx_look.h <c>CxLookService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxLookTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, delegate* unmanaged[Cdecl]<void*, CxLookRecipe*, uint*, void>, void*, int> Classifier;
    public delegate* unmanaged[Cdecl]<void> Reclassify;
    public delegate* unmanaged[Cdecl]<int, float, float> UpShare;
    public delegate* unmanaged[Cdecl]<int, ulong, float> SurfaceShare;
}

/// <summary>The <c>cx.look</c> service: one plugin classifies each draw recipe into the record's two look lanes
/// (<c>CxDraw.leaf.xy</c>, cx_leaf.glsl), which its cx.shader slots read. Asked when a recipe's class settles
/// (<see cref="DrawRecipe"/>'s <c>ClassifyLook</c>), never per draw: the record copies the recipe's lanes.</summary>
internal sealed unsafe class LookHost : IPluginHostService
{
    public string Name => "cx.look";
    public uint Version => 1;

    /// <summary>sdk/services/cx_look.h <c>CX_LOOK_*</c> recipe flags.</summary>
    internal const uint FlagLit = 1, FlagWash = 2, FlagAnimMesh = 4, FlagSkinned = 8, FlagDangly = 16, FlagContent = 32,
                        FlagEffect = 64, FlagCutout = 128, FlagWater = 256, FlagCovCutout = 512, FlagCovBlended = 1024,
                        FlagRippleTxi = 2048, FlagMean = 4096;
    /// <summary>The longest name handed over, in UTF-8 bytes; a longer one is cut.</summary>
    private const int NameBytes = 255;

    private sealed class LookHostState
    {
        public delegate* unmanaged[Cdecl]<void*, CxLookRecipe*, uint*, void> Fn;
        public void* User;
        public string Plugin = "";
        public CxLookTable* Table;
    }

    private static readonly LookHostState _s = new();

    /// <summary>Does a plugin classify recipes?</summary>
    internal static bool Active => _s.Fn != null;

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxLookTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxLookTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxLookTable);
        t->Classifier = &HClassifier;
        t->Reclassify = &HReclassify;
        t->UpShare = &HUpShare;
        t->SurfaceShare = &HSurfaceShare;
        _s.Table = t;
        return t;
    }

    /// <summary>The classifier's lanes for <paramref name="rec"/>, its names copied as NUL-terminated UTF-8; both zero
    /// with no classifier. Cold: once per recipe whose class settled.</summary>
    internal static void Classify(ref CxLookRecipe rec, string texture, string node, string model, out uint x, out uint y)
    {
        x = 0; y = 0;
        LookHostState s = _s;
        if (s.Fn == null) return;
        Span<byte> t = stackalloc byte[NameBytes + 1], n = stackalloc byte[NameBytes + 1], m = stackalloc byte[NameBytes + 1];
        Utf8(texture, t); Utf8(node, n); Utf8(model, m);
        rec.Size = (uint)sizeof(CxLookRecipe);
        uint* lanes = stackalloc uint[2];
        lanes[0] = 0; lanes[1] = 0;
        fixed (byte* tp = t, np = n, mp = m)
        fixed (CxLookRecipe* p = &rec)
        {
            p->Texture = tp; p->Node = np; p->Model = mp;
            s.Fn(s.User, p, lanes);
            p->Texture = p->Node = p->Model = null;
        }
        x = lanes[0]; y = lanes[1];
    }

    /// <summary><paramref name="s"/> into <paramref name="dst"/> as NUL-terminated UTF-8, cut at a whole character.</summary>
    private static void Utf8(string s, Span<byte> dst)
    {
        int n = 0;
        foreach (Rune r in s.EnumerateRunes())
        {
            if (n + r.Utf8SequenceLength > dst.Length - 1) break;
            n += r.EncodeToUtf8(dst[n..]);
        }
        dst[n] = 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HClassifier(int self, delegate* unmanaged[Cdecl]<void*, CxLookRecipe*, uint*, void> fn, void* user)
    {
        string id = NativeHost.InitializingId(self);
        if (id.Length == 0 || fn == null) return -1;
        if (_s.Fn != null && _s.Plugin != id) return -4;   // one classifier
        _s.Fn = fn; _s.User = user; _s.Plugin = id;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HReclassify() => DrawRecipe.ReclassifyLooks();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float HUpShare(int recipe, float cosMin) => DrawRecipe.LookUpShare(recipe, cosMin);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float HSurfaceShare(int recipe, ulong rows) => DrawRecipe.LookSurfaceShare(recipe, rows);

    /// <summary>For the self-check: a classifier stands in, or none.</summary>
    internal static void SetForSelfCheck(delegate* unmanaged[Cdecl]<void*, CxLookRecipe*, uint*, void> fn, void* user)
    {
        _s.Fn = fn; _s.User = user; _s.Plugin = fn == null ? "" : "selfcheck";
    }
}
