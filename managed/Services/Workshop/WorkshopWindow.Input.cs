using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    public bool Contains(float mx, float my)
        => Open && ((mx >= X && mx < X + W && my >= Y && my < Y + H) || ProfileDrop.Contains(mx, my) || ConflictDrop.Contains(mx, my));

    private static bool In(float mx, float my, float x0, float x1, float y0, float y1)
        => mx >= x0 && mx < x1 && my >= y0 && my < y1;

    private bool ResetArmedNow => _resetArmed && Clock() - _resetArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private bool ClearPinsArmedNow => _clearPinsArmed && Clock() - _clearPinsArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private bool ProfileDeleteArmedNow => _profileDeleteArmed && Clock() - _profileDeleteArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private string ClearPinsBannerCaption() => ClearPinsArmedNow ? "Confirm Clear?" : "Reset All Pins";

    private bool CopiedShownNow(string tag)
        => _copiedTag == tag && Clock() - _copiedAt < (long)(CopiedSec * System.Diagnostics.Stopwatch.Frequency);

    private void FlashCopied(string tag)
    {
        _copiedTag = tag;
        _copiedAt = Clock();
    }

    // ---- mouse / pointer input ----

    /// <summary>Closes every text field the way a press on the header does: typed text is kept, a rename is dropped.</summary>
    private void BlurTextFields()
    {
        _searchFocused = false;
        CancelRename();
        _creatingProfile = false;
        _creatingSep = false;
        _linkPathFocused = false;
        _settingsPathFocused = false;
    }

    /// <summary>Whether a press at the point would move the window, as <see cref="MouseDown"/> decides it: the header
    /// strip, off the close button and the view tabs (the frame's <see cref="WindowFrame.MoveHandle"/>).</summary>
    private bool HeaderMoveAt(float mx, float my)
    {
        if (!In(mx, my, X, X + W, Y, Y + HeaderH)) return false;
        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        if (In(mx, my, cx0, cx1, cy0, cy1)) return false;
        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (In(mx, my, tx0, tx1, ty0, ty1)) return false;
        }
        return true;
    }

    public bool MouseDown(float mx, float my, int clicks = 1)
    {
        if (!Open) return false;
        _lastMx = mx;
        _lastMy = my;
        Tip.Cut();
        _frame.Cancel();
        CancelDrag();
        InactiveCol.MouseUp();
        ActiveCol.MouseUp();
        InspectorCol.MouseUp();
        FullCol.MouseUp();

        if (ProfileDrop.Open)
        {
            ProfileDrop.MouseDown(mx, my, out int picked);
            if (picked >= 0 && picked < ProfileDrop.Choices.Length)
            {
                UiSound.PlaySelect();
                string chosen = ProfileDrop.Choices[picked];
                if (!string.Equals(chosen, _snap.ActiveProfile, StringComparison.Ordinal))
                {
                    OnSelectProfile?.Invoke(chosen);
                    Relayout();
                }
            }
            _pressed = true;
            return true;
        }

        if (ConflictDrop.Open)
        {
            var ctx = ConflictDrop.Tag as ConflictDropContext;
            ConflictDrop.MouseDown(mx, my, out int picked);
            if (ctx != null && picked >= 0 && picked < ctx.Targets.Length)
            {
                UiSound.PlaySelect();
                string target = ctx.Targets[picked];
                if (string.IsNullOrEmpty(target))
                    OnClearFilePin?.Invoke(ctx.Tier, ctx.BucketLabel, ctx.Filename);
                else
                    OnSetFilePin?.Invoke(ctx.Tier, ctx.BucketLabel, ctx.Filename, target);
                Relayout();
            }
            _pressed = true;
            return true;
        }

        if (!Contains(mx, my))
        {
            Close();
            _pressed = true;
            return true;
        }
        _pressed = true;

        FooterButtonRect(1, out float rx0, out float rx1, out float ry0, out float ry1);
        if (!In(mx, my, rx0, rx1, ry0, ry1)) _resetArmed = false;

        if (View == ManagerView.ModManager)
        {
            ProfileBtnRect(2, out float pdx0, out float pdx1, out float pdy0, out float pdy1);
            if (!In(mx, my, pdx0, pdx1, pdy0, pdy1)) _profileDeleteArmed = false;
        }
        else
        {
            _profileDeleteArmed = false;
        }

        if (View == ManagerView.AllOverlaps && !string.IsNullOrEmpty(_pinBannerText))
        {
            PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
            if (!In(mx, my, brx0, brx1, bry0, bry1)) _clearPinsArmed = false;
        }
        else
        {
            _clearPinsArmed = false;
        }

        if (View == ManagerView.Settings)
        {
            SettingsResetRect(out float rsx0, out float rsx1, out float rsy0, out float rsy1);
            if (!In(mx, my, rsx0, rsx1, rsy0, rsy1)) _settingsResetArmed = false;
        }
        else
        {
            _settingsResetArmed = false;
        }

        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        if (In(mx, my, cx0, cx1, cy0, cy1)) { Close(); _pressed = true; return true; }

        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (In(mx, my, tx0, tx1, ty0, ty1))
            {
                _searchFocused = false;
                _creatingProfile = false;
                _creatingSep = false;
                _linkPathFocused = false;
                _settingsPathFocused = false;
                SetView((ManagerView)i);
                return true;
            }
        }

        if (my < Y + HeaderH)
        {
            BlurTextFields();
            _frame.Grab(mx, my, 0);
            return true;
        }

        if (my < ToolbarBottom())
        {
            CancelRename();
            _linkPathFocused = false;
            _settingsPathFocused = false;
            _creatingSep = false;
            if (View == ManagerView.Settings || View == ManagerView.DevHotReload || View == ManagerView.StatusAndPaths)
            {
                _searchFocused = false;
                _creatingProfile = false;
                _newProfileName = "";
                return true;
            }
            if (my < Y + HeaderH + ToolbarH)
            {
                _creatingProfile = false;
                _newProfileName = "";
                if (View == ManagerView.ModManager)
                {
                    for (int t = 0; t < 2; t++)
                    {
                        TierSegmentRect(t, out float tx0, out float tx1, out float ty0, out float ty1);
                        if (In(mx, my, tx0, tx1, ty0, ty1))
                        {
                            _searchFocused = false;
                            SetTier((byte)t);
                            return true;
                        }
                    }
                }

                SearchBoxRect(out float sx0, out float sx1, out float sy0, out float sy1);
                if (sx1 - sx0 > 0.8f * Em && In(mx, my, sx0, sx1, sy0, sy1))
                {
                    if (!string.IsNullOrEmpty(ActiveSearch))
                    {
                        SearchClearRect(out float clx0, out float clx1, out float cly0, out float cly1);
                        if (In(mx, my, clx0, clx1, cly0, cly1))
                        {
                            ActiveSearch = "";
                            RebuildView();
                        }
                    }
                    _searchFocused = true;
                    return true;
                }
                _searchFocused = false;

                if (View == ManagerView.AllOverlaps)
                {
                    for (int f = 0; f < OverlapFilterLabels.Length; f++)
                    {
                        OverlapFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                        if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1))
                        {
                            UiSound.PlaySelect();
                            _overlapFilter = (byte)f;
                            RebuildView();
                            return true;
                        }
                    }
                    return true;
                }

                Knob prioKnob = _activeTier == 1 ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority;
                for (int p = 0; p < 2; p++)
                {
                    PrioritySegmentRect(p, out float px0, out float px1, out float py0, out float py1);
                    if (In(mx, my, px0, px1, py0, py1))
                    {
                        if (!KnobEditable(prioKnob)) return true;
                        UiSound.PlayButton();
                        if (_activeTier == 1)
                        {
                            if (_snap.DevPriorityMode != p)
                            {
                                OnSetDevPriority?.Invoke(p);
                                Relayout();
                            }
                        }
                        else if (_snap.PriorityMode != p)
                        {
                            OnSetPriority?.Invoke(p);
                            Relayout();
                        }
                        return true;
                    }
                }
                return true;
            }

            _searchFocused = false;
            return HandleSubToolbarDown(mx, my);
        }

        if (my < BodyTop())
        {
            CancelRename();
            ClearTextFocus();
            return true;
        }

        _searchFocused = false;
        _creatingProfile = false;
        _newProfileName = "";
        _linkPathFocused = false;
        _settingsPathFocused = false;

        if (my >= BodyBottom())
        {
            CancelRename();
            _creatingSep = false;
            for (int i = 0; i < FooterLabels.Length; i++)
            {
                FooterButtonRect(i, out float fx0, out float fx1, out float fy0, out float fy1);
                if (In(mx, my, fx0, fx1, fy0, fy1))
                {
                    HandleFooterButton(i);
                    return true;
                }
            }
            return true;
        }

        if (View == ManagerView.ModManager)
        {
            if (InactiveCol.MouseDown(mx, my) || ActiveCol.MouseDown(mx, my) || InspectorCol.MouseDown(mx, my))
                return true;
            return HandleModManagerDown(mx, my, clicks);
        }

        _creatingSep = false;
        if (View == ManagerView.DevHotReload)
        {
            HandleDevTabDown(mx, my);
            return true;
        }

        if (View == ManagerView.Settings)
        {
            HandleSettingsTabDown(mx, my);
            return true;
        }

        if (FullCol.MouseDown(mx, my)) return true;
        HandleFullViewDown(mx, my, clicks);
        return true;
    }

    private bool HandleSubToolbarDown(float mx, float my)
    {
        for (int slot = 0; slot < 5; slot++)
        {
            ProfileBtnRect(slot, out float x0, out float x1, out float y0, out float y1);
            if (!In(mx, my, x0, x1, y0, y1)) continue;
            switch (slot)
            {
                case 0:
                    if (_creatingProfile) return true;
                    UiSound.PlayButton();
                    string[] choices = _snap.Profiles.Length > 0 ? _snap.Profiles : DefaultProfileChoices;
                    int cur = Array.IndexOf(choices, _snap.ActiveProfile);
                    if (cur < 0) cur = 0;
                    float dropW = x1 - x0;
                    if (Small != null)
                    {
                        for (int i = 0; i < choices.Length; i++)
                            dropW = MathF.Max(dropW, UiText.Measure(Small, choices[i]) + 1.8f * Em);
                    }
                    dropW = Math.Clamp(dropW, x1 - x0, MathF.Max(x1 - x0, MathF.Min(18f * Em, X + W - Pad - x0)));
                    ProfileDrop.OpenAt(choices, cur, null, x0, y0, y1, dropW, 1.55f * Em, VpH - Pad);
                    return true;
                case 1:
                    UiSound.PlayButton();
                    if (_creatingProfile)
                    {
                        string name = _newProfileName.Trim();
                        if (string.IsNullOrEmpty(name))
                        {
                            HudToast.Push("Profile Name Required", "Enter a profile name first", ToastKind.Warn);
                            return true;
                        }
                        if (OnCreateProfile?.Invoke(name, true) ?? false)
                        {
                            _creatingProfile = false;
                            _newProfileName = "";
                            Relayout();
                        }
                    }
                    else
                    {
                        ProfileDrop.Close();
                        _creatingProfile = true;
                        _newProfileName = "";
                        CancelRename();
                    }
                    return true;
                case 2:
                    _creatingProfile = false;
                    _newProfileName = "";
                    if (_snap.Profiles.Length > 1 && _snap.ActiveProfile != "default")
                    {
                        UiSound.PlayButton();
                        if (ProfileDeleteArmedNow)
                        {
                            _profileDeleteArmed = false;
                            OnDeleteProfile?.Invoke(_snap.ActiveProfile);
                            Relayout();
                        }
                        else
                        {
                            _profileDeleteArmed = true;
                            _profileDeleteArmedAt = Clock();
                        }
                    }
                    return true;
                case 3:
                    UiSound.PlayButton();
                    _creatingProfile = false;
                    _newProfileName = "";
                    string code = OnExportProfile?.Invoke() ?? "";
                    if (!string.IsNullOrEmpty(code))
                    {
                        OnCopyText?.Invoke(code);
                        FlashCopied("profile_export");
                    }
                    return true;
                case 4:
                    UiSound.PlayButton();
                    _creatingProfile = false;
                    _newProfileName = "";
                    string clip = (OnReadClipboard?.Invoke() ?? "").Trim();
                    if (!string.IsNullOrEmpty(clip) && (OnImportProfile?.Invoke(clip) ?? false))
                    {
                        FlashCopied("profile_import");
                        Relayout();
                    }
                    return true;
            }
        }

        _creatingProfile = false;
        _newProfileName = "";
        for (int f = 0; f < SourceFilterLabels.Length; f++)
        {
            SourceFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
            if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1))
            {
                if (f == 4 && _activeTier != 1)
                {
                    SetTier(1);
                    _sourceFilter = 4;
                    RebuildView();
                    return true;
                }
                if (f is 1 or 2 or 3 && _activeTier != 0)
                {
                    SetTier(0);
                    _sourceFilter = (byte)f;
                    RebuildView();
                    return true;
                }
                UiSound.PlaySelect();
                _sourceFilter = (byte)f;
                RebuildView();
                return true;
            }
        }

        AutoSortBtnRect(out float as0, out float as1, out float asy0, out float asy1);
        if (In(mx, my, as0, as1, asy0, asy1))
        {
            UiSound.PlayButton();
            OnAutoSortTier?.Invoke(_activeTier);
            Relayout();
            return true;
        }

        DevMasterBtnRect(out float dm0, out float dm1, out float dmy0, out float dmy1);
        if (In(mx, my, dm0, dm1, dmy0, dmy1))
        {
            UiSound.PlayCheck();
            OnSetDevMasterOff?.Invoke(!_snap.DevMasterOff);
            Relayout();
            return true;
        }

        return true;
    }

    private bool HandleModManagerDown(float mx, float my, int clicks)
    {
        if (_creatingSep)
        {
            SepCreateInputRect(out float six0, out float six1, out float siy0, out float siy1);
            if (In(mx, my, six0, six1, siy0, siy1)) return true;
            for (int c = 0; c < SepAccentRgb.Length; c++)
            {
                SepCreateColorRect(c, out float cx0, out float cx1, out float cy0, out float cy1);
                if (In(mx, my, cx0, cx1, cy0, cy1)) { _newSepColor = (byte)c; return true; }
            }
            SepCreateCommitRect(out float ad0, out float ad1, out float ady0, out float ady1);
            if (In(mx, my, ad0, ad1, ady0, ady1)) { CommitAddSeparator(); return true; }
            SepCreateCancelRect(out float cn0, out float cn1, out float cny0, out float cny1);
            if (In(mx, my, cn0, cn1, cny0, cny1)) { _creatingSep = false; _newSepName = ""; return true; }
            _creatingSep = false;
            _newSepName = "";
            PaneBounds(1, out float ax0Hdr, out float ax1Hdr);
            float bodyY = BodyTop();
            if (mx >= ax0Hdr && mx < ax1Hdr && my >= bodyY && my < bodyY + PaneHeadH)
                return true;
        }

        PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
        if (In(mx, my, spx0, spx1, spy0, spy1))
        {
            UiSound.PlayButton();
            CancelRename();
            _creatingSep = true;
            _newSepName = "";
            _newSepColor = 0;
            _searchFocused = false;
            _creatingProfile = false;
            return true;
        }

        PaneToggleAllRect(false, out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1))
        {
            UiSound.PlayCheck();
            CancelRename();
            OnSetTierAllEnabled?.Invoke(_activeTier, true);
            Relayout();
            return true;
        }
        PaneToggleAllRect(true, out float ax0, out float ax1, out float ay0, out float ay1);
        if (In(mx, my, ax0, ax1, ay0, ay1))
        {
            UiSound.PlayCheck();
            CancelRename();
            OnSetTierAllEnabled?.Invoke(_activeTier, false);
            Relayout();
            return true;
        }

        int inIdx = RowIndexAt(InactiveCol, _inactiveRows.Count, mx, my);
        if (inIdx >= 0)
        {
            ModRowVm row = _inactiveRows[inIdx];
            if (row.Source != 2)
            {
                InlineInactiveAddRect(inIdx, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    UiSound.PlayCheck();
                    SelectMod(row.Uid, scrollIntoView: false);
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, true);
                    Relayout();
                    return true;
                }
                if (clicks >= 2)
                {
                    UiSound.PlayCheck();
                    SelectMod(row.Uid, scrollIntoView: false);
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, true);
                    Relayout();
                    return true;
                }
                _pressModUid = row.Uid;
                _pressFromActive = false;
                _pressX = mx;
                _pressY = my;
            }
            SelectMod(row.Uid, scrollIntoView: false);
            return true;
        }

        int actIdx = RowIndexAt(ActiveCol, _activeRows.Count, mx, my);
        if (actIdx >= 0)
        {
            ModRowVm row = _activeRows[actIdx];
            for (int b = 0; b < 3; b++)
            {
                InlineActiveBtnRect(actIdx, b, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    SelectMod(row.Uid, scrollIntoView: false);
                    if (b == 0)
                    {
                        int target = ComputeVisualStepSlot(row.Uid, -1);
                        if (target >= 0) { UiSound.PlayButton(); OnActivateModUidAt?.Invoke(_activeTier, row.Uid, target); }
                    }
                    else if (b == 1)
                    {
                        int target = ComputeVisualStepSlot(row.Uid, 1);
                        if (target >= 0) { UiSound.PlayButton(); OnActivateModUidAt?.Invoke(_activeTier, row.Uid, target); }
                    }
                    else if (b == 2)
                    {
                        UiSound.PlayCheck();
                        if (row.IsSeparator) OnRemoveSeparator?.Invoke(_activeTier, row.Uid);
                        else OnToggleModUid?.Invoke(_activeTier, row.Uid, false);
                    }
                    Relayout();
                    return true;
                }
            }
            if (clicks >= 2)
            {
                UiSound.PlayCheck();
                SelectMod(row.Uid, scrollIntoView: false);
                if (row.IsSeparator)
                    OnSetSeparatorCollapsed?.Invoke(_activeTier, row.Uid, !row.SepCollapsed);
                else
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, false);
                Relayout();
                return true;
            }
            _pressModUid = row.Uid;
            _pressFromActive = true;
            _pressX = mx;
            _pressY = my;
            SelectMod(row.Uid, scrollIntoView: false);
            return true;
        }

        if (_inspector.Exists)
        {
            for (int i = 0; i < 8; i++)
            {
                InspButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    HandleInspectorButton(i);
                    return true;
                }
            }

            if (_renaming)
            {
                InspRenameBoxRect(out float rx0, out float rx1, out float ry0, out float ry1);
                if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && In(mx, my, rx0, rx1, ry0, ry1))
                    return true;
                CancelRename();
                return true;
            }

            if (_inspector.IsSeparator && InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my))
            {
                for (int c = 0; c < SepAccentRgb.Length; c++)
                {
                    InspSepSwatchRect(c, out float swx0, out float swx1, out float swy0, out float swy1);
                    if (In(mx, my, swx0, swx1, swy0, swy1))
                    {
                        OnSetSeparatorColor?.Invoke(_inspector.Tier, _inspector.Uid, (byte)c);
                        Relayout();
                        return true;
                    }
                }
            }

            if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && _inspector.Overlaps.Length > 0)
            {
                float rel = InspectorCol.ToContent(my) - _inspectorOverlapsY0;
                int oIdx = rel >= 0f ? (int)MathF.Floor(rel / _inspectorOverlapsRowH) : -1;
                if (oIdx >= 0 && oIdx < _inspector.Overlaps.Length)
                {
                    InspectorOverlapVm ov = _inspector.Overlaps[oIdx];
                    if (!string.IsNullOrEmpty(ov.Filename))
                    {
                        InspOverlapControlsRect(oIdx, ov.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float cy0, out float cy1);
                        if (ov.IsPinned && In(mx, my, rstX0, rstX1, cy0, cy1))
                        {
                            OnClearFilePin?.Invoke(ov.Tier, ov.BucketLabel, ov.Filename);
                            Relayout();
                            return true;
                        }
                        if (In(mx, my, pickX0, pickX1, cy0, cy1))
                        {
                            OpenConflictDropdown(
                                ov.Tier, ov.BucketLabel, ov.Filename,
                                ov.IsPinned, ov.PinnedTarget, ov.LocalParticipates,
                                ov.CandidateUids, ov.WinnerUid, ov.WinnerIsLocal,
                                pickX0, cy0, cy1, pickX1 - pickX0);
                            return true;
                        }
                    }
                    if (!string.IsNullOrEmpty(ov.JumpUid))
                        JumpToMod(_inspector.IsSeparator ? _activeTier : ov.Tier, ov.JumpUid);
                }
                return true;
            }
        }

        return true;
    }

    private void HandleFullViewDown(float mx, float my, int clicks)
    {
        if (!FullCol.Contains(mx, my) || FullCol.OverBar(mx, my)) return;
        if (View == ManagerView.AllOverlaps)
        {
            if (!string.IsNullOrEmpty(_pinBannerText))
            {
                PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
                if (In(mx, my, brx0, brx1, bry0, bry1))
                {
                    if (ClearPinsArmedNow)
                    {
                        _clearPinsArmed = false;
                        OnClearAllFilePins?.Invoke();
                        Relayout();
                    }
                    else
                    {
                        _clearPinsArmed = true;
                        _clearPinsArmedAt = Clock();
                    }
                    return;
                }
            }
            float cy = FullCol.ToContent(my) - OverlapListY0Offset();
            int idx = cy >= 0f ? (int)MathF.Floor(cy / OverlapRowH) : -1;
            if (idx >= 0 && idx < _overlapRows.Count)
            {
                OverlapRowVm row = _overlapRows[idx];
                OverlapControlsRect(idx, row.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float cy0, out float cy1);
                if (row.IsPinned && In(mx, my, rstX0, rstX1, cy0, cy1))
                {
                    OnClearFilePin?.Invoke(row.Tier, row.BucketLabel, row.Filename);
                    Relayout();
                    return;
                }
                if (In(mx, my, pickX0, pickX1, cy0, cy1))
                {
                    OpenConflictDropdown(
                        row.Tier, row.BucketLabel, row.Filename,
                        row.IsPinned, row.PinnedTarget, row.LocalParticipates,
                        row.CandidateUids, row.WinnerUid, row.WinnerIsLocal,
                        pickX0, cy0, cy1, pickX1 - pickX0);
                    return;
                }
                if (!row.IsUnmatchedPin && !row.WinnerIsLocal && !string.IsNullOrEmpty(row.WinnerUid))
                {
                    if (clicks >= 2)
                    {
                        JumpToMod(row.Tier, row.WinnerUid);
                    }
                    else
                    {
                        if (row.Tier != _activeTier)
                            SetTier(row.Tier);
                        SelectMod(row.WinnerUid, scrollIntoView: false);
                    }
                }
            }
        }
        else if (View == ManagerView.StatusAndPaths)
        {
            float rowH = 2.6f * Em;
            float relY = FullCol.ToContent(my) - 0.3f * Em;
            int rawIdx = relY >= 0f ? (int)MathF.Floor(relY / rowH) : -1;
            if (rawIdx >= 0 && rawIdx < _statusRows.Count)
            {
                StatusRowVm row = _statusRows[rawIdx];
                if (!string.IsNullOrEmpty(row.CopyPayload))
                {
                    OnCopyText?.Invoke(row.CopyPayload);
                    FlashCopied(row.CopyKey);
                }
            }
        }
    }

    private void OpenConflictDropdown(
        byte tier,
        string bucket,
        string filename,
        bool isPinned,
        string pinnedTarget,
        bool localParticipates,
        string[] candidateUids,
        string fallbackWinnerUid,
        bool fallbackWinnerLocal,
        float anchorX,
        float anchorTop,
        float anchorBottom,
        float minW)
    {
        var labels = new System.Collections.Generic.List<string>(8) { "Auto (load order)" };
        var targets = new System.Collections.Generic.List<string>(8) { "" };
        var seen = new System.Collections.Generic.HashSet<string>(StringComparer.Ordinal);

        string localLabel = $"{LocalRootLabel(tier, bucket)} (local root)";
        if (localParticipates || fallbackWinnerLocal)
        {
            if (seen.Add(WorkshopConflictEntry.LocalPinTarget))
            {
                labels.Add(localLabel);
                targets.Add(WorkshopConflictEntry.LocalPinTarget);
            }
        }

        void AddCandidateUid(string uid)
        {
            if (string.IsNullOrEmpty(uid) || !seen.Add(uid)) return;
            labels.Add(FindModTitle(uid));
            targets.Add(uid);
        }

        if (candidateUids.Length > 0)
        {
            foreach (string uid in candidateUids)
                AddCandidateUid(uid);
        }
        else
        {
            if (!fallbackWinnerLocal) AddCandidateUid(fallbackWinnerUid);
            foreach (WorkshopConflictEntry c in _snap.Conflicts)
            {
                if (c.Tier != tier || c.BucketLabel != bucket || !string.Equals(c.Filename, filename, StringComparison.OrdinalIgnoreCase))
                    continue;
                if (!c.WinnerIsLocal) AddCandidateUid(c.WinnerUid);
                foreach (string suid in c.ShadowedUids)
                    AddCandidateUid(suid);
                break;
            }
        }

        if (isPinned && !string.IsNullOrEmpty(pinnedTarget) && !seen.Contains(pinnedTarget))
        {
            string missingLbl = string.Equals(pinnedTarget, WorkshopConflictEntry.LocalPinTarget, StringComparison.Ordinal)
                ? $"{localLabel} (missing/inactive)"
                : $"{FindModTitle(pinnedTarget)} (missing/inactive)";
            labels.Add(missingLbl);
            targets.Add(pinnedTarget);
        }

        int selectedIdx = 0;
        if (isPinned && !string.IsNullOrEmpty(pinnedTarget))
        {
            for (int i = 1; i < targets.Count; i++)
            {
                if (string.Equals(targets[i], pinnedTarget, StringComparison.Ordinal))
                {
                    selectedIdx = i;
                    break;
                }
            }
        }

        float dropW = minW;
        if (Small != null)
        {
            foreach (string lbl in labels)
                dropW = MathF.Max(dropW, UiText.Measure(Small, lbl) + 1.8f * Em);
        }
        dropW = MathF.Min(dropW, MathF.Max(minW, MathF.Min(W - 2f * Pad, 26f * Em)));
        float dropX = MathF.Min(anchorX, MathF.Max(X + Pad, X + W - Pad - dropW));

        ProfileDrop.Close();
        ConflictDrop.OpenAt(
            labels.ToArray(),
            selectedIdx,
            new ConflictDropContext { Tier = tier, BucketLabel = bucket, Filename = filename, Targets = targets.ToArray() },
            dropX,
            anchorTop,
            anchorBottom,
            dropW,
            1.55f * Em,
            VpH - Pad);
    }

    private void CommitAddSeparator()
    {
        string title = _newSepName.Trim();
        byte color = _newSepColor;
        _creatingSep = false;
        _newSepName = "";
        OnAddSeparator?.Invoke(_activeTier, string.IsNullOrEmpty(title) ? "Section" : title, color);
        Relayout();
    }

    private void MoveInspectorOrderSlot(byte tier, string uid, int slot)
    {
        if (!_inspector.Enabled || _inspector.RawActiveSlot < 0) return;
        bool canDn = CanStepDown(_inspector.RawActiveSlot, _inspector.IsSeparator, _inspector.SepCollapsed, _inspector.SectionModCount);
        int target = slot switch
        {
            1 => _inspector.RawActiveSlot > 0 ? 0 : -1,
            2 => ComputeVisualStepSlot(uid, -1),
            3 => ComputeVisualStepSlot(uid, 1),
            4 => canDn ? Math.Max(0, _inspector.RawActiveTotal - 1) : -1,
            _ => -1,
        };
        if (target < 0) return;
        OnActivateModUidAt?.Invoke(tier, uid, target);
        Relayout();
        ScrollToActiveMod(uid);
    }

    private void BeginInspectorRename()
    {
        _renaming = !_renaming;
        if (_renaming)
        {
            _renameText = _inspector.DisplayTitle;
            InspectorCol.Offset = 0f;
        }
        else
        {
            _renameText = "";
        }
        RebuildView();
    }

    private void HandleInspectorButton(int slot)
    {
        if (!_inspector.Exists) return;
        string uid = _inspector.Uid;
        byte tier = _inspector.Tier;
        if (slot >= 1 && slot <= 4)
        {
            UiSound.PlayButton();
            MoveInspectorOrderSlot(tier, uid, slot);
            return;
        }
        if (_inspector.IsSeparator)
        {
            switch (slot)
            {
                case 0:
                    UiSound.PlayCheck();
                    OnSetSeparatorCollapsed?.Invoke(tier, uid, !_inspector.SepCollapsed);
                    Relayout();
                    break;
                case 5:
                    UiSound.PlayButton();
                    BeginInspectorRename();
                    break;
                case 6:
                    if (_inspector.SectionModCount > 0)
                    {
                        UiSound.PlayButton();
                        OnDisableModsBatch?.Invoke(tier, _inspector.SectionModUids);
                        Relayout();
                    }
                    break;
                case 7:
                    UiSound.PlayButton();
                    OnRemoveSeparator?.Invoke(tier, uid);
                    Relayout();
                    break;
            }
            return;
        }
        switch (slot)
        {
            case 0:
                if (_inspector.Source != 2)
                {
                    UiSound.PlayCheck();
                    OnToggleModUid?.Invoke(tier, uid, !_inspector.Enabled);
                    Relayout();
                }
                break;
            case 5:
                UiSound.PlayButton();
                BeginInspectorRename();
                break;
            case 6:
                if (_inspector.SteamId > 0)
                {
                    UiSound.PlayButton();
                    OnCopyText?.Invoke(_inspector.UrlText);
                    FlashCopied("url");
                }
                else if (_inspector.CanCreateManifest && (OnCreateManifest?.Invoke(uid) ?? false))
                {
                    UiSound.PlayButton();
                    FlashCopied("manifest");
                    Relayout();
                }
                break;
            case 7:
                if (!string.IsNullOrEmpty(_inspector.PathText))
                {
                    UiSound.PlayButton();
                    OnCopyText?.Invoke(_inspector.PathText);
                    FlashCopied("path");
                }
                break;
        }
    }

    private void HandleFooterButton(int slot)
    {
        switch (slot)
        {
            case 0:
                if (!_lastFetchInFlight)
                {
                    UiSound.PlayButton();
                    OnFetchMetadata?.Invoke();
                    Relayout();
                }
                break;
            case 1:
                UiSound.PlayButton();
                if (!ResetArmedNow)
                {
                    _resetArmed = true;
                    _resetArmedAt = Clock();
                }
                else
                {
                    _resetArmed = false;
                    OnResetTierOrder?.Invoke(_activeTier);
                    Relayout();
                }
                break;
            case 2:
                UiSound.PlayButton();
                OnCopyText?.Invoke(ReportProvider?.Invoke() ?? "");
                FlashCopied("report");
                break;
            case 3:
                UiSound.PlayButton();
                OnRefresh?.Invoke();
                Relayout();
                break;
        }
    }

    public bool MouseMove(float mx, float my)
    {
        _lastMx = mx;
        _lastMy = my;
        if (!Open) return false;

        if (ProfileDrop.Open)
        {
            ProfileDrop.MouseMove(mx, my);
            return true;
        }
        if (ConflictDrop.Open)
        {
            ConflictDrop.MouseMove(mx, my);
            return true;
        }

        if (_frame.Motion(mx, my))
            return true;

        if (InactiveCol.MouseMove(mx, my) || ActiveCol.MouseMove(mx, my) || InspectorCol.MouseMove(mx, my) || FullCol.MouseMove(mx, my))
            return true;

        if (!string.IsNullOrEmpty(_pressModUid) && !_dragging)
        {
            float dx = mx - _pressX, dy = my - _pressY;
            if (dx * dx + dy * dy >= DragSlop * DragSlop)
            {
                _dragging = true;
                _dragModUid = _pressModUid;
                _dragFromActive = _pressFromActive;
                _dragIsSeparator = FindIsSeparator(_dragModUid);
                _dragTitle = FindModTitle(_dragModUid);
                Tip.Cut();
            }
        }

        if (_dragging)
        {
            UpdateDragTarget(mx, my);
            return true;
        }

        UpdateHover(mx, my);
        return Contains(mx, my);
    }

    private void UpdateDragTarget(float mx, float my)
    {
        _dropOnActive = ActiveCol.Contains(mx, my);
        _dropOnInactive = InactiveCol.Contains(mx, my);
        if (_dropOnActive)
        {
            float edge = 1.4f * Em;
            if (my < ActiveCol.Y + edge) ActiveCol.ScrollBy(-0.55f * Em);
            else if (my > ActiveCol.Y + ActiveCol.H - edge) ActiveCol.ScrollBy(0.55f * Em);

            float cy = ActiveCol.ToContent(my) - 0.2f * Em;
            int slot = (int)MathF.Round(cy / RowH);
            _dropVisualSlot = Math.Clamp(slot, 0, _activeRows.Count);
        }
    }

    public bool MouseUp()
    {
        bool dropUp = ProfileDrop.MouseUp() | ConflictDrop.MouseUp();
        bool consumed = _pressed || dropUp;
        _pressed = false;
        _frame.Release();
        InactiveCol.MouseUp();
        ActiveCol.MouseUp();
        InspectorCol.MouseUp();
        FullCol.MouseUp();

        if (_dragging)
        {
            string dragUid = _dragModUid;
            bool fromActive = _dragFromActive;
            bool dropActive = _dropOnActive;
            bool dropInactive = _dropOnInactive;
            bool dragIsSep = _dragIsSeparator;
            int visualSlot = _dropVisualSlot;

            _dragging = false;
            _dragModUid = "";
            _dragIsSeparator = false;
            _pressModUid = "";
            _dropOnActive = false;
            _dropOnInactive = false;

            if (dropActive)
            {
                int srcVisIdx = fromActive ? FindActiveRowIndex(dragUid) : -1;
                if (srcVisIdx >= 0 && (visualSlot == srcVisIdx || visualSlot == srcVisIdx + 1))
                    return true;
                int rawSlot = ResolveUnfilteredActiveSlot(visualSlot);
                int targetSlot = ComputePostRemovalTargetSlot(dragUid, fromActive, rawSlot);
                if (targetSlot >= 0)
                {
                    OnActivateModUidAt?.Invoke(_activeTier, dragUid, targetSlot);
                    _selectedUid = dragUid;
                    Relayout();
                }
            }
            else if (dropInactive && fromActive && !dragIsSep)
            {
                OnToggleModUid?.Invoke(_activeTier, dragUid, false);
                _selectedUid = dragUid;
                Relayout();
            }
            return true;
        }

        _pressModUid = "";
        return consumed;
    }

    private int ResolveUnfilteredActiveSlot(int visualSlot)
    {
        if (_activeRows.Count == 0) return _unfilteredActiveCount;
        if (visualSlot <= 0) return _activeRows[0].RawActiveSlot;
        if (visualSlot >= _activeRows.Count)
        {
            ModRowVm last = _activeRows[^1];
            return HidesCollapsedSections && last.IsSeparator && last.SepCollapsed
                ? last.RawActiveSlot + 1 + last.SectionModCount
                : last.RawActiveSlot + 1;
        }
        return _activeRows[visualSlot].RawActiveSlot;
    }

    private int ComputePostRemovalTargetSlot(string dragUid, bool fromActive, int rawSlot)
    {
        if (!fromActive) return Math.Clamp(rawSlot, 0, _unfilteredActiveCount);
        if (!_activeIndexByUid.TryGetValue(dragUid, out int srcIdx)) return -1;
        if (rawSlot == srcIdx || rawSlot == srcIdx + 1) return -1;
        int adjusted = rawSlot > srcIdx ? rawSlot - 1 : rawSlot;
        return Math.Clamp(adjusted, 0, Math.Max(0, _unfilteredActiveCount - 1));
    }

    public bool MouseWheel(int dy)
    {
        if (!Open) return false;
        if (ProfileDrop.Open) { ProfileDrop.MouseWheel(dy); return true; }
        if (ConflictDrop.Open) { ConflictDrop.MouseWheel(dy); return true; }
        float step = WheelEm * Em;
        if (View == ManagerView.ModManager)
        {
            if (InactiveCol.Contains(_lastMx, _lastMy))
            {
                InactiveCol.MouseWheel(dy, step);
                Tip.Cut();
                if (_dragging) UpdateDragTarget(_lastMx, _lastMy);
                else UpdateHover(_lastMx, _lastMy);
                return true;
            }
            if (ActiveCol.Contains(_lastMx, _lastMy))
            {
                ActiveCol.MouseWheel(dy, step);
                Tip.Cut();
                if (_dragging) UpdateDragTarget(_lastMx, _lastMy);
                else UpdateHover(_lastMx, _lastMy);
                return true;
            }
            if (InspectorCol.Contains(_lastMx, _lastMy))
            {
                InspectorCol.MouseWheel(dy, step);
                Tip.Cut();
                if (!_dragging) UpdateHover(_lastMx, _lastMy);
                return true;
            }
        }
        else if (FullCol.Contains(_lastMx, _lastMy))
        {
            FullCol.MouseWheel(dy, step);
            Tip.Cut();
            if (!_dragging) UpdateHover(_lastMx, _lastMy);
            return true;
        }
        return Contains(_lastMx, _lastMy);
    }

    private WorkshopModEntry? FindSnapMod(string uid)
    {
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Uid == uid) return m;
        return null;
    }

    private string? FindCollapsedParentSeparator(byte tier, string uid)
    {
        string? curCollapsedSep = null;
        foreach (WorkshopModEntry m in _snap.Mods)
        {
            if (m.Tier != tier) continue;
            if (m.IsSeparator)
            {
                curCollapsedSep = m.SepCollapsed ? m.Uid : null;
                continue;
            }
            if (m.Enabled && m.Source != 2 && m.Uid == uid)
                return curCollapsedSep;
        }
        return null;
    }

    internal void JumpToMod(byte tier, string uid)
    {
        if (string.IsNullOrEmpty(uid)) return;
        if (_activeTier != tier)
            SetTier(tier);
        bool needRebuild = false;
        WorkshopModEntry? target = FindSnapMod(uid);
        if (_sourceFilter != 0 && target != null && !MatchesSourceFilter(target, _sourceFilter))
        {
            _sourceFilter = 0;
            needRebuild = true;
        }
        if (!string.IsNullOrEmpty(_modSearch) && target != null && !MatchesSearch(target, _modSearch))
        {
            _modSearch = "";
            needRebuild = true;
        }
        string? hidingSep = FindCollapsedParentSeparator(tier, uid);
        if (!string.IsNullOrEmpty(hidingSep))
        {
            OnSetSeparatorCollapsed?.Invoke(tier, hidingSep, false);
            needRebuild = true;
        }
        if (View != ManagerView.ModManager)
            SetView(ManagerView.ModManager);
        if (needRebuild)
            Relayout();
        SelectMod(uid, scrollIntoView: true);
    }

    private void SelectMod(string uid, bool scrollIntoView)
    {
        if (_selectedUid == uid)
        {
            CancelRename();
            if (scrollIntoView) ScrollToMod(uid);
            return;
        }
        _selectedUid = uid;
        UiSound.PlaySelect();
        _renaming = false;
        _renameText = "";
        InspectorCol.Offset = 0f;
        RebuildView();
        if (scrollIntoView) ScrollToMod(uid);
    }

    private void ScrollToMod(string uid)
    {
        if (_activeIndexByUid.ContainsKey(uid))
            ScrollToActiveMod(uid);
        else
            ScrollToInactiveMod(uid);
    }

    private void ScrollToActiveMod(string uid)
    {
        for (int i = 0; i < _activeRows.Count; i++)
        {
            if (_activeRows[i].Uid != uid) continue;
            EnsureVisible(ActiveCol, 0.2f * Em + i * RowH, RowH);
            return;
        }
    }

    private void ScrollToInactiveMod(string uid)
    {
        for (int i = 0; i < _inactiveRows.Count; i++)
        {
            if (_inactiveRows[i].Uid != uid) continue;
            EnsureVisible(InactiveCol, 0.2f * Em + i * RowH, RowH);
            return;
        }
    }

    private static void EnsureVisible(ScrollColumn col, float top, float rowH)
    {
        if (top < col.Offset) col.Offset = top;
        else if (top + rowH > col.Offset + col.H) col.Offset = top + rowH - col.H;
        col.Clamp();
    }

    private int FindActiveRowIndex(string uid)
    {
        for (int i = 0; i < _activeRows.Count; i++)
            if (_activeRows[i].Uid == uid) return i;
        return -1;
    }

    private int FindInactiveRowIndex(string uid)
    {
        for (int i = 0; i < _inactiveRows.Count; i++)
            if (_inactiveRows[i].Uid == uid) return i;
        return -1;
    }

    private int ComputeVisualStepSlot(string uid, int delta)
    {
        if (!_activeIndexByUid.TryGetValue(uid, out _)) return -1;
        int visIdx = FindActiveRowIndex(uid);
        int targetVis = visIdx >= 0 ? visIdx + delta : -1;
        if (visIdx < 0 || targetVis < 0 || targetVis >= _activeRows.Count)
            return -1;
        ModRowVm neighbor = _activeRows[targetVis];
        int preRemovalSlot = delta < 0
            ? neighbor.RawActiveSlot
            : HidesCollapsedSections && neighbor.IsSeparator && neighbor.SepCollapsed
                ? neighbor.RawActiveSlot + 1 + neighbor.SectionModCount
                : neighbor.RawActiveSlot + 1;
        return ComputePostRemovalTargetSlot(uid, true, preRemovalSlot);
    }

    private void StepSelection(int delta)
    {
        if (_activeRows.Count == 0 && _inactiveRows.Count == 0) return;
        int actIdx = FindActiveRowIndex(_selectedUid);
        if (actIdx >= 0)
        {
            int next = Math.Clamp(actIdx + delta, 0, _activeRows.Count - 1);
            SelectMod(_activeRows[next].Uid, scrollIntoView: true);
            return;
        }
        int inIdx = FindInactiveRowIndex(_selectedUid);
        if (inIdx >= 0)
        {
            int next = Math.Clamp(inIdx + delta, 0, _inactiveRows.Count - 1);
            SelectMod(_inactiveRows[next].Uid, scrollIntoView: true);
            return;
        }
        string fallback = _activeRows.Count > 0 ? _activeRows[0].Uid : _inactiveRows[0].Uid;
        SelectMod(fallback, scrollIntoView: true);
    }

    private void MoveSelectedActiveBy(int delta)
    {
        if (!_inspector.Exists || !_inspector.Enabled || _inspector.RawActiveSlot < 0) return;
        int target = ComputeVisualStepSlot(_inspector.Uid, delta);
        if (target < 0 || target == _inspector.RawActiveSlot) return;
        OnActivateModUidAt?.Invoke(_inspector.Tier, _inspector.Uid, target);
        Relayout();
        ScrollToActiveMod(_inspector.Uid);
    }

    private string FindModTitle(string uid)
    {
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Uid == uid) return m.DisplayTitle;
        return uid;
    }

    private bool FindIsSeparator(string uid)
    {
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Uid == uid) return m.IsSeparator;
        return false;
    }

    private void UpdateHover(float mx, float my)
    {
        ClearHoverState();

        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        _hoverClose = In(mx, my, cx0, cx1, cy0, cy1);

        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (In(mx, my, tx0, tx1, ty0, ty1)) { _hoverView = i; break; }
        }

        for (int i = 0; i < FooterLabels.Length; i++)
        {
            FooterButtonRect(i, out float fx0, out float fx1, out float fy0, out float fy1);
            if (In(mx, my, fx0, fx1, fy0, fy1)) { _hoverFooterBtn = i; break; }
        }

        bool hoveredTip = false;
        if (!_dragging)
        {
            if (View == ManagerView.ModManager)
            {
                for (int t = 0; t < 2; t++)
                {
                    TierSegmentRect(t, out float tx0, out float tx1, out float ty0, out float ty1);
                    if (In(mx, my, tx0, tx1, ty0, ty1))
                    {
                        _hoverTierBtn = t;
                        Tip.Hover(t == 0 ? "tier:ovr" : "tier:dev", t == 0 ? OverrideTierTip : _devTierTip, tx0, ty0, ty1);
                        hoveredTip = true;
                        break;
                    }
                }
                Knob prioKnob = _activeTier == 1 ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority;
                for (int p = 0; p < 2; p++)
                {
                    PrioritySegmentRect(p, out float px0, out float px1, out float py0, out float py1);
                    if (In(mx, my, px0, px1, py0, py1))
                    {
                        if (KnobEditable(prioKnob)) _hoverPrioBtn = p;
                        else
                        {
                            Tip.Hover(prioKnob, KnobDisabledReason(prioKnob), px0, py0, py1);
                            hoveredTip = true;
                        }
                        break;
                    }
                }
                for (int s = 0; s < 5; s++)
                {
                    if (s == 0 && _creatingProfile) continue;
                    ProfileBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
                    if (In(mx, my, bx0, bx1, by0, by1)) { _hoverProfileBtn = s; break; }
                }
                for (int f = 0; f < SourceFilterLabels.Length; f++)
                {
                    SourceFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                    if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1)) { _hoverSourceFilter = f; break; }
                }
                AutoSortBtnRect(out float as0, out float as1, out float asy0, out float asy1);
                _hoverAutoSort = In(mx, my, as0, as1, asy0, asy1);
                DevMasterBtnRect(out float dm0, out float dm1, out float dmy0, out float dmy1);
                if (In(mx, my, dm0, dm1, dmy0, dmy1))
                {
                    _hoverDevMaster = true;
                    Tip.Hover("dev:master", _devMasterTip, dm0, dmy0, dmy1);
                    hoveredTip = true;
                }
            }
            else if (View == ManagerView.AllOverlaps)
            {
                for (int f = 0; f < OverlapFilterLabels.Length; f++)
                {
                    OverlapFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                    if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1)) { _hoverOverlapFilter = f; break; }
                }
            }
        }

        if (View == ManagerView.DevHotReload)
        {
            UpdateDevHover(mx, my);
            return;
        }

        if (View == ManagerView.Settings)
        {
            UpdateSettingsHover(mx, my);
            return;
        }

        if (View == ManagerView.AllOverlaps)
        {
            if (FullCol.Contains(mx, my) && !FullCol.OverBar(mx, my))
            {
                if (!string.IsNullOrEmpty(_pinBannerText))
                {
                    PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
                    _hoverPinBannerReset = In(mx, my, brx0, brx1, bry0, bry1);
                }
                if (!_hoverPinBannerReset)
                {
                    float cy = FullCol.ToContent(my) - OverlapListY0Offset();
                    int idx = cy >= 0f ? (int)MathF.Floor(cy / OverlapRowH) : -1;
                    if (idx >= 0 && idx < _overlapRows.Count)
                    {
                        _hoverFullOverlapIdx = idx;
                        OverlapRowVm r = _overlapRows[idx];
                        OverlapControlsRect(idx, r.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float ovy0, out float ovy1);
                        if (r.IsPinned && In(mx, my, rstX0, rstX1, ovy0, ovy1))
                            _hoverOverlapResetIdx = idx;
                        else if (In(mx, my, pickX0, pickX1, ovy0, ovy1))
                            _hoverOverlapPickerIdx = idx;
                    }
                }
            }
            Tip.Leave();
            return;
        }

        if (View != ManagerView.ModManager)
        {
            Tip.Leave();
            return;
        }

        PaneToggleAllRect(false, out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1)) _hoverToggleAll = 0;

        if (_creatingSep)
        {
            SepCreateCommitRect(out float ad0, out float ad1, out float ady0, out float ady1);
            SepCreateCancelRect(out float cn0, out float cn1, out float cny0, out float cny1);
            if (In(mx, my, ad0, ad1, ady0, ady1)) _hoverSepCreateBtn = 0;
            else if (In(mx, my, cn0, cn1, cny0, cny1)) _hoverSepCreateBtn = 1;
            for (int c = 0; c < SepAccentRgb.Length; c++)
            {
                SepCreateColorRect(c, out float scx0, out float scx1, out float scy0, out float scy1);
                if (In(mx, my, scx0, scx1, scy0, scy1)) { _hoverSepColor = c; break; }
            }
        }
        else
        {
            PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
            _hoverAddSepBtn = In(mx, my, spx0, spx1, spy0, spy1);
            PaneToggleAllRect(true, out float ax0, out float ax1, out float ay0, out float ay1);
            if (In(mx, my, ax0, ax1, ay0, ay1)) _hoverToggleAll = 1;
        }

        if (_inspector.Exists)
        {
            for (int i = 0; i < 8; i++)
            {
                InspButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { _hoverInspBtn = i; break; }
            }
            if (_inspector.IsSeparator && InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my))
            {
                for (int c = 0; c < SepAccentRgb.Length; c++)
                {
                    InspSepSwatchRect(c, out float swx0, out float swx1, out float swy0, out float swy1);
                    if (In(mx, my, swx0, swx1, swy0, swy1)) { _hoverInspSepColor = c; break; }
                }
            }
            if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && _inspector.Overlaps.Length > 0)
            {
                float rel = InspectorCol.ToContent(my) - _inspectorOverlapsY0;
                int oIdx = rel >= 0f ? (int)MathF.Floor(rel / _inspectorOverlapsRowH) : -1;
                if (oIdx >= 0 && oIdx < _inspector.Overlaps.Length)
                {
                    _hoverOverlapIdx = oIdx;
                    InspectorOverlapVm ov = _inspector.Overlaps[oIdx];
                    if (!string.IsNullOrEmpty(ov.Filename))
                    {
                        InspOverlapControlsRect(oIdx, ov.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float ipy0, out float ipy1);
                        if (ov.IsPinned && In(mx, my, rstX0, rstX1, ipy0, ipy1))
                            _hoverInspOvResetIdx = oIdx;
                        else if (In(mx, my, pickX0, pickX1, ipy0, ipy1))
                            _hoverInspOvPickerIdx = oIdx;
                    }
                }
            }
        }

        int inIdx = RowIndexAt(InactiveCol, _inactiveRows.Count, mx, my);
        if (inIdx >= 0)
        {
            ModRowVm r = _inactiveRows[inIdx];
            _hoverModUid = r.Uid;
            _hoverModActive = false;
            if (r.Source != 2)
            {
                InlineInactiveAddRect(inIdx, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) _hoverInlineBtn = 0;
            }
            if (r.HasWarning && !string.IsNullOrEmpty(r.WarningTip))
            {
                float top = InactiveCol.ToScreen(0.2f * Em + inIdx * RowH);
                Tip.Hover(r, r.WarningTip, InactiveCol.X + Em, top, top + RowH);
                return;
            }
        }

        int actIdx = RowIndexAt(ActiveCol, _activeRows.Count, mx, my);
        if (actIdx >= 0)
        {
            ModRowVm r = _activeRows[actIdx];
            _hoverModUid = r.Uid;
            _hoverModActive = true;
            for (int b = 0; b < 3; b++)
            {
                InlineActiveBtnRect(actIdx, b, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { _hoverInlineBtn = b; break; }
            }
            if (r.HasWarning && !string.IsNullOrEmpty(r.WarningTip))
            {
                float top = ActiveCol.ToScreen(0.2f * Em + actIdx * RowH);
                Tip.Hover(r, r.WarningTip, ActiveCol.X + Em, top, top + RowH);
                return;
            }
        }

        if (!hoveredTip) Tip.Leave();
    }
}
