using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for Rust <c>cx_host::services::nui_cx_windows</c> engine <c>nlohmann::json</c> and <c>std::string</c> readers.
/// </summary>
internal static unsafe partial class NuiJsonRead
{
    private static bool IsMsvc(StdAbi? abi) => (abi ?? StdAbi.Native).Name == "MSVC";

    internal static string? Dump(IntPtr json, StdAbi? abi = null)
        => RustHost.NuiJsonDump(json, IsMsvc(abi));

    internal static string? ReadString(byte* s, StdAbi? abi = null)
        => RustHost.NuiJsonReadString(s, IsMsvc(abi));

    internal static bool StringIs(byte* s, StdAbi abi, ReadOnlySpan<byte> utf8)
        => RustHost.NuiJsonStringIs((nint)s, IsMsvc(abi), utf8);

    internal static IntPtr FindBind(IntPtr json, string name, StdAbi? abi = null)
        => RustHost.NuiJsonFindBind(json, IsMsvc(abi), name);
}
