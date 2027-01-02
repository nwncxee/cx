using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Framework;

/// <summary>What a shading dispatch reads, matching <c>cx_alloy::frame::dispatch::DispatchTerms</c> (312 bytes): each the
/// uniform of its name, read by the kinds noted there.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDispatchTerms
{
    public Matrix4x4 InvVp, Proj, View;
    /// <summary><see cref="LightVolMap"/> is the volume's own <c>uLvMap</c> too.</summary>
    public Vector4 Material, LightVolMap;
    public Int4 Rect;
    public Vector2 LightOcc;
    /// <summary><c>uLvRange</c>, <c>uShSize</c>.</summary>
    public Int2 Range, ShSize;
    public int Cubes, LmMovers, BinCap, LightVolLive, DisplayBlend, WalkCount, MoverOcc;
    public int ShRes, LightCount, Tiles;
    public float SunMedia;
    /// <summary>A <c>RustHost.Dispatch*</c>.</summary>
    public uint Kind;
}

/// <summary>What the froxel table's build reads, matching <c>cx_alloy::frame::dispatch::TableTerms</c> (156 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyTableTerms
{
    public Matrix4x4 View;
    public int GridX, GridY, GridZ, LightCount, BinCap, Tally;
    /// <summary>One more than the index of the first light <see cref="AlloyLights.Volume"/> holds, 0 with none baked: the
    /// build gathers those lights' entries where the blended walk steps over them whole.</summary>
    public int VolLive;
    public float ProjX, ProjY, Near, Far, Reach, Floor, Gain, LightFar;
    public float AttenX, AttenY, HotX, HotY, RelX, RelY, PadX, PadY;
}

/// <summary>What every dispatch of a frame may bind, matching <c>cx_alloy::deferred::plan::DispatchFrame</c> (1224
/// bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDispatchFrame
{
    public RustAlloyFrameBinds Binds;
    public BufferId Deferred, Stats;
    public ImageId G0, G1, G2;
    public SamplerId Raw, Linear;
    /// <summary>The G-buffer's last target, null on a frame whose surfaces all keep their draw's layers.</summary>
    public ImageId G3;
}

/// <summary>What one dispatch reads and writes of its own, matching <c>cx_alloy::deferred::plan::DispatchImages</c> (40
/// bytes); a null one is not there, and its sampler falls back.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDispatchImages
{
    /// <summary>The storage images.</summary>
    public ImageId First, Second;
    public ImageId Hist, Depth, ShadowVis, ShadowKey, MoverOcc, LightVol, FolAlbedo, FolNormal;
}

/// <summary>One dispatch, matching <c>cx_ffi::alloy::frame_dispatch::DispatchCall</c> (160 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyDispatchCall
{
    public RustAlloyDispatchTerms* Terms;
    public RustAlloyFeatTerms* Feat;
    public RustAlloyLitTerms* Lit;
    public RustAlloyTableTerms* Table;
    public RustAlloyFogTerms* Fog;
    public float* Slots;
    public int* Dark;
    public RustAlloyDispatchFrame* Frame;
    public ImageBinding* Named;
    /// <summary>The pass block to stage with the dispatch's own; null for none.</summary>
    public byte* Block;
    public nuint BlockLen;
    public long Stamp;
    public uint NSlots, NDark, NNamed;
    public float Mips;
    public int Since;
    public RustAlloyDispatchImages Images;
    private uint _pad;
}

/// <summary>One effect's dispatch, matching <c>cx_ffi::alloy::frame_dispatch::EffectDispatch</c> (120 bytes): its terms, the
/// frame's resources by kind (null leaves the set unresolved) and the caller's own by slot.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyEffectDispatch
{
    public RustAlloyEffectCall Effect;
    public RustAlloyFrameBinds* Binds;
    public ImageBinding* Sampled, Images;
    public BufferBinding* Storage, Uniforms;
    /// <summary>The pass block to stage beside the dispatch's own; null for none.</summary>
    public byte* Block;
    public nuint BlockLen;
    public long Stamp;
    public uint NSampled, NImages, NStorage, NUniforms;
    public float Mips;
    public int Since;
}

/// <summary>Where a dispatch's blocks were staged, matching <c>cx_alloy::frame::dispatch::Staged</c>; -1 for no pass
/// block.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyStaged
{
    public int Loose, Pass;
}

/// <summary>A dispatch stage as it is handed over, matching <c>cx_ffi::alloy::frame_dispatch::DispatchNew</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyDispatchNew
{
    public byte* Label, Names;
    public RustAlloyLooseField* Fields;
    public RustAlloyPlanEntry* Plan;
    /// <summary>A pair an entry: where its name starts in <see cref="Names"/>, and its bytes.</summary>
    public uint* EntryNames;
    public nuint LabelLen, NamesLen, NFields, NPlan, BlockLen;
}

/// <summary>The shading dispatches (<c>rust/cx_ffi/src/alloy/frame_dispatch.rs</c>). Game thread only; <c>dev</c> and
/// <c>key</c> are the device's handle, 0 for a check's.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::frame::dispatch::kind</c>.</summary>
    internal const uint DispatchShade = 0, DispatchRecord = 1, DispatchFoliage = 2, DispatchVolume = 3, DispatchTable = 4,
                        DispatchFogLight = 5, DispatchFogSum = 6;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_alloy_dispatch_add(nint dev, RustAlloyDispatchNew* stage);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dispatch_remove(nint key, ulong h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dispatch_stage(nint dev, ulong h, RustAlloyDispatchCall* call, RustAlloyFogBindSet* set,
                                                          RustAlloyStaged* staged);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dispatch_effect(nint key, ulong h, RustAlloyEffectDispatch* call, RustAlloyFogBindSet* set,
                                                           RustAlloyStaged* staged);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_dispatch_kinds(nint key, ulong h, byte* output, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_dispatch_abi_size(byte which);

    /// <summary>A dispatch stage's block layout and plan, for its fills and sets in Rust; 0 when refused. Cold: once per stage
    /// loaded.</summary>
    internal static ulong DispatchAdd(nint dev, string label, LooseMember[] members, int bytes, RustAlloyPlanEntry[] plan,
                                      VkOpaque[] declared)
    {
        var names = new List<byte>();
        RustAlloyLooseField[] fields = LooseFields(members, names);
        var entries = new uint[plan.Length * 2];
        for (int i = 0; i < plan.Length; i++)
        {
            entries[i * 2] = (uint)names.Count;
            names.AddRange(Encoding.UTF8.GetBytes(declared[plan[i].Decl].Name));
            entries[i * 2 + 1] = (uint)names.Count - entries[i * 2];
        }
        byte[] blob = names.ToArray(), said = Encoding.UTF8.GetBytes(label);
        fixed (byte* pn = blob, pl = said)
        fixed (RustAlloyLooseField* pf = fields)
        fixed (RustAlloyPlanEntry* pe = plan)
        fixed (uint* ps = entries)
        {
            var d = new RustAlloyDispatchNew
            {
                Label = pl, Names = pn, Fields = pf, Plan = pe, EntryNames = ps, LabelLen = (nuint)said.Length,
                NamesLen = (nuint)blob.Length, NFields = (nuint)fields.Length, NPlan = (nuint)plan.Length, BlockLen = (nuint)bytes,
            };
            return cxrs_alloy_dispatch_add(dev, &d);
        }
    }
}
