using System;
using System.Buffers.Text;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Radial;

namespace CX.Services.Nui;

/// <summary>
/// <c>"@item:&lt;hex&gt;"</c> as any NUI image draws that item's own inventory icon, every layer in the item's real
/// colours. The hex is NWScript's <c>ObjectToString</c> (lowercase, 1-8 digits); anything after it is ignored, so a
/// suffix bump gets past the per-window image cache. <see cref="SymbolMap.NkLoadImg"/> composites the layers into a
/// TGA under a synthetic resref the <see cref="SymbolMap.ExoResManGet"/> hook answers once. Cold, so it may allocate.
/// </summary>
internal static unsafe partial class NuiItemIcons
{
    private const ushort ResAny = ushort.MaxValue;
    private const int RefLen = RadialIcons.ResRefLen, LogCap = 20;
    private const int TgaHeader = 18;
    /// <summary>A master-palette row is 256 RGBA entries: <c>ImageDecode</c> addresses row r at <c>r &lt;&lt; 10</c>.</summary>
    private const int PaletteRowShift = 10;
    /// <summary>std::string {data, size, capacity} as <c>DataBlock::FromBase64</c> reads it: libstdc++ size at +8;
    /// MSVC size at +0x10 and capacity at +0x18, whose data field is a pointer only when capacity >= 16.</summary>

    private static ExtenderLog? _log;
    private static Knob<bool>? _enabled, _on;
    private static bool _ready;
    private static NkLoadImgFn _loadOrig;
    private static IntPtr _getOrig;
    private static AurGetLayeredRasterWrapperFn _getPlt;
    private static AurGetImageWrapperFn _getImage;
    private static DataBlockFromBase64Fn _fromBase64;
    private static IntPtr* _releasePlt, _releaseRaster;
    private static byte** _palette;
    private static int* _paletteRows;
    private static IntPtr _rules;
    /// <summary>The synthetic resref (NUL-padded) and base64 TGA of the one nk_loadimg call in flight: set by
    /// <see cref="OnLoadImg"/>, answered by the Get it makes, synchronously, then cleared.</summary>
    private static byte* _ref;
    private static byte[]? _tga, _b64;
    private static int _b64Len;
    private static uint[]? _canvas, _layer;
    private static int _w, _h, _logged;
    private static NwcCreateItemFn _createItem;
    private static IntPtr _identity;

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _enabled = NuiKnobs.Enabled;
        _on = NuiKnobs.ItemIcons;
        Capabilities.Register("itemicon", 1, static () => _ready && _enabled!.V && _on!.V);
        Capabilities.Register("lookicon", 1, static () => _ready && _createItem != null && _enabled!.V && _on!.V);
        _enabled.Changed += Capabilities.Refresh;
        _on.Changed += Capabilities.Refresh;
        if (!RadialIcons.Init(log)
            || !SymbolMap.Require(log, "NuiItemIcons", SymbolMap.NkLoadImg, SymbolMap.ExoResManGet, SymbolMap.DataBlockFromBase64,
                                  SymbolMap.AurGetLayeredRasterWrapper, SymbolMap.AurReleaseLayeredRaster, SymbolMap.PaletteImage,
                                  SymbolMap.PaletteHeight, SymbolMap.AurGetImageWrapper, SymbolMap.AurReleaseRaster,
                                  SymbolMap.Rules, SymbolMap.GetBaseItem)
            || !EngineLayout.Require(log, "NuiItemIcons", "CNWRules", "CNWBaseItem", "CNWCItem"))
        {
            Fail("its engine symbols or offsets did not resolve");
            return;
        }
        _getPlt = EngineFn.AurGetLayeredRasterWrapper;
        _getImage = EngineFn.AurGetImageWrapper;
        _fromBase64 = EngineFn.DataBlockFromBase64;
        _releasePlt = (IntPtr*)Native.Sym(SymbolMap.AurReleaseLayeredRaster);
        _releaseRaster = (IntPtr*)Native.Sym(SymbolMap.AurReleaseRaster);
        _palette = (byte**)Native.Sym(SymbolMap.PaletteImage);
        _paletteRows = (int*)Native.Sym(SymbolMap.PaletteHeight);
        _rules = Native.Sym(SymbolMap.Rules);
        if (SymbolMap.Require(log, "NuiItemIcons @look:", SymbolMap.NwcCreateItem, SymbolMap.IdentityVisualTransform))
        {
            _createItem = EngineFn.NwcCreateItem;
            _identity = Native.Sym(SymbolMap.IdentityVisualTransform);
        }
        else Notice.Show(log, "NUI @look: icons are off: CNWCMessage::CreateItem did not resolve (store stock shows stand-ins)");
        _ref = (byte*)NativeMemory.AllocZeroed(RefLen + 1);
        _getOrig = OperatingSystem.IsWindows()
            ? hooks.Install(SymbolMap.ExoResManGet, (IntPtr)(delegate* unmanaged<IntPtr, IntPtr, byte*, ushort, IntPtr>)&OnGetWin64)
            : hooks.Install(SymbolMap.ExoResManGet, (IntPtr)(delegate* unmanaged<IntPtr, IntPtr, byte*, ushort, IntPtr>)&OnGetItanium);
        _loadOrig = hooks.InstallNkLoadImg(&OnLoadImg);
        _ready = _getOrig != IntPtr.Zero && _loadOrig != null;
        if (!_ready) Fail("nk_loadimg or CExoResMan::Get did not hook");
    }

    private static void Fail(string why)
    {
        _log?.Always($"NuiItemIcons: {why} -- @item: NUI icons stand down (the engine's error sprite shows)");
        Notice.Show(_log, "NUI @item: icons are off: " + why);
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnLoadImg(IntPtr ret, byte* resref, ushort type)
    {
        if (_ready && resref != null && resref[0] == (byte)'@' && NuiModelView.IsModelName(resref))
        {
            if (!NuiModelView.Prepare(resref)) return _loadOrig(ret, resref, type);
            IntPtr m = _loadOrig(ret, _ref, ResTypes.Tga);
            _b64Len = 0;
            NuiModelView.Loaded(resref, ret);
            return m;
        }
        if (!_ready || resref == null || resref[0] != (byte)'@' || !_enabled!.V || !_on!.V || !Prepare(resref, out ushort t))
            return _loadOrig(ret, resref, type);
        IntPtr r = _loadOrig(ret, _ref, t);
        _b64Len = 0;
        return r;
    }

    /// <summary>Itanium order for a member returning by value: (ret, this, resref, type).</summary>
    [UnmanagedCallersOnly]
    private static IntPtr OnGetItanium(IntPtr ret, IntPtr self, byte* resref, ushort type) =>
        Ours(resref, type) ? Answer(ret) : ((delegate* unmanaged<IntPtr, IntPtr, byte*, ushort, IntPtr>)_getOrig)(ret, self, resref, type);

    /// <summary>Win64 order for a member returning by value: (this, ret, resref, type).</summary>
    [UnmanagedCallersOnly]
    private static IntPtr OnGetWin64(IntPtr self, IntPtr ret, byte* resref, ushort type) =>
        Ours(resref, type) ? Answer(ret) : ((delegate* unmanaged<IntPtr, IntPtr, byte*, ushort, IntPtr>)_getOrig)(self, ret, resref, type);

    private static bool Ours(byte* resref, ushort type)
    {
        if (_b64Len == 0 || type != ResTypes.Tga || resref == null) return false;
        for (int i = 0; i < RefLen; i++) if (resref[i] != _ref[i]) return false;
        return true;
    }

    /// <summary>The pending TGA as the <c>shared_ptr&lt;DataBlock&gt;</c> the engine asked for, through the engine's own
    /// <c>FromBase64</c> (which adopts its decode, so the block frees itself). The string header only points at ours.</summary>
    private static IntPtr Answer(IntPtr ret)
    {
        byte* str = stackalloc byte[NuiStdString.Bytes];
        NativeMemory.Clear(str, NuiStdString.Bytes);
        fixed (byte* b = _b64)
        {
            new NuiStdString(str).Borrow(b, (ulong)_b64Len);
            return _fromBase64(ret, (IntPtr)str);
        }
    }

    /// <summary>Resolve <paramref name="s"/> into what the original nk_loadimg should load, left in <see cref="_ref"/>: a
    /// synthetic resref with its TGA pending (type TGA), or a plain unpadded icon's own resref (type ANY, the engine's
    /// own image). False = not an @item/@look string, or the icon would not build: the original string loads as it would.</summary>
    private static bool Prepare(byte* s, out ushort type)
    {
        type = ResTypes.Tga;
        if (ImageNames.TryItem(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s), out uint oid))
        {
            IntPtr item = RadialIcons.Item((IntPtr)(oid | ImageNames.ServerIdBit));
            IntPtr icon = item == IntPtr.Zero ? IntPtr.Zero : new CNWCItem(item).GuiIcon;
            if (icon != IntPtr.Zero)
            {
                if (FromIcon(item, icon, $"item {oid:x}", out type, out string failed)) return true;
                Log($"{failed} -- the NUI image shows the engine's error sprite");
                return false;
            }
            Log(item == IntPtr.Zero
                ? $"@item:{oid:x} is not an item this client knows -- the NUI image is left empty"
                : $"item {oid:x} has no inventory icon yet -- the NUI image is left empty");
            _w = _h = 1;
            Grow(1);
            _canvas![0] = 0;
            Emit(1, 1);
            SetRef("cxnoitem");
            return true;
        }
        Look look;
        if (!ParseLook(s, &look)) return false;
        if (!LookRowsKnown(&look, out string why)) return LookStandIn(look.BaseItem, $"@look: {why}", out type);
        IntPtr minted = Mint(&look);
        if (minted == IntPtr.Zero) return LookStandIn(look.BaseItem, $"@look: base item {look.BaseItem} made no item", out type);
        try
        {
            IntPtr icon = new CNWCItem(minted).GuiIcon;
            if (icon == IntPtr.Zero) return LookStandIn(look.BaseItem, $"@look: base item {look.BaseItem} has no inventory icon", out type);
            return FromIcon(minted, icon, $"@look: base item {look.BaseItem}", out type, out string failed)
                   || LookStandIn(look.BaseItem, failed, out type);
        }
        finally
        {
            Destroy(minted);
        }
    }

    /// <summary>What a <c>@look:</c> whose own icon CX could not compose loads instead: the base item's <c>DefaultIcon</c>
    /// row, the stand-in a client with no NUI icons of its own is sent for the same item. False when that row names none,
    /// and then the engine's error sprite shows. <paramref name="why"/> is logged either way.</summary>
    private static bool LookStandIn(uint baseItem, string why, out ushort type)
    {
        type = ResAny;
        if (!StandIn(NuiModelTarget.BaseItemCell((int)baseItem, DefaultIconColumn), out string resref))
        {
            Log($"{why} -- the NUI image shows the engine's error sprite");
            return false;
        }
        Log($"{why} -- the NUI image shows base item {baseItem}'s own '{resref}' icon instead");
        SetRef(resref);
        return true;
    }

    /// <summary>The <c>baseitems.2da</c> column naming the icon the engine falls back to for a base item.</summary>
    private const string DefaultIconColumn = "DefaultIcon";

    /// <summary>The stand-in icon a <c>DefaultIcon</c> cell names, lowercase: a resref of up to 16 letters, digits and
    /// underscores. False, with <paramref name="resref"/> empty, for a blank or unreadable cell and for text that is no
    /// resref.</summary>
    internal static bool StandIn(string? cell, out string resref)
    {
        resref = (cell ?? "").Trim().ToLowerInvariant();
        if (NuiModelTarget.ValidResRef(resref)) return true;
        resref = "";
        return false;
    }

    /// <summary>The composite of <paramref name="icon"/> cut to its art's own frame (the icon of <paramref name="item"/>, whose
    /// base item gives the cells when the frame is unknown), or a plain icon's own resref when its art fills the sheet.
    /// False leaves the cause in <paramref name="failed"/> for the caller to log with what it does about it.</summary>
    private static bool FromIcon(IntPtr item, IntPtr icon, string what, out ushort type, out string failed)
    {
        type = ResTypes.Tga;
        failed = "";
        Cells(item, out int cw, out int ch);
        float fw = RadialIcons.ContentFrac(cw), fh = RadialIcons.ContentFrac(ch);
        IconFrames.Frame f = IconFrames.SnapToCells(IconFrames.Of(icon), cw, ch, out _);
        if (f.Known) { fw = f.Cw / (float)f.Tw; fh = f.Ch / (float)f.Th; }
        IconKind kind = RadialIcons.Classify(icon);
        if (kind == IconKind.Plain && fw >= 1f && fh >= 1f)
        {
            RadialIcons.CName(new CGuiIcon(icon).Resref, _ref);
            type = ResAny;
            return true;
        }
        if (!Composite(icon, kind))
        {
            failed = $"{what}'s {kind} icon has no layer the engine can read uncompressed";
            return false;
        }
        Emit(Math.Max(1, (int)MathF.Round(_w * fw)), Math.Max(1, (int)MathF.Round(_h * fh)));
        SetRef($"cx{Hash():x8}");
        return true;
    }

    /// <summary>The TGA a model view's image loads as: the stand-in <paramref name="standin"/> (a resref, empty for none), cut to
    /// <paramref name="crop"/> when that fits it, at its own size, or stretched to <paramref name="w"/> x <paramref name="h"/> when the server declared that size (<paramref name="sized"/>),
    /// else <paramref name="w"/> x <paramref name="h"/> fully transparent. Leaves the synthetic resref in <see cref="_ref"/>
    /// and the pixels (RGBA, R low) and size in <paramref name="pixels"/>.</summary>
    internal static void ModelImage(ReadOnlySpan<byte> standin, int w, int h, bool sized, StandinRect crop, string key, out uint[] pixels, out int pw, out int ph)
    {
        _w = _h = 0;
        if (standin.Length > 0 && standin[0] != 0) AddPlain(standin);
        if (_w > 0 && crop.Fits(_w, _h))
        {
            uint[] cut = crop.Cut(_canvas!, _w, _h);
            _w = crop.W; _h = crop.H;
            Grow(_w * _h);
            Array.Copy(cut, _canvas!, cut.Length);
        }
        if (_w == 0) { _w = w; _h = h; Grow(w * h); Array.Clear(_canvas!, 0, w * h); }
        else if (sized && (_w != w || _h != h))
        {
            uint[] src = new uint[_w * _h];
            Array.Copy(_canvas!, src, src.Length);
            int sw = _w, sh = _h;
            _w = w; _h = h;
            Grow(w * h);
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++) _canvas![y * w + x] = src[(y * sh / h) * sw + x * sw / w];
        }
        Emit(_w, _h);
        SetRef(ModelRef(Hash(), key));
        pw = _w; ph = _h;
        pixels = new uint[pw * ph];
        Array.Copy(_canvas!, pixels, pixels.Length);
    }

    /// <summary>An item's appearance, as an engine store sends it and <see cref="SymbolMap.NwcCreateItem"/> takes it.</summary>
    private struct Look
    {
        public uint BaseItem;
        public byte Gender, VisualEffect;
        public LookModelSet Models;
        public LookColorSet Colors;
        public LookPartColorSet PartColors;
    }

    /// <summary>The 19 model numbers of a look, one per part.</summary>
    [InlineArray(LookModels)]
    private struct LookModelSet
    {
        private ushort _model;
    }

    /// <summary>The 6 colours of a look: leather, cloth, metal, then the rest.</summary>
    [InlineArray(LookColors)]
    private struct LookColorSet
    {
        private byte _colour;
    }

    /// <summary>The per-part colours of a look, part-major, <c>ff</c> = inherit.</summary>
    [InlineArray(LookPartColors)]
    private struct LookPartColorSet
    {
        private byte _colour;
    }

    private const int LookModels = 19, LookColors = 6, LookPartColors = LookModels * LookColors;

    /// <summary>
    /// <c>"@look:"</c> then hex in <c>AddItemAppearanceToMessage</c>'s field order: base item (4 digits), gender (2,
    /// <c>gender.2da</c>'s <c>GENDER</c> column), visual effect (2), 19 models (4 each: a simple or layered item at
    /// [0], a composite weapon's bottom/middle/top at [0..2], armor's 19 parts), 6 colours (2 each: leather, cloth,
    /// metal), then optionally 114 part colours (part*6 + channel, 2 each; <c>ff</c> = base). Nothing may follow.
    /// </summary>
    private static bool ParseLook(byte* s, Look* look)
    {
        ReadOnlySpan<byte> prefix = "@look:"u8, text = MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s);
        for (int i = 0; i < prefix.Length; i++) if (i >= text.Length || text[i] != prefix[i]) return false;
        int p = prefix.Length;
        if (!Hex(text, ref p, 4, out uint v)) return false;
        look->BaseItem = v;
        if (!Hex(text, ref p, 2, out v)) return false;
        look->Gender = (byte)v;
        if (!Hex(text, ref p, 2, out v)) return false;
        look->VisualEffect = (byte)v;
        for (int i = 0; i < LookModels; i++)
        {
            if (!Hex(text, ref p, 4, out v)) return false;
            look->Models[i] = (ushort)v;
        }
        for (int i = 0; i < LookColors; i++)
        {
            if (!Hex(text, ref p, 2, out v)) return false;
            look->Colors[i] = (byte)v;
        }
        bool parts = At(text, p) != 0;
        for (int i = 0; i < LookPartColors; i++)
        {
            if (parts && !Hex(text, ref p, 2, out v)) return false;
            look->PartColors[i] = parts ? (byte)v : (byte)0xff;
        }
        return At(text, p) == 0;
    }

    private static byte At(ReadOnlySpan<byte> text, int p) => p < text.Length ? text[p] : (byte)0;

    private static bool Hex(ReadOnlySpan<byte> text, ref int p, int digits, out uint value)
    {
        value = 0;
        for (int i = 0; i < digits; i++, p++)
        {
            int c = At(text, p);
            int d = c is >= '0' and <= '9' ? c - '0' : (c | 0x20) is >= 'a' and <= 'f' ? (c | 0x20) - 'a' + 10 : -1;
            if (d < 0) return false;
            value = value << 4 | (uint)d;
        }
        return true;
    }

    /// <summary>The longest <c>@look:</c> string read: the prefix, 12 fixed fields and 114 part colours, with room to spare.</summary>
    private const int LookTextMax = 510;

    /// <summary><see cref="ParseLook"/> over a managed string. False when it is longer than <see cref="LookTextMax"/> or does not parse.</summary>
    private static bool ParseLookText(string text, Look* look)
    {
        if (text.Length > LookTextMax) return false;
        byte* b = stackalloc byte[LookTextMax + 1];
        for (int i = 0; i < text.Length; i++) b[i] = (byte)text[i];
        b[text.Length] = 0;
        return ParseLook(b, look);
    }

    /// <summary>A throwaway item for an <c>@look:</c> string, or zero when it does not parse, names a row the client lacks
    /// (<see cref="LookRowsKnown"/>), or the engine makes none. The caller owns it and ends it with <see cref="Destroy"/>.</summary>
    internal static IntPtr MintLook(string text)
    {
        Look look;
        if (!ParseLookText(text, &look)) return IntPtr.Zero;
        if (LookRowsKnown(&look, out string why)) return Mint(&look);
        if (NuiModelGuard.Once(text)) Log($"@look: {why} -- no item is made");
        return IntPtr.Zero;
    }

    /// <summary>A throwaway item for a doll's <c>@look:</c> string, made as <see cref="MintLook"/> makes one but only when the client also has
    /// the files the engine would load for its models (<see cref="LookModelsExist"/>). Zero, with the reason logged once, when the text does
    /// not parse or a check fails; <paramref name="why"/> says which (empty when the engine made none).</summary>
    internal static IntPtr MintLookForModel(string text, out string why)
    {
        why = "";
        if (text.Length > LookTextMax) { why = $"longer than {LookTextMax} characters"; return IntPtr.Zero; }
        Look look;
        if (!ParseLookText(text, &look)) { why = "not an @look: string of hex fields"; return IntPtr.Zero; }
        if (LookRowsKnown(&look, out why) && LookModelsExist(&look, out why)) return Mint(&look);
        if (NuiModelGuard.Once(text)) Log($"@look: {why} -- the item is left out");
        return IntPtr.Zero;
    }

    /// <summary>The client's base item <paramref name="row"/>, null when it has none or its rules are not loaded yet.</summary>
    private static CNWBaseItem BaseItemOf(int row)
    {
        IntPtr rules = *(IntPtr*)_rules;
        return new CNWBaseItem(rules == IntPtr.Zero ? IntPtr.Zero : EngineFn.GetBaseItem(new CNWRules(rules).BaseItems, row));
    }

    /// <summary>Does the client have <paramref name="look"/>'s base item, the item visual effect it names, and for a cloak its row of
    /// <c>cloakmodel.2da</c>? The engine reads that table past its end for a cloak number with no row. The reason when not. Passes
    /// everything until the rules are loaded.</summary>
    private static bool LookRowsKnown(Look* look, out string why)
    {
        why = "";
        if (*(IntPtr*)_rules == IntPtr.Zero) return true;
        if (BaseItemOf((int)look->BaseItem).IsNull) { why = $"base item {look->BaseItem} is not in the client's baseitems.2da"; return false; }
        if (look->VisualEffect != 0 && !NuiModelGuard.RowInTable(look->VisualEffect - 1, NuiModelTarget.ItemVisualEffectRows()))
        { why = $"item visual effect {look->VisualEffect} is past the rows the client's item visual effects table has"; return false; }
        if (look->BaseItem != NuiModelGuard.CloakBaseItem || NuiModelGuard.RowInTable(look->Models[0], NuiModelTarget.CloakModelRows())) return true;
        why = $"cloak model {look->Models[0]} is past the rows the client's cloakmodel.2da has";
        return false;
    }

    /// <summary>Does the client have a model file for each part <paramref name="look"/>'s base item loads? The engine meets a missing one with
    /// the base item's default model (a leather bag for a sword). A cloak's number is a table row, which <see cref="LookRowsKnown"/> checks.</summary>
    private static bool LookModelsExist(Look* look, out string why)
    {
        why = "";
        CNWBaseItem b = BaseItemOf((int)look->BaseItem);
        if (b.IsNull || look->BaseItem == NuiModelGuard.CloakBaseItem) return true;
        var names = new string[3];
        int n = NuiModelGuard.ItemModels(b.ModelType, ClassOf(b), (ReadOnlySpan<ushort>)look->Models, names);
        for (int i = 0; i < n; i++)
            if (!CX.Alloy.ModelFeed.Present(names[i])) { why = $"the client has no model '{names[i]}' for base item {look->BaseItem}"; return false; }
        return true;
    }

    /// <summary>The <c>ItemClass</c> prefix of a base item's model names, up to its end mark.</summary>
    private static string ClassOf(CNWBaseItem b)
    {
        Span<byte> raw = b.ItemClass;
        int len = raw.IndexOf((byte)0);
        return System.Text.Encoding.ASCII.GetString(raw[..(len < 0 ? raw.Length : len)]);
    }

    /// <summary>The model files <paramref name="item"/> was built from, as <see cref="NuiModelGuard.ItemModels"/> names them, up to <c>into.Length</c> (three) of them.
    /// None for armour, or when the client has no base item for it.</summary>
    internal static int ModelNamesOf(IntPtr item, string[] into)
    {
        if (item == IntPtr.Zero) return 0;
        var v = new CNWCItem(item);
        CNWBaseItem b = BaseItemOf(v.BaseItem);
        return b.IsNull ? 0 : NuiModelGuard.ItemModels(b.ModelType, ClassOf(b), v.Models, into);
    }

    /// <summary>The 114 per-part colours an <c>@look:</c> string carries into <paramref name="dst"/> (0xff = the base colour).
    /// False when the text does not parse or <paramref name="dst"/> is shorter than that.</summary>
    internal static bool ReadLookPartColors(string text, Span<byte> dst)
    {
        Look look;
        if (dst.Length < LookPartColors || !ParseLookText(text, &look)) return false;
        ((ReadOnlySpan<byte>)look.PartColors).CopyTo(dst);
        return true;
    }

    /// <summary>A throwaway item that looks like <paramref name="item"/>: its base item, model parts, colours and gender read,
    /// every per-part colour left at the base. Zero when the engine makes none. The caller ends it with <see cref="Destroy"/>.</summary>
    internal static IntPtr MintCopy(IntPtr item)
    {
        if (item == IntPtr.Zero) return IntPtr.Zero;
        var v = new CNWCItem(item);
        Look look = default;
        look.BaseItem = (uint)v.BaseItem;
        look.Gender = v.Gender;
        v.Models.CopyTo(look.Models);
        v.Colors.CopyTo(look.Colors);
        for (int i = 0; i < LookPartColors; i++) look.PartColors[i] = 0xff;
        return Mint(&look);
    }

    /// <summary>The <c>INVENTORY_SLOT_*</c> bits the item's base item can sit in, or zero.</summary>
    internal static uint EquipMask(IntPtr item)
    {
        if (item == IntPtr.Zero) return 0;
        CNWBaseItem b = BaseItemOf(new CNWCItem(item).BaseItem);
        return b.IsNull ? 0 : b.EquipSlots;
    }

    /// <summary>A throwaway client item with that appearance, icon built: the engine's own store path, minus the game-object
    /// array. <see cref="Destroy"/> frees it.</summary>
    private static IntPtr Mint(Look* look)
    {
        if (_createItem == null || _identity == IntPtr.Zero) return IntPtr.Zero;
        return _createItem(IntPtr.Zero, look->BaseItem, (ushort*)&look->Models, (byte*)&look->Colors, (byte*)&look->PartColors,
                           (sbyte)look->Gender, look->VisualEffect, _identity);
    }

    /// <summary>The engine's deleting destructor through the item's own vtable: Itanium's D0 takes only <c>this</c>, MSVC's
    /// scalar deleting destructor also the delete flag.</summary>
    internal static void Destroy(IntPtr item)
    {
        IntPtr dtor = new CNWCItem(item).DeleteFn;
        if (OperatingSystem.IsWindows()) ((delegate* unmanaged<IntPtr, uint, IntPtr>)dtor)(item, 1);
        else ((delegate* unmanaged<IntPtr, void>)dtor)(item);
    }

    internal static void Cells(IntPtr item, out int cw, out int ch)
    {
        cw = ch = 1;
        IntPtr rules = *(IntPtr*)_rules;
        if (rules == IntPtr.Zero) return;
        var b = new CNWBaseItem(EngineFn.GetBaseItem(new CNWRules(rules).BaseItems, new CNWCItem(item).BaseItem));
        if (b.IsNull) return;
        cw = Math.Max(1, (int)b.InvSlotWidth);
        ch = Math.Max(1, (int)b.InvSlotHeight);
    }

    /// <summary>Every layer of the icon, bottom to top, into <see cref="_canvas"/> (the first layer read sets the size) --
    /// the walk <see cref="RadialIcons.Layers"/> makes, reading pixels instead of finding textures. Armour's per-layer
    /// scheme index advances only on a PLT that exists, as <c>CArmorIcon::LoadArmorLayeredIconModel</c> advances it.</summary>
    private static bool Composite(IntPtr icon, IconKind kind)
    {
        _w = _h = 0;
        Span<byte> resref = new CGuiIcon(icon).Resref;
        switch (kind)
        {
            case IconKind.Layered:
                var layered = new CLayeredIcon(icon);
                AddPlt(resref, (ushort*)layered.Scheme, 0, layered.SchemeCount);
                break;
            case IconKind.Composite:
                var composite = new CCompositeIcon(icon);
                AddPlain(resref);
                AddPlain(composite.Resref2);
                AddPlain(composite.Resref3);
                break;
            case IconKind.Armor:
                var armor = new CArmorIcon(icon);
                int count = armor.SchemeCount, k = 0;
                ushort* shared = (ushort*)armor.Scheme, perLayer = (ushort*)armor.LayerSchemes;
                Span<byte> names = armor.Resrefs;
                for (int slot = 0; slot < EngineLayout.ArmorIconLayers; slot++)
                {
                    Span<byte> name = names.Slice(slot * EngineLayout.ArmorIconResRefStride, EngineLayout.ArmorIconResRefStride);
                    if (name[0] != 0 && (perLayer != null ? AddPlt(name, perLayer, k * count, count) : AddPlt(name, shared, 0, count))) k++;
                }
                if (k == 0) AddPlt(RadialIcons.DefaultArmorResRef, perLayer != null ? perLayer : shared, 0, count);
                break;
            default:
                AddPlain(resref);
                break;
        }
        return _w > 0;
    }

    /// <summary>One PLT layer through the engine's reader and <c>ImageDecode</c>'s lookup (see <see cref="Texel"/>), looked up in
    /// the palette <see cref="PaletteFor"/> picks. True when the PLT exists.</summary>
    private static bool AddPlt(ReadOnlySpan<byte> name, ushort* scheme, int first, int count)
    {
        if (scheme == null || (uint)count > RadialIcons.MaxScheme) return false;
        byte* c = stackalloc byte[RefLen + 1];
        if (RadialIcons.CName(name, c) == 0) return false;
        int w, h, bpp;
        byte* px = _getPlt(c, &w, &h, &bpp);
        if (px == null) return false;
        if (Fit(w, h, c))
        {
            ReadOnlySpan<byte> master = CX.Alloy.Renderer.On && CX.Alloy.Db.PltPalettes.Loaded ? CX.Alloy.Db.PltPalettes.Master : default;
            fixed (byte* m = master)
            {
                uint* pal = PaletteFor(m, (uint*)*_palette, *_paletteRows, out int rows);
                uint[] dst = _layer!;
                for (int i = 0; i < w * h; i++) dst[i] = Texel(pal, rows, scheme, first, count, px[2 * i], px[2 * i + 1]);
            }
            Blend(w * h);
        }
        ((delegate* unmanaged<byte*, int, int, void>)*_releasePlt)(px, w, h);
        return true;
    }

    /// <summary>The palette a PLT pixel is looked up in. With Alloy drawing, the engine's palette calls never reach the engine
    /// (<c>AurSetPalette</c> is replaced), so its buffer is empty or left over from before, and the master
    /// <paramref name="master"/> (null when Alloy is off) is the one the world's colours come from.</summary>
    internal static uint* PaletteFor(byte* master, uint* engine, int engineRows, out int rows)
    {
        rows = master != null ? CX.Alloy.Db.PltPalettes.Height : engineRows;
        return master != null ? (uint*)master : engine;
    }

    /// <summary><c>ImageDecode</c>'s lookup, <c>palette[(scheme[layer] &lt;&lt; 10) + index * 4]</c>, as RGBA with R in the low byte.
    /// Transparent where there is no palette, the layer is past the scheme or the row is past the palette, where the engine
    /// would read stale memory.</summary>
    internal static uint Texel(uint* palette, int rows, ushort* scheme, int first, int count, byte index, byte layer)
    {
        int row = layer < count ? scheme[first + layer] : -1;
        return palette != null && (uint)row < (uint)rows ? palette[(row << (PaletteRowShift - 2)) + index] : 0;
    }

    /// <summary>One plain layer: from its DDS when the race gives the name to a DDS, since the engine's uncompressed reader
    /// skips a DDS and would hand back the TGA beside it, a 1x1 stub for a replacement item icon; else uncompressed through
    /// the engine's reader (TGA/4PC).</summary>
    private static void AddPlain(ReadOnlySpan<byte> name)
    {
        byte* c = stackalloc byte[RefLen + 1];
        if (RadialIcons.CName(name, c) == 0) return;
        if (LayerFromDds(CX.Alloy.TexLoad.Winner(c, out _, out _)))
        {
            byte[]? dds = CX.Alloy.Db.TexRegistry.ReadResourceBytes(Marshal.PtrToStringAnsi((IntPtr)c) ?? "", ResTypes.Dds, out _);
            int dw = 0, dh = 0;
            uint[]? texels = dds == null ? null : DdsLayer(dds, out dw, out dh);
            if (texels != null)
            {
                if (Fit(dw, dh, c)) { texels.CopyTo(_layer!, 0); Blend(dw * dh); }
                return;
            }
        }
        int w, h, bpp, size, container, format;
        float alpha = 0;
        byte* px = (byte*)_getImage((IntPtr)c, &w, &h, &bpp, &size, &container, &format, &alpha, 0);
        if (px == null)
        {
            Log($"{Marshal.PtrToStringAnsi((IntPtr)c)} has no uncompressed image (DDS-only?) -- that layer is left out");
            return;
        }
        if ((bpp == 3 || bpp == 4) && Fit(w, h, c))
        {
            uint[] dst = _layer!;
            for (int i = 0; i < w * h; i++)
            {
                int o = i * bpp;
                dst[i] = (uint)(px[o] | px[o + 1] << 8 | px[o + 2] << 16 | (bpp == 4 ? px[o + 3] : 255) << 24);
            }
            Blend(w * h);
        }
        ((delegate* unmanaged<byte*, int, int, int, int, int, void>)*_releaseRaster)(px, w, h, bpp, size, container);
    }

    /// <summary>Whether a plain layer is read from its DDS: true when the race gives the layer's name to a DDS.</summary>
    internal static bool LayerFromDds(ushort winner) => winner == ResTypes.Dds;

    /// <summary>A DDS layer's texels, RGBA with R in the low byte, rows as the engine uploads them. Null = not a DDS this decodes.</summary>
    internal static uint[]? DdsLayer(byte[] dds, out int w, out int h)
    {
        w = h = 0;
        if (!CX.Alloy.DdsReader.Parse(dds, out CX.Alloy.DdsReader.Info info, out _) || !CX.Alloy.BcnDecode.Decodes(info.Format)
            || info.Faces != 1 || info.Present < 1) return null;
        int bpp = CX.Alloy.BcnDecode.PixelBytes(info.Format);
        byte[] px = new byte[info.W * info.H * bpp];
        CX.Alloy.BcnDecode.Unpack(dds.AsSpan(info.DataOffset), info.W, info.H, info.Format, px);
        uint[] texels = new uint[info.W * info.H];
        for (int i = 0; i < texels.Length; i++)
        {
            int o = i * bpp;
            texels[i] = (uint)(px[o] | px[o + 1] << 8 | px[o + 2] << 16 | (bpp == 4 ? px[o + 3] : 255) << 24);
        }
        w = info.W; h = info.H;
        return texels;
    }

    /// <summary>The first layer sets the canvas; a later one of another size is left out, loudly.</summary>
    private static bool Fit(int w, int h, byte* name)
    {
        if (w <= 0 || h <= 0) return false;
        if (_w == 0) { _w = w; _h = h; Grow(w * h); Array.Clear(_canvas!, 0, w * h); return true; }
        if (w == _w && h == _h) return true;
        Log($"{Marshal.PtrToStringAnsi((IntPtr)name)} is {w}x{h} on a {_w}x{_h} icon -- that layer is left out");
        return false;
    }

    /// <summary>Straight-alpha source-over of <see cref="_layer"/> onto <see cref="_canvas"/> (RGBA, R in the low byte) --
    /// the engine's stacked quads under <c>GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA</c>.</summary>
    internal static void Blend(int n)
    {
        uint[] src = _layer!, dst = _canvas!;
        for (int i = 0; i < n; i++)
        {
            uint s = src[i], sa = s >> 24;
            if (sa == 0) continue;
            uint d = dst[i], da = d >> 24;
            if (sa == 255 || da == 0) { dst[i] = s; continue; }
            uint keep = da * (255 - sa) / 255, oa = sa + keep, o = oa << 24;
            for (int sh = 0; sh < 24; sh += 8)
                o |= ((((s >> sh) & 255) * sa + ((d >> sh) & 255) * keep) / oa) << sh;
            dst[i] = o;
        }
    }

    /// <summary>The canvas cropped to its top-left <paramref name="cw"/>x<paramref name="ch"/> (the content of a
    /// power-of-two padded sheet: the first columns, and the LAST rows of a bottom-up raster) as a 32-bit bottom-up
    /// BGRA TGA, base64'd into <see cref="_b64"/>.</summary>
    internal static void Emit(int cw, int ch)
    {
        int n = TgaHeader + cw * ch * 4;
        if (_tga == null || _tga.Length < n) _tga = new byte[n];
        Span<byte> t = _tga.AsSpan(0, n);
        t[..TgaHeader].Clear();
        t[2] = 2;
        t[12] = (byte)cw; t[13] = (byte)(cw >> 8);
        t[14] = (byte)ch; t[15] = (byte)(ch >> 8);
        t[16] = 32;
        t[17] = 8;
        int o = TgaHeader;
        for (int y = _h - ch; y < _h; y++)
            for (int x = 0; x < cw; x++, o += 4)
            {
                uint p = _canvas![y * _w + x];
                t[o] = (byte)(p >> 16); t[o + 1] = (byte)(p >> 8); t[o + 2] = (byte)p; t[o + 3] = (byte)(p >> 24);
            }
        int max = Base64.GetMaxEncodedToUtf8Length(n);
        if (_b64 == null || _b64.Length < max + 1) _b64 = new byte[max + 1];
        Base64.EncodeToUtf8(t, _b64, out _, out _b64Len);
        _b64[_b64Len] = 0;
    }

    /// <summary>FNV-1a over the emitted TGA: a re-dye is a new synthetic resref, so it misses nk_loadimg's cache.</summary>
    private static uint Hash()
    {
        uint h = 2166136261;
        foreach (byte b in _b64.AsSpan(0, _b64Len)) h = (h ^ b) * 16777619;
        return h;
    }

    /// <summary>A model view's synthetic resref: its TGA hash mixed with its key, so two views of one size and stand-in do not share
    /// nk_loadimg's cached image (and so one texture).</summary>
    internal static string ModelRef(uint tgaHash, string key)
    {
        uint h = tgaHash;
        foreach (char c in key) h = (h ^ c) * 16777619;
        return $"cx{h:x8}";
    }

    private static void SetRef(string name)
    {
        NativeMemory.Clear(_ref, RefLen + 1);
        for (int i = 0; i < name.Length && i < RefLen; i++) _ref[i] = (byte)name[i];
    }

    private static void Grow(int n)
    {
        if (_canvas != null && _canvas.Length >= n) return;
        _canvas = new uint[n];
        _layer = new uint[n];
    }

    private static void Log(string line)
    {
        if (_logged++ < LogCap) _log?.Always("NuiItemIcons: " + line);
    }

    /// <summary>Off-device: the parser, the palette choice and lookup, the blend and the emitted TGA's header, crop and byte order, and that
    /// the base64 round-trips. Palette oracle: hand-written RGBA bytes in the engine's layout, a row of 256 entries and a scheme entry of
    /// slot * 256 + colour, with a stale buffer grown only to its highest set slot. Stand-in oracle: <c>DefaultIcon</c> cells written out of
    /// the shipped <c>baseitems.2da</c> (armour, cloak). The two hooks and the icon walk are live-unverified here.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        SelfCheckDevTga(log);
        var check = new Checker(log);
        byte* s = stackalloc byte[32];
        uint oid;
        void Put(string v) { for (int i = 0; i < v.Length; i++) s[i] = (byte)v[i]; s[v.Length] = 0; }
        Put("@item:7f0012A3?2"); check.Expect(ImageNames.TryItem(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s), out oid) && oid == 0x7f0012a3, "hex id parsed, case-blind, suffix ignored");
        Put("@item:2a"); check.Expect(ImageNames.TryItem(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s), out oid) && oid == 42, "short id");
        Put("@item:"); check.Expect(!ImageNames.TryItem(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s), out _), "no digits is not ours");
        Put("@items:1"); check.Expect(!ImageNames.TryItem(MemoryMarshal.CreateReadOnlySpanFromNullTerminated(s), out _), "another prefix is not ours");

        byte* l = stackalloc byte[400];
        void PutLook(string v) { for (int i = 0; i < v.Length; i++) l[i] = (byte)v[i]; l[v.Length] = 0; }
        string models = "0003" + "0000" + "0000" + "0000" + "0000" + "0000" + "000a" + "0007" + "0002" + string.Concat(System.Linq.Enumerable.Repeat("0000", 9)) + "0012";
        string armor = "@look:0010" + "4d" + "00" + models + "0102030405ff";
        Look look;
        PutLook(armor);
        check.Expect(ParseLook(l, &look) && look.BaseItem == 16 && look.Gender == (byte)'M' && look.Models[6] == 10
                     && look.Models[7] == 7 && look.Models[18] == 0x12 && look.Colors[0] == 1 && look.Colors[5] == 0xff
                     && look.PartColors[0] == 0xff && look.PartColors[113] == 0xff, "@look: armor, no per-part colours = all inherit");
        PutLook(armor + string.Concat(System.Linq.Enumerable.Repeat("ff", 42)) + "2a" + string.Concat(System.Linq.Enumerable.Repeat("ff", 71)));
        check.Expect(ParseLook(l, &look) && look.PartColors[42] == 0x2a && look.PartColors[41] == 0xff, "@look: per-part colours, part-major");
        PutLook(armor + "f"); check.Expect(!ParseLook(l, &look), "@look: a trailing half byte is refused");
        PutLook("@look:0010"); check.Expect(!ParseLook(l, &look), "@look: a truncated string is refused");
        PutLook("@item:0010"); check.Expect(!ParseLook(l, &look), "@look: another prefix is not ours");

        check.Expect(StandIn("iit_chest", out string stand) && stand == "iit_chest", "an icon CX cannot compose stands in with the base item's own DefaultIcon");
        check.Expect(StandIn("ICloak_M_001", out stand) && stand == "icloak_m_001", "a cell is read as a resref, lower case");
        check.Expect(StandIn(" iit_chest ", out stand) && stand == "iit_chest", "a padded cell names the same icon");
        check.Expect(!StandIn(null, out stand) && stand.Length == 0, "an unreadable row names no stand-in");
        check.Expect(!StandIn("", out stand) && !StandIn("****", out stand), "a blank cell names no stand-in");
        check.Expect(!StandIn("iit_chest_far_too_long", out stand) && !StandIn("iit chest", out stand), "text that is no resref names no stand-in");

        const int MetalRow = 3 * 256 + 5, MasterRows = 7 * 256, StaleRows = 2 * 256;
        byte[] master = new byte[MasterRows * 256 * 4];
        uint[] stale = new uint[StaleRows * 256];
        int at = ((MetalRow << 8) + 7) * 4;
        master[at] = 0x11; master[at + 1] = 0x22; master[at + 2] = 0x33; master[at + 3] = 0xff;
        ushort* scheme = stackalloc ushort[10];
        scheme[2] = MetalRow;
        fixed (byte* mb = master)
        fixed (uint* sp = stale)
        {
            uint* mp = (uint*)mb;
            uint* pal = PaletteFor(mb, sp, StaleRows, out int rows);
            check.Expect(rows == MasterRows && Texel(pal, rows, scheme, 0, 10, 7, 2) == 0xff332211, "the master wins over a stale engine buffer: the metal layer keeps its colour, R in the low byte");
            pal = PaletteFor(null, sp, StaleRows, out rows);
            check.Expect(rows == StaleRows && pal == sp && Texel(pal, rows, scheme, 0, 10, 7, 2) == 0, "no master (Alloy off): the engine's own buffer, and a row past it is left transparent");
            check.Expect(Texel(mp, MasterRows, scheme, 1, 9, 7, 1) == 0xff332211 && Texel(mp, MasterRows, scheme, 0, 10, 7, 10) == 0 && Texel(null, MasterRows, scheme, 0, 10, 7, 2) == 0, "a scheme block read from an offset indexes its own layers; a layer past the scheme, or no palette at all, is transparent");
        }

        uint[]? savedC = _canvas, savedL = _layer; byte[]? savedT = _tga, savedB = _b64; int sw = _w, sh = _h, sl = _b64Len;
        try
        {
            _canvas = null; Grow(4);
            _canvas![0] = 0xff0000ff; _layer![0] = 0x8000ff00;
            _canvas[1] = 0; _layer[1] = 0x80123456;
            _canvas[2] = 0xff0000ff; _layer[2] = 0;
            Blend(3);
            check.Expect(_canvas[0] >> 24 == 255 && (_canvas[0] & 255) is > 120 and < 135 && ((_canvas[0] >> 8) & 255) is > 120 and < 135, "half over opaque mixes");
            check.Expect(_canvas[1] == 0x80123456 && _canvas[2] == 0xff0000ff, "over transparent copies; transparent leaves");

            _w = 2; _h = 2;
            _canvas[0] = 0xff000001; _canvas[1] = 0xff000002; _canvas[2] = 0xff000003; _canvas[3] = 0xff000004;
            Emit(1, 1);
            byte[] tga = Convert.FromBase64String(System.Text.Encoding.ASCII.GetString(_b64!, 0, _b64Len));
            check.Expect(tga.Length == TgaHeader + 4 && tga[2] == 2 && tga[12] == 1 && tga[14] == 1 && tga[16] == 32 && tga[17] == 8, "TGA header: 1x1, 32-bit, bottom-up");
            check.Expect(tga[TgaHeader + 2] == 3 && tga[TgaHeader + 3] == 255, "the crop keeps the first column of the LAST row, as BGRA");
        }
        finally
        {
            _canvas = savedC; _layer = savedL; _tga = savedT; _b64 = savedB; _w = sw; _h = sh; _b64Len = sl;
        }
        log.Info(check.Ok ? "NuiItemIcons.SelfCheck: passed" : "NuiItemIcons.SelfCheck: FAILED");
    }
}
