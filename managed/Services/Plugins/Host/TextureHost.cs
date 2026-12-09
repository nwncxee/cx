using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_texture.h <c>CxTextureService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxTextureTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<void*, int, int, int, byte*> Out;
    public delegate* unmanaged[Cdecl]<int, uint, ulong, int> ProvideMaps;
    public delegate* unmanaged[Cdecl]<void> Reload;
}

/// <summary>sdk/services/cx_texture.h <c>CxTexOffer</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxTexOffer
{
    public byte* Resref;
    public int Kind, Width, Height;
    public uint Flags;
    public ulong Variant;
}

/// <summary>sdk/services/cx_texture.h <c>CxTexWork</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxTexWork
{
    public byte* Resref;
    public int Kind, Width, Height;
    public uint Flags, Maps;
    public byte* Src;
    public ulong Variant;
    public byte* Note, Why;
    public void* Host;
}

/// <summary>The <c>cx.texture</c> service: a plugin's pixels for a texture as it loads. CX keeps the decode, the disk cache,
/// the BC encode and the upload (<c>TexRegistry</c>); the plugin answers three points with plain pixels: the offer (does
/// it want this texture, and under which settings), the upscale and the derived maps, both on the registry's one
/// background rebuild thread. A draw that binds a derived normal map carries leaf.z (<c>DrawRecipe.PluginMapped</c>).</summary>
internal sealed unsafe class TextureHost : IPluginHostService
{
    public string Name => "cx.texture";
    public uint Version => 1;

    /// <summary>sdk/services/cx_texture.h's layouts and flags.</summary>
    internal const int KindRgba8 = 0, KindPlt = 1;
    internal const uint FlagWrap = 0x1, FlagCutout = 0x2, FlagEnvMap = 0x4, FlagTga = 0x8;  // not-an-offset: plugin ABI flag bits
    internal const uint MapNormal = 0x1, MapHeight = 0x2, MapRough = 0x4, MapsAll = MapNormal | MapHeight | MapRough;  // not-an-offset: plugin ABI flag bits
    /// <summary>The scales an upscale may take, and the largest side a derived map may have.</summary>
    internal const int MinScale = 2, MaxScale = 4, MaxMapSide = 4096;

    /// <summary>One rebuild's results, filled through <c>out</c> while its point runs.</summary>
    private sealed class WorkState
    {
        public void* Ctx;
        public int Point = -1, Kind, W, H;
        public uint Maps;
        /// <summary>Index 0 the upscale, 1..3 the normal, height and roughness maps.</summary>
        public readonly byte*[] Buf = new byte*[4];
        public readonly int[] BufW = new int[4], BufH = new int[4];
    }

    private sealed class TextureHostState
    {
        public int Offer = -1, Upscale = -1, Maps = -1;
        public uint Provided;
        public ulong MapsVariant;
        public string MapsPlugin = "";
        public CxTextureTable* Table;
        public readonly WorkState Work = new();
    }

    private static readonly TextureHostState _s = new();

    /// <summary>The points' ids, for the registry's seams.</summary>
    internal static int OfferPoint => _s.Offer;
    internal static int UpscalePoint => _s.Upscale;
    internal static int MapsPoint => _s.Maps;

    /// <summary>The derived maps a plugin makes (and answers <c>cx.texture.maps</c> for): draws acquire only these.</summary>
    internal static uint MapsProvided => HookPoints.Hooked(_s.Maps) ? _s.Provided : 0;
    /// <summary>The variant the provided maps' cache is keyed with.</summary>
    internal static ulong MapsVariant => _s.MapsVariant;
    /// <summary>Does a plugin upscale: it hears the offer and makes the image.</summary>
    internal static bool Upscales => HookPoints.Hooked(_s.Offer) && HookPoints.Hooked(_s.Upscale);

    public void Prepare(HookService hooks, ExtenderLog log)
    {
        _s.Offer = HookPoints.DeclareHost("cx.texture.offer");
        _s.Upscale = HookPoints.DeclareHost("cx.texture.upscale");
        _s.Maps = HookPoints.DeclareHost("cx.texture.maps");
    }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxTextureTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxTextureTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxTextureTable);
        t->Out = &HOut;
        t->ProvideMaps = &HProvideMaps;
        t->Reload = &HReload;
        _s.Table = t;
        return t;
    }

    /// <summary>The bytes a texel takes in layout <paramref name="kind"/>.</summary>
    internal static int TexelBytes(int kind) => kind == KindPlt ? 2 : 4;

    /// <summary>The variant a plugin wants texture <paramref name="resref"/> upscaled under, or 0. A loader thread; nothing
    /// is decoded yet.</summary>
    internal static ulong Offer(string resref, int kind, int w, int h, uint flags)
    {
        if (!Upscales) return 0;
        Span<byte> name = stackalloc byte[128];
        CxTexOffer o = new() { Resref = Utf8(resref, name), Kind = kind, Width = w, Height = h, Flags = flags };
        HookPoints.Before(_s.Offer, &o);
        HookPoints.After(_s.Offer, &o);
        return o.Variant;
    }

    /// <summary>One rebuild through <paramref name="point"/> (<see cref="UpscalePoint"/> or <see cref="MapsPoint"/>) of
    /// level 0 <paramref name="src"/>. The background rebuild thread only. The results land in <paramref name="images"/>
    /// (index 0 the upscale, 1..3 the normal, height and roughness maps) with their sizes; false, and
    /// <paramref name="why"/>, when the plugin made nothing.</summary>
    internal static bool Run(int point, string resref, int kind, int w, int h, uint flags, uint maps, byte[] src, ref ulong variant,
                             byte[]?[] images, int[] iw, int[] ih, out string note, out string why)
    {
        note = why = "";
        Array.Clear(images);
        if (!HookPoints.Hooked(point)) { why = "no plugin makes it"; return false; }
        WorkState ws = _s.Work;
        lock (ws)
        {
            Span<byte> name = stackalloc byte[128];
            fixed (byte* s = src)
            {
                CxTexWork c = new()
                {
                    Resref = Utf8(resref, name), Kind = kind, Width = w, Height = h, Flags = flags, Maps = maps, Src = s, Variant = variant,
                };
                ws.Ctx = &c; ws.Point = point; ws.Kind = kind; ws.W = w; ws.H = h; ws.Maps = maps;
                try
                {
                    HookPoints.Before(point, &c);
                    HookPoints.After(point, &c);
                    variant = c.Variant;
                    note = Str(c.Note);
                    why = Str(c.Why);
                    bool any = false;
                    for (int i = 0; i < ws.Buf.Length; i++)
                    {
                        if (ws.Buf[i] == null) continue;
                        int n = ws.BufW[i] * ws.BufH[i] * (i == 0 ? TexelBytes(kind) : 4);
                        images[i] = new byte[n];
                        Marshal.Copy((IntPtr)ws.Buf[i], images[i]!, 0, n);
                        iw[i] = ws.BufW[i]; ih[i] = ws.BufH[i];
                        any = true;
                    }
                    if (!any && why.Length == 0) why = "the plugin wrote no image";
                    return any;
                }
                finally
                {
                    for (int i = 0; i < ws.Buf.Length; i++) { NativeMemory.Free(ws.Buf[i]); ws.Buf[i] = null; }
                    ws.Ctx = null; ws.Point = -1;
                }
            }
        }
    }

    /// <summary>Which buffer <paramref name="which"/> names: 0 the upscale, a map bit its 1..3; -1 for anything else.</summary>
    internal static int BufferOf(int which) => which switch { 0 => 0, (int)MapNormal => 1, (int)MapHeight => 2, (int)MapRough => 3, _ => -1 };

    /// <summary>Is <paramref name="w"/> x <paramref name="h"/> an upscale of a <paramref name="sw"/> x <paramref name="sh"/>
    /// source: the same whole scale on both sides, <see cref="MinScale"/>..<see cref="MaxScale"/>.</summary>
    internal static bool UpscaleFits(int sw, int sh, int w, int h)
        => sw > 0 && sh > 0 && w % sw == 0 && w / sw is >= MinScale and <= MaxScale && h == sh * (w / sw);

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    /// <summary><paramref name="s"/> as NUL-terminated UTF-8 in <paramref name="buf"/>, cut to fit.</summary>
    private static byte* Utf8(string s, Span<byte> buf)
    {
        int n = Encoding.UTF8.GetBytes(s.AsSpan(0, Math.Min(s.Length, buf.Length / 4 - 1)), buf);
        buf[n] = 0;
        return (byte*)Unsafe.AsPointer(ref buf[0]);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte* HOut(void* ctx, int which, int w, int h)
    {
        WorkState ws = _s.Work;
        int b = BufferOf(which);
        // only the rebuild running now, from its own point's callback, and only a result that point makes
        if (ctx == null || ctx != ws.Ctx || b < 0) return null;
        if (b == 0 ? ws.Point != _s.Upscale || !UpscaleFits(ws.W, ws.H, w, h)
                   : ws.Point != _s.Maps || (ws.Maps & (uint)which) == 0 || w is < 1 or > MaxMapSide || h is < 1 or > MaxMapSide)
            return null;
        NativeMemory.Free(ws.Buf[b]);
        ws.Buf[b] = (byte*)NativeMemory.AllocZeroed((nuint)((long)w * h * (b == 0 ? TexelBytes(ws.Kind) : 4)));
        ws.BufW[b] = w; ws.BufH[b] = h;
        return ws.Buf[b];
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HProvideMaps(int self, uint maps, ulong variant)
    {
        string id = NativeHost.InitializingId(self);
        if (id.Length == 0 || (maps & ~MapsAll) != 0) return -1;
        if (_s.MapsPlugin.Length > 0 && _s.MapsPlugin != id) return -4;   // one plugin's maps
        _s.MapsPlugin = id; _s.Provided = maps; _s.MapsVariant = variant;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HReload() => CX.Alloy.Db.TexRegistry.UpscaleChanged();

    /// <summary>For the self-check: forgets the provided maps.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Provided = 0; _s.MapsVariant = 0; _s.MapsPlugin = "";
    }
}
