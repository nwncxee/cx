using System;
using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>One discovered mod or asset package in load-priority order (Override or Development tier).</summary>
public sealed class WorkshopModEntry
{
    public ulong Id { get; init; }
    public ulong SteamId { get; init; }
    public string Uid { get; init; } = "";
    /// <summary>0 = Override, 1 = Development.</summary>
    public byte Tier { get; init; }
    public bool Enabled { get; init; }
    public bool Mounted { get; init; }
    /// <summary>0 = Subscribed (ACF), 1 = DirectoryScan, 2 = OrphanOnDisk.</summary>
    public byte Source { get; init; }
    /// <summary>0=WS ACF, 1=WS Scan, 2=WS Orphan, 3=Override/, 4=Mods/, 5=Mods HAK/ERF, 6=Dev/, 7=Dev HAK/ERF, 8=Link Ovr, 9=Link Dev, 10=Separator, 11=userpatch.ini HAK/ERF.</summary>
    public byte SourceKind { get; init; }
    public byte TitleSource { get; init; }
    public bool HasManifest { get; init; }
    public bool IsArchive { get; init; }
    public bool IsSeparator { get; init; }
    public bool SepCollapsed { get; init; }
    public byte SepColor { get; init; }
    public uint OverrideFiles { get; init; }
    public uint TotalFiles { get; init; }
    public ulong SizeBytes { get; init; }
    public uint ConflictWins { get; init; }
    public uint ConflictLosses { get; init; }
    public uint VanillaShdCount { get; init; }
    public uint UppercaseRepaired { get; init; }
    public uint NestedRepaired { get; init; }
    public uint MisplacedRootFiles { get; init; }
    public uint OversizedResRefCount { get; init; }
    public uint DepIssueCount { get; init; }
    public uint TwoDaConflictCount { get; init; }
    public uint PinWins { get; init; }
    public uint PinLosses { get; init; }
    public ulong TimeUpdated { get; init; }
    public ushort BucketsMask { get; init; }
    public string DisplayTitle { get; init; } = "";
    public string SummaryDesc { get; init; } = "";
    public string InstallPath { get; init; } = "";
    public string Version { get; init; } = "";
    public string Author { get; init; } = "";
    public string GitBranch { get; init; } = "";
    public string Description { get; init; } = "";
    public string Tags { get; init; } = "";
    public string[] Requires { get; init; } = Array.Empty<string>();
}

/// <summary>One overlapping filename within Override or Development tier.</summary>
public sealed class WorkshopConflictEntry
{
    public const string LocalPinTarget = "local";

    public byte Tier { get; init; }
    public bool Is2da { get; init; }
    public bool IsPinned { get; init; }
    public bool PinStale { get; init; }
    public bool LocalParticipates { get; init; }
    public bool NaturalWinnerIsLocal { get; init; }
    public string BucketLabel { get; init; } = "";
    public string Filename { get; init; } = "";
    public ulong WinnerId { get; init; }
    public string WinnerUid { get; init; } = "";
    public bool WinnerIsLocal { get; init; }
    public string NaturalWinnerUid { get; init; } = "";
    public string PinnedTarget { get; init; } = "";
    public ulong[] ShadowedIds { get; init; } = Array.Empty<ulong>();
    public string[] ShadowedUids { get; init; } = Array.Empty<string>();
    public string[] CandidateUids { get; init; } = Array.Empty<string>();
}

/// <summary>A configured file pin whose target is inactive or no longer overlaps another source.</summary>
public sealed class WorkshopUnmatchedPinEntry
{
    public byte Tier { get; init; }
    public bool TargetActive { get; init; }
    public string BucketLabel { get; init; } = "";
    public string Filename { get; init; } = "";
    public string PinnedTarget { get; init; } = "";
}

public sealed class WorkshopLinkEntry
{
    public byte Tier { get; init; }
    public string Uid { get; init; } = "";
    public string Slug { get; init; } = "";
    public string Path { get; init; } = "";
}

public sealed class WorkshopDepIssue
{
    /// <summary>0 = MissingRequired, 1 = IncompatibleActive, 2 = OrderViolation, 3 = CycleDetected.</summary>
    public byte Kind { get; init; }
    public string ModUid { get; init; } = "";
    public string Target { get; init; } = "";
    public string Message { get; init; } = "";
}

public sealed class WorkshopHotEvent
{
    public ulong TimestampMs { get; init; }
    public string PackageName { get; init; } = "";
    public string FileLabel { get; init; } = "";
    public string Action { get; init; } = "";
}

public readonly record struct HotReloadItem(string ResRef, string Ext, string PackageName, string Action);

/// <summary>Immutable snapshot of the Rust Mod &amp; Asset Manager runtime state decoded from <c>CXWS</c> v4.</summary>
public sealed class WorkshopSnapshotData
{
    public static readonly WorkshopSnapshotData Empty = new();

    public bool EnabledBoot { get; init; }
    public bool PendingApply { get; init; }
    public bool Recursive { get; init; }
    public bool BootScanned { get; init; }
    public bool DevMasterOff { get; init; }
    public bool HotReloadEnabled { get; init; }
    public bool InModuleNow { get; init; }
    public byte PriorityMode { get; init; }
    public byte DevPriorityMode { get; init; }
    public uint AcfFoundCount { get; init; }
    public uint ScanMs { get; init; }
    public uint MountedOverrideMods { get; init; }
    public uint MountedOverrideFiles { get; init; }
    public uint MountedDevMods { get; init; }
    public uint MountedDevFiles { get; init; }
    public uint TotalConflicts { get; init; }
    public uint TwoDaConflicts { get; init; }
    public uint WatchFileCount { get; init; }
    public uint ActivePinCount { get; init; }
    public uint StalePinCount { get; init; }
    public string LastError { get; init; } = "";
    public string ActiveProfile { get; init; } = "default";
    public string[] Profiles { get; init; } = Array.Empty<string>();
    public string[] Roots { get; init; } = Array.Empty<string>();
    public WorkshopLinkEntry[] Links { get; init; } = Array.Empty<WorkshopLinkEntry>();
    public WorkshopModEntry[] Mods { get; init; } = Array.Empty<WorkshopModEntry>();
    public WorkshopConflictEntry[] Conflicts { get; init; } = Array.Empty<WorkshopConflictEntry>();
    public WorkshopUnmatchedPinEntry[] UnmatchedPins { get; init; } = Array.Empty<WorkshopUnmatchedPinEntry>();
    public WorkshopDepIssue[] DepIssues { get; init; } = Array.Empty<WorkshopDepIssue>();
    public WorkshopHotEvent[] HotEvents { get; init; } = Array.Empty<WorkshopHotEvent>();
    public string[] Warnings { get; init; } = Array.Empty<string>();
}

public static unsafe partial class RustHost
{
    private const uint WorkshopSnapshotMagic = 0x5357_5843u; // not-an-offset: "CXWS" snapshot wire magic
    private const ushort WorkshopSnapshotVersion = 4;

    private delegate nuint FillWorkshopBytesFn(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_init(
        nint hooks, nint frames, byte* cfgDirPtr, nuint cfgDirLen, nuint reloadCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_workshop_configure_ext(
        byte enabledBoot, byte overridePrio, byte devPrio, byte recursive, byte hotReload,
        byte* customPathPtr, nuint customPathLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_request_reload();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_force_dev_reload();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_mod_enabled(ulong modId, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_move_mod(ulong modId, int delta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_move_mod_to(ulong modId, nuint newIndex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_mod_title(ulong modId, byte* titlePtr, nuint titleLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_activate_mod_at(ulong modId, nuint targetActiveIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_all_enabled(byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_mod_enabled_uid(
        byte tier, byte* uidPtr, nuint uidLen, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_activate_mod_uid_at(
        byte tier, byte* uidPtr, nuint uidLen, nuint targetActiveIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_move_mod_uid(
        byte tier, byte* uidPtr, nuint uidLen, int delta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_mod_title_uid(
        byte* uidPtr, nuint uidLen, byte* titlePtr, nuint titleLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_tier_all_enabled(byte tier, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_reset_tier_order(byte tier);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_auto_sort_tier(byte tier, byte* outNote, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_dev_master_off(byte off);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_create_manifest_uid(byte* uidPtr, nuint uidLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_select_profile(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_create_profile(byte* namePtr, nuint nameLen, byte cloneActive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_delete_profile(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_export_profile(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_import_profile(
        byte* codePtr, nuint codeLen, byte* outMsg, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_add_link(byte tier, byte* pathPtr, nuint pathLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_remove_link(byte* uidPtr, nuint uidLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_poll_dev_watch();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_take_hot_reload(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_missing_meta_ids(byte includeCached, ulong* outIds, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_ingest_steam_json(byte* jsonPtr, nuint jsonLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_reset_order();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_status_line(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_report_text(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_find_tileset_culprits(byte* tilesetPtr, nuint tilesetLen, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_add_separator(
        byte tier, byte* titlePtr, nuint titleLen, byte color, int insertAt, byte* outUid, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_remove_separator(byte tier, byte* uidPtr, nuint uidLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_separator_collapsed(byte* uidPtr, nuint uidLen, byte collapsed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_separator_color(byte* uidPtr, nuint uidLen, byte color);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_set_file_pin(
        byte tier, byte* bucketPtr, nuint bucketLen, byte* filePtr, nuint fileLen, byte* targetPtr, nuint targetLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_clear_file_pin(
        byte tier, byte* bucketPtr, nuint bucketLen, byte* filePtr, nuint fileLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_workshop_clear_all_file_pins();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_workshop_snapshot(byte* outBuf, nuint cap);

    internal static bool WorkshopInit(HookService hooks, string cfgDir, nint reloadCb)
    {
        byte[] dir = string.IsNullOrEmpty(cfgDir) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(cfgDir);
        fixed (byte* p = dir)
            return cxrs_workshop_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, p, (nuint)dir.Length, (nuint)reloadCb) != 0;
    }

    internal static void WorkshopConfigureExt(
        bool enabledBoot, int overridePrio, int devPrio, bool recursive, bool hotReload, string? customPath)
    {
        byte[] path = string.IsNullOrEmpty(customPath) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(customPath);
        fixed (byte* p = path)
        {
            cxrs_workshop_configure_ext(
                enabledBoot ? (byte)1 : (byte)0,
                (byte)overridePrio,
                (byte)devPrio,
                recursive ? (byte)1 : (byte)0,
                hotReload ? (byte)1 : (byte)0,
                p, (nuint)path.Length);
        }
    }

    internal static byte WorkshopRequestReload() => cxrs_workshop_request_reload();
    internal static byte WorkshopForceDevReload() => cxrs_workshop_force_dev_reload();

    internal static bool WorkshopSetModEnabled(ulong modId, bool enabled)
        => cxrs_workshop_set_mod_enabled(modId, enabled ? (byte)1 : (byte)0) != 0;

    internal static bool WorkshopMoveMod(ulong modId, int delta)
        => cxrs_workshop_move_mod(modId, delta) != 0;

    internal static bool WorkshopMoveModTo(ulong modId, int newIndex)
        => newIndex >= 0 && cxrs_workshop_move_mod_to(modId, (nuint)newIndex) != 0;

    internal static bool WorkshopActivateModAt(ulong modId, int targetActiveIdx)
        => targetActiveIdx >= 0 && cxrs_workshop_activate_mod_at(modId, (nuint)targetActiveIdx) != 0;

    internal static bool WorkshopSetAllEnabled(bool enabled)
        => cxrs_workshop_set_all_enabled(enabled ? (byte)1 : (byte)0) != 0;

    internal static bool WorkshopSetModTitle(ulong modId, string? title)
    {
        byte[] bytes = string.IsNullOrEmpty(title) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(title);
        fixed (byte* p = bytes)
            return cxrs_workshop_set_mod_title(modId, p, (nuint)bytes.Length) != 0;
    }

    internal static bool WorkshopSetModEnabledUid(byte tier, string uid, bool enabled)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(uid);
        fixed (byte* p = bytes)
            return cxrs_workshop_set_mod_enabled_uid(tier, p, (nuint)bytes.Length, enabled ? (byte)1 : (byte)0) != 0;
    }

    internal static bool WorkshopActivateModUidAt(byte tier, string uid, int targetIdx)
    {
        if (string.IsNullOrEmpty(uid) || targetIdx < 0) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(uid);
        fixed (byte* p = bytes)
            return cxrs_workshop_activate_mod_uid_at(tier, p, (nuint)bytes.Length, (nuint)targetIdx) != 0;
    }

    internal static bool WorkshopMoveModUid(byte tier, string uid, int delta)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(uid);
        fixed (byte* p = bytes)
            return cxrs_workshop_move_mod_uid(tier, p, (nuint)bytes.Length, delta) != 0;
    }

    internal static bool WorkshopSetModTitleUid(string uid, string? title)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] ub = Encoding.UTF8.GetBytes(uid);
        byte[] tb = string.IsNullOrEmpty(title) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(title);
        fixed (byte* up = ub)
        fixed (byte* tp = tb)
            return cxrs_workshop_set_mod_title_uid(up, (nuint)ub.Length, tp, (nuint)tb.Length) != 0;
    }

    internal static bool WorkshopSetTierAllEnabled(byte tier, bool enabled)
        => cxrs_workshop_set_tier_all_enabled(tier, enabled ? (byte)1 : (byte)0) != 0;

    internal static bool WorkshopResetTierOrder(byte tier)
        => cxrs_workshop_reset_tier_order(tier) != 0;

    internal static bool WorkshopAutoSortTier(byte tier, out string note)
    {
        byte[] buf = new byte[1024];
        nuint rc;
        fixed (byte* p = buf)
            rc = cxrs_workshop_auto_sort_tier(tier, p, (nuint)buf.Length);
        note = "";
        int nul = Array.IndexOf(buf, (byte)0);
        int take = nul >= 0 ? nul : buf.Length;
        if (take > 0) note = Encoding.UTF8.GetString(buf, 0, take);
        return rc != 0;
    }

    internal static bool WorkshopSetDevMasterOff(bool off)
        => cxrs_workshop_set_dev_master_off(off ? (byte)1 : (byte)0) != 0;

    internal static bool WorkshopCreateManifestUid(string uid)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(uid);
        fixed (byte* p = bytes)
            return cxrs_workshop_create_manifest_uid(p, (nuint)bytes.Length) != 0;
    }

    internal static bool WorkshopSelectProfile(string name)
    {
        if (string.IsNullOrEmpty(name)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = bytes)
            return cxrs_workshop_select_profile(p, (nuint)bytes.Length) != 0;
    }

    internal static bool WorkshopCreateProfile(string name, bool cloneActive)
    {
        if (string.IsNullOrEmpty(name)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = bytes)
            return cxrs_workshop_create_profile(p, (nuint)bytes.Length, cloneActive ? (byte)1 : (byte)0) != 0;
    }

    internal static bool WorkshopDeleteProfile(string name)
    {
        if (string.IsNullOrEmpty(name)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = bytes)
            return cxrs_workshop_delete_profile(p, (nuint)bytes.Length) != 0;
    }

    internal static string WorkshopExportProfile()
        => ReadWorkshopText(2048, static (b, c) => cxrs_workshop_export_profile(b, c));

    internal static bool WorkshopImportProfile(string code, out string message)
    {
        if (string.IsNullOrEmpty(code)) { message = "clipboard is empty"; return false; }
        byte[] cb = Encoding.UTF8.GetBytes(code);
        byte[] msgBuf = new byte[512];
        nuint rc;
        fixed (byte* cp = cb)
        fixed (byte* mp = msgBuf)
            rc = cxrs_workshop_import_profile(cp, (nuint)cb.Length, mp, (nuint)msgBuf.Length);
        int nul = Array.IndexOf(msgBuf, (byte)0);
        int take = nul >= 0 ? nul : msgBuf.Length;
        message = take > 0 ? Encoding.UTF8.GetString(msgBuf, 0, take) : "";
        return rc != 0;
    }

    internal static bool WorkshopAddLink(byte tier, string path)
    {
        if (string.IsNullOrEmpty(path)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        fixed (byte* p = bytes)
            return cxrs_workshop_add_link(tier, p, (nuint)bytes.Length) != 0;
    }

    internal static bool WorkshopRemoveLink(string uid)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(uid);
        fixed (byte* p = bytes)
            return cxrs_workshop_remove_link(p, (nuint)bytes.Length) != 0;
    }

    internal static bool WorkshopPollDevWatch() => cxrs_workshop_poll_dev_watch() == 1;

    /// <summary>OS-native directory watch step: returns 0 after blocking cleanly in the kernel,
    /// 1 when dev changes were queued, or 2 when paused/fallback (caller should sleep briefly).</summary>
    internal static byte WorkshopPollDevWatchEx() => cxrs_workshop_poll_dev_watch();

    /// <summary>Zero-allocation idle check into caller buffer; returns null when nothing reloaded.</summary>
    internal static HotReloadItem[]? WorkshopTakeHotReload(byte[] scratch)
    {
        nuint need;
        fixed (byte* p = scratch)
            need = cxrs_workshop_take_hot_reload(p, (nuint)scratch.Length);
        if (need == 0) return null;
        ReadOnlySpan<byte> span;
        if (need > (nuint)scratch.Length)
        {
            if (need > 4 * 1024 * 1024) return null;
            byte[] big = new byte[(int)need];
            fixed (byte* p = big)
                need = cxrs_workshop_take_hot_reload(p, (nuint)big.Length);
            if (need == 0 || need > (nuint)big.Length) return null;
            span = big.AsSpan(0, (int)need);
        }
        else
        {
            span = scratch.AsSpan(0, (int)need);
        }
        return DecodeHotReloadBatch(span);
    }

    internal static HotReloadItem[]? DecodeHotReloadBatch(ReadOnlySpan<byte> span)
    {
        int pos = 0;
        if (!TryReadU16(span, ref pos, out ushort count) || count == 0 || count > (span.Length - pos) / 8) return null;
        var items = new HotReloadItem[count];
        for (int i = 0; i < count; i++)
        {
            if (!TryReadStr16(span, ref pos, out string rr) ||
                !TryReadStr16(span, ref pos, out string ext) ||
                !TryReadStr16(span, ref pos, out string pkg) ||
                !TryReadStr16(span, ref pos, out string act))
                return i == 0 ? null : items[..i];
            items[i] = new HotReloadItem(rr, ext, pkg, act);
        }
        return items;
    }

    internal static ulong[] WorkshopMissingMetaIds(bool includeCached)
    {
        nuint need = cxrs_workshop_missing_meta_ids(includeCached ? (byte)1 : (byte)0, null, 0);
        if (need == 0 || need > 100_000) return Array.Empty<ulong>();
        var ids = new ulong[(int)need];
        nuint got;
        fixed (ulong* p = ids)
            got = cxrs_workshop_missing_meta_ids(includeCached ? (byte)1 : (byte)0, p, (nuint)ids.Length);
        if (got == 0) return Array.Empty<ulong>();
        return got < need ? ids.AsSpan(0, (int)got).ToArray() : ids;
    }

    internal static int WorkshopIngestSteamJson(ReadOnlySpan<byte> utf8Json)
    {
        if (utf8Json.IsEmpty) return 0;
        fixed (byte* p = utf8Json)
            return (int)cxrs_workshop_ingest_steam_json(p, (nuint)utf8Json.Length);
    }

    internal static bool WorkshopResetOrder() => cxrs_workshop_reset_order() != 0;

    internal static string WorkshopAddSeparator(byte tier, string title, byte color, int insertAt)
    {
        byte[] tb = string.IsNullOrEmpty(title) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(title);
        byte[] outBuf = new byte[256];
        nuint len;
        fixed (byte* tp = tb)
        fixed (byte* op = outBuf)
            len = cxrs_workshop_add_separator(tier, tp, (nuint)tb.Length, color, insertAt, op, (nuint)outBuf.Length);
        if (len == 0) return "";
        int take = (int)Math.Min(len, (nuint)outBuf.Length);
        return Encoding.UTF8.GetString(outBuf, 0, take);
    }

    internal static bool WorkshopRemoveSeparator(byte tier, string uid)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] ub = Encoding.UTF8.GetBytes(uid);
        fixed (byte* up = ub)
            return cxrs_workshop_remove_separator(tier, up, (nuint)ub.Length) != 0;
    }

    internal static bool WorkshopSetSeparatorCollapsed(string uid, bool collapsed)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] ub = Encoding.UTF8.GetBytes(uid);
        fixed (byte* up = ub)
            return cxrs_workshop_set_separator_collapsed(up, (nuint)ub.Length, collapsed ? (byte)1 : (byte)0) != 0;
    }

    internal static bool WorkshopSetSeparatorColor(string uid, byte color)
    {
        if (string.IsNullOrEmpty(uid)) return false;
        byte[] ub = Encoding.UTF8.GetBytes(uid);
        fixed (byte* up = ub)
            return cxrs_workshop_set_separator_color(up, (nuint)ub.Length, color) != 0;
    }

    internal static bool WorkshopSetFilePin(byte tier, string bucketLabel, string filename, string targetUid)
    {
        if (string.IsNullOrEmpty(bucketLabel) || string.IsNullOrEmpty(filename) || string.IsNullOrEmpty(targetUid))
            return false;
        byte[] bb = Encoding.UTF8.GetBytes(bucketLabel);
        byte[] fb = Encoding.UTF8.GetBytes(filename);
        byte[] tb = Encoding.UTF8.GetBytes(targetUid);
        fixed (byte* bp = bb)
        fixed (byte* fp = fb)
        fixed (byte* tp = tb)
            return cxrs_workshop_set_file_pin(tier, bp, (nuint)bb.Length, fp, (nuint)fb.Length, tp, (nuint)tb.Length) != 0;
    }

    internal static bool WorkshopClearFilePin(byte tier, string bucketLabel, string filename)
    {
        if (string.IsNullOrEmpty(bucketLabel) || string.IsNullOrEmpty(filename))
            return false;
        byte[] bb = Encoding.UTF8.GetBytes(bucketLabel);
        byte[] fb = Encoding.UTF8.GetBytes(filename);
        fixed (byte* bp = bb)
        fixed (byte* fp = fb)
            return cxrs_workshop_clear_file_pin(tier, bp, (nuint)bb.Length, fp, (nuint)fb.Length) != 0;
    }

    internal static bool WorkshopClearAllFilePins()
        => cxrs_workshop_clear_all_file_pins() != 0;

    internal static string WorkshopStatusLine()
        => ReadWorkshopText(1024, static (b, c) => cxrs_workshop_status_line(b, c));

    internal static string WorkshopReportText()
        => ReadWorkshopText(8192, static (b, c) => cxrs_workshop_report_text(b, c));

    internal static string WorkshopFindTilesetCulprits(string tileset)
    {
        if (string.IsNullOrWhiteSpace(tileset)) return "";
        byte[] tsBytes = Encoding.UTF8.GetBytes(tileset);
        return ReadWorkshopText(2048, (b, c) =>
        {
            fixed (byte* tp = tsBytes)
                return cxrs_workshop_find_tileset_culprits(tp, (nuint)tsBytes.Length, b, c);
        });
    }

    internal static WorkshopSnapshotData WorkshopSnapshot()
    {
        byte[] buf = ReadWorkshopBytes(32768, static (b, c) => cxrs_workshop_snapshot(b, c), out int len);
        return len == 0 ? WorkshopSnapshotData.Empty : DecodeWorkshopSnapshot(buf.AsSpan(0, len));
    }

    private static string ReadWorkshopText(int initialCap, FillWorkshopBytesFn fill)
    {
        byte[] buf = ReadWorkshopBytes(initialCap, fill, out int len);
        return len == 0 ? "" : Encoding.UTF8.GetString(buf, 0, len);
    }

    private static byte[] ReadWorkshopBytes(int initialCap, FillWorkshopBytesFn fill, out int len)
    {
        int cap = Math.Max(initialCap, 1);
        for (int attempt = 0; attempt < 3; attempt++)
        {
            byte[] buf = new byte[cap];
            nuint need;
            fixed (byte* p = buf)
                need = fill(p, (nuint)buf.Length);
            if (need == 0) { len = 0; return Array.Empty<byte>(); }
            if (need <= (nuint)buf.Length)
            {
                len = (int)need;
                return buf;
            }
            if (need > 32 * 1024 * 1024) { len = 0; return Array.Empty<byte>(); }
            cap = (int)need;
        }
        len = 0;
        return Array.Empty<byte>();
    }

    /// <summary>Decodes the little-endian <c>CXWS</c> v4 snapshot stream emitted by Rust, returning <see cref="WorkshopSnapshotData.Empty"/> on invalid/truncated data.</summary>
    internal static WorkshopSnapshotData DecodeWorkshopSnapshot(ReadOnlySpan<byte> data)
    {
        int pos = 0;
        if (!TryReadU32(data, ref pos, out uint magic) || magic != WorkshopSnapshotMagic) return WorkshopSnapshotData.Empty;
        if (!TryReadU16(data, ref pos, out ushort version) || version != WorkshopSnapshotVersion) return WorkshopSnapshotData.Empty;
        if (!TryReadU16(data, ref pos, out ushort flags)) return WorkshopSnapshotData.Empty;
        if (!TryReadU8(data, ref pos, out byte priorityMode)) return WorkshopSnapshotData.Empty;
        if (!TryReadU8(data, ref pos, out byte devPriorityMode)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint acfFound)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint scanMs)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint mountedOvrMods)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint mountedOvrFiles)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint mountedDevMods)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint mountedDevFiles)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint totalConflicts)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint twoDaConflicts)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint watchFileCount)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint activePinCount)) return WorkshopSnapshotData.Empty;
        if (!TryReadU32(data, ref pos, out uint stalePinCount)) return WorkshopSnapshotData.Empty;
        if (!TryReadStr16(data, ref pos, out string lastError)) return WorkshopSnapshotData.Empty;
        if (!TryReadStr16(data, ref pos, out string activeProfile)) return WorkshopSnapshotData.Empty;

        if (!TryReadU16(data, ref pos, out ushort profCount) || profCount > (data.Length - pos) / 2)
            return WorkshopSnapshotData.Empty;
        var profiles = profCount == 0 ? Array.Empty<string>() : new string[profCount];
        for (int i = 0; i < profCount; i++)
            if (!TryReadStr16(data, ref pos, out profiles[i])) return WorkshopSnapshotData.Empty;

        if (!TryReadU16(data, ref pos, out ushort rootsCount) || rootsCount > (data.Length - pos) / 2)
            return WorkshopSnapshotData.Empty;
        var roots = rootsCount == 0 ? Array.Empty<string>() : new string[rootsCount];
        for (int i = 0; i < rootsCount; i++)
            if (!TryReadStr16(data, ref pos, out roots[i])) return WorkshopSnapshotData.Empty;

        if (!TryReadU16(data, ref pos, out ushort linkCount) || linkCount > (data.Length - pos) / 7)
            return WorkshopSnapshotData.Empty;
        var links = linkCount == 0 ? Array.Empty<WorkshopLinkEntry>() : new WorkshopLinkEntry[linkCount];
        for (int i = 0; i < linkCount; i++)
        {
            if (!TryReadU8(data, ref pos, out byte ltier) ||
                !TryReadStr16(data, ref pos, out string luid) ||
                !TryReadStr16(data, ref pos, out string lslug) ||
                !TryReadStr16(data, ref pos, out string lpath))
                return WorkshopSnapshotData.Empty;
            links[i] = new WorkshopLinkEntry { Tier = ltier, Uid = luid, Slug = lslug, Path = lpath };
        }

        if (!TryReadU32(data, ref pos, out uint modsCount) || modsCount > (uint)((data.Length - pos) / 96))
            return WorkshopSnapshotData.Empty;
        var mods = modsCount == 0 ? Array.Empty<WorkshopModEntry>() : new WorkshopModEntry[(int)modsCount];
        for (int i = 0; i < (int)modsCount; i++)
        {
            if (!TryReadU64(data, ref pos, out ulong id) ||
                !TryReadU64(data, ref pos, out ulong steamId) ||
                !TryReadStr16(data, ref pos, out string uid) ||
                !TryReadU8(data, ref pos, out byte tier) ||
                !TryReadU8(data, ref pos, out byte enabled) ||
                !TryReadU8(data, ref pos, out byte mounted) ||
                !TryReadU8(data, ref pos, out byte source) ||
                !TryReadU8(data, ref pos, out byte sourceKind) ||
                !TryReadU8(data, ref pos, out byte titleSource) ||
                !TryReadU8(data, ref pos, out byte mflags) ||
                !TryReadU32(data, ref pos, out uint ovrFiles) ||
                !TryReadU32(data, ref pos, out uint totFiles) ||
                !TryReadU64(data, ref pos, out ulong sizeBytes) ||
                !TryReadU32(data, ref pos, out uint wins) ||
                !TryReadU32(data, ref pos, out uint losses) ||
                !TryReadU32(data, ref pos, out uint shdCnt) ||
                !TryReadU32(data, ref pos, out uint upCnt) ||
                !TryReadU32(data, ref pos, out uint nestCnt) ||
                !TryReadU32(data, ref pos, out uint misCnt) ||
                !TryReadU32(data, ref pos, out uint overResCnt) ||
                !TryReadU32(data, ref pos, out uint depIssCnt) ||
                !TryReadU32(data, ref pos, out uint tdaCnt) ||
                !TryReadU32(data, ref pos, out uint pinWins) ||
                !TryReadU32(data, ref pos, out uint pinLosses) ||
                !TryReadU64(data, ref pos, out ulong timeUpdated) ||
                !TryReadU16(data, ref pos, out ushort bucketsMask) ||
                !TryReadStr16(data, ref pos, out string title) ||
                !TryReadStr16(data, ref pos, out string summary) ||
                !TryReadStr16(data, ref pos, out string installPath) ||
                !TryReadStr16(data, ref pos, out string ver) ||
                !TryReadStr16(data, ref pos, out string author) ||
                !TryReadStr16(data, ref pos, out string gitBranch) ||
                !TryReadStr16(data, ref pos, out string description) ||
                !TryReadStr16(data, ref pos, out string tags) ||
                !TryReadU16(data, ref pos, out ushort reqCount) ||
                reqCount > (data.Length - pos) / 2)
                return WorkshopSnapshotData.Empty;

            var reqs = reqCount == 0 ? Array.Empty<string>() : new string[reqCount];
            for (int r = 0; r < reqCount; r++)
                if (!TryReadStr16(data, ref pos, out reqs[r])) return WorkshopSnapshotData.Empty;

            mods[i] = new WorkshopModEntry
            {
                Id = id,
                SteamId = steamId,
                Uid = uid,
                Tier = tier,
                Enabled = enabled != 0,
                Mounted = mounted != 0,
                Source = source,
                SourceKind = sourceKind,
                TitleSource = titleSource,
                HasManifest = (mflags & 1) != 0,
                IsArchive = (mflags & 2) != 0,
                IsSeparator = (mflags & 4) != 0 || sourceKind == 10,
                SepCollapsed = (mflags & 8) != 0,
                SepColor = (byte)((mflags >> 4) & 7),
                OverrideFiles = ovrFiles,
                TotalFiles = totFiles,
                SizeBytes = sizeBytes,
                ConflictWins = wins,
                ConflictLosses = losses,
                VanillaShdCount = shdCnt,
                UppercaseRepaired = upCnt,
                NestedRepaired = nestCnt,
                MisplacedRootFiles = misCnt,
                OversizedResRefCount = overResCnt,
                DepIssueCount = depIssCnt,
                TwoDaConflictCount = tdaCnt,
                PinWins = pinWins,
                PinLosses = pinLosses,
                TimeUpdated = timeUpdated,
                BucketsMask = bucketsMask,
                DisplayTitle = title,
                SummaryDesc = summary,
                InstallPath = installPath,
                Version = ver,
                Author = author,
                GitBranch = gitBranch,
                Description = description,
                Tags = tags,
                Requires = reqs,
            };
        }

        if (!TryReadU32(data, ref pos, out uint confCount) || confCount > (uint)((data.Length - pos) / 16))
            return WorkshopSnapshotData.Empty;
        var conflicts = confCount == 0 ? Array.Empty<WorkshopConflictEntry>() : new WorkshopConflictEntry[(int)confCount];
        for (int i = 0; i < (int)confCount; i++)
        {
            if (!TryReadU8(data, ref pos, out byte ctier) ||
                !TryReadU8(data, ref pos, out byte cflags) ||
                !TryReadStr16(data, ref pos, out string bucket) ||
                !TryReadStr16(data, ref pos, out string file) ||
                !TryReadU64(data, ref pos, out ulong winnerId) ||
                !TryReadStr16(data, ref pos, out string winnerUid) ||
                !TryReadStr16(data, ref pos, out string naturalWinnerUid) ||
                !TryReadStr16(data, ref pos, out string pinnedTarget) ||
                !TryReadU16(data, ref pos, out ushort shCount) ||
                shCount > (data.Length - pos) / 10)
                return WorkshopSnapshotData.Empty;

            var shadowedIds = shCount == 0 ? Array.Empty<ulong>() : new ulong[shCount];
            var shadowedUids = shCount == 0 ? Array.Empty<string>() : new string[shCount];
            for (int j = 0; j < shCount; j++)
            {
                if (!TryReadU64(data, ref pos, out shadowedIds[j]) ||
                    !TryReadStr16(data, ref pos, out shadowedUids[j]))
                    return WorkshopSnapshotData.Empty;
            }
            if (!TryReadU16(data, ref pos, out ushort candCount) ||
                candCount > (data.Length - pos) / 2)
                return WorkshopSnapshotData.Empty;
            var candidateUids = candCount == 0 ? Array.Empty<string>() : new string[candCount];
            for (int j = 0; j < candCount; j++)
                if (!TryReadStr16(data, ref pos, out candidateUids[j])) return WorkshopSnapshotData.Empty;

            conflicts[i] = new WorkshopConflictEntry
            {
                Tier = ctier,
                WinnerIsLocal = (cflags & (1 << 0)) != 0,
                Is2da = (cflags & (1 << 1)) != 0,
                IsPinned = (cflags & (1 << 2)) != 0,
                PinStale = (cflags & (1 << 3)) != 0,
                LocalParticipates = (cflags & (1 << 4)) != 0,
                NaturalWinnerIsLocal = (cflags & (1 << 5)) != 0,
                BucketLabel = bucket,
                Filename = file,
                WinnerId = winnerId,
                WinnerUid = winnerUid,
                NaturalWinnerUid = naturalWinnerUid,
                PinnedTarget = pinnedTarget,
                ShadowedIds = shadowedIds,
                ShadowedUids = shadowedUids,
                CandidateUids = candidateUids,
            };
        }

        if (!TryReadU16(data, ref pos, out ushort unmCount) || unmCount > (data.Length - pos) / 8)
            return WorkshopSnapshotData.Empty;
        var unmatchedPins = unmCount == 0 ? Array.Empty<WorkshopUnmatchedPinEntry>() : new WorkshopUnmatchedPinEntry[unmCount];
        for (int i = 0; i < unmCount; i++)
        {
            if (!TryReadU8(data, ref pos, out byte utier) ||
                !TryReadU8(data, ref pos, out byte utargetActive) ||
                !TryReadStr16(data, ref pos, out string ubucket) ||
                !TryReadStr16(data, ref pos, out string ufile) ||
                !TryReadStr16(data, ref pos, out string upinned))
                return WorkshopSnapshotData.Empty;
            unmatchedPins[i] = new WorkshopUnmatchedPinEntry
            {
                Tier = utier,
                TargetActive = utargetActive != 0,
                BucketLabel = ubucket,
                Filename = ufile,
                PinnedTarget = upinned,
            };
        }

        if (!TryReadU16(data, ref pos, out ushort depCount) || depCount > (data.Length - pos) / 7)
            return WorkshopSnapshotData.Empty;
        var depIssues = depCount == 0 ? Array.Empty<WorkshopDepIssue>() : new WorkshopDepIssue[depCount];
        for (int i = 0; i < depCount; i++)
        {
            if (!TryReadU8(data, ref pos, out byte kind) ||
                !TryReadStr16(data, ref pos, out string muid) ||
                !TryReadStr16(data, ref pos, out string target) ||
                !TryReadStr16(data, ref pos, out string msg))
                return WorkshopSnapshotData.Empty;
            depIssues[i] = new WorkshopDepIssue { Kind = kind, ModUid = muid, Target = target, Message = msg };
        }

        if (!TryReadU16(data, ref pos, out ushort evCount) || evCount > (data.Length - pos) / 14)
            return WorkshopSnapshotData.Empty;
        var hotEvents = evCount == 0 ? Array.Empty<WorkshopHotEvent>() : new WorkshopHotEvent[evCount];
        for (int i = 0; i < evCount; i++)
        {
            if (!TryReadU64(data, ref pos, out ulong ts) ||
                !TryReadStr16(data, ref pos, out string pkg) ||
                !TryReadStr16(data, ref pos, out string fl) ||
                !TryReadStr16(data, ref pos, out string act))
                return WorkshopSnapshotData.Empty;
            hotEvents[i] = new WorkshopHotEvent { TimestampMs = ts, PackageName = pkg, FileLabel = fl, Action = act };
        }

        if (!TryReadU16(data, ref pos, out ushort warnCount) || warnCount > (data.Length - pos) / 2)
            return WorkshopSnapshotData.Empty;
        var warnings = warnCount == 0 ? Array.Empty<string>() : new string[warnCount];
        for (int i = 0; i < warnCount; i++)
            if (!TryReadStr16(data, ref pos, out warnings[i])) return WorkshopSnapshotData.Empty;

        return new WorkshopSnapshotData
        {
            EnabledBoot = (flags & (1 << 0)) != 0,
            PendingApply = (flags & (1 << 1)) != 0,
            Recursive = (flags & (1 << 2)) != 0,
            BootScanned = (flags & (1 << 3)) != 0,
            DevMasterOff = (flags & (1 << 4)) != 0,
            HotReloadEnabled = (flags & (1 << 5)) != 0,
            InModuleNow = (flags & (1 << 6)) != 0,
            PriorityMode = priorityMode,
            DevPriorityMode = devPriorityMode,
            AcfFoundCount = acfFound,
            ScanMs = scanMs,
            MountedOverrideMods = mountedOvrMods,
            MountedOverrideFiles = mountedOvrFiles,
            MountedDevMods = mountedDevMods,
            MountedDevFiles = mountedDevFiles,
            TotalConflicts = totalConflicts,
            TwoDaConflicts = twoDaConflicts,
            WatchFileCount = watchFileCount,
            ActivePinCount = activePinCount,
            StalePinCount = stalePinCount,
            LastError = lastError,
            ActiveProfile = activeProfile,
            Profiles = profiles,
            Roots = roots,
            Links = links,
            Mods = mods,
            Conflicts = conflicts,
            UnmatchedPins = unmatchedPins,
            DepIssues = depIssues,
            HotEvents = hotEvents,
            Warnings = warnings,
        };
    }

    private static bool TryReadU8(ReadOnlySpan<byte> s, ref int pos, out byte v)
    {
        if (pos + 1 > s.Length) { v = 0; return false; }
        v = s[pos];
        pos += 1;
        return true;
    }

    private static bool TryReadU16(ReadOnlySpan<byte> s, ref int pos, out ushort v)
    {
        if (pos + 2 > s.Length) { v = 0; return false; }
        v = BinaryPrimitives.ReadUInt16LittleEndian(s.Slice(pos, 2));
        pos += 2;
        return true;
    }

    private static bool TryReadU32(ReadOnlySpan<byte> s, ref int pos, out uint v)
    {
        if (pos + 4 > s.Length) { v = 0; return false; }
        v = BinaryPrimitives.ReadUInt32LittleEndian(s.Slice(pos, 4));
        pos += 4;
        return true;
    }

    private static bool TryReadU64(ReadOnlySpan<byte> s, ref int pos, out ulong v)
    {
        if (pos + 8 > s.Length) { v = 0; return false; }
        v = BinaryPrimitives.ReadUInt64LittleEndian(s.Slice(pos, 8));
        pos += 8;
        return true;
    }

    private static bool TryReadStr16(ReadOnlySpan<byte> s, ref int pos, out string v)
    {
        if (!TryReadU16(s, ref pos, out ushort len) || pos + len > s.Length)
        {
            v = "";
            return false;
        }
        v = len == 0 ? "" : Encoding.UTF8.GetString(s.Slice(pos, len));
        pos += len;
        return true;
    }
}
