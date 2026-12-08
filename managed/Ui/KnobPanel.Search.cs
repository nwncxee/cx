using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Live search in the settings panel header: highlights every category and submenu that contains matching
/// settings (with match-count badges), dims non-matching entries, and filters the active submenu's knob list in place
/// so only matching knobs are shown. Zero-alloc in <see cref="DrawSearchBox"/> and nav badge drawing.</summary>
public sealed partial class KnobPanel
{
    private const string SearchPlaceholder = "Search settings... (Ctrl+F)";
    private const string SearchPlaceholderShort = "Search...";
    public const string AdvTagText = "Advanced";
    private const uint KeyF = 'f', KeySlash = '/';

    private static readonly string[] CountBadgeText = BuildCountBadgeText();
    private static string[] BuildCountBadgeText()
    {
        var a = new string[100];
        a[0] = "";
        for (int i = 1; i < a.Length; i++) a[i] = i.ToString(CultureInfo.InvariantCulture);
        return a;
    }
    private static string FormatBadgeCount(int n)
        => n <= 0 ? "" : n < CountBadgeText.Length ? CountBadgeText[n] : n.ToString(CultureInfo.InvariantCulture);

    private readonly TextInput _search = new() { MaxLength = 80 };
    private bool _searchFocused;
    private bool _hoverSearchClear;
    private bool _searchInteracted;
    private int _savedCat = -1, _savedSub = -1;
    private int _searchMatchCount;
    private readonly HashSet<Knob> _searchHits = new();
    private readonly Dictionary<string, int> _subMatchMap = new(StringComparer.OrdinalIgnoreCase);
    private int[] _catMatchCounts = Array.Empty<int>();
    private string[] _catMatchBadges = Array.Empty<string>();
    private int[] _subMatchCounts = Array.Empty<int>();
    private string[] _subMatchBadges = Array.Empty<string>();

    /// <summary>True while a non-empty search query is filtering the main panel.</summary>
    public bool SearchActive => Source == null && _search.Length > 0;

    /// <summary>True while the header search input has keyboard focus.</summary>
    public bool SearchFocused => _searchFocused;

    /// <summary>Current search filter text ("" when inactive).</summary>
    public string SearchQuery => _search.Text;

    /// <summary>Total number of matched knobs across all categories for the active search query.</summary>
    public int SearchMatchCount => _searchMatchCount;

    /// <summary>Number of matched knobs in category index <paramref name="catIndex"/> while searching (0 when inactive).</summary>
    public int CatMatchCount(int catIndex) => (uint)catIndex < (uint)_catMatchCounts.Length ? _catMatchCounts[catIndex] : 0;

    /// <summary>Number of matched knobs in submenu index <paramref name="subIndex"/> of the current category while searching.</summary>
    public int SubMatchCount(int subIndex) => (uint)subIndex < (uint)_subMatchCounts.Length ? _subMatchCounts[subIndex] : 0;

    private string CatMatchBadge(int catIndex) => (uint)catIndex < (uint)_catMatchBadges.Length ? _catMatchBadges[catIndex] : "";
    private string SubMatchBadge(int subIndex) => (uint)subIndex < (uint)_subMatchBadges.Length ? _subMatchBadges[subIndex] : "";

    /// <summary>True when the header displays the global search input (registry mode, unfolded).</summary>
    internal bool HasSearchBox => Source == null && !Collapsed;

    private float AdvTagW => (Small != null ? UiText.Measure(Small, AdvTagText) : 4f * Em) + 0.7f * Em;

    private void ResetSearchState(bool unfocus = true)
    {
        _search.Clear();
        if (unfocus) _searchFocused = false;
        _searchInteracted = false;
        _savedCat = -1;
        _savedSub = -1;
        _searchMatchCount = 0;
        _searchHits.Clear();
        _subMatchMap.Clear();
        _catMatchCounts = Array.Empty<int>();
        _catMatchBadges = Array.Empty<string>();
        _subMatchCounts = Array.Empty<int>();
        _subMatchBadges = Array.Empty<string>();
    }

    /// <summary>Rect of the header search input, sitting between the title and the right-side header controls.</summary>
    internal void SearchRect(out float x0, out float x1, out float y0, out float y1)
    {
        float closeX0 = X + W - Pad + 0.2f * Em - CloseW;
        x1 = closeX0 - CollapseSpan - 0.8f * Em;
        float titleW = Body != null ? UiText.Measure(Body, Title) : 6f * Em;
        float minX0 = X + Pad + titleW + 1.0f * Em;
        float wantW = Math.Clamp(W * 0.36f, 10f * Em, 22f * Em);
        x0 = MathF.Max(minX0, x1 - wantW);
        float mid = Y + HeaderH * 0.5f;
        y0 = mid - HeaderBtnH * 0.5f;
        y1 = mid + HeaderBtnH * 0.5f;
    }

    /// <summary>Rect of the clear <c>×</c> button inside the right edge of the search input.</summary>
    internal void SearchClearRect(out float x0, out float x1, out float y0, out float y1)
    {
        SearchRect(out _, out float sx1, out y0, out y1);
        x1 = sx1 - 0.15f * Em;
        x0 = x1 - (y1 - y0);
    }

    /// <summary>Focus the header search input (e.g. on Ctrl+F or /).</summary>
    public void FocusSearch(bool selectAll = true)
    {
        if (!HasSearchBox) return;
        Commit();
        Drop.Close();
        StopWaiting();
        _searchFocused = true;
        if (selectAll) _search.SelectAll();
        else _search.CollapseToEnd();
    }

    /// <summary>Clear the search query. Restores the prior category/submenu unless the user navigated or edited a
    /// matched setting, in which case they stay on that submenu with all of its settings visible.</summary>
    public void ClearSearch(bool unfocus = true)
    {
        bool wasActive = SearchActive;
        bool restore = !_searchInteracted || _searchMatchCount == 0;
        int savedCat = _savedCat, savedSub = _savedSub;
        ResetSearchState(unfocus);
        if (wasActive)
        {
            if (restore && savedCat >= 0 && savedCat < Categories.Length)
            {
                Category = savedCat;
                SelectSub(savedSub >= 0 ? savedSub : 0);
            }
            else
            {
                List.Reset();
            }
            Relayout();
            TriggerContentAnim();
        }
    }

    /// <summary>Programmatically set the search query and update highlighted categories/submenus and filtered rows.</summary>
    public void SetSearchQuery(string query)
    {
        if (Source != null) return;
        if (string.IsNullOrEmpty(query)) { ClearSearch(unfocus: false); return; }
        if (!SearchActive) { _savedCat = Category; _savedSub = Sub; _searchInteracted = false; }
        _search.Set(query);
        ApplySearch(autoNavigate: true);
    }

    private void OnSearchTextChanged()
    {
        if (_search.Length == 0)
        {
            ClearSearch(unfocus: false);
            return;
        }
        if (_savedCat < 0) { _savedCat = Category; _savedSub = Sub; _searchInteracted = false; }
        ApplySearch(autoNavigate: true);
    }

    /// <summary>Handle a press in the header search box (or blur it when clicking elsewhere).</summary>
    private bool ClickSearch(float mx, float my)
    {
        if (!HasSearchBox) { _searchFocused = false; return false; }
        SearchRect(out float sx0, out float sx1, out float sy0, out float sy1);
        if (sx1 - sx0 < 4f * Em || !In(mx, my, sx0, sx1, sy0, sy1))
        {
            _searchFocused = false;
            return false;
        }
        if (_search.Length > 0)
        {
            SearchClearRect(out float cx0, out float cx1, out float cy0, out float cy1);
            if (In(mx, my, cx0, cx1, cy0, cy1))
            {
                ClearSearch(unfocus: false);
                _searchFocused = true;
                return true;
            }
        }
        Commit();
        Drop.Close();
        StopWaiting();
        _searchFocused = true;
        float tx0 = sx0 + 0.5f * Em;
        float tclip = sx1 - (_search.Length > 0 ? (sy1 - sy0) + 0.3f * Em : 0.4f * Em);
        _search.MouseDown(Body, tx0, tclip, mx);
        return true;
    }

    /// <summary>Handle mouse drag selection inside the search input and hover state on its clear button.</summary>
    private bool MoveSearch(float mx, float my)
    {
        if (!HasSearchBox) return false;
        if (_search.Dragging)
        {
            SearchRect(out float sx0, out float sx1, out float sy0, out float sy1);
            float tx0 = sx0 + 0.5f * Em;
            float tclip = sx1 - (_search.Length > 0 ? (sy1 - sy0) + 0.3f * Em : 0.4f * Em);
            return _search.MouseMove(Body, tx0, tclip, mx);
        }
        bool hc = false;
        if (_search.Length > 0)
        {
            SearchClearRect(out float cx0, out float cx1, out float cy0, out float cy1);
            hc = In(mx, my, cx0, cx1, cy0, cy1);
        }
        bool changed = hc != _hoverSearchClear;
        _hoverSearchClear = hc;
        return changed;
    }

    /// <summary>Handle a key event while the search input has focus.</summary>
    private bool KeySearch(uint sdlKey, int sdlMods)
    {
        if (sdlKey == KeyEscape)
        {
            if (_search.Length > 0) ClearSearch(unfocus: true);
            else _searchFocused = false;
            return true;
        }
        if (sdlKey is KeyReturn or KeyKpEnter)
        {
            _searchFocused = false;
            return true;
        }
        if (_search.Key(sdlKey, sdlMods, out bool changed))
        {
            if (changed) OnSearchTextChanged();
            return true;
        }
        return false;
    }

    /// <summary>Draw the header search box and return the x coordinate the title must clip at. Zero-alloc.</summary>
    private float DrawSearchBox(VertexBatch b, Skin? skin, GlyphAtlas body, GlyphAtlas small, float hbase, float titleClip)
    {
        if (!HasSearchBox) return titleClip;
        SearchRect(out float sx0, out float sx1, out float sy0, out float sy1);
        if (sx1 - sx0 < 5f * Em) return titleClip;
        if (!Art(skin, NativeChrome.Edit, sx0, sy0, sx1, sy1))
        {
            Fill(b, sx0, sy0, sx1, sy1, Input);
            Outline(b, sx0, sy0, sx1, sy1, _searchFocused || SearchActive ? Accent2 : Frame2);
        }
        float tx0 = sx0 + 0.5f * Em;
        float tclip = sx1 - (_search.Length > 0 ? (sy1 - sy0) + 0.3f * Em : 0.4f * Em);
        string placeholder = (tclip - tx0) >= 13f * Em ? SearchPlaceholder : SearchPlaceholderShort;
        _search.Draw(b, body, tx0, tclip, sy0, sy1, hbase, 1f, _searchFocused, placeholder);
        if (_search.Length > 0)
        {
            SearchClearRect(out float cx0, out float cx1, out float cy0, out float cy1);
            float cw = UiText.Measure(small, "×");
            UiText.Draw(b, small, "×", (cx0 + cx1 - cw) * 0.5f, (cy0 + cy1 - small.LineHeight) * 0.5f + small.Ascent,
                        _hoverSearchClear ? Hi : Tx2, cx1);
        }
        return sx0 - 0.6f * Em;
    }

    /// <summary>True when every whitespace-separated query token matches at least one player-facing field on <paramref name="k"/>.</summary>
    private static bool MatchesKnob(Knob k, string[] tokens)
    {
        string cat = k.EffectiveCategory, sub = k.EffectiveSubmenu, title = k.EffectiveTitle, sec = k.EffectiveSection;
        string? acc = k.Accordion;
        string[]? choices = k switch
        {
            Knob<int> ki => ki.Choices,
            Knob<float> kf => kf.Choices,
            Knob<string> ks => ks.Choices,
            Knob<bool> kb => kb.Choices,
            Knob<uint> ku => ku.Choices,
            _ => null,
        };
        for (int t = 0; t < tokens.Length; t++)
        {
            string tok = tokens[t];
            bool hit = k.Label.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || k.Key.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || sub.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || title.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || sec.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || cat.Contains(tok, StringComparison.OrdinalIgnoreCase)
                    || (acc != null && acc.Contains(tok, StringComparison.OrdinalIgnoreCase))
                    || k.Help.Contains(tok, StringComparison.OrdinalIgnoreCase);
            if (!hit && choices != null)
            {
                for (int c = 0; c < choices.Length; c++)
                    if (choices[c].Contains(tok, StringComparison.OrdinalIgnoreCase)) { hit = true; break; }
            }
            if (!hit) return false;
        }
        return true;
    }

    /// <summary>Scan all visible registered knobs against the active query, tally category and submenu match counts,
    /// and optionally auto-select the first matching category/submenu if the current one has no matches. Cold.</summary>
    internal void ApplySearch(bool autoNavigate)
    {
        _searchHits.Clear();
        _subMatchMap.Clear();
        int catLen = Categories.Length;
        var catCounts = new int[catLen];
        var catBadges = new string[catLen];
        Array.Fill(catBadges, "");
        int total = 0;

        string q = _search.Text.Trim();
        string[] tokens = q.Length > 0 ? q.Split(' ', StringSplitOptions.RemoveEmptyEntries) : Array.Empty<string>();
        if (tokens.Length > 0)
        {
            foreach (KnobGroup g in KnobGroup.All)
            {
                if (g.OwnSurface) continue;
                IReadOnlyList<Knob> ks = g.Knobs;
                for (int i = 0; i < ks.Count; i++)
                {
                    Knob k = ks[i];
                    if ((k.Tier != Tier.User && k.Tier != Tier.Advanced) || Hides(k)) continue;
                    int catIdx = Array.FindIndex(Categories, c => string.Equals(c, k.EffectiveCategory, StringComparison.OrdinalIgnoreCase));
                    if (catIdx < 0) continue;
                    if (!MatchesKnob(k, tokens)) continue;
                    _searchHits.Add(k);
                    catCounts[catIdx]++;
                    string skey = k.EffectiveCategory + "\u001f" + k.EffectiveSubmenu;
                    _subMatchMap[skey] = _subMatchMap.GetValueOrDefault(skey) + 1;
                    total++;
                }
            }
            for (int i = 0; i < catLen; i++) catBadges[i] = FormatBadgeCount(catCounts[i]);
        }

        _catMatchCounts = catCounts;
        _catMatchBadges = catBadges;
        _searchMatchCount = total;

        if (autoNavigate && total > 0)
        {
            if ((uint)Category >= (uint)catLen || catCounts[Category] == 0)
            {
                for (int i = 0; i < catLen; i++)
                    if (catCounts[i] > 0) { Category = i; SubCol.Reset(); break; }
            }
            RebuildSubs();
            if ((uint)Sub >= (uint)_subs.Length || SubMatchCount(Sub) == 0)
            {
                int first = FirstMatchingSub();
                SelectSub(first >= 0 ? first : 0);
            }
            else
            {
                List.Reset();
            }
        }
        else
        {
            SyncSubMatchCounts();
        }

        LayoutRows();
        if (autoNavigate) TriggerContentAnim();
    }

    /// <summary>Project <see cref="_subMatchMap"/> onto the active category's <see cref="_subs"/> so <see cref="Emit"/>
    /// reads flat arrays with zero allocations.</summary>
    private void SyncSubMatchCounts()
    {
        if (!SearchActive || _subs.Length == 0 || (uint)Category >= (uint)Categories.Length)
        {
            _subMatchCounts = Array.Empty<int>();
            _subMatchBadges = Array.Empty<string>();
            return;
        }
        string cat = Categories[Category];
        var counts = new int[_subs.Length];
        var badges = new string[_subs.Length];
        for (int i = 0; i < _subs.Length; i++)
        {
            int n = _subMatchMap.GetValueOrDefault(cat + "\u001f" + _subs[i].Name);
            counts[i] = n;
            badges[i] = FormatBadgeCount(n);
        }
        _subMatchCounts = counts;
        _subMatchBadges = badges;
    }

    private int FirstMatchingSub()
    {
        for (int i = 0; i < _subMatchCounts.Length; i++)
            if (_subMatchCounts[i] > 0) return i;
        return -1;
    }
}
