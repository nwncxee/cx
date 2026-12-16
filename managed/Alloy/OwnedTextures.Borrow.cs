using System;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// Why a texture Alloy samples is not one Alloy uploaded. Borrow-reason ledger and counters live in Rust
/// (<c>cx_host::services::alloy::owned_textures</c>).
/// </summary>
internal static unsafe partial class OwnedTextures
{
    /// <summary>The shapes a borrowed tid can come from, in the order the period line reports them.</summary>
    internal enum Borrow
    {
        Funnel,
        StoodDown,
        PreContext,
        Oversize,
        Refused,
        Grid,
    }

    private const int BorrowKinds = (int)Borrow.Grid + 1;
    private const int EmptyDiag = 3;
    private static readonly string[] BorrowNames = { "never funnelled", "stood down", "pre-context", "oversize", "refused", "grid too big" };

    private sealed class BorrowCountView
    {
        public long this[int i] => RustHost.P19TexBorrowCount(i);
    }

    private sealed class BorrowWhyView
    {
        public bool ContainsKey(int tid) => RustHost.P19TexBorrowHasWhy(tid);
    }

    /// <summary>Rust-backed borrow ledger view; supports snapshot/restore on <see cref="_borrow"/> assignment
    /// for <see cref="SelfCheck"/>.</summary>
    private sealed class BorrowState
    {
        public readonly BorrowWhyView Why = new();
        public readonly BorrowCountView Count = new();
        public readonly bool[] Said = new bool[BorrowKinds];
        public int PreCtx => RustHost.P19TexBorrowPreCtx();

        // Snapshot fields populated only when SelfCheck swaps `_borrow` out and back in.
        internal bool HasSnap;
        internal long[]? SnapCounts;
        internal long[]? SnapScalars;
        internal int[]? SnapWhyTids;
        internal byte[]? SnapWhyKinds;
        internal int SnapWhyLen;

        internal void CaptureFromRust()
        {
            SnapCounts ??= new long[BorrowKinds];
            SnapScalars ??= new long[5];
            int cap = 64;
            SnapWhyTids ??= new int[cap];
            SnapWhyKinds ??= new byte[cap];
            int total = RustHost.P19TexBorrowSnapshot(SnapCounts, SnapScalars, SnapWhyTids, SnapWhyKinds);
            if (total > SnapWhyTids.Length)
            {
                SnapWhyTids = new int[total];
                SnapWhyKinds = new byte[total];
                total = RustHost.P19TexBorrowSnapshot(SnapCounts, SnapScalars, SnapWhyTids, SnapWhyKinds);
            }
            SnapWhyLen = total;
            HasSnap = true;
        }

        internal void RestoreToRust()
        {
            if (HasSnap && SnapCounts != null && SnapScalars != null && SnapWhyTids != null && SnapWhyKinds != null)
            {
                RustHost.P19TexBorrowRestore(SnapCounts, SnapScalars, SnapWhyTids.AsSpan(0, SnapWhyLen), SnapWhyKinds.AsSpan(0, SnapWhyLen));
                HasSnap = false;
            }
            else
            {
                RustHost.P19TexBorrowReset();
            }
        }
    }

    private static BorrowState _borrowState = new();
    private static BorrowState _borrow
    {
        get => _borrowState;
        set
        {
            if (!ReferenceEquals(_borrowState, value))
            {
                _borrowState.CaptureFromRust();
                _borrowState = value;
                _borrowState.RestoreToRust();
            }
        }
    }

    /// <summary>Alloy will not upload this cell: remember which shape.</summary>
    private static void Declined(int etid, Borrow why) => RustHost.P19TexBorrowDeclined(etid, (byte)why);

    /// <summary>Log the first borrowed draw of shape <paramref name="kind"/>.</summary>
    private static void NoteBorrowLog(int etid, int kind)
    {
        if ((uint)kind >= (uint)BorrowKinds || _borrowState.Said[kind]) return;
        _borrowState.Said[kind] = true;
        _log?.Always($"OwnedTextures: tid {etid} drawn BORROWED -- {BorrowNames[kind]}; every texture a frame samples is meant to be one Alloy uploaded (CX-339)");
    }

    /// <summary>A tid stops meaning its resource: drop its borrow state and decline reason.</summary>
    private static void ForgetBorrow(int tid) => RustHost.P19TexBorrowForget(tid);

    /// <summary>The borrow breakdown for the acceptance line.</summary>
    internal static string BorrowNote()
    {
        var sb = new System.Text.StringBuilder();
        for (int i = 0; i < BorrowKinds; i++)
        {
            long cnt = RustHost.P19TexBorrowCount(i);
            if (cnt == 0) continue;
            sb.Append(sb.Length == 0 ? " by shape: " : ", ").Append(BorrowNames[i]).Append(' ').Append(cnt);
        }
        long empty = RustHost.P19TexGetStatsSnap().EmptyCount;
        if (empty > 0) sb.Append(sb.Length == 0 ? " -- " : "; ").Append(empty).Append(" EMPTY Alloy textures (the engine's own upload produces no pixels for them either)");
        return sb.ToString();
    }

    /// <summary>The level-0 ceiling the oversize decline is measured against: the device's, asked once.</summary>
    private static int MaxTexSize()
    {
        int cached = RustHost.P19TexBorrowMaxTex();
        if (cached != 0) return cached;
        if (_log != null && AlloyDevice.Vulkan(_log) is CX.Graphics.Rhi.VkBackend vk)
        {
            RustHost.P19TexBorrowSetMaxTex(vk.Caps.MaxTextureSize);
            return vk.Caps.MaxTextureSize;
        }
        return int.MaxValue;
    }

    /// <summary>Re-drive <c>AurTextureRefreshAll</c> once when textures were uploaded before the render device was up.</summary>
    private static void RefreshPreContext()
    {
        if (RustHost.P19TexBorrowPreCtx() == 0 || RustHost.P19TexBorrowRefreshed() || !Armed || !FramePump.Available) return;
        if (TexStream.InTransition) return;
        if (EngineFn.AurTextureRefreshAll == null)
        {
            RustHost.P19TexBorrowSetRefreshed(true);
            _log?.Always("OwnedTextures: AurTextureRefreshAll unresolved -- every texture the engine uploaded before the render device was up stays BORROWED for the session");
            return;
        }
        RustHost.P19TexBorrowSetRefreshed(true);
        _log?.Info($"OwnedTextures: re-driving AurTextureRefreshAll -- {RustHost.P19TexBorrowPreCtx()} textures were uploaded before the render device was up and come back through the upload funnel now");
        EngineFn.AurTextureRefreshAll();
    }
}
