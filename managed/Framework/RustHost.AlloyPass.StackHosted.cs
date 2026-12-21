using System.Numerics;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The engine's live world state every Alloy stage reads, as values, matching
/// <c>cx_alloy::stack::FeatTerms</c> (760 bytes): what <c>AlloyRenderer.FeatureTerms</c> fills, and what
/// <c>AlloyRenderer.UploadFeatureTerms</c> writes by name for a stage still drawn from C#. A term the shim could not
/// read this frame has its <see cref="Has"/> bit clear and is left unwritten.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyFeatTerms
{
    public Vector3 Pixel;
    /// <summary><c>uFogParams</c>, <c>uFogColor</c> (linear), <c>uEyePos</c>, <c>uFogOrigin</c> (w 1 for radial fog).</summary>
    public Vector4 Fog, FogColor;
    public Vector3 Eye;
    public Vector4 FogOrigin;
    /// <summary><c>uFogSky</c>, <c>uFogSkyColor</c>, <c>uFogSun</c>, <c>uFogSunColor</c>.</summary>
    public Vector3 FogSky, FogSkyColor;
    public Vector4 FogSun;
    public Vector3 FogSunColor;
    /// <summary><c>uVFog</c>; <c>uVFogVp</c> is written only while <c>VFog.X</c> is not 0.</summary>
    public Vector4 VFog;
    public Matrix4x4 VFogVp;
    /// <summary><c>uKeyholeDia</c>, under <see cref="RustHost.FeatHasKeyhole"/>.</summary>
    public Vector3 KeyholeDia;
    /// <summary><c>targetShapeSizeX</c>, <c>targetShapeSizeY</c>, <c>targetShapeSpellRange</c>, <c>targetShapeColour</c>,
    /// <c>targetWorldCoords</c>, under <see cref="RustHost.FeatHasTarget"/>.</summary>
    public Vector3 TargetSize;
    public Vector4 TargetColour;
    public Vector3 TargetWorld;
    /// <summary><c>uAreaWind</c>, <c>uCamPos</c>, <c>uCamFocus</c>, <c>uPlayerPos</c>, <c>uKeyholeCam</c>, under
    /// <see cref="RustHost.FeatHasRuntime"/>.</summary>
    public Vector3 Wind, Cam, CamFocus, Player;
    public Vector2 KeyholeCam;
    public float LodBias, Now;
    public int ShaderQuality, Time, Flags;
    /// <summary><c>targetShape</c> .. <c>targetObjectType</c>, the engine's order.</summary>
    public fixed int TargetInt[9];
    /// <summary><c>scriptableInt1..16</c>, <c>scriptableFloat1..16</c>, <c>scriptableVec1..16</c> (four floats each),
    /// under <see cref="RustHost.FeatHasScript"/>.</summary>
    public fixed int ScriptInt[16];
    public fixed float ScriptFloat[16];
    public fixed float ScriptVec[64];
    /// <summary>A <c>RustHost.FeatHas*</c> mask.</summary>
    public uint Has;
    private uint _pad;

    /// <summary><c>scriptableVec{i+1}</c>, the four lanes of <see cref="ScriptVec"/> it takes.</summary>
    public Vector4 ScriptVecAt(int i)
    {
        fixed (float* p = ScriptVec) return ((Vector4*)p)[i];
    }

    public void SetScriptVec(int i, Vector4 v)
    {
        fixed (float* p = ScriptVec) ((Vector4*)p)[i] = v;
    }
}

/// <summary>One hosted-chain (<c>fbpost</c>) draw's terms past the stage's own, matching
/// <c>cx_alloy::stack::HostTerms</c> (1112 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyHostTerms
{
    public RustAlloyFeatTerms Feat;
    /// <summary><c>m_view</c>, <c>m_view_inv</c>; the native stage's <c>cxInvVp</c>, <c>cxPrevVp</c>.</summary>
    public Matrix4x4 View, ViewInv, InvVp, PrevVp;
    /// <summary><c>pixelParams</c>, <c>clipParams</c>, <c>cxEye</c>, <c>uNdcToView</c>.</summary>
    public Vector3 PixelParams, Clip, FrameEye;
    public float NdcToView;
    /// <summary><c>cxFrame</c>, <c>cxMain</c>, <c>cxFresh</c>, <c>cxView</c>, <c>cxOverlay</c>.</summary>
    public int Frame, Main, Fresh, ViewW, ViewH, Overlay;
    /// <summary>1: the program was built from the chain's native stage and the <c>cx*</c> frame terms above are its.</summary>
    public uint Native;
    /// <summary>The frame's <c>CxImpulses</c> block; 0 for none.</summary>
    public uint Impulses;
    /// <summary>The engine block staged this frame; a null buffer for none.</summary>
    public BufferBinding Engine;
}

/// <summary>The hosted chain's export (<c>rust/cx_ffi/src/alloy/pass_stack.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::stack::has</c>: which of <see cref="RustAlloyFeatTerms"/>' terms the shim could read.</summary>
    internal const uint FeatHasRuntime = 1, FeatHasKeyhole = 2, FeatHasTarget = 4, FeatHasScript = 8;

    /// <summary>Records the hosted stage's draw: <paramref name="own"/> and <paramref name="storage"/> are the native
    /// stage's sampled and storage images by binding. Creates pipelines and logs, so no <c>SuppressGCTransition</c>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_record_hosted(nint dev, RustAlloyStageFrame* frame, RustAlloyHostTerms* host,
        ImageBinding* own, uint ownN, ImageBinding* storage, uint storageN, RustAlloyResolveOut* output);
    /// <summary>0: <c>FeatTerms</c>' size, 1: <c>HostTerms</c>'.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_stack_hosted_abi_size(byte which);
}
