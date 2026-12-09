using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_shader.h <c>CxShaderService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxShaderTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int> Splice;
    public delegate* unmanaged[Cdecl]<int, byte*, int> Param;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, void> SetParam;
}

/// <summary>The <c>cx.shader</c> service: splice slots and plugin parameters. A slot is an embedded library named
/// <c>cx_plug_&lt;slot&gt;.glsl</c> that a CX shader includes where a plugin may add code; it ships a default that does
/// nothing, and a plugin's text replaces it. Parameters are <see cref="MaxParams"/> vec4s a plugin sets each frame and
/// its GLSL reads as <c>CX_PLUG_&lt;NAME&gt;</c> (from <c>cx_plug_params.glsl</c>). The values ride the <c>CxPass</c> block's
/// <c>uCxPlug</c> member (cx_pass.glsl), staged with it each pass, so every program that binds the pass block reads them:
/// the lit, water, grass, particle, weather, sky, fog, deferred and lightmap-bake stages. A pass that binds no pass block
/// (the post chain, the reflection history) reads them only where its stage defines <c>CX_PLUG_LOOSE</c> and its host
/// uploads the loose array; today that is the reflection history alone (cx_ssrhist_f).</summary>
internal sealed unsafe class ShaderHost : IPluginHostService
{
    public string Name => "cx.shader";
    public uint Version => 1;
    /// <summary>The prefix and suffix of a slot library's resource name.</summary>
    internal const string SlotPrefix = "cx_plug_", SlotSuffix = ".glsl";
    /// <summary>The generated library naming the parameters.</summary>
    internal const string ParamsLibrary = "cx_plug_params.glsl";
    internal const int MaxParams = 16, MaxSliceChars = 64 * 1024;

    private sealed class ShaderHostState
    {
        public readonly Dictionary<string, (string Plugin, string Text)> Slots = new(StringComparer.Ordinal);
        public readonly List<(string Plugin, string Name)> Params = [];
        public readonly System.Numerics.Vector4[] Values = new System.Numerics.Vector4[MaxParams];
        public CxShaderTable* Table;
        /// <summary>Bumped by every set_param, so the renderer's pass block rebuilds on a change inside a frame.</summary>
        public int Stamp;
    }

    private static readonly ShaderHostState _s = new();

    /// <summary>The parameter values, index-aligned with <c>CX_PLUG_*</c>; all zero until a plugin sets one.</summary>
    internal static System.Numerics.Vector4[] Values => _s.Values;
    /// <summary>Changes whenever a parameter is set; part of the pass block's reuse key.</summary>
    internal static int Stamp => _s.Stamp;
    /// <summary>How many parameters plugins declared.</summary>
    internal static int ParamCount => _s.Params.Count;

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxShaderTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxShaderTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxShaderTable);
        t->Splice = &HSplice;
        t->Param = &HParam;
        t->SetParam = &HSetParam;
        _s.Table = t;
        return t;
    }

    /// <summary>ShaderSource's seam: a plugin's text for a slot library, or the generated parameter or image library.</summary>
    internal static bool TryRead(string name, out string text)
    {
        if (name == ParamsLibrary) { text = ParamsText(); return true; }
        if (name == PassHost.ImagesLibrary) { text = PassHost.ImagesText(); return true; }   // cx.pass v2's published image
        if (_s.Slots.TryGetValue(name, out var slot)) { text = slot.Text; return true; }
        text = "";
        return false;
    }

    /// <summary><c>#define CX_PLUG_&lt;NAME&gt; uCxPlug[i]</c> per parameter, after the array's declaration: the <c>CxPass</c>
    /// block's member, or a loose array where the including stage defines <c>CX_PLUG_LOOSE</c> (a pass that binds no pass
    /// block, whose host uploads it through <c>AlloyRenderer.UploadPlugLoose</c>). A loose stage declares the array itself:
    /// the Vulkan translator gathers loose uniforms without the preprocessor, so one written here would clash with the
    /// block's member in every block stage.</summary>
    private static string ParamsText()
    {
        var sb = new StringBuilder("#ifndef CX_PLUG_LOOSE\n#include \"cx_pass.glsl\"\n#endif\n");
        for (int i = 0; i < _s.Params.Count; i++)
            sb.Append("#define CX_PLUG_").Append(_s.Params[i].Name.ToUpperInvariant()).Append(" uCxPlug[").Append(i).Append("]\n");
        return sb.ToString();
    }

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    /// <summary>Slot names a plugin may fill: lowercase words and underscores, and an embedded default exists.</summary>
    private static bool SlotExists(string slot)
        => PluginManifest.Word(slot.Replace('_', 'a'), 1, 40, digits: true)
           && typeof(ShaderHost).Assembly.GetManifestResourceInfo(SlotPrefix + slot + SlotSuffix) != null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSplice(int self, byte* slot, byte* glsl)
    {
        string id = NativeHost.InitializingId(self);
        string s = Str(slot), text = Str(glsl);
        if (id.Length == 0 || !SlotExists(s) || text.Length > MaxSliceChars) return -1;
        string key = SlotPrefix + s + SlotSuffix;
        if (_s.Slots.TryGetValue(key, out var had) && had.Plugin != id) return -4;   // one plugin per slot
        _s.Slots[key] = (id, text);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HParam(int self, byte* name)
    {
        string id = NativeHost.InitializingId(self);
        string n = Str(name);
        if (id.Length == 0 || !PluginManifest.Word(n.Replace('_', 'a'), 1, 24, digits: true)) return -1;
        for (int i = 0; i < _s.Params.Count; i++)
            if (_s.Params[i].Name == n) return _s.Params[i].Plugin == id ? i : -4;
        if (_s.Params.Count == MaxParams) return -3;
        _s.Params.Add((id, n));
        return _s.Params.Count - 1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HSetParam(int index, float x, float y, float z, float w)
    {
        if ((uint)index >= (uint)MaxParams) return;
        _s.Values[index] = new System.Numerics.Vector4(x, y, z, w);
        _s.Stamp++;
    }

    /// <summary>For the self-check: drops every slot and parameter.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Slots.Clear();
        _s.Params.Clear();
        Array.Clear(_s.Values);
    }
}
