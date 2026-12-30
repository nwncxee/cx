using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>
/// NUI speed-ups: thin facade backed by <c>cx_host::services::nui_widget</c>.
/// Arms all other <c>Nui*</c> services and exports <see cref="Activity"/> and <see cref="Status"/>.
/// </summary>
public sealed unsafe class NuiService : IExtenderService
{
    private sealed class ServiceState { public ExtenderLog? Log; }
    private static readonly ServiceState _s = new();

    /// <summary>What NUI is doing, for readers outside this folder.</summary>
    internal sealed class ActivityState
    {
        /// <summary>Widget draws since boot; it stops rising when no NUI window is open.</summary>
        public long Drawn
        {
            get
            {
                RustHost.NuiWidgetActivity(out long d, out _);
                return d;
            }
        }

        /// <summary>True once the widget hook is in, so <see cref="Drawn"/> means something.</summary>
        public bool Counting
        {
            get
            {
                RustHost.NuiWidgetActivity(out _, out bool c);
                return c;
            }
        }
    }

    internal static readonly ActivityState Activity = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        UiCategory.Declare();
        _ = (NuiKnobs.Enabled, NuiKnobs.Cull, NuiKnobs.Loader);
        NuiKnobs.G.Status = Status;
        SelfCheckGuard.Run("NuiService", log, () =>
        {
            NuiItemIcons.SelfCheck(log);
            NuiModelView.SelfCheck(log);
            NuiModelDoll.SelfCheck(log);
            StandinRect.SelfCheck(log);
            NuiModelGear.SelfCheck(log);
            NuiModelParts.SelfCheck(log);
            NuiModelTarget.SelfCheck(log);
            NuiModelGuard.SelfCheck(log);
            NuiModelBounds.SelfCheck(log);
            NuiModelPose.SelfCheck(log);
            NuiModelFrame.SelfCheck(log);
            NuiModelFace.SelfCheck(log);
            NuiModelVfx.SelfCheck(log);
            ImageNames.SelfCheck(log);
            NuiModelLook.SelfCheck(log);
            NuiScrollbars.SelfCheck(log);
            NuiSolver.SelfCheck(log);
            NuiScrollbarHide.SelfCheck(log);
            NuiLayoutErrors.SelfCheck(log);
            NuiColorTokensApprovedExamples.Run(log);
            NuiColorTokensRegressions.Run(log);
            NuiHitTest.SelfCheck(log);
            NuiWindowLock.SelfCheck(log);
            NuiHapticsService.SelfCheck(log);
            NuiJsonRead.SelfCheck(log);
            CxTranslate.SelfCheck(log);
        });
        NuiItemIcons.Init(log, hooks);
        NuiModelView.Init(log, hooks);
        NuiScrollbars.Init(log, hooks);
        NuiScrollbarHide.Init(log, hooks);
        NuiSolver.Init(log, hooks);
        NuiLayoutErrors.Init(log, hooks);
        NuiColorHooks.Init(log, hooks);
        CxWindows.Init(log, hooks);
        NuiHitTest.Init(log, hooks);
        NuiWindowPlace.Init(log, hooks);
        NuiWindowLock.Init(log, hooks);
        NuiHapticsService.Init(log, hooks);
        RustHost.NuiWidgetInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(_s.Log, msg);
    }

    /// <summary>Bare <c>/nui</c>: how much the cull saved since the last ask.</summary>
    private static string Status()
    {
        RustHost.NuiWidgetStatus(out bool hooked, out long skipped, out long seen);
        string s = !hooked
            ? "Off-screen skip is not hooked (see cx.log)."
            : $"Skipped {skipped:N0} of {seen:N0} widget draws since the last /nui.";
        RustHost.NuiHydrationStatus(out int hydActive, out ulong hydHeld, out ulong hydOverlay);
        string hyd = hydHeld > 0 || hydOverlay > 0 || hydActive > 0
            ? $" Window loader: {hydHeld:N0} held, {hydOverlay:N0} showed overlay ({hydActive} loading)."
            : "";
        return s + " " + NuiSolver.Status() + " " + NuiLayoutErrors.Status() + " " + NuiHitTest.Status() + hyd;
    }
}
