using System;
using System.Collections.Generic;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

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
    /// <summary><c>parameter float|int &lt;name&gt; &lt;value&gt;...</c>, in file order (the engine's own
    /// <c>Parse(char*, MaterialParameter&amp;)</c> @0x5c5310 reads the type word first and drops any other).
    /// <c>Int</c> is the <c>int</c> type word, which the engine binds as an integer uniform.</summary>
    public readonly List<(string Name, float[] Values, bool Int)> Parameters = new();
    /// <summary><c>parameter int NWN_ALPHA_MODE n</c>, 0 when absent. 2 asks for alpha-to-coverage.</summary>
    public int AlphaMode;
    public bool Transparency, TwoSided, Volumetric;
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
    public float FluidViscosity, FluidThickness, FluidClarity = 1f, FluidTexture;
    /// <summary>Optional <c>texture12</c> RG flowmap (<c>RG</c>=dir, <c>B</c>=speed, <c>A</c>=foam mask).</summary>
    public string FluidFlowMap => Textures[12].Equals("null", StringComparison.OrdinalIgnoreCase) ? "" : Textures[12];

    private MtrDef() { for (int i = 0; i < MaxTextures; i++) Textures[i] = ""; }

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

    /// <summary>The material a mesh draws with: <c>MdlNodeTriMesh::GetMaterialName</c> @0x53c4a0 answers
    /// <c>materialname</c>, or the <c>bitmap</c> when that is empty -- so a bitmap naming a <c>.mtr</c>
    /// (a content dynamic sky) IS that material.</summary>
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
        lock (_cache) { _cache.TryGetValue(name, out was); _cache.Remove(name); }
        return was != null || Resolve(name) != null;
    }

    /// <summary>Forget every parsed material (the self-check, and a content reload).</summary>
    public static void Forget() { lock (_cache) _cache.Clear(); }

    /// <summary>Parse one <c>.mtr</c> text. Never fails: an unknown line is skipped, as the engine's
    /// field walk skips it.</summary>
    public static MtrDef Parse(ReadOnlySpan<byte> data, string name)
    {
        var m = new MtrDef { Name = name };
        int i = 0;
        Span<char> buf = stackalloc char[512];
        while (i < data.Length)
        {
            int end = i;
            while (end < data.Length && data[end] != (byte)'\n' && data[end] != (byte)'\r') end++;
            int n = Math.Min(end - i, buf.Length);
            for (int k = 0; k < n; k++) buf[k] = (char)data[i + k];
            Line(m, buf[..n]);
            i = end;
            while (i < data.Length && (data[i] == (byte)'\n' || data[i] == (byte)'\r')) i++;
        }
        return m;
    }

    private static void Line(MtrDef m, ReadOnlySpan<char> line)
    {
        line = line.Trim();
        if (line.Length == 0 || line[0] == '#' || line[0] == '/') return;
        int sp = line.IndexOfAny(' ', '\t');
        ReadOnlySpan<char> key = sp < 0 ? line : line[..sp];
        ReadOnlySpan<char> rest = sp < 0 ? default : line[(sp + 1)..].Trim();

        if (Is(key, "bitmap") || Is(key, "texture0")) { m.Textures[0] = Word(rest); return; }
        for (int t = 1; t < MaxTextures; t++)
            if (Is(key, "texture" + t.ToString()))
            {
                string texWord = Word(rest);
                m.Textures[t] = texWord;
                if (t == 12 && texWord.Length > 0 && !texWord.Equals("null", StringComparison.OrdinalIgnoreCase))
                    m.HasFluidParams = true;
                return;
            }
        if (Is(key, "renderhint")) { m.RenderHint = Hint(Word(rest)); return; }
        if (Is(key, "customShaderVS")) { m.ShaderVs = Word(rest); return; }
        if (Is(key, "customShaderFS")) { m.ShaderFs = Word(rest); return; }
        if (Is(key, "customShaderGS")) { m.ShaderGs = Word(rest); return; }
        if (Is(key, "transparency")) { Flag(rest, ref m.Transparency); return; }
        if (Is(key, "twosided")) { Flag(rest, ref m.TwoSided); return; }
        if (Is(key, "volumetric")) { Flag(rest, ref m.Volumetric); return; }
        if (Is(key, "sample_framebuffer")) { m.SampleFramebuffer = Int(rest, m.SampleFramebuffer); return; }
        if (Is(key, "parameter"))
        {
            int s1 = rest.IndexOfAny(' ', '\t');
            if (s1 < 0) return;
            ReadOnlySpan<char> type = rest[..s1];
            if (!Is(type, "float") && !Is(type, "int")) return;
            rest = rest[(s1 + 1)..].TrimStart();
            int s2 = rest.IndexOfAny(' ', '\t');
            if (s2 < 0) return;
            string pn = new(rest[..s2]);
            var vals = new List<float>(4);
            ReadOnlySpan<char> tail = rest[(s2 + 1)..];
            while (tail.Length > 0)
            {
                tail = tail.TrimStart();
                if (tail.Length == 0) break;
                int e = tail.IndexOfAny(' ', '\t');
                ReadOnlySpan<char> tok = e < 0 ? tail : tail[..e];
                if (float.TryParse(tok, System.Globalization.NumberStyles.Float,
                                   System.Globalization.CultureInfo.InvariantCulture, out float v)) vals.Add(v);
                tail = e < 0 ? default : tail[(e + 1)..];
            }
            m.Parameters.Add((pn, vals.ToArray(), Is(type, "int")));
            if (pn.Equals("NWN_ALPHA_MODE", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
                m.AlphaMode = RustHost.P18SaMtrSanitizeIntParam(vals[0], false, m.AlphaMode);
            else if (pn.Equals("cx_fluid_flow", StringComparison.OrdinalIgnoreCase) && vals.Count >= 2)
            {
                m.HasFluidParams = true;
                m.HasFluidFlow = true;
                m.FluidFlowX = vals[0];
                m.FluidFlowY = vals[1];
                if (vals.Count >= 3) { m.HasFluidFlowSpeed = true; m.FluidFlowSpeed = vals[2]; }
                else { m.HasFluidFlowSpeed = false; m.FluidFlowSpeed = 0f; }
            }
            else if (pn.Equals("cx_fluid_flow_space", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.FluidFlowSpace = RustHost.P18SaMtrSanitizeIntParam(vals[0], true, m.FluidFlowSpace);
            }
            else if (pn.Equals("cx_fluid_mode", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.FluidMode = RustHost.P18SaMtrSanitizeIntParam(vals[0], true, m.FluidMode);
            }
            else if (pn.Equals("cx_fluid_turbulence", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidTurbulence = true;
                m.FluidTurbulence = vals[0];
            }
            else if (pn.Equals("cx_fluid_foam", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidFoam = true;
                m.FluidFoam = vals[0];
            }
            else if (pn.Equals("cx_fluid_surface", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.FluidSurface = RustHost.P18SaMtrSanitizeIntParam(vals[0], true, 0) > 0;
            }
            else if (pn.Equals("cx_fluid_viscosity", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidViscosity = true;
                m.FluidViscosity = vals[0];
            }
            else if (pn.Equals("cx_fluid_thickness", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidThickness = true;
                m.FluidThickness = vals[0];
            }
            else if (pn.Equals("cx_fluid_clarity", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidClarity = true;
                m.FluidClarity = vals[0];
            }
            else if (pn.Equals("cx_fluid_texture", StringComparison.OrdinalIgnoreCase) && vals.Count > 0)
            {
                m.HasFluidParams = true;
                m.HasFluidTexture = true;
                m.FluidTexture = vals[0];
            }
        }
    }

    private static bool Is(ReadOnlySpan<char> a, string b) => a.Equals(b, StringComparison.OrdinalIgnoreCase);

    private static string Word(ReadOnlySpan<char> s)
    {
        s = s.Trim();
        int e = s.IndexOfAny(' ', '\t');
        return new string(e < 0 ? s : s[..e]);
    }

    /// <summary><c>Parse(char const*, bool&amp;)</c> @0x446900: <c>true</c>/<c>1</c> set it, <c>false</c>/<c>0</c>
    /// clear it, and ANYTHING ELSE leaves the value alone -- an unknown word is not a yes.</summary>
    private static void Flag(ReadOnlySpan<char> s, ref bool v)
    {
        string w = Word(s);
        if (w.Length == 0 || w.Length > 32) return;
        Span<byte> buf = stackalloc byte[128];
        int n = Encoding.UTF8.GetBytes(w, buf);
        v = RustHost.P18SaMtrParseFlag(buf[..n], v);
    }

    /// <summary><c>Parse(char const*, int&amp;)</c> @0x446790: <c>%d</c> first, then <c>TRUE</c>/<c>FALSE</c>
    /// as 1/0; an unparsable word leaves the value alone.</summary>
    private static int Int(ReadOnlySpan<char> s, int had)
    {
        string w = Word(s);
        if (int.TryParse(w, System.Globalization.NumberStyles.Integer,
                         System.Globalization.CultureInfo.InvariantCulture, out int v)) return v;
        if (w.Equals("true", StringComparison.OrdinalIgnoreCase)) return 1;
        if (w.Equals("false", StringComparison.OrdinalIgnoreCase)) return 0;
        return had;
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
}
