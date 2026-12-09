using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_pass.h <c>CxPassRec</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxPassRec
{
    public int Pass, Lit, Width, Height;
    public float NearZ, FarZ;
}

/// <summary>sdk/services/cx_pass.h <c>CxPassDesc</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxPassDesc
{
    public uint Size;
    public byte* Name, Point, Vs, Fs;
    public int Inputs;
    public byte* ImageSampler;
    public byte** Uniforms;
    public int UniformCount;
    public delegate* unmanaged[Cdecl]<void*, CxPassRec*, void> Record;
    public void* User;
}

/// <summary>sdk/services/cx_pass.h <c>CxPassService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxPassTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, CxPassDesc*, int> Declare;
    public delegate* unmanaged[Cdecl]<int, int, int, int, void*, long, void> Image;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, float, float, float, float, void> Set;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int> Draw;
    // version 2: the compute step
    public delegate* unmanaged[Cdecl]<int, CxComputeDesc*, int> Compute;
    public delegate* unmanaged[Cdecl]<int, int, void*, long, int> Upload;
    public delegate* unmanaged[Cdecl]<CxPassRec*, System.Numerics.Vector4*, int, int> SetArray;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int, int> Bind;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int, int, int> Dispatch;
    public delegate* unmanaged[Cdecl]<int, int, byte*, int> Publish;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int> Show;
}

/// <summary>The <c>cx.pass</c> service: a plugin's own Vulkan pass at a named point of the frame. This class keeps what
/// each plugin declared and what it staged; the renderer builds and records the passes
/// (<c>AlloyRenderer.VkPluginPasses</c>, <c>AlloyRenderer.VkPluginComputes</c>), calling each one's record callback at
/// its point. Version 2 appends the compute step (PassHost.Compute.cs).</summary>
internal sealed unsafe partial class PassHost : IPluginHostService
{
    public string Name => "cx.pass";
    public uint Version => 2;

    /// <summary>The insertion points, by index; <see cref="AfterDeferredLights"/> takes draw passes,
    /// <see cref="FrameCompute"/> compute steps.</summary>
    internal static readonly string[] Points = ["after.deferred_lights", "frame.compute"];
    internal const int AfterDeferredLights = 0, FrameCompute = 1;
    /// <summary>cx_pass.h: inputs, image formats, and the most uniforms and passes.</summary>
    internal const int InputLit = 0x1;  // not-an-offset: plugin ABI flag bits
    internal const int FormatR32F = 1, FormatRg32F = 2, FormatRgba32F = 3;
    internal const int MaxUniforms = 16, MaxPasses = 8, MaxStageChars = 256 * 1024, MaxImageSide = 4096;

    /// <summary>One declared pass: its program text and inputs, its callback, the uniforms it stages for the next draw,
    /// and its data image as last handed over.</summary>
    internal sealed class PassEntry
    {
        public string Plugin = "", Name = "", Vs = "", Fs = "";
        public string? ImageSampler;
        public int Point, Inputs;
        public string[] Uniforms = [];
        public byte[] Label = [];
        public delegate* unmanaged[Cdecl]<void*, CxPassRec*, void> Record;
        public void* User;
        public readonly Vector4[] Staged = new Vector4[MaxUniforms];
        public float[] Texels = [];
        public int ImageW, ImageH, ImageFormat;
        public long ImageGen = -1;
        /// <summary>A compute step's own state; null for a draw pass.</summary>
        public ComputeEntry? Compute;
    }

    private sealed class PassHostState
    {
        public readonly List<PassEntry> Passes = [];
        /// <summary>The pass whose record callback is running, or -1: set and draw answer only it.</summary>
        public int Recording = -1;
        public CxPassTable* Table;
        /// <summary>The one published image (v2): its pass, or -1, and the name its sampler is declared under.</summary>
        public int PublishedPass = -1;
        public string PublishedName = "", PublishedSampler = "";
    }

    private static readonly PassHostState _s = new();

    /// <summary>The declared passes, in declaration order; fixed once plugin init ends.</summary>
    internal static int Count => _s.Passes.Count;
    internal static PassEntry At(int i) => _s.Passes[i];

    /// <summary>Is any pass declared at <paramref name="point"/>: the seam does nothing more when none is.</summary>
    internal static bool Any(int point)
    {
        for (int i = 0; i < _s.Passes.Count; i++)
            if (_s.Passes[i].Point == point) return true;
        return false;
    }

    /// <summary>The pass whose callback runs now; the renderer brackets each callback with it.</summary>
    internal static int Recording { get => _s.Recording; set => _s.Recording = value; }

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxPassTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxPassTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxPassTable);
        t->Declare = &HDeclare;
        t->Image = &HImage;
        t->Set = &HSet;
        t->Draw = &AlloyRenderer.PluginPassDraw;
        FillCompute(t);
        _s.Table = t;
        return t;
    }

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    /// <summary>A GLSL identifier: a letter first, then letters, digits and underscores, up to 32.</summary>
    internal static bool Ident(string s)
    {
        if (s.Length is 0 or > 32 || !char.IsAsciiLetter(s[0])) return false;
        foreach (char c in s) if (!char.IsAsciiLetterOrDigit(c) && c != '_') return false;
        return true;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HDeclare(int self, CxPassDesc* d) => Declare(NativeHost.InitializingId(self), d);

    /// <summary>Takes <paramref name="d"/> for plugin <paramref name="id"/> (empty when not in its init); the pass id or
    /// a negative reason (cx_pass.h).</summary>
    internal static int Declare(string id, CxPassDesc* d)
    {
        if (id.Length == 0) return -5;
        if (d == null || d->Size < (uint)sizeof(CxPassDesc) || d->Record == null) return -1;
        string name = Str(d->Name), point = Str(d->Point), vs = Str(d->Vs), fs = Str(d->Fs), sampler = Str(d->ImageSampler);
        if (!PluginManifest.Word(name.Replace('_', 'a'), 1, 24, digits: true)) return -1;
        if (vs.Length is 0 or > MaxStageChars || fs.Length is 0 or > MaxStageChars) return -1;
        if (sampler.Length > 0 && !Ident(sampler)) return -1;
        if (d->UniformCount is < 0 or > MaxUniforms || (d->UniformCount > 0 && d->Uniforms == null)) return -1;
        var uniforms = new string[d->UniformCount];
        for (int i = 0; i < uniforms.Length; i++)
            if (!Ident(uniforms[i] = Str(d->Uniforms[i]))) return -1;
        int at = Array.IndexOf(Points, point);
        if (at is < 0 or FrameCompute) return -2;
        foreach (PassEntry p in _s.Passes)
            if (p.Plugin == id && p.Point == at) return -3;
        if (_s.Passes.Count == MaxPasses) return -3;
        _s.Passes.Add(new PassEntry
        {
            Plugin = id, Name = name, Vs = vs, Fs = fs, ImageSampler = sampler.Length > 0 ? sampler : null, Point = at,
            Inputs = d->Inputs, Uniforms = uniforms, Label = Encoding.UTF8.GetBytes($"plugin {id} {name}"),
            Record = d->Record, User = d->User,
        });
        return _s.Passes.Count - 1;
    }

    /// <summary>Floats a texel of <paramref name="format"/> holds, or 0 for an unknown format.</summary>
    internal static int Channels(int format) => format switch { FormatR32F => 1, FormatRg32F => 2, FormatRgba32F => 4, _ => 0 };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HImage(int pass, int w, int h, int format, void* texels, long gen) => Image(pass, w, h, format, texels, gen);

    /// <summary>Copies a new data image for <paramref name="pass"/>; nothing when <paramref name="gen"/> is the one held.
    /// Cold: only a new generation allocates or copies.</summary>
    internal static void Image(int pass, int w, int h, int format, void* texels, long gen)
    {
        if ((uint)pass >= (uint)_s.Passes.Count || texels == null) return;
        PassEntry e = _s.Passes[pass];
        int ch = Channels(format);
        if (gen == e.ImageGen && w == e.ImageW && h == e.ImageH && format == e.ImageFormat) return;
        if (ch == 0 || w is <= 0 or > MaxImageSide || h is <= 0 or > MaxImageSide) return;
        int n = w * h * ch;
        if (e.Texels.Length != n) e.Texels = new float[n];
        Marshal.Copy((IntPtr)texels, e.Texels, 0, n);
        e.ImageW = w; e.ImageH = h; e.ImageFormat = format; e.ImageGen = gen;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HSet(CxPassRec* rec, int uniform, float x, float y, float z, float w)
    {
        if (rec == null || rec->Pass != _s.Recording || (uint)rec->Pass >= (uint)_s.Passes.Count) return;
        PassEntry e = _s.Passes[rec->Pass];
        if ((uint)uniform < (uint)e.Uniforms.Length) e.Staged[uniform] = new Vector4(x, y, z, w);
    }

    /// <summary>For the self-check: drops the passes it declared.</summary>
    internal static void ForgetSelfCheck()
    {
        if ((uint)_s.PublishedPass < (uint)_s.Passes.Count && _s.Passes[_s.PublishedPass].Plugin == "selfcheck")
        {
            _s.PublishedPass = -1;
            _s.PublishedName = _s.PublishedSampler = "";
        }
        _s.Passes.RemoveAll(p => p.Plugin == "selfcheck");
        _s.Recording = -1;
    }
}
