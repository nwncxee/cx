using CX.Framework;

namespace CX.Services;

/// <summary>Cuts a class's feat list to the feats the engine read, so a level-up grants no feat out of leftover memory
/// (<c>cx_host::services::world::class_feats</c>).</summary>
public sealed class ClassFeats : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks) => RustHost.ClassFeatsInit(hooks);
}
