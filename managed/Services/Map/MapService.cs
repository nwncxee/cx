using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Map;

/// <summary>
/// Hosts the CX Area Map (<see cref="MapWindow"/>), MMO-style persistent circular/square HUD Minimap
/// (<see cref="MinimapWindow"/>), full multiline Map Pin Editor (<see cref="PinEditorModal"/>), and
/// right-click <see cref="ContextMenu"/>. Maintains complete vanilla NWN:EE networking parity
/// (including legacy pre-EE servers that use player map pins as long free-text input fields)
/// while adding tile-discovery wavefront choreography and server-policy extensions (<c>cx_cap_map=1</c>).
/// </summary>
public sealed unsafe class MapService : IExtenderService
{
    private const string FaceOwner = "map";
    private const string FullFaceOwner = "mapfull";
    private const float TextPx = 15f, SmallPx = 12f;

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        public Window? MinimapWin, FullWin, CtxWin, EditorWin;
        public readonly MapModel Model = new();
        public readonly MapRenderer Renderer = new();
        public readonly MapWindow Full = new();
        public readonly MinimapWindow Minimap = new();
        public readonly PinEditorModal Editor = new();
        public readonly ContextMenu CtxMenu = new();

        public readonly ThemedSkin FullSkin = new();
        public readonly ThemedSkin MinimapSkin = new();
        public readonly ThemedSkin EditorSkin = new();
        public readonly ThemedSkin TipSkin = new();

        public VertexBatch? Chrome, MapBg, MapFg, Bezel, Tip, EditorBatch;
        public GlyphAtlas? Text, Small, FullText, FullSmall;
        public float TextPxNow, SmallPxNow, FullTextPxNow, FullSmallPxNow;
        public float AppliedScale = float.NaN, AppliedFullScale = float.NaN;
        public string Typeface = FontRegistry.DefaultName;
        public int AtlasEpoch = -1, Vw, Vh;

        public int MinimapKeyCode, MinimapKeyMods;
        public bool LayoutDirty = true;
        public bool Ready, Hooked;
        public bool PendingMasterSync;
        /// <summary>The server opened the full map itself (<c>PopUpGUIPanel</c>) while it had the map disabled, which
        /// it may: the map stays up until it is closed.</summary>
        public bool FullOpenedByPopup;
        public bool WasInModule;
        public double LastSnapSec = -1.0;
    }

    private static readonly ServiceState _s = new();
    private static readonly IChordConsumer _chord = new MapChord();

    internal static bool IsCapabilityLive => _s.Hooked && MapKnobs.Enabled.V;

    /// <summary>Live minimap outer visual bounding rect, rim buttons and badges included: its <see cref="WindowSnap"/> slot.</summary>
    internal static bool MinimapSnapRectOut(out (float X, float Y, float W, float H) r)
    {
        r = _s.Minimap.OuterRect;
        return CanShowMinimap() && _s.Minimap.Size > 0f;
    }

    /// <summary>Live full-map bounding rect: its <see cref="WindowSnap"/> slot.</summary>
    internal static bool FullSnapRectOut(out (float X, float Y, float W, float H) r)
    {
        r = (_s.Full.X, _s.Full.Y, _s.Full.W, _s.Full.H);
        return _s.Full.Open && GameGate.InGame;
    }

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        UiCategory.Declare();
        MapPolicy.Register(static () => IsCapabilityLive);
        SelfCheckGuard.Run("MapService", log, () => MapSelfCheck.Run(log));

        if (!MapNative.Attach(log, hooks))
        {
            log.Info("MapService: stood down -- the stock area map runs");
            return;
        }

        _s.Hooked = true;
        _s.Model.EnsureNativeHandles();
        WireCallbacks();
        CreateWindows();
        RefreshKeys();
        SettingsShare.Applied += static _ => Relayout();
        UiHost.AddChordConsumer(_chord);
        RegisterCommands();

        if (MapKnobs.Enabled.V)
        {
            float s = Metrics.Scale;
            string face = MapKnobs.Text.FaceName;
            float tp = FacePx(TextPx, s), sp = FacePx(SmallPx, s);
            TextRig.DeferFace(face, tp, FaceOwner);
            TextRig.DeferFace(face, sp, FaceOwner);
            _s.TextPxNow = tp;
            _s.SmallPxNow = sp;
            _s.Typeface = face;
        }

        _s.Ready = true;
        log.Info($"MapService: armed ({(MapKnobs.Enabled.V ? "active" : "off -- map.enabled")})");
    }

    // ---- Knob callbacks ----

    internal static void MasterChanged()
    {
        _s.PendingMasterSync = true;
        _s.LayoutDirty = true;
        Capabilities.Refresh();
    }

    internal static void Relayout() => _s.LayoutDirty = true;

    internal static void ReanchorMinimap()
    {
        MapKnobs.MinimapPlacement.Reanchor(_s.Minimap.X, _s.Minimap.Y, _s.Minimap.Size, _s.Minimap.TotalH, _s.Vw, _s.Vh);
        Relayout();
    }

    internal static void RefreshKeys()
    {
        KeyNames.ParseChord(MapKnobs.MinimapKey.V, out _s.MinimapKeyCode, out _s.MinimapKeyMods);
    }

    // ---- Engine hook callbacks ----

    internal static void OnEngineToggleMap()
    {
        if (!_s.Ready || !MapKnobs.Enabled.V) return;
        EnsureFreshSnapshot(NowSec());
        if (_s.Full.Open)
        {
            CloseFullMap(notify: true);
            return;
        }
        if (GuiPanels.RefuseOpen(GuiPanel.Minimap, MapModel.MapPanelTarget(_s.Model.Snap.AreaId))) return;
        OpenFullMap(notify: true);
    }

    internal static void LogCallbackError(string name, Exception ex)
        => _s.Log?.AlwaysNow($"MapService.{name}: {ex}");

    internal static void OnEnginePopupMap()
    {
        if (!_s.Ready || !MapKnobs.Enabled.V) return;
        EnsureFreshSnapshot(NowSec());
        _s.FullOpenedByPopup = _s.Model.IsMapDisabled(_s.Model.Snap.AreaId);
        if (!_s.Full.Open)
            OpenFullMap(notify: true);
    }

    /// <summary>The server disabled the area map while a map window was up (<see cref="Window.OnPanelDisabled"/>):
    /// close the full map, the pin editor and the context menu, as the stock map closes.</summary>
    private static void OnMapPanelDisabled()
    {
        _s.FullOpenedByPopup = false;
        if (_s.Full.Open) CloseFullMap(notify: false);
        if (_s.Editor.Open) _s.Editor.Close(playSound: false);
        CloseCtxMenu();
    }

    /// <summary>The area a map window is showing, read live: a blocked window draws nothing, so its snapshot is stale.</summary>
    private static uint MapPanelTarget() => MapModel.MapPanelTarget(MapNative.LiveAreaId());

    private static bool FullOpenedByServer() => _s.FullOpenedByPopup;

    internal static void OnCloseModals()
    {
        CloseCtxMenu();
        if (_s.Editor.Open) _s.Editor.Close(playSound: false);
        if (_s.Full.Open) CloseFullMap(notify: true);
    }

    internal static void OnAreaTransition()
    {
        CloseCtxMenu();
        if (_s.Editor.Open) _s.Editor.Close(playSound: false);
        _s.FullOpenedByPopup = false;
        _s.Full.CancelDrags();
        _s.Minimap.CancelDrags();
        _s.Model.NeedsFit = true;
        _s.Model.FollowPlayer = true;
    }

    // ---- Open / Close full map & editor ----

    private static void OpenFullMap(bool notify)
    {
        _s.Full.Open = true;
        UiSound.PlayOpen();
        if (_s.FullWin != null) UiHost.BringToFront(_s.FullWin);
        if (notify) MapNative.NotifyMapOpen(_s.Model.Snap.GuiPtr);
        SyncKeyboard();
    }

    private static void CloseFullMap(bool notify)
    {
        if (!_s.Full.Open) return;
        _s.Full.Open = false;
        _s.FullOpenedByPopup = false;
        _s.Full.CancelDrags();
        CloseCtxMenu();
        if (notify)
        {
            UiSound.PlayClose();
            MapNative.NotifyMapClose(_s.Model.Snap.GuiPtr);
        }
        SyncKeyboard();
    }

    private static void OpenPinAdd(float wx, float wy, float wz)
    {
        CloseCtxMenu();
        _s.Editor.OpenAdd(wx, wy, wz);
        UiSound.PlayOpen();
        if (_s.EditorWin != null)
        {
            _s.EditorWin.SuppressChords = true;
            UiHost.BringToFront(_s.EditorWin);
        }
        SyncKeyboard();
    }

    private static void OpenPinEdit(uint pinId, float wx, float wy, float wz, string currentText)
    {
        CloseCtxMenu();
        _s.Editor.OpenEdit(pinId, wx, wy, wz, currentText);
        UiSound.PlayOpen();
        if (_s.EditorWin != null)
        {
            _s.EditorWin.SuppressChords = true;
            UiHost.BringToFront(_s.EditorWin);
        }
        SyncKeyboard();
    }

    private static void SyncKeyboard()
    {
        if (_s.EditorWin != null && _s.Editor.Open)
        {
            UiHost.RequestKeyboard(_s.EditorWin, true);
            if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
            return;
        }
        if (_s.EditorWin != null)
            UiHost.RequestKeyboard(_s.EditorWin, false);

        if (_s.FullWin != null)
        {
            bool want = _s.Full.Open && _s.Full.SearchFocused;
            UiHost.RequestKeyboard(_s.FullWin, want);
            if (want && EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
        }
    }

    // ---- Window setup & wiring ----

    private static void WireCallbacks()
    {
        _s.Full.OnClose = () => CloseFullMap(notify: true);
        _s.Full.OnRequestAddPin = OpenPinAdd;
        _s.Full.OnRequestEditPin = OpenPinEdit;
        _s.Full.OnCommitMovePin = (id, wx, wy, wz, note) =>
        {
            MapNative.SendPinEdit(_s.Model.Snap, id, wx, wy, wz, note);
        };
        _s.Full.OnClickAreaPin = pinId => MapNative.NotifyPinClick(_s.Model.Snap.GuiPtr, pinId);
        _s.Full.OnClickServerMarker = markerId => MapPolicy.EmitMarkerClick(markerId);
        _s.Full.OnDmJump = (wx, wy, wz) => MapNative.DmJump(_s.Model.Snap.AreaId, wx, wy, wz, allPlayers: false);
        _s.Full.OnWalkTo = (wx, wy, wz) => MapNative.WalkTo(wx, wy, wz);
        _s.Full.OnPingAt = (wx, wy) => MapPolicy.EmitPing(_s.Model.Snap.AreaResRef, wx, wy);
        _s.Full.OnContextMenu = (sx, sy, wx, wy, hit) => OpenContextMenu(sx, sy, wx, wy, hit, fromMinimap: false);
        _s.Full.OnMoved = (x, y) => MapKnobs.FullPlacement.SavePosition(x, y, _s.Full.W, _s.Full.H, _s.Vw, _s.Vh);
        _s.Full.OnResized = (w, h) => MapKnobs.FullPlacement.SaveBounds(_s.Full.X, _s.Full.Y, w, h, _s.Vw, _s.Vh);
        _s.Full.OnKeyboardFocusChanged = SyncKeyboard;

        _s.Minimap.OnOpenFullMap = OnEngineToggleMap;
        _s.Minimap.OnRequestQuickPin = (_, _, _) =>
        {
            if (_s.Model.Snap.Valid && !_s.Model.IsMapUnavailable)
                OpenPinAdd(_s.Model.Snap.PlayerX, _s.Model.Snap.PlayerY, _s.Model.Snap.PlayerZ);
        };
        _s.Minimap.OnClickAreaPin = pinId => MapNative.NotifyPinClick(_s.Model.Snap.GuiPtr, pinId);
        _s.Minimap.OnClickPlayerPin = OpenPinEdit;
        _s.Minimap.OnClickServerMarker = markerId => MapPolicy.EmitMarkerClick(markerId);
        _s.Minimap.OnDmJump = (wx, wy, wz) => MapNative.DmJump(_s.Model.Snap.AreaId, wx, wy, wz, allPlayers: false);
        _s.Minimap.OnWalkTo = (wx, wy, wz) => MapNative.WalkTo(wx, wy, wz);
        _s.Minimap.OnPingAt = (wx, wy) => MapPolicy.EmitPing(_s.Model.Snap.AreaResRef, wx, wy);
        _s.Minimap.OnContextMenu = (sx, sy, wx, wy, hit) => OpenContextMenu(sx, sy, wx, wy, hit, fromMinimap: true);
        _s.Minimap.OnMoved = (x, y) => MapKnobs.MinimapPlacement.SavePosition(x, y, _s.Minimap.Size, _s.Minimap.TotalH, _s.Vw, _s.Vh);
        _s.Minimap.OnResized = designSize =>
        {
            MapKnobs.MinimapPlacement.SavePosition(_s.Minimap.X, _s.Minimap.Y, _s.Minimap.Size, _s.Minimap.TotalH, _s.Vw, _s.Vh);
            MapKnobs.MinimapSize.Set(designSize);
        };

        _s.Editor.OnSave = (isEdit, id, wx, wy, wz, text) =>
        {
            if (isEdit)
                MapNative.SendPinEdit(_s.Model.Snap, id, wx, wy, wz, text);
            else
                MapNative.SendPinAdd(wx, wy, wz, text);
        };
        _s.Editor.OnDelete = pinId =>
        {
            if (_s.Model.Snap.Valid)
                MapNative.SendPinDelete(_s.Model.Snap.AreaPtr, pinId);
        };
        _s.Editor.OnClose = () =>
        {
            if (_s.EditorWin != null) _s.EditorWin.SuppressChords = false;
            SyncKeyboard();
        };
    }

    /// <summary>Creates the persistent minimap window, permanently placed in <see cref="UiLayer.UnderGui"/>
    /// above world-anchored overlays (<see cref="UiHost.SendToHudBack"/>) so native GUI panels, CX panels,
    /// and server NUI windows always draw over it. Presses require the minimap to be topmost at the pointer
    /// so declining overlapping panels cannot fall through to it; releases finish active gestures.</summary>
    internal static Window NewMinimapWindow(
        Func<bool> canInteract,
        Action? drawContent = null,
        Action? drawOver = null,
        Func<bool, int, int, int, bool>? onMouseButton = null,
        Func<int, int, bool>? onMouseMotion = null,
        Func<int, bool>? onMouseWheel = null,
        Func<float, float, bool>? hitTest = null,
        Action? onFocusLost = null)
    {
        Window? win = null;
        win = new Window(0, 0, 0, 0)
        {
            StandsFor = GuiPanel.Minimap,
            PanelTarget = MapPanelTarget,
            OnPanelDisabled = static () => _s.Minimap.CancelDrags(),
            Layer = UiLayer.UnderGui,
            Focusable = false,
            CapturesPointer = true,
            DrawContent = drawContent,
            DrawOver = drawOver,
            OnMouseButton = (down, btn, x, y) =>
            {
                if (!canInteract()) return false;
                if (down && UiHost.HitTest(x, y) != win) return false;
                return onMouseButton != null && onMouseButton(down, btn, x, y);
            },
            OnMouseMotion = onMouseMotion,
            OnMouseWheel = onMouseWheel,
            HitTestOverride = hitTest,
            OnFocusLost = onFocusLost,
        };
        UiHost.SendToHudBack(win);
        return win;
    }

    internal static bool IsMinimapTopAt(Window? minimapWin, int mx, int my, bool nuiCovers, bool vanillaGui, bool vanillaRadial)
        => minimapWin != null && !vanillaRadial && !nuiCovers && !vanillaGui && UiHost.HitTest(mx, my) == minimapWin;

    private static bool IsMinimapTopAtPointer()
        => _s.MinimapWin != null
           && RustHost.UiMouseState(out int mx, out int my)
           && IsMinimapTopAt(
               _s.MinimapWin, mx, my,
               UiInputService.NuiCovers(mx, my),
               RustHost.UiVanillaGuiAt(1) != IntPtr.Zero,
               RustHost.UiVanillaRadialOpen());

    private static void CreateWindows()
    {
        _s.MinimapWin = NewMinimapWindow(
            CanInteractMinimap,
            drawContent: DrawMinimap,
            drawOver: DrawMinimapTip,
            onMouseButton: (down, btn, x, y) => _s.Minimap.MouseButton(_s.Model, down, btn, x, y, GetModState(), UiHost.Clicks),
            onMouseMotion: (x, y) =>
            {
                if (!CanInteractMinimap()) return false;
                if (!_s.Minimap.Grabbing && UiHost.HitTest(x, y) is var top && top != _s.MinimapWin)
                {
                    if (_s.Minimap.Hovered) _s.Minimap.ClearHover(immediate: top != null);
                    return false;
                }
                return _s.Minimap.MouseMove(_s.Model, x, y, _s.Vw, _s.Vh, GetModState(), NowSec());
            },
            onMouseWheel: dy => CanInteractMinimap() && IsMinimapTopAtPointer() && _s.Minimap.MouseWheel(_s.Model, dy),
            hitTest: (px, py) => CanInteractMinimap() && _s.Minimap.Contains(px, py, GetModState()),
            onFocusLost: () => _s.Minimap.CancelDrags());

        _s.FullWin = new Window(0, 0, 0, 0)
        {
            StandsFor = GuiPanel.Minimap,
            PanelTarget = MapPanelTarget,
            ServerOpened = FullOpenedByServer,
            OnPanelDisabled = OnMapPanelDisabled,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            DropUnderGui = Native.ModalPanelUp,
            RaiseAboveNui = static () => MapKnobs.AboveNui.V,
            DrawContent = DrawFullMap,
            DrawOver = DrawFullMapTip,
            OnMouseButton = (down, btn, x, y) => _s.Full.Open && !Native.ModalPanelUp() && _s.Full.MouseButton(_s.Model, down, btn, x, y, GetModState(), UiHost.Clicks, _s.FullSmall ?? _s.Small),
            OnMouseMotion = (x, y) => _s.Full.Open && !Native.ModalPanelUp() && _s.Full.MouseMove(_s.Model, x, y, _s.Vw, _s.Vh, _s.FullSmall ?? _s.Small),
            OnMouseWheel = dy => _s.Full.Open && !Native.ModalPanelUp() && _s.Full.MouseWheel(_s.Model, dy),
            OnKey = (k, m) => _s.Full.Open && !Native.ModalPanelUp() && _s.Full.Key(_s.Model, k, m),
            OnEscape = () => _s.Full.Open && !Native.ModalPanelUp() && _s.Full.Escape(),
            OnFocusLost = () => _s.Full.CancelDrags(),
            OnText = p => { _s.Full.Type(Marshal.PtrToStringUTF8(p) ?? ""); },
            HitTestOverride = (px, py) => _s.Full.Contains(px, py) && !Native.ModalPanelUp(),
            EscArea = () => _s.Full.Open ? (_s.Full.X, _s.Full.Y, _s.Full.W, _s.Full.H) : null,
        };

        _s.CtxWin = new Window(0, 0, 0, 0)
        {
            StandsFor = GuiPanel.Minimap,
            PanelTarget = MapPanelTarget,
            ServerOpened = FullOpenedByServer,
            OnPanelDisabled = OnMapPanelDisabled,
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = DrawCtxMenu,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && _s.CtxMenu.MouseButton(down, btn, x, y),
            OnMouseMotion = (x, y) => !Native.ModalPanelUp() && _s.CtxMenu.MouseMove(x, y),
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.CtxMenu.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && _s.CtxMenu.Key(k, m),
            HitTestOverride = (px, py) => _s.CtxMenu.Open && !Native.ModalPanelUp(),
        };

        _s.EditorWin = new Window(0, 0, 0, 0)
        {
            StandsFor = GuiPanel.Minimap,
            PanelTarget = MapPanelTarget,
            ServerOpened = FullOpenedByServer,
            OnPanelDisabled = OnMapPanelDisabled,
            Layer = UiLayer.Popup,
            Focusable = true,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = DrawPinEditor,
            OnMouseButton = (down, btn, x, y) => _s.Editor.Open && !Native.ModalPanelUp() && _s.Editor.MouseButton(down, btn, x, y, GetModState(), UiHost.Clicks, _s.FullSmall ?? _s.Small),
            OnMouseMotion = (x, y) => _s.Editor.Open && !Native.ModalPanelUp() && _s.Editor.MouseMove(x, y, _s.FullSmall ?? _s.Small),
            OnMouseWheel = dy => _s.Editor.Open && !Native.ModalPanelUp() && _s.Editor.MouseWheel(dy, _s.FullSmall ?? _s.Small),
            OnKey = (k, m) => _s.Editor.Open && !Native.ModalPanelUp() && _s.Editor.Key(k, m, _s.FullSmall ?? _s.Small),
            OnEscape = () => _s.Editor.Open && !Native.ModalPanelUp() && _s.Editor.Escape(),
            OnFocusLost = () => _s.Editor.CancelPointer(),
            OnText = p => { _s.Editor.Type(Marshal.PtrToStringUTF8(p) ?? ""); },
            HitTestOverride = (px, py) => _s.Editor.Contains(px, py) && !Native.ModalPanelUp(),
        };

        // The map's own snap slots, which every other window's drag pulls against.
        WindowSnap.Register(WindowSnap.Order.Minimap, MinimapSnapRectOut);
        WindowSnap.Register(WindowSnap.Order.FullMap, FullSnapRectOut);
    }

    // ---- Draw passes ----

    /// <summary>True when the persistent HUD minimap should paint. Intentionally omits
    /// <see cref="Native.ModalPanelUp"/>: <c>MinimapWin</c> permanently lives in
    /// <see cref="UiLayer.UnderGui"/> so native GUI panels, CX panels, NUI windows, and vanilla radials
    /// always draw over it without hiding it.</summary>
    internal static bool ShouldShowMinimap(bool ready, bool enabled, bool minimapOn, bool inGame, bool hudToggledOff)
        => RustHost.MapShouldShowMinimap(ready, enabled, minimapOn, inGame, hudToggledOff);

    /// <summary>True when the minimap accepts pointer hit-tests and input: yields while a stock
    /// modal (including the vanilla radial menu) or map overlay is open.</summary>
    internal static bool ShouldInteractMinimap(bool show, bool modalUp, bool editorOpen, bool ctxOpen)
        => RustHost.MapShouldInteractMinimap(show, modalUp, editorOpen, ctxOpen);

    /// <summary>True when a map hover tooltip (<see cref="Window.DrawOver"/> in <see cref="UiLayer.Popup"/>)
    /// may paint: suppressed while a stock modal is open so it never floats over vanilla radials or dialogs.</summary>
    internal static bool ShouldShowMapTip(bool surfaceVisible, bool modalUp, bool editorOpen, bool ctxOpen)
        => RustHost.MapShouldShowTip(surfaceVisible, modalUp, editorOpen, ctxOpen);

    /// <summary>True when the full area map window should paint. Intentionally omits
    /// <see cref="Native.ModalPanelUp"/> so <see cref="Window.DropUnderGui"/> keeps it visible under stock modals.</summary>
    internal static bool ShouldShowFullMap(bool open, bool enabled, bool inGame)
        => RustHost.MapShouldShowFull(open, enabled, inGame);

    private static bool CanShowMinimap()
        => ShouldShowMinimap(_s.Ready, MapKnobs.Enabled.V, MapKnobs.Minimap.V, GameGate.InGame, _s.Model.Snap.HudToggledOff);

    private static bool CanInteractMinimap()
        => ShouldInteractMinimap(CanShowMinimap(), Native.ModalPanelUp(), _s.Editor.Open, _s.CtxMenu.Open);

    private static void SyncModuleSession()
    {
        if (!GameGate.InModule)
        {
            if (_s.WasInModule)
            {
                _s.WasInModule = false;
                if (_s.Full.Open) CloseFullMap(notify: false);
                if (_s.Editor.Open) _s.Editor.Close(playSound: false);
                CloseCtxMenu();
                _s.Model.ResetSession();
                _s.FullSkin.Rearm();
                _s.MinimapSkin.Rearm();
                _s.EditorSkin.Rearm();
                _s.CtxMenu.Rearm();
                _s.TipSkin.Rearm();
            }
            return;
        }
        _s.WasInModule = true;
    }

    private static void DrawMinimap()
    {
        ProcessPendingMasterSync();
        SyncModuleSession();
        if (!_s.Ready || !MapKnobs.Enabled.V) return;
        if (!GameGate.InGame) return;
        double nowSec = NowSec();
        EnsureFreshSnapshot(nowSec);
        if (!CanShowMinimap()) return;
        if (Native.ModalPanelUp() || RustHost.UiVanillaRadialOpen()) _s.Minimap.CancelDrags();
        else if (_s.Minimap.Hovered && !_s.Minimap.Grabbing && !IsMinimapTopAtPointer()) _s.Minimap.ClearHover(immediate: true);
        if (!EnsureFacesAndLayout()) return;

        Skin? skin = _s.MinimapSkin.Begin(_s.Log);
        _s.MapBg!.Reset(_s.Small!.SolidU, _s.Small.SolidV);
        _s.MapFg!.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Bezel!.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Bezel.Outline = Halo;
        _s.Minimap.Draw(_s.Model, _s.Renderer, skin, _s.MapBg, _s.MapFg, _s.Bezel, _s.Small, _s.Vw, _s.Vh, nowSec);
    }

    private static void DrawMinimapTip()
    {
        if (!ShouldShowMapTip(CanShowMinimap(), Native.ModalPanelUp(), _s.Editor.Open, _s.CtxMenu.Open)
            || _s.Tip == null || _s.Small == null) return;
        Skin? skin = _s.TipSkin.Begin(_s.Log);
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        _s.Minimap.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh, skin);
        skin?.Flush();
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawFullMap()
    {
        ProcessPendingMasterSync();
        SyncModuleSession();
        if (!ShouldShowFullMap(_s.Full.Open, MapKnobs.Enabled.V, GameGate.InGame)) return;
        if (Native.ModalPanelUp()) _s.Full.CancelDrags();
        double nowSec = NowSec();
        EnsureFreshSnapshot(nowSec);
        if (_s.Full.SearchFocused && UiHost.Focused != null && UiHost.Focused != _s.FullWin)
            _s.Full.ClearSearchFocus();
        if (!EnsureFacesAndLayout()) return;

        Skin? skin = _s.FullSkin.Begin(_s.Log);
        GlyphAtlas fullText = _s.FullText!;
        GlyphAtlas fullSmall = _s.FullSmall!;
        _s.Chrome!.Reset(fullText.SolidU, fullText.SolidV);
        _s.MapBg!.Reset(fullSmall.SolidU, fullSmall.SolidV);
        _s.MapFg!.Reset(fullSmall.SolidU, fullSmall.SolidV);
        _s.Chrome.Outline = _s.MapFg.Outline = FullHalo;
        _s.Full.Draw(_s.Model, _s.Renderer, skin, _s.Chrome, _s.MapBg, _s.MapFg, fullText, fullSmall, _s.Vw, _s.Vh, nowSec);
    }

    private static void DrawFullMapTip()
    {
        GlyphAtlas? tipAtlas = _s.FullSmall ?? _s.Small;
        if (!ShouldShowMapTip(ShouldShowFullMap(_s.Full.Open, MapKnobs.Enabled.V, GameGate.InGame),
                              Native.ModalPanelUp(), _s.Editor.Open, _s.CtxMenu.Open)
            || _s.Tip == null || tipAtlas == null) return;
        Skin? skin = _s.TipSkin.Begin(_s.Log);
        _s.Tip.Reset(tipAtlas.SolidU, tipAtlas.SolidV);
        _s.Tip.Outline = FullHalo;
        _s.Full.DrawTooltip(_s.Tip, tipAtlas, _s.Vw, _s.Vh, skin);
        skin?.Flush();
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawPinEditor()
    {
        SyncModuleSession();
        if (!_s.Editor.Open || !MapKnobs.Enabled.V) return;
        if (!GameGate.InGame) return;
        if (!EnsureFacesAndLayout()) return;

        GlyphAtlas fullText = _s.FullText!;
        GlyphAtlas fullSmall = _s.FullSmall!;
        Skin? skin = _s.EditorSkin.Begin(_s.Log);
        _s.EditorBatch ??= new VertexBatch(fullText.SolidU, fullText.SolidV);

        // Flush backdrop scrim BEFORE native skin chrome so the scrim sits behind the modal card.
        _s.EditorBatch.Reset(fullText.SolidU, fullText.SolidV);
        _s.Editor.DrawScrim(_s.EditorBatch, _s.Vw, _s.Vh);
        if (_s.EditorBatch.VertexCount > 0)
            TextRig.DrawBatch(_s.EditorBatch.AsSpan(), _s.EditorBatch.VertexCount);

        _s.EditorBatch.Reset(fullText.SolidU, fullText.SolidV);
        _s.EditorBatch.Outline = FullHalo;
        _s.Editor.Draw(skin, _s.EditorBatch, fullText, fullSmall, _s.Vw, _s.Vh);
        skin?.Flush();
        if (_s.EditorBatch.VertexCount > 0)
            TextRig.DrawBatch(_s.EditorBatch.AsSpan(), _s.EditorBatch.VertexCount);
    }

    // ---- Context Menu (shared CascadeMenu) ----

    private sealed record CtxAction(string Kind, float Wx, float Wy, float Wz, MapHit Hit);

    private static void OpenContextMenu(float sx, float sy, float wx, float wy, MapHit hit, bool fromMinimap)
    {
        if (!EnsureFacesAndLayout() || _s.Text == null) return;
        MapSnapshot snap = _s.Model.Snap;
        bool unavailable = _s.Model.IsMapUnavailable;
        float wz = snap.Valid ? snap.PlayerZ : 0f;
        var list = new List<CascadeItem>(12);

        if (!unavailable)
        {
            if (hit.Kind == MapHitKind.PlayerPin)
            {
                list.Add(new("Edit Map Pin...", tag: new CtxAction("edit_pin", hit.Wx, hit.Wy, hit.Wz, hit)));
                list.Add(new("Delete Map Pin", tag: new CtxAction("del_pin", hit.Wx, hit.Wy, hit.Wz, hit)));
            }
            else if (hit.Kind == MapHitKind.AreaPin)
            {
                list.Add(new("Activate Area Pin", tag: new CtxAction("area_pin", hit.Wx, hit.Wy, hit.Wz, hit)));
            }
            else if (hit.Kind == MapHitKind.ServerMarker && hit.Clickable)
            {
                list.Add(new($"Interact: {hit.Title}", tag: new CtxAction("marker_click", hit.Wx, hit.Wy, hit.Wz, hit)));
            }

            list.Add(new("Add Map Pin Here...", tag: new CtxAction("add_pin", wx, wy, wz, hit)));
            if (snap.Valid)
                list.Add(new("Quick Pin at My Position...", tag: new CtxAction("add_pin_me", snap.PlayerX, snap.PlayerY, snap.PlayerZ, hit)));

            float targetX = hit.Kind != MapHitKind.None ? hit.Wx : wx;
            float targetY = hit.Kind != MapHitKind.None ? hit.Wy : wy;

            if (MapKnobs.ClickWalk.V)
                list.Add(new("Walk Here", tag: new CtxAction("walk", targetX, targetY, wz, hit)));

            list.Add(new("Ping Location", tag: new CtxAction("ping", targetX, targetY, wz, hit)));
            if (MapKnobs.Coords.V)
                list.Add(new($"Copy Coords ({targetX:F1}, {targetY:F1})", tag: new CtxAction("copy_coords", targetX, targetY, wz, hit)));

            if (snap.Valid && snap.CanDmJump)
            {
                list.Add(new("DM: Jump Here", tag: new CtxAction("dm_jump", targetX, targetY, wz, hit)));
                list.Add(new("DM: Jump All Players Here", tag: new CtxAction("dm_jump_all", targetX, targetY, wz, hit)));
            }
        }

        if (fromMinimap)
        {
            if (!unavailable)
                list.Add(new("Open Full Area Map", tag: new CtxAction("open_full", wx, wy, wz, hit)));
            list.Add(new(MapKnobs.Shape.V == MapKnobs.ShapeSquare ? "Switch to Circle Shape" : "Switch to Square Shape",
                         tag: new CtxAction("toggle_shape", wx, wy, wz, hit)));
            if (!MinimapWindow.ClockOnly)
                list.Add(new("Show Clock Only", tag: new CtxAction("clock_only", wx, wy, wz, hit)));
            list.Add(new(MapKnobs.LabelPos.V == MapKnobs.LabelAbove ? "Move Label Below Minimap" : "Move Label Above Minimap",
                         tag: new CtxAction("toggle_label", wx, wy, wz, hit)));
            string clkLabel = MapKnobs.Clock.V switch
            {
                MapKnobs.ClockLocal => "Clock: Local (switch to Server)",
                MapKnobs.ClockServer => "Clock: Server (switch to Module)",
                MapKnobs.ClockModule => "Clock: Module (turn Off)",
                _ => "Clock: Off (switch to Local)",
            };
            list.Add(new(clkLabel, tag: new CtxAction("cycle_clock", wx, wy, wz, hit)));
            if (!unavailable)
                list.Add(new(MapKnobs.Rotate.V ? "North-Up Orientation" : "Rotate with Camera",
                             tag: new CtxAction("toggle_rotate", wx, wy, wz, hit)));
            if (!unavailable && !MinimapWindow.ClockOnly)
                list.Add(new(MapKnobs.WithinArea.V ? "Always Center on Me" : "Keep Inside the Area",
                             tag: new CtxAction("toggle_withinarea", wx, wy, wz, hit)));
            list.Add(new(MapKnobs.Lock.V ? "Unlock Minimap Position" : "Lock Minimap Position",
                         tag: new CtxAction("toggle_lock", wx, wy, wz, hit)));
            list.Add(new("Hide Minimap", tag: new CtxAction("hide_minimap", wx, wy, wz, hit)));
        }

        if (list.Count == 0) return;

        if (!_s.CtxMenu.OpenAt(list.ToArray(), sx, sy, _s.Vw, _s.Vh, HandleCtxPick, onClosed: OnCtxClosed))
            return;
        if (_s.CtxWin != null)
        {
            _s.CtxWin.SuppressChords = true;
            UiHost.BringToFront(_s.CtxWin);
        }
    }

    private static void HandleCtxPick(object? tag)
    {
        if (tag is not CtxAction act) return;
        MapSnapshot snap = _s.Model.Snap;
        switch (act.Kind)
        {
            case "add_pin":
            case "add_pin_me":
                OpenPinAdd(act.Wx, act.Wy, act.Wz);
                break;
            case "edit_pin":
                for (int i = 0; i < snap.Pins.Count; i++)
                {
                    MapPinEntry pin = snap.Pins[i];
                    if (pin.IsPlayer && pin.PinId == act.Hit.Id)
                    {
                        OpenPinEdit(pin.PinId, pin.Wx, pin.Wy, pin.Wz, pin.DisplayNote);
                        break;
                    }
                }
                break;
            case "del_pin":
                if (snap.Valid) MapNative.SendPinDelete(snap.AreaPtr, act.Hit.Id);
                break;
            case "area_pin":
                MapNative.NotifyPinClick(snap.GuiPtr, act.Hit.Id);
                break;
            case "marker_click":
                MapPolicy.EmitMarkerClick(act.Hit.MarkerId);
                break;
            case "walk":
                MapNative.WalkTo(act.Wx, act.Wy, act.Wz);
                break;
            case "ping":
                if (snap.Valid) MapPolicy.EmitPing(snap.AreaResRef, act.Wx, act.Wy);
                break;
            case "copy_coords":
                string txt = $"{snap.AreaResRef} ({act.Wx:F1}, {act.Wy:F1})";
                SelectableText.Copy(txt);
                Notice.Show(_s.Log, $"Copied: {txt}");
                break;
            case "dm_jump":
                if (snap.Valid) MapNative.DmJump(snap.AreaId, act.Wx, act.Wy, act.Wz, allPlayers: false);
                break;
            case "dm_jump_all":
                if (snap.Valid) MapNative.DmJump(snap.AreaId, act.Wx, act.Wy, act.Wz, allPlayers: true);
                break;
            case "open_full":
                OnEngineToggleMap();
                break;
            case "toggle_shape":
                MapKnobs.Shape.Set(MapKnobs.Shape.Own == MapKnobs.ShapeSquare ? MapKnobs.ShapeCircle : MapKnobs.ShapeSquare);
                break;
            case "clock_only":
                MapKnobs.Shape.Set(MapKnobs.ShapeClock);
                break;
            case "toggle_label":
                MapKnobs.LabelPos.Set(MapKnobs.LabelPos.Own == MapKnobs.LabelAbove ? MapKnobs.LabelBelow : MapKnobs.LabelAbove);
                break;
            case "cycle_clock":
                MapKnobs.Clock.Set(MapKnobs.Clock.Own switch
                {
                    MapKnobs.ClockLocal => MapKnobs.ClockServer,
                    MapKnobs.ClockServer => MapKnobs.ClockModule,
                    MapKnobs.ClockModule => MapKnobs.ClockOff,
                    _ => MapKnobs.ClockLocal,
                });
                break;
            case "toggle_rotate":
                MapKnobs.Rotate.Set(!MapKnobs.Rotate.Own);
                break;
            case "toggle_withinarea":
                MapKnobs.WithinArea.Set(!MapKnobs.WithinArea.Own);
                break;
            case "toggle_lock":
                MapKnobs.Lock.Set(!MapKnobs.Lock.Own);
                break;
            case "hide_minimap":
                MapKnobs.Minimap.Set(false);
                break;
        }
    }

    private static void DrawCtxMenu()
    {
        if (!_s.CtxMenu.Open) return;
        _s.CtxMenu.Draw(_s.Log, _s.Vw, _s.Vh);
    }

    private static void OnCtxClosed()
    {
        if (_s.CtxWin != null) _s.CtxWin.SuppressChords = false;
    }

    private static void CloseCtxMenu()
    {
        if (_s.CtxMenu.Open) _s.CtxMenu.Close();
        if (_s.CtxWin != null) _s.CtxWin.SuppressChords = false;
    }

    // ---- Chat commands ----

    private static void RegisterCommands()
    {
        CommandRegistry.Global.Register("/minimap", "Toggle the persistent HUD minimap, or /minimap circle | square | clockonly | above | below | clock <local|server|module|off> | rotate | area | lock | wave", args =>
        {
            if (!MapKnobs.Enabled.V) return "Enable map.enabled first (/map enabled on).";
            string t = args.Trim().ToLowerInvariant();
            if (t.StartsWith("clock ", StringComparison.Ordinal))
            {
                var (ok, val) = MapKnobs.ParseClock(t[6..]);
                if (!ok) return "Usage: /minimap clock [local | server | module | off]";
                MapKnobs.Clock.Set(val);
                return $"Minimap clock: {val}.";
            }
            switch (t)
            {
                case "":
                    MapKnobs.Minimap.Set(!MapKnobs.Minimap.Own);
                    return MapKnobs.Minimap.V ? "Minimap shown." : "Minimap hidden.";
                case "circle":
                    MapKnobs.Shape.Set(MapKnobs.ShapeCircle);
                    return "Minimap shape: circle.";
                case "square":
                    MapKnobs.Shape.Set(MapKnobs.ShapeSquare);
                    return "Minimap shape: square.";
                case "clockonly":
                    MapKnobs.Shape.Set(MapKnobs.ShapeClock);
                    return "Minimap: clock only.";
                case "above":
                    MapKnobs.LabelPos.Set(MapKnobs.LabelAbove);
                    return "Minimap label: above.";
                case "below":
                    MapKnobs.LabelPos.Set(MapKnobs.LabelBelow);
                    return "Minimap label: below.";
                case "rotate":
                    MapKnobs.Rotate.Set(!MapKnobs.Rotate.Own);
                    return MapKnobs.Rotate.V ? "Minimap rotation: camera-follow." : "Minimap rotation: north-up.";
                case "area":
                    MapKnobs.WithinArea.Set(!MapKnobs.WithinArea.Own);
                    return MapKnobs.WithinArea.V ? "Minimap: stays inside the area." : "Minimap: always centered on you.";
                case "lock":
                    MapKnobs.Lock.Set(!MapKnobs.Lock.Own);
                    return MapKnobs.Lock.V ? "Minimap locked." : "Minimap unlocked.";
                case "wave":
                    _s.Model.PreviewWave(NowSec());
                    return "Playing tile discovery wavefront preview.";
                default:
                    return "Usage: /minimap [circle | square | clockonly | above | below | clock <local|server|module|off> | rotate | area | lock | wave]";
            }
        });

        CommandRegistry.Global.Register("/mappin", "Drop a map pin at your current location (or open the multiline pin editor with no text)", args =>
        {
            if (!MapKnobs.Enabled.V) return "Enable map.enabled first (/map enabled on).";
            EnsureFreshSnapshot(NowSec());
            if (!_s.Model.Snap.Valid) return "Not in an area.";
            if (GuiPanels.RefuseOpen(GuiPanel.Minimap, MapModel.MapPanelTarget(_s.Model.Snap.AreaId)))
                return "Area map is disabled here by the server.";
            string text = args.Trim();
            if (text.Length == 0)
            {
                OpenPinAdd(_s.Model.Snap.PlayerX, _s.Model.Snap.PlayerY, _s.Model.Snap.PlayerZ);
                return "";
            }
            MapNative.SendPinAdd(_s.Model.Snap.PlayerX, _s.Model.Snap.PlayerY, _s.Model.Snap.PlayerZ, text);
            return "Map pin sent.";
        });
    }

    // ---- Helpers ----

    private static void ProcessPendingMasterSync()
    {
        if (!_s.PendingMasterSync) return;
        _s.PendingMasterSync = false;
        if (MapKnobs.Enabled.V)
        {
            // Close vanilla stock map if it was open before enabling CX Map
            EnsureFreshSnapshot(NowSec());
            MapNative.CloseStockMapIfOpen(_s.Model.Snap.GuiPtr);
        }
        else
        {
            if (_s.Full.Open) CloseFullMap(notify: true);
            if (_s.Editor.Open) _s.Editor.Close(playSound: false);
            CloseCtxMenu();
        }
    }

    private static void EnsureFreshSnapshot(double nowSec)
    {
        if (_s.LastSnapSec >= 0.0 && nowSec - _s.LastSnapSec < 0.001) return;
        _s.LastSnapSec = nowSec;
        MapNative.FillSnapshot(_s.Model.Snap, nowSec);
        _s.Model.Tick(nowSec);
    }

    private static bool EnsureFacesAndLayout()
    {
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0 || vh <= 0) return false;
        float scale = Metrics.Scale;
        float fullScale = Metrics.Scale * MapKnobs.Scale.V;
        string face = MapKnobs.Text.FaceName;
        if (vw != _s.Vw || vh != _s.Vh || _s.LayoutDirty || scale != _s.AppliedScale || fullScale != _s.AppliedFullScale || face != _s.Typeface)
        {
            string oldFace = _s.Typeface;
            float oldTp = _s.TextPxNow, oldSp = _s.SmallPxNow;
            float oldFtp = _s.FullTextPxNow, oldFsp = _s.FullSmallPxNow;
            bool faceChanged = face != oldFace;
            _s.Vw = vw; _s.Vh = vh; _s.AppliedScale = scale; _s.AppliedFullScale = fullScale; _s.Typeface = face; _s.LayoutDirty = false;
            _s.Full.EnsurePlaced(vw, vh);
            _s.Minimap.EnsurePlaced(vw, vh);
            float tp = FacePx(TextPx, scale), sp = FacePx(SmallPx, scale);
            if (faceChanged || tp != oldTp || sp != oldSp)
            {
                _s.TextPxNow = tp; _s.SmallPxNow = sp;
                _s.AtlasEpoch = -1;
                if (oldTp > 0f && (faceChanged || (oldTp != tp && oldTp != sp))) TextRig.ReleaseFace(oldFace, oldTp, FaceOwner);
                if (oldSp > 0f && oldSp != oldTp && (faceChanged || (oldSp != tp && oldSp != sp))) TextRig.ReleaseFace(oldFace, oldSp, FaceOwner);
                ThreadPool.QueueUserWorkItem(static a => TextRig.Faces(a.Face, a.Tp, a.Sp, FaceOwner),
                    (Face: face, Tp: tp, Sp: sp), preferLocal: false);
            }
            float ftp = FacePx(TextPx, fullScale), fsp = FacePx(SmallPx, fullScale);
            if (faceChanged || ftp != oldFtp || fsp != oldFsp)
            {
                _s.FullTextPxNow = ftp; _s.FullSmallPxNow = fsp;
                _s.AtlasEpoch = -1;
                if (oldFtp > 0f && (faceChanged || (oldFtp != ftp && oldFtp != fsp))) TextRig.ReleaseFace(oldFace, oldFtp, FullFaceOwner);
                if (oldFsp > 0f && oldFsp != oldFtp && (faceChanged || (oldFsp != ftp && oldFsp != fsp))) TextRig.ReleaseFace(oldFace, oldFsp, FullFaceOwner);
                ThreadPool.QueueUserWorkItem(static a => TextRig.Faces(a.Face, a.Tp, a.Sp, FullFaceOwner),
                    (Face: face, Tp: ftp, Sp: fsp), preferLocal: false);
            }
        }
        if (_s.AtlasEpoch != TextRig.AtlasEpoch || _s.Text == null || _s.Small == null || _s.FullText == null || _s.FullSmall == null)
        {
            _s.AtlasEpoch = TextRig.AtlasEpoch;
            _s.Text = TextRig.BakedFace(_s.Typeface, _s.TextPxNow) ?? TextRig.Atlas;
            _s.Small = TextRig.BakedFace(_s.Typeface, _s.SmallPxNow) ?? _s.Text;
            _s.FullText = TextRig.BakedFace(_s.Typeface, _s.FullTextPxNow) ?? _s.Text;
            _s.FullSmall = TextRig.BakedFace(_s.Typeface, _s.FullSmallPxNow) ?? _s.Small;
            if (_s.Text == null || _s.Small == null || _s.FullText == null || _s.FullSmall == null) return false;
            _s.Chrome ??= new VertexBatch(_s.FullText.SolidU, _s.FullText.SolidV);
            _s.MapBg ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
            _s.MapFg ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
            _s.Bezel ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
            _s.Tip ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
        }
        return _s.Chrome != null && _s.MapBg != null && _s.MapFg != null && _s.Bezel != null && _s.Tip != null;
    }

    private static float FacePx(float basePx, float scale) => Math.Clamp(MathF.Round(basePx * scale), 8f, 48f);
    private static float Halo => TextStyle.HaloOf(MapKnobs.Text.Outline.V, _s.SmallPxNow > 0f ? _s.SmallPxNow : SmallPx);
    private static float FullHalo => TextStyle.HaloOf(MapKnobs.Text.Outline.V, _s.FullSmallPxNow > 0f ? _s.FullSmallPxNow : SmallPx);
    private static int GetModState() => EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;
    private static double NowSec() => (double)Stopwatch.GetTimestamp() / Stopwatch.Frequency;

    private sealed class MapChord : IChordConsumer
    {
        public int Priority => 35;
        public bool WantsKey(int key)
            => _s.Ready && MapKnobs.Enabled.V && GameGate.InGame && !Native.ModalPanelUp()
               && _s.MinimapKeyCode != 0 && _s.MinimapKeyCode == key;

        public void Fire(uint key, int sdlMods)
        {
            if (_s.MinimapKeyCode > 0 && key == (uint)_s.MinimapKeyCode && KeyNames.ModsMatch(sdlMods, _s.MinimapKeyMods))
                MapKnobs.Minimap.Set(!MapKnobs.Minimap.Own);
        }

        public void FireMouse(int button, int sdlMods)
        {
            if (_s.MinimapKeyCode < 0 && -button == _s.MinimapKeyCode && KeyNames.ModsMatch(sdlMods, _s.MinimapKeyMods))
                MapKnobs.Minimap.Set(!MapKnobs.Minimap.Own);
        }
    }
}
