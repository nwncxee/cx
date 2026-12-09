using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_pass.h <c>CxPassImage</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxPassImage
{
    public int Width, Height, Format;
}

/// <summary>sdk/services/cx_pass.h <c>CxComputeDesc</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxComputeDesc
{
    public uint Size;
    public byte* Name, Point, Cs;
    public CxPassImage* Images;
    public int ImageCount;
    public byte** Uniforms;
    public int UniformCount;
    public byte* Array;
    public int ArrayLen;
    public delegate* unmanaged[Cdecl]<void*, CxPassRec*, void> Record;
    public void* User;
}

/// <summary>cx.pass version 2: a compute step of the plugin's own at <c>frame.compute</c>, over storage images it declared,
/// and one image a plugin may publish for CX's stages to sample (<c>cx_plug_images.glsl</c>).</summary>
internal sealed unsafe partial class PassHost
{
    /// <summary>cx_pass.h v2 limits: images per compute step, vec4s in its array uniform, an image's side, groups per axis.</summary>
    internal const int MaxComputeImages = 4, MaxArray = 64, MaxComputeSide = 2048, MaxGroups = 4096;
    /// <summary>The generated library declaring the published image's sampler.</summary>
    internal const string ImagesLibrary = "cx_plug_images.glsl";
    /// <summary>The prefix of a published image's sampler name in the stages.</summary>
    internal const string ImageSamplerPrefix = "uCxPlugImg_";

    /// <summary>A compute step's own state: its stage, its images, the array it stages, which image sits at each storage
    /// slot, the image its published name reads, and each image's last upload.</summary>
    internal sealed class ComputeEntry
    {
        public string Cs = "";
        public CxPassImage[] Images = [];
        public string? Array;
        public int ArrayLen, ArrayCount, Shown;
        public readonly Vector4[] StagedArray = new Vector4[MaxArray];
        public readonly int[] Bind = new int[MaxComputeImages];
        public float[]?[] Seeds = [];
        public long[] SeedGen = [];
    }

    /// <summary>The published image's pass, or -1.</summary>
    internal static int PublishedPass => _s.PublishedPass;
    /// <summary>The published image's sampler name in the stages, or empty.</summary>
    internal static string PublishedSampler => _s.PublishedSampler;

    private static void FillCompute(CxPassTable* t)
    {
        t->Compute = &HCompute;
        t->Upload = &HUpload;
        t->SetArray = &HSetArray;
        t->Bind = &HBind;
        t->Dispatch = &AlloyRenderer.PluginComputeDispatch;
        t->Publish = &HPublish;
        t->Show = &HShow;
    }

    /// <summary><c>cx_plug_images.glsl</c>: the published image's sampler on <see cref="VkPrograms.PluginPassUnit"/> and
    /// <c>CX_PLUG_IMAGE_&lt;NAME&gt;</c> for it, behind a guard so two slots may both include it.</summary>
    internal static string ImagesText()
    {
        var sb = new StringBuilder("#ifndef CX_PLUG_IMAGES\n#define CX_PLUG_IMAGES 1\n");
        if (_s.PublishedName.Length > 0)
            sb.Append("layout(binding = ").Append(VkPrograms.PluginPassUnit).Append(") uniform sampler2D ").Append(PublishedSampler).Append(";\n")
              .Append("#define CX_PLUG_IMAGE_").Append(_s.PublishedName.ToUpperInvariant()).Append(' ').Append(PublishedSampler).Append('\n');
        return sb.Append("#endif\n").ToString();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HCompute(int self, CxComputeDesc* d) => DeclareCompute(NativeHost.InitializingId(self), d);

    /// <summary>Takes compute step <paramref name="d"/> for plugin <paramref name="id"/> (empty when not in its init); the
    /// pass id or a negative reason (cx_pass.h).</summary>
    internal static int DeclareCompute(string id, CxComputeDesc* d)
    {
        if (id.Length == 0) return -5;
        if (d == null || d->Size < (uint)sizeof(CxComputeDesc) || d->Record == null) return -1;
        string name = Str(d->Name), point = Str(d->Point), cs = Str(d->Cs), array = Str(d->Array);
        if (!PluginManifest.Word(name.Replace('_', 'a'), 1, 24, digits: true) || cs.Length is 0 or > MaxStageChars) return -1;
        if (d->ImageCount is < 1 or > MaxComputeImages || d->Images == null) return -1;
        var images = new CxPassImage[d->ImageCount];
        for (int i = 0; i < images.Length; i++)
        {
            images[i] = d->Images[i];
            if (Channels(images[i].Format) == 0 || images[i].Width is < 1 or > MaxComputeSide || images[i].Height is < 1 or > MaxComputeSide) return -1;
        }
        if (d->UniformCount is < 0 or > MaxUniforms || (d->UniformCount > 0 && d->Uniforms == null)) return -1;
        var uniforms = new string[d->UniformCount];
        for (int i = 0; i < uniforms.Length; i++)
            if (!Ident(uniforms[i] = Str(d->Uniforms[i]))) return -1;
        if (array.Length > 0 && (!Ident(array) || d->ArrayLen is < 1 or > MaxArray)) return -1;
        int at = Array.IndexOf(Points, point);
        if (at < 0) return -2;
        if (at != FrameCompute) return -2;
        foreach (PassEntry p in _s.Passes)
            if (p.Plugin == id && p.Point == at) return -3;
        if (_s.Passes.Count == MaxPasses) return -3;
        var c = new ComputeEntry
        {
            Cs = cs, Images = images, Array = array.Length > 0 ? array : null, ArrayLen = array.Length > 0 ? d->ArrayLen : 0,
            Seeds = new float[]?[images.Length], SeedGen = new long[images.Length],
        };
        System.Array.Fill(c.SeedGen, -1L);
        for (int i = 0; i < MaxComputeImages; i++) c.Bind[i] = i < images.Length ? i : 0;
        _s.Passes.Add(new PassEntry
        {
            Plugin = id, Name = name, Point = at, Uniforms = uniforms, Label = Encoding.UTF8.GetBytes($"plugin {id} {name}"),
            Record = d->Record, User = d->User, Compute = c,
        });
        return _s.Passes.Count - 1;
    }

    /// <summary>The compute step whose record callback is running, for <paramref name="rec"/>; null outside one.</summary>
    internal static ComputeEntry? Recorded(CxPassRec* rec)
        => rec != null && rec->Pass == _s.Recording && (uint)rec->Pass < (uint)_s.Passes.Count ? _s.Passes[rec->Pass].Compute : null;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HUpload(int pass, int image, void* texels, long gen) => Upload(pass, image, texels, gen);

    /// <summary>Copies a compute image's texels for the device; nothing when <paramref name="gen"/> is the one held. Cold:
    /// only a new generation allocates or copies. 0, or -1 for a pass, image or pointer that is not one.</summary>
    internal static int Upload(int pass, int image, void* texels, long gen)
    {
        if ((uint)pass >= (uint)_s.Passes.Count || _s.Passes[pass].Compute is not { } c || (uint)image >= (uint)c.Images.Length
            || texels == null) return -1;
        if (c.SeedGen[image] == gen) return 0;
        CxPassImage d = c.Images[image];
        int n = d.Width * d.Height * Channels(d.Format);
        float[] seed = c.Seeds[image] is { } had && had.Length == n ? had : new float[n];
        Marshal.Copy((IntPtr)texels, seed, 0, n);
        c.Seeds[image] = seed;
        c.SeedGen[image] = gen;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSetArray(CxPassRec* rec, Vector4* v, int count)
    {
        if (Recorded(rec) is not { Array: not null } c || v == null || count < 0) return -1;
        int n = Math.Min(count, c.ArrayLen);
        for (int i = 0; i < n; i++) c.StagedArray[i] = v[i];
        for (int i = n; i < c.ArrayCount; i++) c.StagedArray[i] = default;
        c.ArrayCount = n;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HBind(CxPassRec* rec, int slot, int image)
    {
        if (Recorded(rec) is not { } c || (uint)slot >= (uint)c.Images.Length || (uint)image >= (uint)c.Images.Length) return -1;
        c.Bind[slot] = image;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HShow(CxPassRec* rec, int image)
    {
        if (Recorded(rec) is not { } c || (uint)image >= (uint)c.Images.Length) return -1;
        c.Shown = image;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HPublish(int self, int pass, byte* name) => Publish(NativeHost.InitializingId(self), pass, Str(name));

    /// <summary>Publishes compute step <paramref name="pass"/>'s shown image under <paramref name="name"/>: 0, -1 for a bad
    /// name or a pass that is not the plugin's compute step, -3 when another name holds the one place, -5 after init.</summary>
    internal static int Publish(string id, int pass, string name)
    {
        if (id.Length == 0) return -5;
        if (!PluginManifest.Word(name, 1, 16, digits: true) || (uint)pass >= (uint)_s.Passes.Count
            || _s.Passes[pass].Plugin != id || _s.Passes[pass].Compute == null) return -1;
        if (_s.PublishedPass >= 0 && (_s.PublishedPass != pass || _s.PublishedName != name)) return -3;
        _s.PublishedPass = pass;
        _s.PublishedName = name;
        _s.PublishedSampler = ImageSamplerPrefix + name;
        return 0;
    }
}
