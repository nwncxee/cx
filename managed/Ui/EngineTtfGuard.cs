using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>Guards the stock engine's <c>CAuroraTTFTexture::Load</c> entry point so untrusted server/hak
/// <c>.ttf</c> resources are structurally validated by the Verus-verified Rust SFNT reader before reaching
/// <c>stb_truetype</c>. Cold: runs only when the engine bakes a font texture.</summary>
internal static unsafe class EngineTtfGuard
{
    private const float MaxEngineFontPx = 1024f;

    private sealed class GuardState
    {
        public AuroraTtfLoadFn Orig;
        public IntPtr ResManSym;
        /// <summary>The resman global and its Demand/Release bound: without them the guard cannot read the resource and the
        /// stock Load runs unvalidated.</summary>
        public bool CanValidate;
        /// <summary>A load ran unvalidated for want of a resman or resource; logged once, loudly.</summary>
        public bool WarnedSkip;
        public ExtenderLog? Log;
    }

    private static readonly GuardState _state = new();

    /// <summary>Install the <c>CAuroraTTFTexture::Load</c> hook on both Linux and Windows.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _state.Log = log;
        _state.ResManSym = Native.Sym(SymbolMap.ExoResMan);
        _state.CanValidate = _state.ResManSym != IntPtr.Zero && EngineFn.ResManDemand != null && EngineFn.ResManRelease != null;
        _state.Orig = hooks.InstallAuroraTtfLoad(&OnLoad);
        if (_state.Orig == null)
            log.Always("EngineTtfGuard: NOT active -- CAuroraTTFTexture::Load could not be hooked; server .ttf reach stb_truetype unvalidated");
        else if (!_state.CanValidate)
            log.Always("EngineTtfGuard: NOT active -- CExoResMan global or Demand/Release unresolved; server .ttf reach stb_truetype unvalidated");
        else
            log.Info("EngineTtfGuard: CAuroraTTFTexture::Load guarded with SFNT validation");
    }

    [UnmanagedCallersOnly]
    private static void OnLoad(IntPtr self, float height, int* codepoints, int count,
                               float contrast, float outlineBright, float outlineOpacity, IntPtr outData)
    {
        GuardState s = _state;
        if (s.Orig == null) return;
        if (!float.IsFinite(height) || height <= 0f || height > MaxEngineFontPx || count < 0 || count > 65536)
        {
            Refuse(outData, $"invalid bake parameters (height={height}, count={count})");
            return;
        }
        bool validated = false;
        if (self != IntPtr.Zero && s.CanValidate)
        {
            IntPtr resMan = *(IntPtr*)s.ResManSym;
            CRes res = new CAuroraTTFTexture(self).Res;
            if (resMan != IntPtr.Zero && !res.IsNull)
            {
                EngineFn.ResManDemand(resMan, res.Ptr);
                byte* data = (byte*)res.Data;
                int size = res.Size;
                bool ok = data != null && Sfnt.ValidateUntrustedForStb(data, size);
                EngineFn.ResManRelease(resMan, res.Ptr);
                if (!ok)
                {
                    Refuse(outData, $"TTF resource failed SFNT validation ({size} bytes)");
                    return;
                }
                validated = true;
            }
        }
        if (!validated && s.CanValidate && !s.WarnedSkip)
        {
            s.WarnedSkip = true;
            s.Log?.Always("EngineTtfGuard: a CAuroraTTFTexture::Load ran unvalidated -- no texture, resman or resource to read (logged once)");
        }
        s.Orig(self, height, codepoints, count, contrast, outlineBright, outlineOpacity, outData);
    }

    private static void Refuse(IntPtr outData, string reason)
    {
        _state.Log?.Always($"EngineTtfGuard: refused CAuroraTTFTexture::Load -- {reason}");
        if (outData != IntPtr.Zero) *(IntPtr*)outData = IntPtr.Zero;
    }
}
