using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Quickbar;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>
/// Hosts the CX Spellbook window, NWN2-style Quickcast HUD widget, configurable multi-page Spell Radial,
/// and per-character Spellbook &amp; Quickbar Loadouts.
/// </summary>
public sealed class SpellbookService : IExtenderService
{
    private const string FaceOwner = "spellbook";
    private const float TextPx = 15f, SmallPx = 12f;

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        public Window? BookWin, QcWin, RadialWin;
        public readonly SpellbookWindow Book = new();
        public readonly QuickcastWindow Qc = new();
        public readonly SpellRadialWindow Radial = new();
        public readonly SpellbookSnapshot Snap = new();
        public readonly HashSet<uint> Exclusions = new();
        public readonly List<SpellIconQuad> Icons = new(256);
        public readonly Skin BookSkin = NativeChrome.NewSkin();
        public readonly Skin QcSkin = NativeChrome.NewSkin();
        public readonly Skin RadialSkin = NativeChrome.NewSkin();
        public VertexBatch? Bg, Fg, Tip;
        public GlyphAtlas? Text, Small;
        public float TextPxNow, SmallPxNow, AppliedScale = float.NaN;
        public string Typeface = FontRegistry.DefaultName;
        public string LoadedCharKey = "";
        public int AtlasEpoch = -1, Vw, Vh;
        public int QcKeyCode, RadialKeyCode;
        public bool LayoutDirty = true, Ready;
        public int LastMouseX, LastMouseY;
    }

    private static readonly ServiceState _s = new();
    private static readonly IChordConsumer _chord = new SpellbookChord();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        UiCategory.Declare();
        SelfCheckGuard.Run("SpellbookService", log, () => SpellbookSelfCheck.Run(log));

        if (!SpellbookNative.Attach(log, hooks))
        {
            log.Info("SpellbookService: stood down -- the stock spellbook runs");
            return;
        }

        ServerPolicy.AllowKnobs(SpellbookKnobs.G.Name + ".");
        WireCallbacks();
        CreateWindows();
        RefreshKeys();
        UiHost.AddChordConsumer(_chord);
        RegisterCommands();

        if (SpellbookKnobs.Enabled.V)
        {
            float s = Metrics.Scale * SpellbookKnobs.Size.V;
            string face = SpellbookKnobs.Text.Typeface.V;
            float tp = FacePx(TextPx, s), sp = FacePx(SmallPx, s);
            TextRig.DeferFace(face, tp, FaceOwner);
            TextRig.DeferFace(face, sp, FaceOwner);
            _s.TextPxNow = tp;
            _s.SmallPxNow = sp;
            _s.Typeface = face;
            if (SpellbookKnobs.QuickcastEnabled.V && SpellbookKnobs.QcOpen.V)
                _s.Qc.Open = true;
        }

        _s.Ready = true;
        log.Info($"SpellbookService: armed ({(SpellbookKnobs.Enabled.V ? "active" : "off -- spellbook.enabled")})");
    }

    private static void WireCallbacks()
    {
        _s.Book.LookupSpell = SpellbookNative.GetSpellInfo;
        _s.Book.OnClose = () => { _s.Book.Open = false; SyncKeyboard(); };
        _s.Book.OnToggleQuickcast = ToggleQuickcast;
        _s.Book.OnToggleRadial = () => OpenRadialAt(TextRig.ViewportW / 2, TextRig.ViewportH / 2);
        _s.Book.OnMemorize = (mc, sid, slot, dom, meta) => SpellbookNative.SendMemorize(mc, sid, slot, dom, meta);
        _s.Book.OnUnmemorize = (mc, lv, slot) => SpellbookNative.SendUnmemorize(mc, lv, slot);
        _s.Book.OnCast = (sid, ci, dom, meta, sp, forceSelf) =>
            SpellbookNative.CastSpell(_s.Snap, sid, ci, dom, meta, sp, forceSelf: forceSelf);
        _s.Book.OnExamine = SpellbookNative.ExamineSpell;
        _s.Book.OnAssignQuickbar = (slot, packed) =>
        {
            if (QuickbarNative.AssignSpell(slot, packed))
                Notice.Show(_s.Log, $"Spellbook: assigned to quickbar slot {slot + 1}");
        };
        _s.Book.OnAddToRadial = (sid, ci, dom, meta) =>
        {
            EnsureCharLoaded();
            _s.Radial.AddSpellToCurrentPage(_s.Snap.CharacterKey, sid, ci, dom, meta);
            Notice.Show(_s.Log, $"Spellbook: added to Spell Radial page {_s.Radial.ActivePage + 1}");
        };
        _s.Book.OnToggleExclude = ToggleExclusion;
        _s.Book.OnSaveMemLoadout = SaveMemLoadout;
        _s.Book.OnApplyMemLoadout = ApplyMemLoadout;
        _s.Book.OnDeleteMemLoadout = (cv, name) =>
        {
            SpellbookStore.DeleteMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name);
            Notice.Show(_s.Log, $"Spellbook: deleted loadout '{name}'");
        };
        _s.Book.OnSaveQbLoadout = SaveQbLoadout;
        _s.Book.OnApplyQbLoadout = ApplyQbLoadout;
        _s.Book.OnDeleteQbLoadout = name =>
        {
            SpellbookStore.DeleteQbLoadout(_s.Snap.CharacterKey, name);
            Notice.Show(_s.Log, $"Quickbar: deleted loadout '{name}'");
        };
        _s.Book.OnMoved = (x, y) => { SpellbookKnobs.X.V = x; SpellbookKnobs.Y.V = y; SpellbookKnobs.Placed.V = true; };

        _s.Qc.OnClose = () => { _s.Qc.Open = false; SpellbookKnobs.QcOpen.V = false; SyncKeyboard(); };
        _s.Qc.OnCast = (entry, forceSelf) =>
            SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: forceSelf);
        _s.Qc.OnExamine = SpellbookNative.ExamineSpell;
        _s.Qc.OnAddToRadial = (sid, ci, dom, meta) =>
        {
            EnsureCharLoaded();
            _s.Radial.AddSpellToCurrentPage(_s.Snap.CharacterKey, sid, ci, dom, meta);
            Notice.Show(_s.Log, $"Quickcast: added to Spell Radial page {_s.Radial.ActivePage + 1}");
        };
        _s.Qc.OnToggleExclude = ToggleExclusion;
        _s.Qc.OnMoved = (x, y) => { SpellbookKnobs.QcX.V = x; SpellbookKnobs.QcY.V = y; SpellbookKnobs.QcPlaced.V = true; };

        _s.Radial.LookupSpell = SpellbookNative.GetSpellInfo;
        _s.Radial.OnCast = (sid, ci, dom, meta, forceSelf) =>
            SpellbookNative.CastSpell(_s.Snap, sid, ci, dom, meta, spontaneous: false, forceSelf: forceSelf);
        _s.Radial.OnExamine = SpellbookNative.ExamineSpell;
        _s.Radial.OnFeedback = msg => Notice.Show(_s.Log, msg);
    }

    private static void CreateWindows()
    {
        _s.BookWin = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            RaiseAboveNui = static () => SpellbookKnobs.AboveNui.V,
            DrawContent = DrawBook,
            DrawOver = DrawBookTip,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && HandleBookInput(_s.Book.MouseButton(down, btn, x, y)),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Book.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Book.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && HandleBookInput(_s.Book.Key((int)k, m)),
            OnText = p => { _s.Book.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
            HitTestOverride = (px, py) => _s.Book.Contains(px, py) && !Native.ModalPanelUp(),
            EscArea = () => _s.Book.Open ? (_s.Book.X, _s.Book.Y, _s.Book.W, _s.Book.H) : null,
        };

        _s.QcWin = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            RaiseAboveNui = static () => SpellbookKnobs.AboveNui.V,
            DrawContent = DrawQuickcast,
            DrawOver = DrawQuickcastTip,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && HandleQcInput(_s.Qc.MouseButton(down, btn, x, y, 0)),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Qc.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Qc.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && HandleQcInput(_s.Qc.Key((int)k, m)),
            OnText = p => { _s.Qc.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
            HitTestOverride = (px, py) => _s.Qc.Contains(px, py) && !Native.ModalPanelUp(),
        };
        UiHost.SendToBack(_s.QcWin);

        _s.RadialWin = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = DrawRadial,
            DrawOver = DrawRadialTip,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && HandleRadialInput(_s.Radial.MouseButton(down, btn, x, y)),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Radial.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Radial.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && HandleRadialInput(_s.Radial.Key((int)k, m)),
            OnText = p => { _s.Radial.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
            HitTestOverride = (px, py) => _s.Radial.Contains(px, py) && !Native.ModalPanelUp(),
        };
    }

    private static void RegisterCommands()
    {
        CommandRegistry.Global.Register("/quickcast", "Toggle the NWN2-style Quickcast widget", _ =>
        {
            if (!SpellbookKnobs.Enabled.V) return "Enable spellbook.enabled first (/spellbook enabled on)";
            ToggleQuickcast();
            return _s.Qc.Open ? "Quickcast opened." : "Quickcast closed.";
        }, "/qc");

        CommandRegistry.Global.Register("/spellradial", "Open the configurable Spell Radial menu", _ =>
        {
            if (!SpellbookKnobs.Enabled.V) return "Enable spellbook.enabled first (/spellbook enabled on)";
            OpenRadialAt(TextRig.ViewportW / 2, TextRig.ViewportH / 2);
            return "";
        }, "/srad");

        CommandRegistry.Global.Register("/qbloadout", "Save, load, list, or delete Quickbar loadouts: /qbloadout <save|load|list|del> [name]", args =>
        {
            string[] parts = args.Trim().Split(' ', 2, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length == 0) return "Usage: /qbloadout <save|load|list|del> [name]";
            string sub = parts[0].ToLowerInvariant();
            string name = parts.Length > 1 ? parts[1].Trim() : "default";
            SpellbookNative.FillSnapshot(_s.Snap);
            switch (sub)
            {
                case "save": SaveQbLoadout(name); return "";
                case "load": ApplyQbLoadout(name); return "";
                case "del": case "delete":
                    SpellbookStore.DeleteQbLoadout(_s.Snap.CharacterKey, name);
                    return $"Quickbar: deleted loadout '{name}'";
                case "list":
                    var list = SpellbookStore.ListQbLoadouts(_s.Snap.CharacterKey);
                    return list.Count == 0 ? "Quickbar: no saved loadouts" : "Quickbar loadouts: " + string.Join(", ", list);
                default:
                    return "Usage: /qbloadout <save|load|list|del> [name]";
            }
        }, "/qbl");
    }

    // ---- public/internal controls ----

    internal static void MasterChanged()
    {
        if (!_s.Ready) return;
        if (SpellbookKnobs.Enabled.V)
        {
            SpellbookNative.CloseStockIfOpen();
            _s.LayoutDirty = true;
        }
        else
        {
            CloseAllModals();
            _s.Qc.Open = false;
            SyncKeyboard();
        }
    }

    internal static void Relayout()
    {
        _s.LayoutDirty = true;
        RefreshKeys();
    }

    internal static void ToggleSpellbook()
    {
        if (!_s.Ready || !GameGate.InGame) return;
        _s.Book.Open = !_s.Book.Open;
        if (_s.Book.Open)
        {
            _s.LayoutDirty = true;
            SpellbookNative.FillSnapshot(_s.Snap);
            EnsureCharLoaded();
            if (_s.BookWin != null) UiHost.BringToFront(_s.BookWin);
        }
        SyncKeyboard();
    }

    internal static void ToggleQuickcast()
    {
        if (!_s.Ready || !GameGate.InGame || !SpellbookKnobs.QuickcastEnabled.V) return;
        _s.Qc.Open = !_s.Qc.Open;
        SpellbookKnobs.QcOpen.V = _s.Qc.Open;
        if (_s.Qc.Open)
        {
            _s.LayoutDirty = true;
            SpellbookNative.FillSnapshot(_s.Snap);
            EnsureCharLoaded();
        }
        SyncKeyboard();
    }

    internal static void OpenRadialAt(int x, int y)
    {
        if (!_s.Ready || !GameGate.InGame || !SpellbookKnobs.RadialEnabled.V) return;
        if (_s.Radial.Open)
        {
            _s.Radial.Close();
            if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
            SyncKeyboard();
            return;
        }
        SpellbookNative.FillSnapshot(_s.Snap);
        EnsureCharLoaded();
        int vw = Math.Max(640, TextRig.ViewportW), vh = Math.Max(480, TextRig.ViewportH);
        int cx = x > 0 ? x : vw / 2, cy = y > 0 ? y : vh / 2;
        _s.Radial.OpenAt(cx, cy, vw, vh, _s.Snap.CharacterKey);
        if (_s.RadialWin != null)
        {
            _s.RadialWin.SuppressChords = true;
            UiHost.BringToFront(_s.RadialWin);
        }
        SyncKeyboard();
    }

    internal static void CloseAllModals()
    {
        _s.Book.Open = false;
        _s.Radial.Close();
        if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        SyncKeyboard();
    }

    internal static void OnAreaTransition()
    {
        CloseAllModals();
        SpellbookNative.ClearCaches();
    }

    // ---- loadout & exclusion actions ----

    private static void EnsureCharLoaded()
    {
        string ck = _s.Snap.CharacterKey;
        if (string.IsNullOrEmpty(ck) || ck == _s.LoadedCharKey) return;
        _s.LoadedCharKey = ck;
        SpellbookStore.LoadExclusions(ck, _s.Exclusions);
    }

    private static void ToggleExclusion(uint spellId)
    {
        EnsureCharLoaded();
        if (!_s.Exclusions.Add(spellId)) _s.Exclusions.Remove(spellId);
        SpellbookStore.SaveExclusions(_s.Snap.CharacterKey, _s.Exclusions);
    }

    private static void SaveMemLoadout(CasterClassView cv, string name, bool linkQb)
    {
        if (!cv.MemorizesSpells) { Notice.Show(_s.Log, $"{cv.ClassName} is a spontaneous caster (no memorization slots)"); return; }
        Span<CxLoadoutEntry> buf = stackalloc CxLoadoutEntry[SpellbookStore.MaxLoadoutEntries];
        int n = 0;
        for (byte lv = 0; lv < 10; lv++)
        {
            var slots = cv.Memorized[lv];
            for (int i = 0; i < slots.Count && n < buf.Length; i++)
            {
                MemSlotItem m = slots[i];
                if (m.IsEmpty) continue;
                buf[n++] = new CxLoadoutEntry
                {
                    Level = lv,
                    SpellId = m.SpellId,
                    Meta = m.Meta,
                    IsDomain = m.IsDomain ? (byte)1 : (byte)0,
                };
            }
        }
        string? qbName = null;
        if (linkQb)
        {
            qbName = name;
            SaveQbLoadout(qbName);
        }
        SpellbookStore.SaveMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf[..n], qbName);
        Notice.Show(_s.Log, $"Spellbook: saved '{name}' ({n} spells{(linkQb ? " + linked Quickbar" : "")})");
    }

    private static void ApplyMemLoadout(CasterClassView cv, string name)
    {
        Span<CxLoadoutEntry> buf = stackalloc CxLoadoutEntry[SpellbookStore.MaxLoadoutEntries];
        int n = SpellbookStore.LoadMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf, out string? linkedQb);
        if (n == 0) { Notice.Show(_s.Log, $"Spellbook: loadout '{name}' is empty or not found"); return; }
        int ops = SpellbookNative.ApplyMemLoadout(cv, _s.Snap, buf[..n]);
        string msg = $"Spellbook: applied '{name}' ({ops} slot changes)";
        if (!string.IsNullOrEmpty(linkedQb))
        {
            int qbOps = ApplyQbLoadoutCore(linkedQb);
            msg += $", Quickbar '{linkedQb}' ({qbOps} slots)";
        }
        Notice.Show(_s.Log, msg);
    }

    private static void SaveQbLoadout(string name)
    {
        Span<CxQbSlotEntry> buf = stackalloc CxQbSlotEntry[QuickbarNative.Buttons];
        int n = QuickbarNative.ReadSnapshot(buf);
        SpellbookStore.SaveQbLoadout(_s.Snap.CharacterKey, name, buf[..n]);
        Notice.Show(_s.Log, $"Quickbar: saved '{name}' ({n} slots)");
    }

    private static void ApplyQbLoadout(string name)
    {
        int changed = ApplyQbLoadoutCore(name);
        Notice.Show(_s.Log, $"Quickbar: applied '{name}' ({changed} slots updated)");
    }

    private static int ApplyQbLoadoutCore(string name)
    {
        Span<CxQbSlotEntry> buf = stackalloc CxQbSlotEntry[QuickbarNative.Buttons];
        int n = SpellbookStore.LoadQbLoadout(_s.Snap.CharacterKey, name, buf);
        return n > 0 ? QuickbarNative.ApplySnapshot(buf[..n]) : 0;
    }

    // ---- input & chord handling ----

    private static bool HandleBookInput(bool handled) { SyncKeyboard(); return handled; }
    private static bool HandleQcInput(bool handled) { SyncKeyboard(); return handled; }
    private static bool HandleRadialInput(bool handled)
    {
        if (!_s.Radial.Open && _s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        SyncKeyboard();
        return handled;
    }

    private static void SyncKeyboard()
    {
        if (_s.RadialWin != null && _s.Radial.Open)
        {
            UiHost.RequestKeyboard(_s.RadialWin, true);
            return;
        }
        if (_s.RadialWin != null) UiHost.RequestKeyboard(_s.RadialWin, false);
        if (_s.BookWin != null) UiHost.RequestKeyboard(_s.BookWin, _s.Book.Open && _s.Book.WantsKeyboard);
        if (_s.QcWin != null) UiHost.RequestKeyboard(_s.QcWin, false);
    }

    private static void RefreshKeys()
    {
        _s.QcKeyCode = KeyNames.Code(SpellbookKnobs.QuickcastKey.V);
        _s.RadialKeyCode = KeyNames.Code(SpellbookKnobs.RadialKey.V);
    }

    private sealed class SpellbookChord : IChordConsumer
    {
        public int Priority => 40;
        public bool WantsKey(int key)
        {
            if (!_s.Ready || !SpellbookKnobs.Enabled.V || !GameGate.InGame) return false;
            return (SpellbookKnobs.QuickcastEnabled.V && _s.QcKeyCode != 0 && key == _s.QcKeyCode)
                || (SpellbookKnobs.RadialEnabled.V && _s.RadialKeyCode != 0 && key == _s.RadialKeyCode);
        }
        public void Fire(uint key, int sdlMods)
        {
            if (key == (uint)_s.QcKeyCode) ToggleQuickcast();
            else if (key == (uint)_s.RadialKeyCode) OpenRadialAt(_s.LastMouseX, _s.LastMouseY);
        }
        public void FireMouse(int button, int sdlMods) { }
    }

    // ---- frame rendering ----

    private static float FacePx(float design, float scale) => Math.Clamp(MathF.Round(design * scale), TextRig.MinFontPx, TextRig.MaxFontPx);

    private static float Halo => TextStyle.HaloOf(SpellbookKnobs.Text.Outline.V, _s.TextPxNow);

    private static bool EnsureFacesAndLayout()
    {
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        float scale = Metrics.Scale * SpellbookKnobs.Size.V;
        string face = SpellbookKnobs.Text.Typeface.V;
        if (vw != _s.Vw || vh != _s.Vh || _s.LayoutDirty || scale != _s.AppliedScale || face != _s.Typeface)
        {
            _s.Vw = vw; _s.Vh = vh; _s.AppliedScale = scale; _s.Typeface = face; _s.LayoutDirty = false;
            _s.Book.Layout(vw, vh, scale);
            _s.Qc.Layout(vw, vh, scale);
            float tp = FacePx(TextPx, scale), sp = FacePx(SmallPx, scale);
            if (tp != _s.TextPxNow || sp != _s.SmallPxNow)
            {
                _s.TextPxNow = tp; _s.SmallPxNow = sp;
                TextRig.DeferFace(face, tp, FaceOwner);
                TextRig.DeferFace(face, sp, FaceOwner);
                _s.AtlasEpoch = -1;
            }
        }
        if (_s.AtlasEpoch != TextRig.AtlasEpoch || _s.Text == null || _s.Small == null)
        {
            _s.AtlasEpoch = TextRig.AtlasEpoch;
            _s.Text = TextRig.BakedFace(_s.Typeface, _s.TextPxNow) ?? TextRig.Atlas;
            _s.Small = TextRig.BakedFace(_s.Typeface, _s.SmallPxNow) ?? _s.Text;
            if (_s.Text == null || _s.Small == null) return false;
            _s.Bg ??= new VertexBatch(_s.Text.SolidU, _s.Text.SolidV);
            _s.Fg ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
            _s.Tip ??= new VertexBatch(_s.Small.SolidU, _s.Small.SolidV);
        }
        return _s.Bg != null && _s.Fg != null && _s.Tip != null;
    }

    private static Skin? BeginSkin(Skin skin)
    {
        if (!Theme.IsNative || !skin.Arm(_s.Log, "")) return null;
        skin.Begin();
        return skin;
    }

    private static void DrawIcons(List<SpellIconQuad> icons)
    {
        for (int i = 0; i < icons.Count; i++)
        {
            SpellIconQuad q = icons[i];
            if (string.IsNullOrEmpty(q.ResRef) || q.W <= 0f || q.H <= 0f) continue;
            if (!q.Clipped)
            {
                TextRig.DrawIcon(q.ResRef, q.X, q.Y, q.W, q.H, q.Alpha);
                continue;
            }
            float x0 = MathF.Max(q.X, q.ClipX0), y0 = MathF.Max(q.Y, q.ClipY0);
            float x1 = MathF.Min(q.X + q.W, q.ClipX1), y1 = MathF.Min(q.Y + q.H, q.ClipY1);
            if (x1 <= x0 || y1 <= y0) continue;
            int tid = TextRig.ResolveTid(q.ResRef);
            if (tid == 0) continue;
            float u0 = (x0 - q.X) / q.W, u1 = (x1 - q.X) / q.W;
            // Engine textures are bottom-up: v = 1 is top, v = 0 is bottom
            float vTop = 1f - (y0 - q.Y) / q.H, vBot = 1f - (y1 - q.Y) / q.H;
            TextRig.DrawIconRegion(tid, x0, y0, x1 - x0, y1 - y0, q.Alpha, u0, vTop, u1, vBot);
        }
    }

    private static void DrawBook()
    {
        if (!_s.Book.Open || !SpellbookKnobs.Enabled.V) return;
        if (!GameGate.InGame) { _s.Book.Open = false; SyncKeyboard(); return; }
        if (!EnsureFacesAndLayout()) return;
        SpellbookNative.FillSnapshot(_s.Snap);
        EnsureCharLoaded();

        Skin? skin = BeginSkin(_s.BookSkin);
        float halo = Halo;
        _s.Bg!.Reset(_s.Text!.SolidU, _s.Text.SolidV);
        _s.Fg!.Reset(_s.Small!.SolidU, _s.Small.SolidV);
        _s.Bg.Outline = _s.Fg.Outline = halo;
        _s.Icons.Clear();
        _s.Book.Draw(_s.Snap, _s.Exclusions, skin, _s.Bg, _s.Fg, _s.Text, _s.Small, _s.Icons);
        skin?.Flush();
        TextRig.DrawBatch(_s.Bg.AsSpan(), _s.Bg.VertexCount);
        DrawIcons(_s.Icons);
        TextRig.DrawBatch(_s.Fg.AsSpan(), _s.Fg.VertexCount);
    }

    private static void DrawBookTip()
    {
        if (!_s.Book.Open || _s.Tip == null || _s.Small == null) return;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        _s.Book.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh);
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawQuickcast()
    {
        if (!_s.Qc.Open || !SpellbookKnobs.Enabled.V || !SpellbookKnobs.QuickcastEnabled.V) return;
        if (!GameGate.InGame) return;
        if (!EnsureFacesAndLayout()) return;
        SpellbookNative.FillSnapshot(_s.Snap);
        EnsureCharLoaded();

        Skin? skin = BeginSkin(_s.QcSkin);
        float halo = Halo;
        _s.Bg!.Reset(_s.Text!.SolidU, _s.Text.SolidV);
        _s.Fg!.Reset(_s.Small!.SolidU, _s.Small.SolidV);
        _s.Bg.Outline = _s.Fg.Outline = halo;
        _s.Icons.Clear();
        _s.Qc.Draw(_s.Snap, _s.Exclusions, skin, _s.Bg, _s.Fg, _s.Text, _s.Small, _s.Icons);
        skin?.Flush();
        TextRig.DrawBatch(_s.Bg.AsSpan(), _s.Bg.VertexCount);
        DrawIcons(_s.Icons);
        TextRig.DrawBatch(_s.Fg.AsSpan(), _s.Fg.VertexCount);
    }

    private static void DrawQuickcastTip()
    {
        if (!_s.Qc.Open || _s.Tip == null || _s.Small == null) return;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        _s.Qc.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh);
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawRadial()
    {
        if (!_s.Radial.Open || !SpellbookKnobs.Enabled.V || !SpellbookKnobs.RadialEnabled.V) return;
        if (!GameGate.InGame) { _s.Radial.Close(); if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false; return; }
        if (!EnsureFacesAndLayout()) return;
        SpellbookNative.FillSnapshot(_s.Snap);
        EnsureCharLoaded();

        Skin? skin = BeginSkin(_s.RadialSkin);
        float halo = Halo;
        _s.Bg!.Reset(_s.Text!.SolidU, _s.Text.SolidV);
        _s.Fg!.Reset(_s.Small!.SolidU, _s.Small.SolidV);
        _s.Bg.Outline = _s.Fg.Outline = halo;
        _s.Icons.Clear();
        _s.Radial.Draw(_s.Snap, skin, _s.Bg, _s.Fg, _s.Text, _s.Small, _s.Icons);
        skin?.Flush();
        TextRig.DrawBatch(_s.Bg.AsSpan(), _s.Bg.VertexCount);
        DrawIcons(_s.Icons);
        TextRig.DrawBatch(_s.Fg.AsSpan(), _s.Fg.VertexCount);
    }

    private static void DrawRadialTip()
    {
        if (!_s.Radial.Open || _s.Tip == null || _s.Small == null) return;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        _s.Radial.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh);
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }
}
