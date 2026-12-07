using CX.Framework;

namespace CX.Services.CombatText;

/// <summary>
/// The raw client reads this feature needs on top of <see cref="CX.Services.Nameplate.NameplateNative"/>
/// (which already owns the object, camera and screen-anchor accessors).
/// </summary>
public static class CombatTextNative
{
    /// <summary>The font resref the engine asks for when the floaty text is a DAMAGE NUMBER. Every combat-text
    /// banner passes an empty resref instead. Read off the two call sites in
    /// <c>CNWCMessage::HandleServerToPlayerCCMessage</c> (gh 0x88ecf9 / 0x89069f).</summary>
    public const string DamageFont = "fnt_floaty_smal";

    /// <summary>Whether a font resref names the damage-number font. Delegated to <c>cx_core::combat_text_core</c>.</summary>
    public static bool IsDamageFont(string font) => RustHost.CombatTextIsDamageFont(font);

    public static void SelfCheck(ExtenderLog log)
    {
        bool ok = IsDamageFont("fnt_floaty_smal") && IsDamageFont("FNT_FLOATY_SMAL")
                  && !IsDamageFont("") && !IsDamageFont("fnt_galahad14");
        log.Info(ok ? "CombatTextNative.SelfCheck: passed" : "CombatTextNative.SelfCheck: FAILED");
    }
}
