using System;
using System.Collections.Generic;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Pure C# Pie/Ring Spell Radial: 8 icon-first wedges arranged on a ring with a compact center hub,
/// infinite-sector mouse flick casting, 1-8 / Numpad 1-8 instant casting, wheel / Q / E / Tab page cycling,
/// contextual target awareness, and per-character multi-profile persistence.
/// </summary>
internal sealed class SpellRadialWindow
{
    private const int PageCount = SpellbookStore.MaxRadialPages;
    private const int WedgeCount = SpellbookStore.RadialWedges;

    private const float MinRadiusDesign = 95f;
    private const float MaxRadiusDesign = 200f;
    private const float TileSizeDesign = 48f;
    private const float IconSizeDesign = 40f;
    private const float HubRadiusDesign = 44f;
    private const float InfiniteOuterR = 100000f;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;

    private const int SdlKTab = 9;
    private const int SdlKEscape = 27;
    private const int SdlKE = 'e';
    private const int SdlKQ = 'q';

    private static readonly string[] KeyLabels = { "1", "2", "3", "4", "5", "6", "7", "8" };
    private static readonly string[] UsesLabels = CreateUsesLabels(33);

    private struct WedgeSlot
    {
        public bool Assigned;
        public uint SpellId;
        public byte ClassIdx;
        public byte DomainLevel;
        public byte Meta;
        public byte IsSla;
    }

    public bool Open { get; private set; }

    public byte ActivePage
    {
        get => _activePage;
        set => _activePage = (byte)(value % PageCount);
    }

    public string ActiveProfile { get; private set; } = "default";

    public Func<uint, SpellInfo?>? LookupSpell;
    public Action<uint, byte, byte, byte, bool>? OnCast;
    public Action<float, float, byte, byte, bool, uint>? OnWedgeMenu;
    public Action<string>? OnFeedback;

    private readonly WedgeSlot[,] _slots = new WedgeSlot[PageCount, WedgeCount];
    private readonly string[] _pageNames = (string[])SpellbookStore.DefaultPageNames.Clone();

    private byte _activePage;
    private string _charKey = "default";
    private bool _profileLoaded;

    private int _vw = 1280, _vh = 720;
    private float _cx, _cy;
    private int _hoverHit = -1;

    private static string[] CreateUsesLabels(int count)
    {
        var arr = new string[count];
        for (int i = 0; i < count; i++) arr[i] = i.ToString();
        return arr;
    }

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
            OnFeedback?.Invoke($"Spell is already on {_pageNames[p]}.");
            return;
        }

        int empty = FindEmptyWedge(p);
        if (empty < 0)
        {
            OnFeedback?.Invoke($"{_pageNames[p]} is full ({WedgeCount}/{WedgeCount} slots).");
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
        OnFeedback?.Invoke($"Added spell to {_pageNames[p]} (slot {empty + 1}).");
    }

    public void AssignWedge(string charKey, byte page, byte wedge, uint spellId, byte classIdx, byte domainLevel, byte meta)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;
        int w = wedge % WedgeCount;

        _slots[p, w] = new WedgeSlot
        {
            Assigned = true,
            SpellId = spellId,
            ClassIdx = classIdx,
            DomainLevel = domainLevel,
            Meta = meta,
            IsSla = 0,
        };
        SaveProfile();
        OnFeedback?.Invoke($"Assigned slot {w + 1} on {_pageNames[p]}.");
    }

    public void ClearWedge(string charKey, byte page, byte wedge)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;
        int w = wedge % WedgeCount;

        _slots[p, w] = default;
        SaveProfile();
        OnFeedback?.Invoke($"Cleared slot {w + 1} on {_pageNames[p]}.");
    }

    public void AutoFillPage(string charKey, byte page, SpellbookSnapshot snap)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;
        int added = 0;

        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            if (e.UsesLeft == 0) continue;
            if (IsAssignedOnPage(p, e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta)) continue;

            int empty = FindEmptyWedge(p);
            if (empty < 0) break;

            _slots[p, empty] = new WedgeSlot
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
            OnFeedback?.Invoke($"Auto-filled {added} spell(s) on {_pageNames[p]}.");
        }
        else
        {
            OnFeedback?.Invoke($"No empty slots or ready spells for {_pageNames[p]}.");
        }
    }

    public void ClearPage(string charKey, byte page)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;

        for (int w = 0; w < WedgeCount; w++)
            _slots[p, w] = default;

        SaveProfile();
        OnFeedback?.Invoke($"Cleared {_pageNames[p]}.");
    }

    public void SwitchProfile(string charKey, string profile)
    {
        _charKey = SafeCharKey(charKey);
        ActiveProfile = string.IsNullOrWhiteSpace(profile) ? "default" : profile;
        LoadProfile(_charKey, ActiveProfile);
        OnFeedback?.Invoke($"Radial profile: {ActiveProfile}");
    }

    public void CreateNewProfile(string charKey)
    {
        EnsureLoaded(charKey);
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

        ActiveProfile = candidate;
        Array.Clear(_slots);
        for (int i = 0; i < PageCount; i++)
            _pageNames[i] = SpellbookStore.DefaultPageNames[i];
        SaveProfile();
        _profileLoaded = true;
        OnFeedback?.Invoke($"Created radial profile: {ActiveProfile}");
    }

    public void OpenAt(float cx, float cy, int vw, int vh, string charKey)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        EnsureLoaded(charKey);

        float scale = CurrentScale();
        float ringR = RingRadius(scale);
        float margin = ringR + TileSizeDesign * 0.5f * scale + 8f * scale;
        float maxCx = MathF.Max(margin, _vw - margin);
        float maxCy = MathF.Max(margin, _vh - margin);
        _cx = Math.Clamp(cx, margin, maxCx);
        _cy = Math.Clamp(cy, margin, maxCy);

        _hoverHit = HitTest(cx, cy);
        Open = true;
    }

    public void Close()
    {
        Open = false;
        _hoverHit = -1;
    }

    public bool Contains(float px, float py) => Open;

    public bool MouseButton(bool down, int button, float x, float y)
    {
        if (!Open) return false;
        _hoverHit = HitTest(x, y);

        if (!down) return true;

        int hit = _hoverHit;

        if (button == MouseLeft)
        {
            if (hit == -1)
            {
                _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, 1);
                return true;
            }
            if (hit is >= 0 and < WedgeCount)
            {
                WedgeSlot slot = _slots[_activePage, hit];
                if (slot.Assigned)
                {
                    Close();
                    OnCast?.Invoke(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, false);
                }
                else
                {
                    OnWedgeMenu?.Invoke(x, y, _activePage, (byte)hit, false, 0);
                }
                return true;
            }
            return true;
        }

        if (button == MouseRight)
        {
            float scale = CurrentScale();
            float outerLimit = RingRadius(scale) + TileSizeDesign * 0.75f * scale;
            float dx = x - _cx;
            float dy = y - _cy;

            if (dx * dx + dy * dy > outerLimit * outerLimit)
            {
                Close();
                return true;
            }

            if (hit is >= 0 and < WedgeCount)
            {
                WedgeSlot slot = _slots[_activePage, hit];
                OnWedgeMenu?.Invoke(x, y, _activePage, (byte)hit, slot.Assigned, slot.Assigned ? slot.SpellId : 0);
            }
            else
            {
                OnWedgeMenu?.Invoke(x, y, _activePage, 0, false, 0);
            }
            return true;
        }

        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _hoverHit = HitTest(x, y);
        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (dy != 0f)
        {
            int delta = dy > 0f ? -1 : 1;
            _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, delta);
        }
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (sdlKey == SdlKEscape)
        {
            Close();
            return true;
        }

        if (sdlKey == SdlKQ)
        {
            _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, -1);
            return true;
        }

        if (sdlKey == SdlKE)
        {
            _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, 1);
            return true;
        }

        if (sdlKey == SdlKTab)
        {
            int delta = (sdlMods & SdlKeymod.Shift) != 0 ? -1 : 1;
            _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, delta);
            return true;
        }

        int wedge = RustHost.SpellRadialKeyToWedge(sdlKey, WedgeCount);
        if (wedge is >= 0 and < WedgeCount)
        {
            WedgeSlot slot = _slots[_activePage, wedge];
            if (slot.Assigned)
            {
                bool forceSelf = (sdlMods & SdlKeymod.Shift) != 0;
                Close();
                OnCast?.Invoke(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, forceSelf);
            }
            else
            {
                float scale = CurrentScale();
                (float ox, float oy) = RustHost.SpellRadialWedgeCenter((byte)wedge, WedgeCount, RingRadius(scale));
                OnWedgeMenu?.Invoke(_cx + ox, _cy + oy, _activePage, (byte)wedge, false, 0);
            }
            return true;
        }

        return true;
    }

    public void Type(string text) { }

    public void Draw(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg,
                     GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        if (!Open) return;

        float scale = CurrentScale();
        float ringR = RingRadius(scale);
        float tileSz = TileSizeDesign * scale;
        float halfTile = tileSz * 0.5f;
        float iconSz = IconSizeDesign * scale;
        float halfIcon = iconSz * 0.5f;
        float hubR = HubRadiusDesign * scale;

        byte ctxMode = SpellbookKnobs.RadialContext.V switch
        {
            SpellbookKnobs.ContextDim => 1,
            SpellbookKnobs.ContextHighlight => 2,
            _ => 0,
        };

        string? hoveredSpellName = null;

        for (int i = 0; i < WedgeCount; i++)
        {
            (float ox, float oy) = RustHost.SpellRadialWedgeCenter((byte)i, WedgeCount, ringR);
            float wx = _cx + ox;
            float wy = _cy + oy;
            float x0 = wx - halfTile;
            float y0 = wy - halfTile;
            float x1 = wx + halfTile;
            float y1 = wy + halfTile;

            bool hovered = _hoverHit == i;
            WedgeSlot slot = _slots[_activePage, i];

            if (slot.Assigned)
            {
                SpellInfo? info = ResolveSpellInfo(snap, slot.SpellId);
                byte uses = snap.UsesLeftFor(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta);

                byte rel = SpellRelevance.Allowed;
                if (info != null && ctxMode != 0)
                    RustHost.SpellClassifyTarget(snap.Target.Kind, info.TargetType, info.Hostile, out rel, out _);

                bool incompatible = ctxMode == 1 && rel == SpellRelevance.Incompatible;
                bool recommended = ctxMode == 2 && rel == SpellRelevance.Recommended && uses > 0;
                bool depleted = uses == 0;

                float wedgeAlpha = hovered ? 1f : (incompatible || depleted) ? 0.55f : 0.94f;
                float iconAlpha = (incompatible || depleted) ? 0.38f : 1f;

                SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: hovered, hot: hovered, alpha: wedgeAlpha);

                if (hovered || recommended)
                {
                    Outline(fg, x0, y0, x1, y1, Accent, hovered ? 1f : 0.85f);
                    if (hovered)
                        Outline(fg, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, Accent, 0.7f);
                }

                float ix = wx - halfIcon;
                float iy = wy - halfIcon;
                if (info != null && !string.IsNullOrEmpty(info.Icon))
                {
                    icons.Add(new SpellIconQuad(info.Icon, ix, iy, iconSz, iconSz, iconAlpha));
                }
                else
                {
                    Fill(bg, ix, iy, ix + iconSz, iy + iconSz, Frame, iconAlpha * 0.55f);
                }

                DrawCornerBadge(fg, small, KeyLabels[i], x0 + 2f * scale, y0 + 2f * scale,
                    rightAlign: false, bottomAlign: false, x1, y1, hovered ? Accent : Tx2, 0.95f, scale);

                string metaLetter = MetaLetter(slot.Meta);
                if (metaLetter.Length > 0)
                {
                    DrawCornerBadge(fg, small, metaLetter, x1 - 2f * scale, y0 + 2f * scale,
                        rightAlign: true, bottomAlign: false, x1, y1, Accent2, depleted ? 0.55f : 1f, scale);
                }

                string usesStr = uses < UsesLabels.Length ? UsesLabels[uses] : uses.ToString();
                DrawCornerBadge(fg, small, usesStr, x1 - 2f * scale, y1 - 2f * scale,
                    rightAlign: true, bottomAlign: true, x1, y1, depleted ? Tx3 : Tx, depleted ? 0.65f : 1f, scale);

                if (hovered)
                    hoveredSpellName = info != null && info.Name.Length > 0 ? info.Name : $"Spell #{slot.SpellId}";
            }
            else
            {
                float wedgeAlpha = hovered ? 0.92f : 0.62f;
                SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: hovered, hot: hovered, alpha: wedgeAlpha);
                if (hovered)
                    Outline(fg, x0, y0, x1, y1, Accent, 0.9f);

                DrawCornerBadge(fg, small, KeyLabels[i], x0 + 2f * scale, y0 + 2f * scale,
                    rightAlign: false, bottomAlign: false, x1, y1, hovered ? Accent : Tx3, 0.85f, scale);

                float pw = UiText.Measure(text, "+");
                float pBase = y0 + (tileSz - text.LineHeight) * 0.5f + text.Ascent;
                UiText.Draw(fg, text, "+", wx - pw * 0.5f, pBase, hovered ? Tx : Tx3, x1 - 2f * scale, hovered ? 0.95f : 0.6f);
            }
        }

        DrawCenterHub(skin, bg, fg, small, hubR, scale, hoveredSpellName);
    }

    private void DrawCenterHub(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small,
                               float hubR, float scale, string? hoveredSpellName)
    {
        bool hubHovered = _hoverHit == -1;
        float hubW = MathF.Max(hubR * 2.35f, 96f * scale);
        float hubH = MathF.Max(small.LineHeight + 18f * scale, 40f * scale);
        float hx0 = _cx - hubW * 0.5f;
        float hy0 = _cy - hubH * 0.5f;
        float hx1 = _cx + hubW * 0.5f;
        float hy1 = _cy + hubH * 0.5f;

        SpellChrome.DrawFrame(bg, skin, hx0, hy0, hx1, hy1, hubHovered ? 0.98f : 0.92f);
        if (hubHovered)
            Outline(fg, hx0, hy0, hx1, hy1, Accent2, 0.8f);

        string title = hoveredSpellName ?? _pageNames[_activePage];
        float pad = 6f * scale;
        float availW = MathF.Max(8f, hubW - pad * 2f);
        float tw = UiText.Measure(small, title);
        float tx = tw <= availW ? _cx - tw * 0.5f : hx0 + pad;
        float tBase = hy0 + 5f * scale + small.Ascent;
        ChromeCol titleCol = hoveredSpellName != null ? Tx : Accent;
        UiText.Draw(fg, small, title, tx, tBase, titleCol, hx1 - pad);

        float dotSz = 5f * scale;
        float dotGap = 4f * scale;
        float dotsW = PageCount * dotSz + (PageCount - 1) * dotGap;
        float dx0 = _cx - dotsW * 0.5f;
        float dy0 = hy1 - dotSz - 6f * scale;

        for (int p = 0; p < PageCount; p++)
        {
            float px0 = dx0 + p * (dotSz + dotGap);
            bool active = p == _activePage;
            bool nonEmpty = HasAssignedOnPage(p);
            ChromeCol col = active ? Accent : nonEmpty ? Tx2 : Tx3;
            float alpha = active ? 1f : nonEmpty ? 0.85f : 0.42f;
            Fill(fg, px0, dy0, px0 + dotSz, dy0 + dotSz, col, alpha);
        }
    }

    private static void DrawCornerBadge(VertexBatch fg, GlyphAtlas small, string label,
                                        float anchorX, float anchorY, bool rightAlign, bool bottomAlign,
                                        float clipX, float clipY, ChromeCol col, float alpha, float scale)
    {
        float padX = 2.5f * scale;
        float padY = 1f * scale;
        float lw = UiText.Measure(small, label);
        float boxW = lw + padX * 2f;
        float boxH = small.LineHeight + padY * 2f;

        float bx0 = rightAlign ? anchorX - boxW : anchorX;
        float by0 = bottomAlign ? anchorY - boxH : anchorY;
        float bx1 = MathF.Min(bx0 + boxW, clipX);
        float by1 = MathF.Min(by0 + boxH, clipY);

        Fill(fg, bx0, by0, bx1, by1, PanelBg, 0.72f * alpha);
        UiText.Draw(fg, small, label, bx0 + padX, by0 + padY + small.Ascent, col, bx1, alpha);
    }

    // ---- geometry & hit-testing ----

    private static float CurrentScale() => MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);

    private static float RingRadius(float scale)
        => Math.Clamp(SpellbookKnobs.RadialRadius.V, MinRadiusDesign, MaxRadiusDesign) * scale;

    private int HitTest(float px, float py)
    {
        float scale = CurrentScale();
        float hubR = HubRadiusDesign * scale;
        float dx = px - _cx;
        float dy = py - _cy;
        if (dx * dx + dy * dy < hubR * hubR)
            return -1;
        return RustHost.SpellRadialHit(dx, dy, hubR, InfiniteOuterR, WedgeCount);
    }

    // ---- persistence ----

    private static string SafeCharKey(string charKey)
        => string.IsNullOrWhiteSpace(charKey) ? "default" : charKey;

    private void EnsureLoaded(string charKey)
    {
        string safe = SafeCharKey(charKey);
        if (_profileLoaded && string.Equals(_charKey, safe, StringComparison.Ordinal)) return;
        _charKey = safe;
        LoadProfile(_charKey, ActiveProfile);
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
        SpellbookStore.SaveRadialProfile(_charKey, ActiveProfile, buf[..count], _pageNames);
    }

    // ---- helpers ----

    private bool HasAssignedOnPage(int page)
    {
        for (int w = 0; w < WedgeCount; w++)
            if (_slots[page, w].Assigned) return true;
        return false;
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

    private static string MetaLetter(byte meta) => meta switch
    {
        MetaMagicDef.Empower => "E",
        MetaMagicDef.Extend => "X",
        MetaMagicDef.Maximize => "M",
        MetaMagicDef.Quicken => "Q",
        MetaMagicDef.Silent => "S",
        MetaMagicDef.Still => "T",
        _ => "",
    };

    private SpellInfo? ResolveSpellInfo(SpellbookSnapshot snap, uint spellId)
    {
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            if (snap.ReadySpells[i].SpellId == spellId)
                return snap.ReadySpells[i].Info;
        }
        return LookupSpell?.Invoke(spellId);
    }
}
