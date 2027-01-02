using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary>How the particles of an emitter look that draws with a material which asks for it (<c>CxEffect</c>), matching
/// <c>cx_core::formats::mtr::effect::Look</c>, whose docs say what each lane holds.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct EffectLook
{
    /// <summary>The words of the six lanes, which the program takes as they lie here.</summary>
    internal const int Words = 24;
    public System.Numerics.Vector4 Body, Heat, Erode, Soot, Churn, Volume;
    public uint Frames;
    public System.Numerics.Vector2 Size;
    /// <summary>The metres it fades over into what it stands in; 0 for the emitter's.</summary>
    public float Soft;

    /// <summary>Its texture is one of light: brightness is density there.</summary>
    internal readonly bool Adds => Body.Z == 1f;
    internal readonly bool Hazes => Body.W > 0f;

    internal static bool Same(in EffectLook a, in EffectLook b)
        => MemoryMarshal.AsBytes(MemoryMarshal.CreateReadOnlySpan(in a, 1)).SequenceEqual(MemoryMarshal.AsBytes(MemoryMarshal.CreateReadOnlySpan(in b, 1)));

    [System.Diagnostics.CodeAnalysis.UnscopedRef]
    internal readonly ReadOnlySpan<float> Lanes => MemoryMarshal.Cast<System.Numerics.Vector4, float>(MemoryMarshal.CreateReadOnlySpan(in Body, Words / 4));
}

/// <summary>
/// One parsed <c>.mtr</c>, the material file a mesh's <c>materialname</c> names, transcribed from
/// <c>SharedMaterial::ParseField</c> @0x5c6760 and <c>SharedMaterial::ExtractRenderHint</c> @0x5c5410. Immutable
/// after the parse and shared by every part whose mesh names it, so the part column holds a reference, not a copy.
/// Engine-free: the bytes come from a provider the resource layer sets (<see cref="Bytes"/>).
/// </summary>
public sealed class MtrDef
{
    /// <summary><c>texture0</c>..<c>texture15</c>: the engine's eleven plus the extender-owned ones past its
    /// ceiling (<c>texture11</c> is the AO/ORM map, <see cref="AlloyRenderer.AoTexture"/>).</summary>
    public const int MaxTextures = 16;

    public string Name = "";
    /// <summary><c>bitmap</c>/<c>texture0</c>..<c>texture15</c>; empty for a slot the file does not state.</summary>
    public readonly string[] Textures = new string[MaxTextures];
    /// <summary><c>ExtractRenderHint</c>: 0 absent/unknown, 1 <c>none</c>, 2 <c>normalandspecmapped</c>,
    /// 3 <c>normaltangents</c>.</summary>
    public int RenderHint;
    public string ShaderVs = "", ShaderFs = "", ShaderGs = "";
    /// <summary>The last <c>parameter float fEmissive</c>, 1 without one.</summary>
    public float Emissive = 1f;
    /// <summary><c>parameter int NWN_ALPHA_MODE n</c>, 0 when absent. 2 asks for alpha-to-coverage.</summary>
    public int AlphaMode;
    public bool Transparency, TwoSided, Volumetric;
    /// <summary>The file has more <c>parameter</c> lines than are kept, which no honest one comes near.</summary>
    public bool CutShort;
    /// <summary>It states words of more than one of a sheen, skin and strands of hair, and a surface is one kind.</summary>
    public bool TwoKinds;
    /// <summary><c>sample_framebuffer</c>: the engine parses it as an INT, not a flag.</summary>
    public int SampleFramebuffer;
    /// <summary>Opt-in Alloy river/fluid flow parameters (<c>cx_fluid_*</c> and optional <c>texture12</c> flowmap),
    /// ignored cleanly by vanilla NWN:EE when CX is absent.</summary>
    public bool HasFluidParams;
    public bool HasFluidFlow, HasFluidFlowSpeed, HasFluidTurbulence, HasFluidFoam;
    public float FluidFlowX, FluidFlowY, FluidFlowSpeed;
    /// <summary><c>cx_fluid_flow_space</c>: 0 = UV (default), 1 = mesh-local XY, 2 = world XY.</summary>
    public int FluidFlowSpace;
    /// <summary><c>cx_fluid_mode</c>: 0 = auto, 1 = calm, 2 = river, 3 = ocean, 4 = waterfall, -1 = opt-out.</summary>
    public int FluidMode;
    public float FluidTurbulence = 1f, FluidFoam = 1f;
    /// <summary><c>cx_fluid_viscosity</c> (0 = water .. 1 = syrup), <c>cx_fluid_thickness</c> (0 = see-through ..
    /// 1 = opaque body), <c>cx_fluid_clarity</c> (a multiplier on <c>water.clarity</c>) and <c>cx_fluid_texture</c>
    /// (0 = the liquid takes only the diffuse texture's average hue .. 1 = its body is that texture; unauthored, it
    /// follows the thickness) of this one material.</summary>
    public bool HasFluidViscosity, HasFluidThickness, HasFluidClarity, HasFluidTexture;
    /// <summary><c>cx_fluid_surface 1</c>: CX draws this material as a fluid surface whatever it is in vanilla --
    /// a plain or custom-shader material that is not water there (see <c>DrawRecipe.DeclaredWater</c>).</summary>
    public bool FluidSurface;
    /// <summary><c>cx_fluid_enable 1</c>: this material is simulated even while the player's <c>water.fluid</c> is off
    /// (<see cref="FluidWater.Simulates"/>). Every other <c>cx_fluid_*</c> line only says how, never whether.</summary>
    public bool FluidEnable;
    public float FluidViscosity, FluidThickness, FluidClarity = 1f, FluidTexture;
    /// <summary>Optional <c>texture12</c> RG flowmap (<c>RG</c>=dir, <c>B</c>=speed, <c>A</c>=foam mask).</summary>
    public string FluidFlowMap => Textures[12].Equals("null", StringComparison.OrdinalIgnoreCase) ? "" : Textures[12];

    /// <summary>The material in Rust, which keeps its <c>parameter</c> lines, and where its parts lie there. It goes when the
    /// collector finds nobody holds this one: a call that hands it over says <see cref="GC.KeepAlive"/> behind it.</summary>
    private IntPtr _rust;
    internal IntPtr Rust => _rust;
    private View _view;

    private MtrDef() { for (int i = 0; i < MaxTextures; i++) Textures[i] = ""; }

    ~MtrDef() => cxrs_mtr_free(_rust);

    /// <summary>What the resource layer answers about a material: its bytes, and whether it has been asked
    /// for at all yet. One owner for the pair, because a null from the first means two different things and
    /// only the second can tell them apart.</summary>
    private sealed class ProviderState
    {
        public Func<string, byte[]?>? Bytes;
        public Func<string, bool>? Answered;
        public Func<string, bool>? Reread;
        public Action<string>? Warm;
    }

    private static ProviderState _provider = new();

    /// <summary>Where a <c>.mtr</c>'s bytes come from. Null (the default) means none can be read, and then a
    /// mesh's own texture names stand -- which is vanilla for a model with no <c>.mtr</c>. The resource layer
    /// sets this; nothing under <c>Alloy/Db/</c> reaches a resource manager itself.</summary>
    public static Func<string, byte[]?>? Bytes
    {
        get => _provider.Bytes;
        set => _provider.Bytes = value;
    }

    /// <summary>Has the layer ANSWERED for this material -- read it, or established that there is no such
    /// file? Set beside <see cref="Bytes"/> by the same layer; null means it cannot say, and then nothing is
    /// treated as pending.</summary>
    public static Func<string, bool>? Answered
    {
        get => _provider.Answered;
        set => _provider.Answered = value;
    }

    /// <summary>Make the layer read a material again, now, over what it answered before: a server's override changed
    /// which file the name resolves to. False when the file exists and could not be read, and the old answer stands.
    /// Set beside <see cref="Bytes"/>; null means there is nothing to read again.</summary>
    public static Func<string, bool>? Reread
    {
        get => _provider.Reread;
        set => _provider.Reread = value;
    }

    /// <summary>Game thread: synchronously warm a single material into the cache if absent, so runtime
    /// <c>Gob::ReplaceTexture</c> / <c>RestoreTexture</c> can resolve <c>.mtr</c> files no loaded model named.</summary>
    public static Action<string>? Warm
    {
        get => _provider.Warm;
        set => _provider.Warm = value;
    }

    private static readonly Dictionary<string, MtrDef?> _cache = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>What <see cref="Laid"/> made, by the two names. Under <see cref="_cache"/>'s lock, and forgotten with it.</summary>
    private static readonly Dictionary<(string Name, string Over), MtrDef> _laid = new();

    /// <summary>The material <paramref name="name"/>, parsed once and shared; null when there is no such file
    /// or no provider. A miss is not remembered: the provider may only not have read it YET.</summary>
    public static MtrDef? Resolve(string name)
    {
        if (name.Length == 0) return null;
        lock (_cache)
        {
            if (_cache.TryGetValue(name, out MtrDef? have)) return have;
            byte[]? data = Bytes?.Invoke(name);
            if (data == null) return null;
            MtrDef m = Parse(data, name);
            _cache[name] = m;
            return m;
        }
    }

    /// <summary>Game thread: synchronously warm and resolve <paramref name="name"/>, rejecting empty names and
    /// <c>"null"</c> as <c>SharedMaterial::GetSharedMaterial</c> (@0x4c71d0) does.</summary>
    public static MtrDef? ResolveImmediate(string? name)
    {
        if (string.IsNullOrEmpty(name) || name.Equals("null", StringComparison.OrdinalIgnoreCase)) return null;
        _provider.Warm?.Invoke(name);
        return Resolve(name);
    }

    /// <summary><paramref name="own"/>, the material <paramref name="name"/> resolves to if any, with material
    /// <paramref name="over"/> laid over it: what that file states replaces what is said here, and the rest stays, the shader pair
    /// always. An empty <paramref name="over"/> takes the words of glass out instead. It keeps the name
    /// <paramref name="name"/>. While there is no file <paramref name="over"/>, or none yet, <paramref name="own"/> stands. Any thread.</summary>
    internal static MtrDef? Laid(string name, MtrDef? own, string over)
    {
        if (over.Length == 0 && own == null) return null;
        lock (_cache)
        {
            if (_laid.TryGetValue((name, over), out MtrDef? have)) return have;
            byte[]? mine = Bytes?.Invoke(name), its = over.Length == 0 ? null : Bytes?.Invoke(over);
            if (over.Length != 0 && its is not { Length: > 0 }) return own;
            MtrDef? m = ParseLaid(mine ?? [], its, name);
            if (m == null) return own;
            // without its own file yet it is laid again when that lands
            if (mine != null || !Pending(name)) _laid[(name, over)] = m;
            return m;
        }
    }

    /// <summary>The material a mesh draws with in vanilla: <c>MdlNodeTriMesh::GetMaterialName</c> @0x53c4a0 answers
    /// <c>materialname</c>, or the <c>bitmap</c> when that is empty -- so a bitmap naming a <c>.mtr</c>
    /// (a content dynamic sky) IS that material. What CX draws it with is <see cref="MaterialRows.Drawn"/>'s.</summary>
    public static MtrDef? Of(MeshDef mesh) => Resolve(NameOf(mesh));

    /// <summary>The material name <paramref name="mesh"/> draws with (<see cref="Of"/>).</summary>
    internal static string NameOf(MeshDef mesh) => mesh.MaterialName.Length > 0 ? mesh.MaterialName : mesh.Textures[0];

    /// <summary>Could <paramref name="mesh"/> still gain a material a resolve has not seen? True only while
    /// the layer has not answered for its name -- an answered "no such file" is final, so a part built against
    /// one has nothing to wait for.</summary>
    public static bool Pending(MeshDef mesh) => Pending(NameOf(mesh));

    /// <summary>Could material <paramref name="name"/> still arrive? True only while the layer has not answered for it.</summary>
    public static bool Pending(string name) => name.Length > 0 && _provider.Answered is { } ask && !ask(name);

    /// <summary>A server's override changed which <c>.mtr</c> <paramref name="name"/> resolves to: the layer reads it
    /// again and the parse is dropped. Answers whether there was a material before or is one now -- false means
    /// nothing built from the name can have changed. <paramref name="pending"/>: the file could not be read, so the
    /// old material stands and nothing changed yet. Game thread.</summary>
    public static bool Reset(string name, out bool pending)
    {
        pending = false;
        if (name.Length == 0) return false;
        if (_provider.Reread is { } reread && !reread(name)) { pending = true; return false; }
        MtrDef? was;
        lock (_cache) { _cache.TryGetValue(name, out was); _cache.Remove(name); _laid.Clear(); }
        return was != null || Resolve(name) != null;
    }

    /// <summary>Forget every parsed material (the self-check, and a content reload).</summary>
    public static void Forget() { lock (_cache) { _cache.Clear(); _laid.Clear(); } }

    /// <summary>A word of the file in Rust's text, <see cref="View"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Word { public uint At, Len; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ParamIn { public Word Name; public uint First, Count, Int; }

    [System.Runtime.CompilerServices.InlineArray(MaxTextures)]
    private struct Words { private Word _0; }

    /// <summary><c>cx_core::formats::mtr::Facts</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Facts
    {
        public Words Textures;
        public Word ShaderVs, ShaderFs, ShaderGs;
        public int RenderHint, AlphaMode, SampleFramebuffer, FlowSpace, FluidMode;
        public Said Said;
        public float FlowX, FlowY, FlowSpeed, Turbulence, Foam, Viscosity, Thickness, Clarity, Texture, Emissive;
    }

    [Flags]
    private enum Said : uint
    {
        Transparency = 1, TwoSided = 1 << 1, Volumetric = 1 << 2, Fluid = 1 << 3, Flow = 1 << 4, FlowSpeed = 1 << 5, Turbulence = 1 << 6,
        Foam = 1 << 7, Viscosity = 1 << 8, Thickness = 1 << 9, Clarity = 1 << 10, Texture = 1 << 11, Surface = 1 << 12, Enable = 1 << 13,
        TwoKinds = 1 << 14,
    }

    /// <summary>Where a material Rust parsed lies.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct View
    {
        public Facts* Facts;
        public byte* Text;
        public ParamIn* Params;
        public float* Values;
        public int TextLen, ParamCount, ValueCount, CutShort;
    }

    [DllImport("cxrs")]
    private static extern unsafe int cxrs_mtr_laid_out(int* layout, int n);
    [DllImport("cxrs")]
    private static extern unsafe IntPtr cxrs_mtr_parse(byte* data, nuint len, View* view);
    [DllImport("cxrs")]
    private static extern unsafe IntPtr cxrs_mtr_parse_over(byte* own, nuint ownLen, byte* over, nuint overLen, View* view);
    [DllImport("cxrs")]
    private static extern void cxrs_mtr_free(IntPtr material);
    [DllImport("cxrs")]
    private static extern unsafe void cxrs_mtr_fold(IntPtr material, ParamRow* row);
    [DllImport("cxrs")]
    private static extern unsafe int cxrs_mtr_effect(IntPtr material, int adds, EffectLook* look);

    private static readonly bool _laidOut = LaidOut();

    /// <summary>Does Rust lay the structs of a material out as they are here?</summary>
    private static unsafe bool LaidOut()
    {
        View v; Facts f; Word w; ParamIn p; ParamRow r; EffectLook l;
        ReadOnlySpan<int> layout =
        [
            sizeof(View), At(&v, &v.Text), At(&v, &v.Params), At(&v, &v.Values), At(&v, &v.TextLen), At(&v, &v.ParamCount), At(&v, &v.ValueCount),
            At(&v, &v.CutShort),
            sizeof(Facts), At(&f, &f.ShaderVs), At(&f, &f.RenderHint), At(&f, &f.AlphaMode), At(&f, &f.SampleFramebuffer), At(&f, &f.FlowSpace),
            At(&f, &f.FluidMode), At(&f, &f.Said), At(&f, &f.FlowX), At(&f, &f.Turbulence), At(&f, &f.Foam), At(&f, &f.Viscosity),
            At(&f, &f.Thickness), At(&f, &f.Clarity), At(&f, &f.Texture), At(&f, &f.Emissive),
            sizeof(Word), At(&w, &w.Len),
            sizeof(ParamIn), At(&p, &p.First), At(&p, &p.Count), At(&p, &p.Int),
            sizeof(ParamRow), At(&r, &r.Roughness), At(&r, &r.Metallicness), At(&r, &r.SlotFlags), At(&r, &r.CustomR), At(&r, &r.CustomDeclared),
            At(&r, &r.Ext), At(&r, &r.DisplacementOffset), At(&r, &r.Glass), At(&r, &r.Pane),
            sizeof(EffectLook), At(&l, &l.Heat), At(&l, &l.Erode), At(&l, &l.Soot), At(&l, &l.Churn), At(&l, &l.Volume), At(&l, &l.Frames), At(&l, &l.Size), At(&l, &l.Soft),
        ];
        fixed (int* at = layout) return cxrs_mtr_laid_out(at, layout.Length) != 0;
    }

    /// <summary>Parse one <c>.mtr</c> text, in Rust (<c>cx_core::formats::mtr</c>). Never fails: an unknown line is skipped, as
    /// the engine's field walk skips it.</summary>
    public static unsafe MtrDef Parse(ReadOnlySpan<byte> data, string name)
    {
        if (!_laidOut) throw new InvalidOperationException("the structs of a material are not Rust's");
        var m = new MtrDef { Name = name };
        fixed (byte* p = data)
        fixed (View* view = &m._view)
            m._rust = cxrs_mtr_parse(p, (nuint)data.Length, view);
        if (m._rust != IntPtr.Zero) m.Take(in m._view);
        return m;
    }

    /// <summary><paramref name="over"/>'s text laid over <paramref name="own"/>'s, or with none <paramref name="own"/>'s without its
    /// words of glass; null when the machine has no memory for it.</summary>
    private static unsafe MtrDef? ParseLaid(ReadOnlySpan<byte> own, ReadOnlySpan<byte> over, string name)
    {
        if (!_laidOut) throw new InvalidOperationException("the structs of a material are not Rust's");
        var m = new MtrDef { Name = name };
        fixed (byte* p = own, o = over)
        fixed (View* view = &m._view)
            m._rust = cxrs_mtr_parse_over(p, (nuint)own.Length, o, (nuint)over.Length, view);
        if (m._rust == IntPtr.Zero) return null;
        m.Take(in m._view);
        return m;
    }

    private unsafe void Take(in View view)
    {
        var text = new Lent<byte>(view.Text, view.TextLen);
        ref readonly Facts f = ref *view.Facts;
        for (int t = 0; t < MaxTextures; t++) Textures[t] = Read(text, f.Textures[t]);
        (ShaderVs, ShaderFs, ShaderGs) = (Read(text, f.ShaderVs), Read(text, f.ShaderFs), Read(text, f.ShaderGs));
        (RenderHint, AlphaMode, SampleFramebuffer, FluidFlowSpace, FluidMode) = (f.RenderHint, f.AlphaMode, f.SampleFramebuffer, f.FlowSpace, f.FluidMode);
        Said said = f.Said;
        bool Has(Said what) => (said & what) != 0;
        (Transparency, TwoSided, Volumetric) = (Has(Said.Transparency), Has(Said.TwoSided), Has(Said.Volumetric));
        (HasFluidParams, HasFluidFlow, HasFluidFlowSpeed) = (Has(Said.Fluid), Has(Said.Flow), Has(Said.FlowSpeed));
        (HasFluidTurbulence, HasFluidFoam, HasFluidViscosity) = (Has(Said.Turbulence), Has(Said.Foam), Has(Said.Viscosity));
        (HasFluidThickness, HasFluidClarity, HasFluidTexture) = (Has(Said.Thickness), Has(Said.Clarity), Has(Said.Texture));
        (FluidSurface, FluidEnable) = (Has(Said.Surface), Has(Said.Enable));
        (FluidFlowX, FluidFlowY, FluidFlowSpeed, FluidTurbulence, FluidFoam) = (f.FlowX, f.FlowY, f.FlowSpeed, f.Turbulence, f.Foam);
        (FluidViscosity, FluidThickness, FluidClarity, FluidTexture) = (f.Viscosity, f.Thickness, f.Clarity, f.Texture);
        Emissive = f.Emissive;
        (CutShort, TwoKinds) = (view.CutShort != 0, Has(Said.TwoKinds));
    }

    /// <summary>A copy of the <c>parameter float|int &lt;name&gt; &lt;value&gt;...</c> lines, in file order. <c>Int</c> is the <c>int</c>
    /// type word, which the engine binds as an integer uniform.</summary>
    internal unsafe List<(string Name, float[] Values, bool Int)> Parameters()
    {
        var all = new List<(string Name, float[] Values, bool Int)>(_view.ParamCount);
        var text = new Lent<byte>(_view.Text, _view.TextLen);
        var values = new Lent<float>(_view.Values, _view.ValueCount);
        var lines = new Lent<ParamIn>(_view.Params, _view.ParamCount);
        for (int i = 0; i < lines.Length; i++)
        {
            ParamIn line = lines[i];
            all.Add((Read(text, line.Name), values.Slice((int)line.First, (int)line.Count).ToArray(), line.Int != 0));
        }
        GC.KeepAlive(this);
        return all;
    }

    /// <summary>Puts what the <c>parameter</c> lines say of a draw into <paramref name="row"/>, a later line over an earlier one.</summary>
    internal unsafe void Fold(ref ParamRow row)
    {
        fixed (ParamRow* p = &row) cxrs_mtr_fold(_rust, p);
        GC.KeepAlive(this);
    }

    /// <summary>How the particles of an emitter that draws with this material look; false when it does not ask for a look.
    /// <paramref name="adds"/>: the emitter adds its light in vanilla.</summary>
    internal unsafe bool Effect(bool adds, out EffectLook look)
    {
        look = default;
        bool asks;
        fixed (EffectLook* p = &look) asks = cxrs_mtr_effect(_rust, adds ? 1 : 0, p) != 0;
        GC.KeepAlive(this);
        return asks;
    }

    /// <summary><c>SharedMaterial::ExtractRenderHint</c> @0x5c5410, exactly: an unrecognised hint is 0, and
    /// the explicit <c>none</c> is 1 -- the engine distinguishes them, so this does too.</summary>
    public static int Hint(string s)
    {
        if (string.IsNullOrEmpty(s) || s.Length > 64) return 0;
        Span<byte> buf = stackalloc byte[256];
        int n = Encoding.UTF8.GetBytes(s, buf);
        return RustHost.P18SaMtrExtractRenderHint(buf[..n]);
    }

    /// <summary>A word as characters: each byte of the file is one.</summary>
    private static string Read(Lent<byte> text, Word w) => w.Len == 0 ? "" : Encoding.Latin1.GetString(text.Slice((int)w.At, (int)w.Len));
}
