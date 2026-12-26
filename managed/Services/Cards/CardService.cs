using System;
using System.Buffers;
using System.Buffers.Text;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Inventory;
using CX.Services.Nui;
using CX.Services.NuiItems;
using CX.Services.Panels;
using CX.Services.Quickbar;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Cards;

/// <summary>Where the pointer hit that drove the current hover card came from.</summary>
internal enum HoverSource { None, Nui, CxUi, StockGui, Menu }

/// <summary>
/// Draws the cards a server declares for NUI elements, CX inventory/quickbar items, and stock GUI items
/// (<c>docs/ui-policy-contract.md</c>). One window on the above-NUI layer takes no input; each frame it resolves
/// the hovered element or item, and a <see cref="CardPresenter"/> decides what shows. The <c>card</c> capability is
/// advertised only while the hit test is armed and <c>nui.cards</c> is on.
/// </summary>
public sealed unsafe class CardService : IExtenderService
{
    private sealed unsafe class CardServiceState
    {
        public readonly CardPresenter Presenter = new();
        /// <summary>The game's GUI art for a card that wears the native look; one skin draws every card on screen and auto-rearms across modules.</summary>
        public readonly ThemedSkin Skin = new();
        public bool Ready;
        public NuiHit Forced;
        public string ForcedKey = "";
        public int FileGen = -1;
        public long LoadedAt;
        public bool LateDone;
        public NkTooltipFn NkTooltipOrig;
        public ExtenderLog? Log;
    }

    private static CardServiceState _s = new();
    private static readonly IntPtr GuiManSym = Native.Sym(SymbolMap.GuiMan);

    /// <summary><c>CGuiObject::GetGuiObjType</c> four-character tags for stock inventory, container, store and barter boxes.</summary>
    private const int TagInvB = 0x496e7642; // not-an-offset: 'InvB'
    private const int TagInvM = 0x496e764d; // not-an-offset: 'InvM'
    private const int TagInvR = 0x496e7652; // not-an-offset: 'InvR'
    private const int TagCtnr = 0x43746e72; // not-an-offset: 'Ctnr'
    private const int TagStor = 0x53746f72; // not-an-offset: 'Stor'
    private const int TagBart = 0x42617274; // not-an-offset: 'Bart'

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        UiCategory.Declare();
        var s = _s;
        s.Log = log;
        CardRegistry.Init(log);
        SelfCheckGuard.Run("CardSelfCheck", log, () => CardSelfCheck.Run(log));
        s.Presenter.SubjectOf = Subject;
        Capabilities.Register("card", 11, static () => RustHost.CardsCapabilityLive(_s.Ready, NuiKnobs.Enabled.V, NuiKnobs.Cards.V, NuiHitTest.Armed));
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
        NuiKnobs.Cards.Changed += Capabilities.Refresh;
        TextRig.FontChanged += PanelFonts.WantAll;
        if (Native.Sym(SymbolMap.NkTooltip) != IntPtr.Zero)
        {
            s.NkTooltipOrig = hooks.InstallNkTooltip(&OnNkTooltip);
            if (s.NkTooltipOrig == null) log.Info("Cards: nk_tooltip did not hook -- stock NUI tooltips stay visible under cards");
        }
        else log.Info("Cards: nk_tooltip symbol absent -- stock NUI tooltips stay visible under cards");
        new Window(0, 0, 0, 0) { Focusable = false, Layer = UiLayer.AboveNui, DrawContent = Draw };
        s.Ready = true;
    }

    [UnmanagedCallersOnly]
    private static void OnNkTooltip(IntPtr ctx, IntPtr text)
    {
        if (SuppressesNuiTooltip) return;
        var orig = _s.NkTooltipOrig;
        if (orig != null) orig(ctx, text);
    }

    /// <summary>True when cards are active and a non-empty card matches item <paramref name="clientOid"/>
    /// (exact <c>@item:&lt;hex&gt;</c> or <c>@item:*</c> prefix). Zero-alloc.</summary>
    internal static bool CoversItem(uint clientOid)
    {
        if (!NuiKnobs.Enabled.V || !NuiKnobs.Cards.V) return false;
        return HasItemCard(clientOid);
    }

    /// <summary>Registry-only item match check (used by <see cref="CoversItem"/> and self-checks). Zero-alloc.</summary>
    internal static bool HasItemCard(uint clientOid)
    {
        if (clientOid == 0 || clientOid == InventoryModel.Invalid || CardRegistry.Count == 0) return false;
        uint serverId = clientOid & ~ImageNames.ServerIdBit;
        Span<char> buf = stackalloc char[CardLimits.MaxKeyBytes];
        ImageNames.Item.AsSpan().CopyTo(buf);
        if (!serverId.TryFormat(buf[ImageNames.Item.Length..], out int w, "x")) return false;
        ReadOnlySpan<char> key = buf[..(ImageNames.Item.Length + w)];
        CardSet? set = CardRegistry.Find(key) ?? CardRegistry.FindPrefix(key);
        return set is { Cards.Length: > 0 };
    }

    /// <summary>True while a rich card covers the currently hovered stock GUI item, so the stock tooltip stands down. Zero-alloc.</summary>
    internal static bool SuppressesStockTooltip
    {
        get
        {
            var s = _s;
            if (!s.Ready || !NuiKnobs.Enabled.V || !NuiKnobs.Cards.V || CardRegistry.Count == 0) return false;
            return TryResolveStockGuiItem(out uint oid, out _, out _) && HasItemCard(oid);
        }
    }

    /// <summary>True while a rich card covers the currently hovered NUI element, so <c>nk_tooltip</c> stands down. Zero-alloc.</summary>
    internal static bool SuppressesNuiTooltip
    {
        get
        {
            var s = _s;
            if (!s.Ready || !NuiKnobs.Enabled.V || !NuiKnobs.Cards.V || CardRegistry.Count == 0) return false;
            return NuiHitTest.TryGetCurrent(out NuiHit hit) && CardPresenter.Lookup(in hit) is { Cards.Length: > 0 };
        }
    }

    /// <summary>Build a synthetic <see cref="NuiHit"/> for an item icon at (<paramref name="x"/>, <paramref name="y"/>,
    /// <paramref name="w"/>, <paramref name="h"/>). Zero-alloc.</summary>
    internal static NuiHit MakeItemHit(uint clientOid, float x, float y, float w, float h)
    {
        uint serverId = clientOid & ~ImageNames.ServerIdBit;
        var hit = new NuiHit { Element = (IntPtr)(nint)clientOid, Row = -1, X = x, Y = y, W = w, H = h };
        Span<byte> buf = hit.ImageBuffer();
        "@item:"u8.CopyTo(buf);
        if (Utf8Formatter.TryFormat(serverId, buf[6..], out int written, new StandardFormat('x')))
            hit.ImageLen = 6 + written;
        return hit;
    }

    /// <summary>Inspect <c>CGuiMan</c>'s highlighted stock GUI widget for an item under the pointer. Zero-alloc.</summary>
    private static bool TryResolveStockGuiItem(out uint oid, out int mx, out int my)
    {
        oid = InventoryModel.Invalid; mx = my = 0;
        if (!GameGate.InGame || Native.ModalPanelUp()) return false;
        IntPtr gmPtr = GuiManSym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)GuiManSym;
        if (gmPtr == IntPtr.Zero || EngineLayout.GuiManHiliteObject == 0 || EngineLayout.GuiManCapture == 0 || EngineLayout.GuiObjTypeSlot == 0
            || EngineLayout.GuiManMouseX == 0 || EngineLayout.GuiManMouseY == 0 || EngineLayout.GuiManVpH == 0)
            return false;
        var gm = new CGuiMan(gmPtr);
        mx = gm.MouseX;
        my = gm.VpHeight - gm.MouseY;
        if (UiHost.HitTest(mx, my) != null || UiInputService.NuiCovers(mx, my)) return false;
        if (gm.MouseCapture != IntPtr.Zero) return false;
        IntPtr hilite = gm.HiliteObject;
        if (hilite == IntPtr.Zero) return false;
        int tag = new CGuiObject(hilite).GetGuiObjType();
        if (tag == TagInvB)
            oid = EngineLayout.InvboxItemId != 0 ? new CGuiInvbox(hilite).ItemId : InventoryModel.Invalid;
        else if (tag is TagInvM or TagInvR or TagCtnr or TagStor or TagBart)
            oid = EngineLayout.InvboxHoveredId != 0 ? new CGuiInvbox(hilite).HoveredId : InventoryModel.Invalid;
        else if (EngineLayout.QuickbarButtons != 0 && EngineLayout.QuickbarButtonStride != 0
                 && EngineLayout.QuickButtonType != 0 && EngineLayout.QuickButtonItem != 0)
        {
            IntPtr qbPanel = QuickbarNative.Panel();
            if (QuickbarNative.Index(qbPanel, hilite) >= 0)
            {
                var qb = new CGuiQuickButton(hilite);
                if (qb.Type == QuickbarNative.TypeItem) oid = qb.ItemOid;
            }
        }
        return oid != 0 && oid != InventoryModel.Invalid;
    }

    /// <summary>Ordered hover resolution: forced test key, the item menu the pointer is over (one of its rows, or nothing), NUI, CX inventory, CX quickbar, then stock GUI items. Zero-alloc.</summary>
    private static bool TryResolveHover(CardServiceState s, out NuiHit hit, out HoverSource source)
    {
        string force = NuiKnobs.CardForce.V;
        if (force.Length > 0) { hit = Forced(s, force); source = HoverSource.Nui; return true; }
        if (ItemMenuService.UnderPointer)
        {
            bool row = ItemMenuService.TryGetHoveredRow(out hit);
            source = row ? HoverSource.Menu : HoverSource.None;
            return row;
        }
        if (NuiHitTest.TryGet(out hit) && !NuiOverlay.Faded(in hit)) { source = HoverSource.Nui; return true; }
        if (InventoryService.TryGetHoveredItem(out uint oid, out float x, out float y, out float w, out float h))
        {
            hit = MakeItemHit(oid, x, y, w, h);
            source = HoverSource.CxUi;
            return true;
        }
        if (QuickbarService.TryGetHoveredItem(out oid, out x, out y, out w, out h))
        {
            hit = MakeItemHit(oid, x, y, w, h);
            source = HoverSource.CxUi;
            return true;
        }
        if (TryResolveStockGuiItem(out oid, out int mx, out int my))
        {
            float half = 16f * Metrics.Scale;
            hit = MakeItemHit(oid, mx - half, my - half, half * 2f, half * 2f);
            source = HoverSource.StockGui;
            return true;
        }
        hit = default;
        source = HoverSource.None;
        return false;
    }

    /// <summary>Hide any live vanilla tooltip bubble immediately when a card covers a stock GUI item.</summary>
    private static void HideVanillaTooltipIfLive()
    {
        if (EngineFn.GuiManHideTooltipText == null || EngineLayout.GuiManTipBubble == 0) return;
        IntPtr gmPtr = GuiManSym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)GuiManSym;
        if (gmPtr == IntPtr.Zero) return;
        var gm = new CGuiMan(gmPtr);
        if (gm.TooltipBubble != IntPtr.Zero) EngineFn.GuiManHideTooltipText(gmPtr);
    }

    /// <summary><c>nui.cardfile</c>: policy lines read as if a server had sent them, for building and testing cards. Read again
    /// whenever the registry is empty and has changed since, because a login clears it.</summary>
    private static void LoadTestFile(CardServiceState s)
    {
        string path = NuiKnobs.CardFile.V;
        if (path.Length == 0 || CardRegistry.Count > 0 || CardRegistry.Gen == s.FileGen) return;
        if (ReadFile(s, "nui.cardfile", path) is { } text) s.Log?.Always($"Cards: nui.cardfile applied {ServerPolicy.Apply(text)} line(s)");
        s.FileGen = CardRegistry.Gen;
        s.LoadedAt = Environment.TickCount64;
        s.LateDone = false;
    }

    /// <summary><c>nui.cardlatefile</c>: the lines of that file, applied once <c>nui.cardlatesec</c> seconds have passed since the card file was read.</summary>
    private static void ApplyLate(CardServiceState s)
    {
        string path = NuiKnobs.CardLateFile.V.Trim();
        if (!RustHost.CardsLateFileReady(s.LateDone, s.LoadedAt, Environment.TickCount64, NuiKnobs.CardLateSec.V, path.Length > 0)) return;
        s.LateDone = true;
        if (ReadFile(s, "nui.cardlatefile", path) is { } text) s.Log?.Always($"Cards: nui.cardlatefile applied {ServerPolicy.Apply(text)} line(s)");
    }

    /// <summary>The text of the file a test knob names, or null with the reason logged. Nothing a bad path throws leaves here.</summary>
    private static string? ReadFile(CardServiceState s, string knob, string path)
    {
        try { return File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            s.Log?.Always($"Cards: {knob} could not be read: {e.Message}");
            return null;
        }
    }

    /// <summary>The name and stack size the client knows for an item, by the server's object id.</summary>
    private static PanelSubject Subject(uint serverId)
    {
        uint id = serverId | ImageNames.ServerIdBit;
        IntPtr item = RadialIcons.Item((IntPtr)id);
        if (item == IntPtr.Zero) return default;
        int stack = new CNWCItem(item).StackSize;
        return new PanelSubject(Native.ObjectName(id), stack.ToString(System.Globalization.CultureInfo.InvariantCulture));
    }

    /// <summary>The per-frame draw: read the hit, update the card, draw each card's background, icons, then text.</summary>
    private static void Draw()
    {
        var s = _s;
        if (!NuiKnobs.Enabled.V || !NuiKnobs.Cards.V)
        {
            if (s.Presenter.Alpha > 0f) s.Presenter.Cut();
            return;
        }
        LoadTestFile(s);
        ApplyLate(s);
        CardLooks.Sync(s.Log);
        bool has = TryResolveHover(s, out NuiHit hit, out HoverSource source);
        s.Presenter.Update(has, in hit);
        if (has && source == HoverSource.StockGui && s.Presenter.Hovering) HideVanillaTooltipIfLive();
        bool wantsNative = s.Presenter.WantsNative(Theme.IsNative);
        Skin? skin = s.Skin.ArmOnly(s.Log);
        if (skin == null && wantsNative && s.Skin.Raw.Arm(s.Log, ""))
            skin = s.Skin.Raw;
        bool armed = wantsNative && skin != null;
        if (!s.Presenter.Prepare(TextRig.ViewportW, TextRig.ViewportH, armed)) return;
        float a = s.Presenter.Alpha;
        PanelView[] views = s.Presenter.Views!;
        if (skin != null) Art(skin, views, s.Presenter, a);
        for (int i = 0; i < views.Length; i++) DrawView(views[i], s.Presenter.X(i), s.Presenter.Y(i), a);
    }

    /// <summary>Every native card's art, under all the flat geometry and text: one pass of the one skin, flushed before
    /// the first card draws. Nothing is emitted while no card wears it.</summary>
    private static void Art(Skin skin, PanelView[] views, CardPresenter p, float alpha)
    {
        int n = 0;
        for (int i = 0; i < views.Length; i++) n += views[i].Art.Count;
        if (n == 0) return;
        skin.Begin();
        for (int i = 0; i < views.Length; i++)
        {
            float x = p.X(i), y = p.Y(i);
            List<SkinRect> art = views[i].Art;
            for (int j = 0; j < art.Count; j++)
            {
                SkinRect r = art[j];
                skin.Draw(r.Part, x + r.X0, y + r.Y0, x + r.X1, y + r.Y1);
            }
        }
        skin.Flush(alpha);
    }

    private static void DrawView(PanelView v, float x, float y, float a)
    {
        TextRig.DrawBatch(v.Back.AsSpan(), v.Back.VertexCount, a, x, y);
        for (int i = 0; i < v.Icons.Count; i++)
        {
            IconDraw ic = v.Icons[i];
            if (ic.Look != null) CardLooks.Draw(ic.Look, x + ic.X, y + ic.Y, ic.W, ic.H, a * ic.Alpha);
            else if (ic.Model != null) DrawModel(ic.Model, x + ic.X, y + ic.Y, ic.W, ic.H, a * ic.Alpha);
            else if (ic.Item != 0) RadialIcons.Draw((IntPtr)(ic.Item | ImageNames.ServerIdBit), x + ic.X, y + ic.Y, ic.W, ic.H, a * ic.Alpha);
            else if (ic.Crop.Set) DrawCropped(ic.Src, ic.Crop, x + ic.X, y + ic.Y, ic.W, ic.H, a * ic.Alpha);
            else DrawResref(ic.Src, x + ic.X, y + ic.Y, ic.W, ic.H, a * ic.Alpha);
        }
        TextRig.DrawBatch(v.Text.AsSpan(), v.Text.VertexCount, a, x, y);
        if (v.Pulse != null) TextRig.DrawBatch(v.Pulse.AsSpan(), v.Pulse.VertexCount, a * PanelPulse.Alpha(Environment.TickCount64, v.PulseMin, v.PulsePeriodMs, v.PulseWave), x, y);
    }

    /// <summary>A model view stretched to the box. Nothing until the doll has been built and drawn once.</summary>
    private static void DrawModel(string key, float x, float y, float w, float h, float a)
    {
        uint tex = NuiModelView.Show(key, out _, out _);
        if (tex != 0) TextRig.DrawIconTid((int)tex, x, y, w, h, a, flipV: true);
    }

    /// <summary>A resref icon at its art's own proportions, centred in the box.</summary>
    private static void DrawResref(string resref, float x, float y, float w, float h, float a)
    {
        if (string.IsNullOrEmpty(resref) || !AurTex.Ready) return;
        Span<byte> name = stackalloc byte[RadialIcons.ResRefLen];
        name.Clear();
        for (int i = 0; i < resref.Length && i < name.Length; i++) name[i] = (byte)resref[i];
        IconFrames.Fit(IconFrames.Read(name, false), ref x, ref y, ref w, ref h, out float u1, out float v0);
        TextRig.DrawIconTid(TextRig.ResolveTid(resref), x, y, w, h, a, u1, v0);
    }

    /// <summary>The part <paramref name="crop"/> of a resref's texture, stretched to the box. Textures are bottom-up, so the crop's top is
    /// the larger v.</summary>
    private static void DrawCropped(string resref, CropRect crop, float x, float y, float w, float h, float a)
    {
        if (string.IsNullOrEmpty(resref) || !AurTex.Ready) return;
        TextRig.DrawIconRegion(TextRig.ResolveTid(resref), x, y, w, h, a, crop.X, 1f - crop.Y, crop.X + crop.W, 1f - crop.Y - crop.H);
    }

    /// <summary>The pointer-free hit <c>nui.cardforce</c> stands in: an element with that id at a fixed place.</summary>
    private static NuiHit Forced(CardServiceState s, string key)
    {
        if (s.ForcedKey != key)
        {
            s.ForcedKey = key;
            s.Forced = new NuiHit { Element = (IntPtr)1, Row = -1, X = 160f, Y = 200f, W = 64f, H = 64f };
            if (System.Text.Encoding.UTF8.TryGetBytes(key, s.Forced.TokenBuffer(), out int n)) s.Forced.TokenLen = n;
            else s.Log?.Always($"Cards: nui.cardforce is over {NuiHit.TokenCap} bytes, longer than any element id -- it matches nothing");
        }
        return s.Forced;
    }
}
