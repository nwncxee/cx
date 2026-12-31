using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Services.Radial;

namespace CX.Services.Inventory;

public sealed unsafe partial class InventoryService
{
    // ---- locked items: never sold, and shown and brought back to their places (InventoryWindow.Keep.cs) ----

    private static readonly InvIcon[] _ghosts = new InvIcon[InventoryModel.Cols * InventoryModel.Rows * 2];

    private static void InitKeep(ExtenderLog log, HookService hooks)
    {
        _inv.Trading = static () => RustHost.InvTrading() || RustHost.StoreBulkSellProgress().Active != 0
                                    || RustHost.StoreMultiBuyProgress().Active != 0 || Store.StoreService.Prompting;
        byte wired = RustHost.InvKeepInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<uint, byte>)&OnSale, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnGained);
        if ((wired & RustHost.InvKeepSales) == 0) log.Always("InventoryService: the engine's sale request is not hooked -- a locked item is protected in the CX inventory only");
        if ((wired & RustHost.InvKeepGains) == 0) log.Always("InventoryService: acquired items are not heard of -- one that lands on a page out of view returns when that page is opened");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnSale(uint oid)
    {
        try { return RefusesSale(oid) ? (byte)1 : (byte)0; }
        catch (Exception e) { _log?.Always($"[inv] sale check threw: {e.GetType().Name}: {e.Message}"); return 0; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnGained(byte* name, nuint len)
    {
        try { _inv.ItemGained(Encoding.Latin1.GetString(name, (int)len).Trim()); }
        catch (Exception e) { _log?.Always($"[inv] acquired item threw: {e.GetType().Name}: {e.Message}"); }
    }

    /// <summary>Whether <paramref name="oid"/> is locked and so must not be sold. Not while the CX inventory or its Sort button is
    /// off, or the server made the window read-only: there would be no way to unlock it.</summary>
    internal static bool Protects(uint oid)
        => InventoryKnobs.Enabled.V && InventoryKnobs.Sort.V && _inv.KeepsItem(oid) && !ServerPolicy.Bool("inventory.readonly", false);

    /// <summary><see cref="Protects"/>, telling the player why nothing was sold and how to unlock the item.</summary>
    internal static bool RefusesSale(uint oid)
    {
        if (!Protects(oid)) return false;
        _log?.Info($"[inv] not sold: 0x{oid:x} is locked");
        InventoryNative.Feedback($"Not sold: {_inv.ShownName(oid)} is locked. {InventoryWindow.UnlockHow}");
        InventoryNative.GuiSound(InventoryWindow.CannotEquip);
        return true;
    }

    /// <summary>The faint icons of the items that belong in the empty locked places in view.</summary>
    private static void DrawGhosts(int gx, int gy, int gw, int gh)
    {
        int n = _inv.EmitGhosts(_ghosts);
        for (int i = 0; i < n; i++)
        {
            RustGhost g = _inv.GhostAt((int)_ghosts[i].Oid);
            RadialIcons.DrawGhost(ref g, _ghosts[i], gx, gy, gw, gh);
        }
    }
}
