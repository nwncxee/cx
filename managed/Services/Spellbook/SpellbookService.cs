using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Quickbar;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>
/// Hosts the CX Spellbook window, NWN2-style Quickcast HUD widget, <see cref="CascadeMenu"/>-based
/// Spell Radial (Shift+Right-Click or hotkey), shared <see cref="CascadeMenu"/> context menus,
/// and per-character Spellbook &amp; Quickbar Loadouts.
/// </summary>
public sealed partial class SpellbookService : IExtenderService
{
    private const string FaceOwner = "spellbook";
    private const float TextPx = 15f, SmallPx = 12f;
    private const int SdlButtonRight = 3;

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        public Window? BookWin, QcWin, RadialWin, CtxWin;
        /// <summary>The server opened the spellbook itself while it had the panel disabled (<see cref="GuiPanels.OpenedOverDisable"/>).</summary>
        public bool BookByServer;
        /// <summary>The player opened Quickcast since the game started. One that came back from the last session is part of
        /// the HUD and leaves the action camera alone.</summary>
        public bool QcCalledUp;
        public readonly SpellbookWindow Book = new();
        public readonly QuickcastWindow Qc = new();
        public readonly SpellRadialWindow Radial = new();
        public readonly CascadeMenu CtxMenu = new();
        public readonly SpellbookSnapshot Snap = new();
        public readonly HashSet<uint> Exclusions = new();
        public readonly AutoBuffState Buffs = new();
        public readonly List<SpellIconQuad> Icons = new(256);
        public readonly ThemedSkin BookSkin = new();
        public readonly ThemedSkin BookOverSkin = new();
        public readonly ThemedSkin QcSkin = new();
        public readonly ThemedSkin QcTipSkin = new();
        public readonly ThemedSkin RadialSkin = new();
        public readonly ThemedSkin CtxSkin = new();
        public VertexBatch? Bg, Fg, Tip, CtxBatch;
        public GlyphAtlas? Text, Small, CtxAtlas;
        public float TextPxNow, SmallPxNow, CtxHalo, AppliedScale = float.NaN;
        public string Typeface = FontRegistry.DefaultName;
        public string LoadedCharKey = "";
        public int LoadedAdoptions;
        public int AtlasEpoch = -1, Vw, Vh;
        public int QcKeyCode, QcKeyMods, RadialKeyCode, RadialKeyMods, BuffKeyCode, BuffKeyMods;
        public bool LayoutDirty = true, Ready;
        public int LastMouseX, LastMouseY;
        public uint RadialTargetOid = TargetSnapshot.Invalid;
        public Action<object?>? CtxHandler;
        public Func<object?, CascadeItem[]?>? CtxChildren;
        public bool CtxDragArmed, CtxDragActive;
        public float CtxDragStartX, CtxDragStartY, CtxDragX, CtxDragY;
        public uint CtxDragSpellId;
        public byte CtxDragClassIdx, CtxDragDomainLevel, CtxDragMeta;
        public string CtxDragIcon = "";
    }

    private static readonly ServiceState _s = new();
    private static readonly IChordConsumer _chord = new SpellbookChord();

    /// <summary>Shared <see cref="ICascadeSink"/> matching <see cref="RadialService"/>'s native skin / flat palette look.</summary>
    internal struct CascadePainter : ICascadeSink
    {
        public Skin? Skin;
        public readonly void Begin() => Skin?.Begin();
        public readonly void Paint(VertexBatch b, ReadOnlySpan<IconQuad> icons)
        {
            Skin?.Flush();
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
            for (int i = 0; i < icons.Length; i++)
            {
                IconQuad q = icons[i];
                if (!string.IsNullOrEmpty(q.Resref))
                    TextRig.DrawIcon(q.Resref, q.X, q.Y, q.Size, q.Size, q.Alpha);
            }
        }
    }

    /// <summary>Build a <see cref="CascadeStyle"/> from CX's unified <c>radial.*</c> settings.</summary>
    internal static CascadeStyle BuildCascadeStyle() => RadialService.BuildCascadeStyle();

    /// <summary>Called from <see cref="UiInputService"/> on unclaimed mouse-down: matches any mouse-button chord
    /// bound to <c>spellbook.radkey</c> or <c>spellbook.qckey</c> (e.g. <c>Shift+Mouse3</c>, <c>Mouse4</c>).</summary>
    internal static bool TryChordMouseDown(byte btn, int mx, int my, int mods)
    {
        if (!_s.Ready || !SpellbookKnobs.Enabled.V || !GameGate.InGame || Native.ModalPanelUp()) return false;
        int code = -btn;
        if (SpellbookKnobs.RadialEnabled.V && _s.RadialKeyCode == code && KeyNames.ModsMatch(mods, _s.RadialKeyMods))
        {
            _s.LastMouseX = mx;
            _s.LastMouseY = my;
            OpenRadialAt(mx, my, btn);
            return true;
        }
        if (SpellbookKnobs.QuickcastEnabled.V && _s.QcKeyCode == code && KeyNames.ModsMatch(mods, _s.QcKeyMods))
        {
            ToggleQuickcast();
            return true;
        }
        if (_s.BuffKeyCode == code && KeyNames.ModsMatch(mods, _s.BuffKeyMods))
        {
            FireBuffKey();
            return true;
        }
        return false;
    }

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

        WireCallbacks();
        WireBuffCallbacks();
        CreateWindows();
        RefreshKeys();
        SettingsShare.Applied += static _ => Relayout();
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
        _s.Book.OnSound = SpellbookNative.PlaySound;
        _s.Book.OnClose = () => { _s.Book.Open = false; SpellbookNative.PlaySound(UiSound.Close); CloseCtxMenu(); SyncKeyboard(); };
        _s.Book.OnMemorize = (mc, sid, slot, dom, meta) => SpellbookNative.SendMemorize(mc, sid, slot, dom, meta);
        _s.Book.OnUnmemorize = (mc, lv, slot) => SpellbookNative.SendUnmemorize(mc, lv, slot);
        _s.Book.OnCast = (sid, ci, dom, meta, sp, forceSelf) =>
        {
            SpellInfo? info = SpellbookNative.GetSpellInfo(sid);
            if (info != null && info.HasSubSpells)
            {
                SpellbookNative.PlaySound(SpellSounds.Button);
                byte uses = _s.Snap.UsesLeftFor(sid, ci, dom, meta, info.EffectiveMasterId, info.AllowedMeta);
                OpenSubSpellCastMenu(_s.LastMouseX, _s.LastMouseY, info, ci, dom, meta, sp, uses, forceSelf, fromQuickcast: false);
                return;
            }
            SpellbookNative.PlaySound(SpellSounds.Cast);
            SpellbookNative.CastSpell(_s.Snap, sid, ci, dom, meta, sp, forceSelf: forceSelf);
        };
        _s.Book.OnExamine = sid => { SpellbookNative.PlaySound(SpellSounds.Button); SpellbookNative.ExamineSpell(sid); };
        _s.Book.OnContextMenu = OpenSpellbookContextMenu;
        _s.Book.OnDropQuickbar = TryDropSpellToQuickbar;
        _s.Book.OnSaveMemLoadout = SaveMemLoadout;
        _s.Book.OnApplyMemLoadout = ApplyMemLoadout;
        _s.Book.OnDeleteMemLoadout = (cv, name) =>
        {
            SpellbookStore.DeleteMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name);
            SpellbookNative.PlaySound(SpellSounds.SpellErase);
            Notice.Show(_s.Log, $"Spellbook: deleted loadout '{name}'");
        };
        _s.Book.OnMoved = PersistBookPosition;

        _s.Qc.LookupSpell = SpellbookNative.GetSpellInfo;
        _s.Qc.OnSound = SpellbookNative.PlaySound;
        _s.Qc.OnClose = () => { _s.Qc.Open = false; SpellbookNative.PlaySound(UiSound.Close); PersistQuickcastOpen(false); CloseCtxMenu(); SyncKeyboard(); };
        _s.Qc.OnCast = (entry, forceSelf) =>
        {
            SpellbookNative.PlaySound(SpellSounds.Cast);
            SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: forceSelf);
        };
        _s.Qc.OnSubSpellMenu = (x, y, entry, forceSelf) =>
            OpenSubSpellCastMenu(x, y, entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf, fromQuickcast: true);
        _s.Qc.OnSpellContextMenu = OpenQuickcastSpellMenu;
        _s.Qc.OnWindowContextMenu = OpenQuickcastWindowMenu;
        _s.Qc.OnDropQuickbar = TryDropSpellToQuickbar;
        _s.Qc.OnMoved = PersistQuickcastPosition;
        _s.Qc.OnResized = PersistQuickcastSize;

        _s.Radial.LookupSpell = SpellbookNative.GetSpellInfo;
        _s.Radial.OnSound = SpellbookNative.PlaySound;
        _s.Radial.OnCast = CastFromRadial;
        _s.Radial.OnWedgeMenu = OpenRadialWedgeMenu;
        _s.Radial.OnSubWedgeMenu = OpenRadialSubWedgeMenu;
        _s.Radial.OnFeedback = msg => Notice.Show(_s.Log, msg);
    }

    private static void CreateWindows()
    {
        _s.BookWin = new Window(0, 0, 0, 0)
        {
            StandsFor = GuiPanel.Spellbook,
            ServerOpened = static () => _s.BookByServer,
            OnPanelDisabled = OnSpellbookPanelDisabled,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            DropUnderGui = Native.ModalPanelUp,
            RaiseAboveNui = static () => SpellbookKnobs.AboveNui.V,
            DrawContent = DrawBook,
            DrawOver = DrawBookOver,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && HandleBookInput(_s.Book.MouseButton(down, btn, x, y)),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Book.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Book.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && HandleBookInput(_s.Book.Key((int)k, m)),
            OnText = p => { _s.Book.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
            HitTestOverride = (px, py) => _s.Book.Contains(px, py) && !Native.ModalPanelUp(),
            EscArea = () => _s.Book.Open ? (_s.Book.X, _s.Book.Y, _s.Book.W, _s.Book.H) : null,
            OnFocusLost = static () => { _s.Book.FocusLost(); SyncKeyboard(); },
        };
        // The title-bar drag runs on a framework mover; the book's rect is its snap target (both windows leave their
        // own slot out of the gather, and each snaps to the other).
        _s.Book.AttachFrame(_s.BookWin).RegisterSnapTarget(WindowSnap.Order.Spellbook,
            static () => _s.Book.Open && SpellbookKnobs.Enabled.V && GameGate.InGame);

        _s.QcWin = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            RaiseAboveNui = static () => SpellbookKnobs.AboveNui.V,
            DrawContent = DrawQuickcast,
            DrawOver = DrawQuickcastTip,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && HandleQcInput(_s.Qc.MouseButton(down, btn, x, y, down ? SpellbookNative.GetModState() : 0)),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Qc.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Qc.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && HandleQcInput(_s.Qc.Key((int)k, m)),
            HitTestOverride = (px, py) => _s.Qc.HitTest(px, py) && !Native.ModalPanelUp(),
            FreesCursor = static () => _s.QcCalledUp && _s.Qc.Open && !SpellbookKnobs.QuickcastLocked.V,
            OnFocusLost = static () => _s.Qc.FocusLost(),
        };
        UiHost.SendToBack(_s.QcWin);
        _s.Qc.AttachFrame(_s.QcWin).RegisterSnapTarget(WindowSnap.Order.Quickcast,
            static () => _s.Qc.Open && SpellbookKnobs.Enabled.V && SpellbookKnobs.QuickcastEnabled.V && GameGate.InGame);

        _s.RadialWin = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = DrawRadial,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && OnRadialMouseButton(down, btn, x, y),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && _s.Radial.MouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && _s.Radial.MouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && OnRadialKey(k, m),
            OnText = p => { _s.Radial.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
            HitTestOverride = (px, py) => _s.Radial.Contains(px, py) && !Native.ModalPanelUp(),
        };

        _s.CtxWin = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = DrawCtxMenu,
            OnMouseButton = (down, btn, x, y) => !Native.ModalPanelUp() && OnCtxMouseButton(down, btn, x, y),
            OnMouseMotion = (x, y) => { _s.LastMouseX = x; _s.LastMouseY = y; return !Native.ModalPanelUp() && OnCtxMouseMove(x, y); },
            OnMouseWheel = dy => !Native.ModalPanelUp() && OnCtxMouseWheel(dy),
            OnKey = (k, m) => !Native.ModalPanelUp() && OnCtxKey((int)k, m),
            HitTestOverride = (px, py) => _s.CtxMenu.Open && (!_s.CtxDragActive || _s.CtxMenu.Contains(px, py)) && !Native.ModalPanelUp(),
        };
    }

    // ---- Shared CascadeMenu Context Menus (identical to CX Radial) ----

    internal sealed record RadialAddTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, byte Page);
    internal sealed record RadialAddSubRootTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    internal sealed record RadialAddSubPickTag(uint SubSpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    internal sealed record RadialAddMetaRootTag(uint SpellId, byte ClassIdx, byte DomainLevel);
    internal sealed record RadialAddMetaPickTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);

    internal sealed record RadialAssignTag(byte Page, byte Wedge, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    internal sealed record RadialAssignSubRootTag(byte Page, byte Wedge, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, string Label, string Icon, string Count);
    internal sealed record RadialLevelTag(byte Page, byte Wedge, byte Level);
    internal sealed record RadialMetaRootTag(byte Page, byte Wedge, byte Meta);
    internal sealed record RadialMetaLevelTag(byte Page, byte Wedge, byte Meta, byte EffectiveLevel);
    internal sealed record RadialSetMetaTag(byte Page, byte Wedge, byte Meta);
    internal sealed record QuickcastMetaTag(byte Meta);
    internal sealed record IslandGrowTag(int Grow);
    internal sealed record MetaCastTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, bool FromQuickcast);
    internal sealed record MetaSubSpellCastRootTag(SpellInfo ParentInfo, byte ClassIdx, byte DomainLevel, byte Meta, byte UsesLeft, bool FromQuickcast);
    internal sealed record QuickbarSubAssignTag(int Slot, uint SubSpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    private sealed record RadialPageSwitchTag(byte Page);
    private sealed record RadialProfileTag(string Profile, bool CreateNew);
    private sealed record RadialCloneTag(string IdentityKey, string Profile, string Label);
    internal sealed record SubSpellCastTag(uint SpellId, uint MasterSpellId, byte ClassIdx, byte DomainLevel, byte Meta, bool Spontaneous, bool ForceSelf, bool FromQuickcast);
    private sealed record SubSpellExamineTag(uint SpellId);

    /// <summary>Route a quickbar spell drop: normal spells and concrete sub-spells assign directly, while a
    /// master spell with sub-spells opens a sub-spell picker instead of letting <c>SetButtonSpellMenuID</c>
    /// silently collapse it to sub-spell 0.</summary>
    internal static bool RouteQuickbarDrop(
        Func<uint, SpellInfo?> lookup, int slot, long packed,
        Action<int, long> assignDirect,
        Action<int, SpellInfo, byte, byte, byte> pickSubSpell)
    {
        if (slot < 0) return false;
        RustHost.SpellUnpackId(packed, out ushort sid, out byte ci, out byte dom, out byte meta, out _);
        SpellInfo? info = lookup(sid);
        byte route = RustHost.SpellRouteQuickbarDrop(slot, info != null && info.HasSubSpells);
        if (route == RustHost.QbDropReject) return false;
        if (route == RustHost.QbDropPickSub)
        {
            pickSubSpell(slot, info!, ci, dom, meta);
            return true;
        }
        assignDirect(slot, packed);
        return true;
    }

    internal static CascadeItem[] BuildQuickbarSubSpellItems(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup,
        int slot, SpellInfo parentInfo, byte classIdx, byte domainLevel, byte meta)
    {
        uint[] subs = parentInfo.SubSpells;
        if (subs.Length == 0)
            return new[] { new CascadeItem("(No sub-spells)", disabled: true) };
        byte usesLeft = snap.UsesLeftFor(parentInfo.SpellId, classIdx, domainLevel, meta,
            parentInfo.EffectiveMasterId, parentInfo.AllowedMeta);
        string usesStr = usesLeft.ToString();
        var items = new CascadeItem[subs.Length];
        for (int i = 0; i < subs.Length; i++)
        {
            uint subId = subs[i];
            SpellInfo? subInfo = lookup(subId);
            string baseName = subInfo != null ? subInfo.Name : $"Spell #{subId}";
            string label = MetaMagicDef.FormatSpellName(baseName, meta);
            items[i] = new CascadeItem(
                label,
                icon: subInfo?.Icon ?? "",
                disabled: false,
                count: usesStr,
                tag: new QuickbarSubAssignTag(slot, subId, classIdx, domainLevel, meta));
        }
        return items;
    }

    internal static bool TryExtractDraggableSpell(
        object? tag, Func<uint, SpellInfo?> lookup,
        out uint spellId, out byte classIdx, out byte domainLevel, out byte meta, out string icon)
    {
        switch (tag)
        {
            case SubSpellCastTag st:
                spellId = st.SpellId; classIdx = st.ClassIdx; domainLevel = st.DomainLevel; meta = st.Meta;
                icon = lookup(spellId)?.Icon ?? "";
                return true;
            case MetaCastTag mc:
                spellId = mc.SpellId; classIdx = mc.ClassIdx; domainLevel = mc.DomainLevel; meta = mc.Meta;
                icon = lookup(spellId)?.Icon ?? "";
                return true;
            case QuickbarSubAssignTag qa:
                spellId = qa.SubSpellId; classIdx = qa.ClassIdx; domainLevel = qa.DomainLevel; meta = qa.Meta;
                icon = lookup(spellId)?.Icon ?? "";
                return true;
            case RadialAssignTag ra:
                spellId = ra.SpellId; classIdx = ra.ClassIdx; domainLevel = ra.DomainLevel; meta = ra.Meta;
                icon = lookup(spellId)?.Icon ?? "";
                return true;
            default:
                spellId = 0; classIdx = 0; domainLevel = 0; meta = 0; icon = "";
                return false;
        }
    }

    private static bool TryDropSpellToQuickbar(float x, float y, long packed)
    {
        int slot = QuickbarNative.SlotAtScreen((int)x, (int)y);
        return RouteQuickbarDrop(
            SpellbookNative.GetSpellInfo, slot, packed,
            assignDirect: static (s, p) =>
            {
                if (QuickbarNative.AssignSpell(s, p))
                {
                    SpellbookNative.PlaySound(SpellSounds.QuickAdd);
                    Notice.Show(_s.Log, $"Spellbook: assigned to quickbar slot {s + 1}");
                }
            },
            pickSubSpell: (s, info, ci, dom, meta) =>
            {
                SpellbookNative.PlaySound(SpellSounds.Button);
                OpenQuickbarSubSpellPickMenu(x, y, s, info, ci, dom, meta);
            });
    }

    private static void OpenQuickbarSubSpellPickMenu(
        float x, float y, int slot, SpellInfo parentInfo, byte classIdx, byte domainLevel, byte meta)
    {
        CascadeItem[] items = BuildQuickbarSubSpellItems(_s.Snap, SpellbookNative.GetSpellInfo, slot, parentInfo, classIdx, domainLevel, meta);
        OpenCtxMenu(x, y, items, onPick: tag =>
        {
            if (tag is not QuickbarSubAssignTag qa) return;
            long subPacked = RustHost.SpellPackId((ushort)qa.SubSpellId, qa.ClassIdx, qa.DomainLevel, qa.Meta, spontaneous: false);
            if (QuickbarNative.AssignSpell(qa.Slot, subPacked))
            {
                SpellbookNative.PlaySound(SpellSounds.QuickAdd);
                SpellInfo? subInfo = SpellbookNative.GetSpellInfo(qa.SubSpellId);
                string name = MetaMagicDef.FormatSpellName(subInfo?.Name ?? $"Spell #{qa.SubSpellId}", qa.Meta);
                Notice.Show(_s.Log, $"Spellbook: assigned {name} to quickbar slot {qa.Slot + 1}");
            }
        });
    }

    private static void CastFromRadial(uint sid, byte ci, byte dom, byte meta, bool forceSelf)
    {
        if (_s.Radial.Open) _s.Radial.Close();
        if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        SpellbookNative.FillSnapshot(_s.Snap, _s.RadialTargetOid);
        _s.RadialTargetOid = TargetSnapshot.Invalid;
        SyncKeyboard();
        SpellbookNative.PlaySound(SpellSounds.Cast);
        SpellbookNative.CastSpell(_s.Snap, sid, ci, dom, meta, spontaneous: false, forceSelf: forceSelf, directOnTarget: true);
    }

    private static CascadeItem[] BuildSubSpellCastItems(
        SpellInfo parentInfo, byte classIdx, byte domainLevel, byte meta, bool spontaneous,
        byte usesLeft, bool forceSelf, bool fromQuickcast)
    {
        uint[] subs = parentInfo.SubSpells;
        if (subs.Length == 0)
            return new[] { new CascadeItem("(No sub-spells)", disabled: true) };
        string metaTag = MetaMagicDef.ShortTag(meta);
        string usesStr = usesLeft.ToString();
        bool disabled = usesLeft == 0;
        var items = new CascadeItem[subs.Length];
        for (int i = 0; i < subs.Length; i++)
        {
            uint subId = subs[i];
            SpellInfo? subInfo = SpellbookNative.GetSpellInfo(subId);
            string baseName = subInfo != null ? subInfo.Name : $"Spell #{subId}";
            string label = metaTag.Length > 0 ? $"{baseName} ({metaTag})" : baseName;
            items[i] = new CascadeItem(
                label,
                icon: subInfo?.Icon ?? "",
                disabled: disabled,
                count: usesStr,
                tag: new SubSpellCastTag(subId, parentInfo.SpellId, classIdx, domainLevel, meta, spontaneous, forceSelf, fromQuickcast));
        }
        return items;
    }

    private static CascadeItem[] BuildSubSpellExamineItems(SpellInfo parentInfo)
    {
        uint[] subs = parentInfo.SubSpells;
        var items = new List<CascadeItem>(subs.Length + 1)
        {
            new(parentInfo.Name, icon: parentInfo.Icon, tag: new SubSpellExamineTag(parentInfo.SpellId)),
        };
        for (int i = 0; i < subs.Length; i++)
        {
            uint subId = subs[i];
            SpellInfo? subInfo = SpellbookNative.GetSpellInfo(subId);
            string name = subInfo != null ? subInfo.Name : $"Spell #{subId}";
            items.Add(new CascadeItem(name, icon: subInfo?.Icon ?? "", tag: new SubSpellExamineTag(subId)) { RuleAbove = i == 0 });
        }
        return items.ToArray();
    }

    private static void OpenSubSpellCastMenu(
        float x, float y, SpellInfo parentInfo, byte classIdx, byte domainLevel, byte meta,
        bool spontaneous, byte usesLeft, bool forceSelf, bool fromQuickcast)
    {
        CascadeItem[] items = BuildSubSpellCastItems(parentInfo, classIdx, domainLevel, meta, spontaneous, usesLeft, forceSelf, fromQuickcast);
        OpenCtxMenu(x, y, items, onPick: HandleSubSpellPick);
    }

    private static void HandleSubSpellPick(object? tag)
    {
        if (tag is SubSpellCastTag st)
        {
            SpellbookNative.PlaySound(SpellSounds.Cast);
            if (st.FromQuickcast) _s.Qc.FlashSpell(st.MasterSpellId, st.Meta);
            SpellbookNative.CastSpell(_s.Snap, st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta, st.Spontaneous, forceSelf: st.ForceSelf);
        }
        else if (tag is SubSpellExamineTag et)
        {
            SpellbookNative.PlaySound(SpellSounds.Button);
            SpellbookNative.ExamineSpell(et.SpellId);
        }
    }

    private static void OpenRadialSubWedgeMenu(float x, float y, uint subSpellId, byte classIdx, byte domainLevel, byte meta, bool hasUses)
    {
        var items = new CascadeItem[]
        {
            new("Cast Spell", disabled: !hasUses, tag: "cast"),
            new("Cast on Self", disabled: !hasUses, tag: "self"),
            new("Examine Spell", tag: "examine"),
            new("Back", tag: "back") { RuleAbove = true },
        };
        OpenCtxMenu(x, y, items, onPick: tag =>
        {
            if (tag is not string s) return;
            switch (s)
            {
                case "cast": CastFromRadial(subSpellId, classIdx, domainLevel, meta, forceSelf: false); break;
                case "self": CastFromRadial(subSpellId, classIdx, domainLevel, meta, forceSelf: true); break;
                case "examine": SpellbookNative.PlaySound(SpellSounds.Button); SpellbookNative.ExamineSpell(subSpellId); break;
                case "back": _s.Radial.ExitSubMenu(); break;
            }
        });
    }

    private static void OpenCtxMenu(float x, float y, CascadeItem[] items, Action<object?> onPick, Func<object?, CascadeItem[]?>? onChildren = null)
    {
        int vw = Math.Max(640, TextRig.ViewportW), vh = Math.Max(480, TextRig.ViewportH);
        GlyphAtlas? atlas = RadialService.ConfigureCascade(_s.CtxMenu, vw, vh, out float halo);
        if (atlas == null) return;
        _s.CtxAtlas = atlas;
        _s.CtxHalo = halo;
        _s.CtxMenu.Close();
        ClearCtxDrag();
        _s.Book.CutTooltip();
        _s.Qc.CutTooltip();
        _s.CtxMenu.DragEnabled = false;
        _s.CtxMenu.OpenAt(items, x, y, atlas, vw, vh);
        _s.CtxHandler = onPick;
        _s.CtxChildren = onChildren;
        if (_s.CtxWin != null)
        {
            _s.CtxWin.SuppressChords = true;
            UiHost.BringToFront(_s.CtxWin);
        }
        SyncKeyboard();
    }

    private static void OpenRadialWedgeMenu(float x, float y, byte page, byte wedge, bool assigned, uint assignedSpellId)
    {
        EnsureCharLoaded();
        string[] pageNames = _s.Radial.GetPageNames(_s.Snap.CharacterKey);
        string curName = pageNames[page % SpellbookStore.MaxRadialPages];
        var items = new List<CascadeItem>();
        uint wedgeSpellId = 0;
        byte wedgeClassIdx = 0, wedgeDomainLevel = 0, wedgeMeta = 0;
        bool hasWedgeSlot = wedge != byte.MaxValue && assigned
            && _s.Radial.TryGetWedge(_s.Snap.CharacterKey, page, wedge, out wedgeSpellId, out wedgeClassIdx, out wedgeDomainLevel, out wedgeMeta);
        bool showWedgeMeta = hasWedgeSlot
            && (TryFindSpontaneousMetaBase(_s.Snap, SpellbookNative.GetSpellInfo, wedgeSpellId, wedgeClassIdx, wedgeDomainLevel, out _, out _, out _)
                || (wedgeMeta != 0 && _s.Snap.FindClass(wedgeClassIdx) is { MemorizesSpells: false }));

        if (wedge == byte.MaxValue)
        {
            items.Add(new CascadeItem($"Rename '{curName}'...", tag: "renamepage"));
            items.Add(new CascadeItem("Auto-Fill Ready Spells", tag: "autofill"));
            items.Add(new CascadeItem("Clear Page", tag: "clearpage"));
            items.Add(new CascadeItem("Switch Page", hasChildren: true, tag: "page_root") { RuleAbove = true });
            items.Add(new CascadeItem("Profile", hasChildren: true, tag: "prof_root"));
        }
        else
        {
            items.Add(new CascadeItem("Assign Spell", hasChildren: true, tag: "assign_root"));
            if (showWedgeMeta)
                items.Add(new CascadeItem("Metamagic", hasChildren: true, tag: "wedge_meta"));
            if (assigned)
            {
                SpellInfo? assignedInfo = SpellbookNative.GetSpellInfo(assignedSpellId);
                bool hasSubs = assignedInfo is { HasSubSpells: true };
                items.Add(new CascadeItem("Examine Spell", hasChildren: hasSubs, tag: "examine"));
                items.Add(new CascadeItem("Clear Slot", tag: "clear"));
            }
            items.Add(new CascadeItem("Page", hasChildren: true, tag: "page_root") { RuleAbove = true });
            items.Add(new CascadeItem("Profile", hasChildren: true, tag: "prof_root"));
        }

        OpenCtxMenu(x, y, items.ToArray(),
            onPick: tag =>
            {
                if (tag is RadialAssignTag at)
                {
                    _s.Radial.AssignWedge(_s.Snap.CharacterKey, at.Page, at.Wedge, at.SpellId, at.ClassIdx, at.DomainLevel, at.Meta);
                    SpellbookNative.PlaySound(SpellSounds.QuickAdd);
                }
                else if (tag is RadialSetMetaTag smt)
                {
                    _s.Radial.SetWedgeMeta(_s.Snap.CharacterKey, smt.Page, smt.Wedge, smt.Meta);
                    SpellbookNative.PlaySound(SpellSounds.Button);
                }
                else if (tag is SubSpellExamineTag et)
                {
                    SpellbookNative.PlaySound(SpellSounds.Button);
                    SpellbookNative.ExamineSpell(et.SpellId);
                }
                else if (tag is RadialPageSwitchTag ps)
                {
                    _s.Radial.ActivePage = ps.Page;
                    SpellbookNative.PlaySound(SpellSounds.Scroll);
                }
                else if (tag is RadialProfileTag pt)
                {
                    if (pt.CreateNew) _s.Radial.CreateNewProfile(_s.Snap.CharacterKey);
                    else _s.Radial.SwitchProfile(_s.Snap.CharacterKey, pt.Profile);
                    SpellbookNative.PlaySound(SpellSounds.Button);
                }
                else if (tag is RadialCloneTag ct)
                {
                    _s.Radial.CloneProfileFrom(_s.Snap.CharacterKey, ct.IdentityKey, ct.Profile, ct.Label, _s.Snap,
                        out _, out _, out _);
                }
                else if (tag is string s)
                {
                    switch (s)
                    {
                        case "examine": SpellbookNative.PlaySound(SpellSounds.Button); SpellbookNative.ExamineSpell(assignedSpellId); break;
                        case "clear": _s.Radial.ClearWedge(_s.Snap.CharacterKey, page, wedge); SpellbookNative.PlaySound(SpellSounds.QuickErase); break;
                        case "renamepage":
                            _s.Radial.StartRename(_s.Snap.CharacterKey, page);
                            SpellbookNative.StartTextInput();
                            break;
                        case "renameprof":
                            _s.Radial.StartRenameProfile(_s.Snap.CharacterKey);
                            SpellbookNative.StartTextInput();
                            break;
                        case "dupprof":
                            _s.Radial.DuplicateActiveProfile(_s.Snap.CharacterKey);
                            break;
                        case "delprof":
                            _s.Radial.DeleteActiveProfile(_s.Snap.CharacterKey);
                            break;
                        case "autofill": _s.Radial.AutoFillPage(_s.Snap.CharacterKey, page, _s.Snap); SpellbookNative.PlaySound(SpellSounds.LearnSpell); break;
                        case "clearpage": _s.Radial.ClearPage(_s.Snap.CharacterKey, page); SpellbookNative.PlaySound(SpellSounds.QuickErase); break;
                    }
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "assign_root") return BuildAssignLevelItems(_s.Snap, SpellbookNative.GetSpellInfo, page, wedge);
                    if (s == "wedge_meta" && hasWedgeSlot)
                        return BuildWedgeMetaItems(_s.Snap, SpellbookNative.GetSpellInfo, page, wedge, wedgeSpellId, wedgeClassIdx, wedgeDomainLevel, wedgeMeta);
                    if (s == "examine" && assigned)
                    {
                        SpellInfo? assignedInfo = SpellbookNative.GetSpellInfo(assignedSpellId);
                        if (assignedInfo is { HasSubSpells: true })
                            return BuildSubSpellExamineItems(assignedInfo);
                    }
                    if (s == "page_root")
                    {
                        string[] names = _s.Radial.GetPageNames(_s.Snap.CharacterKey);
                        var pItems = new List<CascadeItem>
                        {
                            new($"Rename '{names[page]}'...", tag: "renamepage"),
                            new("Auto-Fill Ready Spells", tag: "autofill"),
                            new("Clear Page", tag: "clearpage"),
                        };
                        for (byte p = 0; p < SpellbookStore.MaxRadialPages; p++)
                            pItems.Add(new CascadeItem($"{p + 1}. {names[p]}", tag: new RadialPageSwitchTag(p)) { RuleAbove = p == 0 });
                        return pItems.ToArray();
                    }
                    if (s == "prof_root")
                    {
                        var profs = SpellbookStore.ListRadialProfiles(_s.Snap.CharacterKey);
                        string active = _s.Radial.ActiveProfile;
                        var list = new List<CascadeItem>(profs.Count + 5);
                        for (int i = 0; i < profs.Count; i++)
                        {
                            bool isCur = string.Equals(profs[i], active, StringComparison.OrdinalIgnoreCase);
                            list.Add(new CascadeItem(isCur ? $"• {profs[i]}" : profs[i], tag: new RadialProfileTag(profs[i], false)));
                        }
                        list.Add(new CascadeItem($"Rename '{active}'...", tag: "renameprof") { RuleAbove = true });
                        list.Add(new CascadeItem($"Duplicate '{active}'", tag: "dupprof"));
                        list.Add(new CascadeItem("+ New Profile", tag: new RadialProfileTag("", true)));
                        list.Add(new CascadeItem("Clone from Character", hasChildren: true, tag: "clone_root"));
                        if (profs.Count > 1)
                            list.Add(new CascadeItem($"Delete '{active}'", tag: "delprof") { RuleAbove = true });
                        return list.ToArray();
                    }
                    if (s == "clone_root")
                    {
                        var others = SpellbookStore.ListOtherRadialProfiles(_s.Snap.CharacterKey);
                        if (others.Count == 0)
                            return new[] { new CascadeItem("(No other characters' profiles)", disabled: true) };
                        var list = new CascadeItem[others.Count];
                        for (int i = 0; i < others.Count; i++)
                        {
                            var o = others[i];
                            list[i] = new CascadeItem(o.DisplayLabel, tag: new RadialCloneTag(o.IdentityKey, o.ProfileName, o.DisplayLabel));
                        }
                        return list;
                    }
                }
                else if (tag is RadialLevelTag lt)
                {
                    return BuildAssignSpellsForLevel(_s.Snap, SpellbookNative.GetSpellInfo, lt.Page, lt.Wedge, lt.Level);
                }
                else if (tag is RadialMetaRootTag mr)
                {
                    return BuildAssignMetaLevelItems(_s.Snap, SpellbookNative.GetSpellInfo, mr.Page, mr.Wedge, mr.Meta);
                }
                else if (tag is RadialMetaLevelTag ml)
                {
                    return BuildAssignMetaSpellsForLevel(_s.Snap, SpellbookNative.GetSpellInfo, ml.Page, ml.Wedge, ml.Meta, ml.EffectiveLevel);
                }
                else if (tag is RadialAssignSubRootTag sr)
                {
                    return BuildAssignSubSpells(SpellbookNative.GetSpellInfo, sr);
                }
                return null;
            });
    }

    internal static bool TryFindSpontaneousMetaBase(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup,
        uint spellId, byte classIdx, byte domainLevel,
        out CasterClassView? cv, out byte baseLevel, out byte allowedMeta)
    {
        cv = snap.FindClass(classIdx);
        baseLevel = byte.MaxValue;
        allowedMeta = 0;
        if (cv == null || cv.MemorizesSpells || snap.OwnedMetaMask == 0) return false;
        SpellInfo? info = lookup(spellId);
        uint masterId = info?.EffectiveMasterId ?? spellId;
        SpellInfo? masterInfo = masterId != spellId ? lookup(masterId) : info;
        if (!snap.TryFindKnownLevel(classIdx, spellId, domainLevel, out baseLevel)
            && (masterId == spellId || !snap.TryFindKnownLevel(classIdx, masterId, domainLevel, out baseLevel)))
            return false;
        allowedMeta = masterInfo?.AllowedMeta ?? info?.AllowedMeta ?? (byte)0;
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            if ((snap.OwnedMetaMask & bit) == 0) continue;
            if (snap.EffectiveSpellLevel(baseLevel, bit, allowedMeta) < SpellbookSnapshot.MaxLevels)
                return true;
        }
        return false;
    }

    internal static CascadeItem[] BuildAssignLevelItems(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup, byte page, byte wedge)
    {
        var list = new List<CascadeItem>();
        for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            if (!HasAnySpellAtLevel(snap, lv)) continue;
            list.Add(new CascadeItem($"Level {lv}", hasChildren: true, tag: new RadialLevelTag(page, wedge, lv)));
        }
        if (snap.HasSpontaneousCaster && snap.OwnedMetaMask != 0)
        {
            bool firstMeta = true;
            for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
            {
                byte bit = MetaMagicDef.Bits[i];
                if ((snap.OwnedMetaMask & bit) == 0) continue;
                if (!HasAnySpontaneousMetaSpell(snap, lookup, bit)) continue;
                list.Add(new CascadeItem(
                    $"{MetaMagicDef.FullName(bit)} ({MetaMagicDef.FormatCost(snap.MetaCost(bit))})",
                    hasChildren: true,
                    tag: new RadialMetaRootTag(page, wedge, bit))
                {
                    RuleAbove = firstMeta && list.Count > 0,
                });
                firstMeta = false;
            }
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(No spells known)", disabled: true) };
    }

    private static bool HasAnySpellAtLevel(SpellbookSnapshot snap, byte lv)
    {
        for (int i = 0; i < snap.ReadySpells.Count; i++)
            if (snap.ReadySpells[i].SpellLevel == lv) return true;
        for (int c = 0; c < snap.Classes.Count; c++)
            if (snap.Classes[c].Known[lv].Count > 0) return true;
        return false;
    }

    private static bool HasAnySpontaneousMetaSpell(SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup, byte metaBit)
    {
        for (int c = 0; c < snap.Classes.Count; c++)
        {
            CasterClassView cv = snap.Classes[c];
            if (cv.MemorizesSpells) continue;
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                var known = cv.Known[lv];
                for (int k = 0; k < known.Count; k++)
                {
                    SpellInfo? info = lookup(known[k].SpellId);
                    if (info == null) continue;
                    if (snap.EffectiveSpellLevel(lv, metaBit, info.AllowedMeta) < SpellbookSnapshot.MaxLevels)
                        return true;
                }
            }
        }
        return false;
    }

    internal static CascadeItem[] BuildAssignMetaLevelItems(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup, byte page, byte wedge, byte metaBit)
    {
        var list = new List<CascadeItem>();
        for (byte eff = 0; eff < SpellbookSnapshot.MaxLevels; eff++)
        {
            bool any = false;
            byte bestUses = 0;
            for (int c = 0; c < snap.Classes.Count; c++)
            {
                CasterClassView cv = snap.Classes[c];
                if (cv.MemorizesSpells) continue;
                bool classHas = false;
                for (byte baseLv = 0; baseLv < SpellbookSnapshot.MaxLevels; baseLv++)
                {
                    var known = cv.Known[baseLv];
                    for (int k = 0; k < known.Count; k++)
                    {
                        SpellInfo? info = lookup(known[k].SpellId);
                        if (info == null) continue;
                        if (snap.EffectiveSpellLevel(baseLv, metaBit, info.AllowedMeta) != eff) continue;
                        classHas = true;
                        break;
                    }
                    if (classHas) break;
                }
                if (!classHas) continue;
                any = true;
                byte uses = cv.MinAbilityMet[eff] ? cv.SpellsPerDayLeft[eff] : (byte)0;
                if (uses > bestUses) bestUses = uses;
            }
            if (!any) continue;
            list.Add(new CascadeItem(
                $"Level {eff}",
                hasChildren: true,
                count: bestUses.ToString(),
                tag: new RadialMetaLevelTag(page, wedge, metaBit, eff)));
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(No eligible spells)", disabled: true) };
    }

    internal static CascadeItem[] BuildAssignMetaSpellsForLevel(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup, byte page, byte wedge, byte metaBit, byte effLv)
    {
        var seen = new HashSet<(uint, byte, byte, byte)>();
        var list = new List<CascadeItem>();
        for (int c = 0; c < snap.Classes.Count; c++)
        {
            CasterClassView cv = snap.Classes[c];
            if (cv.MemorizesSpells) continue;
            byte uses = cv.MinAbilityMet[effLv] ? cv.SpellsPerDayLeft[effLv] : (byte)0;
            string countStr = uses.ToString();
            for (byte baseLv = 0; baseLv < SpellbookSnapshot.MaxLevels; baseLv++)
            {
                var known = cv.Known[baseLv];
                for (int k = 0; k < known.Count; k++)
                {
                    KnownSpellItem ki = known[k];
                    SpellInfo? info = lookup(ki.SpellId);
                    if (info == null) continue;
                    if (snap.EffectiveSpellLevel(baseLv, metaBit, info.AllowedMeta) != effLv) continue;
                    byte dom = ki.IsDomain ? baseLv : (byte)0;
                    if (!seen.Add((ki.SpellId, cv.MultiClassIdx, dom, metaBit))) continue;
                    string label = MetaMagicDef.FormatSpellName(info.Name, metaBit);
                    if (info.HasSubSpells)
                    {
                        list.Add(new CascadeItem(label, icon: info.Icon, hasChildren: true, count: countStr,
                            tag: new RadialAssignSubRootTag(page, wedge, ki.SpellId, cv.MultiClassIdx, dom, metaBit, label, info.Icon, countStr)));
                    }
                    else
                    {
                        list.Add(new CascadeItem(label, icon: info.Icon, count: countStr,
                            tag: new RadialAssignTag(page, wedge, ki.SpellId, cv.MultiClassIdx, dom, metaBit)));
                    }
                }
            }
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(Empty)", disabled: true) };
    }

    internal static CascadeItem[] BuildWedgeMetaItems(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup,
        byte page, byte wedge, uint spellId, byte classIdx, byte domainLevel, byte currentMeta)
    {
        SpellInfo? info = lookup(spellId);
        uint masterId = info?.EffectiveMasterId ?? spellId;
        SpellInfo? masterInfo = masterId != spellId ? lookup(masterId) : info;
        byte normUses = snap.UsesLeftFor(spellId, classIdx, domainLevel, 0, masterId, masterInfo?.AllowedMeta ?? info?.AllowedMeta ?? (byte)0);
        var list = new List<CascadeItem>(8)
        {
            new(currentMeta == 0 ? $"• {MetaMagicDef.Names[0]}" : MetaMagicDef.Names[0], count: normUses.ToString(), tag: new RadialSetMetaTag(page, wedge, 0)),
        };

        if (TryFindSpontaneousMetaBase(snap, lookup, spellId, classIdx, domainLevel, out CasterClassView? cv, out byte baseLv, out byte allowedMeta)
            && cv != null)
        {
            for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
            {
                byte bit = MetaMagicDef.Bits[i];
                if ((snap.OwnedMetaMask & bit) == 0) continue;
                byte eff = snap.EffectiveSpellLevel(baseLv, bit, allowedMeta);
                if (eff >= SpellbookSnapshot.MaxLevels) continue;
                byte uses = cv.MinAbilityMet[eff] ? cv.SpellsPerDayLeft[eff] : (byte)0;
                string name = $"{MetaMagicDef.FullName(bit)} ({MetaMagicDef.FormatCost(snap.MetaCost(bit))}, Lv {eff})";
                list.Add(new CascadeItem(
                    currentMeta == bit ? $"• {name}" : name,
                    count: uses.ToString(),
                    tag: new RadialSetMetaTag(page, wedge, bit)));
            }
        }
        return list.ToArray();
    }

    internal static CascadeItem[] BuildSpontaneousMetaCastItems(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup,
        SpellInfo info, byte classIdx, byte domainLevel, bool fromQuickcast)
    {
        if (!TryFindSpontaneousMetaBase(snap, lookup, info.SpellId, classIdx, domainLevel, out CasterClassView? cv, out byte baseLv, out byte allowedMeta)
            || cv == null)
            return new[] { new CascadeItem("(No metamagic available)", disabled: true) };

        var list = new List<CascadeItem>(6);
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            if ((snap.OwnedMetaMask & bit) == 0) continue;
            byte eff = snap.EffectiveSpellLevel(baseLv, bit, allowedMeta);
            if (eff >= SpellbookSnapshot.MaxLevels) continue;
            byte uses = cv.MinAbilityMet[eff] ? cv.SpellsPerDayLeft[eff] : (byte)0;
            string label = $"{MetaMagicDef.FullName(bit)} ({MetaMagicDef.FormatCost(snap.MetaCost(bit))}, Lv {eff})";
            if (info.HasSubSpells)
            {
                list.Add(new CascadeItem(label, hasChildren: true, disabled: uses == 0, count: uses.ToString(),
                    tag: new MetaSubSpellCastRootTag(info, classIdx, domainLevel, bit, uses, fromQuickcast)));
            }
            else
            {
                list.Add(new CascadeItem(label, disabled: uses == 0, count: uses.ToString(),
                    tag: new MetaCastTag(info.SpellId, classIdx, domainLevel, bit, fromQuickcast)));
            }
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(No metamagic available)", disabled: true) };
    }

    internal static CascadeItem[] BuildAssignSpellsForLevel(
        SpellbookSnapshot snap, Func<uint, SpellInfo?> lookup, byte page, byte wedge, byte lv)
    {
        var seen = new HashSet<(uint, byte, byte, byte)>();
        var list = new List<CascadeItem>();
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            if (e.SpellLevel != lv) continue;
            if (!seen.Add((e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta))) continue;
            string label = MetaMagicDef.FormatSpellName(e.Info.Name, e.Meta);
            string countStr = e.UsesLeft.ToString();
            if (e.Info.HasSubSpells)
            {
                list.Add(new CascadeItem(label, icon: e.Info.Icon, hasChildren: true, count: countStr,
                    tag: new RadialAssignSubRootTag(page, wedge, e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta, label, e.Info.Icon, countStr)));
            }
            else
            {
                list.Add(new CascadeItem(label, icon: e.Info.Icon, count: countStr,
                    tag: new RadialAssignTag(page, wedge, e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta)));
            }
        }
        for (int c = 0; c < snap.Classes.Count; c++)
        {
            CasterClassView cv = snap.Classes[c];
            var known = cv.Known[lv];
            for (int k = 0; k < known.Count; k++)
            {
                KnownSpellItem ki = known[k];
                byte dom = ki.IsDomain ? lv : (byte)0;
                if (!seen.Add((ki.SpellId, cv.MultiClassIdx, dom, 0))) continue;
                SpellInfo? info = lookup(ki.SpellId);
                string label = info != null ? info.Name : $"Spell #{ki.SpellId}";
                string icon = info?.Icon ?? "";
                if (info != null && info.HasSubSpells)
                {
                    list.Add(new CascadeItem(label, icon: icon, hasChildren: true,
                        tag: new RadialAssignSubRootTag(page, wedge, ki.SpellId, cv.MultiClassIdx, dom, 0, label, icon, "")));
                }
                else
                {
                    list.Add(new CascadeItem(label, icon: icon,
                        tag: new RadialAssignTag(page, wedge, ki.SpellId, cv.MultiClassIdx, dom, 0)));
                }
            }
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(Empty)", disabled: true) };
    }

    internal static CascadeItem[] BuildAssignSubSpells(Func<uint, SpellInfo?> lookup, RadialAssignSubRootTag sr)
    {
        SpellInfo? parentInfo = lookup(sr.SpellId);
        uint[] subs = parentInfo?.SubSpells ?? Array.Empty<uint>();
        var list = new List<CascadeItem>(subs.Length + 1)
        {
            new($"{sr.Label} (Sub-Menu)", icon: sr.Icon, count: sr.Count,
                tag: new RadialAssignTag(sr.Page, sr.Wedge, sr.SpellId, sr.ClassIdx, sr.DomainLevel, sr.Meta)),
        };
        for (int i = 0; i < subs.Length; i++)
        {
            uint subId = subs[i];
            SpellInfo? subInfo = lookup(subId);
            string baseName = subInfo != null ? subInfo.Name : $"Spell #{subId}";
            string label = MetaMagicDef.FormatSpellName(baseName, sr.Meta);
            list.Add(new CascadeItem(label, icon: subInfo?.Icon ?? "", count: sr.Count,
                tag: new RadialAssignTag(sr.Page, sr.Wedge, subId, sr.ClassIdx, sr.DomainLevel, sr.Meta))
            {
                RuleAbove = i == 0,
            });
        }
        return list.ToArray();
    }

    private static void ClearCtxDrag()
    {
        _s.CtxDragArmed = false;
        _s.CtxDragActive = false;
        _s.CtxDragIcon = "";
    }

    private static void CloseCtxMenu()
    {
        ClearCtxDrag();
        _s.CtxMenu.Close();
        _s.CtxHandler = null;
        _s.CtxChildren = null;
        if (_s.CtxWin != null) _s.CtxWin.SuppressChords = false;
        SyncKeyboard();
    }

    private static CascadeItem[] BuildRadialCategoryItems(
        uint spellId, byte classIdx, byte domainLevel, byte meta, bool includeSubSpells = true, bool includeMeta = true)
    {
        EnsureCharLoaded();
        string[] names = _s.Radial.GetPageNames(_s.Snap.CharacterKey);
        SpellInfo? info = includeSubSpells ? SpellbookNative.GetSpellInfo(spellId) : null;
        bool hasSubs = info is { HasSubSpells: true };
        bool hasMeta = includeMeta && meta == 0
            && TryFindSpontaneousMetaBase(_s.Snap, SpellbookNative.GetSpellInfo, spellId, classIdx, domainLevel, out _, out _, out _);
        var list = new List<CascadeItem>(SpellbookStore.MaxRadialPages + (hasSubs ? 1 : 0) + (hasMeta ? 1 : 0));
        for (byte p = 0; p < SpellbookStore.MaxRadialPages; p++)
            list.Add(new CascadeItem($"{p + 1}. {names[p]}", tag: new RadialAddTag(spellId, classIdx, domainLevel, meta, p)));
        if (hasSubs)
            list.Add(new CascadeItem("Sub-Spell", hasChildren: true,
                tag: new RadialAddSubRootTag(spellId, classIdx, domainLevel, meta)) { RuleAbove = true });
        if (hasMeta)
            list.Add(new CascadeItem("With Metamagic", hasChildren: true,
                tag: new RadialAddMetaRootTag(spellId, classIdx, domainLevel)) { RuleAbove = !hasSubs });
        return list.ToArray();
    }

    private static CascadeItem[]? ResolveRadialAddSubChildren(object? tag)
    {
        if (tag is RadialAddSubRootTag sr)
        {
            SpellInfo? parentInfo = SpellbookNative.GetSpellInfo(sr.SpellId);
            if (parentInfo == null || !parentInfo.HasSubSpells) return null;
            uint[] subs = parentInfo.SubSpells;
            var items = new CascadeItem[subs.Length];
            for (int i = 0; i < subs.Length; i++)
            {
                uint subId = subs[i];
                SpellInfo? subInfo = SpellbookNative.GetSpellInfo(subId);
                string baseName = subInfo != null ? subInfo.Name : $"Spell #{subId}";
                string name = MetaMagicDef.FormatSpellName(baseName, sr.Meta);
                items[i] = new CascadeItem(name, icon: subInfo?.Icon ?? "", hasChildren: true,
                    tag: new RadialAddSubPickTag(subId, sr.ClassIdx, sr.DomainLevel, sr.Meta));
            }
            return items;
        }
        if (tag is RadialAddSubPickTag sp)
            return BuildRadialCategoryItems(sp.SubSpellId, sp.ClassIdx, sp.DomainLevel, sp.Meta, includeSubSpells: false, includeMeta: false);
        if (tag is RadialAddMetaRootTag mr)
        {
            if (!TryFindSpontaneousMetaBase(_s.Snap, SpellbookNative.GetSpellInfo, mr.SpellId, mr.ClassIdx, mr.DomainLevel,
                    out _, out byte baseLv, out byte allowedMeta))
                return null;
            var items = new List<CascadeItem>(6);
            for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
            {
                byte bit = MetaMagicDef.Bits[i];
                if ((_s.Snap.OwnedMetaMask & bit) == 0) continue;
                byte eff = _s.Snap.EffectiveSpellLevel(baseLv, bit, allowedMeta);
                if (eff >= SpellbookSnapshot.MaxLevels) continue;
                items.Add(new CascadeItem(
                    $"{MetaMagicDef.FullName(bit)} ({MetaMagicDef.FormatCost(_s.Snap.MetaCost(bit))}, Lv {eff})",
                    hasChildren: true,
                    tag: new RadialAddMetaPickTag(mr.SpellId, mr.ClassIdx, mr.DomainLevel, bit)));
            }
            return items.Count > 0 ? items.ToArray() : null;
        }
        if (tag is RadialAddMetaPickTag mp)
            return BuildRadialCategoryItems(mp.SpellId, mp.ClassIdx, mp.DomainLevel, mp.Meta, includeSubSpells: true, includeMeta: false);
        return null;
    }

    private static void OpenSpellbookContextMenu(float x, float y, SpellContextRequest req)
    {
        SpellInfo? info = SpellbookNative.GetSpellInfo(req.SpellId);
        bool hasSubs = info is { HasSubSpells: true };
        byte usesLeft = _s.Snap.UsesLeftFor(req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta,
            info?.EffectiveMasterId ?? uint.MaxValue, info?.AllowedMeta ?? (byte)0);
        bool hasSpontMeta = info != null
            && TryFindSpontaneousMetaBase(_s.Snap, SpellbookNative.GetSpellInfo, req.SpellId, req.MultiClassIdx, req.DomainLevel, out _, out _, out _);
        var items = new List<CascadeItem>
        {
            new("Cast Spell", hasChildren: hasSubs, tag: "cast"),
            new("Cast on Self", hasChildren: hasSubs, tag: "self"),
        };
        if (hasSpontMeta)
            items.Add(new CascadeItem("Cast with Metamagic", hasChildren: true, tag: "cast_meta"));
        items.Add(new CascadeItem("Examine Spell", hasChildren: hasSubs, tag: "examine"));
        items.Add(new CascadeItem("Add to Spell Radial", hasChildren: true, tag: "add_radial"));
        if (info is not { Hostile: true })
            items.Add(new CascadeItem("Add to Buff Sequence", hasChildren: true, tag: "add_buff"));
        AddExclusionItems(items, _s.Exclusions, req.SpellId, req.Meta, _s.Snap.OwnedMetaMask);
        if (req.IsMemSlot)
        {
            var forget = new CascadeItem(req.IsReadied ? "Forget Spell (readied!)" : "Forget Spell", tag: "forget") { RuleAbove = true };
            items.Add(forget);
        }

        OpenCtxMenu(x, y, items.ToArray(),
            onPick: tag =>
            {
                if (tag is SubSpellCastTag or SubSpellExamineTag)
                {
                    HandleSubSpellPick(tag);
                }
                else if (tag is MetaCastTag mc)
                {
                    SpellbookNative.PlaySound(SpellSounds.Cast);
                    SpellbookNative.CastSpell(_s.Snap, mc.SpellId, mc.ClassIdx, mc.DomainLevel, mc.Meta, spontaneous: false, forceSelf: false);
                }
                else if (tag is string s)
                {
                    switch (s)
                    {
                        case "cast": SpellbookNative.CastSpell(_s.Snap, req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, forceSelf: false); break;
                        case "self": SpellbookNative.CastSpell(_s.Snap, req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, forceSelf: true); break;
                        case "examine": SpellbookNative.ExamineSpell(req.SpellId); break;
                        case "exclude": ToggleExclusion(req.SpellId, req.Meta, whole: false); break;
                        case "exclude_all": ToggleExclusion(req.SpellId, req.Meta, whole: true); break;
                        case "forget":
                            if (_s.Book.SelectedLevel >= 0 && SpellbookNative.SendUnmemorize(req.MultiClassIdx, (byte)_s.Book.SelectedLevel, req.MemSlotIdx))
                                SpellbookNative.PlaySound(SpellSounds.SpellErase);
                            break;
                    }
                }
                else if (tag is RadialAddTag rt)
                {
                    _s.Radial.AddSpellToPage(_s.Snap.CharacterKey, rt.Page, rt.SpellId, rt.ClassIdx, rt.DomainLevel, rt.Meta);
                }
                else if (tag is BuffAddTag bt)
                {
                    BuffAddStep(bt.Seq, bt.SpellId, bt.ClassIdx, bt.DomainLevel, bt.Meta, bt.Spontaneous);
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "add_radial") return BuildRadialCategoryItems(req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta);
                    if (s == "add_buff")
                        return BuildBuffSeqItems(info, req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous);
                    if (s == "cast_meta" && info != null)
                        return BuildSpontaneousMetaCastItems(_s.Snap, SpellbookNative.GetSpellInfo, info, req.MultiClassIdx, req.DomainLevel, fromQuickcast: false);
                    if (hasSubs && info != null)
                    {
                        if (s == "cast") return BuildSubSpellCastItems(info, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, usesLeft, forceSelf: false, fromQuickcast: false);
                        if (s == "self") return BuildSubSpellCastItems(info, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, usesLeft, forceSelf: true, fromQuickcast: false);
                        if (s == "examine") return BuildSubSpellExamineItems(info);
                    }
                }
                else if (tag is MetaSubSpellCastRootTag msr)
                {
                    return BuildSubSpellCastItems(msr.ParentInfo, msr.ClassIdx, msr.DomainLevel, msr.Meta,
                        spontaneous: false, msr.UsesLeft, forceSelf: false, fromQuickcast: msr.FromQuickcast);
                }
                return tag is BuffSeqPickTag bp ? BuildBuffAddSubItems(bp) : ResolveRadialAddSubChildren(tag);
            });
    }

    private static void OpenQuickcastSpellMenu(float x, float y, ReadySpellEntry entry)
    {
        bool hasSubs = entry.Info.HasSubSpells;
        bool hasSpontMeta = TryFindSpontaneousMetaBase(_s.Snap, SpellbookNative.GetSpellInfo, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, out _, out _, out _);
        var items = new List<CascadeItem>
        {
            new("Cast Spell", hasChildren: hasSubs, tag: "cast"),
            new("Cast on Self", hasChildren: hasSubs, tag: "self"),
        };
        if (hasSpontMeta)
            items.Add(new CascadeItem("Cast with Metamagic", hasChildren: true, tag: "cast_meta"));
        items.Add(new CascadeItem("Examine Spell", hasChildren: hasSubs, tag: "examine"));
        items.Add(new CascadeItem("Add to Spell Radial", hasChildren: true, tag: "add_radial"));
        if (!entry.Info.Hostile)
            items.Add(new CascadeItem("Add to Buff Sequence", hasChildren: true, tag: "add_buff"));
        AddExclusionItems(items, _s.Exclusions, entry.SpellId, entry.Meta, _s.Snap.OwnedMetaMask);
        items.Add(new CascadeItem("Spellbook Settings...", tag: "settings") { RuleAbove = true });

        OpenCtxMenu(x, y, items.ToArray(),
            onPick: tag =>
            {
                if (tag is SubSpellCastTag or SubSpellExamineTag)
                {
                    HandleSubSpellPick(tag);
                }
                else if (tag is MetaCastTag mc)
                {
                    SpellbookNative.PlaySound(SpellSounds.Cast);
                    if (mc.FromQuickcast) _s.Qc.FlashSpell(mc.SpellId, mc.Meta);
                    SpellbookNative.CastSpell(_s.Snap, mc.SpellId, mc.ClassIdx, mc.DomainLevel, mc.Meta, spontaneous: false, forceSelf: false);
                }
                else if (tag is string s)
                {
                    switch (s)
                    {
                        case "cast": SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: false); break;
                        case "self": SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: true); break;
                        case "examine": SpellbookNative.ExamineSpell(entry.SpellId); break;
                        case "exclude": ToggleExclusion(entry.SpellId, entry.Meta, whole: false); break;
                        case "exclude_all": ToggleExclusion(entry.SpellId, entry.Meta, whole: true); break;
                        case "settings": SpellbookNative.PlaySound(SpellSounds.Button); KnobPanelService.Open(SpellbookKnobs.G); break;
                    }
                }
                else if (tag is RadialAddTag rt)
                {
                    _s.Radial.AddSpellToPage(_s.Snap.CharacterKey, rt.Page, rt.SpellId, rt.ClassIdx, rt.DomainLevel, rt.Meta);
                }
                else if (tag is BuffAddTag bt)
                {
                    BuffAddStep(bt.Seq, bt.SpellId, bt.ClassIdx, bt.DomainLevel, bt.Meta, bt.Spontaneous);
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "add_radial") return BuildRadialCategoryItems(entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta);
                    if (s == "add_buff")
                        return BuildBuffSeqItems(entry.Info, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous);
                    if (s == "cast_meta")
                        return BuildSpontaneousMetaCastItems(_s.Snap, SpellbookNative.GetSpellInfo, entry.Info, entry.MultiClassIdx, entry.DomainLevel, fromQuickcast: true);
                    if (hasSubs)
                    {
                        if (s == "cast") return BuildSubSpellCastItems(entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf: false, fromQuickcast: true);
                        if (s == "self") return BuildSubSpellCastItems(entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf: true, fromQuickcast: true);
                        if (s == "examine") return BuildSubSpellExamineItems(entry.Info);
                    }
                }
                else if (tag is MetaSubSpellCastRootTag msr)
                {
                    return BuildSubSpellCastItems(msr.ParentInfo, msr.ClassIdx, msr.DomainLevel, msr.Meta,
                        spontaneous: false, msr.UsesLeft, forceSelf: false, fromQuickcast: msr.FromQuickcast);
                }
                return tag is BuffSeqPickTag bp ? BuildBuffAddSubItems(bp) : ResolveRadialAddSubChildren(tag);
            });
    }

    private static void OpenQuickcastWindowMenu(float x, float y)
    {
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        bool compact = SpellbookKnobs.QuickcastCompact.V;
        bool growBottom = SpellbookKnobs.QuickcastGrowBottom.V;
        bool clickThrough = SpellbookKnobs.QuickcastClickThrough.V;
        bool readyOnly = SpellbookKnobs.QuickcastReadyOnly.V;
        int pct = (int)MathF.Round(Math.Clamp(SpellbookKnobs.QuickcastOpacity.V, 0f, 1f) * 100f);
        bool showQcMeta = _s.Snap.HasSpontaneousCaster && _s.Snap.OwnedMetaMask != 0;

        var items = new List<CascadeItem>
        {
            new(locked ? "Unlock Quickcast" : "Lock Quickcast", tag: "lock"),
            new(compact ? "List View" : "Compact Icon Grid", tag: "compact"),
            new(SpellbookKnobs.QuickcastIsland.V ? "Window Mode" : "Island Mode", tag: "island"),
            SpellbookKnobs.QuickcastIsland.V
                ? new CascadeItem("Grow Toward", hasChildren: true, tag: "qc_grow")
                : new CascadeItem(growBottom ? "Grow Spells from Top" : "Grow Spells from Bottom", tag: "growbottom"),
            new(SpellbookKnobs.QuickcastAscending.V ? "Highest Spell Level First" : "Lowest Spell Level First", tag: "ascending"),
            new(clickThrough ? "Disable Click-Through" : "Click-Through Non-Spells", tag: "clickthrough"),
            new(readyOnly ? "Show Expended Spells" : "Ready Spells Only", tag: "readyonly"),
            new(SpellbookKnobs.QuickcastRightSelf.V ? "Right-Click Opens Spell Menu" : "Right-Click Casts on Self", tag: "rightself"),
            new(_s.Qc.ShowExcluded ? "Hide Excluded Spells" : "Show Excluded Spells", tag: "showexcl"),
        };
        if (showQcMeta)
        {
            string activeMetaLabel = _s.Qc.ActiveMeta == 0
                ? "Normal"
                : _s.Qc.ActiveMeta == QuickcastWindow.MetaAll
                    ? "All"
                    : MetaMagicDef.FullName(_s.Qc.ActiveMeta);
            items.Add(new CascadeItem($"Metamagic: {activeMetaLabel}", hasChildren: true, tag: "qc_meta"));
        }
        items.Add(new CascadeItem($"Background Opacity: {pct}%", hasChildren: true, tag: "opacity"));
        items.Add(new CascadeItem("Spellbook Settings...", tag: "settings") { RuleAbove = true });
        if (!locked)
            items.Add(new CascadeItem("Close Quickcast", tag: "close"));

        OpenCtxMenu(x, y, items.ToArray(),
            onPick: tag =>
            {
                if (tag is float op) { SpellbookKnobs.QuickcastOpacity.Set(op); return; }
                if (tag is IslandGrowTag gt) { SpellbookKnobs.IslandGrow.Set(gt.Grow); return; }
                if (tag is QuickcastMetaTag mt) { _s.Qc.ActiveMeta = mt.Meta; SpellbookNative.PlaySound(SpellSounds.Button); return; }
                if (tag is not string s) return;
                switch (s)
                {
                    case "lock": SpellbookKnobs.QuickcastLocked.Set(!SpellbookKnobs.QuickcastLocked.V); break;
                    case "compact": SpellbookKnobs.QuickcastCompact.Set(!SpellbookKnobs.QuickcastCompact.V); break;
                    case "growbottom": SpellbookKnobs.QuickcastGrowBottom.Set(!SpellbookKnobs.QuickcastGrowBottom.V); break;
                    case "island": SpellbookKnobs.QuickcastIsland.Set(!SpellbookKnobs.QuickcastIsland.V); break;
                    case "ascending": SpellbookKnobs.QuickcastAscending.Set(!SpellbookKnobs.QuickcastAscending.V); break;
                    case "clickthrough": SpellbookKnobs.QuickcastClickThrough.Set(!SpellbookKnobs.QuickcastClickThrough.V); break;
                    case "readyonly": SpellbookKnobs.QuickcastReadyOnly.Set(!SpellbookKnobs.QuickcastReadyOnly.V); break;
                    case "rightself": SpellbookKnobs.QuickcastRightSelf.Set(!SpellbookKnobs.QuickcastRightSelf.V); break;
                    case "showexcl": _s.Qc.ShowExcluded = !_s.Qc.ShowExcluded; break;
                    case "settings": SpellbookNative.PlaySound(SpellSounds.Button); KnobPanelService.Open(SpellbookKnobs.G); break;
                    case "close": if (!SpellbookKnobs.QuickcastLocked.V) { _s.Qc.Open = false; _s.Qc.CancelPlacement(); PersistQuickcastOpen(false); } break;
                }
            },
            onChildren: tag =>
            {
                if (tag is not string s) return null;
                if (s == "qc_grow")
                {
                    var grows = new CascadeItem[SpellbookKnobs.IslandGrowValues.Length];
                    for (int i = 0; i < grows.Length; i++)
                    {
                        int grow = SpellbookKnobs.IslandGrowValues[i];
                        string name = SpellbookKnobs.IslandGrowNames[i];
                        grows[i] = new CascadeItem(SpellbookKnobs.IslandGrow.V == grow ? $"• {name}" : name, tag: new IslandGrowTag(grow));
                    }
                    return grows;
                }
                if (s == "qc_meta")
                {
                    byte cur = _s.Qc.ActiveMeta;
                    var list = new List<CascadeItem>(8)
                    {
                        new(cur == 0 ? "• Normal" : "Normal", tag: new QuickcastMetaTag(0)),
                    };
                    for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
                    {
                        byte bit = MetaMagicDef.Bits[i];
                        if ((_s.Snap.OwnedMetaMask & bit) == 0) continue;
                        string name = $"{MetaMagicDef.FullName(bit)} (+{_s.Snap.MetaCost(bit)})";
                        list.Add(new CascadeItem(cur == bit ? $"• {name}" : name, tag: new QuickcastMetaTag(bit)));
                    }
                    list.Add(new CascadeItem(cur == QuickcastWindow.MetaAll ? "• All" : "All", tag: new QuickcastMetaTag(QuickcastWindow.MetaAll)) { RuleAbove = true });
                    return list.ToArray();
                }
                if (s == "opacity")
                {
                    return new CascadeItem[]
                    {
                        new("100% (Opaque)", tag: 1.0f),
                        new("75%", tag: 0.75f),
                        new("50%", tag: 0.50f),
                        new("25%", tag: 0.25f),
                        new("0% (Transparent)", tag: 0.0f),
                    };
                }
                return null;
            });
    }

    private static bool OnCtxMouseButton(bool down, int btn, float x, float y)
    {
        if (!_s.CtxMenu.Open) return false;
        if (down && btn == 1)
        {
            ClearCtxDrag();
            int lv = _s.CtxMenu.LevelAt(x, y);
            int row = lv >= 0 ? _s.CtxMenu.ItemAt(lv, x, y) : -1;
            if (lv >= 0 && row >= 0)
            {
                CascadeItem it = _s.CtxMenu.Level(lv).Items[row];
                if (!it.HasChildren && TryExtractDraggableSpell(
                        it.Tag, SpellbookNative.GetSpellInfo,
                        out uint sid, out byte ci, out byte dom, out byte meta, out string icon))
                {
                    _s.CtxDragArmed = true;
                    _s.CtxDragActive = false;
                    _s.CtxDragStartX = _s.CtxDragX = x;
                    _s.CtxDragStartY = _s.CtxDragY = y;
                    _s.CtxDragSpellId = sid;
                    _s.CtxDragClassIdx = ci;
                    _s.CtxDragDomainLevel = dom;
                    _s.CtxDragMeta = meta;
                    _s.CtxDragIcon = icon;
                }
            }
        }
        else if (!down && btn == 1 && _s.CtxDragActive)
        {
            uint sid = _s.CtxDragSpellId;
            byte ci = _s.CtxDragClassIdx, dom = _s.CtxDragDomainLevel, meta = _s.CtxDragMeta;
            CloseCtxMenu();
            long packed = RustHost.SpellPackId((ushort)sid, ci, dom, meta, spontaneous: false);
            TryDropSpellToQuickbar(x, y, packed);
            return true;
        }
        else if (!down && btn == 1 && _s.CtxDragArmed)
        {
            ClearCtxDrag();
        }
        else if (down)
        {
            ClearCtxDrag();
        }

        CascadeAction a = down ? _s.CtxMenu.MouseDown(x, y, btn) : _s.CtxMenu.MouseUp();
        HandleCtxAction(a);
        return true;
    }

    private static bool OnCtxMouseMove(float x, float y)
    {
        if (!_s.CtxMenu.Open) return false;
        _s.CtxDragX = x;
        _s.CtxDragY = y;
        if (_s.CtxDragArmed && !_s.CtxDragActive)
        {
            float dx = x - _s.CtxDragStartX;
            float dy = y - _s.CtxDragStartY;
            float thresh = 5f * MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);
            if (dx * dx + dy * dy > thresh * thresh)
                _s.CtxDragActive = true;
        }
        if (_s.CtxDragActive) return _s.CtxMenu.Contains(x, y);
        _s.CtxMenu.MouseMove(x, y);
        return true;
    }

    private static bool OnCtxMouseWheel(float dy)
    {
        if (!_s.CtxMenu.Open) return false;
        _s.CtxMenu.MouseWheel((int)dy);
        return true;
    }

    private static bool OnCtxKey(int sdlKey, int mods = 0)
        => DispatchCtxKey(_s.CtxMenu, _s.CtxDragActive || _s.CtxDragArmed, sdlKey, ClearCtxDrag, HandleCtxAction, mods);

    /// <summary>Route a key while a Spellbook/Quickcast/Radial context menu is open: keeps Escape (including drag cancel),
    /// Enter, and enabled 1-9 context-menu hotkeys, passing every other key through to the game so keyboard movement stays live.</summary>
    internal static bool DispatchCtxKey(
        CascadeMenu menu, bool dragActiveOrArmed, int sdlKey,
        Action clearDrag, Action<CascadeAction> handleAction, int mods = 0)
    {
        if (!menu.Open) return false;
        if (sdlKey == 0x1B && dragActiveOrArmed) // not-an-offset: SDLK_ESCAPE
        {
            clearDrag();
            return true;
        }
        if (!menu.TakesKey((uint)sdlKey, mods)) return false;
        CascadeAction a = menu.Key((uint)sdlKey, mods);
        handleAction(a);
        return true;
    }

    private static void HandleCtxAction(CascadeAction a)
    {
        switch (a.Kind)
        {
            case CascadeActionKind.CloseAll:
                CloseCtxMenu();
                break;
            case CascadeActionKind.RequestChildren:
                if (a.Level >= 0 && a.Level < _s.CtxMenu.Depth)
                {
                    CascadeItem item = _s.CtxMenu.Level(a.Level).Items[a.Row];
                    CascadeItem[]? kids = _s.CtxChildren?.Invoke(item.Tag);
                    if (kids != null && kids.Length > 0)
                        _s.CtxMenu.OpenChild(a.Level, a.Row, kids);
                }
                break;
            case CascadeActionKind.Activate:
                if (a.Level >= 0 && a.Level < _s.CtxMenu.Depth)
                {
                    object? tag = _s.CtxMenu.Level(a.Level).Items[a.Row].Tag;
                    Action<object?>? handler = _s.CtxHandler;
                    CloseCtxMenu();
                    handler?.Invoke(tag);
                    SyncKeyboard();
                }
                break;
        }
    }

    private static void DrawCtxMenu()
    {
        if (!_s.CtxMenu.Open) return;
        GlyphAtlas? atlas = _s.CtxAtlas ?? _s.Text;
        if (atlas == null) return;
        CascadeAction tick = _s.CtxMenu.Tick(Environment.TickCount64);
        if (tick.Kind != CascadeActionKind.None) HandleCtxAction(tick);
        if (!_s.CtxMenu.Open) return;

        _s.CtxBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        _s.CtxBatch.Reset(atlas.SolidU, atlas.SolidV);
        _s.CtxBatch.Outline = _s.CtxHalo;
        CascadeStyle style = BuildCascadeStyle();
        var paint = new CascadePainter { Skin = _s.CtxSkin.ArmOnly(_s.Log, "") };
        _s.CtxMenu.Render(ref paint, _s.CtxBatch, atlas, atlas.Ascent, in style, paint.Skin);

        if (_s.CtxDragActive && !string.IsNullOrEmpty(_s.CtxDragIcon))
        {
            float scale = MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);
            float sz = 28f * scale;
            var drag = new SpellIconQuad(_s.CtxDragIcon, _s.CtxDragX - sz * 0.5f, _s.CtxDragY - sz * 0.5f, sz, sz, 0.92f, Meta: _s.CtxDragMeta);
            TextRig.DrawIcon(drag.ResRef, drag.X, drag.Y, drag.W, drag.H, drag.Alpha);
            if (drag.Meta != 0)
            {
                GlyphAtlas badgeAtlas = _s.Small ?? atlas;
                _s.CtxBatch.Reset(badgeAtlas.SolidU, badgeAtlas.SolidV);
                _s.CtxBatch.Outline = Halo;
                DrawDraggedSpellBadge(_s.CtxBatch, badgeAtlas, drag);
                if (_s.CtxBatch.VertexCount > 0)
                    TextRig.DrawBatch(_s.CtxBatch.AsSpan(), _s.CtxBatch.VertexCount);
            }
        }
    }

    private static void DrawDraggedSpellBadge(VertexBatch b, GlyphAtlas small, in SpellIconQuad drag)
    {
        string letter = MetaMagicDef.ShortLetter(drag.Meta);
        if (letter.Length == 0) return;
        float s = MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);
        float mw = UiText.Measure(small, letter) + 3.5f * s;
        float mh = small.LineHeight * 0.9f;
        float x1 = drag.X + drag.W;
        float x0 = MathF.Max(drag.X, x1 - mw);
        float y0 = drag.Y;
        float y1 = MathF.Min(drag.Y + drag.H, y0 + mh);
        PanelChrome.Fill(b, x0, y0, x1, y1, PanelChrome.PanelBg, 0.88f * drag.Alpha);
        UiText.Draw(b, small, letter, x0 + 1.75f * s, y0 + small.Ascent * 0.9f, PanelChrome.Accent2, x1, drag.Alpha);
    }

    private static void RegisterCommands()
    {
        CommandRegistry.Global.Register("/quickcast", "Toggle the NWN2-style Quickcast widget", _ =>
        {
            if (!SpellbookKnobs.Enabled.V) return "Enable spellbook.enabled first (/spellbook enabled on)";
            ToggleQuickcast();
            return _s.Qc.Open ? "Quickcast opened." : "Quickcast closed.";
        }, "/qc");

        CommandRegistry.Global.Register("/spellradial", "Open the Spell Radial, or /spellradial rename <1-8> <name> | renameprofile <name>", args =>
        {
            if (!SpellbookKnobs.Enabled.V) return "Enable spellbook.enabled first (/spellbook enabled on)";
            string trimmed = args.Trim();
            if (trimmed.StartsWith("renameprofile ", StringComparison.OrdinalIgnoreCase))
            {
                string newName = trimmed["renameprofile ".Length..].Trim();
                if (newName.Length == 0) return "Usage: /spellradial renameprofile <name>";
                SpellbookNative.FillSnapshot(_s.Snap);
                EnsureCharLoaded();
                _s.Radial.RenameProfile(_s.Snap.CharacterKey, newName);
                return "";
            }
            if (trimmed.StartsWith("rename ", StringComparison.OrdinalIgnoreCase))
            {
                string[] parts = trimmed.Split(' ', 3, StringSplitOptions.RemoveEmptyEntries);
                if (parts.Length < 3 || !int.TryParse(parts[1], out int pnum) || pnum < 1 || pnum > SpellbookStore.MaxRadialPages)
                    return "Usage: /spellradial rename <1-8> <name>";
                SpellbookNative.FillSnapshot(_s.Snap);
                EnsureCharLoaded();
                _s.Radial.RenamePage(_s.Snap.CharacterKey, (byte)(pnum - 1), parts[2]);
                return "";
            }
            OpenRadialAt(TextRig.ViewportW / 2, TextRig.ViewportH / 2);
            return "";
        }, "/srad");

        CommandRegistry.Global.Register("/autobuff", "Run the selected buff sequence, or /autobuff <name> | stop | list | feats | add <feat or ability>", BuffCommand);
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
            _s.Qc.CancelPlacement();
            SyncKeyboard();
        }
    }

    internal static void Relayout()
    {
        _s.LayoutDirty = true;
        RefreshKeys();
    }

    /// <summary>The server disabled the spellbook while ours was up (<see cref="Window.OnPanelDisabled"/>): close it,
    /// as the stock spellbook closes.</summary>
    private static void OnSpellbookPanelDisabled()
    {
        if (!_s.Book.Open) return;
        _s.Book.Open = false;
        _s.Book.CancelPlacement();
        CloseCtxMenu();
        SyncKeyboard();
    }

    /// <summary>The engine's spellbook toggle, which CX takes over whole. The stock function asks whether the server
    /// has the panel disabled before it opens one, so this asks too. A server <c>PopUpGUIPanel</c> only ever opens.</summary>
    internal static void ToggleSpellbook()
    {
        if (!_s.Ready || !GameGate.InGame) return;
        if (_s.Book.Open ? GuiPanels.ServerPopup : GuiPanels.RefuseOpen(GuiPanel.Spellbook)) return;
        _s.Book.Open = !_s.Book.Open;
        if (_s.Book.Open)
        {
            _s.BookByServer = GuiPanels.OpenedOverDisable(GuiPanel.Spellbook);
            _s.LayoutDirty = true;
            SpellbookNative.FillSnapshot(_s.Snap);
            EnsureCharLoaded();
            _s.Book.NotifyOpened();
            SpellbookNative.PlaySound(UiSound.Open);
            if (_s.BookWin != null) UiHost.BringToFront(_s.BookWin);
        }
        else
        {
            SpellbookNative.PlaySound(UiSound.Close);
            CloseCtxMenu();
        }
        SyncKeyboard();
    }

    internal static void PersistBookPosition(float x, float y)
    {
        if (_s.Book.Open && _s.Vw > 0 && _s.Vh > 0)
            SpellbookKnobs.BookPlacement.SavePosition(x, y, _s.Book.W, _s.Book.H, _s.Vw, _s.Vh);
        else
            SpellbookKnobs.BookPlacement.SavePosition(x, y);
    }

    /// <summary>The island keeps the corner it grows from, a point, as the CX HUD panels do.</summary>
    private static void SaveIslandCorner()
        => SpellbookKnobs.IslandPlacement.SavePosition(_s.Qc.CornerX, _s.Qc.CornerY, 0f, 0f, _s.Vw, _s.Vh);

    /// <summary>A placed island that is to grow another way keeps its place on the screen: its corner moves instead.</summary>
    internal static void IslandGrowChanged()
    {
        if (_s.Qc.TakeCorner() && SpellbookKnobs.IslandPlacement.IsPlaced) SaveIslandCorner();
        Relayout();
    }

    internal static void PersistQuickcastPosition(float x, float y)
    {
        if (_s.Qc.Island)
        {
            SaveIslandCorner();
            return;
        }
        if (_s.Qc.Open && _s.Vw > 0 && _s.Vh > 0)
            SpellbookKnobs.QuickcastPlacement.SavePosition(x, y, _s.Qc.W, _s.Qc.H, _s.Vw, _s.Vh);
        else
            SpellbookKnobs.QuickcastPlacement.SavePosition(x, y);
    }

    internal static void PersistQuickcastSize(float w, float h)
    {
        if (_s.Qc.Open && _s.Vw > 0 && _s.Vh > 0 && SpellbookKnobs.QuickcastPlacement.IsPlaced)
            SpellbookKnobs.QuickcastPlacement.SaveBounds(_s.Qc.X, _s.Qc.Y, w, h, _s.Vw, _s.Vh);
        else
            SpellbookKnobs.QuickcastPlacement.SaveSize(w, h);
    }

    internal static void ReanchorQuickcast()
    {
        if (_s.Qc.Island)
            SpellbookKnobs.IslandPlacement.Reanchor(_s.Qc.CornerX, _s.Qc.CornerY, 0f, 0f, _s.Vw, _s.Vh);
        else
            SpellbookKnobs.QuickcastPlacement.Reanchor(_s.Qc.X, _s.Qc.Y, _s.Qc.W, _s.Qc.H, _s.Vw, _s.Vh);
        Relayout();
    }

    internal static void PersistQuickcastOpen(bool open) => SpellbookKnobs.QcOpen.Set(open);

    internal static void ToggleQuickcast()
    {
        if (!_s.Ready || !GameGate.InGame || !SpellbookKnobs.QuickcastEnabled.V) return;
        _s.Qc.Open = !_s.Qc.Open;
        _s.QcCalledUp = _s.Qc.Open;
        PersistQuickcastOpen(_s.Qc.Open);
        if (_s.Qc.Open)
        {
            _s.LayoutDirty = true;
            SpellbookNative.FillSnapshot(_s.Snap);
            EnsureCharLoaded();
            _s.Qc.NotifyOpened();
            SpellbookNative.PlaySound(UiSound.Open);
        }
        else
        {
            SpellbookNative.PlaySound(UiSound.Close);
        }
        SyncKeyboard();
    }

    internal static void OpenRadialAt(int x, int y, int openedByButton = 0)
    {
        if (!_s.Ready || !GameGate.InGame || !SpellbookKnobs.RadialEnabled.V) return;
        CloseCtxMenu();
        if (_s.Radial.Open)
        {
            _s.Radial.Close();
            _s.RadialTargetOid = TargetSnapshot.Invalid;
            if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
            SyncKeyboard();
            return;
        }
        if (!EnsureFacesAndLayout() || _s.Text == null) return;
        SpellbookNative.FillSnapshot(_s.Snap);
        _s.RadialTargetOid = _s.Snap.Target.Valid ? _s.Snap.Target.Oid : TargetSnapshot.Invalid;
        EnsureCharLoaded();
        int vw = Math.Max(640, TextRig.ViewportW), vh = Math.Max(480, TextRig.ViewportH);
        int cx = x > 0 ? x : vw / 2, cy = y > 0 ? y : vh / 2;
        _s.Radial.OpenAt(cx, cy, vw, vh, _s.Snap.CharacterKey, openedByButton);
        SpellbookNative.PlaySound(UiSound.RadialOpen);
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
        _s.Book.CancelPlacement();
        _s.Radial.Close();
        _s.RadialTargetOid = TargetSnapshot.Invalid;
        CloseCtxMenu();
        if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        SyncKeyboard();
    }

    internal static void OnAreaTransition()
    {
        CloseAllModals();
        BuffStop("stopped by the area change");
        SpellbookNative.ClearCaches();
    }

    // ---- loadout & exclusion actions ----

    private static void EnsureCharLoaded()
    {
        string ck = _s.Snap.CharacterKey;
        if (string.IsNullOrEmpty(ck) || (ck == _s.LoadedCharKey && _s.LoadedAdoptions == SpellbookStore.Adoptions)) return;
        _s.LoadedCharKey = ck;
        _s.LoadedAdoptions = SpellbookStore.Adoptions;
        SpellbookStore.LoadExclusions(ck, _s.Exclusions);
        BuffReload();
    }

    private static void FireBuffKey() => BuffHotkey("");

    /// <summary>The Quickcast hide/show rows of a spell's menu: one for the form clicked and, for a character with
    /// metamagic, one for every form. Without metamagic a spell has one form, and hiding it hides them all.</summary>
    internal static void AddExclusionItems(List<CascadeItem> items, HashSet<uint> exclusions, uint spellId, byte meta, byte ownedMeta)
    {
        bool hidden = SpellbookStore.IsExcluded(exclusions, spellId, meta);
        bool allHidden = exclusions.Contains(spellId);
        bool hasForms = ownedMeta != 0 || meta != 0;
        items.Add(new CascadeItem(hidden ? "Show in Quickcast" : "Hide from Quickcast",
            tag: !hasForms && hidden == allHidden ? "exclude_all" : "exclude"));
        if (hasForms)
            items.Add(new CascadeItem(allHidden ? "Show All Versions in Quickcast" : "Hide All Versions from Quickcast", tag: "exclude_all"));
    }

    private static void ToggleExclusion(uint spellId, byte meta, bool whole)
    {
        EnsureCharLoaded();
        SpellbookStore.ToggleExclusion(_s.Exclusions, spellId, meta, whole);
        SpellbookStore.SaveExclusions(_s.Snap.CharacterKey, _s.Exclusions);
    }

    private static void SaveMemLoadout(CasterClassView cv, string name)
    {
        if (!cv.MemorizesSpells) { Notice.Show(_s.Log, $"{cv.ClassName} is a spontaneous caster (no memorization slots)"); return; }
        var buf = new CxLoadoutEntry[SpellbookStore.MaxLoadoutEntries];
        int n = 0;
        for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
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
        SpellbookStore.SaveMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf.AsSpan(0, n));
        SpellbookNative.PlaySound(SpellSounds.LearnSpell);
        Notice.Show(_s.Log, $"Spellbook: saved '{name}' ({n} spells)");
    }

    private static void ApplyMemLoadout(CasterClassView cv, string name)
    {
        var buf = new CxLoadoutEntry[SpellbookStore.MaxLoadoutEntries];
        int n = SpellbookStore.LoadMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf);
        if (n == 0) { SpellbookNative.PlaySound(SpellSounds.Empty); Notice.Show(_s.Log, $"Spellbook: loadout '{name}' is empty or not found"); return; }
        int ops = SpellbookNative.ApplyMemLoadout(cv, _s.Snap, buf.AsSpan(0, n));
        SpellbookNative.PlaySound(SpellSounds.SpellMem);
        Notice.Show(_s.Log, $"Spellbook: applied '{name}' ({ops} slot changes)");
    }

    // ---- input & chord handling ----

    private static bool HandleBookInput(bool handled)
    {
        if (_s.Book.Open && _s.Book.WantsKeyboard) SpellbookNative.StartTextInput();
        SyncKeyboard();
        return handled;
    }
    private static bool HandleQcInput(bool handled) { SyncKeyboard(); return handled; }
    private static bool OnRadialMouseButton(bool down, int btn, int x, int y)
    {
        if (down && _s.Radial.Open && !_s.Radial.Renaming
            && _s.RadialKeyCode == -btn && KeyNames.ModsMatch(SpellbookNative.GetModState(), _s.RadialKeyMods))
        {
            OpenRadialAt(x, y);
            return true;
        }
        return HandleRadialInput(_s.Radial.MouseButton(down, btn, x, y));
    }

    private static bool OnRadialKey(uint key, int mods)
        => DispatchRadialKey(_s.Radial, _s.CtxMenu.Open, _s.RadialKeyCode, _s.RadialKeyMods, key, mods,
            static () => OpenRadialAt(0, 0), HandleRadialInput);

    /// <summary>Route a key while the Spell Radial is open: yields while a context menu is over it, handles the radial's
    /// own toggle hotkey and wedge/page/rename keys, and leaves movement and other keys to the game.</summary>
    internal static bool DispatchRadialKey(
        SpellRadialWindow radial, bool ctxOpen, int radialKeyCode, int radialKeyMods,
        uint key, int mods, Action toggleClose, Func<bool, bool> handleInput)
    {
        if (!radial.Open || ctxOpen) return false;
        if (!radial.Renaming
            && radialKeyCode > 0 && key == (uint)radialKeyCode && KeyNames.ModsMatch(mods, radialKeyMods))
        {
            toggleClose();
            return true;
        }
        return handleInput(radial.Key((int)key, mods));
    }

    private static bool HandleRadialInput(bool handled)
    {
        if (!handled) return false;
        if (!_s.Radial.Open)
        {
            _s.RadialTargetOid = TargetSnapshot.Invalid;
            if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        }
        if (_s.Radial.Open && _s.Radial.Renaming) SpellbookNative.StartTextInput();
        SyncKeyboard();
        return true;
    }

    private static void SetKeyboard(Window? w, bool want)
    {
        if (w != null && w.WantsKeyboard != want) UiHost.RequestKeyboard(w, want);
    }

    private static void SyncKeyboard()
        => SyncKeyboard(_s.CtxWin, _s.CtxMenu.Open, _s.RadialWin, _s.Radial.Open, _s.Radial.Open && _s.Radial.Renaming,
            _s.BookWin, _s.Book.Open && _s.Book.WantsKeyboard, _s.QcWin);

    /// <summary>Reconcile Spellbook window keyboard claims on edges only: only active text inputs (radial inline rename
    /// and Spellbook search/loadout) claim the engine keyboard gate, so Spell Radial and context menus never disable
    /// WASD/keyboard movement. Acquires any new owner before releasing a prior one so the gate never drops on idle
    /// input or flickers across internal handoffs.</summary>
    internal static void SyncKeyboard(
        Window? ctxWin, bool ctxOpen,
        Window? radialWin, bool radialOpen, bool radialRenaming,
        Window? bookWin, bool bookWant,
        Window? qcWin)
    {
        bool radialOwn = !ctxOpen && radialOpen && radialRenaming;
        bool bookOwn = !ctxOpen && !radialOpen && bookWant;

        if (radialOwn) SetKeyboard(radialWin, true);
        if (bookOwn) SetKeyboard(bookWin, true);

        SetKeyboard(ctxWin, false);
        if (!radialOwn) SetKeyboard(radialWin, false);
        if (!bookOwn) SetKeyboard(bookWin, false);
        SetKeyboard(qcWin, false);
    }

    private static void RefreshKeys()
    {
        KeyNames.ParseChord(SpellbookKnobs.QuickcastKey.V, out _s.QcKeyCode, out _s.QcKeyMods);
        KeyNames.ParseChord(SpellbookKnobs.RadialKey.V, out _s.RadialKeyCode, out _s.RadialKeyMods);
        KeyNames.ParseChord(SpellbookKnobs.BuffKey.V, out _s.BuffKeyCode, out _s.BuffKeyMods);
    }

    private sealed class SpellbookChord : IChordConsumer
    {
        public int Priority => 40;
        public bool WantsKey(int key)
        {
            if (!_s.Ready || !SpellbookKnobs.Enabled.V || !GameGate.InGame) return false;
            return (SpellbookKnobs.QuickcastEnabled.V && _s.QcKeyCode > 0 && key == _s.QcKeyCode)
                || (SpellbookKnobs.RadialEnabled.V && _s.RadialKeyCode > 0 && key == _s.RadialKeyCode)
                || (_s.BuffKeyCode > 0 && key == _s.BuffKeyCode)
                || BuffHasKeyCode(key);
        }
        public void Fire(uint key, int sdlMods)
        {
            if (_s.QcKeyCode > 0 && key == (uint)_s.QcKeyCode && KeyNames.ModsMatch(sdlMods, _s.QcKeyMods))
                ToggleQuickcast();
            else if (_s.RadialKeyCode > 0 && key == (uint)_s.RadialKeyCode && KeyNames.ModsMatch(sdlMods, _s.RadialKeyMods))
                OpenRadialAt(_s.LastMouseX, _s.LastMouseY);
            else if (_s.BuffKeyCode > 0 && key == (uint)_s.BuffKeyCode && KeyNames.ModsMatch(sdlMods, _s.BuffKeyMods))
                FireBuffKey();
            else if (BuffSeqForKey((int)key, sdlMods) is { } seq)
                BuffHotkey(seq);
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

    private static Skin? BeginSkin(ThemedSkin skin) => skin.Begin(_s.Log, "");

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
            float vTop = 1f - (y0 - q.Y) / q.H, vBot = 1f - (y1 - q.Y) / q.H;
            TextRig.DrawIconRegion(tid, x0, y0, x1 - x0, y1 - y0, q.Alpha, u0, vTop, u1, vBot);
        }
    }

    private static void DrawBook()
    {
        BuffTick();
        if (!_s.Book.Open || !SpellbookKnobs.Enabled.V) return;
        if (!GameGate.InGame) { _s.Book.Open = false; _s.Book.CancelPlacement(); SyncKeyboard(); return; }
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

    private static void DrawBookOver()
    {
        if (!_s.Book.Open || _s.Tip == null || _s.Small == null || _s.Text == null) return;
        bool hasDrag = _s.Book.DragIcon(out SpellIconQuad drag) && !string.IsNullOrEmpty(drag.ResRef);
        if (hasDrag)
            TextRig.DrawIcon(drag.ResRef, drag.X, drag.Y, drag.W, drag.H, drag.Alpha);
        Skin? overSkin = (_s.Book.HasOverlay || !_s.CtxMenu.Open) ? BeginSkin(_s.BookOverSkin) : null;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        if (hasDrag && drag.Meta != 0)
            DrawDraggedSpellBadge(_s.Tip, _s.Small, in drag);
        _s.Book.DrawOverlay(overSkin, _s.Tip, _s.Text, _s.Small, _s.Vw, _s.Vh);
        if (!_s.CtxMenu.Open)
            _s.Book.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh, overSkin);
        overSkin?.Flush();
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawQuickcast()
    {
        BuffTick();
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
        bool hasDrag = _s.Qc.DragIcon(out SpellIconQuad drag) && !string.IsNullOrEmpty(drag.ResRef);
        if (hasDrag)
            TextRig.DrawIcon(drag.ResRef, drag.X, drag.Y, drag.W, drag.H, drag.Alpha);
        Skin? tipSkin = !_s.CtxMenu.Open ? BeginSkin(_s.QcTipSkin) : null;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        if (hasDrag && drag.Meta != 0)
            DrawDraggedSpellBadge(_s.Tip, _s.Small, in drag);
        if (!_s.CtxMenu.Open)
            _s.Qc.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh, tipSkin);
        tipSkin?.Flush();
        if (_s.Tip.VertexCount > 0) TextRig.DrawBatch(_s.Tip.AsSpan(), _s.Tip.VertexCount);
    }

    private static void DrawRadial()
    {
        if (!_s.Radial.Open || !SpellbookKnobs.Enabled.V || !SpellbookKnobs.RadialEnabled.V) return;
        if (!GameGate.InGame) { _s.Radial.Close(); _s.RadialTargetOid = TargetSnapshot.Invalid; if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false; SyncKeyboard(); return; }
        if (!EnsureFacesAndLayout()) return;
        SpellbookNative.FillSnapshot(_s.Snap, _s.RadialTargetOid);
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
}
