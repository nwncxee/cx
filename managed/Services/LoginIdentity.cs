using CX.Framework;

namespace CX.Services;

/// <summary>Installs the Rust hook that notes which vault character the player logs in with, for
/// <see cref="PlayerIdentity.Key()"/>.</summary>
public sealed class LoginIdentityService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks) => RustHost.LoginIdentityInit(hooks);
}
