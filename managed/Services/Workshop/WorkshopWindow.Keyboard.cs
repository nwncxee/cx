using System;
using System.Text;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    private const uint SdlKeyEscape = 0x1B, SdlKeyReturn = 0x0D, SdlKeyBackspace = 0x08, SdlKeySpace = 0x20, SdlKeyF = 0x66, SdlKeyV = 0x76; // not-an-offset: SDL keycode
    private const uint SdlKeyDown = 0x40000051, SdlKeyUp = 0x40000052, SdlKeyKpEnter = 0x40000058; // not-an-offset: SDL keycode
    private const int SdlKeymodLCtrl = 0x0040, SdlKeymodRAlt = 0x0200; // not-an-offset: SDL keymod flags

    private void ClearTextFocus()
    {
        _searchFocused = false;
        _renaming = false;
        _renameText = "";
        _creatingProfile = false;
        _newProfileName = "";
        _creatingSep = false;
        _newSepName = "";
        _linkPathFocused = false;
        _settingsPathFocused = false;
    }

    private void CancelRename()
    {
        if (!_renaming) return;
        _renaming = false;
        _renameText = "";
        RebuildView();
    }

    internal static string TrimLastRune(string s)
    {
        if (string.IsNullOrEmpty(s)) return "";
        if (s.Length >= 2 && char.IsLowSurrogate(s[^1]) && char.IsHighSurrogate(s[^2]))
            return s.Substring(0, s.Length - 2);
        return s.Substring(0, s.Length - 1);
    }

    internal static string AppendSingleLine(string existing, string? raw, int maxLen)
    {
        if (string.IsNullOrEmpty(raw) || existing.Length >= maxLen) return existing;
        var sb = new StringBuilder(Math.Min(maxLen, existing.Length + raw.Length));
        sb.Append(existing);
        foreach (Rune r in raw.EnumerateRunes())
        {
            if (r.Value < ' ' || r.Value == 0x7F) continue;
            int need = r.Utf16SequenceLength;
            if (sb.Length + need > maxLen) break;
            if (need == 1)
            {
                sb.Append((char)r.Value);
            }
            else
            {
                int v = r.Value - 0x10000;
                sb.Append((char)(0xD800 + (v >> 10)));
                sb.Append((char)(0xDC00 + (v & 0x3FF)));
            }
        }
        return sb.ToString();
    }

    internal static string SanitizeSingleLinePaste(string? raw, int maxLen)
        => string.IsNullOrWhiteSpace(raw) ? "" : AppendSingleLine("", raw.Trim(), maxLen);

    /// <summary>Shared key handler for single-line modal inputs (Esc, Enter, Backspace, Ctrl+V paste).</summary>
    private bool HandleSingleLineEditKey(
        uint sdlKey,
        bool ctrl,
        ref string text,
        int maxLen,
        bool replaceOnPaste,
        Action onCommit,
        Action onCancel,
        Action? onMutate = null)
    {
        if (ctrl && sdlKey == SdlKeyV)
        {
            string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), maxLen);
            if (!string.IsNullOrEmpty(clip))
            {
                text = replaceOnPaste ? clip : AppendSingleLine(text, clip, maxLen);
                onMutate?.Invoke();
            }
            return true;
        }
        switch (sdlKey)
        {
            case SdlKeyEscape:
                onCancel();
                return true;
            case SdlKeyReturn:
            case SdlKeyKpEnter:
                onCommit();
                return true;
            case SdlKeyBackspace:
                string trimmed = TrimLastRune(text);
                if (!string.Equals(trimmed, text, StringComparison.Ordinal))
                {
                    text = trimmed;
                    onMutate?.Invoke();
                }
                return true;
        }
        return true;
    }

    public bool KeyDown(uint sdlKey, int sdlMods = 0)
    {
        if (!Open) return false;
        if (ProfileDrop.Open)
        {
            if (sdlKey == SdlKeyEscape) ProfileDrop.Close();
            return true;
        }
        if (ConflictDrop.Open)
        {
            if (sdlKey == SdlKeyEscape) ConflictDrop.Close();
            return true;
        }
        if (_dragging)
        {
            if (sdlKey == SdlKeyEscape) CancelDrag();
            return true;
        }

        // On Windows, AltGr arrives as LCTRL+RALT; suppress Ctrl/Alt chords so international typing works cleanly.
        bool altGr = (sdlMods & SdlKeymodLCtrl) != 0 && (sdlMods & SdlKeymodRAlt) != 0;
        bool alt = (sdlMods & (SdlKeymod.LAlt | SdlKeymodRAlt)) != 0 && !altGr;
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0 && !altGr;

        if (_creatingProfile)
        {
            return HandleSingleLineEditKey(
                sdlKey,
                ctrl,
                ref _newProfileName,
                48,
                replaceOnPaste: false,
                onCommit: () =>
                {
                    string name = _newProfileName.Trim();
                    if (string.IsNullOrEmpty(name))
                    {
                        HudToast.Push("Profile Name Required", "Enter a profile name first", ToastKind.Warn);
                        return;
                    }
                    if (OnCreateProfile?.Invoke(name, true) ?? false)
                    {
                        _creatingProfile = false;
                        _newProfileName = "";
                        Relayout();
                    }
                },
                onCancel: () => { _creatingProfile = false; _newProfileName = ""; });
        }

        if (_creatingSep)
        {
            return HandleSingleLineEditKey(
                sdlKey,
                ctrl,
                ref _newSepName,
                48,
                replaceOnPaste: false,
                onCommit: CommitAddSeparator,
                onCancel: () => { _creatingSep = false; _newSepName = ""; });
        }

        if (_settingsPathFocused)
        {
            if (SettingsRowDisabled(10, out _))
            {
                _settingsPathFocused = false;
                return true;
            }
            return HandleSingleLineEditKey(
                sdlKey,
                ctrl,
                ref _settingsPathInput,
                1024,
                replaceOnPaste: true,
                onCommit: CommitSettingsPath,
                onCancel: () => { _settingsPathFocused = false; _settingsPathInput = WorkshopKnobs.UiPath(); });
        }

        if (_linkPathFocused)
        {
            return HandleSingleLineEditKey(
                sdlKey,
                ctrl,
                ref _linkPathText,
                1024,
                replaceOnPaste: true,
                onCommit: CommitAddLink,
                onCancel: () => _linkPathFocused = false);
        }

        if (_renaming)
        {
            return HandleSingleLineEditKey(
                sdlKey,
                ctrl,
                ref _renameText,
                120,
                replaceOnPaste: false,
                onCommit: () =>
                {
                    if (!string.IsNullOrEmpty(_selectedUid))
                        OnSetTitleUid?.Invoke(_selectedUid, _renameText);
                    _renaming = false;
                    _renameText = "";
                    Relayout();
                },
                onCancel: () =>
                {
                    _renaming = false;
                    _renameText = "";
                    Relayout();
                });
        }

        if (_searchFocused)
        {
            if (sdlKey != SdlKeyUp && sdlKey != SdlKeyDown)
            {
                string query = ActiveSearch;
                bool handled = HandleSingleLineEditKey(
                    sdlKey,
                    ctrl,
                    ref query,
                    64,
                    replaceOnPaste: false,
                    onCommit: () => _searchFocused = false,
                    onCancel: () => _searchFocused = false);
                if (!string.Equals(query, ActiveSearch, StringComparison.Ordinal))
                {
                    ActiveSearch = query;
                    RebuildView();
                }
                return handled;
            }
        }

        if (ctrl && sdlKey == SdlKeyF && (View == ManagerView.ModManager || View == ManagerView.AllOverlaps))
        {
            _searchFocused = true;
            return true;
        }

        switch (sdlKey)
        {
            case SdlKeyEscape:
                if (View != ManagerView.ModManager) { SetView(ManagerView.ModManager); return true; }
                Close();
                return false;

            case SdlKeyUp:
            case SdlKeyDown:
                if (View == ManagerView.ModManager)
                {
                    int delta = sdlKey == SdlKeyUp ? -1 : 1;
                    if (alt)
                        MoveSelectedActiveBy(delta);
                    else
                        StepSelection(delta);
                }
                else
                {
                    FullCol.ScrollBy((sdlKey == SdlKeyUp ? -1 : 1) * 2.6f * Em);
                }
                return true;

            case SdlKeySpace:
            case SdlKeyReturn:
            case SdlKeyKpEnter:
                if (View == ManagerView.ModManager && _inspector.Exists && _inspector.Source != 2)
                {
                    if (_inspector.IsSeparator)
                        OnSetSeparatorCollapsed?.Invoke(_inspector.Tier, _inspector.Uid, !_inspector.SepCollapsed);
                    else
                        OnToggleModUid?.Invoke(_inspector.Tier, _inspector.Uid, !_inspector.Enabled);
                    Relayout();
                }
                return true;
        }

        return true;
    }

    public void TextInput(string s)
    {
        if (!Open || ProfileDrop.Open || ConflictDrop.Open || string.IsNullOrEmpty(s)) return;
        if (_creatingProfile)
        {
            _newProfileName = AppendSingleLine(_newProfileName, s, 48);
            return;
        }
        if (_creatingSep)
        {
            _newSepName = AppendSingleLine(_newSepName, s, 48);
            return;
        }
        if (_settingsPathFocused)
        {
            if (SettingsRowDisabled(10, out _))
            {
                _settingsPathFocused = false;
                return;
            }
            _settingsPathInput = AppendSingleLine(_settingsPathInput, s, 1024);
            return;
        }
        if (_linkPathFocused)
        {
            _linkPathText = AppendSingleLine(_linkPathText, s, 1024);
            return;
        }
        if (_renaming)
        {
            _renameText = AppendSingleLine(_renameText, s, 120);
            return;
        }
        if (_searchFocused)
        {
            string next = AppendSingleLine(ActiveSearch, s, 64);
            if (!string.Equals(next, ActiveSearch, StringComparison.Ordinal))
            {
                ActiveSearch = next;
                RebuildView();
            }
        }
    }
}
