using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// <c>.mtr</c> texture slots past the engine's ceiling: <c>SharedMaterial::ParseField</c> ends at
/// <c>texture10</c> and the storage behind it is inline and fixed, so a <c>texture11</c> line is parsed and
/// dropped. The extra slots therefore live BESIDE the object in the thread-safe Rust table keyed on
/// <c>SharedMaterial*</c>, filled under ParseField, loaded after <c>Init</c>, evicted by the destructor.
/// The flow map stays on texture6.
/// </summary>
public sealed unsafe class MaterialExtraSlots : IExtenderService
{
    /// <summary>First extender-owned slot: <c>texture11</c>, the one past the engine's <c>texture10</c>.</summary>
    internal const int First = 11;
    /// <summary>How many: texture11..texture14. ponytail: raise the constant when a fourth Alloy map exists.</summary>
    internal const int Count = 4;
    /// <summary>16 resref bytes + NUL, the engine's own buffer size.</summary>
    private const int NameLen = 17;

    private static SharedMaterialParseFieldFn _origParse;
    private static SharedMaterialInitFn _origInit;
    private static SharedMaterialDtorFn _origDtor;
    private static LoadTextureFn _loadTexture;
    private static AurTextureReleaseFn _release;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("MaterialExtraSlots.SelfCheck", log, () => SelfCheck(log));
        _loadTexture = EngineFn.LoadTexture;
        _release = EngineFn.AurTextureRelease;
        if (_loadTexture == null || _release == null)
        { log.Info("MaterialExtraSlots: LoadTexture/AurTextureRelease unresolved -- texture11+ stand down"); return; }
        // The death notice FIRST: without it the table would fill and hold ADDREF'd textures nobody evicts,
        // so neither of the other two hooks may install unless this one did.
        _origDtor = hooks.InstallSharedMaterialDtor(&OnDtor);
        if (_origDtor == null)
        { log.Info("MaterialExtraSlots: ~SharedMaterial unhooked -- texture11+ stand down rather than leak"); return; }
        _origParse = hooks.InstallSharedMaterialParseField(&OnParseField);
        _origInit = hooks.InstallSharedMaterialInit(&OnInit);
        log.Info(_origParse != null && _origInit != null
            ? $"MaterialExtraSlots: armed -- texture{First}..texture{First + Count - 1} are extender-owned"
            : "MaterialExtraSlots: ParseField/Init unhooked -- texture11+ read as empty");
    }

    /// <summary>The extra slot's texture, or null. <paramref name="n"/> is the <c>.mtr</c> index
    /// (<c>texture11</c> = 11). Borrowed like every material texture: guard before dereferencing.</summary>
    internal static IntPtr Texture(IntPtr shared, int n) => RustHost.P17AaMtrTexture(shared, n);

    [UnmanagedCallersOnly]
    private static void OnParseField(IntPtr shared, byte* line)
    {
        _origParse(shared, line);
        if (line != null) Note(shared, line);
    }

    [UnmanagedCallersOnly]
    private static void OnInit(IntPtr shared, byte* name)
    {
        _origInit(shared, name);
        Load(shared);
    }

    /// <summary>Linux <c>D2</c> ignores the second argument and returns nothing; Windows is the scalar deleting
    /// destructor (<c>this</c>, flags) returning <c>this</c>. One handler forwards both faithfully.</summary>
    [UnmanagedCallersOnly]
    private static IntPtr OnDtor(IntPtr shared, uint flags)
    {
        Forget(shared);
        return _origDtor(shared, flags);
    }

    /// <summary>One <c>.mtr</c> line after the engine has had it: <c>textureN value</c> with N in range is
    /// kept, anything else (including N the engine owns) is ignored. Cold; allocates the entry in Rust.</summary>
    internal static void Note(IntPtr shared, byte* lineZ)
    {
        if (shared == IntPtr.Zero || lineZ == null) return;
        _ = RustHost.P17AaMtrNote(shared, MemoryMarshal.CreateReadOnlySpanFromNullTerminated(lineZ));
    }

    /// <summary>Load every named extra slot, the way <c>SharedMaterial::LoadTextureArray</c> loads the
    /// engine's; a pointer already held is released first, as its SafePointer assignment would.</summary>
    private static void Load(IntPtr shared)
    {
        // Names are snapshotted out of Rust so the engine's texture load (disk, NWSync) runs lock-free.
        Span<byte> flat = stackalloc byte[Count * NameLen];
        if (!RustHost.P17AaMtrTakeNames(shared, flat)) return;
        for (int s = 0; s < Count; s++)
        {
            Span<byte> slotName = flat.Slice(s * NameLen, NameLen);
            if (slotName[0] == 0) continue;
            IntPtr tex;
            fixed (byte* name = slotName)
                tex = _loadTexture(name);
            if (!RustHost.P17AaMtrStoreTex(shared, s, tex, out IntPtr old))
            {
                ReleaseIfLive(tex);
                return;
            }
            ReleaseIfLive(old);
        }
    }

    /// <summary>Evict one material's slots, releasing each texture it holds. The engine nulls its own
    /// SafePointers when a texture dies out from under them; a raw pointer here is not, so the release is skipped
    /// for a pointer that is no longer a texture (and a read goes through <see cref="AurTex"/>'s vtable guard).</summary>
    internal static bool Forget(IntPtr shared)
    {
        Span<IntPtr> tex = stackalloc IntPtr[Count];
        if (!RustHost.P17AaMtrForget(shared, tex)) return false;
        for (int s = 0; s < Count; s++) ReleaseIfLive(tex[s]);
        return true;
    }

    private static void ReleaseIfLive(IntPtr tex)
    {
        if (_release != null && AurTex.IsLive(tex)) _release(tex);
    }

    /// <summary>Name of extra slot <paramref name="n"/> as parsed, for the self-check and diagnostics.</summary>
    internal static string Name(IntPtr shared, int n) => RustHost.P17AaMtrName(shared, n);

    /// <summary>Off-device: the parser's accept/reject line and the eviction, on synthetic keys.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        IntPtr a = (IntPtr)0x1000, b = (IntPtr)0x2000;
        var check = new Checker(log);
        void Line(IntPtr k, string s) { fixed (byte* p = System.Text.Encoding.ASCII.GetBytes(s + "\0")) Note(k, p); }
        Line(a, "texture11 plc_ao");
        Line(a, "  Texture12\tbar_ao  trailing");
        Line(a, "texture9 engine_owned");
        Line(a, "texture100 too_far");
        Line(a, "texture11x junk");
        Line(a, "texture14 0123456789abcdefXYZ");
        Line(b, "bitmap diffuse");
        check.Expect(Name(a, 11) == "plc_ao", "texture11 value");
        check.Expect(Name(a, 12) == "bar_ao", "case + tabs + trailing words");
        check.Expect(Name(a, 13) == "", "unset slot empty");
        check.Expect(Name(a, 14) == "0123456789abcdef", "resref clipped to 16");
        check.Expect(Name(a, 9) == "" && Name(a, 15) == "", "out-of-range reads empty");
        check.Expect(Texture(a, 11) == IntPtr.Zero, "unloaded slot reads null");
        check.Expect(!Forget(b), "no entry for a material with no extra lines");
        check.Expect(Forget(a) && !Forget(a) && Name(a, 11) == "", "evicted once");
        log.Info(check.Ok ? "MaterialExtraSlots.SelfCheck: passed" : "MaterialExtraSlots.SelfCheck: FAILED");
        return check.Ok;
    }
}
