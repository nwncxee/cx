using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Services.Plugins.Host;

/// <summary>cx.pass v2 (the compute step and the published image) and cx.creature as a plugin meets them: each table driven
/// through its own function pointers. Oracle: the semantics sdk/services/cx_pass.h and cx_creature.h document, written out
/// here, and the GLSL the fixtures hand-write.</summary>
internal static unsafe class ComputeServicesSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ComputeServices.SelfCheck");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            var t = (CxPassTable*)new PassHost().Table("selfcheck");
            int id = Compute(check, t, self);
            Recorded(check, t, id);
            Published(check, t, self, id);
            var sh = (CxShaderTable*)new ShaderHost().Table("selfcheck");
            check.Expect(sh->Param(self, U("fixp")) >= 0, "a parameter for the block stage fixture");
            NativeHost.EndInitForSelfCheck();
            check.Expect(Declare(t, self, "late") == -5 && t->Publish(self, id, U("late")) == -5, "a compute step or a publish after init is refused");
            Programs(check, log);
            Creatures(check);
        }
        finally
        {
            PassHost.ForgetSelfCheck();
            ShaderHost.ForgetSelfCheck();
            CreatureHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
        }
        log.Info(check.Ok ? "ComputeServices.SelfCheck: passed" : "ComputeServices.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A NUL-terminated copy for the fixture's life (the self-check's own process-lived strings).</summary>
    private static byte* U(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s + "\0");
        byte* p = (byte*)NativeMemory.Alloc((nuint)b.Length);
        Marshal.Copy(b, 0, (IntPtr)p, b.Length);
        return p;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Record(void* user, CxPassRec* rec) { }

    private const string Cs = "#version 460 core\nlayout(local_size_x = 8, local_size_y = 8) in;\n"
                            + "layout(rg32f, binding = 0) uniform readonly image2D uFixSrc;\n"
                            + "layout(rg32f, binding = 1) uniform writeonly image2D uFixDst;\n"
                            + "uniform vec4 uFix;\nuniform vec4 uFixArr[8];\n"
                            + "void main() { ivec2 p = ivec2(gl_GlobalInvocationID.xy); vec2 h = imageLoad(uFixSrc, p).xy;\n"
                            + "  imageStore(uFixDst, p, vec4(h * uFix.x + uFixArr[p.x & 7].xy, 0.0, 0.0)); }\n";

    private static int Declare(CxPassTable* t, int self, string name, string point = "frame.compute", int images = 2, int format = PassHost.FormatRg32F,
                               int side = 16, int uniforms = 1, string array = "uFixArr", int arrayLen = 8)
    {
        CxPassImage* im = stackalloc CxPassImage[4];
        for (int i = 0; i < 4; i++) im[i] = new CxPassImage { Width = side, Height = side, Format = format };
        byte* un = U("uFix");
        var d = new CxComputeDesc
        {
            Size = (uint)sizeof(CxComputeDesc), Name = U(name), Point = U(point), Cs = U(Cs), Images = im, ImageCount = images,
            Uniforms = &un, UniformCount = uniforms, Array = array.Length > 0 ? U(array) : null, ArrayLen = arrayLen, Record = &Record,
        };
        return t->Compute(self, &d);
    }

    /// <summary>The table grew by its compute members, version 2; a bad desc, a wrong point and a second step are refused,
    /// a good one is declared at frame.compute with its slots identity-bound; an upload copies once per generation.</summary>
    private static int Compute(Checker check, CxPassTable* t, int self)
    {
        check.Expect(t->Version == 2 && t->Size == (uint)sizeof(CxPassTable) && t->Compute != null && t->Show != null,
                     "cx.pass says version 2 and its grown size, the compute members filled");
        check.Expect(Declare(t, self, "Bad Name") == -1 && Declare(t, self, "fix", images: 0) == -1 && Declare(t, self, "fix", images: 5) == -1
                     && Declare(t, self, "fix", format: 7) == -1 && Declare(t, self, "fix", side: PassHost.MaxComputeSide + 1) == -1
                     && Declare(t, self, "fix", uniforms: 17) == -1 && Declare(t, self, "fix", arrayLen: PassHost.MaxArray + 1) == -1
                     && Declare(t, self, "fix", array: "1bad") == -1,
                     "a bad name, image count, format, side, uniform count or array is refused");
        check.Expect(Declare(t, self, "fix", point: "after.deferred_lights") == -2 && Declare(t, self, "fix", point: "nowhere") == -2,
                     "a compute step at a draw point or an unknown one is refused");
        int id = Declare(t, self, "fix");
        PassHost.PassEntry e = id >= 0 ? PassHost.At(id) : new PassHost.PassEntry();
        check.Expect(id >= 0 && PassHost.Any(PassHost.FrameCompute) && e.Compute is { Images.Length: 2, Array: "uFixArr", ArrayLen: 8 }
                     && e.Compute.Bind[0] == 0 && e.Compute.Bind[1] == 1 && e.Uniforms is ["uFix"],
                     $"a good step is declared at frame.compute, slot i holding image i ({id})");
        check.Expect(Declare(t, self, "fix2") == -3, "one compute step per plugin");
        if (e.Compute is not { } c) return id;
        float* px = stackalloc float[16 * 16 * 2];
        px[0] = 3f;
        check.Expect(t->Upload(id, 2, px, 1) == -1 && t->Upload(id, 0, null, 1) == -1 && t->Upload(99, 0, px, 1) == -1,
                     "an upload to an image, step or pointer that is not one is refused");
        check.Expect(t->Upload(id, 1, px, 4) == 0 && c.Seeds[1] is { Length: 512 } s && s[0] == 3f && c.SeedGen[1] == 4, "an upload copies the image's texels");
        px[0] = 9f;
        t->Upload(id, 1, px, 4);
        check.Expect(c.Seeds[1]![0] == 3f, "the same generation again copies nothing");
        t->Upload(id, 1, px, 5);
        check.Expect(c.Seeds[1]![0] == 9f && c.SeedGen[1] == 5, "a new generation is copied");
        return id;
    }

    /// <summary>Set, the array, bind, show and dispatch answer only inside the step's record; the array is cut at its
    /// declared length and a shorter one clears the tail it left.</summary>
    private static void Recorded(Checker check, CxPassTable* t, int id)
    {
        if (id < 0 || PassHost.At(id).Compute is not { } c) return;
        var rec = new CxPassRec { Pass = id };
        Vector4* arr = stackalloc Vector4[10];
        for (int i = 0; i < 10; i++) arr[i] = new Vector4(i + 1);
        check.Expect(t->SetArray(&rec, arr, 3) == -1 && t->Bind(&rec, 0, 1) == -1 && t->Show(&rec, 1) == -1 && t->Dispatch(&rec, 1, 1, 1) == -1,
                     "outside the record the array, bind, show and dispatch are refused");
        PassHost.Recording = id;
        try
        {
            check.Expect(t->SetArray(&rec, arr, 10) == 0 && c.ArrayCount == 8 && c.StagedArray[7] == new Vector4(8f), "an array past its length is cut");
            t->SetArray(&rec, arr, 2);
            check.Expect(c.ArrayCount == 2 && c.StagedArray[1] == new Vector4(2f) && c.StagedArray[2] == default, "a shorter array clears the tail it left");
            check.Expect(t->Bind(&rec, 0, 1) == 0 && t->Bind(&rec, 1, 0) == 0 && c.Bind[0] == 1 && c.Bind[1] == 0
                         && t->Bind(&rec, 2, 0) == -1 && t->Bind(&rec, 0, 2) == -1, "bind swaps the images at their slots; a slot or image past them is refused");
            check.Expect(t->Show(&rec, 1) == 0 && c.Shown == 1 && t->Show(&rec, 2) == -1, "show picks the published image");
            check.Expect(t->Dispatch(&rec, 0, 1, 1) == -1 && t->Dispatch(&rec, PassHost.MaxGroups + 1, 1, 1) == -1,
                         "a dispatch of no groups or past the limit is refused");
            check.Expect(t->Dispatch(&rec, 1, 1, 1) < 0, "off-device (no frame open) a dispatch records nothing");
        }
        finally { PassHost.Recording = -1; }
    }

    /// <summary>Publish names the step's image; the generated library declares its sampler on the plugin image unit behind
    /// a guard, and CX's shader source reads it; the one place refuses another name.</summary>
    private static void Published(Checker check, CxPassTable* t, int self, int id)
    {
        check.Expect(t->Publish(self, id, U("Bad")) == -1 && t->Publish(self, 99, U("fix")) == -1, "a bad name or a step that is not one is refused");
        check.Expect(t->Publish(self, id, U("fix")) == 0 && PassHost.PublishedPass == id && PassHost.PublishedSampler == "uCxPlugImg_fix",
                     "a good publish names the step's image");
        string lib = PassHost.ImagesText();
        check.Expect(lib.Contains($"layout(binding = {VkPrograms.PluginPassUnit}) uniform sampler2D uCxPlugImg_fix;")
                     && lib.Contains("#define CX_PLUG_IMAGE_FIX uCxPlugImg_fix") && lib.StartsWith("#ifndef CX_PLUG_IMAGES", StringComparison.Ordinal),
                     "the image library declares the sampler on the plugin image unit, behind its guard");
        check.Expect(ShaderHost.TryRead(PassHost.ImagesLibrary, out string read) && read == lib, "CX's shader source reads the generated library");
        check.Expect(t->Publish(self, id, U("other")) == -3, "the one published place refuses another name");
    }

    /// <summary>The fixture step translates with its two storage images on slots 0 and 1 and its uniforms loose, and
    /// compiles; a fragment stage including the image library sees the sampler on the plugin image unit.</summary>
    private static void Programs(Checker check, ExtenderLog log)
    {
        VkProgramText t = VkPrograms.PluginComputeText(Cs, "selfcheck", out string src);
        check.Expect(t.Error == null && src.Length > 0 && t.Opaques.Exists(o => o.Name == "uFixSrc" && o.Kind == VkBindKind.StorageImage && o.Binding == 0)
                     && t.Opaques.Exists(o => o.Name == "uFixDst" && o.Kind == VkBindKind.StorageImage && o.Binding == 1)
                     && t.Loose.Exists(l => l.Name == "uFix") && t.Loose.Exists(l => l.Name == "uFixArr"),
                     $"a compute step translates: images on their slots, uniforms in the loose block ({t.Error})");
        const string Vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
        // a block stage, as the water stage is: the pass block first, then a slot's parameter and image libraries, twice
        const string Fs = "#version 460 core\n#include \"cx_pass.glsl\"\n#include \"cx_plug_params.glsl\"\n#include \"cx_plug_images.glsl\"\n"
                        + "#include \"cx_plug_params.glsl\"\n#include \"cx_plug_images.glsl\"\nlayout(location = 0) out vec4 frag;\n"
                        + "void main() { frag = texture(CX_PLUG_IMAGE_FIX, vec2(0.5)) * CX_PLUG_FIXP; }\n";
        VkProgramText f = VkPrograms.PluginPassText(Vs, Fs, null, "selfcheck images", log);
        check.Expect(f.Error == null && f.Opaques.Exists(o => o.Name == "uCxPlugImg_fix" && o.Binding == VkPrograms.PluginPassUnit),
                     $"a block stage including the parameter and image libraries twice reads the published sampler on unit {VkPrograms.PluginPassUnit} ({f.Error})");
        string main = ShaderSource.Get("cx_water_fmain.glsl");
        check.Expect(main.Contains(ShaderSource.LibMark + "cx_plug_wake\n") && main.Contains("N = CxPlugWakeNormal(N, vWaterSurfaceCoords.xy, vSurfaceNormalWorld, fWakeFoam);")
                     && main.Contains("lit = CxPlugWakeFoam(lit, fWakeFoam, fIce.x, uAreaAmbient + DiffuseLight);"),
                     "the water stage calls the wake slot on its normal and its composite");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: a compute step builds its program before its first record"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }
        byte[]? b = VulkanToolchain.Compile(VkBackend.Translate(t.Cs), "selfcheck compute step", ShaderKind.ComputeShader, out string error);
        check.Expect(b != null, $"a compute step compiles for Vulkan ({error})");
        VkGlsl.Compiles(check, "a stage reading the published image", f);
    }

    /// <summary>cx.creature's table answers nothing off a scene; a body's velocity is its move over the time since its
    /// last sample, none on its first, a stale one, another body's bucket, and the same millisecond's sample keeps it.</summary>
    private static void Creatures(Checker check)
    {
        var t = (CxCreatureTable*)new CreatureHost().Table("selfcheck");
        check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxCreatureTable), "cx.creature says its version and size");
        CxCreature* out_ = stackalloc CxCreature[4];
        check.Expect(t->Nearby(0f, 0f, 10f, null, 4) == 0 && t->Nearby(0f, 0f, 0f, out_, 4) == 0 && t->Nearby(float.NaN, 0f, 10f, out_, 4) == 0,
                     "no list, no radius or a point that is not one lists nothing");
        CreatureHost.ForgetSelfCheck();
        long f = Stopwatch.Frequency, t0 = 1000 * f;
        Vector3 v0 = CreatureHost.Velocity(7u, new Vector3(1f, 2f, 0f), t0, out bool fresh0);
        Vector3 v1 = CreatureHost.Velocity(7u, new Vector3(1.15f, 2f, 0f), t0 + f / 10, out bool fresh1);
        Vector3 v2 = CreatureHost.Velocity(7u, new Vector3(9f, 9f, 0f), t0 + f / 10 + 1, out _);
        check.Expect(fresh0 && v0 == Vector3.Zero && !fresh1 && MathF.Abs(v1.X - 1.5f) < 1e-3f && v1.Y == 0f && v2 == v1,
                     $"a first sample has no velocity, the next its move over the time between ({v1.X:F3}), the same millisecond keeps it");
        CreatureHost.Velocity(7u, new Vector3(1.3f, 2f, 0f), t0 + f / 5, out _);
        Vector3 v3 = CreatureHost.Velocity(7u, new Vector3(5f, 2f, 0f), t0 + 2 * f, out bool fresh3);
        check.Expect(fresh3 && v3 == Vector3.Zero, "a sample older than the stale time gives no velocity");
        uint other = 7u;
        for (uint k = 8u; k < 1u << 20; k++)
            if (CreatureHost.Bucket(k) == CreatureHost.Bucket(7u)) { other = k; break; }
        CreatureHost.Velocity(other, new Vector3(0f), t0 + 2 * f + f / 10, out bool freshOther);
        check.Expect(other != 7u && freshOther, "another body in the same bucket starts afresh");
    }
}
