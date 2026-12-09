using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_grade.h <c>CxGradeService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxGradeTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<float, float, float, float, void> Set;
}

/// <summary>The <c>cx.grade</c> service: the one vec4 the post chain's resolve hands its grade slot
/// (<c>cx_plug_grade.glsl</c>) as <c>uCxGrade</c>. The post chain binds no pass block, so cx.shader's parameters do not
/// reach it; this rides the resolve's own push constants instead. Zero until a plugin sets it.</summary>
internal sealed unsafe class GradeHost : IPluginHostService
{
    public string Name => "cx.grade";
    public uint Version => 1;

    private sealed class GradeHostState
    {
        public Vector4 Value;
        public CxGradeTable* Table;
    }

    private static readonly GradeHostState _s = new();

    /// <summary>What the resolve uploads as <c>uCxGrade</c>.</summary>
    internal static Vector4 Value => _s.Value;

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxGradeTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxGradeTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxGradeTable);
        t->Set = &HSet;
        _s.Table = t;
        return t;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HSet(float x, float y, float z, float w)
    {
        Vector4 v = new(x, y, z, w);
        // a NaN would poison every pixel of the frame
        _s.Value = float.IsFinite(x) && float.IsFinite(y) && float.IsFinite(z) && float.IsFinite(w) ? v : Vector4.Zero;
    }

    /// <summary>The table driven through its own function pointers. Oracle: sdk/services/cx_grade.h.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GradeHost.SelfCheck");
        Vector4 was = _s.Value;
        try
        {
            var t = (CxGradeTable*)new GradeHost().Table("selfcheck");
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxGradeTable), "cx.grade says its version and size");
            t->Set(0.5f, -1f, 0f, 2f);
            check.Expect(Value == new Vector4(0.5f, -1f, 0f, 2f), "a set grade is what the resolve uploads");
            t->Set(float.NaN, 0f, 0f, 0f);
            check.Expect(Value == Vector4.Zero, "a non-finite grade falls back to zero, the neutral grade");
        }
        finally { _s.Value = was; }
        log.Info(check.Ok ? "GradeHost.SelfCheck: passed" : "GradeHost.SelfCheck: FAILED");
        return check.Ok;
    }
}
