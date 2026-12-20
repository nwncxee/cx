using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>The spellbook's Buffs tab: the character's auto-buff sequences as pills, the selected one's steps as a
/// list reordered by dragging or by its row buttons, and the Run/Stop control. A spell is added from its own
/// right-click menu or dragged onto the tab; a feat or a spell-like ability comes from the tab's add button.</summary>
internal sealed partial class SpellbookWindow
{
    private static readonly string[] BuffCountLabels = BuildBuffCountLabels();
    private static readonly string[] BuffUsesLabels = BuildBuffUsesLabels();

    /// <summary>The sequences this tab shows and edits; the service owns it.</summary>
    public AutoBuffState? Buffs;
    public Action<string>? OnBuffSelect;
    public Action<string>? OnBuffNew;
    public Action? OnBuffDelete;
    public Action? OnBuffRunToggle;
    public Action<int, int>? OnBuffMove;
    public Action<int>? OnBuffRemove;
    /// <summary>Step <c>from</c> was dropped in the gap before row <c>slot</c> (the row count for the end).</summary>
    public Action<int, int>? OnBuffReorder;
    /// <summary>A step was dropped on another sequence's pill.</summary>
    public Action<int, string>? OnBuffMoveToSeq;
    /// <summary>A spell dragged from a class tab was dropped on the Buffs tab, at this point.</summary>
    public Action<float, float, uint, byte, byte, byte, bool>? OnBuffDropSpell;
    /// <summary>The selected sequence gets this key or chord as its hotkey; "" takes its hotkey away.</summary>
    public Action<string>? OnBuffKey;
    /// <summary>Open the menu of feats and spell-like abilities to add, at this point.</summary>
    public Action<float, float>? OnBuffAddMenu;
    /// <summary>What a feat or ability step shows; null leaves the row with its kind's placeholder.</summary>
    public Func<CxBuffStep, SpellInfo?>? BuffStepInfo;
    /// <summary>The live uses left of a feat or ability step.</summary>
    public Func<CxBuffStep, byte>? BuffStepUses;

    private const string BuffAddLabel = "+ Feat / Ability";
    private static readonly SpellInfo UnknownFeat = new() { Name = "Feat", TargetType = 1 };
    private static readonly SpellInfo UnknownAbility = new() { Name = "Ability", TargetType = 1 };

    /// <summary>True while the Buffs tab, not a class tab, is the one shown.</summary>
    public bool BuffTabShown => _buffTab;

    private readonly ScrollColumn _buffScroll = new();
    /// <summary>A step row being dragged: armed by the press, active once the pointer has moved off it.</summary>
    private bool _buffDragArmed, _buffDragActive;
    private int _buffDragFrom;
    /// <summary>The gap the dragged step would drop into, as of the last draw; -1 outside the list.</summary>
    private int _buffDropSlot = -1;
    private float _buffDragX, _buffDragY;
    private string _buffDragIcon = "";
    private byte _buffDragMeta;
    private ColRect _buffPillRect, _buffListRect;

    private void CancelBuffDrag()
    {
        _buffDragArmed = false;
        _buffDragActive = false;
        _buffDropSlot = -1;
        _buffDragIcon = "";
    }

    /// <summary>Let go of a dragged step: on another sequence's pill it moves there, in the list it takes that gap.</summary>
    private void HandleBuffDrop(float x, float y, int from)
    {
        AutoBuffState? m = Buffs;
        if (m == null) return;
        for (int i = _hits.Count - 1; i >= 0; i--)
        {
            HitRect h = _hits[i];
            if (h.Kind != HitKind.BuffSeq || !InRect(x, y, h.X0, h.Y0, h.X1, h.Y1)) continue;
            if ((uint)h.Index < (uint)m.Names.Count) OnBuffMoveToSeq?.Invoke(from, m.Names[h.Index]);
            return;
        }
        if (_buffDropSlot >= 0 && _buffListRect.Contains(x, y)) OnBuffReorder?.Invoke(from, _buffDropSlot);
    }
    private bool _buffTab;
    private bool _modalForBuff;
    /// <summary>True while the tab's Key button waits for the press that becomes the selected sequence's hotkey.</summary>
    private bool _buffKeyCapture;
    private string _buffKeyLabel = NoBuffKeyLabel;
    private string _buffKeyLabelChord = "";
    private const string NoBuffKeyLabel = "Key: none", BuffKeyPrompt = "Press a key...";
    private const int SdlKBackspace = 0x08, SdlKDelete = 0x7F;   // not-an-offset: SDL key codes

    /// <summary>The Key button's text for <paramref name="chord"/>, rebuilt only when the chord changes.</summary>
    private string BuffKeyLabel(string chord)
    {
        if (!string.Equals(chord, _buffKeyLabelChord, StringComparison.Ordinal))
        {
            _buffKeyLabelChord = chord;
            _buffKeyLabel = chord.Length == 0 ? NoBuffKeyLabel : "Key: " + chord;
        }
        return _buffKeyLabel;
    }

    /// <summary>The press that ends a hotkey capture: Escape leaves the hotkey as it was, Backspace or Delete takes
    /// it away, and any other key becomes it with the Ctrl, Shift and Alt held. A modifier alone keeps waiting.</summary>
    private bool BuffKeyCaptureKey(int sdlKey, int sdlMods)
    {
        if (!_buffTab)
        {
            _buffKeyCapture = false;
            return false;
        }
        if (KeyNames.IsModifier(sdlKey)) return true;
        _buffKeyCapture = false;
        if (sdlKey == SdlKEscape) return true;
        if (sdlKey is SdlKBackspace or SdlKDelete)
        {
            OnBuffKey?.Invoke("");
            return true;
        }
        string chord = KeyNames.FormatChord(sdlKey, sdlMods);
        if (chord.Length > 0) OnBuffKey?.Invoke(chord);
        return true;
    }

    private static string[] BuildBuffCountLabels()
    {
        var arr = new string[SpellbookStore.MaxBuffSteps + 1];
        for (int i = 0; i < arr.Length; i++) arr[i] = i == 1 ? "1 step" : $"{i} steps";
        return arr;
    }

    private static string[] BuildBuffUsesLabels()
    {
        var arr = new string[256];
        for (int i = 0; i < arr.Length; i++) arr[i] = $"x{i}";
        return arr;
    }

    /// <summary>Show the Buffs tab (true) or go back to the class tabs (false).</summary>
    public void ShowBuffTab(bool show)
    {
        if (_buffTab == show) return;
        _buffTab = show;
        _buffKeyCapture = false;
        CancelBuffDrag();
        _loadoutDrop.Close();
        _buffScroll.Reset();
    }

    private void DrawBuffTabPill(
        Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small,
        float x, float y0, float h, float maxX, float baseY, float bracketArm, float bracketThick)
    {
        const string label = "Buffs";
        _buffPillRect = default;
        float pw = UiText.Measure(small, label) + 14f * _s;
        if (x + pw > maxX) return;
        float x1 = x + pw;
        _buffPillRect = new ColRect(x, y0, x1, y0 + h);
        // A spell dragged over the tab lights it: dropping there adds the spell to the selected sequence.
        bool dropHot = _dragActive && _buffPillRect.Contains(_mx, _my);
        bool hov = !_dragActive && !HasOverlay && InRect(_mx, _my, x, y0, x1, y0 + h);
        bool pressed = hov && IsPressed(HitKind.BuffTab);
        SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: _buffTab, hot: hov || dropHot, alpha: _bgAlpha, pressed: pressed);
        if (_buffTab || dropHot)
            SpellChrome.DrawBrackets(fg, x, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);
        float po = UiChrome.PressOffset(pressed);
        bool running = Buffs is { Running: true };
        ChromeCol col = running ? Ok : _buffTab ? Hi : hov ? Tx : Tx2;
        UiText.Draw(fg, small, label, x + 7f * _s + po, baseY + po, col, x1 - 4f * _s, _openAlpha);
        _hits.Add(new HitRect(HitKind.BuffTab, x, y0, x1, y0 + h));
    }

    /// <summary>Draw the tab's body from <paramref name="y0"/> down; true when a step row is hovered (its tooltip is up).</summary>
    private bool DrawBuffsTab(
        SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas text, GlyphAtlas small,
        List<SpellIconQuad> icons, float y0, float pad, float gap)
    {
        _knownScroll.SetRect(0f, 0f, 0f, 0f);
        _memScroll.SetRect(0f, 0f, 0f, 0f);
        AutoBuffState? m = Buffs;
        if (m == null)
        {
            _buffScroll.SetRect(0f, 0f, 0f, 0f);
            return false;
        }

        float xLeft = X + pad;
        float xRight = X + W - pad;
        float barH = ClassBarHPx * _s;
        float barBase = CenterBaseline(y0, barH, small);
        bool has = m.Active.Length > 0;

        // Row 1: sequence pills on the left; New, Run/Stop and Del on the right.
        float delW = UiText.Measure(small, "Del") + 10f * _s;
        float runW = MathF.Max(UiText.Measure(small, "Run"), UiText.Measure(small, "Stop")) + 16f * _s;
        float newW = UiText.Measure(small, "+ New") + 10f * _s;
        float delX0 = xRight - delW;
        float runX1 = delX0 - gap;
        float runX0 = runX1 - runW;
        float newX1 = runX0 - gap * 2f;
        float newX0 = newX1 - newW;
        DrawButton(skin, bg, fg, small, newX0, y0, newX1, y0 + barH, "+ New", HitKind.BuffNew);
        DrawButton(skin, bg, fg, small, runX0, y0, runX1, y0 + barH, m.Running ? "Stop" : "Run", HitKind.BuffRun,
            enabled: m.Running || m.Steps.Count > 0, forceWarn: m.Running);
        DrawButton(skin, bg, fg, small, delX0, y0, xRight, y0 + barH, "Del", HitKind.BuffDel, enabled: has, warn: true);

        float pillMaxX = newX0 - gap;
        if (has)
        {
            string keyLabel = _buffKeyCapture ? BuffKeyPrompt : BuffKeyLabel(m.ActiveKey);
            float keyX1 = newX0 - gap;
            float keyX0 = keyX1 - (UiText.Measure(small, keyLabel) + 10f * _s);
            DrawButton(skin, bg, fg, small, keyX0, y0, keyX1, y0 + barH, keyLabel, HitKind.BuffKey, forceWarn: _buffKeyCapture);
            pillMaxX = keyX0 - gap;
        }
        else
        {
            _buffKeyCapture = false;
        }
        float px = xLeft;
        for (int i = 0; i < m.Names.Count; i++)
        {
            string name = m.Names[i];
            float pw = UiText.Measure(small, name) + 14f * _s;
            if (px + pw > pillMaxX && i > 0) break;
            float px1 = MathF.Min(px + pw, pillMaxX);
            bool sel = string.Equals(name, m.Active, StringComparison.OrdinalIgnoreCase);
            bool hov = !HasOverlay && InRect(_mx, _my, px, y0, px1, y0 + barH);
            bool pressed = hov && IsPressed(HitKind.BuffSeq, index: i);
            SpellChrome.DrawTab(bg, skin, px, y0, px1, y0 + barH, active: sel, hot: hov, alpha: _bgAlpha, pressed: pressed);
            if (_buffDragActive && hov && !sel)
                Outline(fg, px, y0, px1, y0 + barH, Accent, 0.9f * _openAlpha);
            float po = UiChrome.PressOffset(pressed);
            UiText.Draw(fg, small, name, px + 7f * _s + po, barBase + po, sel ? Hi : hov ? Tx : Tx2, px1 - 4f * _s, _openAlpha);
            _hits.Add(new HitRect(HitKind.BuffSeq, px, y0, px1, y0 + barH, Index: i));
            px = px1 + gap;
        }
        if (m.Names.Count == 0)
            UiText.Draw(fg, small, "No buff sequences yet.", xLeft + 2f * _s, barBase, Tx3, pillMaxX, _openAlpha);

        // Row 2: the selected sequence's steps.
        float colY = y0 + barH + gap;
        float colW = xRight - xLeft;
        float colH = MathF.Max(40f * _s, (Y + H - pad) - colY);
        float hdrH = ColHdrHPx * _s;
        SpellChrome.DrawHeader(bg, skin, xLeft, colY, xRight, colY + hdrH, _bgAlpha);
        float hdrBase = CenterBaseline(colY, hdrH, small);
        string count = BuffCountLabels[Math.Min(m.Steps.Count, BuffCountLabels.Length - 1)];
        float countW = UiText.Measure(small, count);
        UiText.Draw(fg, small, count, xRight - countW - 6f * _s, hdrBase, m.Running ? Ok : Tx2, xRight - 4f * _s, _openAlpha);
        float titleX1 = xRight - countW - 12f * _s;
        {
            float addX0 = titleX1 - (UiText.Measure(small, BuffAddLabel) + 10f * _s);
            DrawButton(skin, bg, fg, small, addX0, colY + 2f * _s, titleX1, colY + hdrH - 2f * _s, BuffAddLabel, HitKind.BuffAdd);
            titleX1 = addX0 - 6f * _s;
        }
        UiText.Draw(fg, small, has ? m.Active : "Buff sequence", xLeft + 6f * _s, hdrBase, Tx, titleX1, _openAlpha);

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, xLeft, listY, xRight, listY + listH, _bgAlpha);
        _buffScroll.SetRect(xLeft, listY, colW, listH);
        _buffListRect = new ColRect(xLeft, listY, xRight, listY + listH);
        if (_buffDragFrom >= m.Steps.Count) CancelBuffDrag();

        if (m.Steps.Count == 0)
        {
            _buffScroll.ContentH = 0f;
            _buffScroll.Clamp();
            float ty = listY + 18f * _s;
            if (snap.Classes.Count > 0)
            {
                UiText.Draw(fg, small, "Drag a spell onto the Buffs tab, or right-click it and choose Add to Buff Sequence.",
                    xLeft + 8f * _s, ty, Tx3, xRight - 8f * _s, _openAlpha);
                ty += small.LineHeight;
            }
            UiText.Draw(fg, small, "Feats and spell-like abilities are added with the button above.",
                xLeft + 8f * _s, ty, Tx3, xRight - 8f * _s, _openAlpha);
            UiText.Draw(fg, small, "Run uses each step on yourself in order. Key gives this sequence its own hotkey.",
                xLeft + 8f * _s, ty + small.LineHeight, Tx3, xRight - 8f * _s, _openAlpha);
            return false;
        }

        float rowH = RowHPx * _s;
        float contentW = _buffScroll.Overflows ? colW - _buffScroll.Width - 2f * _s : colW - 2f * _s;
        float btnW = rowH - 6f * _s;
        float btnGap = 3f * _s;
        float curY = 2f * _s;
        bool hoveredAny = false;
        int runningStep = m.RunningStep;
        float clip0 = listY + 1f, clip1 = listY + listH - 1f;
        bool dragging = _buffDragActive;
        int dropSlot = 0;

        bg.ClipY(clip0, clip1);
        fg.ClipY(clip0, clip1);

        for (int i = 0; i < m.Steps.Count; i++)
        {
            CxBuffStep st = m.Steps[i];
            float ry0 = _buffScroll.ToScreen(curY);
            float ry1 = ry0 + rowH;
            curY += rowH + 1f * _s;
            if (dragging && _my > ry0 + rowH * 0.5f) dropSlot = i + 1;
            if (ry1 <= listY || ry0 >= listY + listH) continue;

            bool isSpell = st.Kind == CxBuffStep.KindSpell, isFeat = st.Kind == CxBuffStep.KindFeat;
            SpellInfo info = isSpell
                ? ResolveSpell(snap, st.SpellId)
                : BuffStepInfo?.Invoke(st) ?? (isFeat ? UnknownFeat : UnknownAbility);
            byte uses = isSpell
                ? snap.UsesLeftFor(st.SpellId, st.ClassIdx, st.DomainLevel, st.Meta, info.EffectiveMasterId, info.AllowedMeta)
                : BuffStepUses?.Invoke(st) ?? 0;

            float rx0 = xLeft + 1f;
            float rx1 = xLeft + contentW;
            float rmX1 = rx1 - 4f * _s;
            float rmX0 = rmX1 - btnW;
            float dnX1 = rmX0 - btnGap;
            float dnX0 = dnX1 - btnW;
            float upX1 = dnX0 - btnGap;
            float upX0 = upX1 - btnW;
            float usesX1 = upX0 - 6f * _s;
            float rowX1 = usesX1 - 30f * _s;

            bool hov = !HasOverlay && !Placing && !_buffScroll.Dragging && !dragging
                && InRect(_mx, _my, rx0, MathF.Max(ry0, listY), rowX1, MathF.Min(ry1, listY + listH));

            DrawSpellRow(
                info, rx0, ry0, rowX1, ry1, listY, listY + listH, hov,
                alpha: (dragging && i == _buffDragFrom ? 0.3f : uses > 0 ? 1f : 0.55f) * _openAlpha,
                metaTag: isFeat ? "Feat" : !isSpell ? "Ability" : st.Meta != 0 ? MetaMagicDef.ShortTag(st.Meta) : "",
                isDomain: st.DomainLevel != 0,
                pendingRest: false, excluded: false, recommended: false,
                bg: bg, fg: fg, text: text, small: small, icons: icons);
            if (dragging && i == _buffDragFrom)
            {
                _buffDragIcon = info.Icon;
                _buffDragMeta = st.Meta;
            }
            _hits.Add(new HitRect(HitKind.BuffRow, rx0, MathF.Max(ry0, listY), rowX1, MathF.Min(ry1, listY + listH), Index: i));
            if (i == runningStep)
                Outline(bg, rx0 + 1f, ry0, rowX1 - 1f, ry1, Ok, 0.9f * _openAlpha);

            string usesLabel = BuffUsesLabels[uses];
            float uw = UiText.Measure(small, usesLabel);
            UiText.Draw(fg, small, usesLabel, usesX1 - uw, CenterBaseline(ry0, rowH, small), uses > 0 ? Ok : Tx3, usesX1, _openAlpha);

            float by0 = ry0 + 3f * _s, by1 = ry1 - 3f * _s;
            DrawBuffRowButton(bg, fg, small, upX0, by0, upX1, by1, clip0, clip1, "^", HitKind.BuffUp, i, enabled: i > 0);
            DrawBuffRowButton(bg, fg, small, dnX0, by0, dnX1, by1, clip0, clip1, "v", HitKind.BuffDown, i, enabled: i < m.Steps.Count - 1);
            DrawBuffRowButton(bg, fg, small, rmX0, by0, rmX1, by1, clip0, clip1, "x", HitKind.BuffRemove, i, enabled: true, warn: true);

            // A feat has no spell description to show, so only spells and abilities get the spell tooltip.
            if (hov && !isFeat)
            {
                int level = isSpell && snap.TryFindKnownLevel(st.ClassIdx, st.SpellId, st.DomainLevel, out byte known) ? known : info.InnateLevel;
                HoverSpellTooltip(info, st.Meta, level, rx0, ry0, ry1);
                hoveredAny = true;
            }
        }

        // The gap a dragged step would drop into: a line between the rows it would land between.
        _buffDropSlot = dragging && _buffListRect.Contains(_mx, _my) ? dropSlot : -1;
        if (_buffDropSlot >= 0)
        {
            float gapY = _buffScroll.ToScreen(2f * _s + dropSlot * (rowH + 1f * _s)) - 1f * _s;
            Fill(fg, xLeft + 1f, gapY - 1f * _s, xLeft + contentW, gapY + 1f * _s, Accent, 0.95f * _openAlpha);
        }

        bg.ClearClip();
        fg.ClearClip();

        _buffScroll.ContentH = curY + 2f * _s;
        _buffScroll.Clamp();
        if (_buffScroll.Overflows && _openAlpha > 0.1f)
        {
            bool sbHot = _buffScroll.Dragging || (!HasOverlay && _buffScroll.OverBar(_mx, _my));
            _buffScroll.Draw(bg, C(sbHot ? Accent : Frame2), skin, sbHot, _bgAlpha);
        }
        return hoveredAny;
    }

    /// <summary>A flat per-row button, drawn on the clipped batches so a half-scrolled row never paints past the list.</summary>
    private void DrawBuffRowButton(
        VertexBatch bg, VertexBatch fg, GlyphAtlas small,
        float x0, float y0, float x1, float y1, float clipY0, float clipY1,
        string label, HitKind kind, int index, bool enabled, bool warn = false)
    {
        float hy0 = MathF.Max(y0, clipY0), hy1 = MathF.Min(y1, clipY1);
        bool visible = hy1 > hy0;
        bool hov = enabled && visible && !HasOverlay && !_buffScroll.Dragging && !_buffDragActive && InRect(_mx, _my, x0, hy0, x1, hy1);
        bool pressed = hov && IsPressed(kind, index);
        float a = (enabled ? 1f : 0.35f) * _openAlpha;
        Fill(bg, x0, y0, x1, y1, hov ? Selected : BadgeFrame, (pressed ? 0.95f : 0.7f) * a);
        Outline(bg, x0, y0, x1, y1, hov ? (warn ? Warn : Accent) : Frame, 0.8f * a);
        float po = UiChrome.PressOffset(pressed);
        float lw = UiText.Measure(small, label);
        ChromeCol col = !enabled ? Tx3 : hov ? (warn ? Warn : Hi) : Tx2;
        UiText.Draw(fg, small, label, x0 + (x1 - x0 - lw) * 0.5f + po, CenterBaseline(y0, y1 - y0, small) + po, col, x1, a);
        if (enabled && visible)
            _hits.Add(new HitRect(kind, x0, hy0, x1, hy1, Index: index));
    }

    /// <summary>Act on a Buffs-tab hit; false when <paramref name="h"/> is not one of the tab's.</summary>
    private bool HandleBuffHit(HitRect h, int button, float x, float y)
    {
        if (h.Kind < HitKind.BuffTab) return false;
        if (button != ButtonLeft) return true;
        if (h.Kind != HitKind.BuffKey) _buffKeyCapture = false;
        switch (h.Kind)
        {
            case HitKind.BuffRow:
                _buffDragArmed = true;
                _buffDragActive = false;
                _buffDragFrom = h.Index;
                _buffDragX = x;
                _buffDragY = y;
                break;
            case HitKind.BuffAdd:
                OnBuffAddMenu?.Invoke(h.X0, h.Y1);
                break;
            case HitKind.BuffKey:
                _buffKeyCapture = !_buffKeyCapture;
                OnSound?.Invoke(SpellSounds.Button);
                break;
            case HitKind.BuffTab:
                if (!_buffTab)
                {
                    ShowBuffTab(true);
                    OnSound?.Invoke(SpellSounds.Button);
                }
                break;
            case HitKind.BuffSeq:
                if (Buffs != null && (uint)h.Index < (uint)Buffs.Names.Count)
                {
                    _buffScroll.Reset();
                    OnBuffSelect?.Invoke(Buffs.Names[h.Index]);
                }
                break;
            case HitKind.BuffNew:
                OpenNewLoadoutModal();
                _modalForBuff = true;
                break;
            case HitKind.BuffRun:
                OnBuffRunToggle?.Invoke();
                break;
            case HitKind.BuffDel:
                OnBuffDelete?.Invoke();
                break;
            case HitKind.BuffUp:
                OnBuffMove?.Invoke(h.Index, -1);
                break;
            case HitKind.BuffDown:
                OnBuffMove?.Invoke(h.Index, 1);
                break;
            case HitKind.BuffRemove:
                OnBuffRemove?.Invoke(h.Index);
                break;
        }
        return true;
    }
}
