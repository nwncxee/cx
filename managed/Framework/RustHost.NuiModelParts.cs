using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A model view's body overrides: bridge to <c>cx_ffi::nui::model_parts</c>.</summary>
public static unsafe partial class RustHost
{
    /// <summary>Room for a refusal's reason, more than <c>/policy</c> keeps of one.</summary>
    private const int ModelPartsReason = 256;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_model_parts(byte* val, nuint valLen, int wingRows, int tailRows, int phenotypeRows, int* dst, nuint dstLen, byte* reason, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_model_colors(byte* val, nuint valLen, int* dst, nuint dstLen, byte* reason, nuint cap);

    /// <summary>Reads a <c>parts</c> value into <paramref name="into"/> (-1 = not named); the first entry that cannot be used and why, or an
    /// empty text. The row counts are the client's tables', below zero for one it cannot read.</summary>
    internal static string NuiModelParts(string value, int wingRows, int tailRows, int phenotypeRows, Span<int> into)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(value);
        Span<byte> why = stackalloc byte[ModelPartsReason];
        fixed (byte* v = utf8)
        fixed (int* d = into)
        fixed (byte* w = why)
        {
            int n = cxrs_nui_model_parts(v, (nuint)utf8.Length, wingRows, tailRows, phenotypeRows, d, (nuint)into.Length, w, (nuint)why.Length);
            return n <= 0 ? "" : Encoding.UTF8.GetString(why[..n]);
        }
    }

    /// <summary>The same for a <c>colors</c> value.</summary>
    internal static string NuiModelColors(string value, Span<int> into)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(value);
        Span<byte> why = stackalloc byte[ModelPartsReason];
        fixed (byte* v = utf8)
        fixed (int* d = into)
        fixed (byte* w = why)
        {
            int n = cxrs_nui_model_colors(v, (nuint)utf8.Length, d, (nuint)into.Length, w, (nuint)why.Length);
            return n <= 0 ? "" : Encoding.UTF8.GetString(why[..n]);
        }
    }
}
