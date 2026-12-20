using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.ActionQueue;
using CX.Services.Effects;
using CX.Services.NuiItems;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>
/// Managed shell for the Rust Multi-Source Mod &amp; Asset Manager (<c>cx_host::services::workshop</c>):
/// wires <see cref="WorkshopKnobs"/>, hosts the <see cref="WorkshopWindow"/> RimWorld-style Mod Manager
/// in <see cref="UiHost"/>, registers the <c>/mods</c> command, polls Dev hot-reload events and
/// dispatches Alloy/engine cache invalidations, runs background Steam Web API metadata fetches, clears
/// <see cref="ResLocate"/> cached paths on reload, and provides an off-device <see cref="SelfCheck"/> suite.
/// </summary>
public sealed unsafe partial class WorkshopService : IExtenderService
{
    private const string FaceOwner = "workshop";
    private const string ToastFaceOwner = "workshop-toast";
    private const int MaxHotReloadChunks = 64;
    private const int RefreshAllEngineTexThreshold = 256;

    private sealed class WorkshopState
    {
        public ExtenderLog? Log;
        public readonly object UiGate = new();
        public readonly object SnapshotGate = new();
        public readonly WorkshopWindow Win = new();
        public readonly WorkshopMetadataFetcher Fetcher = new();
        public Window? HostWin;
        public Window? ModsIconWin;
        public Window? ToastWin;
        public VertexBatch? Batch;
        public VertexBatch? IconBatch;
        public VertexBatch? ToastBatch;
        public readonly MenuModsIcon ModsIcon = new();
        public readonly Tooltip ModsIconTip = new();
        public readonly ThemedSkin ModsIconTipSkin = new();
        public readonly ThemedSkin ToastSkin = new();
        public WorkshopSnapshotData? CachedSnapshot;
        public int SnapshotWantedGen = 1;
        public int SnapshotBuiltGen;
        public volatile bool WinRelayoutDirty = true;
        public volatile bool PendingApply;
        public bool AutoFetchStarted;
        public volatile bool OpenWanted;
        public float FacePx, SmallPx, IconFacePx, ToastBodyPx, ToastSmallPx;
        public int Epoch = -1, IconEpoch = -1, ToastEpoch = -1;
        public GlyphAtlas? BodyFace, SmallFace, IconFace, ToastBodyFace, ToastSmallFace;
        public long IconLastTick;
        public int IconPressedBtn;
        public int ToastPressedBtn;
        public int LastShaderReloadGen;
        public int ShaderRetryCount;
        public long ShaderRetryNextTick;
        public bool WasInModule, WasAtMenu;
        public bool EngineTexRefreshAllPending;
        public byte PendingVanillaPaletteMask;
        public readonly HashSet<string> PendingEngineTex = new(StringComparer.OrdinalIgnoreCase);
        public readonly byte[] HotReloadScratch = new byte[128 * 1024];
        public readonly List<HotReloadItem> ReloadBatch = new(64);
        public readonly HashSet<string> ReloadTex = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadMtr = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadShd = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadMdl = new(StringComparer.OrdinalIgnoreCase);
        public readonly object WatchGate = new();
        public System.Threading.Thread? WatchThread;
        public volatile bool StopWatch;
    }

    private static readonly WorkshopState _s = new();

    private static bool Visible => GameGate.InGame || GameGate.AtMainMenu || GameGate.OptionsOpen;
    private static bool ToastsVisible => Visible && !MovieService.OnScreen && !LoadScreen.PanelUp;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = WorkshopKnobs.G;
        WorkshopKnobs.G.Status = RustHost.WorkshopReportText;
        KnobSurface.Note(RustHost.WorkshopStatusLine);

        _s.Win.Log = log;
        _s.Win.SnapshotProvider = GetSnapshot;
        _s.Win.ReportProvider = RustHost.WorkshopReportText;
        _s.Win.FetchStatusProvider = _s.Fetcher.SnapshotStatus;
        _s.Win.OnToggleModUid = static (tier, uid, enabled) =>
        {
            if (RustHost.WorkshopSetModEnabledUid(tier, uid, enabled))
                MarkSnapshotDirty();
        };
        _s.Win.OnActivateModUidAt = static (tier, uid, targetIdx) =>
        {
            if (RustHost.WorkshopActivateModUidAt(tier, uid, targetIdx))
                MarkSnapshotDirty();
        };
        _s.Win.OnSetTitleUid = static (uid, title) =>
        {
            if (RustHost.WorkshopSetModTitleUid(uid, title))
                MarkSnapshotDirty();
        };
        _s.Win.OnSetTierAllEnabled = static (tier, enabled) =>
        {
            if (RustHost.WorkshopSetTierAllEnabled(tier, enabled))
                MarkSnapshotDirty();
        };
        _s.Win.OnSetPriority = static prio => WorkshopKnobs.Priority.Set(prio);
        _s.Win.OnSetDevPriority = static prio => WorkshopKnobs.DevPriority.Set(prio);
        _s.Win.OnResetTierOrder = static tier =>
        {
            if (RustHost.WorkshopResetTierOrder(tier))
                MarkSnapshotDirty();
        };
        _s.Win.OnAutoSortTier = static tier =>
        {
            if (RustHost.WorkshopAutoSortTier(tier, out string note))
                MarkSnapshotDirty();
            if (!string.IsNullOrEmpty(note))
                HudToast.Push("Auto-Sort Complete", note, ToastKind.Info);
        };
        _s.Win.OnSetDevMasterOff = static off =>
        {
            if (RustHost.WorkshopSetDevMasterOff(off))
                MarkSnapshotDirty();
            HudToast.Push(
                off ? "Dev Tier Paused" : "Dev Tier Enabled",
                off ? "All Dev packages muted (order preserved)" : "Development packages re-enabled",
                off ? ToastKind.Warn : ToastKind.Success);
        };
        _s.Win.OnCreateManifest = static uid =>
        {
            if (RustHost.WorkshopCreateManifestUid(uid))
            {
                MarkSnapshotDirty();
                HudToast.Push("Manifest Created", "Starter cx-mod.toml written for " + uid, ToastKind.Success);
                return true;
            }
            HudToast.Push("Manifest Failed", "Could not write cx-mod.toml for " + uid, ToastKind.Warn);
            return false;
        };
        _s.Win.OnSelectProfile = static name =>
        {
            if (RustHost.WorkshopSelectProfile(name))
            {
                MarkSnapshotDirty();
                HudToast.Push("Profile Switched", "Active profile: " + name, ToastKind.Info);
            }
        };
        _s.Win.OnCreateProfile = static (name, clone) =>
        {
            if (RustHost.WorkshopCreateProfile(name, clone))
            {
                MarkSnapshotDirty();
                HudToast.Push("Profile Created", name, ToastKind.Success);
                return true;
            }
            HudToast.Push("Profile Failed", "Could not create profile: " + name, ToastKind.Warn);
            return false;
        };
        _s.Win.OnDeleteProfile = static name =>
        {
            if (RustHost.WorkshopDeleteProfile(name))
            {
                MarkSnapshotDirty();
                HudToast.Push("Profile Deleted", name, ToastKind.Info);
            }
        };
        _s.Win.OnExportProfile = RustHost.WorkshopExportProfile;
        _s.Win.OnImportProfile = static code =>
        {
            bool ok = RustHost.WorkshopImportProfile(code, out string msg);
            if (ok) MarkSnapshotDirty();
            if (!string.IsNullOrEmpty(msg))
                HudToast.Push(ok ? "Profile Imported" : "Import Failed", msg, ok ? ToastKind.Success : ToastKind.Warn);
            return ok;
        };
        _s.Win.OnReadClipboard = ReadClipboardText;
        _s.Win.OnAddLink = static (tier, path) =>
        {
            if (RustHost.WorkshopAddLink(tier, path))
            {
                MarkSnapshotDirty();
                HudToast.Push("Folder Linked", path, ToastKind.Success);
                return true;
            }
            HudToast.Push("Link Failed", "Check folder exists: " + path, ToastKind.Warn);
            return false;
        };
        _s.Win.OnRemoveLink = static uid =>
        {
            if (RustHost.WorkshopRemoveLink(uid))
            {
                MarkSnapshotDirty();
                HudToast.Push("Folder Unlinked", uid, ToastKind.Info);
            }
        };
        _s.Win.OnSetHotReload = static on => WorkshopKnobs.DevWatch.Set(on);
        _s.Win.OnForceDevReload = static () =>
        {
            byte rc = RustHost.WorkshopForceDevReload();
            MarkSnapshotDirty();
            if (rc == 1)
                HudToast.Push("Dev Reload Triggered", "Scanning & refreshing Dev packages", ToastKind.Info);
        };
        _s.Win.OnAddSeparator = static (tier, title, color) =>
        {
            int at = 0;
            string sepUid = RustHost.WorkshopAddSeparator(tier, title, color, at);
            if (!string.IsNullOrEmpty(sepUid))
            {
                MarkSnapshotDirty();
                HudToast.Push("Separator Created", title, ToastKind.Success);
            }
        };
        _s.Win.OnRemoveSeparator = static (tier, uid) =>
        {
            if (RustHost.WorkshopRemoveSeparator(tier, uid))
            {
                MarkSnapshotDirty();
                HudToast.Push("Separator Removed", "Contained mods remain active", ToastKind.Info);
            }
        };
        _s.Win.OnSetSeparatorCollapsed = static (_, uid, collapsed) =>
        {
            if (RustHost.WorkshopSetSeparatorCollapsed(uid, collapsed))
                MarkSnapshotDirty();
        };
        _s.Win.OnSetSeparatorColor = static (_, uid, color) =>
        {
            if (RustHost.WorkshopSetSeparatorColor(uid, color))
                MarkSnapshotDirty();
        };
        _s.Win.OnDisableModsBatch = static (tier, uids) =>
        {
            int count = 0;
            foreach (string u in uids)
            {
                if (RustHost.WorkshopSetModEnabledUid(tier, u, false))
                    count++;
            }
            if (count > 0)
            {
                MarkSnapshotDirty();
                HudToast.Push("Section Disabled", $"Deactivated {count} package(s)", ToastKind.Info);
            }
        };
        _s.Win.OnSetFilePin = static (tier, bucket, file, target) =>
        {
            if (!RustHost.WorkshopSetFilePin(tier, bucket, file, target)) return;
            MarkSnapshotDirty();
            HudToast.Push(
                "File Pin Set",
                tier == 1 ? $"{file} pinned (applying live)" : $"{file} pinned — click Apply & Refresh",
                ToastKind.Info);
        };
        _s.Win.OnClearFilePin = static (tier, bucket, file) =>
        {
            if (!RustHost.WorkshopClearFilePin(tier, bucket, file)) return;
            MarkSnapshotDirty();
            HudToast.Push("File Pin Cleared", $"{file} returned to load order", ToastKind.Info);
        };
        _s.Win.OnClearAllFilePins = static () =>
        {
            if (!RustHost.WorkshopClearAllFilePins()) return;
            MarkSnapshotDirty();
            HudToast.Push("All File Pins Cleared", "All overlaps returned to load order", ToastKind.Info);
        };
        _s.Win.OnTestToast = static () =>
            HudToast.Push("HUD Toast Ready", "Live reloads, shader errors & mod actions appear here", ToastKind.Success);
        _s.Win.OnMoved = static (x, y) => WorkshopKnobs.Placement.SavePosition(x, y, _s.Win.W, _s.Win.H, TextRig.ViewportW, TextRig.ViewportH);
        _s.Win.OnRefresh = RefreshNow;
        _s.Win.OnFetchMetadata = static () => StartMetadataFetch(includeCached: true);
        _s.Win.OnCopyText = static text =>
        {
            if (!string.IsNullOrEmpty(text))
                SelectableText.Copy(text);
        };

        CommandRegistry.Global.Register(
            "/mods",
            "Open Mod & Asset Manager (subcommands: dev [on|off], reload, refresh, profile <name>, status)",
            HandleModsCommand,
            exempt: false);

        PushConfig();
        string cfgDir = EngineLink.InClient() ? (Path.GetDirectoryName(Settings.Path) ?? "") : "";
        _ = RustHost.WorkshopInit(hooks, cfgDir, (nint)(delegate* unmanaged[Cdecl]<void>)&OnReload);
        _s.HostWin = NewWindow();
        _s.ModsIconWin = NewModsIconWindow();
        _s.ToastWin = NewToastWindow();
        // Read without the UI gate: another window's press asks it, and a stale float only shifts that one snap.
        _s.Win.Frame.RegisterSnapTarget(WindowSnap.Order.Workshop, static () => _s.Win.Open && Visible);
        AlloyRenderer.OnPassShaderFallback = static pass =>
        {
            if (WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevReloadToast.V)
                HudToast.Push("Shader Fallback", $"{pass} fell back to embedded shader — check cx.log", ToastKind.Warn, 6.0);
        };
        KnobPanelService.SetOpenHooks(
            beforeOpen: static () =>
            {
                _s.OpenWanted = false;
                _s.ModsIcon.Hovered = false;
                _s.ModsIconTip.Cut();
                Close();
            },
            afterOpen: static () =>
            {
                if (_s.ToastWin != null) UiHost.BringToFront(_s.ToastWin);
            });
        FrameRegistry.Global.Register(FramePhase.Start, 5, PollHotReloadOnMain, "Workshop.hotReload", log);
        if (EngineLink.InClient())
            EnsureWatchThreadState();
    }

    private static string? HandleModsCommand(string args)
        => HandleModsCommand(args, WorkshopKnobs.Enabled.Boot);

    internal static string? HandleModsCommand(string args, bool enabledBoot)
    {
        if (string.IsNullOrEmpty(args))
        {
            OpenManager();
            return null;
        }
        if (args == "dev" || args == "dev toggle")
        {
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            bool next = !GetSnapshot().DevMasterOff;
            if (RustHost.WorkshopSetDevMasterOff(next))
                MarkSnapshotDirty();
            return next ? "Mods: ALL DEV OFF" : "Mods: Dev packages re-enabled";
        }
        if (args == "dev off")
        {
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            if (RustHost.WorkshopSetDevMasterOff(true))
                MarkSnapshotDirty();
            return "Mods: ALL DEV OFF";
        }
        if (args == "dev on")
        {
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            if (RustHost.WorkshopSetDevMasterOff(false))
                MarkSnapshotDirty();
            return "Mods: Dev packages re-enabled";
        }
        if (args == "reload" || args == "dev reload")
        {
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            byte rc = RustHost.WorkshopForceDevReload();
            MarkSnapshotDirty();
            return rc == 1 ? "Mods: Dev packages reloaded live" : "Mods: Mod Manager is disabled";
        }
        if (args == "refresh")
        {
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            return RefreshNowCore() == 0 ? "Mods: Mod Manager is disabled" : "Mods: refresh requested";
        }
        if (args.StartsWith("profile ", StringComparison.Ordinal))
        {
            string target = args.Substring(8).Trim();
            if (target.Length == 0)
                return "Usage: /mods profile <name>";
            if (!enabledBoot) return "Mods: Mod Manager is disabled";
            foreach (string prof in GetSnapshot().Profiles)
            {
                if (string.Equals(prof, target, StringComparison.OrdinalIgnoreCase))
                {
                    target = prof;
                    break;
                }
            }
            if (RustHost.WorkshopSelectProfile(target))
            {
                MarkSnapshotDirty();
                return "Mods: switched profile -> " + target;
            }
            return "Mods: profile not found: " + target;
        }
        if (args == "status")
            return RustHost.WorkshopStatusLine();

        return "Usage: /mods [dev [on|off]|reload|refresh|profile <name>|status]";
    }

    private static void EnsureWatchThreadState()
    {
        bool want = EngineLink.InClient() && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V;
        lock (_s.WatchGate)
        {
            if (want)
            {
                _s.StopWatch = false;
                if (_s.WatchThread != null) return;
                var t = new Thread(WatchLoop)
                {
                    IsBackground = true,
                    Name = "cx-mod-watch",
                };
                _s.WatchThread = t;
                t.Start();
            }
            else
            {
                _s.StopWatch = true;
            }
        }
    }

    private static void WatchLoop()
    {
        bool faulted = false;
        try
        {
            while (!_s.StopWatch && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V)
            {
                byte rc = 2;
                try
                {
                    rc = RustHost.WorkshopPollDevWatchEx();
                }
                catch (Exception ex)
                {
                    try { _s.Log?.Info($"WorkshopService: dev watchdog error: {ex.Message}"); } catch { }
                }
                if (rc == 2 && !_s.StopWatch && WorkshopKnobs.DevWatch.V)
                    BlockingWait.Sleep(250, "dev mod hot-reload fallback");
            }
        }
        catch (Exception ex)
        {
            faulted = true;
            try { _s.Log?.Info($"WorkshopService: dev watch loop faulted: {ex.Message}"); } catch { }
        }
        finally
        {
            lock (_s.WatchGate)
            {
                if (ReferenceEquals(_s.WatchThread, Thread.CurrentThread))
                    _s.WatchThread = null;
                if (!faulted && !_s.StopWatch && EngineLink.InClient() && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V
                    && _s.WatchThread == null)
                {
                    try
                    {
                        var t = new Thread(WatchLoop)
                        {
                            IsBackground = true,
                            Name = "cx-mod-watch",
                        };
                        _s.WatchThread = t;
                        t.Start();
                    }
                    catch (Exception ex)
                    {
                        _s.WatchThread = null;
                        try { _s.Log?.Info($"WorkshopService: dev watch respawn failed: {ex.Message}"); } catch { }
                    }
                }
            }
        }
    }

    private static string ReadClipboardText()
    {
        if (EngineFn.SdlGetClipboardText == null) return "";
        IntPtr p = EngineFn.SdlGetClipboardText();
        if (p == IntPtr.Zero) return "";
        string text = Marshal.PtrToStringUTF8(p) ?? "";
        if (EngineFn.SdlFree != null) EngineFn.SdlFree(p);
        return text;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnReload()
    {
        try
        {
            ResLocate.ClearPaths();
            MarkSnapshotDirty();
        }
        catch (Exception ex)
        {
            try { _s.Log?.Info($"WorkshopService: OnReload failed: {ex.Message}"); } catch { }
        }
    }

    private static void MarkSnapshotDirty() => Interlocked.Increment(ref _s.SnapshotWantedGen);

    private static bool IsSnapshotDirty()
        => _s.CachedSnapshot == null || Volatile.Read(ref _s.SnapshotWantedGen) != Volatile.Read(ref _s.SnapshotBuiltGen);

    internal static void PushConfig()
    {
        RustHost.WorkshopConfigureExt(
            WorkshopKnobs.Enabled.Boot,
            WorkshopKnobs.Priority.V,
            WorkshopKnobs.DevPriority.V,
            WorkshopKnobs.Recursive.V,
            WorkshopKnobs.DevWatch.V,
            WorkshopKnobs.Path.Boot);
        MarkSnapshotDirty();
        EnsureWatchThreadState();
    }

    internal static void OpenManager()
    {
        MarkSnapshotDirty();
        _s.OpenWanted = true;
    }

    internal static void RefreshNow() => _ = RefreshNowCore();

    private static byte RefreshNowCore()
    {
        byte rc = RustHost.WorkshopRequestReload();
        MarkSnapshotDirty();
        if (rc == 0)
            HudToast.Push("Mod Manager Disabled", "Enable it in Settings and restart to mount mods", ToastKind.Warn);
        else if (rc == 1)
            HudToast.Push("Mod Refresh Requested", "Rescanning all mod sources & visual caches", ToastKind.Info);
        return rc;
    }

    private static void StartMetadataFetch(bool includeCached, bool isAuto = false)
    {
        if (!WorkshopKnobs.Enabled.Boot)
        {
            if (!isAuto)
                HudToast.Push("Mod Manager Disabled", "Enable it in Settings and restart to fetch Steam metadata", ToastKind.Warn);
            return;
        }
        _s.Fetcher.Start(includeCached, _s.Log, (updated, statusMsg) =>
        {
            MarkSnapshotDirty();
            if (updated > 0)
                HudToast.Push("Steam Metadata Updated", statusMsg, ToastKind.Info);
            else if (!isAuto)
                HudToast.Push("Steam Metadata", statusMsg,
                    statusMsg.Contains("failed", StringComparison.OrdinalIgnoreCase)
                    || statusMsg.Contains("unavailable", StringComparison.OrdinalIgnoreCase)
                        ? ToastKind.Warn : ToastKind.Info);
        });
    }

    internal static void OnMetadataKnobChanged()
    {
        if (EngineLink.InClient() && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.Metadata.V && !_s.AutoFetchStarted)
        {
            _s.AutoFetchStarted = true;
            StartMetadataFetch(includeCached: false, isAuto: true);
        }
    }

    private static WorkshopSnapshotData GetSnapshot()
    {
        lock (_s.SnapshotGate)
        {
            int want = Volatile.Read(ref _s.SnapshotWantedGen);
            if (_s.CachedSnapshot == null || _s.SnapshotBuiltGen != want)
            {
                WorkshopSnapshotData snap = RustHost.WorkshopSnapshot();
                _s.CachedSnapshot = snap;
                _s.PendingApply = snap.PendingApply;
                _s.SnapshotBuiltGen = want;
                _s.WinRelayoutDirty = true;
            }
            return _s.CachedSnapshot;
        }
    }

    private static Window NewWindow()
    {
        Window w = null!;
        w = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.AboveNui,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            AboveScreenFade = true,
            DrawContent = Draw,
            OnMouseButton = (down, button, x, y) => OnMouseButton(w, down, button, x, y),
            OnMouseMotion = (x, y) => OnMouseMotion(w, x, y),
            OnMouseWheel = dy =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.MouseWheel(dy);
            },
            OnKey = (sdlKey, sdlMods) => OnKey(w, sdlKey, sdlMods),
            OnText = payload => OnText(payload),
            HitTestOverride = (px, py) =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.Contains(px, py);
            },
            EscArea = () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible ? (_s.Win.X, _s.Win.Y, _s.Win.W, _s.Win.H) : null;
            },
            PopupOpen = () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && (_s.Win.Dragging || _s.Win.ProfileDrop.Open || _s.Win.ConflictDrop.Open || _s.Win.Tip.Alpha > 0f);
            },
            OnFocusLost = static () =>
            {
                lock (_s.UiGate) _s.Win.FocusLost();
            },
        };
        return w;
    }

    private static bool ModsIconInteractive()
    {
        bool winOpen;
        lock (_s.UiGate) winOpen = _s.Win.Open;
        return UiHostService.GearVisible && !winOpen && !KnobPanelService.IsOpen;
    }

    private static Window NewModsIconWindow() => new(0, 0, 0, 0)
    {
        Focusable = false,
        AboveScreenFade = true,
        DrawContent = DrawModsIcon,
        OnMouseButton = OnModsIconButton,
        OnMouseMotion = OnModsIconMotion,
        HitTestOverride = static (px, py) => ModsIconInteractive() && _s.ModsIcon.Contains(px, py),
        PopupOpen = static () => _s.ModsIconTip.Alpha > 0f,
        OnFocusLost = static () => _s.IconPressedBtn = 0,
    };

    private static Window NewToastWindow() => new(0, 0, 0, 0)
    {
        Layer = UiLayer.Popup,
        Focusable = false,
        CapturesPointer = true,
        HitTestOverride = static (px, py) => ToastsVisible && HudToast.Contains(px, py),
        OnMouseButton = OnToastButton,
        OnMouseMotion = OnToastMotion,
        DrawContent = DrawToasts,
        OnFocusLost = static () => _s.ToastPressedBtn = 0,
    };

    private static bool OnModsIconButton(bool down, int button, int x, int y)
    {
        if (!down)
        {
            if (_s.IconPressedBtn == 0 || button != _s.IconPressedBtn) return false;
            _s.IconPressedBtn = 0;
            bool openOrWanted;
            lock (_s.UiGate) openOrWanted = _s.Win.Open || _s.OpenWanted;
            if (button == 1 && GameGate.OptionsOpen && openOrWanted && UiHostService.GearVisible && _s.ModsIcon.Contains(x, y))
                UiHostService.ResumeFromOptions();
            return true;
        }
        if (!ModsIconInteractive() || !_s.ModsIcon.Contains(x, y))
        {
            _s.IconPressedBtn = 0;
            return false;
        }
        _s.IconPressedBtn = button;
        if (button == 1)
            OpenManager();
        return true;
    }

    private static bool OnModsIconMotion(int x, int y)
    {
        _s.ModsIcon.Hovered = ModsIconInteractive() && _s.ModsIcon.Contains(x, y);
        return false;
    }

    private static bool OnToastButton(bool down, int button, int x, int y)
    {
        if (!down)
        {
            if (_s.ToastPressedBtn != 0 && button == _s.ToastPressedBtn)
            {
                _s.ToastPressedBtn = 0;
                return true;
            }
            return false;
        }
        if (!ToastsVisible || !HudToast.Contains(x, y))
        {
            _s.ToastPressedBtn = 0;
            return false;
        }
        _s.ToastPressedBtn = button;
        if ((button == 1 || button == 3) && HudToast.DismissAt(x, y))
            UiSound.PlayButton();
        return true;
    }

    private static bool OnToastMotion(int x, int y)
    {
        if (!ToastsVisible)
        {
            HudToast.HoverAt(float.MinValue, float.MinValue);
            return false;
        }
        HudToast.HoverAt(x, y);
        return false;
    }

    private static void DrawModsIcon()
    {
        long now = Stopwatch.GetTimestamp();
        float dt = _s.IconLastTick == 0 ? 0f : (now - _s.IconLastTick) / (float)Stopwatch.Frequency;
        _s.IconLastTick = now;

        if (!UiHostService.GearVisible)
        {
            _s.ModsIcon.Hovered = false;
            _s.ModsIcon.Bright = 0f;
            _s.ModsIconTip.Cut();
            return;
        }
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        float px = MenuGear.FaceFor(Metrics.GameUiScale);
        if (px != _s.IconFacePx || _s.IconEpoch != TextRig.AtlasEpoch)
        {
            _s.IconFace = TextRig.BakedIconFace(px) ?? TextRig.IconFace(px);
            _s.IconFacePx = px;
            _s.IconEpoch = TextRig.AtlasEpoch;
        }
        if (_s.IconFace == null || !_s.IconFace.TryGet(MenuModsIcon.Codepoint, out Glyph g) || g.W <= 0f) return;

        (float gx, float gy, float gw, float gh) = UiHostService.GearRect;
        _s.ModsIcon.PlaceBeside(gx, gy, gw, gh, Metrics.GameUiScale, in g, TextRig.ViewportW);
        if (!ModsIconInteractive())
        {
            _s.ModsIcon.Hovered = false;
            _s.ModsIconTip.Cut();
        }
        if (_s.ModsIconWin != null)
        {
            _s.ModsIconWin.X = _s.ModsIcon.X;
            _s.ModsIconWin.Y = _s.ModsIcon.Y;
            _s.ModsIconWin.W = _s.ModsIcon.W;
            _s.ModsIconWin.H = _s.ModsIcon.H;
        }
        _s.ModsIcon.Tick(dt);

        _ = _s.IconFace.TryGet(MenuGear.DiscCodepoint, out Glyph disc);
        bool pending = _s.PendingApply;
        string tipText = pending ? "Mod Manager (pending changes)" : "Mod Manager";

        Skin? tipSkin = _s.ModsIconTipSkin.Begin(_s.Log);
        VertexBatch b = _s.IconBatch ??= new VertexBatch(_s.IconFace.SolidU, _s.IconFace.SolidV);
        b.Reset(_s.IconFace.SolidU, _s.IconFace.SolidV);
        _s.ModsIcon.Emit(b, in g, in disc, TextRig.Atlas, TextRig.ViewportW, TextRig.ViewportH, pending, tipText, _s.ModsIconTip, tipSkin);
        tipSkin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void DrawToasts()
    {
        if (!ToastsVisible || !HudToast.HasActive) return;
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        int vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280;
        int vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720;
        _s.Win.FitFacePx(vw, vh, Metrics.GameUiScale, out float wantBody, out float wantSmall);
        if (wantBody != _s.ToastBodyPx || wantSmall != _s.ToastSmallPx || _s.ToastEpoch != TextRig.AtlasEpoch)
        {
            if (_s.ToastBodyPx > 0f && _s.ToastBodyPx != wantBody && _s.ToastBodyPx != wantSmall)
                TextRig.ReleaseFace(_s.ToastBodyPx, ToastFaceOwner);
            if (_s.ToastSmallPx > 0f && _s.ToastSmallPx != _s.ToastBodyPx && _s.ToastSmallPx != wantBody && _s.ToastSmallPx != wantSmall)
                TextRig.ReleaseFace(_s.ToastSmallPx, ToastFaceOwner);
            _s.ToastBodyPx = wantBody;
            _s.ToastSmallPx = wantSmall;
            TextRig.FacePair(wantBody, wantSmall, ToastFaceOwner, out GlyphAtlas? bodyFace, out GlyphAtlas? smallFace, out int toastEpoch);
            _s.ToastBodyFace = bodyFace;
            _s.ToastSmallFace = smallFace;
            _s.ToastEpoch = toastEpoch;
        }
        GlyphAtlas? body = _s.ToastBodyFace ?? TextRig.Atlas;
        if (body == null) return;
        GlyphAtlas small = _s.ToastSmallFace ?? body;
        Skin? skin = _s.ToastSkin.Begin(_s.Log);
        VertexBatch b = _s.ToastBatch ??= new VertexBatch(body.SolidU, body.SolidV);
        b.Reset(body.SolidU, body.SolidV);
        HudToast.Emit(b, body, small, vw, vh, Metrics.GameUiScale, skin);
        skin?.Flush();
        if (b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void OpenNow()
    {
        Window? w = _s.HostWin;
        if (w == null) return;
        if (KnobPanelService.IsOpen) KnobPanelService.Close();
        _s.ModsIcon.Hovered = false;
        _s.ModsIconTip.Cut();
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
        float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        _ = GetSnapshot();
        lock (_s.UiGate)
        {
            RequestFaces(vw, vh);
            _s.WinRelayoutDirty = false;
            if (!_s.Win.Open)
            {
                float? savedX = WorkshopKnobs.Placement.IsPlaced ? WorkshopKnobs.Placement.X.V : null;
                float? savedY = WorkshopKnobs.Placement.IsPlaced ? WorkshopKnobs.Placement.Y.V : null;
                _s.Win.OpenAt(vw, vh, _s.FacePx, _s.BodyFace, _s.SmallFace, savedX, savedY);
                if (WorkshopKnobs.Placement.IsPlaced)
                {
                    WorkshopKnobs.Placement.EnsureAnchored((int)vw, (int)vh, _s.Win.W, _s.Win.H);
                    WorkshopKnobs.Placement.ResolvePosition((int)vw, (int)vh, _s.Win.W, _s.Win.H,
                        _s.Win.X, _s.Win.Y, out float rx, out float ry);
                    _s.Win.X = rx;
                    _s.Win.Y = ry;
                    _s.Win.Rebase(vw, vh, _s.FacePx, _s.BodyFace, _s.SmallFace);
                }
            }
            else
                _s.Win.Relayout();
            SyncRect(w);
            SyncKeyboardLocked(w);
        }
        UiHost.BringToFront(w);
        if (_s.ToastWin != null) UiHost.BringToFront(_s.ToastWin);
    }

    private static void Close()
    {
        Window? w = _s.HostWin;
        lock (_s.UiGate)
        {
            _s.Win.Close();
            if (w != null)
            {
                w.SuppressChords = false;
                if (w.WantsKeyboard) UiHost.RequestKeyboard(w, false);
            }
        }
    }

    private static void RequestFaces(float vpW, float vpH)
    {
        _s.Win.FitFacePx(vpW, vpH, Metrics.GameUiScale * WorkshopKnobs.Scale.V, out float bodyPx, out float smallPx);
        if (_s.FacePx > 0f && _s.FacePx != bodyPx && _s.FacePx != smallPx)
            TextRig.ReleaseFace(_s.FacePx, FaceOwner);
        if (_s.SmallPx > 0f && _s.SmallPx != _s.FacePx && _s.SmallPx != bodyPx && _s.SmallPx != smallPx)
            TextRig.ReleaseFace(_s.SmallPx, FaceOwner);
        _s.FacePx = bodyPx;
        _s.SmallPx = smallPx;
        TextRig.FacePair(_s.FacePx, _s.SmallPx, FaceOwner, out GlyphAtlas? body, out GlyphAtlas? small, out int epoch);
        _s.BodyFace = body;
        _s.SmallFace = small;
        _s.Epoch = epoch;
    }

    private static void SyncRect(Window? w)
    {
        if (w == null) return;
        w.X = _s.Win.X;
        w.Y = _s.Win.Y;
        w.W = _s.Win.W;
        w.H = _s.Win.H;
    }

    private static void SyncKeyboardLocked(Window? w)
    {
        if (w == null || !_s.Win.Open) return;
        w.SuppressChords = true;
        if (!w.WantsKeyboard) UiHost.RequestKeyboard(w, true);
    }

    private static void Refit()
    {
        int vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            float vw = vpW > 0 ? vpW : _s.Win.VpW;
            float vh = vpH > 0 ? vpH : _s.Win.VpH;
            _s.Win.FitFacePx(vw, vh, Metrics.GameUiScale * WorkshopKnobs.Scale.V, out float wantBody, out float wantSmall);
            bool face = wantBody != _s.FacePx || wantSmall != _s.SmallPx;
            bool vp = vpW > 0 && (vpW != (int)_s.Win.VpW || vpH != (int)_s.Win.VpH);
            if (!face && !vp) return;
            if (face) RequestFaces(vw, vh);
            if (vp && WorkshopKnobs.Placement.IsPlaced && !_s.Win.Moving)
            {
                WorkshopKnobs.Placement.EnsureAnchored((int)vw, (int)vh, _s.Win.W, _s.Win.H);
                WorkshopKnobs.Placement.ResolvePosition((int)vw, (int)vh, _s.Win.W, _s.Win.H,
                    _s.Win.X, _s.Win.Y, out float rx, out float ry);
                _s.Win.X = rx;
                _s.Win.Y = ry;
            }
            _s.Win.Rebase(vw, vh, _s.FacePx, _s.BodyFace, _s.SmallFace);
            SyncRect(_s.HostWin);
        }
    }

    private static bool OnMouseButton(Window w, bool down, int button, int x, int y)
    {
        if (button != 1)
        {
            lock (_s.UiGate) return _s.Win.Open && Visible;
        }
        if (!down)
        {
            lock (_s.UiGate) return _s.Win.MouseUp();
        }
        Refit();
        bool stillOpen;
        bool textEditing = false;
        bool moving = false;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            if (!_s.Win.MouseDown(x, y, UiHost.Clicks)) return false;
            stillOpen = _s.Win.Open;
            if (stillOpen)
            {
                textEditing = _s.Win.TextEditing;
                moving = _s.Win.Moving;
                SyncRect(w);
                SyncKeyboardLocked(w);
            }
            else
            {
                w.SuppressChords = false;
                if (w.WantsKeyboard) UiHost.RequestKeyboard(w, false);
            }
        }
        if (stillOpen && textEditing && EngineFn.SdlStartTextInput != null)
            EngineFn.SdlStartTextInput();
        // A header press starts a move: gather the other windows' rects outside the UI gate, since their sources
        // take their own locks.
        if (moving && WindowSnap.EdgeThresh > 0f)
        {
            NuiSnapRect[] rects = _s.Win.Frame.GatherSnapRects();
            lock (_s.UiGate) _s.Win.SetSnapRects(rects);
        }
        return true;
    }

    private static bool OnMouseMotion(Window w, int x, int y)
    {
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            bool r = _s.Win.MouseMove(x, y);
            if (_s.Win.Moving) SyncRect(w);
            return r && _s.Win.Open;
        }
    }

    private static bool OnKey(Window w, uint sdlKey, int sdlMods)
    {
        bool textEditing = false;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            if (_s.Win.KeyDown(sdlKey, sdlMods))
            {
                textEditing = _s.Win.TextEditing;
            }
            else
            {
                _s.Win.Close();
                w.SuppressChords = false;
                if (w.WantsKeyboard) UiHost.RequestKeyboard(w, false);
            }
        }
        if (textEditing && EngineFn.SdlStartTextInput != null)
            EngineFn.SdlStartTextInput();
        return true;
    }

    private static void OnText(IntPtr payload)
    {
        if (payload == IntPtr.Zero) return;
        string? s = Marshal.PtrToStringUTF8(payload);
        if (string.IsNullOrEmpty(s)) return;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible || !_s.Win.TextEditing) return;
            _s.Win.TextInput(s);
        }
    }

    private static void PollHotReloadOnMain()
    {
        if (!_s.AutoFetchStarted && GameGate.AtMainMenu && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.Metadata.V)
        {
            _s.AutoFetchStarted = true;
            StartMetadataFetch(includeCached: false, isAuto: true);
        }

        if (_s.OpenWanted)
        {
            _s.OpenWanted = false;
            if (Visible) OpenNow();
        }
        bool winOpen;
        lock (_s.UiGate) winOpen = _s.Win.Open;
        if (winOpen && Visible) Refit();
        if (!WorkshopKnobs.Enabled.Boot) return;

        if ((_s.EngineTexRefreshAllPending || _s.PendingEngineTex.Count > 0 || _s.PendingVanillaPaletteMask != 0) && !TexStream.InTransition)
        {
            if (Renderer.On) TexLoad.InvalidateAll();
            else if (_s.PendingVanillaPaletteMask != 0)
            {
                byte mask = _s.PendingVanillaPaletteMask;
                _s.PendingVanillaPaletteMask = 0;
                if (ApplyVanillaPaletteMask(mask) > 0)
                    _s.EngineTexRefreshAllPending = true;
            }
            if ((_s.EngineTexRefreshAllPending || _s.PendingEngineTex.Count > RefreshAllEngineTexThreshold) && EngineFn.AurTextureRefreshAll != null)
            {
                _s.EngineTexRefreshAllPending = false;
                _s.PendingEngineTex.Clear();
                EngineFn.AurTextureRefreshAll();
            }
            else
            {
                _s.EngineTexRefreshAllPending = false;
                foreach (string tex in _s.PendingEngineTex)
                    TexStream.ResetEngineTexture(tex);
                _s.PendingEngineTex.Clear();
            }
        }

        if (ShaderResource.TakeTransientRetry() && _s.ShaderRetryCount < 2 && _s.ShaderRetryNextTick == 0)
            _s.ShaderRetryNextTick = Stopwatch.GetTimestamp() + Stopwatch.Frequency / 20;
        if (_s.ShaderRetryNextTick != 0 && Stopwatch.GetTimestamp() >= _s.ShaderRetryNextTick)
        {
            _s.ShaderRetryNextTick = 0;
            _s.ShaderRetryCount++;
            AlloyRenderer.RequestShaderReload();
        }

        (int shdGen, int rebuilt, int kept, int fallbacks) = AlloyRenderer.ShaderReloadOutcome();
        if (shdGen != _s.LastShaderReloadGen)
        {
            _s.LastShaderReloadGen = shdGen;
            if (kept == 0 && fallbacks == 0)
            {
                _s.ShaderRetryCount = 0;
                _s.ShaderRetryNextTick = 0;
            }
            if (WorkshopKnobs.DevReloadToast.V)
            {
                if (kept > 0)
                    HudToast.Push("Shader Compile Error", $"{rebuilt} rebuilt, {kept} kept previous — check cx.log", ToastKind.Error, 6.0);
                else if (fallbacks > 0)
                    HudToast.Push("Shaders Reloaded With Fallbacks", $"{rebuilt} rebuilt ({fallbacks} embedded fallback) — check cx.log", ToastKind.Warn, 6.0);
                else
                    HudToast.Push("Shaders Hot-Reloaded", $"{rebuilt} pipeline(s) rebuilt live", ToastKind.Success);
            }
        }

        _s.ReloadBatch.Clear();
        for (int chunk = 0; chunk < MaxHotReloadChunks; chunk++)
        {
            HotReloadItem[]? part = RustHost.WorkshopTakeHotReload(_s.HotReloadScratch);
            if (part == null || part.Length == 0) break;
            _s.ReloadBatch.AddRange(part);
        }
        if (_s.ReloadBatch.Count == 0)
        {
            if (IsSnapshotDirty()) _ = GetSnapshot();
            return;
        }

        ResLocate.ClearPaths();
        MarkSnapshotDirty();

        _s.ReloadTex.Clear();
        _s.ReloadMtr.Clear();
        _s.ReloadShd.Clear();
        _s.ReloadMdl.Clear();

        bool alloyOn = Renderer.On;
        bool fullRefresh = false;
        bool needFont = false;
        bool need2da = false;
        bool anyArchive = false;

        for (int i = 0; i < _s.ReloadBatch.Count; i++)
        {
            HotReloadItem item = _s.ReloadBatch[i];
            if (item.ResRef == "*" && string.Equals(item.Ext, "archive_refresh", StringComparison.OrdinalIgnoreCase))
            {
                anyArchive = true;
                continue;
            }
            if (item.ResRef == "*" && string.Equals(item.Ext, "dev_refresh", StringComparison.OrdinalIgnoreCase))
            {
                fullRefresh = true;
                continue;
            }
            string ext = item.Ext.ToLowerInvariant();
            switch (ext)
            {
                case "dds":
                case "tga":
                case "png":
                case "ktx":
                case "jpg":
                case "4pc":
                case "plt":
                case "bmp":
                    _s.ReloadTex.Add(item.ResRef);
                    break;
                case "txi":
                    _s.ReloadTex.Add(item.ResRef);
                    if (alloyOn && MatchesLoadedFont(item.ResRef))
                        needFont = true;
                    break;
                case "mtr":
                    _s.ReloadMtr.Add(item.ResRef);
                    break;
                case "shd":
                case "glsl":
                    _s.ReloadShd.Add(item.ResRef);
                    break;
                case "mdl":
                case "pwk":
                case "dwk":
                    _s.ReloadMdl.Add(item.ResRef);
                    break;
                case "wok":
                    _s.ReloadMdl.Add(item.ResRef + ModelFeed.WokSuffix);
                    break;
                case "ttf":
                case "otf":
                case "fnt":
                case "tml":
                    needFont = true;
                    break;
                case "2da":
                    need2da = true;
                    break;
                case "hak":
                case "erf":
                    anyArchive = true;
                    break;
            }
        }

        if (fullRefresh || anyArchive)
        {
            needFont = true;
            if (anyArchive) need2da = true;
            if (alloyOn)
            {
                MtrFeed.InvalidateShader(null);
                MtrFeed.CollectKnownNames(_s.ReloadMtr);
                TexRegistry.QueueResetAllLive();
                AlloyRenderer.RequestShaderReload();
                CollectAllLiveModels(_s.ReloadMdl);
            }
        }

        if (alloyOn)
        {
            if (_s.ReloadShd.Count > 0)
            {
                MtrFeed.InvalidateShader(null);
                MtrFeed.CollectMaterialsWithCustomShaders(_s.ReloadMtr);
                AlloyRenderer.RequestShaderReload();
            }

            if (_s.ReloadMtr.Count > 0)
                TexRegistry.QueueResetMany(_s.ReloadMtr);

            if (fullRefresh || anyArchive)
                OwnedTextures.InvalidateWarmAll();
            else if (_s.ReloadTex.Count > 0)
                OwnedTextures.InvalidateWarm(_s.ReloadTex);

            if (_s.ReloadTex.Count > 0)
                TexRegistry.QueueResetMany(_s.ReloadTex);

            if (_s.ReloadMtr.Count > 0 || _s.ReloadTex.Count > 0 || fullRefresh || anyArchive)
            {
                if (fullRefresh || anyArchive)
                    TexLoad.InvalidateAll();
                else
                    TexLoad.InvalidateLoose();
            }
        }

        int palettesReloaded = 0;
        if (fullRefresh || anyArchive || _s.ReloadTex.Count > 0)
        {
            if (alloyOn)
            {
                palettesReloaded = PltPalettes.ReloadMatching(_s.ReloadTex, fullRefresh || anyArchive);
            }
            else
            {
                byte palMask = (byte)PltPalettes.MatchingSlotsMask(_s.ReloadTex, fullRefresh || anyArchive, PltPalettes.Default);
                if (palMask != 0)
                {
                    if (!TexStream.InTransition)
                        palettesReloaded = ApplyVanillaPaletteMask(palMask);
                    else
                    {
                        _s.PendingVanillaPaletteMask |= palMask;
                        _s.EngineTexRefreshAllPending = true;
                    }
                }
            }
        }

        bool wantEngineRefreshAll = fullRefresh || anyArchive || _s.ReloadTex.Count > RefreshAllEngineTexThreshold || (!alloyOn && palettesReloaded > 0);
        bool ranEngineRefreshAll = false;
        if (wantEngineRefreshAll)
        {
            if (!TexStream.InTransition && EngineFn.AurTextureRefreshAll != null)
            {
                _s.EngineTexRefreshAllPending = false;
                _s.PendingEngineTex.Clear();
                EngineFn.AurTextureRefreshAll();
                ranEngineRefreshAll = true;
            }
            else if (EngineFn.AurTextureRefreshAll != null)
            {
                _s.EngineTexRefreshAllPending = true;
            }
            else
            {
                foreach (string tex in _s.ReloadTex)
                {
                    if (TexStream.InTransition || !TexStream.ResetEngineTexture(tex))
                        _s.PendingEngineTex.Add(tex);
                }
                foreach (string uiTex in NativeChrome.Resrefs)
                {
                    if ((fullRefresh || anyArchive) && !_s.ReloadTex.Contains(uiTex))
                    {
                        if (TexStream.InTransition || !TexStream.ResetEngineTexture(uiTex))
                            _s.PendingEngineTex.Add(uiTex);
                    }
                }
            }
        }
        else if (_s.ReloadTex.Count > 0)
        {
            foreach (string tex in _s.ReloadTex)
            {
                if (!TexStream.ResetEngineTexture(tex))
                    _s.PendingEngineTex.Add(tex);
            }
            if (_s.PendingEngineTex.Count > RefreshAllEngineTexThreshold && EngineFn.AurTextureRefreshAll != null)
                _s.EngineTexRefreshAllPending = true;
        }

        int modelsSwapped = 0;
        if (alloyOn)
        {
            if (_s.ReloadMtr.Count > 0 || _s.ReloadTex.Count > 0 || fullRefresh || anyArchive)
            {
                TexRegistry.FlushResets();
                GrassField.Rebake();
                EnvProbe.Revoke();
            }

            if (_s.ReloadMdl.Count > 0 || _s.ReloadMtr.Count > 0)
                modelsSwapped = ModelHotReload.Reload(_s.ReloadMdl, _s.ReloadMtr);
        }

        if (needFont)
        {
            NuiSkinFontLoad.Reset();
            FontContent.Invalidate();
            if (alloyOn) TextFontBake.RequestRefresh();
        }
        if (need2da && !GameGate.InModule && EngineFn.RulesReloadAll != null)
        {
            IntPtr slot = Native.Sym(SymbolMap.Rules);
            IntPtr rules = slot == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)slot;
            if (rules != IntPtr.Zero)
                EngineFn.RulesReloadAll(rules);
        }
        if (need2da || fullRefresh || anyArchive)
        {
            ActionQueueService.InvalidateText();
            EffectsService.InvalidateText();
        }

        _ = GetSnapshot();

        _s.Log?.Info($"WorkshopService: hot-reload dispatched {_s.ReloadBatch.Count} item(s) "
                   + $"(tex={_s.ReloadTex.Count}, plt={palettesReloaded}, mtr={_s.ReloadMtr.Count}, shd={_s.ReloadShd.Count}, "
                   + $"mdl={_s.ReloadMdl.Count}, swapped={modelsSwapped}, full={fullRefresh}, engAll={ranEngineRefreshAll})");

        if (WorkshopKnobs.DevReloadToast.V)
        {
            HotReloadItem first = _s.ReloadBatch[0];
            bool hasAlloyOnly = _s.ReloadShd.Count > 0 || _s.ReloadMtr.Count > 0 || _s.ReloadMdl.Count > 0;
            bool vanillaBlocked = !alloyOn && hasAlloyOnly
                               && _s.ReloadTex.Count == 0 && !needFont && !need2da && !fullRefresh && !anyArchive;
            bool vanillaMixed = !alloyOn && hasAlloyOnly && !vanillaBlocked;
            bool blocked2da = need2da && GameGate.InModule;
            string suffix = blocked2da ? " [2DA applies on next module load]" : "";
            if (vanillaBlocked)
                suffix += " [Alloy off — restart or enable Alloy]";
            else if (vanillaMixed)
                suffix += " [shd/mtr/mdl need Alloy]";
            ToastKind kind = blocked2da || vanillaBlocked || vanillaMixed ? ToastKind.Warn : ToastKind.Success;
            if (fullRefresh && _s.ReloadBatch.Count == 1)
            {
                string detail = alloyOn
                    ? $"Refreshed shaders, materials & textures ({modelsSwapped} model(s)){suffix}"
                    : $"Refreshed engine resources & textures (Vanilla){suffix}";
                HudToast.Push("Dev Assets Reloaded", detail, blocked2da ? ToastKind.Warn : ToastKind.Success);
            }
            else if (_s.ReloadBatch.Count == 1)
                HudToast.Push(
                    vanillaBlocked ? $"Alloy Required: {first.ResRef}.{first.Ext}" : $"Reloaded {first.ResRef}.{first.Ext}",
                    $"{first.PackageName}{suffix}",
                    kind);
            else
                HudToast.Push(
                    vanillaBlocked ? $"Alloy Required ({_s.ReloadBatch.Count} Asset(s))" : $"Reloaded {_s.ReloadBatch.Count} Asset(s)",
                    $"{first.ResRef}.{first.Ext} ({first.PackageName}) +{_s.ReloadBatch.Count - 1} more{suffix}",
                    kind);
        }
    }

    private static int ApplyVanillaPaletteMask(byte mask)
    {
        if (mask == 0 || EngineFn.AurSetPalette == null) return 0;
        int reloaded = 0;
        byte* nameBuf = stackalloc byte[ShaderResource.ResRefBytes + 1];
        for (int s = 0; s < PltPalettes.Slots; s++)
        {
            if ((mask & (1 << s)) == 0) continue;
            string resref = PltPalettes.Default[s];
            int len = Math.Min(resref.Length, ShaderResource.ResRefBytes);
            for (int i = 0; i < len; i++) nameBuf[i] = (byte)resref[i];
            nameBuf[len] = 0;
            if (EngineFn.AurSetPalette(s, nameBuf) >= 0)
                reloaded++;
        }
        return reloaded;
    }

    private static bool MatchesLoadedFont(string resref)
    {
        if (string.IsNullOrEmpty(resref)) return false;
        if (TextFonts.Get(resref) != null) return true;
        int n = TextFonts.Count;
        for (int i = 0; i < n; i++)
        {
            TextFont? f = TextFonts.At(i);
            if (f == null) continue;
            string r = TextFontLoad.ParseName(f.Name).Resref;
            if (!string.IsNullOrEmpty(r) && string.Equals(r, resref, StringComparison.OrdinalIgnoreCase))
                return true;
        }
        return false;
    }

    private static void CollectAllLiveModels(HashSet<string> outModels)
    {
        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileModel[t] is { Name.Length: > 0 } tm)
                outModels.Add(tm.Name);
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            if (SceneDb.ObjModel[o] is { Name.Length: > 0 } om) outModels.Add(om.Name);
            if (SceneDb.ObjSeamLodModel1[o] is { Name.Length: > 0 } l1) outModels.Add(l1.Name);
            if (SceneDb.ObjSeamLodModel2[o] is { Name.Length: > 0 } l2) outModels.Add(l2.Name);
        }
    }

    private static void Draw()
    {
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log))) return;

        bool inModule = GameGate.InModule, atMenu = GameGate.AtMainMenu;
        bool left = (_s.WasInModule && !inModule) || (_s.WasAtMenu && !atMenu);
        _s.WasInModule = inModule;
        _s.WasAtMenu = atMenu;

        bool winOpen;
        lock (_s.UiGate) winOpen = _s.Win.Open;
        if (!winOpen) return;
        if (left) { Close(); return; }
        if (!Visible)
        {
            lock (_s.UiGate)
            {
                if (_s.HostWin is { } hw)
                {
                    hw.SuppressChords = false;
                    if (hw.WantsKeyboard) UiHost.RequestKeyboard(hw, false);
                }
            }
            return;
        }

        if (IsSnapshotDirty())
            _ = GetSnapshot();

        VertexBatch? b = null;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            SyncKeyboardLocked(_s.HostWin);
            if (_s.Epoch != TextRig.AtlasEpoch)
            {
                TextRig.BakedFacePair(_s.FacePx, _s.SmallPx, out _s.BodyFace, out _s.SmallFace, out _s.Epoch);
                _s.Win.Body = _s.BodyFace;
                _s.Win.Small = _s.SmallFace;
                _s.WinRelayoutDirty = true;
            }
            if (_s.WinRelayoutDirty)
            {
                _s.WinRelayoutDirty = false;
                _s.Win.Relayout();
            }
            _s.Win.PollAsyncStatus();

            GlyphAtlas? atlas = _s.Win.Body;
            if (atlas == null) return;
            b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
            b.Reset(atlas.SolidU, atlas.SolidV);
            _s.Win.Emit(b);
        }
        if (b != null)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
