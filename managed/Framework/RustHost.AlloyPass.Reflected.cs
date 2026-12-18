using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>A byte range of &lt;see cref="RustAlloyReflected.Names"/&gt;, matching &lt;c&gt;cx_alloy::reflect::Span&lt;/c&gt;.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySpan
{
    public uint At, Len;
}

/// <summary>One loose uniform the translator gathered, matching &lt;c&gt;cx_alloy::reflect::LooseFfi&lt;/c&gt; (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLoose
{
    public RustAlloySpan Name, Type;
    public int Count;
}

/// <summary>One sampler, image or block a program declares, matching &lt;c&gt;cx_alloy::reflect::OpaqueFfi&lt;/c&gt;
/// (28 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyOpaque
{
    public RustAlloySpan Name, Type;
    public uint Set, Binding;
    public byte Kind;
    private byte _p0, _p1, _p2;
}

/// <summary>One program handed to a pass, matching &lt;c&gt;cx_ffi::alloy::reflected::ReflectedFfi&lt;/c&gt; (96 bytes;
/// checked against &lt;c&gt;cxrs_alloy_reflected_abi_size&lt;/c&gt; by &lt;c&gt;ReflectedProgram.SelfCheck&lt;/c&gt;).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyReflected
{
    public byte* Vs;
    public nuint VsLen;
    public byte* Fs;
    public nuint FsLen;
    public RustAlloyLoose* Loose;
    public nuint LooseN;
    public RustAlloyOpaque* Opaques;
    public nuint OpaqueN;
    public byte* Names;
    public nuint NamesLen;
    public byte* Label;
    public nuint LabelLen;
}

/// <summary>The reflected-program exports (&lt;c&gt;rust/cx_ffi/src/alloy/reflected.rs&lt;/c&gt;).</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_program_load_reflected(nint dev, byte pass, byte slot, RustAlloyReflected* src, byte last);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_reflected_abi_size(byte which);
}
