using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Map;

/// <summary>One live map pin read from <c>CNWCArea.MapPins</c> (both module/area pins and player pins).</summary>
internal struct MapPinEntry
{
    public uint PinId;
    public bool IsPlayer;
    public float Wx, Wy, Wz;
    public string DisplayNote;
    public string TitleLine;
}

/// <summary>One party member or associate in the current area, read from <c>CPanelPartyBar</c>.</summary>
internal struct PartyMarker
{
    public uint ObjectId;
    public uint MasterId;
    public bool IsOwnAssociate;
    public float Wx, Wy, Wz;
    public int Hp, MaxHp;
    public string Name;
}

/// <summary>One explored area-transition door or trigger in the current area.</summary>
internal struct TransitionMarker
{
    public uint ObjectId;
    public bool IsDoor;
    public float Wx, Wy;
    public string Name;
}

/// <summary>Zero-alloc per-frame snapshot of the live area, tile grid, pins, party, transitions, and camera.</summary>
internal sealed class MapSnapshot
{
    public const int MaxTiles = 1024;
    public const uint ObjectInvalid = 0x7F00_0000;  // not-an-offset: engine OBJECT_INVALID

    public bool Valid;
    public bool HasTileData;
    public IntPtr GuiPtr;
    public IntPtr AreaPtr;
    public uint AreaId;
    public string AreaResRef = "";
    public string AreaName = "";
    public int TileW, TileH;
    public uint AreaFlags;
    public byte Hour;

    public uint PlayerId;
    public float PlayerX, PlayerY, PlayerZ;
    public float PlayerFacingRad;
    public float CameraRotRad;
    public float CameraConeRad;
    public float MoveBlend;
    public bool CanDmJump;
    public bool HudToggledOff;

    public int ExploredCount;
    public readonly byte[] ExploredBits = new byte[MaxTiles];
    public readonly byte[] TileOrient = new byte[MaxTiles];
    public readonly int[] TileIds = new int[MaxTiles];
    public readonly short[] TileIconIdx = new short[MaxTiles];
    public readonly List<string> UniqueIcons = new(64);
    public readonly Dictionary<string, short> IconLookup = new(64, StringComparer.OrdinalIgnoreCase);
    public int[] UniqueIconTids = new int[64];

    public readonly List<MapPinEntry> Pins = new(64);
    public readonly List<PartyMarker> Party = new(16);
    public readonly List<TransitionMarker> Transitions = new(32);

    // Internal caches so steady frames allocate nothing.
    internal IntPtr LastAreaNameBuf;
    internal uint LastAreaNameLen;
    internal float LastPlayerX, LastPlayerY;
    internal double LastSampleSec;
    internal double LastTransitionScanSec;
    internal readonly Dictionary<uint, (IntPtr Buf, uint Len, string Name)> PartyNameCache = new(16);
    internal readonly Dictionary<uint, string> TransitionNameCache = new(32);
    internal readonly Dictionary<uint, (IntPtr Buf, uint Len, string Display, string Title)> PinTextCache = new(64);
    internal int LastExploredForTransitions = -1;

    public bool IsInterior => (AreaFlags & 1u) != 0;
    public float AreaWidthM => TileW * 10f;
    public float AreaHeightM => TileH * 10f;

    public void Clear()
    {
        Valid = false;
        HasTileData = false;
        AreaId = 0;
        AreaPtr = IntPtr.Zero;
        TileW = TileH = 0;
        ExploredCount = 0;
        Pins.Clear();
        Party.Clear();
        Transitions.Clear();
        PartyNameCache.Clear();
        TransitionNameCache.Clear();
        PinTextCache.Clear();
    }

    public bool IsTileExplored(float wx, float wy)
    {
        if (TileW <= 0 || TileH <= 0) return false;
        int tx = (int)MathF.Floor(wx * 0.1f);
        int ty = (int)MathF.Floor(wy * 0.1f);
        if ((uint)tx >= (uint)TileW || (uint)ty >= (uint)TileH) return false;
        int idx = ty * TileW + tx;
        return ExploredBits[idx] != 0;
    }
}

/// <summary>Safe engine snapshot reader and Rust hook/wire-protocol bridge for CX Map.</summary>
internal static unsafe class MapNative
{
    // Vanilla GUIEvent constants (CGuiInGame::NotifyServerAboutGuiEvent).
    internal const int GuiEventMapPinClick = 7;
    internal const int GuiEventMapOpen = 8;
    internal const int GuiEventMapClose = 9;
    internal const int GuiEventDisabledPanelAttemptOpen = 14;
    internal const int GuiPanelMinimap = 2;

    // Engine object type bytes (CNWCObject.Type).
    private const byte ObjTypeTrigger = 7;
    private const byte ObjTypeDoor = 10;

    internal static bool Attach(ExtenderLog log, HookService hooks)
    {
        var cbs = new CxMapCallbacks
        {
            OnToggle = (nuint)(delegate* unmanaged<void>)&OnToggleCb,
            OnPopup = (nuint)(delegate* unmanaged<void>)&OnPopupCb,
            OnPanelDisabled = (nuint)(delegate* unmanaged<nint, uint, byte, void>)&OnPanelDisabledCb,
            OnCloseModals = (nuint)(delegate* unmanaged<void>)&OnCloseModalsCb,
            OnAreaTransition = (nuint)(delegate* unmanaged<void>)&OnAreaTransitionCb,
        };
        bool ok = RustHost.MapHooksAttach(hooks, in cbs);
        if (!ok) log.Info("MapNative: failed to attach map hooks");
        return ok;
    }

    [UnmanagedCallersOnly]
    private static void OnToggleCb()
    {
        try { MapService.OnEngineToggleMap(); }
        catch (Exception ex) { MapService.LogCallbackError("OnToggle", ex); }
    }

    [UnmanagedCallersOnly]
    private static void OnPopupCb()
    {
        try { MapService.OnEnginePopupMap(); }
        catch (Exception ex) { MapService.LogCallbackError("OnPopup", ex); }
    }

    [UnmanagedCallersOnly]
    private static void OnPanelDisabledCb(nint gui, uint target, byte disabled)
    {
        try { MapService.OnEnginePanelDisabled(gui, target, disabled != 0); }
        catch (Exception ex) { MapService.LogCallbackError("OnPanelDisabled", ex); }
    }

    [UnmanagedCallersOnly]
    private static void OnCloseModalsCb()
    {
        try { MapService.OnCloseModals(); }
        catch (Exception ex) { MapService.LogCallbackError("OnCloseModals", ex); }
    }

    [UnmanagedCallersOnly]
    private static void OnAreaTransitionCb()
    {
        try { MapService.OnAreaTransition(); }
        catch (Exception ex) { MapService.LogCallbackError("OnAreaTransition", ex); }
    }

    internal static void CloseStockMapIfOpen(IntPtr gui)
    {
        if (gui != IntPtr.Zero) RustHost.MapCloseStockIfOpen(gui);
    }

    internal static void NotifyMapOpen(IntPtr gui)
        => RustHost.MapNotifyGuiEvent(gui, GuiEventMapOpen, 0, MapSnapshot.ObjectInvalid);

    internal static void NotifyMapClose(IntPtr gui)
        => RustHost.MapNotifyGuiEvent(gui, GuiEventMapClose, 0, MapSnapshot.ObjectInvalid);

    internal static void NotifyPinClick(IntPtr gui, uint pinId)
        => RustHost.MapNotifyGuiEvent(gui, GuiEventMapPinClick, 0, pinId);

    internal static void NotifyDisabledOpenAttempt(IntPtr gui)
        => RustHost.MapNotifyGuiEvent(gui, GuiEventDisabledPanelAttemptOpen, GuiPanelMinimap, MapSnapshot.ObjectInvalid);

    /// <summary>Send <c>0x20/0x02</c> (add player pin). Does not fabricate a local pin; server echo adds it if persisted.</summary>
    internal static bool SendPinAdd(float wx, float wy, float wz, string displayText)
    {
        byte[] raw = Native.EngineBytes(displayText ?? "");
        return RustHost.MapSendPinAdd(wx, wy, wz, raw);
    }

    /// <summary>Update live player pin locally by <paramref name="pinId"/> and send <c>0x20/0x05</c> (change player pin).</summary>
    internal static bool SendPinEdit(MapSnapshot snap, uint pinId, float wx, float wy, float wz, string displayText)
    {
        byte[] raw = Native.EngineBytes(displayText ?? "");
        snap.PinTextCache.Remove(pinId);
        RustHost.MapLocalUpdatePin(pinId, wx, wy, wz, raw);
        return RustHost.MapSendPinChange(wx, wy, wz, raw, pinId);
    }

    /// <summary>Remove pin locally and send <c>0x20/0x03</c> (remove player pin).</summary>
    internal static bool SendPinDelete(IntPtr areaPtr, uint pinId)
    {
        if (areaPtr != IntPtr.Zero) RustHost.MapLocalRemovePin(areaPtr, pinId);
        return RustHost.MapSendPinRemove(pinId);
    }

    internal static bool DmJump(uint areaId, float wx, float wy, float wz, bool allPlayers)
        => RustHost.MapSendDmGoto(areaId, wx, wy, wz, allPlayers);

    internal static bool WalkTo(float wx, float wy, float wz)
        => RustHost.MapWalkToPoint(wx, wy, wz);

    /// <summary>Populate <paramref name="snap"/> from live engine memory. Zero allocations on steady frames.</summary>
    internal static bool FillSnapshot(MapSnapshot snap, double nowSec, bool scanTransitions)
    {
        CClientExoApp app = LiveApp();
        if (app.IsNull) { snap.Clear(); return false; }

        CClientExoAppInternal intern = app.Internal;
        if (intern.IsNull) { snap.Clear(); return false; }

        CGuiInGame gui = intern.InGameGui;
        snap.GuiPtr = gui.Ptr;
        snap.HudToggledOff = !gui.IsNull && gui.ToggledOff != 0;

        CNWCModule mod = app.GetModule();
        if (mod.IsNull) { snap.Clear(); return false; }

        CNWCArea area = mod.CurrentArea;
        if (area.IsNull) { snap.Clear(); return false; }

        uint areaId = area.Id;
        int tw = area.TileWidth;
        int th = area.TileHeight;
        if (areaId == 0 || areaId == MapSnapshot.ObjectInvalid || tw <= 0 || th <= 0 || tw > 32 || th > 32)
        {
            snap.Clear();
            return false;
        }

        bool areaChanged = snap.AreaId != areaId || snap.AreaPtr != area.Ptr || snap.TileW != tw || snap.TileH != th;
        snap.AreaPtr = area.Ptr;
        snap.AreaId = areaId;
        snap.TileW = tw;
        snap.TileH = th;
        snap.AreaFlags = area.Flags;
        snap.Hour = (byte)Math.Clamp(mod.Hour, 0, 23);

        if (areaChanged)
        {
            snap.AreaResRef = ReadResRef(area.Resref);
            snap.UniqueIcons.Clear();
            snap.IconLookup.Clear();
            snap.PinTextCache.Clear();
            snap.PartyNameCache.Clear();
            snap.TransitionNameCache.Clear();
            snap.Transitions.Clear();
            snap.LastAreaNameBuf = IntPtr.Zero;
            snap.LastAreaNameLen = 0;
            snap.LastExploredForTransitions = -1;
            Array.Fill(snap.TileIds, -1);
            Array.Fill(snap.TileIconIdx, (short)-1);
        }

        // Area display name (only decode when buffer pointer or length changed).
        ref ExoStringRec nameRec = ref area.Name;
        if ((IntPtr)nameRec.Buf != snap.LastAreaNameBuf || nameRec.Len != snap.LastAreaNameLen)
        {
            snap.LastAreaNameBuf = (IntPtr)nameRec.Buf;
            snap.LastAreaNameLen = nameRec.Len;
            string rawName = nameRec.Text;
            snap.AreaName = string.IsNullOrWhiteSpace(rawName) ? snap.AreaResRef : Native.EngineText(rawName);
        }

        // Player position & orientation.
        uint pcId = intern.PlayerCreatureId;
        snap.PlayerId = pcId;
        if (pcId != 0 && pcId != MapSnapshot.ObjectInvalid)
        {
            CGameObject go = app.GetGameObject(pcId);
            if (!go.IsNull)
            {
                var obj = new CNWCObject(go.Ptr);
                Vector3 pos = obj.Position;
                Vector3 ori = obj.Orientation;
                snap.PlayerX = pos.X;
                snap.PlayerY = pos.Y;
                snap.PlayerZ = pos.Z;
                if (ori.X * ori.X + ori.Y * ori.Y > 1e-6f)
                    snap.PlayerFacingRad = MathF.Atan2(ori.X, ori.Y);
            }
        }

        // Smooth movement detection for minimap MoveFade.
        float dt = snap.LastSampleSec > 0 ? Math.Clamp((float)(nowSec - snap.LastSampleSec), 0f, 0.25f) : 0f;
        if (areaChanged || snap.LastSampleSec <= 0)
        {
            snap.LastPlayerX = snap.PlayerX;
            snap.LastPlayerY = snap.PlayerY;
            snap.MoveBlend = 0f;
        }
        else if (dt > 1e-4f)
        {
            float dx = snap.PlayerX - snap.LastPlayerX;
            float dy = snap.PlayerY - snap.LastPlayerY;
            float speed = MathF.Sqrt(dx * dx + dy * dy) / dt;
            float target = speed > 0.45f ? 1f : 0f;
            float rate = target > snap.MoveBlend ? 5f : 2.5f;
            snap.MoveBlend += (target - snap.MoveBlend) * MathF.Min(1f, dt * rate);
            snap.LastPlayerX = snap.PlayerX;
            snap.LastPlayerY = snap.PlayerY;
        }
        snap.LastSampleSec = nowSec;

        // Camera orientation (works on both Alloy and Vanilla).
        ReadCameraAngles(mod, out snap.CameraRotRad, out snap.CameraConeRad);

        snap.CanDmJump = RustHost.MapCanDmJump();

        // Tile grid scan (<= 1024 tiles, zero alloc).
        ReadTiles(area, snap, tw, th, areaChanged);

        // Resolve unique tile icon TIDs once per frame (never cached across frames!).
        if (snap.UniqueIconTids.Length < snap.UniqueIcons.Count)
            snap.UniqueIconTids = new int[Math.Max(64, snap.UniqueIcons.Count * 2)];
        for (int i = 0; i < snap.UniqueIcons.Count; i++)
            snap.UniqueIconTids[i] = TextRig.ResolveTextureTid(snap.UniqueIcons[i]);

        // Map pins (full untruncated notes for legacy servers using pins as free-text inputs).
        ReadMapPins(area, snap);

        // Party members & own associates in this area.
        ReadParty(gui, areaId, pcId, snap);

        // Explored area transitions (throttled ~4 Hz or on exploration change).
        if (scanTransitions && (areaChanged
            || snap.ExploredCount != snap.LastExploredForTransitions
            || nowSec - snap.LastTransitionScanSec >= 0.25))
        {
            snap.LastTransitionScanSec = nowSec;
            snap.LastExploredForTransitions = snap.ExploredCount;
            ReadExploredTransitions(app, area, snap);
        }
        else if (!scanTransitions)
        {
            snap.Transitions.Clear();
        }

        snap.Valid = true;
        return true;
    }

    private static CClientExoApp LiveApp()
    {
        IntPtr sym = Native.Sym(SymbolMap.AppManager);
        if (sym == IntPtr.Zero) return default;
        IntPtr mgr = *(IntPtr*)sym;
        if (mgr == IntPtr.Zero) return default;
        return new CClientExoApp(*(IntPtr*)mgr);
    }

    private static void ReadCameraAngles(CNWCModule mod, out float mapRotRad, out float coneRad)
    {
        // Under Alloy, FrameInputs.SceneCamFwd is updated from DbCamera.RotOf every frame.
        if (Renderer.On)
        {
            Vector3 fwd = FrameInputs.SceneCamFwd;
            float len2 = fwd.X * fwd.X + fwd.Y * fwd.Y;
            if (len2 > 1e-4f)
            {
                // Forward direction on XY map plane: clockwise heading from North (+Y) is atan2(fx, fy).
                // Rotating the map so camera-forward points UP uses rot = -heading = atan2(-fx, fy).
                coneRad = MathF.Atan2(fwd.X, fwd.Y);
                mapRotRad = -coneRad;
                return;
            }
        }
        // Vanilla (or Alloy straight-down fallback): derive horizontal right vector from Camera.Rot quaternion.
        CX.Engine.Camera cam = mod.Camera;
        if (!cam.IsNull)
        {
            Quat q = cam.Rot;
            float rx = 1f - 2f * (q.Y * q.Y + q.Z * q.Z);
            float ry = 2f * (q.X * q.Y + q.W * q.Z);
            if (rx * rx + ry * ry > 1e-5f)
            {
                // Camera horizontal forward is (-ry, rx) -> clockwise heading from North is atan2(-ry, rx).
                coneRad = MathF.Atan2(-ry, rx);
                mapRotRad = -coneRad;
                return;
            }
        }
        mapRotRad = 0f;
        coneRad = 0f;
    }

    private static void ReadTiles(CNWCArea area, MapSnapshot snap, int tw, int th, bool forceIcons)
    {
        CNWTile tiles = area.Tiles;
        int count = tw * th;
        int exploredN = 0;
        if (tiles.IsNull)
        {
            snap.HasTileData = false;
            snap.ExploredCount = 0;
            Array.Clear(snap.ExploredBits, 0, count);
            return;
        }
        snap.HasTileData = true;

        for (int i = 0; i < count; i++)
        {
            CNWTile t = tiles[i];
            byte exp = t.Explored != 0 ? (byte)1 : (byte)0;
            snap.ExploredBits[i] = exp;
            exploredN += exp;
            snap.TileOrient[i] = (byte)(t.Orientation & 3);

            int tidVal = t.Id;
            if (forceIcons || snap.TileIds[i] != tidVal || snap.TileIconIdx[i] == -1)
            {
                snap.TileIds[i] = tidVal;
                CNWTileData td = t.TileData;
                if (!td.IsNull)
                {
                    string icon = ReadResRef(td.MapIcon);
                    if (icon.Length > 0)
                    {
                        if (!snap.IconLookup.TryGetValue(icon, out short idx))
                        {
                            idx = (short)snap.UniqueIcons.Count;
                            snap.UniqueIcons.Add(icon);
                            snap.IconLookup[icon] = idx;
                        }
                        snap.TileIconIdx[i] = idx;
                    }
                    else
                    {
                        snap.TileIconIdx[i] = -2;
                    }
                }
                else
                {
                    snap.TileIconIdx[i] = -2;
                }
            }
        }
        snap.ExploredCount = exploredN;
    }

    /// <summary>The most map pins one read takes from an area, and so the most ids the pin-text cache keeps.</summary>
    private const int MaxPinsRead = 512;

    private static void ReadMapPins(CNWCArea area, MapSnapshot snap)
    {
        snap.Pins.Clear();
        int count = area.MapPinCount;
        IntPtr listPtr = area.MapPins;
        if (listPtr == IntPtr.Zero || count <= 0) return;
        if (count > MaxPinsRead) count = MaxPinsRead;
        // One pass caches at most MaxPinsRead ids, so more than that means ids the area no longer holds: a server
        // cycling pin ids within one area would otherwise grow the cache until the area changes.
        if (snap.PinTextCache.Count > MaxPinsRead) snap.PinTextCache.Clear();

        IntPtr* arr = (IntPtr*)listPtr;
        for (int i = 0; i < count; i++)
        {
            IntPtr p = arr[i];
            if (p == IntPtr.Zero) continue;
            var pin = new CNWCMapPin(p);
            if (pin.Enabled == 0) continue;

            uint pinId = pin.Id;
            Vector3 pos = pin.AsObject.Position;
            ref ExoStringRec noteRec = ref pin.Note;
            IntPtr buf = (IntPtr)noteRec.Buf;
            uint len = noteRec.Len;

            string display;
            string title;
            if (snap.PinTextCache.TryGetValue(pinId, out var cached) && cached.Buf == buf && cached.Len == len)
            {
                display = cached.Display;
                title = cached.Title;
            }
            else
            {
                display = Native.EngineText(noteRec.Text);
                title = FirstLineSummary(display, 64);
                snap.PinTextCache[pinId] = (buf, len, display, title);
            }

            snap.Pins.Add(new MapPinEntry
            {
                PinId = pinId,
                IsPlayer = pin.IsPlayer != 0,
                Wx = pos.X,
                Wy = pos.Y,
                Wz = pos.Z,
                DisplayNote = display,
                TitleLine = title,
            });
        }
    }

    private static void ReadParty(CGuiInGame gui, uint areaId, uint pcId, MapSnapshot snap)
    {
        snap.Party.Clear();
        if (gui.IsNull) return;
        CPanelPartyBar bar = gui.PartyBarPanel;
        if (bar.IsNull) return;

        int count = bar.MemberCount;
        IntPtr ptr = bar.Members;
        if (ptr == IntPtr.Zero || count <= 0) return;
        if (count > 64) count = 64;

        IntPtr* arr = (IntPtr*)ptr;
        for (int i = 0; i < count; i++)
        {
            IntPtr mp = arr[i];
            if (mp == IntPtr.Zero) continue;
            var m = new CPanelPartyMember(mp);
            uint oid = m.ObjectId;
            if (oid == 0 || oid == MapSnapshot.ObjectInvalid || oid == pcId) continue;
            if (m.AreaId != areaId) continue;

            Vector3 pos = m.Pos;
            ref ExoStringRec nameRec = ref m.Name;
            IntPtr buf = (IntPtr)nameRec.Buf;
            uint len = nameRec.Len;
            string name;
            if (snap.PartyNameCache.TryGetValue(oid, out var cached) && cached.Buf == buf && cached.Len == len)
            {
                name = cached.Name;
            }
            else
            {
                name = Native.EngineText(nameRec.Text);
                if (name.Length == 0) name = "Party Member";
                snap.PartyNameCache[oid] = (buf, len, name);
            }

            uint master = m.MasterId;
            snap.Party.Add(new PartyMarker
            {
                ObjectId = oid,
                MasterId = master,
                IsOwnAssociate = master != 0 && master != MapSnapshot.ObjectInvalid && master == pcId,
                Wx = pos.X,
                Wy = pos.Y,
                Wz = pos.Z,
                Hp = m.Hp,
                MaxHp = m.MaxHp,
                Name = name,
            });
        }
    }

    private static void ReadExploredTransitions(CClientExoApp app, CNWCArea area, MapSnapshot snap)
    {
        snap.Transitions.Clear();
        int count = area.ObjectCount;
        IntPtr listPtr = area.ObjectIds;
        if (listPtr == IntPtr.Zero || count <= 0) return;
        if (count > 4096) count = 4096;

        uint* ids = (uint*)listPtr;
        for (int i = 0; i < count; i++)
        {
            uint oid = ids[i];
            if (oid == 0 || oid == MapSnapshot.ObjectInvalid) continue;
            CGameObject go = app.GetGameObject(oid);
            if (go.IsNull) continue;
            var obj = new CNWCObject(go.Ptr);
            byte kind = obj.Type;
            if (kind != ObjTypeDoor && kind != ObjTypeTrigger) continue;

            float wx, wy;
            bool isDoor = kind == ObjTypeDoor;
            if (isDoor)
            {
                var door = new CNWCDoor(go.Ptr);
                if (door.AreaTransition == 0) continue;
                Vector3 pos = obj.Position;
                wx = pos.X; wy = pos.Y;
            }
            else
            {
                var trig = new CNWCTrigger(go.Ptr);
                if (trig.AreaTransition == 0) continue;
                int vc = trig.VertexCount;
                IntPtr vp = trig.Vertices;
                if (vc > 0 && vc <= 64 && vp != IntPtr.Zero)
                {
                    Vector3* verts = (Vector3*)vp;
                    float sx = 0f, sy = 0f;
                    for (int k = 0; k < vc; k++) { sx += verts[k].X; sy += verts[k].Y; }
                    wx = sx / vc; wy = sy / vc;
                }
                else
                {
                    Vector3 pos = obj.Position;
                    wx = pos.X; wy = pos.Y;
                }
            }

            // Never leak unexplored transitions through fog of war!
            if (!snap.IsTileExplored(wx, wy)) continue;

            if (!snap.TransitionNameCache.TryGetValue(oid, out string? name))
            {
                name = Native.EngineText(Native.ObjectName(oid));
                if (string.IsNullOrWhiteSpace(name)) name = isDoor ? "Area Transition" : "Transition";
                snap.TransitionNameCache[oid] = name;
            }

            snap.Transitions.Add(new TransitionMarker
            {
                ObjectId = oid,
                IsDoor = isDoor,
                Wx = wx,
                Wy = wy,
                Name = name,
            });
            if (snap.Transitions.Count >= 64) break;
        }
    }

    internal static string ReadResRef(Span<byte> bytes)
    {
        int n = 0;
        while (n < bytes.Length && bytes[n] != 0) n++;
        return n == 0 ? "" : Encoding.Latin1.GetString(bytes[..n]).Trim();
    }

    internal static string FirstLineSummary(string text, int maxChars)
    {
        if (string.IsNullOrEmpty(text)) return "(empty pin)";
        int nl = text.IndexOf('\n');
        ReadOnlySpan<char> line = nl >= 0 ? text.AsSpan(0, nl) : text.AsSpan();
        line = line.Trim();
        if (line.Length == 0) return "(multiline note)";
        if (line.Length <= maxChars) return new string(line);
        return string.Concat(line[..(maxChars - 1)], "…");
    }
}
