namespace CX.Framework;

/// <summary>What the parser's bridge files need of the client's framework, which this tool does not compile.</summary>
public static unsafe partial class RustHost { private const string Lib = "cxrs"; }

/// <summary>Named by the bridges, never made.</summary>
public sealed class HookService { internal nint RustHandle => 0; }

/// <summary>Named by the bridges, never made.</summary>
public sealed class FrameRegistry { internal static readonly FrameRegistry Global = new(); internal nint RustHandle => 0; }
