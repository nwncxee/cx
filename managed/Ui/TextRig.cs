using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

using CX.Services.Chat.Core.Model;

namespace CX.Ui;

/// <summary>
/// The UI's draw recorder, not a renderer: it owns the glyph atlas (a stb_truetype coverage + distance-field bake, cold) and turns every CX
/// window's draw -- <see cref="DrawBatch"/>, <see cref="DrawPortrait"/>, the icon and skin quads -- into a
/// <see cref="UiDrawList"/> command. A list is drawn by Alloy's GUI pass on Vulkan, or by <see cref="Replay"/> in the
/// engine's own renderer where Alloy stood down. Nothing here decides WHAT to draw.
/// </summary>
public static unsafe partial class TextRig
{
    /// <summary>The UI typeface's <see cref="FontRegistry"/> name: the game's own font, or the embedded DejaVuSans
    /// (third_party/dejavu, Bitstream Vera licence) before the game's content is read. Neither is searched for on the
    /// machine: a per-machine font meant per-machine metrics. Whatever it is bound to only ever decides how TEXT looks --
    /// the chrome's icons come from <see cref="Icons"/>.</summary>
    private const string DefaultFace = FontRegistry.DefaultName;

    /// <summary>The icon source every face draws the <c>icon</c> rows of <see cref="Ranges"/> from: the embedded
    /// DejaVu, so a configured typeface (Windows' Arial has none of these symbols) cannot lose the chrome.</summary>
    private static (string Name, byte[]? Font) Icons => (FontRegistry.EmbeddedName, FontRegistry.Bytes(FontRegistry.EmbeddedName));

    private const float FontPx = 18f;
    private const int AtlasSize = 512, VkAtlasSize = 2048;
    private const int Floats = VertexBatch.Floats;   // x,y,u,v,r,g,b,a

    private static int StartSide => CX.Alloy.Renderer.OnVulkan ? VkAtlasSize : AtlasSize;
    private static bool BuildCpuMips => !CX.Alloy.Renderer.OnVulkan;

    // ponytail: static ranges; dynamic on-demand atlas is the ceiling. Text rows come from the face's own
    // typeface (no CJK -- DejaVu ships none, so CJK is out of scope for v1); icon rows from Icons, always.
    // Chrome glyphs including × (U+00D7, flat close/remove buttons) are icon rows so a custom typeface with
    // a missing or empty-outline Latin-1 symbol cannot hide window controls.
    internal static readonly (int lo, int hi, string name, bool icon)[] Ranges =
    {
        (0x0020, 0x007E, "Basic Latin", false),
        (0x00A0, 0x00D6, "Latin-1", false),
        (0x00D7, 0x00D7, "× close", true),
        (0x00D8, 0x00FF, "Latin-1", false),
        (0x0100, 0x017F, "Latin Extended-A", false),
        (0x0400, 0x04FF, "Cyrillic", false),
        (0x2013, 0x2014, "– — dashes", false),
        (0x2018, 0x201E, "‘ ’ “ ” „ quotes", false),
        (0x2022, 0x2022, "• bullet", false),
        (0x2026, 0x2026, "… ellipsis", false),
        (0x20AC, 0x20AC, "€ euro", false),
        (0x2122, 0x2122, "™ trade mark", false),
        (0x21BB, 0x21BB, "↻ restart", true),
        (0x25B8, 0x25B8, "▸ disclosure", true),
        (0x25BE, 0x25BE, "▾ arrow", true),
        (0x25CF, 0x25CF, "● badge", true),
        (0x2699, 0x2699, "⚙ gear", true),
        (0x2756, 0x2756, "❖ mods", true),
    };

    private static ExtenderLog? _log;
    private static AtlasSheet? _sheet;         // the one bitmap every face lives in; swapped whole on re-bake
    private static string? _defaultName;          // the default typeface
    private static float _bakedPx;             // glyph height the default face was baked at
    internal static float BakedPx => _bakedPx;
    /// <summary>Faces the sheet is baked from; index 0 is the default. Extra faces are appended by <see cref="Face"/>.</summary>
    private static readonly List<FaceRequest> _requests = new();
    /// <summary>Faces asked before <see cref="Init"/>, by a service's Initialize that ran ahead of UiHostService's:
    /// Init puts them in the sheet's first bake.</summary>
    private static readonly List<(string Typeface, float Px, string Owner)> _early = new();

    /// <summary>The default UI face (null until <see cref="Init"/>, or when stbtt is absent under run-demo).</summary>
    public static GlyphAtlas? Atlas => _sheet?.Default;

    /// <summary>A face of the default typeface at <paramref name="px"/>. COLD on a miss: the first request re-bakes
    /// the whole sheet (allocates heavily), so ask in <c>Initialize</c>, never on the present thread. The returned
    /// object is epoch-scoped: re-fetch when <see cref="AtlasEpoch"/> changes. Null when headless or refused.</summary>
    public static GlyphAtlas? Face(float px) => _defaultName == null ? null : Face(_defaultName, px);

    /// <summary>As <see cref="Face(float)"/>, held by <paramref name="owner"/> until it calls <see cref="ReleaseFace(float, string)"/>.</summary>
    public static GlyphAtlas? Face(float px, string owner) => Face(_defaultName ?? DefaultFace, px, owner);

    /// <summary>Hot, alloc-free lookup of an already-baked default-typeface face; null on a miss (never bakes).</summary>
    public static GlyphAtlas? BakedFace(float px)
        => _sheet != null && _defaultName != null && _sheet.TryFace(_defaultName, px, out GlyphAtlas f) ? f : null;

    /// <summary>Hot, alloc-free lookup of an already-baked face of a registry name; null on a miss (never bakes).</summary>
    public static GlyphAtlas? BakedFace(string typeface, float px)
        => _sheet != null && _sheet.TryFace(FontRegistry.Effective(typeface), px, out GlyphAtlas f) ? f : null;

    /// <summary>Hot, alloc-free snapshot of two already-baked default-typeface faces and the atlas epoch read before
    /// the sheet pointer. Both faces always come from the same sheet instance, and a concurrent re-bake can only leave
    /// <paramref name="epoch"/> older than the returned faces (never newer), so the next frame re-syncs cleanly.</summary>
    public static void BakedFacePair(float px1, float px2, out GlyphAtlas? first, out GlyphAtlas? second, out int epoch)
        => BakedFacePair(_defaultName ?? DefaultFace, px1, px2, out first, out second, out epoch);

    /// <summary>As <see cref="BakedFacePair(float, float, out GlyphAtlas?, out GlyphAtlas?, out int)"/> for <paramref name="typeface"/>.</summary>
    public static void BakedFacePair(string typeface, float px1, float px2, out GlyphAtlas? first, out GlyphAtlas? second, out int epoch)
    {
        epoch = System.Threading.Volatile.Read(ref _atlasEpoch);
        AtlasSheet? sheet = System.Threading.Volatile.Read(ref _sheet);
        if (sheet == null)
        {
            first = second = null;
            return;
        }
        string eff = ReferenceEquals(typeface, _defaultName) ? typeface : FontRegistry.Effective(typeface);
        first = sheet.TryFace(eff, px1, out GlyphAtlas f1) ? f1 : sheet.Default;
        second = sheet.TryFace(eff, px2, out GlyphAtlas f2) ? f2 : first;
    }

    /// <summary>A face of the <see cref="FontRegistry"/> name <paramref name="typeface"/> at <paramref name="px"/>;
    /// see <see cref="Face(float)"/>. An unknown or refused name is the default typeface.</summary>
    public static GlyphAtlas? Face(string typeface, float px) => Face(typeface, px, SessionOwner);

    /// <summary>As <see cref="Face(string, float)"/>, held by <paramref name="owner"/> until it calls
    /// <see cref="ReleaseFace(string, float, string)"/>.</summary>
    public static GlyphAtlas? Face(string typeface, float px, string owner)
    {
        lock (_bakeLock)
        {
            if (_log == null) { _early.Add((typeface, px, owner)); return null; }
            GlyphAtlas? f = FaceLocked(typeface, px);
            if (f != null) AddHolder(FontRegistry.Effective(typeface), px, owner);
            return f;
        }
    }

    /// <summary>Queue <paramref name="typeface"/> at <paramref name="px"/> for the next sheet bake (<see cref="WarmStyles"/>
    /// or <see cref="Init"/>) without baking now. Safe before or after <see cref="Init"/>.</summary>
    public static void DeferFace(string typeface, float px) => DeferFace(typeface, px, SessionOwner);

    /// <summary>As <see cref="DeferFace(string, float)"/>, held by <paramref name="owner"/> until released.</summary>
    public static void DeferFace(string typeface, float px, string owner)
    {
        lock (_bakeLock) _early.Add((typeface, px, owner));
    }

    /// <summary>Ensure <paramref name="typeface"/> at both <paramref name="px1"/> and <paramref name="px2"/> are baked,
    /// using at most one sheet re-bake for the pair. Cold: run on the thread pool, never on the present thread.</summary>
    public static void Faces(string typeface, float px1, float px2) => Faces(typeface, px1, px2, SessionOwner);

    /// <summary>As <see cref="Faces(string, float, float)"/>, held by <paramref name="owner"/> until released.</summary>
    public static void Faces(string typeface, float px1, float px2, string owner)
        => FacePair(typeface, px1, px2, owner, out _, out _, out _);

    /// <summary>Ensure the default typeface is baked at both <paramref name="px1"/> and <paramref name="px2"/> in at
    /// most one sheet re-bake, held by <paramref name="owner"/>, returning both faces and the atlas epoch from the same
    /// live sheet under the bake lock so a second-face re-bake or background bake cannot split their UVs or epoch.</summary>
    public static void FacePair(float px1, float px2, string owner, out GlyphAtlas? first, out GlyphAtlas? second, out int epoch)
        => FacePair(_defaultName ?? DefaultFace, px1, px2, owner, out first, out second, out epoch);

    /// <summary>As <see cref="FacePair(float, float, string, out GlyphAtlas?, out GlyphAtlas?, out int)"/> for <paramref name="typeface"/>.</summary>
    public static void FacePair(string typeface, float px1, float px2, string owner, out GlyphAtlas? first, out GlyphAtlas? second, out int epoch)
        => FacePairCore(typeface, px1, px2, owner,
                        static (sheet, req) => sheet.TryAppendFace(req, out _, out _),
                        Rebake,
                        out first, out second, out epoch);

    internal static void FacePairCore(string typeface, float px1, float px2, string owner,
                                      Func<AtlasSheet, FaceRequest, bool> tryAppend, Func<bool> rebake,
                                      out GlyphAtlas? first, out GlyphAtlas? second, out int epoch)
    {
        lock (_bakeLock)
        {
            if (_log == null)
            {
                _early.Add((typeface, px1, owner));
                _early.Add((typeface, px2, owner));
                first = second = null;
                epoch = _atlasEpoch;
                return;
            }
            if (_sheet == null && _batchDepth == 0)
            {
                first = second = null;
                epoch = _atlasEpoch;
                return;
            }
            string eff = FontRegistry.Effective(typeface);
            byte[]? bytes = FontRegistry.Bytes(eff);
            if (bytes != null)
            {
                int added = 0;
                var addedReqs = new List<FaceRequest>(2);
                for (int i = 0; i < 2; i++)
                {
                    float px = i == 0 ? px1 : px2;
                    if ((_sheet != null && _sheet.TryFace(eff, px, out _)) || Requested(eff, px)) continue;
                    var req = new FaceRequest(eff, bytes, px, Index: FontRegistry.Index(eff));
                    _requests.Add(req);
                    addedReqs.Add(req);
                    added++;
                }
                if (added > 0)
                {
                    if (_batchDepth > 0)
                    {
                        _batchAppends.AddRange(addedReqs);
                        _batchDirty = true;
                        AddHolder(eff, px1, owner);
                        AddHolder(eff, px2, owner);
                        first = second = null;
                        epoch = _atlasEpoch;
                        return;
                    }
                    bool appended = _sheet != null;
                    foreach (FaceRequest r in addedReqs)
                        if (appended && !tryAppend(_sheet!, r)) { appended = false; break; }
                    if (!appended && !rebake())
                    {
                        for (int i = addedReqs.Count - 1; i >= 0; i--)
                        {
                            FaceRequest r = addedReqs[i];
                            if (_sheet != null && _sheet.TryFace(r.Typeface, r.Px, out _)) continue;
                            for (int k = _requests.Count - 1; k >= 1; k--)
                                if (_requests[k].Typeface == r.Typeface && _requests[k].Px == r.Px && _requests[k].IconsOnly == r.IconsOnly)
                                { _requests.RemoveAt(k); break; }
                        }
                    }
                }
            }
            AtlasSheet? sheet = _sheet;
            epoch = _atlasEpoch;
            if (sheet == null)
            {
                first = second = null;
                return;
            }
            if (sheet.TryFace(eff, px1, out GlyphAtlas f1))
            {
                AddHolder(eff, px1, owner);
                first = f1;
            }
            else
            {
                first = sheet.Default;
            }
            if (sheet.TryFace(eff, px2, out GlyphAtlas f2))
            {
                AddHolder(eff, px2, owner);
                second = f2;
            }
            else
            {
                second = first;
            }
        }
    }

    /// <summary>Holds <paramref name="typeface"/> at <paramref name="px"/> for <paramref name="owner"/>, as
    /// <see cref="Face(string, float, string)"/> does: true when the face is baked, or asked ahead of the sheet and so in its
    /// first bake; false when headless or refused. Cold, a miss bakes.</summary>
    public static bool Hold(string typeface, float px, string owner)
    {
        lock (_bakeLock)
        {
            if (Face(typeface, px, owner) != null || _log == null) return true;
            if (_batchDepth <= 0) return false;
            string eff = FontRegistry.Effective(typeface);
            if (FontRegistry.Bytes(eff) == null) return false;
            AddHolder(eff, px, owner);
            return true;
        }
    }

    /// <summary>Whether the sheet's bake list carries <paramref name="typeface"/> at <paramref name="px"/>, baked or not.
    /// For the self-checks.</summary>
    internal static bool Asks(string typeface, float px)
    {
        lock (_bakeLock) return Requested(FontRegistry.Effective(typeface), px);
    }

    /// <summary>Whether a text face request carries <paramref name="typeface"/>, already effective, at <paramref name="px"/>;
    /// under <see cref="_bakeLock"/>.</summary>
    private static bool Requested(string typeface, float px) =>
        _requests.Exists(r => !r.IconsOnly && r.Typeface == typeface && r.Px == px);

    /// <summary>Marks <paramref name="owner"/> a holder of the effective <paramref name="typeface"/> at <paramref name="px"/>;
    /// under <see cref="_bakeLock"/>.</summary>
    private static void AddHolder(string typeface, float px, string owner)
    {
        if (!_holders.TryGetValue((typeface, px), out HashSet<string>? who)) _holders[(typeface, px)] = who = new HashSet<string>(StringComparer.Ordinal);
        who.Add(owner);
    }

    /// <summary>The holder of a face asked for with no owner: it is held for the session.</summary>
    private const string SessionOwner = "";
    private const string StyleOwner = "styles";

    private sealed class StyleHolderState
    {
        public readonly HashSet<(string Typeface, float Px)> Held = new();
    }
    private static readonly StyleHolderState _styleState = new();

    /// <summary>The owners holding each extra face. A face whose last owner lets go leaves the sheet at the next bake.</summary>
    private static readonly Dictionary<(string Typeface, float Px), HashSet<string>> _holders = new();

    /// <summary>Serialises the cold mutators of <see cref="_requests"/> (<see cref="Face(string, float)"/>,
    /// <see cref="ReleaseFace"/>, <see cref="SetFont"/>): the input thread and a pool-thread peak-face re-request
    /// can otherwise interleave on the list mid-bake.</summary>
    private static readonly object _bakeLock = new();
    private static int _batchDepth;
    private static bool _batchDirty, _batchFullRebake, _batchFontChanged, _batchLastOk = true, _batchHaveReq0;
    private static float _batchPrevPx;
    private static FaceRequest _batchPrevReq0;
    private static readonly List<FaceRequest> _batchAppends = new();

    /// <summary>Begin a nested mutation batch under <see cref="_bakeLock"/>: font/face mutations mark dirty without
    /// baking until the outermost <see cref="EndBatch"/> runs.</summary>
    public static void BeginBatch()
    {
        lock (_bakeLock)
        {
            if (_batchDepth == 0)
            {
                _batchLastOk = true;
                _batchPrevPx = _bakedPx;
                _batchHaveReq0 = _requests.Count > 0;
                if (_batchHaveReq0) _batchPrevReq0 = _requests[0];
            }
            _batchDepth++;
        }
    }

    /// <summary>Close one <see cref="BeginBatch"/> scope; the outermost call executes at most one bake or incremental
    /// shelf-append if dirty and dispatches any deferred <see cref="FontChanged"/>.</summary>
    public static bool EndBatch()
    {
        bool ok = true;
        lock (_bakeLock)
        {
            if (_batchDepth <= 0) return true;
            if (--_batchDepth > 0) return _batchLastOk;
            if (!_batchDirty) return true;
            bool full = _batchFullRebake;
            bool fireFontChanged = _batchFontChanged;
            _batchDirty = false;
            _batchFullRebake = false;
            _batchFontChanged = false;
            if (_sheet == null)
            {
                if (_log != null && _requests.Count > 0)
                {
                    _sheet = FirstSheet(_log);
                    _log.Info(_sheet != null ? "TextRig: atlas ready" : "TextRig: atlas bake unavailable");
                }
                ok = _sheet != null;
            }
            else if (full)
            {
                ok = Rebake();
                if (!ok && _batchHaveReq0 && _requests.Count > 0)
                {
                    _requests[0] = _batchPrevReq0;
                    _bakedPx = _batchPrevPx;
                }
            }
            else if (_batchAppends.Count > 0)
            {
                for (int i = 0; i < _batchAppends.Count; i++)
                {
                    if (_sheet.TryAppendFace(_batchAppends[i], out _, out _)) continue;
                    ok = Rebake();
                    break;
                }
                if (!ok)
                {
                    foreach (FaceRequest r in _batchAppends)
                    {
                        if (_sheet.TryFace(r.Typeface, r.Px, out _)) continue;
                        for (int k = _requests.Count - 1; k >= 1; k--)
                            if (_requests[k].Typeface == r.Typeface && _requests[k].Px == r.Px && _requests[k].IconsOnly == r.IconsOnly)
                                _requests.RemoveAt(k);
                        _holders.Remove((r.Typeface, r.Px));
                    }
                }
            }
            _batchAppends.Clear();
            _batchLastOk = ok;
            if (ok && fireFontChanged) FontChanged?.Invoke();
        }
        return ok;
    }

    private static GlyphAtlas? FaceLocked(string typeface, float px)
    {
        if ((_sheet == null && _batchDepth == 0) || _log == null) return null;
        typeface = FontRegistry.Effective(typeface);
        if (_sheet != null && _sheet.TryFace(typeface, px, out GlyphAtlas f)) return f;
        byte[]? bytes = FontRegistry.Bytes(typeface);
        if (bytes == null) return null;
        var req = new FaceRequest(typeface, bytes, px, Index: FontRegistry.Index(typeface));
        if (_batchDepth > 0)
        {
            if (!Requested(typeface, px))
            {
                _requests.Add(req);
                _batchAppends.Add(req);
                _batchDirty = true;
            }
            return null;
        }
        _requests.Add(req);
        if (_sheet != null && _sheet.TryAppendFace(req, out _, out _))
            return _sheet.TryFace(typeface, px, out f) ? f : null;
        if (!Rebake()) { _requests.RemoveAt(_requests.Count - 1); return null; }
        return _sheet != null && _sheet.TryFace(typeface, px, out f) ? f : null;
    }

    /// <summary>The icon font's icon rows alone at <paramref name="px"/> -- the main-menu gear's sprite face,
    /// past <see cref="AtlasMaxPx"/> where no text face is ever requested. Cold: appends into the live sheet when
    /// space remains, else re-bakes, and a new px drops previous icon-only requests on re-bake. Null when headless or refused.</summary>
    public static GlyphAtlas? IconFace(float px)
    {
        lock (_bakeLock)
        {
            if ((_sheet == null && _batchDepth == 0) || _log == null) return null;
            (string name, byte[]? font) = Icons;
            if (font == null) return null;
            if (_sheet != null && _sheet.TryFace(name, px, out GlyphAtlas f)) return f;
            var req = new FaceRequest(name, font, px, IconsOnly: true);
            if (_batchDepth > 0)
            {
                for (int i = _requests.Count - 1; i >= 1; i--) if (_requests[i].IconsOnly) _requests.RemoveAt(i);
                for (int i = _batchAppends.Count - 1; i >= 0; i--) if (_batchAppends[i].IconsOnly) _batchAppends.RemoveAt(i);
                _requests.Add(req);
                _batchAppends.Add(req);
                _batchDirty = true;
                return null;
            }
            if (_sheet != null && _sheet.TryAppendFace(req, out _, out _))
            {
                for (int i = _requests.Count - 1; i >= 1; i--) if (_requests[i].IconsOnly) _requests.RemoveAt(i);
                _requests.Add(req);
                return _sheet.TryFace(name, px, out f) ? f : null;
            }
            for (int i = _requests.Count - 1; i >= 1; i--) if (_requests[i].IconsOnly) _requests.RemoveAt(i);
            _requests.Add(req);
            if (!Rebake()) { _requests.RemoveAt(_requests.Count - 1); return null; }
            return _sheet != null && _sheet.TryFace(name, px, out f) ? f : null;
        }
    }

    /// <summary>Hot, alloc-free lookup of an already-baked <see cref="IconFace"/>; null on a miss (never bakes).</summary>
    public static GlyphAtlas? BakedIconFace(float px)
        => _sheet != null && _sheet.TryFace(Icons.Name, px, out GlyphAtlas f) ? f : null;

    /// <summary><paramref name="owner"/> no longer needs its face of <paramref name="typeface"/> at <paramref name="px"/>. When no
    /// owner holds it, the sheet stops carrying it from the next re-bake on, and one asked ahead of the sheet stays out of its
    /// first bake. Cold; no bake of its own -- the face stays usable until then. The default face (index 0) is never dropped.</summary>
    public static void ReleaseFace(string typeface, float px, string owner)
    {
        typeface = FontRegistry.Effective(typeface);
        lock (_bakeLock)
        {
            _early.RemoveAll(e => e.Owner == owner && e.Px == px && FontRegistry.Effective(e.Typeface) == typeface);
            ReleaseHolderLocked(typeface, px, owner);
        }
    }

    private static void ReleaseHolderLocked(string typeface, float px, string owner)
    {
        if (_holders.TryGetValue((typeface, px), out HashSet<string>? who))
        {
            who.Remove(owner);
            if (who.Count > 0) return;
            _holders.Remove((typeface, px));
        }
        for (int i = _requests.Count - 1; i >= 1; i--)
            if (_requests[i].Typeface == typeface && _requests[i].Px == px) _requests.RemoveAt(i);
    }

    /// <summary>As <see cref="ReleaseFace(string, float, string)"/> for the default typeface.</summary>
    public static void ReleaseFace(float px, string owner) => ReleaseFace(_defaultName ?? DefaultFace, px, owner);

    /// <summary>Raised COLD after <see cref="SetFont"/> swaps in a re-baked sheet, so a face derived from the UI size
    /// (the floaty peak face) can re-request itself at the new height. ponytail: that re-request is a second full
    /// bake per slider tick; folding derived sizes into the first bake is the upgrade if the tick ever feels slow.</summary>
    public static event Action? FontChanged;

    /// <summary>Raised after EVERY sheet swap (a UI font or typeface set, any element's or window's new face), on the
    /// baking thread, inside the bake lock: every face's UVs moved, so an owner of cached glyph geometry rebuilds.</summary>
    public static event Action? Rebaked;

    /// <summary>Baked faces of a registry name, for <c>/knobs</c>.</summary>
    private static int FacesOf(string name)
    {
        int n = 0;
        lock (_bakeLock) for (int i = 0; i < _requests.Count; i++) if (_requests[i].Typeface == name) n++;
        return n;
    }

    /// <summary>Bake <see cref="_requests"/> into a fresh sheet and swap it in; on refusal the old sheet stays.
    /// Every face's UVs move, so one epoch bump invalidates all cached glyph geometry.</summary>
    private static bool Rebake()
    {
        int addedStart = AddStyleFaces();
        int side = StartSide;
        bool mips = BuildCpuMips;
        AtlasSheet? baked = AtlasSheet.Bake(_requests, Ranges, Icons, side, _log!, mips);
        if (baked == null && _requests.Count > addedStart)
        {
            for (int i = addedStart; i < _requests.Count; i++)
            {
                var key = (_requests[i].Typeface, _requests[i].Px);
                _styleState.Held.Remove(key);
                if (_holders.TryGetValue(key, out HashSet<string>? who)) { who.Remove(StyleOwner); if (who.Count == 0) _holders.Remove(key); }
            }
            _requests.RemoveRange(addedStart, _requests.Count - addedStart);   // a style's face must not sink the bake that was asked for
            baked = AtlasSheet.Bake(_requests, Ranges, Icons, side, _log!, mips);
        }
        if (baked == null) return false;
        System.Threading.Volatile.Write(ref _sheet, baked);
        System.Threading.Interlocked.Increment(ref _atlasEpoch);    // the atlas re-uploads, and cached-geometry consumers rebuild: their glyph UVs went stale
        Rebaked?.Invoke();
        return true;
    }

    /// <summary>Request each face of <see cref="_early"/> that no request carries yet, held by its owner, under
    /// <see cref="_bakeLock"/>.</summary>
    private static void AddEarlyFaces()
    {
        foreach (var (asked, px, owner) in _early)
        {
            string typeface = FontRegistry.Effective(asked);
            if (FontRegistry.Bytes(typeface) is not byte[] bytes) continue;
            if (!Requested(typeface, px)) _requests.Add(new FaceRequest(typeface, bytes, px, Index: FontRegistry.Index(typeface)));
            AddHolder(typeface, px, owner);
        }
        _early.Clear();
    }

    /// <summary>Reconcile declared styles' faces under <see cref="_bakeLock"/>, dropping stale scale faces.</summary>
    private static int AddStyleFaces()
    {
        var want = new List<(string Typeface, float Px)>();
        TextStyle.Wanted(want);
        var next = new HashSet<(string Typeface, float Px)>();
        foreach (var (typeface, px) in want)
        {
            string eff = FontRegistry.Effective(typeface);
            if (FontRegistry.Bytes(eff) != null) next.Add((eff, px));
        }
        var stale = new List<(string Typeface, float Px)>();
        foreach (var key in _styleState.Held)
            if (!next.Contains(key)) stale.Add(key);
        foreach (var key in stale)
        {
            ReleaseHolderLocked(key.Typeface, key.Px, StyleOwner);
            _styleState.Held.Remove(key);
        }
        int addedStart = _requests.Count;
        foreach (var (typeface, px) in next)
        {
            if (!Requested(typeface, px) && FontRegistry.Bytes(typeface) is byte[] bytes)
                _requests.Add(new FaceRequest(typeface, bytes, px, Index: FontRegistry.Index(typeface)));
            AddHolder(typeface, px, StyleOwner);
            _styleState.Held.Add((typeface, px));
        }
        return addedStart;
    }

    /// <summary>Cold, once every service has declared its styles: one bake for every style face the sheet lacks, so
    /// a window or menu opening later finds its face baked instead of re-baking the sheet on the frame it opens.</summary>
    public static void WarmStyles()
    {
        lock (_bakeLock)
        {
            if ((_sheet == null && _batchDepth == 0) || _log == null) return;
            int before = _requests.Count;
            AddEarlyFaces();
            if (_batchDepth > 0)
            {
                if (_requests.Count > before) { _batchDirty = true; _batchFullRebake = true; }
                return;
            }
            if (_requests.Count > before) { Rebake(); return; }
            var want = new List<(string Typeface, float Px)>();
            TextStyle.Wanted(want);
            foreach (var (typeface, px) in want)
                if (!_sheet!.TryFace(typeface, px, out _)) { Rebake(); return; }
        }
    }

    /// <summary>Injected log (set in <see cref="Init"/>); the chat draw path reads it via this.</summary>
    internal static ExtenderLog? Log => _log;

    /// <summary>Bumped on every atlas re-bake (<see cref="SetFont"/>), so a cached-geometry consumer
    /// (the attribution overlay) can tell its glyph UVs went stale and rebuild.</summary>
    internal static int AtlasEpoch => _atlasEpoch;
    private static volatile int _atlasEpoch;

    /// <summary>Incremental shelf-append sequence of the current sheet (0 when headless), so cached-geometry
    /// consumers detect newly appended faces that did not trigger a full <see cref="AtlasEpoch"/> bump.</summary>
    internal static int SheetPatchSeq => System.Threading.Volatile.Read(ref _sheet)?.PatchSeq ?? 0;

    /// <summary>The frame's viewport (px), sampled once per present by the frame host (<see cref="SampleViewport"/>)
    /// and read by every UI draw and by cold consumers (the settings window clamps itself on-screen with these).
    /// 0 until the first frame draws.</summary>
    public static volatile int ViewportW, ViewportH;

    /// <summary>Publish the frame's viewport into <see cref="ViewportW"/>/<see cref="ViewportH"/> once per present,
    /// before the window roll-call: the screen Alloy's GUI pass draws into when Alloy renders, else the engine's live
    /// GL viewport. A no-op off-device, where the pair stays 0.</summary>
    public static void SampleViewport()
    {
        if (CX.Alloy.Renderer.On && CX.Alloy.GuiPass.Screen(out int w, out int h)) { ViewportW = w; ViewportH = h; return; }
        if (_log == null || !Gl.Init(_log) || Gl.GetIntegerv == null) return;
        int* vp = stackalloc int[4];
        Gl.GetIntegerv(Gl.VIEWPORT, vp);
        ViewportW = vp[2]; ViewportH = vp[3];
    }

    public static bool Ready => _sheet != null;

    /// <summary>Where the draws below go: a frame's list while a roll-call records it, else drawn at once.</summary>
    private sealed class RecordState
    {
        public UiDrawList? Into;
        public readonly UiDrawList Now = new();
        /// <summary>The scene test every draw below is stamped with (<see cref="Anchor"/>); <c>Occl</c> false = none.</summary>
        public UiCmd Stamp;
    }

    private static readonly RecordState _record = new();

    /// <summary>Send every draw below into <paramref name="into"/> until the next call; null draws each at once.
    /// The roll-call's thread only.</summary>
    public static void Record(UiDrawList? into) { _record.Into = into; _record.Stamp.Occl = false; _record.Stamp.CircleClip = false; }

    /// <summary>Anchor every draw below to world point <paramref name="world"/>, shown at UI pixel (<paramref name="ax"/>,
    /// <paramref name="ay"/>): where the world frame covers it, the draws fade to <paramref name="hidden"/> of their alpha.
    /// 1 or more, or <see cref="Unanchor"/>, is no test. Only Alloy's frame has the depth to test against.</summary>
    public static void Anchor(Vector3 world, float ax, float ay, float hidden)
    {
        ref UiCmd s = ref _record.Stamp;
        s.Occl = hidden < 1f;
        s.Hidden = hidden < 0f ? 0f : hidden; s.Wx = world.X; s.Wy = world.Y; s.Wz = world.Z; s.Ax = ax; s.Ay = ay;
    }

    /// <summary>The draws below are anchored to nothing.</summary>
    public static void Unanchor() => _record.Stamp.Occl = false;

    /// <summary>Clip every draw below to the circle centred at (<paramref name="cx"/>, <paramref name="cy"/>) with radius
    /// <paramref name="radius"/> (top-left screen px; 1 px smooth antialiased edge). Non-positive radius or
    /// <see cref="UnclipCircle"/> turns it off. Works on both Vulkan (Alloy) and OpenGL (vanilla).</summary>
    public static void CircleClip(float cx, float cy, float radius)
    {
        ref UiCmd s = ref _record.Stamp;
        s.CircleClip = radius > 0f;
        s.CircleX = cx; s.CircleY = cy; s.CircleR = radius > 0f ? radius : 0f;
    }

    /// <summary>End the active circular clip.</summary>
    public static void UnclipCircle() => _record.Stamp.CircleClip = false;

    /// <summary>Record one draw, or with no list open replay it now. Hot, zero-alloc.</summary>
    private static void Add(in UiCmd c, ReadOnlySpan<float> verts, int count, ReadOnlySpan<int> rows = default)
    {
        RecordState r = _record;
        UiCmd cmd = c;
        if (r.Stamp.Occl)
        {
            cmd.Occl = true; cmd.Hidden = r.Stamp.Hidden;
            cmd.Wx = r.Stamp.Wx; cmd.Wy = r.Stamp.Wy; cmd.Wz = r.Stamp.Wz; cmd.Ax = r.Stamp.Ax; cmd.Ay = r.Stamp.Ay;
        }
        if (r.Stamp.CircleClip)
        {
            cmd.CircleClip = true; cmd.CircleX = r.Stamp.CircleX; cmd.CircleY = r.Stamp.CircleY; cmd.CircleR = r.Stamp.CircleR;
        }
        if (r.Into != null) { r.Into.Add(cmd, verts, count, rows); return; }
        r.Now.Reset(ViewportW, ViewportH);
        r.Now.Add(cmd, verts, count, rows);
        if (CX.Alloy.Renderer.OnVulkan) CX.Alloy.GuiPassVk.ReplayNow(r.Now, _log!);
        else Replay(r.Now);
    }

    /// <summary>The texture a UI draw of engine texture <paramref name="engineTid"/> samples: Alloy's own when Alloy
    /// renders (the upload funnel adopted it), else the engine's. 0 stays 0. Game thread.</summary>
    internal static int Own(int engineTid)
        => engineTid > 0 && CX.Alloy.Renderer.On ? CX.Alloy.OwnedTextures.Draw(engineTid) : engineTid;

    /// <summary>Resolved once: the portrait path runs per drawn plate, so the lazy resolve's compare does not
    /// belong in it. Null when the client does not export the resman getter.</summary>
    internal static readonly AurTextureGetFn _aurGet = EngineFn.AurTextureGet;

    /// <summary>Cold init: load the font and bake the atlas (incl. its solid-white chrome texel). No renderer exists
    /// yet: the sheet is uploaded on the first frame that draws it.</summary>
    public static void Init(ExtenderLog log)
    {
        lock (_bakeLock)
        {
            _log = log;
            if (_sheet != null || _defaultName != null) return;   // idempotent: probe and ChatService may both call
            FontRegistry.Load(log);
            KnobSurface.Note(() => FontRegistry.Report(FacesOf));
            byte[]? bytes = FontRegistry.Bytes(DefaultFace);
            if (bytes == null) { log.Info("TextRig: no default font (embedded DejaVuSans missing from the image)"); return; }
            _defaultName = DefaultFace;
            _bakedPx = FontPx;
            _requests.Add(new FaceRequest(DefaultFace, bytes, FontPx, Index: FontRegistry.Index(DefaultFace)));
            AddEarlyFaces();
            if (_batchDepth > 0)
            {
                _batchDirty = true;
                _batchFullRebake = true;
                return;
            }
            _sheet = FirstSheet(log);
            log.Info(_sheet != null ? "TextRig: atlas ready" : "TextRig: atlas bake unavailable");
        }
    }

    /// <summary>The bindings <c>default</c> falls back through when the first bake refuses its font: the load-time one
    /// (the embedded font or <c>font.default=</c>), then the embedded font itself.</summary>
    private static readonly string[] FallbackBindings = { DefaultFace, FontRegistry.EmbeddedName };

    /// <summary>The first sheet, baked from <see cref="_requests"/>. A <c>ui.typeface</c> or <c>font.default=</c> font the
    /// bake refuses does not leave the UI without a sheet: <c>default</c> is rebound down <see cref="FallbackBindings"/>
    /// and baked again, so the knob may say a name the screen does not show -- logged, and said in a dialog.</summary>
    private static AtlasSheet? FirstSheet(ExtenderLog log)
    {
        AtlasSheet? Bake() => FirstBake(_requests, r => AtlasSheet.Bake(r, Ranges, Icons, StartSide, log, BuildCpuMips));
        AtlasSheet? sheet = Bake();
        if (sheet != null) return sheet;
        string asked = _typeface;
        string why = (RustHost.BitmapFontIs(_requests[0].Font) ? null : Sfnt.RefusalForStb(_requests[0].Font, _requests[0].Index)) ?? "its glyphs could not be drawn";
        sheet = RescueBake(FallbackBindings, Rebind, Bake, out string? drawn);
        if (sheet == null) return null;
        log.Always($"TextRig: the first bake refused typeface {asked} ({why}); drawing the {drawn} font instead");
        OsDialog.Warn(log, RefusedFontText(asked == DefaultFace ? "font.default" : UiKnobs.Typeface.V, why));
        return sheet;
    }

    /// <summary>The longest font name the refused-font dialog shows.</summary>
    private const int DialogNameChars = 64;

    /// <summary>What the dialog says when the UI's font is refused. <paramref name="name"/> may be a font's own text, so it
    /// is shown without control characters and cut to <see cref="DialogNameChars"/>; <paramref name="why"/> is CX's words.
    /// No file path: a dialog gets screenshotted, and the path is in cx.log.</summary>
    internal static string RefusedFontText(string name, string why)
    {
        string shown = string.Concat(name.Where(c => !char.IsControl(c)).Take(DialogNameChars));
        return $"The UI font \"{shown}\" is not valid and cannot be used: {why}.\n\n"
             + "The built-in font is used instead. To stop this message, pick another font under Typeface in the CX settings "
             + "(the gear in the Options menu).\n\nDetails are in cx.log.";
    }

    /// <summary>Bind <c>default</c> to <paramref name="name"/> and point its requests there. False when that is unknown,
    /// refused, or the very font the requests already hold, which the bake has just refused.</summary>
    private static bool Rebind(string name)
    {
        if (!FontRegistry.Bind(name) || FontRegistry.Bytes(DefaultFace) is not byte[] bytes) return false;
        _typeface = DefaultFace;
        if (ReferenceEquals(bytes, _requests[0].Font)) return false;
        Retarget(bytes, FontRegistry.Index(DefaultFace));
        return true;
    }

    /// <summary>After a refused first bake: <paramref name="bake"/> again on each of <paramref name="bindings"/> that
    /// <paramref name="rebind"/> says is another font, until one gives a sheet; <paramref name="drawn"/> names it.</summary>
    internal static T? RescueBake<T>(string[] bindings, Func<string, bool> rebind, Func<T?> bake, out string? drawn) where T : class
    {
        foreach (string name in bindings)
        {
            if (!rebind(name)) continue;
            if (bake() is T sheet) { drawn = name; return sheet; }
        }
        drawn = null;
        return null;
    }

    /// <summary>The first sheet: <paramref name="bake"/> over <paramref name="reqs"/>, and when that refuses, over the
    /// default face alone, so an early face cannot sink it. With no sheet either way the early faces stay asked.</summary>
    internal static T? FirstBake<T>(List<FaceRequest> reqs, Func<List<FaceRequest>, T?> bake) where T : class
    {
        T? sheet = bake(reqs);
        if (sheet == null && reqs.Count > 1)
        {
            List<FaceRequest> early = reqs.GetRange(1, reqs.Count - 1);
            reqs.RemoveRange(1, early.Count);
            sheet = bake(reqs);
            if (sheet == null) reqs.AddRange(early);
        }
        return sheet;
    }

    /// <summary>The <c>ui.font</c> ladder (spec §4.2 Units): 6-32 pt, every point; 1 pt = 1 design px before GUI scale.</summary>
    public const int MinFontPx = 6, MaxFontPx = 32;
    /// <summary>Atlas-bake ceiling. Above the slider max so the game's UI scale can push the effective px past
    /// 32 (effective = font * GUIScale) without the slider itself going that high; caps the atlas size.</summary>
    public const float AtlasMaxPx = 96f;

    /// <summary>A face size at the GUI scale, clamped like the UI atlas: <paramref name="fontPx"/>, or <c>ui.font</c>
    /// when 0 (a window / menu following the UI size), × <see cref="Metrics.GameUiScale"/>.</summary>
    public static float FacePx(int fontPx)
        => RustHost.UiTextFacePxScaled(fontPx, UiKnobs.Font.V, Metrics.GameUiScale);

    /// <summary>Re-bake the atlas at a new glyph height (cold, on a settings change) and flag the sheet for
    /// re-upload next frame. Returns false when the bake is refused (old sheet and height kept).</summary>
    public static bool SetFont(float px)
    {
        if (_log == null) return true;
        if (!RustHost.UiTextSetFontClampCheck(px, _bakedPx, out px)) return true;   // integer-ish sizes: ignore sub-pixel churn
        lock (_bakeLock)   // reentrant: FontChanged's peak-face re-request takes it again
        {
            if ((_sheet == null && _batchDepth == 0) || _requests.Count == 0) return true;
            BeginBatch();
            _requests[0] = _requests[0] with { Px = px };
            _bakedPx = px;
            _batchDirty = true;
            _batchFullRebake = true;
            if (_sheet != null) FontChanged?.Invoke();
            else _batchFontChanged = true;
            return EndBatch();
        }
    }

    /// <summary>The <see cref="FontRegistry"/> name <c>default</c> is bound to for the UI (<c>ui.typeface</c>); "default"
    /// is the load-time binding.</summary>
    private static string _typeface = FontRegistry.DefaultName;

    /// <summary>Rebind <c>default</c> to <paramref name="name"/> and re-bake every default-typeface face on its
    /// bytes (cold, on a settings change). The icon rows still come from the embedded font. A font stbtt refuses
    /// keeps the old sheet AND the old binding, so the knob may say a name the screen does not show -- logged.</summary>
    public static void SetTypeface(string name)
    {
        lock (_bakeLock)
        {
            if ((_sheet == null && _batchDepth == 0) || _log == null || _requests.Count == 0) return;
            if (name.Equals(_typeface, StringComparison.OrdinalIgnoreCase)) return;
            string prev = _typeface;
            byte[] prevFont = _requests[0].Font;
            int prevIndex = _requests[0].Index;
            if (!FontRegistry.Bind(name)) { _log.Info($"TextRig: typeface {name} unknown or refused; keeping {prev}"); return; }
            byte[]? bytes = FontRegistry.Bytes(DefaultFace);
            if (bytes == null) return;
            _typeface = name;
            if (ReferenceEquals(bytes, prevFont)) return;
            BeginBatch();
            Retarget(bytes, FontRegistry.Index(DefaultFace));
            _batchDirty = true;
            _batchFullRebake = true;
            if (_sheet != null) FontChanged?.Invoke();
            else _batchFontChanged = true;
            bool ok = EndBatch();
            if (ok && _sheet != null) { _log.Info($"TextRig: typeface -> {name}"); return; }
            if (!ok)
            {
                _log.Info($"TextRig: typeface {name} refused by the bake; keeping {prev}");
                FontRegistry.Bind(prev); _typeface = prev;
                Retarget(prevFont, prevIndex);
            }
        }
    }

    /// <summary>Re-reads every face the sheet is baked from, the default's binding included, and re-bakes when any font
    /// changed under its name: the content was read, or the module's brought or took a family. A font the bake refuses is
    /// dropped (<see cref="FontRegistry.Refuse"/>) and the rest baked without it, so one bad file in a hak neither keeps the
    /// UI on its old fonts nor sinks every later bake. <paramref name="renamed"/> re-bakes though no font changed: a name
    /// now stands for another font, and every owner of a face has to ask again. Cold, main thread.</summary>
    public static void Refont(bool renamed = false)
    {
        lock (_bakeLock)
        {
            if ((_sheet == null && _batchDepth == 0) || _log == null || _requests.Count == 0) return;
            List<FaceRequest> before = new(_requests);
            if (!Reread() && !renamed) return;
            bool ok = BakeWithoutRefused(BakeAll, () => RefusedFonts(before), DropFont, () => Reread());
            if (ok) { if (_sheet != null) _log.Info("TextRig: the content's fonts changed; sheet re-baked"); return; }
            for (int i = 0; i < _requests.Count; i++)
                if (before.FindIndex(b => b.Typeface == _requests[i].Typeface && b.Px == _requests[i].Px && b.IconsOnly == _requests[i].IconsOnly) is >= 0 and int at)
                    _requests[i] = before[at];
            _log.Always("TextRig: the content's fonts changed but the re-bake was refused; the old sheet stays");
        }
    }

    /// <summary>Points every request at the font its name draws now. False when none moved. Under <see cref="_bakeLock"/>.</summary>
    private static bool Reread()
    {
        if (!FontRegistry.Bind(_typeface)) { FontRegistry.Bind(DefaultFace); _typeface = DefaultFace; }   // its family left with the content
        bool moved = false;
        for (int i = 0; i < _requests.Count; i++)
        {
            FaceRequest r = _requests[i];
            if (r.IconsOnly) continue;
            if (FontRegistry.Bytes(r.Typeface) is not byte[] b || b.AsSpan().SequenceEqual(r.Font)) continue;   // the same font re-read is no change
            _requests[i] = r with { Font = b, Index = FontRegistry.Index(r.Typeface) };
            moved = true;
        }
        return moved;
    }

    /// <summary>One full bake of the requests as they stand; false when it is refused.</summary>
    private static bool BakeAll()
    {
        BeginBatch();
        _batchDirty = true;
        _batchFullRebake = true;
        if (_sheet != null) FontChanged?.Invoke();
        else _batchFontChanged = true;
        return EndBatch();
    }

    /// <summary>The typefaces whose font is not the one <paramref name="before"/> held and cannot be baked alone.</summary>
    private static List<string> RefusedFonts(List<FaceRequest> before)
    {
        var refused = new List<string>();
        foreach (FaceRequest r in _requests.ToArray())
        {
            if (r.IconsOnly || refused.Contains(r.Typeface) || before.Exists(b => ReferenceEquals(b.Font, r.Font))) continue;
            if (AtlasSheet.Bake(new[] { r }, Ranges, Icons, StartSide, _log!, buildMips: false) == null) refused.Add(r.Typeface);
        }
        return refused;
    }

    /// <summary>Gives up the font behind <paramref name="typeface"/>, out loud: <c>default</c>'s is the UI typeface's when one is picked.</summary>
    private static void DropFont(string typeface)
    {
        string name = typeface == DefaultFace ? _typeface : typeface;
        _log?.Always($"TextRig: the font {name} now draws cannot be used; drawing the one it falls back to");
        FontRegistry.Refuse(name);
    }

    /// <summary>How many times <see cref="BakeWithoutRefused"/> gives up fonts before it gives up the bake: the picked
    /// typeface, then the game's font under <c>default</c>, then whatever a window asks for.</summary>
    private const int DropRounds = 3;

    /// <summary><paramref name="bake"/>, and while it is refused: <paramref name="drop"/> each font <paramref name="refused"/>
    /// blames, <paramref name="reread"/> what the names draw now, and bake again. False, with nothing baked, when no font is to
    /// blame or <see cref="DropRounds"/> were not enough.</summary>
    internal static bool BakeWithoutRefused(Func<bool> bake, Func<List<string>> refused, Action<string> drop, Action reread)
    {
        for (int round = 0; round < DropRounds; round++)
        {
            if (bake()) return true;
            List<string> bad = refused();
            if (bad.Count == 0) return false;
            foreach (string name in bad) drop(name);
            reread();
        }
        return bake();
    }

    /// <summary>Point every request of the default typeface at font <paramref name="index"/> of <paramref name="font"/> (the
    /// icon-only ones are the embedded font's).</summary>
    private static void Retarget(byte[] font, int index)
    {
        for (int i = 0; i < _requests.Count; i++)
            if (_requests[i].Typeface == DefaultFace) _requests[i] = _requests[i] with { Font = font, Index = index };
    }

    // ---- portrait pass ------------------------------------------------------------------

    /// <summary>resref -&gt; the texture a UI draw samples (<see cref="Own"/>), or 0 if not yet uploaded / unresolvable.
    /// Re-fetches the engine <c>CAurTexture*</c> from the resman EVERY frame and NEVER caches it: the engine frees and
    /// reloads its portrait textures on area transitions and module unloads, so any stored pointer dangles.</summary>
    internal static int ResolveTid(string resref)
    {
        // A non-null texture whose TID is still 0 is simply "not uploaded yet"; it appears once ready.
        return Own(CX.Framework.AurTex.Tid(ResolveTexture(resref)));
    }

    /// <summary>NWN portrait resrefs are a base plus one size letter -- the suffix table in
    /// <c>CNWPortrait::GetPortrait</c> (nm <c>0x81e910</c>) is <c>{ "", "T", "S", "M", "L", "H" }</c>. Medium is
    /// 64x100; tiny is 16x25, which is what the engine hands the chat log (<c>HandleServerToPlayerChat</c> calls
    /// virtual <c>+0x1d8</c> with <c>edx = 1</c>, @nm <c>0x75be6e</c>) and why those portraits looked blurry.</summary>
    private const byte SizeMedium = (byte)'m';

    /// <summary>If <paramref name="name"/> (a NUL-terminated resref of <paramref name="len"/> bytes including the
    /// NUL) ends in a size letter SMALLER than medium, rewrite it to medium in place. Pure and allocation-free; the
    /// caller must put the original letter back if the medium variant turns out not to exist.</summary>
    /// <returns>The index that was rewritten, or -1 if nothing was.</returns>
    private static int PreferMedium(Span<byte> name, int len)
        => RustHost.UiTextPreferMediumPortrait(name, len);

    /// <summary>Portrait texture, preferring the MEDIUM size variant of the resref and falling back to the resref as
    /// given: the engine hands the chat log a tiny (<c>_t</c>) portrait and both portrait paths magnify it. With
    /// <paramref name="drawnW"/> it is the smallest variant that is not magnified at that width, as the game's chat draws it
    /// pixel for pixel. Nothing is cached or allocated -- the rewrite happens in the stack buffer the resref is marshalled into.</summary>
    internal static int ResolvePortraitTid(string resref, float drawnW = 0f)
    {
        if (resref.Length == 0) return 0;
        Span<byte> name = stackalloc byte[17];
        int len = FillCName(resref, name);
        int at = PreferMedium(name, len);
        if (at >= 0 && drawnW > 0f) name[at] = RustHost.ChatPortraitLetter((byte)resref[at], drawnW);
        if (at >= 0)
        {
            int tid;
            fixed (byte* p = name) tid = CX.Framework.AurTex.Tid(_aurGet(p, IntPtr.Zero, null, null, 0, 0));
            if (tid != 0) return Own(tid);
            FillCName(resref, name);                            // no medium variant: ask for exactly what we were given
        }
        fixed (byte* q = name) return Own(CX.Framework.AurTex.Tid(_aurGet(q, IntPtr.Zero, null, null, 0, 0)));
    }

    /// <summary>Self-check for the resref -&gt; C-string marshalling that feeds AurTextureGet: truncation at 16
    /// bytes and NUL-termination (a missing NUL would walk past the name into stack garbage) and the portrait
    /// size-suffix preference, against resrefs and byte positions written out by hand. Headless.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        Span<byte> buf = stackalloc byte[17];
        bool ok = true;
        ok &= FillCName("0123456789abcdef", buf) == 17 && buf[16] == 0 && buf[0] == (byte)'0' && buf[15] == (byte)'f';
        ok &= FillCName("0123456789abcdefEXTRA", buf) == 17 && buf[16] == 0 && buf[15] == (byte)'f';   // over-length truncates
        ok &= FillCName("po_hu_0", buf) == 8 && buf[7] == 0 && buf[0] == (byte)'p';                    // short name NUL-terminates in place
        ok &= FillCName("", buf) == 1 && buf[0] == 0;                                                  // empty -> lone NUL

        int n = FillCName("po_hu_m_99_t", buf);
        ok &= PreferMedium(buf, n) == n - 2 && buf[n - 2] == (byte)'m' && buf[n - 1] == 0;   // tiny -> medium
        n = FillCName("po_hu_m_99_s", buf);
        ok &= PreferMedium(buf, n) == n - 2 && buf[n - 2] == (byte)'m';                      // small -> medium
        n = FillCName("po_hu_m_99_m", buf);
        ok &= PreferMedium(buf, n) < 0 && buf[n - 2] == (byte)'m';                           // already medium: untouched
        n = FillCName("po_hu_m_99_l", buf);
        ok &= PreferMedium(buf, n) < 0 && buf[n - 2] == (byte)'l';                           // larger: never downsized
        n = FillCName("po_hu_m_99_h", buf);
        ok &= PreferMedium(buf, n) < 0;
        n = FillCName("", buf);
        ok &= PreferMedium(buf, n) < 0;                                                      // empty name is left alone
        n = FillCName("t", buf);
        ok &= PreferMedium(buf, n) < 0 && buf[0] == (byte)'t';                               // a lone letter is a base, not a suffix
        n = FillCName("0123456789abcdet", buf);
        ok &= PreferMedium(buf, n) == 15 && buf[15] == (byte)'m' && buf[16] == 0;            // a full-length resref rewrites in place

        log.Info(ok ? "TextRig.SelfCheck: passed"
                    : "TextRig.SelfCheck: FAILED (resref C-string marshalling / portrait size preference)");
    }

    private static IntPtr ResolveTexture(string resref)
    {
        Span<byte> name = stackalloc byte[17];   // 16 resref bytes + NUL
        FillCName(resref, name);
        fixed (byte* p = name) return _aurGet(p, IntPtr.Zero, null, null, 0, 0);
    }

    /// <summary>Write <paramref name="resref"/> into <paramref name="dest"/> (>= 17 bytes) as a
    /// null-terminated C string: copy up to 16 ASCII bytes, then a NUL. The engine resref is null-padded
    /// ASCII, max 16 bytes. Returns bytes written including the NUL.</summary>
    private static int FillCName(string resref, Span<byte> dest)
        => RustHost.UiTextFillCResref(resref, dest);

    /// <summary>Fraction of a portrait texture that is real image, from the engine's own ConvertPortrait (content =
    /// 1/1.28 of a pow2-padded height; the rest is black at the image bottom). Two texels tighter than the nominal
    /// 100/128, because linear filtering samples across the content/pad boundary; a fraction, so it holds at every
    /// resolution. ponytail: a portrait ever cropped or showing a black band, this one const is the knob (1.0 = raw).</summary>
    private const float PortraitContentV = 98f / 128f;   // 0.765625, nominal 0.78125 less two texel rows
    /// <summary>The same for a portrait drawn texel for pixel, where nothing samples across the boundary.</summary>
    private const float PortraitExactV = 100f / 128f;

    /// <summary>Two triangles for a portrait quad. The engine uploads portraits GL-bottom-origin, so the
    /// image arrives upside down: map the quad top to V=1 (image top) and the bottom to the content floor,
    /// which flips it upright AND crops the pow2 black pad band. Full U (no horizontal padding). y-down like
    /// the text ortho. <paramref name="residual"/> slides it with the body; <paramref name="alpha"/> fades it.</summary>
    internal static void FillQuad(ref QuadVerts v, PortraitQuad q, float residual, float alpha)
    {
        float x0 = q.X, y0 = q.Y + residual, x1 = q.X + q.W, y1 = q.Y + q.H + residual;
        float vTop = 1f, vBot = 1f - (q.Exact ? PortraitExactV : PortraitContentV);
        v[0] = Vtx(x0, y0, 0, vTop, alpha); v[1] = Vtx(x1, y0, 1, vTop, alpha); v[2] = Vtx(x1, y1, 1, vBot, alpha);
        v[3] = Vtx(x0, y0, 0, vTop, alpha); v[4] = Vtx(x1, y1, 1, vBot, alpha); v[5] = Vtx(x0, y1, 0, vBot, alpha);
    }

    private static ShadedVertex Vtx(float x, float y, float u, float w, float alpha)
        => new() { X = x, Y = y, U = u, V = w, R = 1f, G = 1f, B = 1f, A = alpha };

    /// <summary>A quad's six vertices as the float stream a <see cref="UiDrawList"/> takes.</summary>
    private static ReadOnlySpan<float> Floats6(in QuadVerts v) => MemoryMarshal.Cast<QuadVerts, float>(new ReadOnlySpan<QuadVerts>(in v));

    /// <summary>Draw a caller-built vertex batch (x,y,u,v,r,g,b,a) over the glyph atlas.</summary>
    /// <param name="offX">Vertex translation in px via <c>uOffset</c>; 0 for an un-scrolled batch.</param>
    /// <param name="clip">Scissor to (cx, cy, cw, ch), screen px y-down from the top-left.</param>
    public static void DrawBatch(float[] verts, int count, float alpha = 1f, float offX = 0f, float offY = 0f,
                                 bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0)
    {
        if (verts == null) return;
        DrawBatch(verts.AsSpan(), count, alpha, offX, offY, clip, cx, cy, cw, ch);
    }

    /// <summary><see cref="DrawBatch(float[], int, float, float, float, bool, int, int, int, int)"/> over a span: a
    /// per-frame owner records straight from its <see cref="VertexBatch.AsSpan"/>.</summary>
    public static void DrawBatch(ReadOnlySpan<float> verts, int count, float alpha = 1f, float offX = 0f, float offY = 0f,
                                 bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0)
    {
        if (count == 0 || _sheet == null || _log == null || alpha <= 0f || ViewportW <= 0) return;
        Add(new UiCmd { Kind = UiDrawKind.Text, Alpha = alpha < 1f ? alpha : 1f, OffX = offX, OffY = offY,
                        Clip = clip, Cx = cx, Cy = cy, Cw = cw, Ch = ch }, verts, count);
    }

    /// <summary>Draw a single speaker portrait quad (resref -> its texture, never cached -- see <see cref="ResolveTid"/>).
    /// No-op until the engine has uploaded the texture or when the resref is empty; flipped upright and pad-cropped.</summary>
    public static void DrawPortrait(string resref, float x, float y, float w, float h, float alpha = 1f,
                                    bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0)
    {
        if (string.IsNullOrEmpty(resref) || _sheet == null || _log == null || alpha <= 0f) return;
        if (_aurGet == null || !CX.Framework.AurTex.Ready) return;
        int tid = ResolvePortraitTid(resref);
        if (tid == 0) return;
        QuadVerts verts = default;
        FillQuad(ref verts, new PortraitQuad(x, y, w, h, resref, default), 0f, alpha < 1f ? alpha : 1f);
        DrawPortraitQuad(tid, in verts, true, clip, cx, cy, cw, ch);
    }

    /// <summary>A portrait quad <see cref="FillQuad"/> built over texture <paramref name="tid"/> (0 draws nothing).
    /// <paramref name="sampler"/> reads it through the linear-clamp sampler instead of its own mip filter.</summary>
    internal static void DrawPortraitQuad(int tid, in QuadVerts v, bool sampler,
                                          bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0)
    {
        if (tid == 0 || ViewportW <= 0) return;
        Add(new UiCmd { Kind = UiDrawKind.Portrait, Tex = (uint)tid, Sampler = sampler, Alpha = 1f,
                        Clip = clip, Cx = cx, Cy = cy, Cw = cw, Ch = ch }, Floats6(in v), 6);
    }

    /// <summary>Portrait content aspect (width:height); the engine crops portraits taller-than-wide. Public so
    /// callers size a portrait rect to match the texture and avoid distortion.</summary>
    public const float PortraitAspect = 0.64f;

    /// <summary>One PLT icon layer: <paramref name="tid"/> is the PAIR texture, <paramref name="pal"/> the master
    /// palette, <paramref name="rows"/> this item's master-palette row per layer. Same quad and clip as
    /// <see cref="DrawIconTid"/>; only the resolve differs.</summary>
    public static void DrawIconPlt(int tid, uint pal, ReadOnlySpan<int> rows, float x, float y, float w, float h,
                                   float alpha = 1f, float u1 = 1f, float v0 = 0f,
                                   bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0, bool rotate = false)
    {
        if (tid == 0 || pal == 0 || rows.Length < PltRows || _log == null || alpha <= 0f || ViewportW <= 0) return;
        float a = alpha < 1f ? alpha : 1f, x1 = x + w, y1 = y + h;
        QuadVerts v = default;
        if (rotate)
        {
            v[0] = Vtx(x, y, 0, v0, a); v[1] = Vtx(x1, y, 0, 1, a); v[2] = Vtx(x1, y1, u1, 1, a);
            v[3] = Vtx(x, y, 0, v0, a); v[4] = Vtx(x1, y1, u1, 1, a); v[5] = Vtx(x, y1, u1, v0, a);
        }
        else
        {
            v[0] = Vtx(x, y, 0, 1, a); v[1] = Vtx(x1, y, u1, 1, a); v[2] = Vtx(x1, y1, u1, v0, a);
            v[3] = Vtx(x, y, 0, 1, a); v[4] = Vtx(x1, y1, u1, v0, a); v[5] = Vtx(x, y1, 0, v0, a);
        }
        Add(new UiCmd { Kind = UiDrawKind.IconPlt, Tex = (uint)tid, Pal = pal, Alpha = 1f, U1 = u1, V0 = v0,
                        Clip = clip, Cx = cx, Cy = cy, Cw = cw, Ch = ch }, Floats6(in v), 6, rows[..PltRows]);
    }

    /// <summary>Draw one engine texture by resref as an icon quad: full UV (icons are square pow2 textures with no
    /// pad), flipped upright like <see cref="FillQuad"/>, WITH the texture's alpha. The resref is looked up as given
    /// (no portrait size-suffix rewrite) and never cached. No-op until the engine has uploaded the texture.</summary>
    public static void DrawIcon(string resref, float x, float y, float w, float h, float alpha = 1f)
    {
        if (string.IsNullOrEmpty(resref) || _aurGet == null || !CX.Framework.AurTex.Ready) return;
        DrawIconTid(ResolveTid(resref), x, y, w, h, alpha);
    }

    /// <summary><see cref="DrawIcon"/> scissored to (<paramref name="cx"/>, <paramref name="cy"/>, <paramref name="cw"/>,
    /// <paramref name="ch"/>), y-down px: an icon sliding past a scrolling panel's edge ends exactly there.</summary>
    public static void DrawIconClipped(string resref, float x, float y, float w, float h, float alpha, int cx, int cy, int cw, int ch)
    {
        if (string.IsNullOrEmpty(resref) || _aurGet == null || !CX.Framework.AurTex.Ready) return;
        DrawIconTid(ResolveTid(resref), x, y, w, h, alpha, clip: true, cx: cx, cy: cy, cw: cw, ch: ch);
    }

    /// <summary>The part of texture <paramref name="tid"/> from <paramref name="u0"/> to <paramref name="u1"/> across and from
    /// <paramref name="vTop"/> down to <paramref name="vBottom"/>, in the texture's own bottom-up coordinates, stretched to the box.</summary>
    public static void DrawIconRegion(int tid, float x, float y, float w, float h, float alpha, float u0, float vTop, float u1, float vBottom)
    {
        if (tid == 0 || _sheet == null || _log == null || alpha <= 0f || ViewportW <= 0) return;
        float a = alpha < 1f ? alpha : 1f, x1 = x + w, y1 = y + h;
        QuadVerts v = default;
        v[0] = Vtx(x, y, u0, vTop, a); v[1] = Vtx(x1, y, u1, vTop, a); v[2] = Vtx(x1, y1, u1, vBottom, a);
        v[3] = Vtx(x, y, u0, vTop, a); v[4] = Vtx(x1, y1, u1, vBottom, a); v[5] = Vtx(x, y1, u0, vBottom, a);
        Add(new UiCmd { Kind = UiDrawKind.Icon, Tex = (uint)tid, Sampler = true, Alpha = 1f }, Floats6(in v), 6);
    }

    /// <summary>The <see cref="DrawIcon"/> body for a live GL texture id the caller already holds; 0 draws nothing.
    /// <paramref name="u1"/> / <paramref name="v0"/> crop a padded sheet to its top-left content; <paramref name="clip"/> scissors
    /// to (<paramref name="cx"/>, <paramref name="cy"/>, <paramref name="cw"/>, <paramref name="ch"/>), y-down px.
    /// <paramref name="flipV"/>: the texture's first row is its top (a model view's).</summary>
    public static void DrawIconTid(int tid, float x, float y, float w, float h, float alpha = 1f, float u1 = 1f, float v0 = 0f,
                                   bool clip = false, int cx = 0, int cy = 0, int cw = 0, int ch = 0, bool flipV = false, bool rotate = false)
    {
        if (tid == 0 || _sheet == null || _log == null || alpha <= 0f || ViewportW <= 0) return;
        float a = alpha < 1f ? alpha : 1f, x1 = x + w, y1 = y + h;
        float vt = flipV ? 0f : 1f, vb = flipV ? 1f : v0;
        QuadVerts v = default;
        if (rotate)
        {
            v[0] = Vtx(x, y, 0, vb, a); v[1] = Vtx(x1, y, 0, vt, a); v[2] = Vtx(x1, y1, u1, vt, a);
            v[3] = Vtx(x, y, 0, vb, a); v[4] = Vtx(x1, y1, u1, vt, a); v[5] = Vtx(x, y1, u1, vb, a);
        }
        else
        {
            v[0] = Vtx(x, y, 0, vt, a); v[1] = Vtx(x1, y, u1, vt, a); v[2] = Vtx(x1, y1, u1, vb, a);
            v[3] = Vtx(x, y, 0, vt, a); v[4] = Vtx(x1, y1, u1, vb, a); v[5] = Vtx(x, y1, 0, vb, a);
        }
        Add(new UiCmd { Kind = UiDrawKind.Icon, Tex = (uint)tid, Sampler = true, Alpha = 1f,
                        Clip = clip, Cx = cx, Cy = cy, Cw = cw, Ch = ch }, Floats6(in v), 6);
    }
}
