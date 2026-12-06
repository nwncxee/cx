using System;
using System.Collections.Generic;
using CX.Engine;
using CX.Framework;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>
/// <see cref="CascadeMenu"/>-based Spell Radial popup: top-level favorite spells for 1-click casting,
/// instant hover-expanded custom categories, automatic out-of-the-box ready-spell grouping when unconfigured,
/// 1-9 / Numpad 1-9 fast casting, right-click row actions, and multi-profile persistence.
/// </summary>
internal sealed class SpellRadialWindow
{
    private const int PageCount = SpellbookStore.MaxRadialPages;
    private const int WedgeCount = SpellbookStore.RadialWedges;
    private const int DirectReadyThreshold = 10;

    private const int Sdlk1 = 49;
    private const int Sdlk9 = 57;
    private const int SdlkKp1 = 1073741913;
    private const int SdlkKp9 = 1073741921;

    private struct WedgeSlot
    {
        public bool Assigned;
        public uint SpellId;
        public byte ClassIdx;
        public byte DomainLevel;
        public byte Meta;
        public byte IsSla;
    }

    private readonly record struct PickerKey(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);

    private sealed record SpellRowTag(byte Page, byte Wedge, WedgeSlot Slot);
    private sealed record CategoryTag(byte Page);
    private sealed record AutoSpellTag(ReadySpellEntry Entry);
    private sealed record AutoLevelTag(byte Level);
    private sealed class OrganizeRootTag { public static readonly OrganizeRootTag Instance = new(); }
    private enum OrganizeAction { AutoFillTop, AddToCategory, SwitchProfile, NewProfile, ClearRadial }
    private sealed record AddSpellPageTag(byte Page);
    private sealed record AddSpellPickTag(byte Page, ReadySpellEntry Entry);
    private sealed record SwitchProfileTag(string Name);

    private sealed record CtxExamineTag(uint SpellId);
    private sealed record CtxMoveTag(byte FromPage, byte FromWedge, byte ToPage);
    private sealed record CtxMoveCatMenuTag(byte FromPage, byte FromWedge);
    private sealed record CtxRemoveTag(byte Page, byte Wedge);
    private sealed record CtxPinCatMenuTag(ReadySpellEntry Entry);

    public bool Open => _menu.Open;
    public Func<uint, SpellInfo?>? LookupSpell;
    public Action<uint, byte, byte, byte, bool>? OnCast;
    public Action<uint>? OnExamine;
    public Action<string>? OnFeedback;

    private readonly CascadeMenu _menu = new();
    private readonly CascadeMenu _ctx = new();

    private readonly WedgeSlot[,] _slots = new WedgeSlot[PageCount, WedgeCount];
    private readonly string[] _pageNames = (string[])SpellbookStore.DefaultPageNames.Clone();

    private string _charKey = "default";
    private string _activeProfile = "default";
    private bool _profileLoaded;

    private int _vw = 1280, _vh = 720;
    private float _openX, _openY;
    private float _mouseX, _mouseY;
    private SpellbookSnapshot? _lastSnap;
    private GlyphAtlas? _lastAtlas;

    private readonly List<ReadySpellEntry> _pickerEntries = new(128);
    private readonly HashSet<PickerKey> _pickerSeen = new();

    public string[] GetPageNames(string charKey)
    {
        EnsureLoaded(charKey);
        return _pageNames;
    }

    public void AddSpellToPage(string charKey, byte page, uint spellId, byte classIdx, byte domainLevel, byte meta)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;

        if (IsAssignedOnPage(p, spellId, classIdx, domainLevel, meta))
        {
            OnFeedback?.Invoke($"Spell is already on {PageDisplayName(p)}.");
            return;
        }

        int empty = FindEmptyWedge(p);
        if (empty < 0)
        {
            OnFeedback?.Invoke($"{PageDisplayName(p)} is full ({WedgeCount}/{WedgeCount} slots).");
            return;
        }

        _slots[p, empty] = new WedgeSlot
        {
            Assigned = true,
            SpellId = spellId,
            ClassIdx = classIdx,
            DomainLevel = domainLevel,
            Meta = meta,
            IsSla = 0,
        };
        SaveProfile();
        OnFeedback?.Invoke($"Added spell to {PageDisplayName(p)}.");

        if (_menu.Open)
            RefreshMenu();
    }

    public void OpenAt(float cx, float cy, int vw, int vh, SpellbookSnapshot snap, GlyphAtlas atlas)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _openX = cx;
        _openY = cy;
        _mouseX = cx;
        _mouseY = cy;
        _lastSnap = snap;
        _lastAtlas = atlas;

        EnsureLoaded(snap.CharacterKey);
        _ctx.Close();

        ConfigureMenu(_menu);
        ConfigureMenu(_ctx);

        CascadeItem[] root = BuildRootItems(snap);
        _menu.OpenAt(root, cx, cy, atlas, _vw, _vh);
    }

    public void Close()
    {
        _ctx.Close();
        _menu.Close();
    }

    public bool Contains(float px, float py) => Open;

    public bool MouseButton(bool down, int button, float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (_ctx.Open)
        {
            CascadeAction ca = down ? _ctx.MouseDown(x, y, button) : _ctx.MouseUp();
            HandleCtxAction(ca);
            return true;
        }

        CascadeAction a = down ? _menu.MouseDown(x, y, button) : _menu.MouseUp();
        HandleMenuAction(a);
        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;
        if (_ctx.Open) _ctx.MouseMove(x, y);
        else _menu.MouseMove(x, y);
        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (_ctx.Open) _ctx.MouseWheel((int)dy);
        else _menu.MouseWheel((int)dy);
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (_ctx.Open)
        {
            CascadeAction ca = _ctx.Key((uint)sdlKey);
            HandleCtxAction(ca);
            return true;
        }

        int numIdx = sdlKey is >= Sdlk1 and <= Sdlk9 ? sdlKey - Sdlk1
                   : sdlKey is >= SdlkKp1 and <= SdlkKp9 ? sdlKey - SdlkKp1
                   : -1;
        if (numIdx >= 0)
        {
            if (TryCastNthSpellInDeepestLevel(numIdx, (sdlMods & SdlKeymod.Shift) != 0))
                return true;
            return true;
        }

        CascadeAction a = _menu.Key((uint)sdlKey);
        HandleMenuAction(a);
        return true;
    }

    public void Type(string text) { }

    public void Draw(SpellbookSnapshot snap, Skin? skin, VertexBatch batch, GlyphAtlas atlas, float halo)
    {
        _lastSnap = snap;
        _lastAtlas = atlas;
        if (!_menu.Open) return;

        long nowMs = Environment.TickCount64;
        if (_ctx.Open)
        {
            CascadeAction ctxTick = _ctx.Tick(nowMs);
            if (ctxTick.Kind != CascadeActionKind.None)
                HandleCtxAction(ctxTick);
        }
        else
        {
            CascadeAction tick = _menu.Tick(nowMs);
            if (tick.Kind != CascadeActionKind.None)
                HandleMenuAction(tick);
        }

        if (!_menu.Open) return;

        CascadeStyle style = SpellbookService.BuildCascadeStyle();
        batch.Outline = halo;
        var paint = new SpellbookService.CascadePainter { Skin = skin };
        _menu.Render(ref paint, batch, atlas, atlas.Ascent, in style, skin);
        if (_ctx.Open)
            _ctx.Render(ref paint, batch, atlas, atlas.Ascent, in style, skin);
    }

    // ---- menu construction ----

    private static void ConfigureMenu(CascadeMenu menu)
    {
        menu.DragEnabled = false;
        menu.Drill = false;
        menu.DwellMs = RadialKnobs.Dwell.V;
        menu.Scale = SpellbookKnobs.Size.V;
    }

    private CascadeItem[] BuildRootItems(SpellbookSnapshot snap)
    {
        var items = new List<CascadeItem>(24);

        if (HasAnyAssignedSlot())
        {
            // Page 0: Top-Level Favorites directly at root
            for (int w = 0; w < WedgeCount; w++)
            {
                WedgeSlot slot = _slots[0, w];
                if (!slot.Assigned) continue;
                items.Add(BuildSpellRowItem(snap, 0, (byte)w, slot));
            }

            // Pages 1..7: non-empty custom categories as hover submenus
            for (int p = 1; p < PageCount; p++)
            {
                int count = CountAssignedOnPage(p);
                if (count == 0) continue;
                items.Add(new CascadeItem(
                    _pageNames[p],
                    hasChildren: true,
                    count: count.ToString(),
                    tag: new CategoryTag((byte)p)));
            }
        }
        else
        {
            // Out-of-the-box mode: show currently ready spells directly or grouped by level
            var ready = new List<ReadySpellEntry>(snap.ReadySpells.Count);
            for (int i = 0; i < snap.ReadySpells.Count; i++)
            {
                ReadySpellEntry e = snap.ReadySpells[i];
                if (e.UsesLeft > 0) ready.Add(e);
            }

            if (ready.Count == 0)
            {
                items.Add(new CascadeItem("No ready spells", disabled: true));
            }
            else if (ready.Count <= DirectReadyThreshold)
            {
                for (int i = 0; i < ready.Count; i++)
                    items.Add(BuildAutoSpellItem(ready[i]));
            }
            else
            {
                for (int lv = SpellbookSnapshot.MaxLevels - 1; lv >= 0; lv--)
                {
                    int lvCount = 0;
                    for (int i = 0; i < ready.Count; i++)
                        if (ready[i].SpellLevel == lv) lvCount++;
                    if (lvCount == 0) continue;

                    items.Add(new CascadeItem(
                        $"Level {lv}",
                        hasChildren: true,
                        count: lvCount.ToString(),
                        tag: new AutoLevelTag((byte)lv)));
                }
            }
        }

        items.Add(new CascadeItem("Organize", hasChildren: true, tag: OrganizeRootTag.Instance) { RuleAbove = true });
        return items.ToArray();
    }

    private CascadeItem BuildSpellRowItem(SpellbookSnapshot snap, byte page, byte wedge, WedgeSlot slot)
    {
        byte uses = snap.UsesLeftFor(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta);
        SpellInfo? info = ResolveSpellInfo(snap, slot.SpellId);
        string name = info != null && info.Name.Length > 0 ? info.Name : $"Spell #{slot.SpellId}";
        string label = FormatSpellLabel(name, slot.Meta);
        string icon = info?.Icon ?? "";
        return new CascadeItem(
            label,
            icon: icon,
            disabled: uses == 0,
            count: uses > 0 ? uses.ToString() : "0",
            tag: new SpellRowTag(page, wedge, slot));
    }

    private static CascadeItem BuildAutoSpellItem(ReadySpellEntry e)
    {
        string name = e.Info.Name.Length > 0 ? e.Info.Name : $"Spell #{e.SpellId}";
        return new CascadeItem(
            FormatSpellLabel(name, e.Meta),
            icon: e.Info.Icon,
            disabled: e.UsesLeft == 0,
            count: e.UsesLeft > 0 ? e.UsesLeft.ToString() : "0",
            tag: new AutoSpellTag(e));
    }

    private CascadeItem[] BuildCategoryItems(SpellbookSnapshot snap, byte page)
    {
        var items = new List<CascadeItem>(WedgeCount);
        int p = page % PageCount;
        for (int w = 0; w < WedgeCount; w++)
        {
            WedgeSlot slot = _slots[p, w];
            if (!slot.Assigned) continue;
            items.Add(BuildSpellRowItem(snap, (byte)p, (byte)w, slot));
        }
        return items.ToArray();
    }

    private static CascadeItem[] BuildAutoLevelItems(SpellbookSnapshot snap, byte level)
    {
        var items = new List<CascadeItem>(16);
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            if (e.UsesLeft > 0 && e.SpellLevel == level)
                items.Add(BuildAutoSpellItem(e));
        }
        return items.ToArray();
    }

    private static CascadeItem[] BuildOrganizeItems() => new CascadeItem[]
    {
        new("Auto-Fill Top Level (Ready Spells)", tag: OrganizeAction.AutoFillTop),
        new("Add Spell to Top Level", hasChildren: true, tag: new AddSpellPageTag(0)),
        new("Add Spell to Category", hasChildren: true, tag: OrganizeAction.AddToCategory),
        new("Switch Profile", hasChildren: true, tag: OrganizeAction.SwitchProfile),
        new("Clear Radial", tag: OrganizeAction.ClearRadial) { RuleAbove = true },
    };

    private CascadeItem[] BuildAddToCategoryList()
    {
        var items = new CascadeItem[PageCount - 1];
        for (int p = 1; p < PageCount; p++)
        {
            int count = CountAssignedOnPage(p);
            items[p - 1] = new CascadeItem(
                _pageNames[p],
                hasChildren: true,
                count: $"{count}/{WedgeCount}",
                tag: new AddSpellPageTag((byte)p));
        }
        return items;
    }

    private CascadeItem[] BuildAllSpellsPickerItems(SpellbookSnapshot snap, byte targetPage)
    {
        CollectPickerSpells(snap, _pickerEntries);
        if (_pickerEntries.Count == 0)
            return new[] { new CascadeItem("No known spells", disabled: true) };

        var items = new CascadeItem[_pickerEntries.Count];
        for (int i = 0; i < _pickerEntries.Count; i++)
        {
            ReadySpellEntry e = _pickerEntries[i];
            string name = e.Info.Name.Length > 0 ? e.Info.Name : $"Spell #{e.SpellId}";
            items[i] = new CascadeItem(
                FormatSpellLabel(name, e.Meta),
                icon: e.Info.Icon,
                count: e.UsesLeft > 0 ? e.UsesLeft.ToString() : "",
                tag: new AddSpellPickTag(targetPage, e));
        }
        return items;
    }

    private CascadeItem[] BuildSwitchProfileItems()
    {
        List<string> profiles = SpellbookStore.ListRadialProfiles(_charKey);
        var items = new List<CascadeItem>(profiles.Count + 1);
        for (int i = 0; i < profiles.Count; i++)
        {
            string name = profiles[i];
            bool active = string.Equals(name, _activeProfile, StringComparison.OrdinalIgnoreCase);
            items.Add(new CascadeItem(
                active ? $"{name} (active)" : name,
                tag: new SwitchProfileTag(name)));
        }
        items.Add(new CascadeItem("New Profile", tag: OrganizeAction.NewProfile) { RuleAbove = true });
        return items.ToArray();
    }

    // ---- menu action dispatch ----

    private void HandleMenuAction(CascadeAction a)
    {
        switch (a.Kind)
        {
            case CascadeActionKind.CloseAll:
                Close();
                break;

            case CascadeActionKind.RequestChildren:
                if (a.Level >= 0 && a.Level < _menu.Depth && _lastSnap != null)
                {
                    object? tag = _menu.Level(a.Level).Items[a.Row].Tag;
                    CascadeItem[]? kids = ResolveMenuChildren(_lastSnap, tag);
                    if (kids != null && kids.Length > 0)
                        _menu.OpenChild(a.Level, a.Row, kids);
                }
                break;

            case CascadeActionKind.Activate:
                if (a.Level >= 0 && a.Level < _menu.Depth)
                {
                    object? tag = _menu.Level(a.Level).Items[a.Row].Tag;
                    ActivateMenuItem(tag);
                }
                break;

            case CascadeActionKind.Context:
                if (a.Level >= 0 && a.Level < _menu.Depth)
                {
                    object? tag = _menu.Level(a.Level).Items[a.Row].Tag;
                    OpenRowContextMenu(tag);
                }
                break;
        }
    }

    private CascadeItem[]? ResolveMenuChildren(SpellbookSnapshot snap, object? tag) => tag switch
    {
        CategoryTag ct => BuildCategoryItems(snap, ct.Page),
        AutoLevelTag al => BuildAutoLevelItems(snap, al.Level),
        OrganizeRootTag => BuildOrganizeItems(),
        OrganizeAction.AddToCategory => BuildAddToCategoryList(),
        OrganizeAction.SwitchProfile => BuildSwitchProfileItems(),
        AddSpellPageTag ap => BuildAllSpellsPickerItems(snap, ap.Page),
        _ => null,
    };

    private void ActivateMenuItem(object? tag)
    {
        switch (tag)
        {
            case SpellRowTag srt:
                Close();
                OnCast?.Invoke(srt.Slot.SpellId, srt.Slot.ClassIdx, srt.Slot.DomainLevel, srt.Slot.Meta, false);
                break;

            case AutoSpellTag ast:
                Close();
                OnCast?.Invoke(ast.Entry.SpellId, ast.Entry.MultiClassIdx, ast.Entry.DomainLevel, ast.Entry.Meta, false);
                break;

            case OrganizeAction.AutoFillTop:
                AutoFillTopLevel();
                break;

            case OrganizeAction.NewProfile:
                CreateNewProfile();
                RefreshMenu();
                break;

            case OrganizeAction.ClearRadial:
                Array.Clear(_slots);
                SaveProfile();
                OnFeedback?.Invoke("Cleared Spell Radial.");
                RefreshMenu();
                break;

            case AddSpellPickTag pick:
                AddSpellToPage(_charKey, pick.Page, pick.Entry.SpellId, pick.Entry.MultiClassIdx, pick.Entry.DomainLevel, pick.Entry.Meta);
                break;

            case SwitchProfileTag sp:
                _activeProfile = sp.Name;
                LoadProfile(_charKey, _activeProfile);
                OnFeedback?.Invoke($"Radial profile: {_activeProfile}");
                RefreshMenu();
                break;
        }
    }

    // ---- right-click row context menu ----

    private void OpenRowContextMenu(object? tag)
    {
        if (_lastAtlas == null) return;

        CascadeItem[]? items = tag switch
        {
            SpellRowTag srt => new CascadeItem[]
            {
                new("Examine Spell", tag: new CtxExamineTag(srt.Slot.SpellId)),
                new("Move to Top Level", disabled: srt.Page == 0, tag: new CtxMoveTag(srt.Page, srt.Wedge, 0)),
                new("Move to Category", hasChildren: true, tag: new CtxMoveCatMenuTag(srt.Page, srt.Wedge)),
                new("Remove from Radial", tag: new CtxRemoveTag(srt.Page, srt.Wedge)) { RuleAbove = true },
            },
            AutoSpellTag ast => new CascadeItem[]
            {
                new("Examine Spell", tag: new CtxExamineTag(ast.Entry.SpellId)),
                new("Pin to Top Level", tag: new AddSpellPickTag(0, ast.Entry)),
                new("Add to Category", hasChildren: true, tag: new CtxPinCatMenuTag(ast.Entry)),
            },
            _ => null,
        };

        if (items == null) return;
        ConfigureMenu(_ctx);
        _ctx.OpenAt(items, _mouseX, _mouseY, _lastAtlas, _vw, _vh);
    }

    private void HandleCtxAction(CascadeAction a)
    {
        switch (a.Kind)
        {
            case CascadeActionKind.CloseAll:
                _ctx.Close();
                break;

            case CascadeActionKind.RequestChildren:
                if (a.Level >= 0 && a.Level < _ctx.Depth)
                {
                    object? tag = _ctx.Level(a.Level).Items[a.Row].Tag;
                    CascadeItem[]? kids = ResolveCtxChildren(tag);
                    if (kids != null && kids.Length > 0)
                        _ctx.OpenChild(a.Level, a.Row, kids);
                }
                break;

            case CascadeActionKind.Activate:
                if (a.Level >= 0 && a.Level < _ctx.Depth)
                {
                    object? tag = _ctx.Level(a.Level).Items[a.Row].Tag;
                    _ctx.Close();
                    ActivateCtxItem(tag);
                }
                break;
        }
    }

    private CascadeItem[]? ResolveCtxChildren(object? tag)
    {
        if (tag is CtxMoveCatMenuTag mv)
        {
            var items = new CascadeItem[PageCount - 1];
            for (int p = 1; p < PageCount; p++)
            {
                items[p - 1] = new CascadeItem(
                    _pageNames[p],
                    disabled: p == mv.FromPage,
                    tag: new CtxMoveTag(mv.FromPage, mv.FromWedge, (byte)p));
            }
            return items;
        }
        if (tag is CtxPinCatMenuTag pin)
        {
            var items = new CascadeItem[PageCount - 1];
            for (int p = 1; p < PageCount; p++)
                items[p - 1] = new CascadeItem(_pageNames[p], tag: new AddSpellPickTag((byte)p, pin.Entry));
            return items;
        }
        return null;
    }

    private void ActivateCtxItem(object? tag)
    {
        switch (tag)
        {
            case CtxExamineTag ex:
                Close();
                OnExamine?.Invoke(ex.SpellId);
                break;

            case CtxMoveTag mv:
                MoveSlot(mv.FromPage, mv.FromWedge, mv.ToPage);
                break;

            case CtxRemoveTag rm:
                if (rm.Page < PageCount && rm.Wedge < WedgeCount)
                {
                    _slots[rm.Page, rm.Wedge] = default;
                    SaveProfile();
                    OnFeedback?.Invoke("Removed spell from Spell Radial.");
                    RefreshMenu();
                }
                break;

            case AddSpellPickTag pick:
                AddSpellToPage(_charKey, pick.Page, pick.Entry.SpellId, pick.Entry.MultiClassIdx, pick.Entry.DomainLevel, pick.Entry.Meta);
                break;
        }
    }

    // ---- fast 1-9 casting ----

    private bool TryCastNthSpellInDeepestLevel(int targetIdx, bool forceSelf)
    {
        if (_menu.Depth <= 0) return false;
        CascadeLevel lv = _menu.Level(_menu.Depth - 1);
        int seen = 0;
        for (int i = 0; i < lv.Items.Length; i++)
        {
            ref CascadeItem item = ref lv.Items[i];
            if (item.Tag is not (SpellRowTag or AutoSpellTag)) continue;
            if (seen == targetIdx)
            {
                if (item.Disabled)
                {
                    OnFeedback?.Invoke("No uses remaining.");
                    return true;
                }
                if (item.Tag is SpellRowTag srt)
                {
                    Close();
                    OnCast?.Invoke(srt.Slot.SpellId, srt.Slot.ClassIdx, srt.Slot.DomainLevel, srt.Slot.Meta, forceSelf);
                    return true;
                }
                if (item.Tag is AutoSpellTag ast)
                {
                    Close();
                    OnCast?.Invoke(ast.Entry.SpellId, ast.Entry.MultiClassIdx, ast.Entry.DomainLevel, ast.Entry.Meta, forceSelf);
                    return true;
                }
            }
            seen++;
        }
        return false;
    }

    // ---- slot mutations & persistence ----

    private void RefreshMenu()
    {
        if (_lastSnap == null || _lastAtlas == null) return;
        _ctx.Close();
        ConfigureMenu(_menu);
        _menu.OpenAt(BuildRootItems(_lastSnap), _openX, _openY, _lastAtlas, _vw, _vh);
    }

    private void MoveSlot(byte fromPage, byte fromWedge, byte toPage)
    {
        if (fromPage >= PageCount || fromWedge >= WedgeCount || toPage >= PageCount || fromPage == toPage) return;
        WedgeSlot slot = _slots[fromPage, fromWedge];
        if (!slot.Assigned) return;

        if (IsAssignedOnPage(toPage, slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta))
        {
            _slots[fromPage, fromWedge] = default;
            SaveProfile();
            OnFeedback?.Invoke($"Spell already on {PageDisplayName(toPage)}; removed duplicate.");
            RefreshMenu();
            return;
        }

        int dst = FindEmptyWedge(toPage);
        if (dst < 0)
        {
            OnFeedback?.Invoke($"{PageDisplayName(toPage)} is full ({WedgeCount}/{WedgeCount} slots).");
            return;
        }

        _slots[toPage, dst] = slot;
        _slots[fromPage, fromWedge] = default;
        SaveProfile();
        OnFeedback?.Invoke($"Moved spell to {PageDisplayName(toPage)}.");
        RefreshMenu();
    }

    private void AutoFillTopLevel()
    {
        if (_lastSnap == null) return;
        int added = 0;
        for (int i = 0; i < _lastSnap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = _lastSnap.ReadySpells[i];
            if (e.UsesLeft == 0) continue;
            if (IsAssignedOnPage(0, e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta)) continue;

            int empty = FindEmptyWedge(0);
            if (empty < 0) break;

            _slots[0, empty] = new WedgeSlot
            {
                Assigned = true,
                SpellId = e.SpellId,
                ClassIdx = e.MultiClassIdx,
                DomainLevel = e.DomainLevel,
                Meta = e.Meta,
                IsSla = 0,
            };
            added++;
        }

        if (added > 0)
        {
            SaveProfile();
            OnFeedback?.Invoke($"Auto-filled {added} spell(s) on Top Level.");
            RefreshMenu();
        }
        else
        {
            OnFeedback?.Invoke("No empty Top Level slots or ready spells to add.");
        }
    }

    private void CreateNewProfile()
    {
        List<string> existing = SpellbookStore.ListRadialProfiles(_charKey);
        int n = 2;
        string candidate;
        while (true)
        {
            candidate = $"profile{n}";
            bool taken = false;
            for (int i = 0; i < existing.Count; i++)
            {
                if (string.Equals(existing[i], candidate, StringComparison.OrdinalIgnoreCase))
                {
                    taken = true;
                    break;
                }
            }
            if (!taken) break;
            n++;
        }

        _activeProfile = candidate;
        Array.Clear(_slots);
        for (int i = 0; i < PageCount; i++)
            _pageNames[i] = SpellbookStore.DefaultPageNames[i];
        SaveProfile();
        _profileLoaded = true;
        OnFeedback?.Invoke($"Created radial profile: {_activeProfile}");
    }

    private void EnsureLoaded(string charKey)
    {
        string safe = string.IsNullOrWhiteSpace(charKey) ? "default" : charKey;
        if (_profileLoaded && string.Equals(_charKey, safe, StringComparison.Ordinal)) return;
        _charKey = safe;
        LoadProfile(_charKey, _activeProfile);
    }

    private void LoadProfile(string charKey, string profile)
    {
        Array.Clear(_slots);
        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = SpellbookStore.LoadRadialProfile(charKey, profile, buf, _pageNames);
        for (int i = 0; i < count; i++)
        {
            CxRadialSlotEntry e = buf[i];
            if (e.Page < PageCount && e.Wedge < WedgeCount)
            {
                _slots[e.Page, e.Wedge] = new WedgeSlot
                {
                    Assigned = true,
                    SpellId = e.SpellId,
                    ClassIdx = e.ClassIdx,
                    DomainLevel = e.DomainLevel,
                    Meta = e.Meta,
                    IsSla = e.IsSla,
                };
            }
        }
        _profileLoaded = true;
    }

    private void SaveProfile()
    {
        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = 0;
        for (int p = 0; p < PageCount; p++)
        {
            for (int w = 0; w < WedgeCount; w++)
            {
                WedgeSlot s = _slots[p, w];
                if (!s.Assigned) continue;
                buf[count++] = new CxRadialSlotEntry
                {
                    Page = (byte)p,
                    Wedge = (byte)w,
                    ClassIdx = s.ClassIdx,
                    DomainLevel = s.DomainLevel,
                    Meta = s.Meta,
                    IsSla = s.IsSla,
                    SpellId = s.SpellId,
                };
            }
        }
        SpellbookStore.SaveRadialProfile(_charKey, _activeProfile, buf[..count], _pageNames);
    }

    // ---- helpers ----

    private bool HasAnyAssignedSlot()
    {
        for (int p = 0; p < PageCount; p++)
            for (int w = 0; w < WedgeCount; w++)
                if (_slots[p, w].Assigned) return true;
        return false;
    }

    private int CountAssignedOnPage(int page)
    {
        int n = 0;
        for (int w = 0; w < WedgeCount; w++)
            if (_slots[page, w].Assigned) n++;
        return n;
    }

    private int FindEmptyWedge(int page)
    {
        for (int w = 0; w < WedgeCount; w++)
            if (!_slots[page, w].Assigned) return w;
        return -1;
    }

    private bool IsAssignedOnPage(int page, uint spellId, byte classIdx, byte domainLevel, byte meta)
    {
        for (int w = 0; w < WedgeCount; w++)
        {
            WedgeSlot s = _slots[page, w];
            if (s.Assigned && s.SpellId == spellId && s.ClassIdx == classIdx
                && s.DomainLevel == domainLevel && s.Meta == meta)
                return true;
        }
        return false;
    }

    private string PageDisplayName(int page) => page == 0 ? "Top Level" : _pageNames[page];

    private static string FormatSpellLabel(string name, byte meta)
    {
        string metaTag = MetaMagicDef.ShortTag(meta);
        return metaTag.Length > 0 ? $"{name} ({metaTag})" : name;
    }

    private SpellInfo? ResolveSpellInfo(SpellbookSnapshot snap, uint spellId)
    {
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            if (snap.ReadySpells[i].SpellId == spellId)
                return snap.ReadySpells[i].Info;
        }
        return LookupSpell?.Invoke(spellId);
    }

    private void CollectPickerSpells(SpellbookSnapshot snap, List<ReadySpellEntry> dst)
    {
        _pickerSeen.Clear();
        dst.Clear();

        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            var key = new PickerKey(e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta);
            if (_pickerSeen.Add(key))
                dst.Add(e);
        }

        for (int ci = 0; ci < snap.Classes.Count; ci++)
        {
            CasterClassView cv = snap.Classes[ci];
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                List<KnownSpellItem> known = cv.Known[lv];
                for (int ki = 0; ki < known.Count; ki++)
                {
                    KnownSpellItem k = known[ki];
                    byte domLv = k.IsDomain ? k.BaseLevel : (byte)0;
                    var key = new PickerKey(k.SpellId, cv.MultiClassIdx, domLv, 0);
                    if (!_pickerSeen.Add(key)) continue;

                    SpellInfo? info = ResolveSpellInfo(snap, k.SpellId);
                    if (info == null) continue;
                    byte uses = snap.UsesLeftFor(k.SpellId, cv.MultiClassIdx, domLv, 0);
                    dst.Add(new ReadySpellEntry(
                        k.SpellId, cv.MultiClassIdx, cv.ClassId, lv, domLv, 0,
                        !cv.MemorizesSpells, uses, info));
                }
            }
        }
    }
}
