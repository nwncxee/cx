using CX.Framework;

namespace CX.Ui;

/// <summary>Guards the stock engine's <c>CAuroraTTFTexture::Load</c> entry point so untrusted server/hak
/// <c>.ttf</c> resources are structurally validated by the Verus-verified Rust SFNT reader (<c>cx_core::var_font</c>)
/// inside <c>EngineTtfGuardRustService</c> before reaching <c>stb_truetype</c>. Cold: runs only when the engine bakes a font texture.</summary>
internal static class EngineTtfGuard
{
    /// <summary>Install the pure-Rust <c>CAuroraTTFTexture::Load</c> guard on both Linux and Windows.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _ = log;
        _ = RustHost.UiHostInitTtfGuard(hooks);
    }

    /// <summary>Verus-verified parameter bounds check for <c>CAuroraTTFTexture::Load(height, count)</c>.</summary>
    internal static bool ParamsValid(float height, int count) => RustHost.UiHostTtfParamsValid(height, count);
}
