using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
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
    private const ushort SetResType = 2013; // not-an-offset: NWN ResType SET (0x7dd)
    private const string FaceOwner = "TilesetGuardModal";

    private sealed class GuardState
    {
        public ExtenderLog? Log;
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

        if (!RustHost.TilesetGuardInit(
                hooks,
                (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, int, int, int, int, void>)&OnPresentMismatch))
            return;

        _s.Modal.OnOpenModManager = WorkshopService.OpenManager;
        _s.ModalWin = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            AboveScreenFade = true,
            HitTestOverride = static (px, py) => _s.Modal.Open,
            EscArea = static () => _s.Modal.Open ? (_s.Modal.X, _s.Modal.Y, _s.Modal.W, _s.Modal.H) : null,
            OnMouseMotion = static (x, y) => _s.Modal.OnMouseMotion(x, y),
            OnMouseButton = static (down, button, x, y) => _s.Modal.OnMouseButton(down, button, x, y),
            OnKey = static (sdlKey, _) => _s.Modal.OnKey(sdlKey),
            DrawContent = DrawModal,
        };
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnPresentMismatch(byte* tilesetPtr, nuint tilesetLen, int tileCount, int minBadId, int maxBadId, int hits)
        => PresentMismatch(RustHost.DecodeUtf8(tilesetPtr, tilesetLen), tileCount, minBadId, maxBadId, hits);

    private static void PresentMismatch(string tileset, int tileCount, int minBadId, int maxBadId, int hits)
    {
        string rawKeyTable = ResolveWinningSetKeyTable(tileset);
        string culpritsRaw = RustHost.WorkshopFindTilesetCulprits(tileset);
        List<TilesetCulprit> culprits = ParseCulprits(culpritsRaw);
        string winningSource = RustHost.TilesetGuardFormatSource(rawKeyTable, culpritsRaw, tileset);

        var sb = new StringBuilder(256);
        sb.Append($"TilesetGuard: area loaded with {hits} substituted tile(s) in '{tileset}' ")
          .Append($"(TileIDs {minBadId}..{maxBadId} >= TILES {tileCount}); ")
          .Append($"active {tileset}.set source: {winningSource}");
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
            Tileset = tileset,
            TileCount = tileCount,
            MinBadTileId = minBadId,
            MaxBadTileId = maxBadId,
            BadTileHits = hits,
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

    private static void AppendTsvField(StringBuilder sb, string? value)
    {
        if (string.IsNullOrEmpty(value)) return;
        for (int i = 0; i < value.Length; i++)
        {
            char ch = value[i];
            sb.Append(ch is '\t' or '\r' or '\n' ? ' ' : ch);
        }
    }

    internal static string FormatWinningSource(string rawKeyTable, List<TilesetCulprit> culprits, string tileset)
    {
        var sb = new StringBuilder(culprits.Count * 64);
        for (int i = 0; i < culprits.Count; i++)
        {
            TilesetCulprit c = culprits[i];
            sb.Append(c.ProvidesSet ? "SET\t" : "ASSET\t");
            AppendTsvField(sb, c.Badge); sb.Append('\t');
            AppendTsvField(sb, c.Uid); sb.Append('\t');
            AppendTsvField(sb, c.Title); sb.Append('\t');
            AppendTsvField(sb, c.Detail); sb.Append('\n');
        }
        return RustHost.TilesetGuardFormatSource(rawKeyTable, sb.ToString(), tileset);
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
        var patchCulprits = new List<TilesetCulprit> { new(true, "PATCH", "patch:ctp_tiles.hak", "ctp_tiles.hak", "provides tno01.set") };
        check.Expect(FormatWinningSource("PATCH:ctp_tiles", patchCulprits, "tno01") == "userpatch.ini (ctp_tiles)",
            "PATCH: formats cleanly");
        check.Expect(FormatWinningSource("CXAR_0123456789abcdef:ctp_tiles", patchCulprits, "tno01") == "userpatch.ini (ctp_tiles.hak)",
            "CXAR_ resolves userpatch.ini culprit title");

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
