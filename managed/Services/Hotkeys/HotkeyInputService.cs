using CX.Framework;
using CX.Services.Chat;
using CX.Ui;

namespace CX.Services.Hotkeys;

/// <summary>Server hotkey chord consumer &amp; typing observer, backed by <c>cx_host::services::hotkey_input</c>.</summary>
public sealed class HotkeyInputService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        Hotkeys.Init(log);
        SelfCheckGuard.Run("HotkeyStore.SelfCheck", log, () => HotkeyStore.SelfCheck(log));
        if (!SymbolMap.Require(log, "HotkeyInputService", HotkeyProtocol.RequiredSymbols)) return;

        UiHost.AddChordConsumer(Chord);
        RustHost.HotkeyInputInit(hooks, ChatService.Enabled);
    }

    internal static readonly IChordConsumer Chord = new Consumer();

    private sealed class Consumer : IChordConsumer
    {
        public int Priority => 2;

        public bool WantsKey(int key) => RustHost.HotkeyInputWantsKey(key);

        public bool? WantsChord(int key, int sdlMods) => RustHost.HotkeyInputWantsCode(RustHost.HotkeyCode(key, sdlMods));

        public void Fire(uint key, int sdlMods) => RustHost.HotkeyInputEmit(RustHost.HotkeyCode((int)key, sdlMods));

        public void FireMouse(int button, int sdlMods) => RustHost.HotkeyInputEmit(RustHost.HotkeyCode(-button, sdlMods));
    }
}
