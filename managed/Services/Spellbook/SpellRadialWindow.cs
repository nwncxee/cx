using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Pure C# Pie/Ring Spell Radial: 8 icon-first wedges arranged on a ring with a compact center hub,
/// infinite-sector mouse flick casting, 1-8 / Numpad 1-8 instant casting, wheel / Tab page cycling,
/// contextual target awareness, and per-character multi-profile persistence.
/// </summary>
internal sealed class SpellRadialWindow
{
    private const int PageCount = SpellbookStore.MaxRadialPages;
    private const int WedgeCount = SpellbookStore.RadialWedges;

    private const float MinRadiusDesign = 90f;
    private const float MaxRadiusDesign = 220f;
    private const float TileSizeDesign = 48f;
    private const float IconSizeDesign = 40f;
    private const float HubRadiusDesign = 44f;
    private const float InfiniteOuterR = 100000f;

    private const float BloomStaggerSec = 0.008f;
    private const float BloomDurationSec = 0.125f;
    private const float BloomOvershoot = 1.15f;
    private const float BloomStartFrac = 0.42f;
    private const float OpenAlphaSec = 0.095f;
    private const float HoverSpringRate = 26f;
    private const float HoverScaleBoost = 0.14f;
    private const float HoverNudgeDesign = 6f;
    private const float PagePulseSec = 0.11f;
    private const float PagePulseRadiusDesign = 7f;
    private const float OuterHudOffsetDesign = 28f;
    private const float InnerHudOffsetDesign = 5f;
    private const float OuterHudSpeedRad = 0.18f;
    private const float InnerHudSpeedRad = -0.25f;
    private const float MaxDtSec = 0.05f;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;

    private const int SdlKBackspace = 8;
    private const int SdlKTab = 9;
    private const int SdlKReturn = 13;
    private const int SdlKEscape = 27;
    private const int SdlKKpEnter = 0x40000058; // not-an-offset: SDLK_KP_ENTER
    private const int SdlKF2 = 0x4000003B;      // not-an-offset: SDLK_F2
    private const int MaxPageNameLen = 18;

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

    private enum RenameKind : byte { None, Page, Profile }

    public bool Open { get; private set; }
    public bool Renaming => _renameKind != RenameKind.None;
    public bool InSubMenu => _inSubMenu;
    internal string SubParentName => _subParentName;
    public int ActiveWedgeCount => _inSubMenu
        ? Math.Min(WedgeCount, Math.Max(0, _subSpells.Length - _subPage * WedgeCount))
        : WedgeCount;
    private int SubPageCount => _subSpells.Length == 0 ? 1 : (_subSpells.Length + WedgeCount - 1) / WedgeCount;

    private static bool AnimOn => SpellbookKnobs.Anim.V && UiMotion.Enabled;

    public byte ActivePage
    {
        get => _activePage;
        set
        {
            byte next = (byte)(value % PageCount);
            if (next != _activePage)
            {
                _activePage = next;
                _pagePulse = AnimOn ? 1f : 0f;
            }
        }
    }

    public string ActiveProfile { get; private set; } = "default";

    public Func<uint, SpellInfo?>? LookupSpell;
    public Action<string>? OnSound;
    public Action<uint, byte, byte, byte, bool>? OnCast;
    public Action<float, float, byte, byte, bool, uint>? OnWedgeMenu;
    public Action<float, float, uint, byte, byte, byte, bool>? OnSubWedgeMenu;
    public Action<string>? OnFeedback;

    private readonly WedgeSlot[,] _slots = new WedgeSlot[PageCount, WedgeCount];
    private readonly string[] _pageNames = (string[])SpellbookStore.DefaultPageNames.Clone();
    private readonly float[] _hoverAnim = new float[WedgeCount];

    private byte _activePage;
    private string _charKey = "default";
    private bool _profileLoaded;
    private int _loadedAdoptions;

    private int _vw = 1280, _vh = 720;
    private float _cx, _cy;
    private int _hoverHit = -1;
    private int _openBtn;
    private float _openPressX, _openPressY;
    private float _lastMouseX, _lastMouseY;
    private bool _inSubMenu;
    private WedgeSlot _subParent;
    private string _subParentName = "";
    private uint[] _subSpells = Array.Empty<uint>();
    private byte _subPage;
    private bool _subForceSelf;
    private RenameKind _renameKind;
    private byte _renamePage;
    private readonly TextInput _renameInput = new() { MaxLength = MaxPageNameLen, AllowChar = static c => c != '|' };
    private GlyphAtlas? _smallAtlas;
    private float _renameTx0, _renameTclip;

    private long _openTick;
    private long _lastTick;
    private float _pagePulse;
    private SpellbookSnapshot? _lastSnap;
    private uint _hoverLabelSpellId = uint.MaxValue;
    private byte _hoverLabelMeta = byte.MaxValue;
    private int _hoverLabelVer = -1;
    private string _hoverLabelText = "";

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
        if (!MetaMagicDef.IsValidSingle(meta)) meta = 0;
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
        if (!MetaMagicDef.IsValidSingle(meta)) meta = 0;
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

    public bool TryGetWedge(string charKey, byte page, byte wedge,
                            out uint spellId, out byte classIdx, out byte domainLevel, out byte meta)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;
        int w = wedge % WedgeCount;
        WedgeSlot s = _slots[p, w];
        if (!s.Assigned)
        {
            spellId = 0;
            classIdx = 0;
            domainLevel = 0;
            meta = 0;
            return false;
        }
        spellId = s.SpellId;
        classIdx = s.ClassIdx;
        domainLevel = s.DomainLevel;
        meta = s.Meta;
        return true;
    }

    public void SetWedgeMeta(string charKey, byte page, byte wedge, byte meta)
    {
        if (!MetaMagicDef.IsValidSingle(meta)) return;
        EnsureLoaded(charKey);
        int p = page % PageCount;
        int w = wedge % WedgeCount;
        if (!_slots[p, w].Assigned) return;
        _slots[p, w].Meta = meta;
        _hoverLabelSpellId = uint.MaxValue;
        _hoverLabelMeta = byte.MaxValue;
        SaveProfile();
        string tag = MetaMagicDef.FullName(meta);
        OnFeedback?.Invoke($"Slot {w + 1} on {_pageNames[p]} set to {(tag.Length > 0 ? tag : "Normal")}.");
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
        ActiveProfile = string.IsNullOrWhiteSpace(profile) ? "default" : SpellbookStore.SafeKey(profile, 24);
        LoadProfile(_charKey, ActiveProfile);
        if (CanPersist(_charKey)) SpellbookStore.SaveActiveProfile(_charKey, ActiveProfile);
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
        if (CanPersist(_charKey)) SpellbookStore.SaveActiveProfile(_charKey, ActiveProfile);
        _profileLoaded = true;
        OnFeedback?.Invoke($"Created radial profile: {ActiveProfile}");
    }

    public void StartRenameProfile(string charKey)
    {
        EnsureLoaded(charKey);
        _renameInput.MaxLength = 24;
        _renameInput.Set(ActiveProfile, selectAll: true);
        _renameKind = RenameKind.Profile;
        _pagePulse = AnimOn ? 1f : 0f;
        OnSound?.Invoke(SpellSounds.Button);
    }

    public bool RenameProfile(string charKey, string newName)
    {
        EnsureLoaded(charKey);
        string clean = SpellbookStore.SafeKey((newName ?? "").Trim(), 24);
        if (string.IsNullOrWhiteSpace(newName) || clean.Length == 0)
        {
            OnSound?.Invoke(SpellSounds.Empty);
            return false;
        }
        if (string.Equals(clean, ActiveProfile, StringComparison.OrdinalIgnoreCase))
            return true;

        List<string> existing = SpellbookStore.ListRadialProfiles(_charKey);
        for (int i = 0; i < existing.Count; i++)
        {
            if (string.Equals(existing[i], clean, StringComparison.OrdinalIgnoreCase))
            {
                OnSound?.Invoke(SpellSounds.Empty);
                OnFeedback?.Invoke($"Radial profile '{clean}' already exists.");
                return false;
            }
        }

        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = CollectSlots(buf);
        if (CanPersist(_charKey))
            SpellbookStore.RenameRadialProfile(_charKey, ActiveProfile, clean, buf[..count], _pageNames);
        ActiveProfile = clean;
        OnSound?.Invoke(SpellSounds.Button);
        OnFeedback?.Invoke($"Radial profile renamed to '{ActiveProfile}'.");
        return true;
    }

    public bool DeleteActiveProfile(string charKey)
    {
        EnsureLoaded(charKey);
        List<string> existing = SpellbookStore.ListRadialProfiles(_charKey);
        string? next = null;
        for (int i = 0; i < existing.Count; i++)
        {
            if (!string.Equals(existing[i], ActiveProfile, StringComparison.OrdinalIgnoreCase))
            {
                next = existing[i];
                break;
            }
        }
        if (next == null)
        {
            OnSound?.Invoke(SpellSounds.Empty);
            OnFeedback?.Invoke("Cannot delete the only radial profile.");
            return false;
        }
        string old = ActiveProfile;
        if (CanPersist(_charKey)) SpellbookStore.DeleteRadialProfile(_charKey, old);
        ActiveProfile = next;
        LoadProfile(_charKey, ActiveProfile);
        if (CanPersist(_charKey)) SpellbookStore.SaveActiveProfile(_charKey, ActiveProfile);
        OnSound?.Invoke(SpellSounds.QuickErase);
        OnFeedback?.Invoke($"Deleted radial profile '{old}', switched to '{ActiveProfile}'.");
        return true;
    }

    public void DuplicateActiveProfile(string charKey)
    {
        EnsureLoaded(charKey);
        string candidate = NextFreeProfileName(_charKey, ActiveProfile);
        ActiveProfile = candidate;
        SaveProfile();
        if (CanPersist(_charKey)) SpellbookStore.SaveActiveProfile(_charKey, ActiveProfile);
        OnSound?.Invoke(SpellSounds.LearnSpell);
        OnFeedback?.Invoke($"Duplicated radial profile as '{ActiveProfile}'.");
    }

    /// <summary>Clone another character's saved radial profile into a new profile on <paramref name="charKey"/>,
    /// skipping spells missing from the current module's <c>spells.2da</c> or unknown by this character, and
    /// remapping <c>ClassIdx</c> / <c>DomainLevel</c> / owned metamagic onto this character's spellbook.</summary>
    public void CloneProfileFrom(string charKey, string sourceIdentityKey, string sourceProfile,
                                 string sourceLabel, SpellbookSnapshot snap,
                                 out int copied, out int skippedMissing, out int skippedUnknown)
    {
        EnsureLoaded(charKey);
        copied = 0;
        skippedMissing = 0;
        skippedUnknown = 0;

        Span<CxRadialSlotEntry> src = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        string[] srcPages = new string[PageCount];
        int srcCount = SpellbookStore.LoadRadialProfileByIdentity(sourceIdentityKey, sourceProfile, src, srcPages);

        string newName = NextFreeProfileName(_charKey, sourceProfile);
        Array.Clear(_slots);
        for (int i = 0; i < PageCount; i++)
            _pageNames[i] = srcPages[i];

        for (int i = 0; i < srcCount; i++)
        {
            CxRadialSlotEntry e = src[i];
            if (e.Page >= PageCount || e.Wedge >= WedgeCount) continue;

            SpellInfo? info = ResolveSpellInfo(snap, e.SpellId);
            if (info == null || !info.Defined)
            {
                skippedMissing++;
                continue;
            }

            if (!TryRemapSpellForCharacter(snap, e, info, out byte newClassIdx, out byte newDomLevel, out byte newMeta))
            {
                skippedUnknown++;
                continue;
            }

            _slots[e.Page, e.Wedge] = new WedgeSlot
            {
                Assigned = true,
                SpellId = e.SpellId,
                ClassIdx = newClassIdx,
                DomainLevel = newDomLevel,
                Meta = newMeta,
                IsSla = e.IsSla,
            };
            copied++;
        }

        ActiveProfile = newName;
        SaveProfile();
        if (CanPersist(_charKey)) SpellbookStore.SaveActiveProfile(_charKey, ActiveProfile);
        _profileLoaded = true;
        _pagePulse = AnimOn ? 1f : 0f;
        OnSound?.Invoke(SpellSounds.LearnSpell);

        string msg = $"Cloned '{sourceLabel}' -> '{ActiveProfile}': {copied} spell{(copied == 1 ? "" : "s")} copied";
        if (skippedMissing > 0) msg += $", {skippedMissing} missing in module";
        if (skippedUnknown > 0) msg += $", {skippedUnknown} not known";
        OnFeedback?.Invoke(msg + ".");
    }

    private static string NextFreeProfileName(string charKey, string baseName)
    {
        string cleanBase = SpellbookStore.SafeKey(baseName, 20);
        if (cleanBase.Length == 0) cleanBase = "profile";
        List<string> existing = SpellbookStore.ListRadialProfiles(charKey);
        if (!ProfileNameTaken(existing, cleanBase)) return cleanBase;
        for (int n = 2; n < 1000; n++)
        {
            string candidate = $"{cleanBase}_{n}";
            if (!ProfileNameTaken(existing, candidate)) return candidate;
        }
        return cleanBase + "_copy";
    }

    private static bool ProfileNameTaken(List<string> existing, string candidate)
    {
        for (int i = 0; i < existing.Count; i++)
            if (string.Equals(existing[i], candidate, StringComparison.OrdinalIgnoreCase))
                return true;
        return false;
    }

    private bool TryRemapSpellForCharacter(SpellbookSnapshot snap, CxRadialSlotEntry e, SpellInfo info,
                                           out byte classIdx, out byte domainLevel, out byte meta)
    {
        uint masterId = info.EffectiveMasterId;
        SpellInfo? masterInfo = masterId != info.SpellId ? ResolveSpellInfo(snap, masterId) : info;
        byte allowedMeta = masterInfo?.AllowedMeta ?? info.AllowedMeta;

        if (TryRemapSpellId(snap, e.SpellId, e.Meta, allowedMeta, out classIdx, out domainLevel, out meta))
            return true;
        if (masterId != e.SpellId && TryRemapSpellId(snap, masterId, e.Meta, allowedMeta, out classIdx, out domainLevel, out meta))
            return true;
        return false;
    }

    private static byte RemapMeta(SpellbookSnapshot snap, byte baseLevel, byte desiredMeta, byte allowedMeta)
    {
        if (desiredMeta == 0) return 0;
        return snap.EffectiveSpellLevel(baseLevel, desiredMeta, allowedMeta) < SpellbookSnapshot.MaxLevels
            ? desiredMeta
            : (byte)0;
    }

    private static bool TryRemapSpellId(SpellbookSnapshot snap, uint spellId, byte desiredMeta, byte allowedMeta,
                                        out byte classIdx, out byte domainLevel, out byte meta)
    {
        // 1. Exact match in ready spells (preserving metamagic if already prepared/ready)
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry r = snap.ReadySpells[i];
            if (r.SpellId == spellId && r.Meta == desiredMeta && MetaMagicDef.IsValidSingle(r.Meta))
            {
                classIdx = r.MultiClassIdx;
                domainLevel = r.DomainLevel;
                meta = r.Meta;
                return true;
            }
        }
        // 2. Base spell match in ready spells (keep metamagic only if valid, owned, allowed, and <= level 9)
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry r = snap.ReadySpells[i];
            if (r.SpellId == spellId)
            {
                int baseInt = r.Meta == 0 ? r.SpellLevel : r.SpellLevel - snap.MetaCost(r.Meta);
                byte baseLv = baseInt is >= 0 and < SpellbookSnapshot.MaxLevels ? (byte)baseInt : r.SpellLevel;
                classIdx = r.MultiClassIdx;
                domainLevel = r.DomainLevel;
                meta = RemapMeta(snap, baseLv, desiredMeta, allowedMeta);
                return true;
            }
        }
        // 3. Match across any caster class's known spell list (including domains)
        for (int c = 0; c < snap.Classes.Count; c++)
        {
            CasterClassView cv = snap.Classes[c];
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                var known = cv.Known[lv];
                for (int k = 0; k < known.Count; k++)
                {
                    if (known[k].SpellId != spellId) continue;
                    classIdx = cv.MultiClassIdx;
                    domainLevel = known[k].IsDomain ? lv : (byte)0;
                    meta = RemapMeta(snap, lv, desiredMeta, allowedMeta);
                    return true;
                }
            }
        }
        classIdx = 0;
        domainLevel = 0;
        meta = 0;
        return false;
    }

    public void OpenAt(float cx, float cy, int vw, int vh, string charKey, int openedByButton = 0)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        EnsureLoaded(charKey);

        float scale = CurrentScale();
        float ringR = RingRadius(scale);
        float margin = ringR + TileSizeDesign * 0.5f * scale + 14f * scale;
        float maxCx = MathF.Max(margin, _vw - margin);
        float maxCy = MathF.Max(margin, _vh - margin);
        _cx = Math.Clamp(cx, margin, maxCx);
        _cy = Math.Clamp(cy, margin, maxCy);

        _openBtn = openedByButton;
        _openPressX = cx;
        _openPressY = cy;
        _lastMouseX = cx;
        _lastMouseY = cy;
        ClearSubMenuState();
        _hoverHit = HitTest(cx, cy);
        _openTick = Stopwatch.GetTimestamp();
        _lastTick = _openTick;
        Array.Clear(_hoverAnim);
        if (!AnimOn && _hoverHit is >= 0 and < WedgeCount)
            _hoverAnim[_hoverHit] = 1f;
        _pagePulse = 0f;
        _lastSnap = null;
        _hoverLabelSpellId = uint.MaxValue;
        _hoverLabelMeta = byte.MaxValue;
        Open = true;
    }

    public void StartRename(string charKey, byte page)
    {
        EnsureLoaded(charKey);
        byte p = (byte)(page % PageCount);
        _activePage = p;
        _renamePage = p;
        _renameInput.MaxLength = MaxPageNameLen;
        _renameInput.Set(_pageNames[p], selectAll: true);
        _renameKind = RenameKind.Page;
        _pagePulse = AnimOn ? 1f : 0f;
        OnSound?.Invoke(SpellSounds.Button);
    }

    public void RenamePage(string charKey, byte page, string name)
    {
        EnsureLoaded(charKey);
        int p = page % PageCount;
        string clean = (name ?? "").Replace('|', ' ').Trim();
        if (clean.Length > MaxPageNameLen) clean = clean[..MaxPageNameLen];
        _pageNames[p] = clean.Length > 0 ? clean : SpellbookStore.DefaultPageNames[p];
        SaveProfile();
        OnFeedback?.Invoke($"Radial page {p + 1} renamed to '{_pageNames[p]}'.");
    }

    private void CommitRename()
    {
        if (_renameKind == RenameKind.None) return;
        RenameKind kind = _renameKind;
        string raw = _renameInput.Text;
        _renameKind = RenameKind.None;
        _renameInput.Clear();

        if (kind == RenameKind.Profile)
        {
            RenameProfile(_charKey, raw);
            return;
        }

        int p = _renamePage % PageCount;
        string clean = raw.Replace('|', ' ').Trim();
        if (clean.Length > MaxPageNameLen) clean = clean[..MaxPageNameLen];
        _pageNames[p] = clean.Length > 0 ? clean : SpellbookStore.DefaultPageNames[p];
        SaveProfile();
        OnSound?.Invoke(SpellSounds.Button);
        OnFeedback?.Invoke($"Radial page {p + 1} renamed to '{_pageNames[p]}'.");
    }

    private void CancelRename()
    {
        if (_renameKind == RenameKind.None) return;
        _renameKind = RenameKind.None;
        _renameInput.Clear();
    }

    public void Close()
    {
        Open = false;
        _hoverHit = -1;
        _openBtn = 0;
        ClearSubMenuState();
        _renameKind = RenameKind.None;
        _renameInput.Clear();
        Array.Clear(_hoverAnim);
        _pagePulse = 0f;
        _lastSnap = null;
        _hoverLabelSpellId = uint.MaxValue;
        _hoverLabelMeta = byte.MaxValue;
    }

    public void ExitSubMenu()
    {
        if (!_inSubMenu) return;
        ClearSubMenuState();
        _openTick = Stopwatch.GetTimestamp();
        _pagePulse = AnimOn ? 1f : 0f;
        Array.Clear(_hoverAnim);
        _hoverHit = HitTest(_lastMouseX, _lastMouseY);
        if (!AnimOn && _hoverHit is >= 0 and < WedgeCount)
            _hoverAnim[_hoverHit] = 1f;
        OnSound?.Invoke(SpellSounds.Scroll);
    }

    private void ClearSubMenuState()
    {
        _inSubMenu = false;
        _subParent = default;
        _subParentName = "";
        _subSpells = Array.Empty<uint>();
        _subPage = 0;
        _subForceSelf = false;
    }

    private void EnterSubMenu(WedgeSlot parent, SpellInfo parentInfo, bool forceSelf)
    {
        _inSubMenu = true;
        _subParent = parent;
        string baseName = parentInfo.Name.Length > 0 ? parentInfo.Name : $"Spell #{parent.SpellId}";
        _subParentName = MetaMagicDef.FormatSpellName(baseName, parent.Meta);
        _subSpells = parentInfo.SubSpells;
        _subPage = 0;
        _subForceSelf = forceSelf;
        _openBtn = 0;
        _openTick = Stopwatch.GetTimestamp();
        _pagePulse = AnimOn ? 1f : 0f;
        Array.Clear(_hoverAnim);
        _hoverHit = HitTest(_lastMouseX, _lastMouseY);
        int activeCount = ActiveWedgeCount;
        if (!AnimOn && _hoverHit >= 0 && _hoverHit < activeCount)
            _hoverAnim[_hoverHit] = 1f;
        OnSound?.Invoke(SpellSounds.Button);
    }

    private void TriggerMainWedge(WedgeSlot slot, bool forceSelf)
    {
        SpellInfo? info = _lastSnap != null ? ResolveSpellInfo(_lastSnap, slot.SpellId) : LookupSpell?.Invoke(slot.SpellId);
        if (_lastSnap != null && ResolveUsesLeft(_lastSnap, slot, info) == 0)
        {
            OnSound?.Invoke(SpellSounds.Empty);
            return;
        }
        if (info != null && info.HasSubSpells)
        {
            EnterSubMenu(slot, info, forceSelf);
            return;
        }
        Close();
        OnCast?.Invoke(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, forceSelf);
    }

    private void TriggerSubWedge(int subWedgeIdx, bool forceSelf)
    {
        int idx = _subPage * WedgeCount + subWedgeIdx;
        if ((uint)idx >= (uint)_subSpells.Length) return;
        uint subSpellId = _subSpells[idx];
        if (_lastSnap != null)
        {
            SpellInfo? parentInfo = ResolveSpellInfo(_lastSnap, _subParent.SpellId);
            if (ResolveUsesLeft(_lastSnap, _subParent, parentInfo) == 0)
            {
                OnSound?.Invoke(SpellSounds.Empty);
                return;
            }
        }
        bool castSelf = _subForceSelf || forceSelf;
        WedgeSlot parent = _subParent;
        Close();
        OnCast?.Invoke(subSpellId, parent.ClassIdx, parent.DomainLevel, parent.Meta, castSelf);
    }

    public bool Contains(float px, float py) => Open;

    public bool MouseButton(bool down, int button, float x, float y)
    {
        if (!Open) return false;
        _lastMouseX = x;
        _lastMouseY = y;
        UpdateHover(x, y, playSound: false);

        if (_renameKind != RenameKind.None)
        {
            if (!down)
            {
                if (button == MouseLeft) _renameInput.MouseUp();
                return true;
            }
            if (button == MouseLeft && _hoverHit == -1)
                _renameInput.MouseDown(_smallAtlas, _renameTx0, _renameTclip, x, doubleClick: UiHost.Clicks >= 2);
            else if (_hoverHit != -1)
                CommitRename();
            return true;
        }

        if (_inSubMenu)
        {
            if (!down) return true;
            int subHit = _hoverHit;
            int activeCount = ActiveWedgeCount;
            if (button == MouseLeft)
            {
                if (subHit == -1)
                {
                    ExitSubMenu();
                    return true;
                }
                if (subHit >= 0 && subHit < activeCount)
                {
                    TriggerSubWedge(subHit, false);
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
                if (subHit == -1)
                {
                    ExitSubMenu();
                    return true;
                }
                if (subHit >= 0 && subHit < activeCount)
                {
                    int idx = _subPage * WedgeCount + subHit;
                    uint subSpellId = _subSpells[idx];
                    bool hasUses = _lastSnap == null
                        || ResolveUsesLeft(_lastSnap, _subParent, ResolveSpellInfo(_lastSnap, _subParent.SpellId)) > 0;
                    OnSubWedgeMenu?.Invoke(x, y, subSpellId, _subParent.ClassIdx, _subParent.DomainLevel, _subParent.Meta, hasUses);
                }
                return true;
            }
            return true;
        }

        if (!down)
        {
            if (_openBtn != 0 && button == _openBtn)
            {
                _openBtn = 0;
                float fdx = x - _openPressX, fdy = y - _openPressY;
                if (fdx * fdx + fdy * fdy >= 400f && _hoverHit is >= 0 and < WedgeCount)
                {
                    WedgeSlot fslot = _slots[_activePage, _hoverHit];
                    if (fslot.Assigned)
                        TriggerMainWedge(fslot, forceSelf: false);
                }
            }
            return true;
        }

        int hit = _hoverHit;

        if (button == MouseLeft)
        {
            if (hit == -1)
            {
                CyclePage(1);
                return true;
            }
            if (hit is >= 0 and < WedgeCount)
            {
                WedgeSlot slot = _slots[_activePage, hit];
                if (slot.Assigned)
                {
                    TriggerMainWedge(slot, forceSelf: false);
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
                OnWedgeMenu?.Invoke(x, y, _activePage, byte.MaxValue, false, 0);
            }
            return true;
        }

        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _lastMouseX = x;
        _lastMouseY = y;
        if (_renameKind != RenameKind.None && _renameInput.Dragging)
        {
            _renameInput.MouseMove(_smallAtlas, _renameTx0, _renameTclip, x);
            return true;
        }
        UpdateHover(x, y, playSound: true);
        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (dy != 0f)
        {
            int delta = dy > 0f ? -1 : 1;
            if (_inSubMenu)
            {
                CycleSubPage(delta);
            }
            else
            {
                CyclePage(delta);
            }
        }
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (_renameKind != RenameKind.None)
        {
            if (sdlKey == SdlKEscape)
            {
                CancelRename();
                return true;
            }
            if (sdlKey is SdlKReturn or SdlKKpEnter)
            {
                CommitRename();
                return true;
            }
            _renameInput.Key((uint)sdlKey, sdlMods, out _);
            return true;
        }

        if (sdlKey == SdlKEscape)
        {
            Close();
            return true;
        }

        if (_inSubMenu)
        {
            if (sdlKey == SdlKBackspace)
            {
                ExitSubMenu();
                return true;
            }
            if (sdlKey == SdlKTab)
            {
                CycleSubPage((sdlMods & SdlKeymod.Shift) != 0 ? -1 : 1);
                return true;
            }
            int activeCount = ActiveWedgeCount;
            int subWedge = RustHost.SpellRadialKeyToWedge(sdlKey, WedgeCount);
            if (subWedge >= 0)
            {
                if (subWedge < activeCount)
                {
                    bool forceSelf = (sdlMods & SdlKeymod.Shift) != 0;
                    TriggerSubWedge(subWedge, forceSelf);
                }
                return true;
            }
            return false;
        }

        if (sdlKey == SdlKF2)
        {
            StartRename(_charKey, _activePage);
            return true;
        }

        if (sdlKey == SdlKTab)
        {
            int delta = (sdlMods & SdlKeymod.Shift) != 0 ? -1 : 1;
            CyclePage(delta);
            return true;
        }

        int wedge = RustHost.SpellRadialKeyToWedge(sdlKey, WedgeCount);
        if (wedge is >= 0 and < WedgeCount)
        {
            WedgeSlot slot = _slots[_activePage, wedge];
            if (slot.Assigned)
            {
                bool forceSelf = (sdlMods & SdlKeymod.Shift) != 0;
                TriggerMainWedge(slot, forceSelf);
            }
            else
            {
                OnSound?.Invoke(SpellSounds.Empty);
                float scale = CurrentScale();
                (float ox, float oy) = RustHost.SpellRadialWedgeCenter((byte)wedge, WedgeCount, RingRadius(scale));
                OnWedgeMenu?.Invoke(_cx + ox, _cy + oy, _activePage, (byte)wedge, false, 0);
            }
            return true;
        }

        return false;
    }

    public void Type(string text)
    {
        if (_renameKind == RenameKind.None || string.IsNullOrEmpty(text)) return;
        _renameInput.Insert(text);
    }

    public void Draw(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg,
                     GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        if (!Open) return;
        _lastSnap = snap;

        long now = Stopwatch.GetTimestamp();
        if (_openTick == 0)
        {
            _openTick = now;
            _lastTick = now;
        }

        double invFreq = 1.0 / Stopwatch.Frequency;
        float elapsed = MathF.Max(0f, (float)((now - _openTick) * invFreq));
        float dt = Math.Clamp((float)((now - _lastTick) * invFreq), 0f, MaxDtSec);
        _lastTick = now;

        bool anim = AnimOn;
        float bgOp = Math.Clamp(SpellbookKnobs.Opacity.V, 0.25f, 1f);
        float openAlphaSec = anim ? UiMotion.ScaleSec(OpenAlphaSec) : 0f;
        float openAlpha = openAlphaSec > 0f
            ? SpellChrome.EaseOutCubic(Math.Clamp(elapsed / openAlphaSec, 0f, 1f))
            : 1f;

        if (anim)
        {
            float pulseSec = UiMotion.ScaleSec(PagePulseSec);
            if (_pagePulse > 0f)
                _pagePulse = pulseSec > 0f ? MathF.Max(0f, _pagePulse - dt / pulseSec) : 0f;
            float hoverRate = UiMotion.ScaleRate(HoverSpringRate);
            float hoverLerp = hoverRate > 0f ? 1f - MathF.Exp(-dt * hoverRate) : 1f;
            for (int i = 0; i < WedgeCount; i++)
            {
                float target = _hoverHit == i ? 1f : 0f;
                float next = _hoverAnim[i] + (target - _hoverAnim[i]) * hoverLerp;
                _hoverAnim[i] = MathF.Abs(next - target) < 0.001f ? target : next;
            }
        }
        else
        {
            _pagePulse = 0f;
            for (int i = 0; i < WedgeCount; i++)
                _hoverAnim[i] = _hoverHit == i ? 1f : 0f;
        }

        float scale = CurrentScale();
        float ringR = RingRadius(scale);
        float baseTileSz = TileSizeDesign * scale;
        float baseIconSz = IconSizeDesign * scale;
        float hubR = HubRadiusDesign * scale;
        float hubW = MathF.Max(hubR * 2.35f, 96f * scale);
        float hubH = MathF.Max(small.LineHeight + 18f * scale, 40f * scale);
        float halfHubW = hubW * 0.5f;
        float halfHubH = hubH * 0.5f;

        float pulse = _pagePulse * _pagePulse;
        float pulseR = PagePulseRadiusDesign * scale * pulse;
        float outerPhase = anim ? elapsed * OuterHudSpeedRad : 0f;
        float innerPhase = anim ? elapsed * InnerHudSpeedRad : 0f;

        float outerRingAlpha = MathF.Min(1f, (0.28f + 0.55f * pulse) * openAlpha);
        float innerRingAlpha = MathF.Min(1f, (0.45f + 0.45f * pulse) * openAlpha);
        SpellChrome.DrawHudRing(bg, _cx, _cy, ringR + OuterHudOffsetDesign * scale + pulseR,
            32, 1.8f * scale, Accent, outerRingAlpha, phaseRad: outerPhase);
        SpellChrome.DrawHudRing(bg, _cx, _cy, hubR + InnerHudOffsetDesign * scale + pulseR * 0.5f,
            16, 1.6f * scale, Accent2, innerRingAlpha, phaseRad: innerPhase);
        if (pulse > 0.01f)
        {
            SpellChrome.DrawHudRing(bg, _cx, _cy, ringR + pulseR,
                32, 2.2f * scale, Accent, 0.65f * pulse * openAlpha, phaseRad: outerPhase * 2f);
        }

        byte ctxMode = SpellbookKnobs.RadialContext.V switch
        {
            SpellbookKnobs.ContextDim => 1,
            SpellbookKnobs.ContextHighlight => 2,
            _ => 0,
        };

        string? hoveredSpellName = null;
        int activeCount = ActiveWedgeCount;
        int subPageBase = _subPage * WedgeCount;
        byte subParentUses = 0;
        if (_inSubMenu)
        {
            SpellInfo? parentInfo = ResolveSpellInfo(snap, _subParent.SpellId);
            subParentUses = ResolveUsesLeft(snap, _subParent, parentInfo);
        }

        float bloomStagger = anim ? UiMotion.ScaleSec(BloomStaggerSec) : 0f;
        float bloomDur = anim ? UiMotion.ScaleSec(BloomDurationSec) : 0f;
        for (int i = 0; i < activeCount; i++)
        {
            float bloomT = bloomDur > 0f ? Math.Clamp((elapsed - i * bloomStagger) / bloomDur, 0f, 1f) : 1f;
            float bloom = bloomDur > 0f ? SpellChrome.EaseOutBack(bloomT, BloomOvershoot) : 1f;
            float ha = _hoverAnim[i];
            float wedgeScale = 1f + HoverScaleBoost * ha;

            float tileSz = baseTileSz * wedgeScale;
            float halfTile = tileSz * 0.5f;
            float iconSz = baseIconSz * wedgeScale;
            float halfIcon = iconSz * 0.5f;

            (float ux, float uy) = RustHost.SpellRadialWedgeCenter((byte)i, (byte)activeCount, 1f);
            float orbitFrac = BloomStartFrac + (1f - BloomStartFrac) * bloom;
            float wedgeR = ringR * orbitFrac + HoverNudgeDesign * scale * ha + pulseR;
            float wx = _cx + ux * wedgeR;
            float wy = _cy + uy * wedgeR;
            float x0 = wx - halfTile;
            float y0 = wy - halfTile;
            float x1 = wx + halfTile;
            float y1 = wy + halfTile;

            if (ha > 0.01f)
            {
                float hubEdgeDist = RayBoxDistance(ux, uy, halfHubW, halfHubH) + 3f * scale;
                float wedgeEdgeDist = wedgeR - RayBoxDistance(ux, uy, halfTile, halfTile) - 4f * scale;
                if (wedgeEdgeDist > hubEdgeDist + 4f * scale)
                {
                    SpellChrome.DrawTelemetryBeam(bg,
                        _cx + ux * hubEdgeDist, _cy + uy * hubEdgeDist,
                        _cx + ux * wedgeEdgeDist, _cy + uy * wedgeEdgeDist,
                        7, 2.2f * scale, Accent, 0.75f * openAlpha * ha);
                }
            }

            bool hovered = _hoverHit == i;

            if (_inSubMenu)
            {
                uint subSpellId = _subSpells[subPageBase + i];
                SpellInfo? info = ResolveSpellInfo(snap, subSpellId);
                DrawAssignedWedge(
                    bg, fg, small, skin, icons, snap, ctxMode, anim, elapsed, scale, openAlpha, bgOp,
                    i, hovered, x0, y0, x1, y1, wx, wy, iconSz, halfIcon,
                    subSpellId, _subParent.Meta, subParentUses, info, showSubBadge: false, ref hoveredSpellName);
            }
            else
            {
                WedgeSlot slot = _slots[_activePage, i];
                if (slot.Assigned)
                {
                    SpellInfo? info = ResolveSpellInfo(snap, slot.SpellId);
                    byte uses = ResolveUsesLeft(snap, slot, info);
                    DrawAssignedWedge(
                        bg, fg, small, skin, icons, snap, ctxMode, anim, elapsed, scale, openAlpha, bgOp,
                        i, hovered, x0, y0, x1, y1, wx, wy, iconSz, halfIcon,
                        slot.SpellId, slot.Meta, uses, info, showSubBadge: info != null && info.HasSubSpells, ref hoveredSpellName);
                }
                else
                {
                    float wedgeAlpha = (hovered ? 0.92f : 0.62f) * bgOp * openAlpha;
                    SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: hovered, hot: hovered, alpha: wedgeAlpha);
                    if (hovered)
                        Outline(fg, x0, y0, x1, y1, Accent, 0.9f * openAlpha);

                    DrawCornerBadge(fg, small, KeyLabels[i], x0 + 2f * scale, y0 + 2f * scale,
                        rightAlign: false, bottomAlign: false, x1, y1, hovered ? Accent : Tx3, 0.85f * openAlpha, scale);

                    float pw = UiText.Measure(text, "+");
                    float pBase = y0 + (tileSz - text.LineHeight) * 0.5f + text.Ascent;
                    UiText.Draw(fg, text, "+", wx - pw * 0.5f, pBase, hovered ? Tx : Tx3, x1 - 2f * scale, (hovered ? 0.95f : 0.6f) * openAlpha);
                }
            }

            if (ha > 0.01f)
            {
                float pad = 3f * scale;
                SpellChrome.DrawBrackets(fg, x0 - pad, y0 - pad, x1 + pad, y1 + pad,
                    9f * scale, 1.5f * scale, Accent, ha * openAlpha);
            }
        }

        DrawCenterHub(skin, bg, fg, small, hubW, hubH, scale, openAlpha, bgOp, pulse, hoveredSpellName, snap.Target, ctxMode);
    }

    private void DrawAssignedWedge(
        VertexBatch bg, VertexBatch fg, GlyphAtlas small, Skin? skin, List<SpellIconQuad> icons,
        SpellbookSnapshot snap, byte ctxMode, bool anim, float elapsed, float scale, float openAlpha, float bgOp,
        int i, bool hovered, float x0, float y0, float x1, float y1, float wx, float wy, float iconSz, float halfIcon,
        uint spellId, byte meta, byte uses, SpellInfo? info, bool showSubBadge, ref string? hoveredSpellName)
    {
        byte rel = SpellRelevance.Allowed;
        if (info != null && ctxMode != 0)
            rel = SpellbookSnapshot.ClassifyRelevance(snap.Target.Kind, info, LookupSpell);

        bool incompatible = ctxMode != 0 && rel == SpellRelevance.Incompatible;
        bool recommended = ctxMode == 2 && rel == SpellRelevance.Recommended && uses > 0;
        bool depleted = uses == 0;
        float recPulse = recommended && anim ? 0.5f + 0.5f * MathF.Sin(elapsed * 5.2f) : 1f;

        float wedgeAlpha = (hovered || recommended ? 1f : (incompatible || depleted) ? 0.48f : 0.94f) * bgOp * openAlpha;
        float iconAlpha = ((incompatible || depleted) ? 0.36f : 1f) * openAlpha;

        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: hovered || recommended, hot: hovered, alpha: wedgeAlpha);

        if (recommended)
        {
            Fill(fg, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, Selected, (0.20f + 0.14f * recPulse) * openAlpha);
            Outline(fg, x0, y0, x1, y1, Accent, (0.85f + 0.15f * recPulse) * openAlpha);
            Outline(fg, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, Accent, (0.60f + 0.30f * recPulse) * openAlpha);
            float rpad = 2f * scale;
            SpellChrome.DrawBrackets(fg, x0 - rpad, y0 - rpad, x1 + rpad, y1 + rpad,
                8f * scale, MathF.Max(1.5f, 1.8f * scale), Accent, (0.72f + 0.28f * recPulse) * openAlpha);
        }
        else if (hovered)
        {
            Outline(fg, x0, y0, x1, y1, Accent, openAlpha);
            Outline(fg, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, Accent, 0.7f * openAlpha);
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
            rightAlign: false, bottomAlign: false, x1, y1, hovered ? Accent : Tx2, 0.95f * openAlpha, scale);

        string metaLetter = MetaMagicDef.ShortLetter(meta);
        if (metaLetter.Length > 0)
        {
            DrawCornerBadge(fg, small, metaLetter, x1 - 2f * scale, y0 + 2f * scale,
                rightAlign: true, bottomAlign: false, x1, y1, Accent2, (depleted ? 0.55f : 1f) * openAlpha, scale);
        }

        if (showSubBadge)
        {
            DrawCornerBadge(fg, small, ">", x0 + 2f * scale, y1 - 2f * scale,
                rightAlign: false, bottomAlign: true, x1, y1, Accent2, (depleted ? 0.55f : 1f) * openAlpha, scale);
        }

        string usesStr = uses < UsesLabels.Length ? UsesLabels[uses] : uses.ToString();
        DrawCornerBadge(fg, small, usesStr, x1 - 2f * scale, y1 - 2f * scale,
            rightAlign: true, bottomAlign: true, x1, y1, depleted ? Tx3 : Tx, (depleted ? 0.65f : 1f) * openAlpha, scale);

        if (hovered)
            hoveredSpellName = FormatHoverLabel(spellId, meta, info);
    }

    private string FormatHoverLabel(uint spellId, byte meta, SpellInfo? info)
    {
        int ver = MetaMagicDef.LabelVersion;
        if (_hoverLabelSpellId != spellId || _hoverLabelMeta != meta || _hoverLabelVer != ver)
        {
            _hoverLabelSpellId = spellId;
            _hoverLabelMeta = meta;
            _hoverLabelVer = ver;
            string baseName = info != null && info.Name.Length > 0 ? info.Name : $"Spell #{spellId}";
            _hoverLabelText = MetaMagicDef.FormatSpellName(baseName, meta);
        }
        return _hoverLabelText;
    }

    private void DrawCenterHub(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small,
                               float hubW, float hubH, float scale, float openAlpha, float bgOp, float pulse,
                               string? hoveredSpellName, TargetSnapshot target, byte ctxMode)
    {
        bool renaming = _renameKind != RenameKind.None;
        bool showTarget = !renaming && ctxMode != 0 && target.Valid && !string.IsNullOrEmpty(target.Name);
        if (renaming)
        {
            hubW = MathF.Max(hubW, 134f * scale);
            hubH = MathF.Max(hubH, small.LineHeight * 2.2f + 16f * scale);
        }
        else if (showTarget)
        {
            hubH = MathF.Max(hubH, small.LineHeight * 2f + 20f * scale);
        }
        bool hubHovered = _hoverHit == -1;
        float hx0 = _cx - hubW * 0.5f;
        float hy0 = _cy - hubH * 0.5f;
        float hx1 = _cx + hubW * 0.5f;
        float hy1 = _cy + hubH * 0.5f;

        SpellChrome.DrawFrame(bg, skin, hx0, hy0, hx1, hy1, (hubHovered || renaming ? 1f : 0.95f) * bgOp * openAlpha);
        if (hubHovered || renaming)
            Outline(fg, hx0, hy0, hx1, hy1, renaming ? Accent : Accent2, 0.85f * openAlpha);

        float bracketAlpha = MathF.Min(1f, (0.7f + 0.3f * pulse) * openAlpha);
        SpellChrome.DrawBrackets(fg, hx0, hy0, hx1, hy1, 8f * scale, 1.5f * scale, Accent, bracketAlpha);

        float pad = 6f * scale;
        if (renaming)
        {
            _smallAtlas = small;
            float ex0 = hx0 + pad;
            float ex1 = hx1 - pad;
            float ey0 = hy0 + 4f * scale;
            float ey1 = ey0 + small.LineHeight + 6f * scale;
            SpellChrome.DrawEdit(bg, skin, ex0, ey0, ex1, ey1, focused: true, alpha: bgOp * openAlpha);
            float tx = ex0 + 4f * scale;
            float tclip = ex1 - 4f * scale;
            _renameTx0 = tx;
            _renameTclip = tclip;
            float tBase = ey0 + 3f * scale + small.Ascent;
            _renameInput.Draw(fg, small, tx, tclip, ey0, ey1, tBase, openAlpha, focused: true);
            string hint = _renameKind == RenameKind.Profile ? "Profile · Enter/Esc" : "Page · Enter/Esc";
            float hw = UiText.Measure(small, hint);
            UiText.Draw(fg, small, hint, _cx - hw * 0.5f, hy1 - 4f * scale - small.LineHeight + small.Ascent, Tx3, hx1 - pad, 0.85f * openAlpha);
            return;
        }

        string title = hoveredSpellName ?? (_inSubMenu ? _subParentName : _pageNames[_activePage]);
        float availW = MathF.Max(8f, hubW - pad * 2f);
        float tw = UiText.Measure(small, title);
        float tX = tw <= availW ? _cx - tw * 0.5f : hx0 + pad;
        float titleBase = hy0 + 5f * scale + small.Ascent;
        ChromeCol titleCol = hoveredSpellName != null ? Tx : Accent;
        UiText.Draw(fg, small, title, tX, titleBase, titleCol, hx1 - pad, openAlpha);

        if (showTarget)
        {
            ChromeCol tgtCol = target.Kind switch
            {
                SpellTargetKind.Hostile => Warn,
                SpellTargetKind.Friend or SpellTargetKind.Self => Accent2,
                _ => Tx2,
            };
            float tgtW = UiText.Measure(small, target.Name);
            float tgtX = tgtW <= availW ? _cx - tgtW * 0.5f : hx0 + pad;
            float tgtBase = hy0 + 5f * scale + small.LineHeight + 1f * scale + small.Ascent;
            UiText.Draw(fg, small, target.Name, tgtX, tgtBase, tgtCol, hx1 - pad, 0.9f * openAlpha);
        }

        if (_inSubMenu)
        {
            int subPages = SubPageCount;
            if (subPages > 1)
            {
                float dotSz = 5f * scale;
                float dotGap = 4f * scale;
                float dotsW = subPages * dotSz + (subPages - 1) * dotGap;
                float dx0 = _cx - dotsW * 0.5f;
                float dy0 = hy1 - dotSz - 6f * scale;
                for (int p = 0; p < subPages; p++)
                {
                    float px0 = dx0 + p * (dotSz + dotGap);
                    bool active = p == _subPage;
                    Fill(fg, px0, dy0, px0 + dotSz, dy0 + dotSz, active ? Accent : Tx2, (active ? 1f : 0.7f) * openAlpha);
                }
            }
            else
            {
                const string backHint = "< Back";
                float bw = UiText.Measure(small, backHint);
                float bx = _cx - bw * 0.5f;
                float bBase = hy1 - 4f * scale - small.LineHeight + small.Ascent;
                UiText.Draw(fg, small, backHint, bx, bBase, hubHovered ? Accent : Tx2, hx1 - pad, 0.9f * openAlpha);
            }
            return;
        }

        float dotSz2 = 5f * scale;
        float dotGap2 = 4f * scale;
        float dotsW2 = PageCount * dotSz2 + (PageCount - 1) * dotGap2;
        float dx02 = _cx - dotsW2 * 0.5f;
        float dy02 = hy1 - dotSz2 - 6f * scale;

        for (int p = 0; p < PageCount; p++)
        {
            float px0 = dx02 + p * (dotSz2 + dotGap2);
            bool active = p == _activePage;
            bool nonEmpty = HasAssignedOnPage(p);
            ChromeCol col = active ? Accent : nonEmpty ? Tx2 : Tx3;
            float alpha = (active ? 1f : nonEmpty ? 0.85f : 0.42f) * openAlpha;
            Fill(fg, px0, dy02, px0 + dotSz2, dy02 + dotSz2, col, alpha);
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

    private void CyclePage(int delta)
    {
        _activePage = RustHost.SpellRadialCyclePage(_activePage, PageCount, delta);
        _pagePulse = AnimOn ? 1f : 0f;
        OnSound?.Invoke(SpellSounds.Scroll);
    }

    private void CycleSubPage(int delta)
    {
        int subPages = SubPageCount;
        if (subPages <= 1) return;
        _subPage = RustHost.SpellRadialCyclePage(_subPage, (byte)subPages, delta);
        _pagePulse = AnimOn ? 1f : 0f;
        _hoverHit = HitTest(_lastMouseX, _lastMouseY);
        OnSound?.Invoke(SpellSounds.Scroll);
    }

    private void UpdateHover(float x, float y, bool playSound)
    {
        int next = HitTest(x, y);
        if (next != _hoverHit)
        {
            _hoverHit = next;
            if (playSound && next >= 0 && next < ActiveWedgeCount)
                OnSound?.Invoke(SpellSounds.Hilite);
        }
    }

    private static float RayBoxDistance(float ux, float uy, float halfW, float halfH)
    {
        float tx = MathF.Abs(ux) > 0.0001f ? halfW / MathF.Abs(ux) : float.MaxValue;
        float ty = MathF.Abs(uy) > 0.0001f ? halfH / MathF.Abs(uy) : float.MaxValue;
        return MathF.Min(tx, ty);
    }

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
        int count = ActiveWedgeCount;
        if (count <= 0) return -1;
        return RustHost.SpellRadialHit(dx, dy, hubR, InfiniteOuterR, (byte)count);
    }

    // ---- persistence ----

    private static string SafeCharKey(string charKey)
        => string.IsNullOrWhiteSpace(charKey) ? "default" : charKey;

    private static bool CanPersist(string charKey)
        => !string.IsNullOrWhiteSpace(charKey)
           && (charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal) < 0 || PlayerIdentity.HasCharacter(charKey));

    private void EnsureLoaded(string charKey)
    {
        string safe = SafeCharKey(charKey);
        if (_profileLoaded && _loadedAdoptions == SpellbookStore.Adoptions && string.Equals(_charKey, safe, StringComparison.Ordinal)) return;
        _charKey = safe;
        _loadedAdoptions = SpellbookStore.Adoptions;
        ActiveProfile = SpellbookStore.LoadActiveProfile(_charKey);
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
                    Meta = MetaMagicDef.IsValidSingle(e.Meta) ? e.Meta : (byte)0,
                    IsSla = e.IsSla,
                };
            }
        }
        _profileLoaded = true;
    }

    private int CollectSlots(Span<CxRadialSlotEntry> buf)
    {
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
        return count;
    }

    private void SaveProfile()
    {
        if (!CanPersist(_charKey)) return;
        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = CollectSlots(buf);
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

    private byte ResolveUsesLeft(SpellbookSnapshot snap, WedgeSlot slot, SpellInfo? info)
    {
        uint masterId = info?.EffectiveMasterId ?? uint.MaxValue;
        byte allowedMeta = 0;
        if (info != null)
        {
            SpellInfo? masterInfo = masterId != info.SpellId ? ResolveSpellInfo(snap, masterId) : info;
            allowedMeta = masterInfo?.AllowedMeta ?? info.AllowedMeta;
        }
        return snap.UsesLeftFor(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, masterId, allowedMeta);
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
}
