using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Tab-target mode thin wrapper backed by <c>cx_host::services::tab_target</c>.</summary>
public sealed unsafe partial class TabTargetService : IExtenderService
{
    internal const byte AttitudeNeutral = 0, AttitudeFriend = 1;

    private enum Aim { None, Once, Locked }

    private sealed class LogHolder { public ExtenderLog? Log; }
    private static readonly LogHolder S = new();

    internal static uint Lock => RustHost.TabTargetLock;
    internal static bool Active => RustHost.TabTargetActive;
    internal static bool LockedOn => RustHost.TabTargetLockedOn;
    internal static float IdleRemaining => RustHost.TabTargetIdleRemaining();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        CameraKnobs.Declare();
        CameraBridge.Configure();
        SelfCheckGuard.Run("TabTargetCore.SelfCheck", log, () => TabTargetCore.SelfCheck(log));
        TabTarget.G.Status = Report;
        KeysChanged();
        if (!RustHost.TabTargetInit(hooks)) return;
        TabTargetFrame.Init(log);
    }

    internal static void ClearFromUi() => RustHost.TabTargetClearFromUi();

    internal static CNWCObject ResolveTarget(IntPtr app, uint id, out byte kind)
        => new(RustHost.TabTargetResolveTarget(app, id, out kind));

    internal static bool Dead(CNWCObject creature) => RustHost.TabTargetDead(creature.Ptr);

    internal static int VanillaDefaultAction(IntPtr self, IntPtr obj)
        => RustHost.TabTargetVanillaDefaultAction(self, obj);

    internal static bool OnActivate(IntPtr self) => RustHost.TabTargetOnActivate(self);

    internal static bool ConsumeSelectHold() => RustHost.TabTargetConsumeSelectHold();

    internal static void KeysChanged()
    {
        static int Code(string? name)
        {
            int code = Math.Max(KeyNames.Code(name), 0);
            if (code == 0 && !string.IsNullOrWhiteSpace(name))
                S.Log?.Info($"TabTarget: '{name}' is not an SDL key name; nothing bound");
            return code;
        }
        RustHost.TabTargetSetKeys(
            Code(TabTarget.CycleKey.V),
            Code(TabTarget.AllyKey.V),
            Code(TabTarget.AttackKey.V),
            Code(TabTarget.ClearKey.V),
            Code(TabTarget.LockKey.V));
    }

    internal static void MasterChanged() => RustHost.TabTargetMasterChanged();

    private static string Report()
    {
        RustTabTargetStats s = RustHost.TabTargetStats();
        if (s.Ready == 0) return "stood down";
        string castName = TabTarget.Cast.Choices[Math.Clamp(TabTarget.Cast.ChoiceIndex, 0, TabTarget.Cast.Choices.Length - 1)];
        Aim aim = (Aim)Math.Clamp((int)s.Aim, 0, 2);
        return FormattableString.Invariant(
            $"{(s.Enabled != 0 ? "on" : "off")}, cast {castName}; lock {(s.Lock == 0 ? "none" : $"0x{s.Lock:x}")}, camera {aim}, pending {(s.Pending != 0 ? "yes" : "no")}; {s.Cycles} cycle(s), {s.Clicks} click-lock(s) ({s.PartyLocks} party), {s.AttackKeys} attack-key(s), {s.AutoRetargets} auto-retarget(s), {s.Clears} clear(s), {s.Drops} dropped off-screen, {s.OutOfCombatDrops} cleared out of combat, {s.QueueCancels} queue cancel(s); fired {s.LockFires} at the lock, {s.CursorFires} at the cursor, {s.ReleaseFires} on release");
    }
}
