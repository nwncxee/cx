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
public sealed class SpellbookService : IExtenderService
{
    private const string FaceOwner = "spellbook";
    private const float TextPx = 15f, SmallPx = 12f;
    private const int SdlButtonRight = 3;

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        public Window? BookWin, QcWin, RadialWin, CtxWin;
        public readonly SpellbookWindow Book = new();
        public readonly QuickcastWindow Qc = new();
        public readonly SpellRadialWindow Radial = new();
        public readonly CascadeMenu CtxMenu = new();
        public readonly SpellbookSnapshot Snap = new();
        public readonly HashSet<uint> Exclusions = new();
        public readonly List<SpellIconQuad> Icons = new(256);
        public readonly Skin BookSkin = NativeChrome.NewSkin();
        public readonly Skin BookOverSkin = NativeChrome.NewSkin();
        public readonly Skin QcSkin = NativeChrome.NewSkin();
        public readonly Skin RadialSkin = NativeChrome.NewSkin();
        public readonly Skin CtxSkin = NativeChrome.NewSkin();
        public VertexBatch? Bg, Fg, Tip, CtxBatch;
        public GlyphAtlas? Text, Small, CtxAtlas;
        public float TextPxNow, SmallPxNow, CtxHalo, AppliedScale = float.NaN;
        public string Typeface = FontRegistry.DefaultName;
        public string LoadedCharKey = "";
        public int AtlasEpoch = -1, Vw, Vh;
        public int QcKeyCode, QcKeyMods, RadialKeyCode, RadialKeyMods;
        public bool LayoutDirty = true, Ready;
        public int LastMouseX, LastMouseY;
        public uint RadialTargetOid = TargetSnapshot.Invalid;
        public Action<object?>? CtxHandler;
        public Func<object?, CascadeItem[]?>? CtxChildren;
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
        _s.Book.OnSound = SpellbookNative.PlaySound;
        _s.Book.OnClose = () => { _s.Book.Open = false; CloseCtxMenu(); SyncKeyboard(); };
        _s.Book.OnMemorize = (mc, sid, slot, dom, meta) => SpellbookNative.SendMemorize(mc, sid, slot, dom, meta);
        _s.Book.OnUnmemorize = (mc, lv, slot) => SpellbookNative.SendUnmemorize(mc, lv, slot);
        _s.Book.OnCast = (sid, ci, dom, meta, sp, forceSelf) =>
        {
            SpellInfo? info = SpellbookNative.GetSpellInfo(sid);
            if (info != null && info.HasSubSpells)
            {
                SpellbookNative.PlaySound("gui_button");
                byte uses = _s.Snap.UsesLeftFor(sid, ci, dom, meta);
                OpenSubSpellCastMenu(_s.LastMouseX, _s.LastMouseY, info, ci, dom, meta, sp, uses, forceSelf, fromQuickcast: false);
                return;
            }
            SpellbookNative.PlaySound("gui_radial_slect");
            SpellbookNative.CastSpell(_s.Snap, sid, ci, dom, meta, sp, forceSelf: forceSelf);
        };
        _s.Book.OnExamine = sid => { SpellbookNative.PlaySound("gui_button"); SpellbookNative.ExamineSpell(sid); };
        _s.Book.OnContextMenu = OpenSpellbookContextMenu;
        _s.Book.OnDropQuickbar = (x, y, packed) =>
        {
            int slot = QuickbarNative.SlotAtScreen((int)x, (int)y);
            if (slot < 0) return false;
            if (QuickbarNative.AssignSpell(slot, packed))
            {
                SpellbookNative.PlaySound("gui_quick_add");
                Notice.Show(_s.Log, $"Spellbook: assigned to quickbar slot {slot + 1}");
            }
            return true;
        };
        _s.Book.OnSaveMemLoadout = SaveMemLoadout;
        _s.Book.OnApplyMemLoadout = ApplyMemLoadout;
        _s.Book.OnDeleteMemLoadout = (cv, name) =>
        {
            SpellbookStore.DeleteMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name);
            SpellbookNative.PlaySound("gui_spell_erase");
            Notice.Show(_s.Log, $"Spellbook: deleted loadout '{name}'");
        };
        _s.Book.OnMoved = (x, y) => { SpellbookKnobs.X.V = x; SpellbookKnobs.Y.V = y; SpellbookKnobs.Placed.V = true; };

        _s.Qc.LookupSpell = SpellbookNative.GetSpellInfo;
        _s.Qc.OnSound = SpellbookNative.PlaySound;
        _s.Qc.OnClose = () => { _s.Qc.Open = false; SpellbookKnobs.QcOpen.V = false; CloseCtxMenu(); SyncKeyboard(); };
        _s.Qc.OnCast = (entry, forceSelf) =>
        {
            SpellbookNative.PlaySound("gui_radial_slect");
            SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: forceSelf);
        };
        _s.Qc.OnSubSpellMenu = (x, y, entry, forceSelf) =>
            OpenSubSpellCastMenu(x, y, entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf, fromQuickcast: true);
        _s.Qc.OnSpellContextMenu = OpenQuickcastSpellMenu;
        _s.Qc.OnWindowContextMenu = OpenQuickcastWindowMenu;
        _s.Qc.OnMoved = (x, y) => { SpellbookKnobs.QcX.V = x; SpellbookKnobs.QcY.V = y; SpellbookKnobs.QcPlaced.V = true; };
        _s.Qc.OnResized = (w, h) => { SpellbookKnobs.QcW.V = w; SpellbookKnobs.QcH.V = h; };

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
            Focusable = false,
            CapturesPointer = true,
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
            OnKey = (k, m) => !Native.ModalPanelUp() && OnCtxKey((int)k),
            HitTestOverride = (px, py) => _s.CtxMenu.Open && !Native.ModalPanelUp(),
        };
    }

    // ---- Shared CascadeMenu Context Menus (identical to CX Radial) ----

    private sealed record RadialAddTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, byte Page);
    private sealed record RadialAddSubRootTag(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    private sealed record RadialAddSubPickTag(uint SubSpellId, byte ClassIdx, byte DomainLevel, byte Meta);

    private sealed record RadialAssignTag(byte Page, byte Wedge, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    private sealed record RadialAssignSubRootTag(byte Page, byte Wedge, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, string Label, string Icon, string Count);
    private sealed record RadialLevelTag(byte Page, byte Wedge, byte Level);
    private sealed record RadialPageSwitchTag(byte Page);
    private sealed record RadialProfileTag(string Profile, bool CreateNew);
    private sealed record RadialCloneTag(string IdentityKey, string Profile, string Label);
    private sealed record SubSpellCastTag(uint SpellId, uint MasterSpellId, byte ClassIdx, byte DomainLevel, byte Meta, bool Spontaneous, bool ForceSelf, bool FromQuickcast);
    private sealed record SubSpellExamineTag(uint SpellId);

    private static void CastFromRadial(uint sid, byte ci, byte dom, byte meta, bool forceSelf)
    {
        if (_s.Radial.Open) _s.Radial.Close();
        if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        SpellbookNative.FillSnapshot(_s.Snap, _s.RadialTargetOid);
        _s.RadialTargetOid = TargetSnapshot.Invalid;
        SyncKeyboard();
        SpellbookNative.PlaySound("gui_radial_slect");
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
            SpellbookNative.PlaySound("gui_radial_slect");
            if (st.FromQuickcast) _s.Qc.FlashSpell(st.MasterSpellId, st.Meta);
            SpellbookNative.CastSpell(_s.Snap, st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta, st.Spontaneous, forceSelf: st.ForceSelf);
        }
        else if (tag is SubSpellExamineTag et)
        {
            SpellbookNative.PlaySound("gui_button");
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
                case "examine": SpellbookNative.PlaySound("gui_button"); SpellbookNative.ExamineSpell(subSpellId); break;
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
                    SpellbookNative.PlaySound("gui_quick_add");
                }
                else if (tag is SubSpellExamineTag et)
                {
                    SpellbookNative.PlaySound("gui_button");
                    SpellbookNative.ExamineSpell(et.SpellId);
                }
                else if (tag is RadialPageSwitchTag ps)
                {
                    _s.Radial.ActivePage = ps.Page;
                    SpellbookNative.PlaySound("gui_scroll");
                }
                else if (tag is RadialProfileTag pt)
                {
                    if (pt.CreateNew) _s.Radial.CreateNewProfile(_s.Snap.CharacterKey);
                    else _s.Radial.SwitchProfile(_s.Snap.CharacterKey, pt.Profile);
                    SpellbookNative.PlaySound("gui_button");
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
                        case "examine": SpellbookNative.PlaySound("gui_button"); SpellbookNative.ExamineSpell(assignedSpellId); break;
                        case "clear": _s.Radial.ClearWedge(_s.Snap.CharacterKey, page, wedge); SpellbookNative.PlaySound("gui_quick_erase"); break;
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
                        case "autofill": _s.Radial.AutoFillPage(_s.Snap.CharacterKey, page, _s.Snap); SpellbookNative.PlaySound("gui_learnspell"); break;
                        case "clearpage": _s.Radial.ClearPage(_s.Snap.CharacterKey, page); SpellbookNative.PlaySound("gui_quick_erase"); break;
                    }
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "assign_root") return BuildAssignLevelItems(page, wedge);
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
                    return BuildAssignSpellsForLevel(lt.Page, lt.Wedge, lt.Level);
                }
                else if (tag is RadialAssignSubRootTag sr)
                {
                    return BuildAssignSubSpells(sr);
                }
                return null;
            });
    }

    private static CascadeItem[] BuildAssignLevelItems(byte page, byte wedge)
    {
        var list = new List<CascadeItem>();
        for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            if (!HasAnySpellAtLevel(lv)) continue;
            list.Add(new CascadeItem($"Level {lv}", hasChildren: true, tag: new RadialLevelTag(page, wedge, lv)));
        }
        return list.Count > 0 ? list.ToArray() : new[] { new CascadeItem("(No spells known)", disabled: true) };
    }

    private static bool HasAnySpellAtLevel(byte lv)
    {
        for (int i = 0; i < _s.Snap.ReadySpells.Count; i++)
            if (_s.Snap.ReadySpells[i].SpellLevel == lv) return true;
        for (int c = 0; c < _s.Snap.Classes.Count; c++)
            if (_s.Snap.Classes[c].Known[lv].Count > 0) return true;
        return false;
    }

    private static CascadeItem[] BuildAssignSpellsForLevel(byte page, byte wedge, byte lv)
    {
        var seen = new HashSet<(uint, byte, byte, byte)>();
        var list = new List<CascadeItem>();
        for (int i = 0; i < _s.Snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = _s.Snap.ReadySpells[i];
            if (e.SpellLevel != lv) continue;
            if (!seen.Add((e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta))) continue;
            string meta = MetaMagicDef.ShortTag(e.Meta);
            string label = meta.Length > 0 ? $"{e.Info.Name} ({meta})" : e.Info.Name;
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
        for (int c = 0; c < _s.Snap.Classes.Count; c++)
        {
            CasterClassView cv = _s.Snap.Classes[c];
            var known = cv.Known[lv];
            for (int k = 0; k < known.Count; k++)
            {
                KnownSpellItem ki = known[k];
                byte dom = ki.IsDomain ? lv : (byte)0;
                if (!seen.Add((ki.SpellId, cv.MultiClassIdx, dom, 0))) continue;
                SpellInfo? info = SpellbookNative.GetSpellInfo(ki.SpellId);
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

    private static CascadeItem[] BuildAssignSubSpells(RadialAssignSubRootTag sr)
    {
        SpellInfo? parentInfo = SpellbookNative.GetSpellInfo(sr.SpellId);
        uint[] subs = parentInfo?.SubSpells ?? Array.Empty<uint>();
        string metaTag = MetaMagicDef.ShortTag(sr.Meta);
        var list = new List<CascadeItem>(subs.Length + 1)
        {
            new($"{sr.Label} (Sub-Menu)", icon: sr.Icon, count: sr.Count,
                tag: new RadialAssignTag(sr.Page, sr.Wedge, sr.SpellId, sr.ClassIdx, sr.DomainLevel, sr.Meta)),
        };
        for (int i = 0; i < subs.Length; i++)
        {
            uint subId = subs[i];
            SpellInfo? subInfo = SpellbookNative.GetSpellInfo(subId);
            string baseName = subInfo != null ? subInfo.Name : $"Spell #{subId}";
            string label = metaTag.Length > 0 ? $"{baseName} ({metaTag})" : baseName;
            list.Add(new CascadeItem(label, icon: subInfo?.Icon ?? "", count: sr.Count,
                tag: new RadialAssignTag(sr.Page, sr.Wedge, subId, sr.ClassIdx, sr.DomainLevel, sr.Meta))
            {
                RuleAbove = i == 0,
            });
        }
        return list.ToArray();
    }

    private static void CloseCtxMenu()
    {
        _s.CtxMenu.Close();
        _s.CtxHandler = null;
        _s.CtxChildren = null;
        if (_s.CtxWin != null) _s.CtxWin.SuppressChords = false;
        SyncKeyboard();
    }

    private static CascadeItem[] BuildRadialCategoryItems(uint spellId, byte classIdx, byte domainLevel, byte meta, bool includeSubSpells = true)
    {
        EnsureCharLoaded();
        string[] names = _s.Radial.GetPageNames(_s.Snap.CharacterKey);
        SpellInfo? info = includeSubSpells ? SpellbookNative.GetSpellInfo(spellId) : null;
        bool hasSubs = info is { HasSubSpells: true };
        var arr = new CascadeItem[SpellbookStore.MaxRadialPages + (hasSubs ? 1 : 0)];
        for (byte p = 0; p < SpellbookStore.MaxRadialPages; p++)
            arr[p] = new CascadeItem($"{p + 1}. {names[p]}", tag: new RadialAddTag(spellId, classIdx, domainLevel, meta, p));
        if (hasSubs)
            arr[SpellbookStore.MaxRadialPages] = new CascadeItem("Sub-Spell", hasChildren: true,
                tag: new RadialAddSubRootTag(spellId, classIdx, domainLevel, meta)) { RuleAbove = true };
        return arr;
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
                string name = subInfo != null ? subInfo.Name : $"Spell #{subId}";
                items[i] = new CascadeItem(name, icon: subInfo?.Icon ?? "", hasChildren: true,
                    tag: new RadialAddSubPickTag(subId, sr.ClassIdx, sr.DomainLevel, sr.Meta));
            }
            return items;
        }
        if (tag is RadialAddSubPickTag sp)
            return BuildRadialCategoryItems(sp.SubSpellId, sp.ClassIdx, sp.DomainLevel, sp.Meta, includeSubSpells: false);
        return null;
    }

    private static void OpenSpellbookContextMenu(float x, float y, SpellContextRequest req)
    {
        bool excluded = _s.Exclusions.Contains(req.SpellId);
        SpellInfo? info = SpellbookNative.GetSpellInfo(req.SpellId);
        bool hasSubs = info is { HasSubSpells: true };
        byte usesLeft = _s.Snap.UsesLeftFor(req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta);
        var items = new List<CascadeItem>
        {
            new("Cast Spell", hasChildren: hasSubs, tag: "cast"),
            new("Cast on Self", hasChildren: hasSubs, tag: "self"),
            new("Examine Spell", hasChildren: hasSubs, tag: "examine"),
            new("Add to Spell Radial", hasChildren: true, tag: "add_radial"),
            new(excluded ? "Show in Quickcast" : "Hide from Quickcast", tag: "exclude"),
        };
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
                else if (tag is string s)
                {
                    switch (s)
                    {
                        case "cast": SpellbookNative.CastSpell(_s.Snap, req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, forceSelf: false); break;
                        case "self": SpellbookNative.CastSpell(_s.Snap, req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, forceSelf: true); break;
                        case "examine": SpellbookNative.ExamineSpell(req.SpellId); break;
                        case "exclude": ToggleExclusion(req.SpellId); break;
                        case "forget":
                            if (_s.Book.SelectedLevel >= 0 && SpellbookNative.SendUnmemorize(req.MultiClassIdx, (byte)_s.Book.SelectedLevel, req.MemSlotIdx))
                                SpellbookNative.PlaySound("gui_spell_erase");
                            break;
                    }
                }
                else if (tag is RadialAddTag rt)
                {
                    _s.Radial.AddSpellToPage(_s.Snap.CharacterKey, rt.Page, rt.SpellId, rt.ClassIdx, rt.DomainLevel, rt.Meta);
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "add_radial") return BuildRadialCategoryItems(req.SpellId, req.MultiClassIdx, req.DomainLevel, req.Meta);
                    if (hasSubs && info != null)
                    {
                        if (s == "cast") return BuildSubSpellCastItems(info, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, usesLeft, forceSelf: false, fromQuickcast: false);
                        if (s == "self") return BuildSubSpellCastItems(info, req.MultiClassIdx, req.DomainLevel, req.Meta, req.Spontaneous, usesLeft, forceSelf: true, fromQuickcast: false);
                        if (s == "examine") return BuildSubSpellExamineItems(info);
                    }
                }
                return ResolveRadialAddSubChildren(tag);
            });
    }

    private static void OpenQuickcastSpellMenu(float x, float y, ReadySpellEntry entry, bool excluded)
    {
        bool hasSubs = entry.Info.HasSubSpells;
        var items = new CascadeItem[]
        {
            new("Cast Spell", hasChildren: hasSubs, tag: "cast"),
            new("Cast on Self", hasChildren: hasSubs, tag: "self"),
            new("Examine Spell", hasChildren: hasSubs, tag: "examine"),
            new("Add to Spell Radial", hasChildren: true, tag: "add_radial"),
            new(excluded ? "Show in Quickcast" : "Hide from Quickcast", tag: "exclude"),
            new("Spellbook Settings...", tag: "settings") { RuleAbove = true },
        };
        OpenCtxMenu(x, y, items,
            onPick: tag =>
            {
                if (tag is SubSpellCastTag or SubSpellExamineTag)
                {
                    HandleSubSpellPick(tag);
                }
                else if (tag is string s)
                {
                    switch (s)
                    {
                        case "cast": SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: false); break;
                        case "self": SpellbookNative.CastSpell(_s.Snap, entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, forceSelf: true); break;
                        case "examine": SpellbookNative.ExamineSpell(entry.SpellId); break;
                        case "exclude": ToggleExclusion(entry.SpellId); break;
                        case "settings": SpellbookNative.PlaySound("gui_button"); KnobPanelService.Open(SpellbookKnobs.G); break;
                    }
                }
                else if (tag is RadialAddTag rt)
                {
                    _s.Radial.AddSpellToPage(_s.Snap.CharacterKey, rt.Page, rt.SpellId, rt.ClassIdx, rt.DomainLevel, rt.Meta);
                }
            },
            onChildren: tag =>
            {
                if (tag is string s)
                {
                    if (s == "add_radial") return BuildRadialCategoryItems(entry.SpellId, entry.MultiClassIdx, entry.DomainLevel, entry.Meta);
                    if (hasSubs)
                    {
                        if (s == "cast") return BuildSubSpellCastItems(entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf: false, fromQuickcast: true);
                        if (s == "self") return BuildSubSpellCastItems(entry.Info, entry.MultiClassIdx, entry.DomainLevel, entry.Meta, entry.Spontaneous, entry.UsesLeft, forceSelf: true, fromQuickcast: true);
                        if (s == "examine") return BuildSubSpellExamineItems(entry.Info);
                    }
                }
                return ResolveRadialAddSubChildren(tag);
            });
    }

    private static void OpenQuickcastWindowMenu(float x, float y)
    {
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        bool compact = SpellbookKnobs.QuickcastCompact.V;
        bool readyOnly = SpellbookKnobs.QuickcastReadyOnly.V;
        int pct = (int)MathF.Round(Math.Clamp(SpellbookKnobs.QuickcastOpacity.V, 0f, 1f) * 100f);

        var items = new List<CascadeItem>
        {
            new(locked ? "Unlock Quickcast" : "Lock Quickcast", tag: "lock"),
            new(compact ? "List View" : "Compact Icon Grid", tag: "compact"),
            new(readyOnly ? "Show Expended Spells" : "Ready Spells Only", tag: "readyonly"),
            new(_s.Qc.ShowExcluded ? "Hide Excluded Spells" : "Show Excluded Spells", tag: "showexcl"),
            new($"Background Opacity: {pct}%", hasChildren: true, tag: "opacity"),
            new("Spellbook Settings...", tag: "settings") { RuleAbove = true },
        };
        if (!locked)
            items.Add(new CascadeItem("Close Quickcast", tag: "close"));

        OpenCtxMenu(x, y, items.ToArray(),
            onPick: tag =>
            {
                if (tag is float op) { SpellbookKnobs.QuickcastOpacity.Set(op); return; }
                if (tag is not string s) return;
                switch (s)
                {
                    case "lock": SpellbookKnobs.QuickcastLocked.Set(!SpellbookKnobs.QuickcastLocked.V); break;
                    case "compact": SpellbookKnobs.QuickcastCompact.Set(!SpellbookKnobs.QuickcastCompact.V); break;
                    case "readyonly": SpellbookKnobs.QuickcastReadyOnly.Set(!SpellbookKnobs.QuickcastReadyOnly.V); break;
                    case "showexcl": _s.Qc.ShowExcluded = !_s.Qc.ShowExcluded; break;
                    case "settings": SpellbookNative.PlaySound("gui_button"); KnobPanelService.Open(SpellbookKnobs.G); break;
                    case "close": if (!SpellbookKnobs.QuickcastLocked.V) { _s.Qc.Open = false; SpellbookKnobs.QcOpen.V = false; } break;
                }
            },
            onChildren: tag => tag is string s && s == "opacity"
                ? new CascadeItem[]
                {
                    new("100% (Opaque)", tag: 1.0f),
                    new("75%", tag: 0.75f),
                    new("50%", tag: 0.50f),
                    new("25%", tag: 0.25f),
                    new("0% (Transparent)", tag: 0.0f),
                }
                : null);
    }

    private static bool OnCtxMouseButton(bool down, int btn, float x, float y)
    {
        if (!_s.CtxMenu.Open) return false;
        CascadeAction a = down ? _s.CtxMenu.MouseDown(x, y, btn) : _s.CtxMenu.MouseUp();
        HandleCtxAction(a);
        return true;
    }

    private static bool OnCtxMouseMove(float x, float y)
    {
        if (!_s.CtxMenu.Open) return false;
        _s.CtxMenu.MouseMove(x, y);
        return true;
    }

    private static bool OnCtxMouseWheel(float dy)
    {
        if (!_s.CtxMenu.Open) return false;
        _s.CtxMenu.MouseWheel((int)dy);
        return true;
    }

    private static bool OnCtxKey(int sdlKey)
    {
        if (!_s.CtxMenu.Open) return false;
        CascadeAction a = _s.CtxMenu.Key((uint)sdlKey);
        HandleCtxAction(a);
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
        var paint = new CascadePainter { Skin = Theme.IsNative && _s.CtxSkin.Arm(_s.Log, "") ? _s.CtxSkin : null };
        _s.CtxMenu.Render(ref paint, _s.CtxBatch, atlas, atlas.Ascent, in style, paint.Skin);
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
            _s.Book.NotifyOpened();
            if (_s.BookWin != null) UiHost.BringToFront(_s.BookWin);
        }
        else
        {
            CloseCtxMenu();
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
            _s.Qc.NotifyOpened();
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
        _s.RadialTargetOid = TargetSnapshot.Invalid;
        CloseCtxMenu();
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

    private static void SaveMemLoadout(CasterClassView cv, string name)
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
        SpellbookStore.SaveMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf[..n]);
        SpellbookNative.PlaySound("gui_learnspell");
        Notice.Show(_s.Log, $"Spellbook: saved '{name}' ({n} spells)");
    }

    private static void ApplyMemLoadout(CasterClassView cv, string name)
    {
        Span<CxLoadoutEntry> buf = stackalloc CxLoadoutEntry[SpellbookStore.MaxLoadoutEntries];
        int n = SpellbookStore.LoadMemLoadout(_s.Snap.CharacterKey, cv.ClassId, name, buf);
        if (n == 0) { SpellbookNative.PlaySound("gui_empty"); Notice.Show(_s.Log, $"Spellbook: loadout '{name}' is empty or not found"); return; }
        int ops = SpellbookNative.ApplyMemLoadout(cv, _s.Snap, buf[..n]);
        SpellbookNative.PlaySound("gui_spell_mem");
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
    {
        if (_s.Radial.Open && !_s.Radial.Renaming
            && _s.RadialKeyCode > 0 && key == (uint)_s.RadialKeyCode && KeyNames.ModsMatch(mods, _s.RadialKeyMods))
        {
            OpenRadialAt(0, 0);
            return true;
        }
        return HandleRadialInput(_s.Radial.Key((int)key, mods));
    }

    private static bool HandleRadialInput(bool handled)
    {
        if (!_s.Radial.Open)
        {
            _s.RadialTargetOid = TargetSnapshot.Invalid;
            if (_s.RadialWin != null) _s.RadialWin.SuppressChords = false;
        }
        if (_s.Radial.Open && _s.Radial.Renaming) SpellbookNative.StartTextInput();
        SyncKeyboard();
        return handled;
    }

    private static void SetKeyboard(Window? w, bool want)
    {
        if (w != null && w.WantsKeyboard != want) UiHost.RequestKeyboard(w, want);
    }

    private static void SyncKeyboard()
        => SyncKeyboard(_s.CtxWin, _s.CtxMenu.Open, _s.RadialWin, _s.Radial.Open, _s.BookWin, _s.Book.Open && _s.Book.WantsKeyboard, _s.QcWin);

    /// <summary>Reconcile Spellbook window keyboard claims on edges only, acquiring any new owner before releasing a
    /// prior one so the engine gate neither drops on idle input nor flickers across internal handoffs.</summary>
    internal static void SyncKeyboard(Window? ctxWin, bool ctxOpen, Window? radialWin, bool radialOpen, Window? bookWin, bool bookWant, Window? qcWin)
    {
        bool ctxWant = ctxOpen;
        bool radialWant = !ctxWant && radialOpen;
        bool bookOwn = !ctxWant && !radialWant && bookWant;

        if (ctxWant) SetKeyboard(ctxWin, true);
        if (radialWant) SetKeyboard(radialWin, true);
        if (bookOwn) SetKeyboard(bookWin, true);

        if (!ctxWant) SetKeyboard(ctxWin, false);
        if (!radialWant) SetKeyboard(radialWin, false);
        if (!bookOwn) SetKeyboard(bookWin, false);
        SetKeyboard(qcWin, false);
    }

    private static void RefreshKeys()
    {
        KeyNames.ParseChord(SpellbookKnobs.QuickcastKey.V, out _s.QcKeyCode, out _s.QcKeyMods);
        KeyNames.ParseChord(SpellbookKnobs.RadialKey.V, out _s.RadialKeyCode, out _s.RadialKeyMods);
    }

    private sealed class SpellbookChord : IChordConsumer
    {
        public int Priority => 40;
        public bool WantsKey(int key)
        {
            if (!_s.Ready || !SpellbookKnobs.Enabled.V || !GameGate.InGame) return false;
            return (SpellbookKnobs.QuickcastEnabled.V && _s.QcKeyCode > 0 && key == _s.QcKeyCode)
                || (SpellbookKnobs.RadialEnabled.V && _s.RadialKeyCode > 0 && key == _s.RadialKeyCode);
        }
        public void Fire(uint key, int sdlMods)
        {
            if (_s.QcKeyCode > 0 && key == (uint)_s.QcKeyCode && KeyNames.ModsMatch(sdlMods, _s.QcKeyMods))
                ToggleQuickcast();
            else if (_s.RadialKeyCode > 0 && key == (uint)_s.RadialKeyCode && KeyNames.ModsMatch(sdlMods, _s.RadialKeyMods))
                OpenRadialAt(_s.LastMouseX, _s.LastMouseY);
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

    private static void DrawBookOver()
    {
        if (!_s.Book.Open || _s.Tip == null || _s.Small == null || _s.Text == null) return;
        if (_s.Book.DragIcon(out SpellIconQuad drag) && !string.IsNullOrEmpty(drag.ResRef))
            TextRig.DrawIcon(drag.ResRef, drag.X, drag.Y, drag.W, drag.H, drag.Alpha);
        Skin? overSkin = _s.Book.HasOverlay ? BeginSkin(_s.BookOverSkin) : null;
        _s.Tip.Reset(_s.Small.SolidU, _s.Small.SolidV);
        _s.Tip.Outline = Halo;
        _s.Book.DrawOverlay(overSkin, _s.Tip, _s.Text, _s.Small, _s.Vw, _s.Vh);
        _s.Book.DrawTooltip(_s.Tip, _s.Small, _s.Vw, _s.Vh);
        overSkin?.Flush();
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
