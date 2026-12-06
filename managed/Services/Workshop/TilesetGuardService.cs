using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>
/// Intercepts out-of-range <c>CNWTileSet::GetTileData</c> lookups (which otherwise store <c>NULL</c> into
/// <c>CNWCTile::m_pTileData</c> and crash in <c>CNWCTile::LoadModel</c>), substitutes tile 0 so the area can
/// finish loading, and displays a diagnostic modal identifying the active <c>.set</c> source and culprit mods.
/// </summary>
public sealed unsafe class TilesetGuardService : IExtenderService
{
    private const int TileSetGetPriority = 50;
    private const int AreaLoadPriority = 50;
    private const int GetTileDataPriority = 200;
    private const ushort SetResType = 2013; // not-an-offset: NWN ResType SET (0x7dd)
    private const string FaceOwner = "TilesetGuardModal";

    private sealed class PendingMismatch
    {
        public string Tileset = "";
        public int TileCount;
        public int MinBadId;
        public int MaxBadId;
        public int Hits;
    }

    private sealed class GuardState
    {
        public ExtenderLog? Log;
        public TileSetGetFn* TileSetGetSlot;
        public AreaLoadAreaFn* AreaLoadSlot;
        public TileSetGetTileDataFn* GetTileDataSlot;
        public readonly Dictionary<IntPtr, string> TilesetNames = new();
        public bool InAreaLoad;
        public PendingMismatch? Pending;
        public readonly TilesetWarningModal Modal = new();
        public Window? ModalWin;
        public VertexBatch? Batch;
        public GlyphAtlas? BodyFace;
        public GlyphAtlas? SmallFace;
        public float BodyPx, SmallPx;
        public int AtlasEpoch = -1;
    }

    private static readonly GuardState _s = new();

    public int InitOrder => 260;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        SelfCheckGuard.Run("TilesetGuardService.SelfCheck", log, () => SelfCheck(log));

        if (!SymbolMap.Require(log, "TilesetGuard", SymbolMap.TileSetGetTileData, SymbolMap.AreaLoadArea)
            || !EngineLayout.Require(log, "TilesetGuard", "CNWTileSet"))
            return;

        _s.GetTileDataSlot = hooks.ChainTileSetGetTileData(&OnTileGetData, GetTileDataPriority);
        _s.AreaLoadSlot = hooks.ChainAreaLoadArea(&OnLoadArea, AreaLoadPriority);
        if (SymbolMap.Require(log, "TilesetGuard", SymbolMap.TileSetGet))
            _s.TileSetGetSlot = hooks.ChainTileSetGet(&OnGetTileSet, TileSetGetPriority);

        if (_s.GetTileDataSlot == null || _s.AreaLoadSlot == null)
        {
            log.Always("TilesetGuard: hook chain refused -- out-of-range tile lookups will not be guarded");
            return;
        }

        _s.Modal.OnOpenModManager = WorkshopService.OpenManager;
        _s.ModalWin = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            HitTestOverride = static (px, py) => _s.Modal.Open,
            EscArea = static () => _s.Modal.Open ? (_s.Modal.X, _s.Modal.Y, _s.Modal.W, _s.Modal.H) : null,
            OnMouseMotion = static (x, y) => _s.Modal.OnMouseMotion(x, y),
            OnMouseButton = static (down, button, x, y) => _s.Modal.OnMouseButton(down, button, x, y),
            OnKey = static (sdlKey, _) => _s.Modal.OnKey(sdlKey),
            DrawContent = DrawModal,
        };
        log.Info("TilesetGuard: guarding CNWTileSet::GetTileData against out-of-range TileID crashes");
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnGetTileSet(IntPtr mgr, IntPtr resref)
    {
        IntPtr ts = (*_s.TileSetGetSlot)(mgr, resref);
        if (ts != IntPtr.Zero && resref != IntPtr.Zero)
        {
            string name = ReadResRefAscii(resref);
            if (name.Length > 0) _s.TilesetNames[ts] = name;
        }
        return ts;
    }

    [UnmanagedCallersOnly]
    private static int OnLoadArea(IntPtr area, IntPtr camera, IntPtr loadscreen)
    {
        bool outer = !_s.InAreaLoad;
        if (outer)
        {
            _s.InAreaLoad = true;
            _s.Pending = null;
        }
        try
        {
            return (*_s.AreaLoadSlot)(area, camera, loadscreen);
        }
        finally
        {
            if (outer)
            {
                _s.InAreaLoad = false;
                PendingMismatch? p = _s.Pending;
                _s.Pending = null;
                if (p != null) PresentMismatch(p);
            }
        }
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnTileGetData(IntPtr tileSet, int id)
    {
        IntPtr td = (*_s.GetTileDataSlot)(tileSet, id);
        if (td != IntPtr.Zero || tileSet == IntPtr.Zero) return td;
        return HandleMissingTile(tileSet, id);
    }

    private static IntPtr HandleMissingTile(IntPtr tileSet, int id)
    {
        int tileCount = new CNWTileSet(tileSet).TileCount;
        string tilesetName = _s.TilesetNames.TryGetValue(tileSet, out string? known) ? known : "unknown";

        PendingMismatch p = _s.Pending ??= new PendingMismatch
        {
            Tileset = tilesetName,
            TileCount = tileCount,
            MinBadId = id,
            MaxBadId = id,
            Hits = 0,
        };
        if (id < p.MinBadId) p.MinBadId = id;
        if (id > p.MaxBadId) p.MaxBadId = id;
        p.Hits++;

        IntPtr fallback = tileCount > 0 && id != 0 ? (*_s.GetTileDataSlot)(tileSet, 0) : IntPtr.Zero;
        if (p.Hits == 1)
        {
            _s.Log?.Always(
                $"TilesetGuard: intercepted NULL CNWTileSet::GetTileData for '{tilesetName}' "
                + $"(TileID {id} >= TILES {tileCount}) -- "
                + (fallback != IntPtr.Zero ? "substituted tile 0 to prevent crash" : "no fallback tile available"));
        }

        if (!_s.InAreaLoad)
        {
            _s.Pending = null;
            PresentMismatch(p);
        }
        return fallback;
    }

    private static void PresentMismatch(PendingMismatch p)
    {
        string rawKeyTable = ResolveWinningSetKeyTable(p.Tileset);
        string culpritsRaw = RustHost.WorkshopFindTilesetCulprits(p.Tileset);
        List<TilesetCulprit> culprits = ParseCulprits(culpritsRaw);
        string winningSource = FormatWinningSource(rawKeyTable, culprits, p.Tileset);

        var sb = new StringBuilder(256);
        sb.Append($"TilesetGuard: area loaded with {p.Hits} substituted tile(s) in '{p.Tileset}' ")
          .Append($"(TileIDs {p.MinBadId}..{p.MaxBadId} >= TILES {p.TileCount}); ")
          .Append($"active {p.Tileset}.set source: {winningSource}");
        if (culprits.Count > 0)
        {
            sb.Append("; matching mods: ");
            for (int i = 0; i < Math.Min(culprits.Count, 5); i++)
            {
                if (i > 0) sb.Append(", ");
                sb.Append('[').Append(culprits[i].Badge).Append("] ").Append(culprits[i].Title);
            }
        }
        _s.Log?.Always(sb.ToString());

        _s.Modal.Show(new TilesetMismatchReport
        {
            Tileset = p.Tileset,
            TileCount = p.TileCount,
            MinBadTileId = p.MinBadId,
            MaxBadTileId = p.MaxBadId,
            BadTileHits = p.Hits,
            WinningSource = winningSource,
            CanOpenModManager = WorkshopKnobs.Enabled.Boot,
            Culprits = culprits,
        });
    }

    private static string ResolveWinningSetKeyTable(string tileset)
    {
        if (string.IsNullOrEmpty(tileset) || tileset == "unknown" || !ResLocate.Attach(out _))
            return "";
        byte* buf = stackalloc byte[17];
        int n = Math.Min(tileset.Length, 16);
        for (int i = 0; i < n; i++) buf[i] = (byte)tileset[i];
        buf[n] = 0;
        if (!ResLocate.Find(buf, SetResType, out IntPtr tablePtr, out _) || tablePtr == IntPtr.Zero)
            return "";
        byte* namePtr = (byte*)new CExoKeyTable(tablePtr).Name;
        if (namePtr == null) return "";
        int len = 0;
        while (len < 256 && namePtr[len] != 0) len++;
        return len == 0 ? "" : Encoding.UTF8.GetString(namePtr, len);
    }

    private static string ReadResRefAscii(IntPtr resrefPtr)
    {
        byte* p = (byte*)resrefPtr;
        int len = 0;
        while (len < 16 && p[len] != 0) len++;
        if (len == 0) return "";
        Span<char> chars = stackalloc char[16];
        for (int i = 0; i < len; i++)
        {
            byte b = p[i];
            chars[i] = b is >= (byte)'A' and <= (byte)'Z' ? (char)(b + 32) : (char)b;
        }
        return new string(chars[..len]);
    }

    internal static List<TilesetCulprit> ParseCulprits(string raw)
    {
        var list = new List<TilesetCulprit>();
        if (string.IsNullOrEmpty(raw)) return list;
        int start = 0;
        while (start < raw.Length)
        {
            int nl = raw.IndexOf('\n', start);
            int end = nl < 0 ? raw.Length : nl;
            if (end > start)
            {
                string line = raw.Substring(start, end - start).TrimEnd('\r');
                string[] parts = line.Split('\t');
                if (parts.Length >= 5)
                {
                    bool providesSet = string.Equals(parts[0], "SET", StringComparison.Ordinal);
                    list.Add(new TilesetCulprit(providesSet, parts[1], parts[2], parts[3], parts[4]));
                }
            }
            if (nl < 0) break;
            start = nl + 1;
        }
        return list;
    }

    internal static string FormatWinningSource(string rawKeyTable, List<TilesetCulprit> culprits, string tileset)
    {
        if (string.IsNullOrWhiteSpace(rawKeyTable)) return "unknown";
        string trimmed = rawKeyTable.Trim();
        string noColon = trimmed.TrimEnd(':');

        if (noColon.StartsWith("CXWS_", StringComparison.OrdinalIgnoreCase))
        {
            string wsId = noColon.Substring(5);
            string uid = "ws:" + wsId;
            for (int i = 0; i < culprits.Count; i++)
            {
                if (string.Equals(culprits[i].Uid, uid, StringComparison.OrdinalIgnoreCase))
                    return $"Steam Workshop #{wsId} ({culprits[i].Title})";
            }
            return $"Steam Workshop #{wsId}";
        }
        if (noColon.Equals("OVERRIDE", StringComparison.OrdinalIgnoreCase))
            return $"Local override/ ({tileset}.set)";
        if (noColon.Equals("DEVELOPMENT", StringComparison.OrdinalIgnoreCase))
            return $"Local development/ ({tileset}.set)";
        if (trimmed.StartsWith("HAK:", StringComparison.OrdinalIgnoreCase))
            return $"Module HAK ({trimmed.Substring(4)})";
        if (trimmed.StartsWith("HD0INSTALL:", StringComparison.OrdinalIgnoreCase))
            return $"Stock game data ({trimmed.Substring(11)})";
        if (noColon.Length == 40 && IsLowerHex(noColon))
            return $"Server NWSync manifest ({noColon.Substring(0, 10)}...)";
        return trimmed;
    }

    private static bool IsLowerHex(string s)
    {
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        }
        return true;
    }

    private static void DrawModal()
    {
        if (!_s.Modal.Open) return;
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        int vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280;
        int vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720;
        float sc = Metrics.GameUiScale < 1f ? 1f : Metrics.GameUiScale;
        float wantBody = MathF.Round(16f * sc);
        float wantSmall = MathF.Round(13.5f * sc);
        if (wantBody != _s.BodyPx || wantSmall != _s.SmallPx || _s.AtlasEpoch != TextRig.AtlasEpoch)
        {
            if (_s.BodyPx > 0f && _s.BodyPx != wantBody && _s.BodyPx != wantSmall)
                TextRig.ReleaseFace(_s.BodyPx, FaceOwner);
            if (_s.SmallPx > 0f && _s.SmallPx != _s.BodyPx && _s.SmallPx != wantBody && _s.SmallPx != wantSmall)
                TextRig.ReleaseFace(_s.SmallPx, FaceOwner);
            _s.BodyPx = wantBody;
            _s.SmallPx = wantSmall;
            GlyphAtlas bodyFace = TextRig.Face(wantBody, FaceOwner) ?? TextRig.Atlas;
            int epAfter = TextRig.AtlasEpoch;
            GlyphAtlas smallFace = TextRig.Face(wantSmall, FaceOwner) ?? bodyFace;
            if (TextRig.AtlasEpoch != epAfter)
                bodyFace = TextRig.BakedFace(wantBody) ?? bodyFace;
            _s.BodyFace = bodyFace;
            _s.SmallFace = smallFace;
            _s.AtlasEpoch = TextRig.AtlasEpoch;
        }
        GlyphAtlas? body = _s.BodyFace ?? TextRig.Atlas;
        if (body == null) return;
        GlyphAtlas small = _s.SmallFace ?? body;
        VertexBatch b = _s.Batch ??= new VertexBatch(body.SolidU, body.SolidV);
        b.Reset(body.SolidU, body.SolidV);
        _s.Modal.Emit(b, body, small, vw, vh, sc);
        if (b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TilesetGuardService.SelfCheck");

        // 1. Parse culprits TSV (SET providers before ASSET-only mods).
        string raw = "SET\tWS\tws:1335795863\tVerdant Wilderness\tprovides tno01.set (+10 tileset files)\n"
                   + "ASSET\tWS\tws:2222\tRural Retexture\t5 tileset file(s)\n";
        List<TilesetCulprit> culprits = ParseCulprits(raw);
        check.Expect(culprits.Count == 2, $"parsed 2 culprits (got {culprits.Count})");
        check.Expect(culprits[0].ProvidesSet && culprits[0].Badge == "WS" && culprits[0].Title == "Verdant Wilderness",
            "first culprit is SET provider with title");
        check.Expect(!culprits[1].ProvidesSet && culprits[1].Uid == "ws:2222",
            "second culprit is ASSET-only");

        // 2. Human-readable winning KeyTable formatting.
        check.Expect(FormatWinningSource("CXWS_1335795863:", culprits, "tno01") == "Steam Workshop #1335795863 (Verdant Wilderness)",
            "CXWS_ resolves title from culprits");
        check.Expect(FormatWinningSource("OVERRIDE:", culprits, "tno01") == "Local override/ (tno01.set)",
            "OVERRIDE: formats cleanly");
        check.Expect(FormatWinningSource("HAK:cep3_core", culprits, "tno01") == "Module HAK (cep3_core)",
            "HAK: formats cleanly");
        check.Expect(FormatWinningSource("3d003fd65a20dd00676181e936d5165874c5cb79", culprits, "tno01").StartsWith("Server NWSync manifest", StringComparison.Ordinal),
            "40-hex NWSync sha1 formats cleanly");

        // 3. Modal open/emit/Escape/button interactions.
        var modal = new TilesetWarningModal();
        bool openedMods = false;
        modal.OnOpenModManager = () => openedMods = true;
        modal.Show(new TilesetMismatchReport
        {
            Tileset = "tno01",
            TileCount = 1240,
            MinBadTileId = 1272,
            MaxBadTileId = 1272,
            BadTileHits = 3,
            WinningSource = "Steam Workshop #1335795863 (Verdant Wilderness)",
            CanOpenModManager = true,
            Culprits = culprits,
        });
        check.Expect(modal.Open, "modal opens on Show");
        check.Expect(modal.OnKey(27) && !modal.Open, "Escape dismisses modal");

        modal.Show(new TilesetMismatchReport
        {
            Tileset = "tno01",
            TileCount = 1240,
            MinBadTileId = 1272,
            MaxBadTileId = 1275,
            BadTileHits = 4,
            WinningSource = "Local override/ (tno01.set)",
            CanOpenModManager = true,
            Culprits = culprits,
        });
        var font = new GlyphAtlas();
        var batch = new VertexBatch(0f, 0f);
        modal.Emit(batch, font, font, 1280f, 720f, 1f);
        check.Expect(batch.VertexCount > 0 && modal.W > 200f && modal.H > 150f,
            $"modal emits geometry ({batch.VertexCount} verts, {modal.W}x{modal.H})");
        // Click outside buttons keeps modal open and consumes click.
        check.Expect(modal.OnMouseButton(true, 1, 10, 10) && modal.OnMouseButton(false, 1, 10, 10) && modal.Open,
            "clicking backdrop consumes input without closing");
        // Click Open Mod Manager button invokes callback and closes.
        int modsX = (int)(modal.X + modal.W - 220f);
        int btnY = (int)(modal.Y + modal.H - 30f);
        modal.OnMouseButton(true, 1, modsX, btnY);
        modal.OnMouseButton(false, 1, modsX, btnY);
        check.Expect(openedMods && !modal.Open, "clicking Open Mod Manager invokes callback and closes");

        log.Info(check.Ok ? "TilesetGuardService.SelfCheck: passed" : "TilesetGuardService.SelfCheck: FAILED");
        return check.Ok;
    }
}
