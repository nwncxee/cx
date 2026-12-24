using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Radial;

namespace CX.Services.Inventory;

/// <summary>What a world pick hit: nothing, the ground, or a game object.</summary>
internal enum WorldKind { None, Ground, Object }

/// <summary>A world pick: the kind, the object's id and <c>GetGameobjectHit</c> type (0 for ground), and the hit point.</summary>
internal readonly record struct WorldHit(WorldKind Kind, uint Oid, int Type, Vector3 Point);

/// <summary>
/// Thin C# facade over <c>cx_host::services::inventory</c>. All 9 inventory hooks, per-frame backpack/container reads,
/// label sync, world picking, barter/store helpers, and stock senders live in Rust.
/// </summary>
internal static unsafe class InventoryNative
{
    private sealed class NativeState
    {
        public ExtenderLog? Log;
        public readonly RustInvItemData[] EqBuf = new RustInvItemData[InventoryModel.Slots.Length];
        public readonly RustInvItemData[] BagBuf = new RustInvItemData[InventoryModel.MaxItems];
        public readonly RustInvItemData[] LootBuf = new RustInvItemData[LootModel.MaxItems];
    }

    private static readonly NativeState _s = new();

    /// <summary><c>CNWCItem::ActivateRadialMenu</c> flags the stock widgets pass: possessed, and possessed + equipped;
    /// a container's cell passes possessed for a bag, none (the ground menu) for a placeable.</summary>
    internal const int RadialGround = 0, RadialPossessed = 1, RadialEquipped = 3;

    /// <summary><c>GetGameobjectHit</c> types (the gob's object type) the drops act on.</summary>
    internal const int HitCreature = 5, HitItem = 6, HitPlaceable = 9;

    /// <summary><c>CGuiStoreInvBox::GetGuiObjType</c>'s tag, an open store's item box, where the stock drag sells.</summary>
    public const int StoreBoxTag = 0x53746f72;   // not-an-offset: 'Stor'

    private const byte VerbDrop = 1, VerbUse = 2, VerbBarter = 3;

    /// <summary>Resolve symbols/layouts and install all 9 inventory hooks in <c>cx_host::services::inventory</c>.</summary>
    public static bool Attach(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        var cbs = new RustInvCallbacks
        {
            OnSetVisible = (nuint)(delegate* unmanaged[Cdecl]<byte, byte, void>)&OnSetVisibleCb,
            OnYield = (nuint)(delegate* unmanaged[Cdecl]<void>)&OnYieldCb,
            OnNotice = (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnNoticeCb,
        };
        return RustHost.InvAttach(hooks, in cbs);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnSetVisibleCb(byte show, byte notify)
        => InventoryService.OnSetVisible(show != 0, notify != 0);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnYieldCb()
        => InventoryService.Yield();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnNoticeCb(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(_s.Log, msg);
    }

    // ---- hooks / state bridges ----

    /// <summary>Make the hidden stock panel the player's, as its own open does.</summary>
    public static void Adopt() => RustHost.InvAdopt();

    internal static void TrackBarterAdd(uint oid) => RustHost.InvTrackBarterAdd(oid);

    internal static void TrackBagAdd(uint oid) => RustHost.InvTrackBagAdd(oid);

    internal static bool IsBartered(uint oid) => RustHost.InvIsBartered(oid);

    /// <summary>Clear tracked barter offers (e.g. on module unload or test reset).</summary>
    internal static void Clear() => RustHost.InvClearBartered();

    /// <summary>The backpack add counter: taken when a page is asked for, it tells what came after.</summary>
    public static int BagSeq => RustHost.InvBagSeq();

    /// <summary>The equip-slot update counter: bumped on every <c>EquipToInventorySlot</c> call.</summary>
    public static int EquipSeq => RustHost.InvEquipSeq();

    /// <summary>Latest inbound server-forced <c>SelectPanel</c> sequence/page and external inventory-mutating event sequence
    /// (store confirmation/close, dialog entry/close, barter accept/close).</summary>
    public static void ServerEvents(out int panelSeq, out int panelPage, out int extSeq)
        => RustHost.InvServerEvents(out panelSeq, out panelPage, out extSeq);

    /// <summary>Whether the player panel is idle and safe for a silent worn-slot warm-up.</summary>
    public static bool CanWarmup(IntPtr panel) => RustHost.InvCanWarmup(panel);

    /// <summary>Has the server sent an item on backpack page <paramref name="page"/> since <paramref name="since"/>?</summary>
    public static bool BagArrived(int page, int since) => RustHost.InvBagArrived(page, since);

    /// <summary>Drop items remembered on <paramref name="page"/> that were not re-sent after <paramref name="since"/>.</summary>
    public static void PruneBagPage(int page, int since) => RustHost.InvPruneBagPage(page, since);

    // ---- lookups ----

    public static uint PlayerId() => RustHost.InvPlayerId();

    public static IntPtr MyPanel() => RustHost.InvMyPanel();

    public static bool IsMyPanel(IntPtr panel) => RustHost.InvIsMyPanel(panel);

    public static bool ContainerMode(IntPtr panel) => RustHost.InvContainerMode(panel);

    /// <summary>The CX window covers the pointer while the target cursor grades: <paramref name="obj"/> is the CNWCObject* of
    /// the item under it, Zero over an empty cell or the frame. Game thread, per frame; allocates nothing.</summary>
    internal static bool Cover(InventoryWindow w, out IntPtr obj)
    {
        obj = IntPtr.Zero;
        if (!w.Aim(out uint oid)) return false;
        if (oid == InventoryModel.Invalid) return true;
        obj = RustHost.InvItemNwcObject(oid);
        return true;
    }

    /// <summary>Resolve the engine's live target cursor at item <paramref name="oid"/>.</summary>
    public static string FireTarget(uint oid)
    {
        IntPtr mode = TargetFire.Live();
        if (mode == IntPtr.Zero) return "no target mode is up";
        IntPtr obj = RustHost.InvItemNwcObject(oid);
        if (obj == IntPtr.Zero) return "not an item";
        if (!TargetFire.Fire(mode, obj)) return "the fire hooks are not up";
        return TargetFire.Live() == IntPtr.Zero ? "resolved" : "the mode refused it and stays up";
    }

    public static int Mods() => RustHost.InvMods();

    // ---- per-frame snapshots ----

    private static InvItem FromRust(in RustInvItemData r) => new()
    {
        Oid = r.Oid,
        X = r.X,
        Y = r.Y,
        W = r.W,
        H = r.H,
        Stack = r.Stack,
        BaseId = r.BaseId,
        SlotMask = r.SlotMask,
        Ghost = r.Ghost,
        Stackable = r.Stackable,
        Container = r.Container,
        CastSpell = r.CastSpell,
        Unusable = r.Unusable,
        Unidentified = r.Unidentified,
    };

    /// <summary>Copy the player's inventory into <paramref name="m"/>. Render thread; allocates nothing.</summary>
    public static void Fill(InventoryModel m)
    {
        RustInvFillBackpackResult res = RustHost.InvFillBackpack(_s.EqBuf, _s.BagBuf);
        if (res.Ok == 0) { m.Count = 0; return; }
        for (int i = 0; i < m.Equipped.Length; i++) m.Equipped[i] = FromRust(in _s.EqBuf[i]);
        m.Gold = res.Gold;
        m.WeightTenths = res.WeightTenths;
        int n = Math.Min(res.Count, m.Items.Length);
        for (int i = 0; i < n; i++) m.Items[i] = FromRust(in _s.BagBuf[i]);
        m.Count = n;
        if (res.EpochBumped != 0) m.Epoch++;
    }

    /// <summary>The id each paper-doll slot shows (<see cref="InventoryModel.Slots"/> order): the stock panel's slot box,
    /// else the creature's own slot (<paramref name="worn"/>, by the mask's bit) for a panel never built.</summary>
    internal static void WornIds(ReadOnlySpan<uint> boxes, ReadOnlySpan<uint> worn, Span<uint> ids)
        => RustHost.InvResolveWornIds(boxes, worn, ids);

    /// <summary>Mirror the player's open container into <paramref name="m"/>. Render thread, no allocation when steady.</summary>
    public static void FillLoot(LootModel m, IntPtr panel, long now, long grace)
    {
        RustInvFillLootResult res = RustHost.InvFillLoot(
            panel, m.Oid, m.IsItem, m.OpenedAt, m.Awaiting, m.Fresh, now, grace, _s.LootBuf, out string? title);
        if (res.Reset != 0)
        {
            m.Reset(res.Oid, now);
            if (res.Open == 0) return;
            m.IsItem = res.IsItem != 0;
            m.Title = title ?? "";
            m.Pages = res.Pages;
            if (m.Pages > 1) m.Ask(0, now);
        }
        if (res.Open == 0) return;
        m.Pages = res.Pages;
        m.EnginePage = res.EnginePage;
        if (res.ArrivedPage >= 0) m.Arrived(res.ArrivedPage);
        if (res.ArrivedGrace != 0) m.Arrived(0);
        int n = Math.Min(res.Count, m.Items.Length);
        for (int i = 0; i < n; i++) m.Items[i] = FromRust(in _s.LootBuf[i]);
        m.Count = n;
        if (res.EpochBumped != 0) m.Epoch++;
    }

    /// <summary>Turn the stock container view one page forward or back.</summary>
    public static void LootStep(IntPtr panel, bool forward) => RustHost.InvLootStep(panel, forward);

    /// <summary>Close the open container via <c>SetContainerGUIVisible(0, notify: 1)</c> so the server closes only the container and keeps the inventory open.</summary>
    public static void CloseContainer(IntPtr panel) => RustHost.InvCloseContainer(panel);

    /// <summary>Mark the cached AC and max-weight labels stale so the next draw re-reads them.</summary>
    public static void InvalidateLabels() => RustHost.InvInvalidateLabels();

    /// <summary>Clear remembered label inputs and tracked barter offers (e.g. on module unload or relog).</summary>
    public static void ResetLabels() => RustHost.InvResetLabels();

    /// <summary>Run the stock <c>SetCharacterData</c> when stale (or forced) and refresh AC and max-weight labels.</summary>
    public static void RefreshLabels(InventoryModel m, bool force = false)
    {
        if (RustHost.InvRefreshLabels(force, out string ac, out string maxWeight))
        {
            m.ArmorClass = ac;
            m.MaxWeight = maxWeight;
        }
    }

    /// <summary>The item's display name as the stock panel builds it (<c>CNWCItem::GetName(1)</c>).</summary>
    public static string Name(uint oid) => RustHost.InvItemName(oid);

    /// <summary>The item's tooltip text matching <c>CGuiInvbox::ShowInvItemToolTip</c> (name plus any text-bubble override).</summary>
    public static string ItemTooltip(uint oid) => RustHost.InvItemTooltip(oid);

    // ---- senders ----

    public static void Status(bool visible) => RustHost.InvSendStatus(visible);

    public static void SelectPanel(int page) => RustHost.InvSendSelectPanel(page);

    public static void Equip(uint oid, uint mask) => RustHost.InvSendEquip(oid, mask);

    public static void Unequip(uint oid, int x, int y, uint target) => RustHost.InvSendUnequip(oid, x, y, target);

    public static void Move(uint oid, int x, int y, uint target) => RustHost.InvSendMove(oid, x, y, target);

    public static void UseObject(uint oid) => RustHost.InvSendUseObject(oid);

    public static void Split(uint oid, int count) => RustHost.InvSendSplit(oid, count);

    public static void Merge(uint dst, uint src) => RustHost.InvSendMerge(dst, src);

    public static void DoubleClick(uint oid) => RustHost.InvDoubleClick(oid);

    /// <summary>The item's own radial (<c>CNWCItem::ActivateRadialMenu</c>), opened at screen px (<paramref name="x"/>, <paramref name="y"/>).</summary>
    public static void Radial(uint oid, int x, int y, int flags = -1)
    {
        RadialService.OpenAt = (x, y);
        try { RustHost.InvActivateRadial(oid, flags); }
        finally { RadialService.OpenAt = null; }
    }

    // ---- world pick, quickbar, barter, store, gold ----

    private static RustInvWorldHit ToRustHit(in WorldHit w) => new()
    {
        Kind = (byte)w.Kind,
        Oid = w.Oid,
        ObjType = w.Type,
        Px = w.Point.X,
        Py = w.Point.Y,
        Pz = w.Point.Z,
    };

    public static WorldHit PickWorld(int sx, int sy)
    {
        RustInvWorldHit r = RustHost.InvPickWorld(sx, sy);
        return new WorldHit((WorldKind)r.Kind, r.Oid, r.ObjType, new Vector3(r.Px, r.Py, r.Pz));
    }

    public static string? DropVerb(uint oid, bool notBackpack, in WorldHit w)
    {
        RustInvWorldHit rh = ToRustHit(in w);
        return RustHost.InvDropVerb(oid, notBackpack, in rh) switch
        {
            VerbDrop => "drop",
            VerbUse => "use",
            VerbBarter => "barter",
            _ => null,
        };
    }

    public static IntPtr QuickButtonAt(int sx, int sy, out int slot) => RustHost.InvQuickButtonAt(sx, sy, out slot);

    public static void AssignQuickButton(IntPtr button, uint oid) => RustHost.InvAssignQuickButton(button, oid);

    public static IntPtr GuiObjectAt(int sx, int sy, out int tag) => RustHost.InvGuiObjectAt(sx, sy, out tag);

    /// <summary>Does item <paramref name="oid"/>, dropped on the engine GUI object <paramref name="gui"/>, get used on a creature? True
    /// for a potion on the party-bar portrait of the player or one of their associates, with that creature as the target.</summary>
    public static bool PortraitTarget(IntPtr gui, uint oid, out WorldHit w)
    {
        uint target = RustHost.InvPortraitTarget(gui, oid);
        bool takes = target != InventoryModel.Invalid;
        w = takes ? new WorldHit(WorldKind.Object, target, HitCreature, default) : default;
        return takes;
    }

    public static void Offer(IntPtr box, uint oid) => RustHost.InvOffer(box, oid);

    public static (uint Oid, int W, int H) StoreDrag()
    {
        RustInvStoreDrag d = RustHost.InvStoreDrag();
        return (d.Oid, d.W, d.H);
    }

    /// <summary>The item the engine is dragging off the player's own side of a trade, and its size in cells.</summary>
    public static (uint Oid, int W, int H) BarterDrag()
    {
        RustInvStoreDrag d = RustHost.InvBarterDrag();
        return (d.Oid, d.W, d.H);
    }

    public static void Buy(uint oid, int x, int globalY) => RustHost.InvSendBuy(oid, x, globalY);

    /// <summary>Take an offered item back out of the trade, to a backpack cell or one the server picks.</summary>
    public static void Reclaim(uint oid, int x, int globalY) => RustHost.InvSendBarterRemove(oid, x, globalY);

    public static void PriceInStore(uint oid) => RustHost.InvPriceInStore(oid);

    public static void Sell(uint oid) => RustHost.InvSendSell(oid);

    public static void DropOn(string verb, uint oid, in WorldHit w)
    {
        byte code = verb switch
        {
            "drop" => VerbDrop,
            "use" => VerbUse,
            "barter" => VerbBarter,
            _ => 0,
        };
        if (code == 0) return;
        RustInvWorldHit rh = ToRustHit(in w);
        RustHost.InvSendDropOn(code, oid, in rh);
    }

    public static bool GoldTarget(in WorldHit w, out uint target)
    {
        RustInvWorldHit rh = ToRustHit(in w);
        return RustHost.InvGoldTarget(in rh, out target);
    }

    public static void SendGold(uint target, int amount, in WorldHit w)
    {
        RustInvWorldHit rh = ToRustHit(in w);
        RustHost.InvSendGold(target, amount, in rh);
    }

    public static int Gold() => RustHost.InvGold();

    /// <summary>A refusal the player must see.</summary>
    public static void Feedback(string text) => Notice.Show(_s.Log, text);

    /// <summary>Plays the interface sound <paramref name="resref"/> once, as the stock panel plays its refusals.</summary>
    public static void GuiSound(string resref) => RustHost.InvGuiSound(resref);
}
