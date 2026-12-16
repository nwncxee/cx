using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Services.NuiItems;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed unsafe partial class WorkshopService
{
    /// <summary>Off-device self-check covering CXWS v4 snapshots, Steam API helpers, multi-source Mod Manager UI, per-file conflict pins, Dev tab controls, and 0-alloc draw across all 5 views.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WorkshopService.SelfCheck");

        // 1. FFI read-only queries work cleanly off-device and decoder rejects truncated / old-version payloads.
        string status = RustHost.WorkshopStatusLine();
        string report = RustHost.WorkshopReportText();
        WorkshopSnapshotData liveSnap = RustHost.WorkshopSnapshot();
        check.Expect(status.StartsWith("Workshop:", StringComparison.Ordinal), $"status line prefix: {status}");
        check.Expect(report.Contains("Priority mode:", StringComparison.Ordinal), "report includes priority mode");
        check.Expect(liveSnap != null, "live FFI snapshot decodes cleanly");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(ReadOnlySpan<byte>.Empty), WorkshopSnapshotData.Empty),
            "empty bytes decode to Empty");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(new byte[] { 0x43, 0x58, 0x57, 0x53, 3, 0 }), WorkshopSnapshotData.Empty), // not-an-offset: "CXWS" v3 header bytes
            "CXWS v3 payload decodes to Empty");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(new byte[] { 0x43, 0x58, 0x57, 0x53, 4, 0 }), WorkshopSnapshotData.Empty), // not-an-offset: "CXWS" v4 header bytes
            "truncated CXWS v4 payload decodes to Empty");
        check.Expect(!RustHost.WorkshopSetFilePin(0, "", "", "") && !RustHost.WorkshopClearFilePin(0, "", ""),
            "empty pin FFI arguments return false");
        check.Expect(RustHost.WorkshopIngestSteamJson(ReadOnlySpan<byte>.Empty) == 0,
            "empty Steam JSON ingest returns 0");
        check.Expect(!ModelCache.Invalidate("cx_selfcheck_nonexistent_model"),
            "ModelCache.Invalidate returns false when model is not loaded");
        check.Expect(ModelHotReload.Reload(new[] { "cx_selfcheck_nonexistent_model" }) == 0,
            "ModelHotReload.Reload returns 0 off-device for absent model");
        check.Expect(RustHost.DecodeHotReloadBatch(ReadOnlySpan<byte>.Empty) == null,
            "empty hot-reload batch decodes to null");
        var hrBuf = new List<byte> { 2, 0 };
        foreach (string s in new[] { "hero", "tga", "Dev", "modified", "chair", "mdl", "ModA", "swapped" })
        {
            byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(s);
            hrBuf.Add((byte)utf8.Length);
            hrBuf.Add(0);
            hrBuf.AddRange(utf8);
        }
        HotReloadItem[]? hrDecoded = RustHost.DecodeHotReloadBatch(CollectionsMarshal.AsSpan(hrBuf));
        check.Expect(hrDecoded is { Length: 2 }
                     && hrDecoded[0].ResRef == "hero" && hrDecoded[0].Ext == "tga" && hrDecoded[0].Action == "modified"
                     && hrDecoded[1].ResRef == "chair" && hrDecoded[1].Ext == "mdl" && hrDecoded[1].Action == "swapped",
            "DecodeHotReloadBatch decodes multi-item batches accurately");

        // 2. Steam Web API request formatting, OpenSSL guard, and batching.
        check.Expect(!WorkshopSteamApi.IsHttpAvailable(true, static _ => false, null),
            "Linux HTTP guard refuses when no libssl loads");
        check.Expect(WorkshopSteamApi.IsHttpAvailable(true, static n => n == "libssl.so.3", null),
            "Linux HTTP guard accepts libssl.so.3");
        check.Expect(WorkshopSteamApi.IsHttpAvailable(false, static _ => false, null),
            "non-Linux HTTP guard always permits");

        string bodyForm = WorkshopSteamApi.BuildFormBody(new ulong[] { 10, 20 });
        check.Expect(bodyForm == "itemcount=2&publishedfileids[0]=10&publishedfileids[1]=20",
            $"form body exact ({bodyForm})");

        var manyIds = new ulong[120];
        for (int i = 0; i < manyIds.Length; i++) manyIds[i] = (ulong)(1000 + i);
        int postCalls = 0;
        int ingested = WorkshopSteamApi.FetchBatches(
            manyIds,
            _ => { postCalls++; return postCalls == 2 ? null : new byte[] { 123, 125 }; },
            _ => 50,
            null,
            out string fetchMsg);
        check.Expect(postCalls == 3 && ingested == 100 && fetchMsg.Contains("1 batch(es) failed", StringComparison.Ordinal),
            $"120 IDs split into 3 batches (calls={postCalls}, ingested={ingested}, msg={fetchMsg})");

        // 3. RimWorld-style 4-tab WorkshopWindow interaction & 0-alloc Emit proof.
        var body = new GlyphAtlas { LineHeight = 22, Ascent = 17, SpaceAdvance = 6f };
        var small = new GlyphAtlas { LineHeight = 18, Ascent = 14, SpaceAdvance = 5f };
        for (int cp = 0x20; cp < 0x180; cp++)
        {
            body.SetTestGlyph(cp, cp == ' ' ? 6f : 10f);
            small.SetTestGlyph(cp, cp == ' ' ? 5f : 8f);
        }
        body.SetTestGlyph(0x2026, 10f);
        small.SetTestGlyph(0x2026, 8f);
        foreach (int cp in new[] { 0x25B8, 0x25BE, 0x25CF, 0x2756 })
        {
            body.SetTestGlyph(cp, 12f);
            small.SetTestGlyph(cp, 10f);
        }

        // DevWatch defaults false; OwnSurface hides WorkshopKnobs from KnobPanel.
        check.Expect(!WorkshopKnobs.DevWatch.Default && WorkshopKnobs.G.OwnSurface && !KnobPanel.Shown(WorkshopKnobs.G),
            "workshop.dev_watch defaults off and OwnSurface hides WorkshopKnobs from KnobPanel");

        // HudToast push, coalescing, 4-card cap, expiry, and 0-alloc Emit.
        Func<long> prevToastClock = HudToast.Clock;
        long fakeNow = Stopwatch.Frequency * 10L;
        HudToast.Clock = () => fakeNow;
        HudToast.Clear();
        try
        {
            HudToast.Push("Reloaded test.shd", "dev_mod", ToastKind.Success);
            HudToast.Push("Reloaded test.shd", "dev_mod", ToastKind.Success);
            check.Expect(HudToast.ActiveCount == 1, $"duplicate toasts coalesce within 1.5s (count={HudToast.ActiveCount})");
            for (int i = 0; i < HudToast.MaxVisible - 1; i++)
                HudToast.Push($"Item #{i}", "detail", ToastKind.Info);
            check.Expect(HudToast.ActiveCount == HudToast.MaxVisible, $"toast stack caps at {HudToast.MaxVisible} cards with coalesced item live (got {HudToast.ActiveCount})");

            var tvb = new VertexBatch(body.SolidU, body.SolidV);
            fakeNow += Stopwatch.Frequency / 2;
            HudToast.Emit(tvb, body, small, 1280f, 720f, 1f);
            check.Expect(tvb.VertexCount > 0, "HudToast.Emit draws active cards");
            ReadOnlySpan<float> tv = tvb.AsSpan();
            float minX = float.PositiveInfinity, maxX = float.NegativeInfinity;
            float minY = float.PositiveInfinity, maxY = float.NegativeInfinity;
            for (int i = 0; i < tv.Length; i += VertexBatch.Floats)
            {
                float vx = tv[i], vy = tv[i + 1];
                if (vx < minX) minX = vx;
                if (vx > maxX) maxX = vx;
                if (vy < minY) minY = vy;
                if (vy > maxY) maxY = vy;
            }
            check.Expect(minX >= 1280f * 0.5f && maxX <= 1280f - 10f
                         && minY >= 720f * 0.4f && maxY >= 720f - 20f && maxY <= 720f - 10f,
                $"HudToast.Emit anchors bottom-right stacking upward (x=[{minX:F1},{maxX:F1}], y=[{minY:F1},{maxY:F1}])");

            float hitX = maxX - 20f, hitY = maxY - 12f;
            float topHitX = maxX - 20f, topHitY = minY + 12f;
            check.Expect(HudToast.Contains(hitX, hitY) && HudToast.Contains(topHitX, topHitY) && !HudToast.Contains(10f, 10f),
                "HudToast hit-test matches drawn card bounds");
            check.Expect(HudToast.HoverAt(hitX, hitY), "HudToast.HoverAt highlights hovered toast card");

            AllocMark tBefore = AllocMark.Start();
            for (int i = 0; i < 100; i++)
            {
                tvb.Reset(body.SolidU, body.SolidV);
                HudToast.Emit(tvb, body, small, 1280f, 720f, 1f);
            }
            long tAlloc = tBefore.Delta();
            check.Expect(tAlloc == 0, $"100 consecutive HudToast.Emit frames with coalesced badge allocate 0 bytes ({tAlloc})");

            check.Expect(HudToast.DismissAt(hitX, hitY)
                         && HudToast.ActiveCount == HudToast.MaxVisible - 1
                         && !HudToast.Contains(hitX, hitY)
                         && !HudToast.DismissAt(10f, 10f),
                "clicking a live toast dismisses only that card and outside clicks return false");

            // Overflow eviction prunes the evicted top card's stale hit rect from _s.Hits immediately.
            HudToast.Push("Evict #1", "detail", ToastKind.Info);
            HudToast.Push("Evict #2", "detail", ToastKind.Info);
            check.Expect(HudToast.ActiveCount == HudToast.MaxVisible && !HudToast.Contains(topHitX, topHitY) && !HudToast.DismissAt(topHitX, topHitY),
                "overflow eviction removes stale hit rects immediately");

            // Partial expiry leaves live toasts clickable while rejecting expired hit positions.
            HudToast.Clear();
            HudToast.Push("Staying Longer", "stays", ToastKind.Info, durationSec: 5.0);
            HudToast.Push("Expiring Soon", "goes", ToastKind.Info, durationSec: 1.0);
            fakeNow += Stopwatch.Frequency / 4;
            tvb.Reset(body.SolidU, body.SolidV);
            HudToast.Emit(tvb, body, small, 1280f, 720f, 1f);
            float expHitX = 1280f - 40f, expHitY = 720f - 30f;
            fakeNow += Stopwatch.Frequency * 2L;
            check.Expect(!HudToast.DismissAt(expHitX, expHitY) && HudToast.ActiveCount == 1,
                "DismissAt refuses expired hit without removing remaining live toast");

            fakeNow += Stopwatch.Frequency * 10L;
            check.Expect(HudToast.ActiveCount == 0 && !HudToast.HasActive, "toasts expire after lifetime elapses");
        }
        finally
        {
            HudToast.Clear();
            HudToast.Clock = prevToastClock;
        }

        // MenuModsIcon placement right of MenuGear & 0-alloc Emit.
        var gear = new MenuGear();
        var gearGlyph = new Glyph { W = 64, H = 64, U0 = 0.1f, V0 = 0.1f, U1 = 0.2f, V1 = 0.2f, Advance = 77f };
        var modGlyph = new Glyph { W = 60, H = 60, U0 = 0.2f, V0 = 0.1f, U1 = 0.3f, V1 = 0.2f, Advance = 68f };
        var discGlyph = new Glyph { W = 24, H = 24, U0 = 0.3f, V0 = 0.1f, U1 = 0.4f, V1 = 0.2f, Advance = 24f };
        gear.Layout(1280f, 720f, 1f, gearGlyph);
        var modsIcon = new MenuModsIcon();
        modsIcon.PlaceBeside(gear.X, gear.Y, gear.W, gear.H, 1f, modGlyph);
        check.Expect(modsIcon.X >= gear.X + gear.W && !modsIcon.Contains(gear.X + 10f, gear.Y + 10f)
                     && modsIcon.Contains(modsIcon.X + 10f, modsIcon.Y + 10f),
            $"MenuModsIcon sits right of MenuGear without overlap ({modsIcon.X} >= {gear.X + gear.W})");
        var iconTip = new Tooltip();
        var ivb = new VertexBatch(body.SolidU, body.SolidV);
        modsIcon.Emit(ivb, modGlyph, discGlyph, small, 1280f, 720f, true, "Mod Manager", iconTip, UiChrome.FlatOnly);
        AllocMark iBefore = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            ivb.Reset(body.SolidU, body.SolidV);
            modsIcon.Emit(ivb, modGlyph, discGlyph, small, 1280f, 720f, false, "Mod Manager", iconTip, UiChrome.FlatOnly);
        }
        long iAlloc = iBefore.Delta();
        check.Expect(iAlloc == 0, $"100 consecutive MenuModsIcon.Emit frames allocate 0 bytes ({iAlloc})");

        // Shader reload state preservation & loose fresh-disk bypass.
        Programs.ProgramsState prevProgState = Programs.State;
        bool prevReloadWanted = prevProgState.ShaderReloadWanted;
        bool prevSpliceStale = prevProgState.SpliceStale;
        Func<string, ushort, byte[]?>? prevFreshOverride = ShaderResource.FreshLooseOverride;
        try
        {
            Programs.State.SpliceStale = false;
            AlloyRenderer.RequestShaderReload();
            check.Expect(Programs.State.ShaderReloadWanted && !Programs.State.SpliceStale,
                "RequestShaderReload arms ShaderReloadWanted without triggering SpliceStale");
            ShaderResource.FreshLooseOverride = static (rr, rt) => rr == "cx_sc_fresh" && rt == ShaderResource.ResTypeShd
                ? new byte[] { 1, 2, 3 }
                : null;
            byte[]? freshBlob = ShaderResource.Blob("cx_sc_fresh", ShaderResource.ResTypeShd, log);
            check.Expect(freshBlob is { Length: 3 } && freshBlob[0] == 1 && freshBlob[2] == 3,
                "ShaderResource.Blob reads fresh loose bytes before CExoResMan");
        }
        finally
        {
            ShaderResource.FreshLooseOverride = prevFreshOverride;
            Programs.State = prevProgState;
            prevProgState.ShaderReloadWanted = prevReloadWanted;
            prevProgState.SpliceStale = prevSpliceStale;
        }

        var snap = new WorkshopSnapshotData
        {
            EnabledBoot = true,
            PendingApply = false,
            Recursive = true,
            BootScanned = true,
            HotReloadEnabled = true,
            PriorityMode = 0,
            DevPriorityMode = 0,
            AcfFoundCount = 1,
            ScanMs = 4,
            MountedOverrideMods = 2,
            MountedOverrideFiles = 15,
            MountedDevMods = 1,
            MountedDevFiles = 6,
            TotalConflicts = 2,
            TwoDaConflicts = 1,
            WatchFileCount = 6,
            ActiveProfile = "default",
            Profiles = new[] { "default", "dev-bench" },
            Roots = new[] { "/steam/steamapps/workshop/content/704450" },
            Mods = new[]
            {
                new WorkshopModEntry
                {
                    Id = 1001,
                    SteamId = 1001,
                    Uid = "ws:1001",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 0,
                    SourceKind = 0,
                    TitleSource = 2,
                    OverrideFiles = 10,
                    TotalFiles = 12,
                    SizeBytes = 2048,
                    TimeUpdated = 1700000000,
                    BucketsMask = 1,
                    ConflictWins = 1,
                    ConflictLosses = 1,
                    TwoDaConflictCount = 1,
                    UppercaseRepaired = 2,
                    NestedRepaired = 1,
                    VanillaShdCount = 1,
                    DepIssueCount = 1,
                    DisplayTitle = "Verdant Wilderness Override Pack",
                    SummaryDesc = "override, tlk",
                    Description = "Lush trees and grass overrides for NWN:EE.",
                    Tags = "override, foliage",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1001",
                },
                new WorkshopModEntry
                {
                    Id = 1002,
                    SteamId = 1002,
                    Uid = "ws:1002",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 0,
                    SourceKind = 0,
                    TitleSource = 2,
                    OverrideFiles = 5,
                    TotalFiles = 5,
                    SizeBytes = 512,
                    TimeUpdated = 1700000500,
                    BucketsMask = 3,
                    ConflictLosses = 1,
                    TwoDaConflictCount = 1,
                    DisplayTitle = "Portraits Plus",
                    SummaryDesc = "portraits",
                    Description = "Extra character portraits.",
                    Tags = "portraits",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1002",
                },
                new WorkshopModEntry
                {
                    Id = 1004,
                    Uid = "ovr:tower_shields",
                    Tier = 0,
                    Enabled = false,
                    Source = 0,
                    SourceKind = 3,
                    TitleSource = 3,
                    OverrideFiles = 3,
                    TotalFiles = 3,
                    SizeBytes = 4096,
                    BucketsMask = 1,
                    HasManifest = true,
                    DisplayTitle = "Tower Shields Pack",
                    SummaryDesc = "override",
                    Description = "Optional tower shield models.",
                    InstallPath = "/nwn/override/tower_shields",
                },
                new WorkshopModEntry
                {
                    Id = 1003,
                    SteamId = 1003,
                    Uid = "ws:1003",
                    Tier = 0,
                    Enabled = false,
                    Source = 2,
                    SourceKind = 2,
                    TitleSource = 0,
                    DisplayTitle = "Workshop #1003",
                    SummaryDesc = "override",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1003",
                },
                new WorkshopModEntry
                {
                    Id = 2001,
                    Uid = "dev:my_wip_shaders",
                    Tier = 1,
                    Enabled = true,
                    Mounted = true,
                    Source = 1,
                    SourceKind = 6,
                    TitleSource = 1,
                    OverrideFiles = 6,
                    TotalFiles = 6,
                    SizeBytes = 8192,
                    BucketsMask = 1,
                    GitBranch = "feat/lighting",
                    DisplayTitle = "My WIP Shaders",
                    SummaryDesc = "development",
                    Description = "Local shader iteration repo.",
                    InstallPath = "/nwn/development/my_wip_shaders",
                },
            },
            Conflicts = new[]
            {
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = false,
                    LocalParticipates = true,
                    NaturalWinnerIsLocal = true,
                    BucketLabel = "override",
                    Filename = "gui_panel.tga",
                    WinnerId = 0,
                    WinnerUid = "",
                    WinnerIsLocal = true,
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001" },
                },
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = true,
                    BucketLabel = "override",
                    Filename = "placeables.2da",
                    WinnerId = 1001,
                    WinnerUid = "ws:1001",
                    NaturalWinnerUid = "ws:1001",
                    WinnerIsLocal = false,
                    ShadowedIds = new ulong[] { 1002 },
                    ShadowedUids = new[] { "ws:1002" },
                    CandidateUids = new[] { "ws:1001", "ws:1002" },
                },
            },
            Links = new[]
            {
                new WorkshopLinkEntry
                {
                    Tier = 1,
                    Uid = "link_dev:my_repo",
                    Slug = "my_repo",
                    Path = "/tmp/my_repo",
                },
            },
            HotEvents = new[]
            {
                new WorkshopHotEvent
                {
                    TimestampMs = 12340,
                    PackageName = "my_wip_shaders",
                    FileLabel = "test_glow.shd",
                    Action = "reload",
                },
            },
            DepIssues = new[]
            {
                new WorkshopDepIssue
                {
                    Kind = 0,
                    ModUid = "ws:1001",
                    Target = "ovr:base_pack",
                    Message = "Requires missing package 'ovr:base_pack'",
                },
            },
            Warnings = new[] { "Verdant Wilderness Override Pack (ws:1001): contains 1 vanilla .shd file(s)" },
        };

        byte toggledTier = 255;
        string toggledUid = "";
        bool toggledTo = false;
        string actUid = "";
        int actSlot = -1;
        int setAllCalls = 0;
        byte setAllTier = 255;
        bool setAllVal = false;
        string renamedUid = "";
        string renamedTo = "";
        int prioSet = -1;
        int resetCount = 0;
        byte resetTier = 255;
        int refreshCount = 0;
        int fetchCount = 0;
        int autoSortCount = 0;
        bool devMasterSet = false;
        string manifestCreatedUid = "";
        string selectedProfile = "";
        string importedCode = "";
        byte addedLinkTier = 255;
        string addedLinkPath = "";
        string removedLinkUid = "";
        bool hotReloadSet = true;
        int forceReloadCount = 0;
        byte sepAddedTier = 255;
        string sepAddedTitle = "";
        byte sepAddedColor = 255;
        string sepRemovedUid = "";
        string sepCollapsedUid = "";
        bool sepCollapsedTo = false;
        byte sepColorSet = 255;
        string[]? disabledBatch = null;
        int testToastCount = 0;
        var copied = new List<string>();

        bool origUiEnabled = WorkshopKnobs.Enabled.V;
        bool origUiRec = WorkshopKnobs.Recursive.V;
        int origUiPrio = WorkshopKnobs.Priority.V;
        int origUiDevPrio = WorkshopKnobs.DevPriority.V;
        bool origUiDevWatch = WorkshopKnobs.DevWatch.V;
        bool origUiDevToast = WorkshopKnobs.DevReloadToast.V;
        bool origUiMeta = WorkshopKnobs.Metadata.V;
        string origUiPath = WorkshopKnobs.UiPath();
        float origUiScale = WorkshopKnobs.Scale.V;
        float origUiOpacity = WorkshopKnobs.Opacity.V;
        Action? savedEnChanged = WorkshopKnobs.Enabled.Changed;
        Action? savedRecChanged = WorkshopKnobs.Recursive.Changed;
        Action? savedPrioChanged = WorkshopKnobs.Priority.Changed;
        Action? savedDevPrioChanged = WorkshopKnobs.DevPriority.Changed;
        Action? savedDevWatchChanged = WorkshopKnobs.DevWatch.Changed;
        Action? savedMetaChanged = WorkshopKnobs.Metadata.Changed;
        bool? savedHttpsOverride = WorkshopSteamApi.TestHttpsAvailableOverride;
        try
        {
            WorkshopKnobs.Enabled.Changed = null;
            WorkshopKnobs.Recursive.Changed = null;
            WorkshopKnobs.Priority.Changed = null;
            WorkshopKnobs.DevPriority.Changed = null;
            WorkshopKnobs.DevWatch.Changed = null;
            WorkshopKnobs.Metadata.Changed = null;
            WorkshopKnobs.Enabled.V = true;
            WorkshopSteamApi.TestHttpsAvailableOverride = true;

            WorkshopWindow win = null!;
        win = new WorkshopWindow
        {
            SnapshotProvider = () => snap,
            ReportProvider = () => "Synthetic Workshop Report",
            FetchStatusProvider = () => (false, ""),
            OnToggleModUid = (tier, uid, en) => { toggledTier = tier; toggledUid = uid; toggledTo = en; },
            OnActivateModUidAt = (tier, uid, slot) => { toggledTier = tier; actUid = uid; actSlot = slot; },
            OnSetTierAllEnabled = (tier, en) => { setAllCalls++; setAllTier = tier; setAllVal = en; },
            OnSetTitleUid = (uid, t) => { renamedUid = uid; renamedTo = t; },
            OnSetPriority = p => prioSet = p,
            OnResetTierOrder = tier => { resetCount++; resetTier = tier; },
            OnAutoSortTier = _ => autoSortCount++,
            OnSetDevMasterOff = off => devMasterSet = off,
            OnCreateManifest = uid => { manifestCreatedUid = uid; return true; },
            OnSelectProfile = name => selectedProfile = name,
            OnExportProfile = () => "CXMODS1;v1",
            OnImportProfile = code => { importedCode = code; return true; },
            OnReadClipboard = () => win.View == WorkshopWindow.ManagerView.DevHotReload ? "/tmp/extra_dev" : "CXMODS1;clip",
            OnAddLink = (tier, path) => { addedLinkTier = tier; addedLinkPath = path; return true; },
            OnRemoveLink = uid => removedLinkUid = uid,
            OnSetHotReload = on => hotReloadSet = on,
            OnForceDevReload = () => forceReloadCount++,
            OnAddSeparator = (tier, title, color) => { sepAddedTier = tier; sepAddedTitle = title; sepAddedColor = color; },
            OnRemoveSeparator = (_, uid) => sepRemovedUid = uid,
            OnSetSeparatorCollapsed = (_, uid, col) => { sepCollapsedUid = uid; sepCollapsedTo = col; },
            OnSetSeparatorColor = (_, _, col) => sepColorSet = col,
            OnDisableModsBatch = (_, uids) => disabledBatch = uids,
            OnTestToast = () => testToastCount++,
            OnRefresh = () => refreshCount++,
            OnFetchMetadata = () => fetchCount++,
            OnCopyText = t => copied.Add(t),
        };

        win.OpenAt(1280, 800, 18f, body, small);
        win.MouseUp();
        check.Expect(win.Open && win.View == WorkshopWindow.ManagerView.ModManager, "opens on ModManager view");
        check.Expect(win.ActiveRows.Count == 2 && win.InactiveRows.Count == 2,
            $"splits Active=2 Inactive=2 (act={win.ActiveRows.Count}, inact={win.InactiveRows.Count})");
        check.Expect(win.SelectedUid == "ws:1001" && win.ActiveRows[1].ConflictTag == "Shadowed",
            "auto-selects #1 active mod and tags conflicting active partner");

        // Source filter chips & Search filter + clear
        win.SourceFilterRect(2, out float sfx0, out float sfx1, out float sfy0, out float sfy1); // OVR
        win.MouseDown((sfx0 + sfx1) * 0.5f, (sfy0 + sfy1) * 0.5f); win.MouseUp();
        check.Expect(win.ActiveRows.Count == 0 && win.InactiveRows.Count == 1 && win.InactiveRows[0].Uid == "ovr:tower_shields",
            "OVR source chip filters down to override/ folder mods");
        win.SourceFilterRect(0, out float sf0x0, out float sf0x1, out float sf0y0, out float sf0y1); // All
        win.MouseDown((sf0x0 + sf0x1) * 0.5f, (sf0y0 + sf0y1) * 0.5f); win.MouseUp();

        win.SearchBoxRect(out float sbx0, out float sbx1, out float sby0, out float sby1);
        win.MouseDown((sbx0 + sbx1) * 0.5f, (sby0 + sby1) * 0.5f); win.MouseUp();
        win.TextInput("Tower");
        check.Expect(win.ActiveRows.Count == 0 && win.InactiveRows.Count == 1 && win.InactiveRows[0].Uid == "ovr:tower_shields",
            "search filters both lists live");
        win.SearchClearRect(out float clx0, out float clx1, out float cly0, out float cly1);
        win.MouseDown((clx0 + clx1) * 0.5f, (cly0 + cly1) * 0.5f); win.MouseUp();
        check.Expect(win.SearchText == "" && win.ActiveRows.Count == 2, "search clear restores lists");

        // Double-click Inactive ovr:tower_shields activates it
        float rowCenterYInact = win.InactiveCol.Y + 0.6f * win.Em;
        win.MouseDown(win.InactiveCol.X + 20f, rowCenterYInact, clicks: 2);
        win.MouseUp();
        check.Expect(toggledTier == 0 && toggledUid == "ovr:tower_shields" && toggledTo, "double-click Inactive row toggles mod on");

        // Drag reorder inside Active (ws:1001 from slot 0 down below ws:1002 -> target index 1)
        float row0ActY = win.ActiveCol.Y + 1.0f * win.Em;
        float row1BotY = win.ActiveCol.Y + 2f * 2.95f * win.Em + 2f;
        win.MouseDown(win.ActiveCol.X + 40f, row0ActY);
        win.MouseMove(win.ActiveCol.X + 40f, row1BotY);
        check.Expect(win.Dragging, "dragging Active row enters Dragging state");
        win.MouseUp();
        check.Expect(!win.Dragging && actUid == "ws:1001" && actSlot == 1,
            $"intra-column drag reorders ws:1001 to post-removal slot 1 (got uid={actUid}, slot={actSlot})");

        // Cross-column drag Inactive ovr:tower_shields onto top of Active (slot 0)
        actUid = ""; actSlot = -1;
        win.MouseDown(win.InactiveCol.X + 20f, rowCenterYInact);
        win.MouseMove(win.ActiveCol.X + 40f, win.ActiveCol.Y + 4f);
        win.MouseUp();
        check.Expect(actUid == "ovr:tower_shields" && actSlot == 0,
            $"cross-column Inactive->Active drops at slot 0 (got uid={actUid}, slot={actSlot})");

        // Cross-column drag Active ws:1002 onto Inactive deactivates it
        toggledUid = ""; toggledTo = true;
        float row1ActY = win.ActiveCol.Y + 2.95f * win.Em + 1.0f * win.Em;
        win.MouseDown(win.ActiveCol.X + 40f, row1ActY);
        win.MouseMove(win.InactiveCol.X + 20f, rowCenterYInact);
        win.MouseUp();
        check.Expect(toggledUid == "ws:1002" && !toggledTo, "cross-column Active->Inactive deactivates mod");

        // Keyboard navigation & Alt+Down reorder
        actUid = ""; actSlot = -1;
        win.MouseDown(win.ActiveCol.X + 40f, row0ActY); win.MouseUp();
        win.KeyDown(0x40000051, 0x0100); // not-an-offset: SDLK_DOWN + KMOD_LALT
        check.Expect(actUid == "ws:1001" && actSlot == 1, "Alt+Down moves selected Active mod down 1");

        // Inline Rename in Inspector
        win.InspButtonRect(5, out float rnx0, out float rnx1, out float rny0, out float rny1);
        win.MouseDown((rnx0 + rnx1) * 0.5f, (rny0 + rny1) * 0.5f); win.MouseUp();
        check.Expect(win.Renaming, "Rename button enters rename edit mode");
        for (int i = 0; i < 64; i++) win.KeyDown(0x08, 0); // not-an-offset: Backspace clears seeded title
        win.TextInput("My Custom Trees");
        win.KeyDown(0x0D, 0); // not-an-offset: Return commits rename
        check.Expect(!win.Renaming && renamedUid == "ws:1001" && renamedTo == "My Custom Trees",
            "Enter commits custom rename via OnSetTitleUid");

        // Copy URL + Copy Path + Overlap Jump + Priority + Enable All + SubToolbar actions
        win.InspButtonRect(6, out float ux0, out float ux1, out float uy0, out float uy1);
        win.MouseDown((ux0 + ux1) * 0.5f, (uy0 + uy1) * 0.5f); win.MouseUp();
        win.InspButtonRect(7, out float px0, out float px1, out float py0, out float py1);
        win.MouseDown((px0 + px1) * 0.5f, (py0 + py1) * 0.5f); win.MouseUp();

        win.InspectorCol.Offset = win.InspectorCol.MaxOffset;
        win.MouseDown(win.InspectorCol.X + 20f, win.InspectorOverlapRowScreenY(1)); win.MouseUp();
        check.Expect(win.SelectedUid == "ws:1002", $"Inspector overlap row click jumps selection to ws:1002 (got {win.SelectedUid})");

        win.PrioritySegmentRect(1, out float prx0, out float prx1, out float pry0, out float pry1);
        win.MouseDown((prx0 + prx1) * 0.5f, (pry0 + pry1) * 0.5f); win.MouseUp();
        win.PaneToggleAllRect(false, out float eax0, out float eax1, out float eay0, out float eay1);
        win.MouseDown((eax0 + eax1) * 0.5f, (eay0 + eay1) * 0.5f); win.MouseUp();

        win.AutoSortBtnRect(out float asx0, out float asx1, out float asy0, out float asy1);
        win.MouseDown((asx0 + asx1) * 0.5f, (asy0 + asy1) * 0.5f); win.MouseUp();
        win.DevMasterBtnRect(out float dmx0, out float dmx1, out float dmy0, out float dmy1);
        win.MouseDown((dmx0 + dmx1) * 0.5f, (dmy0 + dmy1) * 0.5f); win.MouseUp();
        win.ProfileBtnRect(3, out float exx0, out float exx1, out float exy0, out float exy1); // Export
        win.MouseDown((exx0 + exx1) * 0.5f, (exy0 + exy1) * 0.5f); win.MouseUp();
        win.ProfileBtnRect(4, out float imx0, out float imx1, out float imy0, out float imy1); // Import
        win.MouseDown((imx0 + imx1) * 0.5f, (imy0 + imy1) * 0.5f); win.MouseUp();

        check.Expect(copied.Count == 3 && prioSet == 1 && setAllCalls == 1 && setAllTier == 0 && setAllVal
            && autoSortCount == 1 && devMasterSet && importedCode == "CXMODS1;clip",
            "Inspector URL/Path, Priority, Enable All, Auto-Sort, Dev Master, and Profile Export/Import work");

        // Switch to Dev tier & Create cx-mod.toml
        win.TierSegmentRect(1, out float dt0, out float dt1, out float dty0, out float dty1);
        win.MouseDown((dt0 + dt1) * 0.5f, (dty0 + dty1) * 0.5f); win.MouseUp();
        check.Expect(win.ActiveTier == 1 && win.SelectedUid == "dev:my_wip_shaders",
            $"switching to Dev tier selects dev:my_wip_shaders (got {win.SelectedUid})");
        win.InspButtonRect(6, out float cmx0, out float cmx1, out float cmy0, out float cmy1);
        win.MouseDown((cmx0 + cmx1) * 0.5f, (cmy0 + cmy1) * 0.5f); win.MouseUp();
        check.Expect(manifestCreatedUid == "dev:my_wip_shaders", "Create cx-mod.toml triggers OnCreateManifest");
        win.TierSegmentRect(0, out float ot0, out float ot1, out float oty0, out float oty1);
        win.MouseDown((ot0 + ot1) * 0.5f, (oty0 + oty1) * 0.5f); win.MouseUp();

        // Footer buttons: Fetch, two-click Reset, Copy Report, Apply & Refresh
        win.FooterButtonRect(0, out float f0x0, out float f0x1, out float f0y0, out float f0y1);
        win.MouseDown((f0x0 + f0x1) * 0.5f, (f0y0 + f0y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(1, out float f1x0, out float f1x1, out float f1y0, out float f1y1);
        win.MouseDown((f1x0 + f1x1) * 0.5f, (f1y0 + f1y1) * 0.5f); win.MouseUp();
        check.Expect(resetCount == 0, "first Reset click arms confirmation");
        win.MouseDown((f1x0 + f1x1) * 0.5f, (f1y0 + f1y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(2, out float f2x0, out float f2x1, out float f2y0, out float f2y1);
        win.MouseDown((f2x0 + f2x1) * 0.5f, (f2y0 + f2y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(3, out float f3x0, out float f3x1, out float f3y0, out float f3y1);
        win.MouseDown((f3x0 + f3x1) * 0.5f, (f3y0 + f3y1) * 0.5f); win.MouseUp();
        check.Expect(fetchCount == 1 && resetCount == 1 && resetTier == 0 && refreshCount == 1 && copied.Count == 4,
            "Footer Fetch, two-click Reset, Copy Report, and Apply & Refresh work");

        // Tab 1: All Overlaps + 2DA Only filter
        win.ViewTabRect(1, out float vt1x0, out float vt1x1, out float vt1y0, out float vt1y1);
        win.MouseDown((vt1x0 + vt1x1) * 0.5f, (vt1y0 + vt1y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.AllOverlaps && win.OverlapRows.Count == 2,
            "All Overlaps tab lists filtered conflicts");
        win.OverlapFilterRect(3, out float ofx0, out float ofx1, out float ofy0, out float ofy1);
        win.MouseDown((ofx0 + ofx1) * 0.5f, (ofy0 + ofy1) * 0.5f); win.MouseUp();
        check.Expect(win.OverlapFilter == 3 && win.OverlapRows.Count == 1 && win.OverlapRows[0].Is2da,
            "2DA Only filter narrows overlaps to 2DA conflict");
        win.OverlapFilterRect(0, out float of0x0, out float of0x1, out float of0y0, out float of0y1);
        win.MouseDown((of0x0 + of0x1) * 0.5f, (of0y0 + of0y1) * 0.5f); win.MouseUp();

        // Tab 2: Dev & Hot-Reload actions + Link add/remove
        win.ViewTabRect(2, out float vt2x0, out float vt2x1, out float vt2y0, out float vt2y1);
        win.MouseDown((vt2x0 + vt2x1) * 0.5f, (vt2y0 + vt2y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.DevHotReload && win.DevLinkRows.Count == 1 && win.DevEventRows.Count == 1,
            "Dev & Hot-Reload tab displays linked folders and live event feed");
        win.DevControlBtnRect(0, out float dc0x0, out float dc0x1, out float dc0y0, out float dc0y1);
        win.MouseDown((dc0x0 + dc0x1) * 0.5f, (dc0y0 + dc0y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(3, out float dc3x0, out float dc3x1, out float dc3y0, out float dc3y1);
        win.MouseDown((dc3x0 + dc3x1) * 0.5f, (dc3y0 + dc3y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(4, out float dc4x0, out float dc4x1, out float dc4y0, out float dc4y1); // Paste
        win.MouseDown((dc4x0 + dc4x1) * 0.5f, (dc4y0 + dc4y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(6, out float dc6x0, out float dc6x1, out float dc6y0, out float dc6y1); // Add Link
        win.MouseDown((dc6x0 + dc6x1) * 0.5f, (dc6y0 + dc6y1) * 0.5f); win.MouseUp();
        win.DevLinkRowRemoveRect(0, out float dlrx0, out float dlrx1, out float dlry0, out float dlry1);
        win.MouseDown((dlrx0 + dlrx1) * 0.5f, (dlry0 + dlry1) * 0.5f); win.MouseUp();
        check.Expect(!hotReloadSet && forceReloadCount == 1 && addedLinkTier == 1 && addedLinkPath == "/tmp/extra_dev"
            && removedLinkUid == "link_dev:my_repo",
            "Dev tab Watchdog, Reload Now, Paste+Add Link, and Remove Link buttons invoke callbacks");

        // Tab 3: Status & Paths
        win.ViewTabRect(3, out float vt3x0, out float vt3x1, out float vt3y0, out float vt3y1);
        win.MouseDown((vt3x0 + vt3x1) * 0.5f, (vt3y0 + vt3y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.StatusAndPaths && win.StatusRows.Count >= 4,
            "Status & Paths tab builds status/roots/warnings rows");

        // Tab 4: Dedicated Settings tab
        win.ViewTabRect(4, out float vt4x0, out float vt4x1, out float vt4y0, out float vt4y1);
        win.MouseDown((vt4x0 + vt4x1) * 0.5f, (vt4y0 + vt4y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.Settings, "switches to Settings tab");
        win.SettingsTestToastRect(out float ttx0, out float ttx1, out float tty0, out float tty1);
        win.MouseDown((ttx0 + ttx1) * 0.5f, (tty0 + tty1) * 0.5f); win.MouseUp();
        check.Expect(testToastCount == 1, "Settings Test Toast button triggers OnTestToast");

        // Separators in ModManager view: + Sep creation, collapse hiding, search revealing, rank skipping, and Inspector controls
        win.ViewTabRect(0, out float vt0x0, out float vt0x1, out float vt0y0, out float vt0y1);
        win.MouseDown((vt0x0 + vt0x1) * 0.5f, (vt0y0 + vt0y1) * 0.5f); win.MouseUp();
        win.PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
        win.MouseDown((spx0 + spx1) * 0.5f, (spy0 + spy1) * 0.5f); win.MouseUp();
        check.Expect(win.CreatingSeparator, "+ Sep enters inline separator creation bar");
        win.TextInput("Textures");
        win.SepCreateColorRect(2, out float sc2x0, out float sc2x1, out float sc2y0, out float sc2y1);
        win.MouseDown((sc2x0 + sc2x1) * 0.5f, (sc2y0 + sc2y1) * 0.5f); win.MouseUp();
        win.KeyDown(0x0D, 0); // not-an-offset: Return commits new separator
        check.Expect(!win.CreatingSeparator && sepAddedTier == 0 && sepAddedTitle == "Textures" && sepAddedColor == 2,
            "inline separator bar creates separator with selected title & color");

        var sepEntry = new WorkshopModEntry
        {
            Uid = "sep:textures",
            Tier = 0,
            Enabled = true,
            Mounted = true,
            SourceKind = 10,
            IsSeparator = true,
            SepCollapsed = true,
            SepColor = 2,
            DisplayTitle = "Textures",
        };
        var withSepMods = new List<WorkshopModEntry> { sepEntry };
        withSepMods.AddRange(snap.Mods);
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            PendingApply = snap.PendingApply,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            PriorityMode = snap.PriorityMode,
            DevPriorityMode = snap.DevPriorityMode,
            AcfFoundCount = snap.AcfFoundCount,
            ScanMs = snap.ScanMs,
            MountedOverrideMods = snap.MountedOverrideMods,
            MountedOverrideFiles = snap.MountedOverrideFiles,
            MountedDevMods = snap.MountedDevMods,
            MountedDevFiles = snap.MountedDevFiles,
            TotalConflicts = snap.TotalConflicts,
            TwoDaConflicts = snap.TwoDaConflicts,
            WatchFileCount = snap.WatchFileCount,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = withSepMods.ToArray(),
            Conflicts = snap.Conflicts,
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].IsSeparator && win.ActiveRows[0].SectionModCount == 2,
            $"collapsed separator hides section mods cleanly (rows={win.ActiveRows.Count})");

        // Dragging Inactive item onto bottom of collapsed separator resolves past its 2 hidden mods (slot 3)
        actUid = ""; actSlot = -1;
        float rowIn0Y = win.InactiveCol.Y + 0.6f * win.Em;
        win.MouseDown(win.InactiveCol.X + 20f, rowIn0Y);
        win.MouseMove(win.ActiveCol.X + 40f, win.ActiveCol.Y + 5f * win.Em);
        win.MouseUp();
        check.Expect(actUid == "ovr:tower_shields" && actSlot == 3,
            $"drag onto below collapsed separator lands after hidden mods (slot={actSlot})");

        // Dragging separator onto Inactive is a safe no-op
        toggledUid = "";
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em);
        win.MouseMove(win.InactiveCol.X + 20f, rowIn0Y);
        win.MouseUp();
        check.Expect(toggledUid == "", "dragging separator onto Inactive does not disable anything");

        // Search still reveals mods inside a collapsed separator
        win.MouseDown((sbx0 + sbx1) * 0.5f, (sby0 + sby1) * 0.5f); win.MouseUp();
        win.TextInput("Verdant");
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].Uid == "ws:1001" && win.ActiveRows[0].ActiveRank == 0,
            "search reveals matching mod inside collapsed separator");
        win.MouseDown((clx0 + clx1) * 0.5f, (cly0 + cly1) * 0.5f); win.MouseUp();

        // Double-click collapsed separator asks to expand; expanded view numbers #1, #2 skipping separator
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em, clicks: 2); win.MouseUp();
        check.Expect(sepCollapsedUid == "sep:textures" && !sepCollapsedTo, "double-click separator toggles collapsed");

        withSepMods[0] = new WorkshopModEntry
        {
            Uid = "sep:textures",
            Tier = 0,
            Enabled = true,
            Mounted = true,
            SourceKind = 10,
            IsSeparator = true,
            SepCollapsed = false,
            SepColor = 2,
            DisplayTitle = "Textures",
        };
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = withSepMods.ToArray(),
            Conflicts = snap.Conflicts,
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        check.Expect(win.ActiveRows.Count == 3 && win.ActiveRows[1].RankLabel == "#1" && win.ActiveRows[2].RankLabel == "#2",
            "expanded separator preserves #1/#2 ranks on real mods only");

        // Inspector controls for selected separator: swatch color, Disable Mods batch, Delete Sep
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em); win.MouseUp();
        win.InspSepSwatchRect(4, out float swx0, out float swx1, out float swy0, out float swy1);
        win.MouseDown((swx0 + swx1) * 0.5f, (swy0 + swy1) * 0.5f); win.MouseUp();
        win.InspButtonRect(6, out float dmx2x0, out float dmx2x1, out float dmx2y0, out float dmx2y1);
        win.MouseDown((dmx2x0 + dmx2x1) * 0.5f, (dmx2y0 + dmx2y1) * 0.5f); win.MouseUp();
        win.InspButtonRect(7, out float delx0, out float delx1, out float dely0, out float dely1);
        win.MouseDown((delx0 + delx1) * 0.5f, (dely0 + dely1) * 0.5f); win.MouseUp();
        check.Expect(sepColorSet == 4 && disabledBatch is { Length: 2 } && sepRemovedUid == "sep:textures",
            "separator Inspector color swatch, Disable Section batch, and Delete Sep work");

        // Zero-allocation steady-state Emit proof across ALL 5 views (including separators & Settings).
        var vb = new VertexBatch(body.SolidU, body.SolidV);
        WorkshopWindow.ManagerView[] views =
        {
            WorkshopWindow.ManagerView.ModManager,
            WorkshopWindow.ManagerView.AllOverlaps,
            WorkshopWindow.ManagerView.DevHotReload,
            WorkshopWindow.ManagerView.StatusAndPaths,
            WorkshopWindow.ManagerView.Settings,
        };
        foreach (WorkshopWindow.ManagerView view in views)
        {
            win.SetView(view);
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
            check.Expect(vb.VertexCount > 0, $"Emit on {view} produces vertices");
            AllocMark beforeAlloc = AllocMark.Start();
            for (int i = 0; i < 100; i++)
            {
                vb.Reset(body.SolidU, body.SolidV);
                win.Emit(vb);
            }
            long allocDelta = beforeAlloc.Delta();
            check.Expect(allocDelta == 0, $"100 consecutive Emit frames on {view} allocate nothing ({allocDelta} bytes)");
        }

        // Ctrl+F does not arm search on Settings, and works on ModManager.
        win.SetView(WorkshopWindow.ManagerView.Settings);
        win.KeyDown(0x66, 0x0040);
        check.Expect(!win.SearchFocused, "Ctrl+F does not focus search on Settings tab");
        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.KeyDown(0x66, 0x0040);
        check.Expect(win.SearchFocused, "Ctrl+F focuses search on ModManager tab");
        win.TextInput("Verdant");
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].Uid == "ws:1001", "Search text input filters rows");
        win.KeyDown(0x1B, 0); // clear search focus

        // Profile dropdown: opens menu, hovers & picks profile, 0-alloc Emit while open, Escape & outside click dismiss dropdown before modal.
        win.ProfileBtnRect(0, out float pbx0, out float pbx1, out float pby0, out float pby1);
        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open && win.Contains(win.ProfileDrop.X + 5f, win.ProfileDrop.Y + 5f),
            "clicking profile box opens ProfileDrop within modal hit-test");
        float dropRow1X = win.ProfileDrop.X + 10f;
        float dropRow1Y = win.ProfileDrop.ItemTop(1) + win.ProfileDrop.ItemH * 0.5f;
        win.MouseMove(dropRow1X, dropRow1Y);
        check.Expect(win.ProfileDrop.Hover == 1, "hovering row 1 highlights dev-bench in ProfileDrop");
        win.MouseDown(dropRow1X, dropRow1Y); win.MouseUp();
        check.Expect(!win.ProfileDrop.Open && selectedProfile == "dev-bench",
            $"clicking row 1 selects dev-bench and closes ProfileDrop (selected={selectedProfile})");

        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open, "clicking profile box re-opens ProfileDrop");
        vb.Reset(body.SolidU, body.SolidV);
        win.Emit(vb);
        check.Expect(vb.VertexCount > 0, "Emit with ProfileDrop open produces vertices");
        AllocMark dropBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long dropAllocDelta = dropBeforeAlloc.Delta();
        check.Expect(dropAllocDelta == 0, $"100 consecutive Emit frames with ProfileDrop open allocate nothing ({dropAllocDelta} bytes)");
        win.KeyDown(0x1B, 0);
        check.Expect(!win.ProfileDrop.Open && win.Open, "Escape closes ProfileDrop without closing modal");

        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open, "ProfileDrop opens again before outside-click test");
        win.MouseDown(win.X + 5f, win.Y + win.H + 30f); win.MouseUp();
        check.Expect(!win.ProfileDrop.Open && win.Open, "first outside click closes ProfileDrop without closing modal");

        // Per-file conflict pin UX: picker dropdown, Escape/0-alloc while open, Pinned chip, Inspector [x], and 2-click Reset All Pins.
        byte pinSetTier = 255;
        string pinSetBucket = "", pinSetFile = "", pinSetTarget = "";
        byte pinClearTier = 255;
        string pinClearBucket = "", pinClearFile = "";
        bool pinClearAllCalled = false;
        win.OnSetFilePin = (tier, bucket, file, target) =>
        {
            pinSetTier = tier; pinSetBucket = bucket; pinSetFile = file; pinSetTarget = target;
        };
        win.OnClearFilePin = (tier, bucket, file) =>
        {
            pinClearTier = tier; pinClearBucket = bucket; pinClearFile = file;
        };
        win.OnClearAllFilePins = () => { pinClearAllCalled = true; };

        win.SearchClearRect(out float sclX0, out float sclX1, out float sclY0, out float sclY1);
        win.MouseDown((sclX0 + sclX1) * 0.5f, (sclY0 + sclY1) * 0.5f); win.MouseUp();
        check.Expect(win.SearchText == "", "SearchClearRect clears search filter before overlap pin test");

        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        check.Expect(win.OverlapRows.Count == 2, $"AllOverlaps shows 2 conflict rows before pin test (count={win.OverlapRows.Count})");
        win.OverlapControlsRect(1, false, out float opPickX0, out float opPickX1, out _, out _, out float opCy0, out float opCy1);
        win.MouseDown((opPickX0 + opPickX1) * 0.5f, (opCy0 + opCy1) * 0.5f); win.MouseUp();
        check.Expect(win.ConflictDrop.Open
                     && win.ConflictDrop.Choices.Length == 3
                     && win.Contains(win.ConflictDrop.X + 5f, win.ConflictDrop.Y + 5f),
            $"clicking overlap picker opens ConflictDrop with 3 choices (count={win.ConflictDrop.Choices.Length})");
        vb.Reset(body.SolidU, body.SolidV);
        win.Emit(vb);
        AllocMark cdropBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long cdropAllocDelta = cdropBeforeAlloc.Delta();
        check.Expect(cdropAllocDelta == 0, $"100 consecutive Emit frames with ConflictDrop open allocate nothing ({cdropAllocDelta} bytes)");
        win.KeyDown(0x1B, 0);
        check.Expect(!win.ConflictDrop.Open && win.Open, "Escape closes ConflictDrop without closing modal");

        win.MouseDown((opPickX0 + opPickX1) * 0.5f, (opCy0 + opCy1) * 0.5f); win.MouseUp();
        float cdropRow2X = win.ConflictDrop.X + 10f;
        float cdropRow2Y = win.ConflictDrop.ItemTop(2) + win.ConflictDrop.ItemH * 0.5f;
        win.MouseMove(cdropRow2X, cdropRow2Y);
        check.Expect(win.ConflictDrop.Hover == 2, "hovering row 2 highlights second candidate in ConflictDrop");
        win.MouseDown(cdropRow2X, cdropRow2Y); win.MouseUp();
        check.Expect(!win.ConflictDrop.Open
                     && pinSetTier == 0 && pinSetBucket == "override"
                     && pinSetFile == "placeables.2da" && pinSetTarget == "ws:1002",
            $"picking ConflictDrop row 2 invokes OnSetFilePin(ws:1002) (target={pinSetTarget})");

        var pinMods = new List<WorkshopModEntry>(snap.Mods.Length);
        foreach (WorkshopModEntry pm in snap.Mods)
        {
            if (pm.IsSeparator) continue;
            uint pWins = pm.Uid == "ws:1002" ? 1u : pm.PinWins;
            uint pLoss = pm.Uid == "ws:1001" ? 1u : pm.PinLosses;
            pinMods.Add(new WorkshopModEntry
            {
                Id = pm.Id,
                SteamId = pm.SteamId,
                Uid = pm.Uid,
                Tier = pm.Tier,
                Enabled = pm.Enabled,
                Mounted = pm.Mounted,
                Source = pm.Source,
                SourceKind = pm.SourceKind,
                TitleSource = pm.TitleSource,
                HasManifest = pm.HasManifest,
                IsArchive = pm.IsArchive,
                OverrideFiles = pm.OverrideFiles,
                TotalFiles = pm.TotalFiles,
                SizeBytes = pm.SizeBytes,
                ConflictWins = pm.ConflictWins,
                ConflictLosses = pm.ConflictLosses,
                PinWins = pWins,
                PinLosses = pLoss,
                TwoDaConflictCount = pm.TwoDaConflictCount,
                TimeUpdated = pm.TimeUpdated,
                BucketsMask = pm.BucketsMask,
                DisplayTitle = pm.DisplayTitle,
                SummaryDesc = pm.SummaryDesc,
                Description = pm.Description,
                Tags = pm.Tags,
                InstallPath = pm.InstallPath,
            });
        }
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            PendingApply = true,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            TotalConflicts = 2,
            TwoDaConflicts = 1,
            ActivePinCount = 2,
            StalePinCount = 1,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = pinMods.ToArray(),
            Conflicts = new[]
            {
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = true,
                    IsPinned = true,
                    BucketLabel = "override",
                    Filename = "placeables.2da",
                    WinnerId = 1002,
                    WinnerUid = "ws:1002",
                    NaturalWinnerUid = "ws:1001",
                    PinnedTarget = "ws:1002",
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001", "ws:1002" },
                },
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = false,
                    LocalParticipates = true,
                    NaturalWinnerIsLocal = true,
                    BucketLabel = "override",
                    Filename = "gui_panel.tga",
                    WinnerId = 0,
                    WinnerUid = "",
                    WinnerIsLocal = true,
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001" },
                },
            },
            UnmatchedPins = new[]
            {
                new WorkshopUnmatchedPinEntry
                {
                    Tier = 0,
                    TargetActive = false,
                    BucketLabel = "override",
                    Filename = "old_pin.tga",
                    PinnedTarget = "ws:1003",
                },
            },
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.6f * win.Em); win.MouseUp();
        string badge0 = win.ActiveRows.Count > 0 ? win.ActiveRows[0].PinBadge : "";
        string badge1 = win.ActiveRows.Count > 1 ? win.ActiveRows[1].PinBadge : "";
        check.Expect(win.SelectedUid == "ws:1001" && win.ActiveRows.Count >= 2 && badge0 == "PIN:-1" && badge1 == "PIN:+1",
            $"ModManager rows show pin badges PIN:-1 and PIN:+1 ({badge0}, {badge1})");
        AllocMark modPinBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long modPinAllocDelta = modPinBeforeAlloc.Delta();
        check.Expect(modPinAllocDelta == 0, $"100 Emit frames on ModManager with pin badges/pickers allocate nothing ({modPinAllocDelta} bytes)");

        win.InspOverlapControlsRect(0, true, out _, out _, out float inspRx0, out float inspRx1, out float inspRy0, out float inspRy1);
        if (inspRy1 > win.InspectorCol.Y + win.InspectorCol.H)
            win.InspectorCol.ScrollBy(inspRy1 - (win.InspectorCol.Y + win.InspectorCol.H) + win.Em);
        win.InspOverlapControlsRect(0, true, out _, out _, out inspRx0, out inspRx1, out inspRy0, out inspRy1);
        win.MouseDown((inspRx0 + inspRx1) * 0.5f, (inspRy0 + inspRy1) * 0.5f); win.MouseUp();
        check.Expect(pinClearTier == 0 && pinClearBucket == "override" && pinClearFile == "placeables.2da",
            $"Inspector overlap [x] button invokes OnClearFilePin (file={pinClearFile})");

        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        AllocMark ovPinBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long ovPinAllocDelta = ovPinBeforeAlloc.Delta();
        check.Expect(ovPinAllocDelta == 0, $"100 Emit frames on AllOverlaps with Pinned banner/rows allocate nothing ({ovPinAllocDelta} bytes)");

        win.OverlapFilterRect(4, out float pfX0, out float pfX1, out float pfY0, out float pfY1);
        win.MouseDown((pfX0 + pfX1) * 0.5f, (pfY0 + pfY1) * 0.5f); win.MouseUp();
        check.Expect(win.OverlapFilter == 4
                     && win.OverlapRows.Count == 2
                     && win.OverlapRows[0].StatusPill == "PINNED"
                     && win.OverlapRows[1].StatusPill == "STALE PIN",
            $"Pinned chip filters to active + stale/idle pins (count={win.OverlapRows.Count})");

        pinClearFile = "";
        win.OverlapControlsRect(0, true, out _, out _, out float ovR0x0, out float ovR0x1, out float ovR0y0, out float ovR0y1);
        win.MouseDown((ovR0x0 + ovR0x1) * 0.5f, (ovR0y0 + ovR0y1) * 0.5f); win.MouseUp();
        check.Expect(pinClearFile == "placeables.2da", $"AllOverlaps row Reset button invokes OnClearFilePin (file={pinClearFile})");

        win.PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
        win.MouseDown((brx0 + brx1) * 0.5f, (bry0 + bry1) * 0.5f); win.MouseUp();
        check.Expect(!pinClearAllCalled, "first click on Reset All Pins arms confirmation without clearing");
        win.MouseDown((brx0 + brx1) * 0.5f, (bry0 + bry1) * 0.5f); win.MouseUp();
        check.Expect(pinClearAllCalled, "second click on Confirm Clear invokes OnClearAllFilePins");

        // Click outside modal closes it.
        check.Expect(win.MouseDown(win.X + 5f, win.Y + win.H + 30f) && !win.Open, "click-off closes modal");
        win.MouseUp();

        // Regression checks for Metadata default, 0-updated HTTP 200, narrow/3x HudToast, hovered MenuModsIcon 0-alloc,
        // Settings padded-path 0-alloc & disabled row rejection, +Sep header gap swallow, Inspector negative-rel guard, and runes.
        check.Expect(!WorkshopKnobs.Metadata.Default, "workshop.metadata defaults to false");

        WorkshopSteamApi.FetchBatches(
            new ulong[] { 1001 },
            static _ => "{}"u8.ToArray(),
            static _ => 0,
            log,
            out string zeroMsg);
        WorkshopSteamApi.FetchBatches(
            new ulong[] { 1001 },
            static _ => null,
            static _ => 0,
            log,
            out string failMsg);
        check.Expect(zeroMsg == "No Workshop metadata returned by Steam",
            $"0-updated HTTP 200 is not reported as network failure ({zeroMsg})");
        check.Expect(failMsg == "Steam Web API request failed or offline",
            $"null HTTP response reports offline/failure ({failMsg})");

        Func<long> savedToastClock = HudToast.Clock;
        long narrowToastTick = System.Diagnostics.Stopwatch.GetTimestamp();
        try
        {
            HudToast.Clock = () => narrowToastTick;
            HudToast.Clear();
            HudToast.Push("Very Long Narrow Coalesced Toast Title", "Testing narrow 640x720 at 3x scale", ToastKind.Info);
            HudToast.Push("Very Long Narrow Coalesced Toast Title", "Testing narrow 640x720 at 3x scale", ToastKind.Info);
            narrowToastTick += System.Diagnostics.Stopwatch.Frequency / 2;
            vb.Reset(body.SolidU, body.SolidV);
            HudToast.Emit(vb, body, small, 640f, 720f, 3f);
            HudToast.HoverAt(600f, 650f);
            vb.Reset(body.SolidU, body.SolidV);
            HudToast.Emit(vb, body, small, 640f, 720f, 3f);
            ReadOnlySpan<float> nv = vb.AsSpan();
            float nMinX = float.PositiveInfinity, nMaxX = float.NegativeInfinity;
            float nMinY = float.PositiveInfinity, nMaxY = float.NegativeInfinity;
            for (int i = 0; i < nv.Length; i += VertexBatch.Floats)
            {
                float vx = nv[i], vy = nv[i + 1];
                if (vx < nMinX) nMinX = vx;
                if (vx > nMaxX) nMaxX = vx;
                if (vy < nMinY) nMinY = vy;
                if (vy > nMaxY) nMaxY = vy;
            }
            check.Expect(vb.VertexCount > 0 && nMinX >= 0f && nMaxX <= 640f && nMinY >= 0f && nMaxY <= 720f,
                $"HudToast.Emit clamps hovered coalesced badge inside 640x720 3x (x=[{nMinX:F1},{nMaxX:F1}], y=[{nMinY:F1},{nMaxY:F1}])");
        }
        finally
        {
            HudToast.Clock = savedToastClock;
            HudToast.Clear();
        }

        int abortPostCalls = 0;
        var offlineIds = new ulong[200];
        for (int i = 0; i < offlineIds.Length; i++) offlineIds[i] = (ulong)(2000 + i);
        int offlineUpdated = WorkshopSteamApi.FetchBatches(
            offlineIds,
            _ => { abortPostCalls++; return null; },
            static _ => 0,
            null,
            out _);
        check.Expect(abortPostCalls == 2 && offlineUpdated == 0,
            $"FetchBatches aborts early after 2 consecutive failures (calls={abortPostCalls})");

        var hoveredIcon = new MenuModsIcon { Hovered = true };
        var iconGlyph = new Glyph { W = 24, H = 24, U0 = 0f, V0 = 0f, U1 = 1f, V1 = 1f };
        hoveredIcon.PlaceBeside(100f, 40f, 24f, 24f, 1f, iconGlyph);
        var hoveredTip = new Tooltip();
        for (int i = 0; i < 3; i++)
        {
            hoveredIcon.Tick(0.05f);
            vb.Reset(body.SolidU, body.SolidV);
            hoveredIcon.Emit(vb, iconGlyph, iconGlyph, small, 1280f, 800f, true, "Mod Manager", hoveredTip, UiChrome.FlatOnly);
        }
        AllocMark iconBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            hoveredIcon.Emit(vb, iconGlyph, iconGlyph, small, 1280f, 800f, true, "Mod Manager", hoveredTip, UiChrome.FlatOnly);
        }
        long iconAllocDelta = iconBeforeAlloc.Delta();
        check.Expect(iconAllocDelta == 0, $"100 hovered MenuModsIcon.Emit frames allocate nothing ({iconAllocDelta} bytes)");

        bool origWsEnabled = WorkshopKnobs.UiEnabled();
        bool origWsRec = WorkshopKnobs.Recursive.V;
        Action? prevRecChanged = WorkshopKnobs.Recursive.Changed;
        Action? prevEnChanged = WorkshopKnobs.Enabled.Changed;
        try
        {
            WorkshopKnobs.Recursive.Changed = null;
            WorkshopKnobs.Enabled.Changed = null;
            win.OpenAt(1280, 800, 18f, body, small);
            win.MouseUp();
            check.Expect(win.Open && !win.Dragging, "OpenAt opens cleanly");
            win.SetView(WorkshopWindow.ManagerView.Settings);
            win.FullCol.Offset = win.FullCol.MaxOffset;
            win.SettingsPathInputRect(out float spix0, out float spix1, out float spiy0, out float spiy1);
            check.Expect(spiy0 >= win.FullCol.Y && spiy1 <= win.FullCol.Y + win.FullCol.H,
                "Settings PathEditor input is inside FullCol after scrolling to bottom");
            win.MouseDown((spix0 + spix1) * 0.5f, (spiy0 + spiy1) * 0.5f); win.MouseUp();
            check.Expect(win.Open && win.TextEditing, "clicking Settings PathEditor focuses text input without closing");
            win.TextInput("  /tmp/steam  ");
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
            check.Expect(vb.VertexCount > 0, "Settings tab Emit produces vertices");
            AllocMark padBeforeAlloc = AllocMark.Start();
            for (int i = 0; i < 100; i++)
            {
                vb.Reset(body.SolidU, body.SolidV);
                win.Emit(vb);
            }
            long padAllocDelta = padBeforeAlloc.Delta();
            check.Expect(padAllocDelta == 0, $"Settings tab with padded path allocates nothing ({padAllocDelta} bytes)");

            WorkshopKnobs.Recursive.Set(true);
            WorkshopKnobs.Enabled.Set(false);
            win.Relayout();
            win.FullCol.Offset = 0f;
            win.SettingsRowToggleRect(2, out float r2x0, out float r2x1, out float r2y0, out float r2y1);
            check.Expect(win.Open && r2y0 >= win.FullCol.Y && r2y1 <= win.FullCol.Y + win.FullCol.H,
                "Settings row 2 toggle is inside FullCol when scrolled to top");
            win.MouseDown((r2x0 + r2x1) * 0.5f, (r2y0 + r2y1) * 0.5f); win.MouseUp();
            check.Expect(win.Open && WorkshopKnobs.Recursive.V, "clicking gated setting row while manager off is rejected");

            // Off-default dot reset: gated row's dot is inert while manager is off; master row's dot resets it on;
            // live row's dot shows reset tooltip and resets that row alone.
            WorkshopKnobs.Recursive.Set(false);
            win.Relayout();
            win.SettingsDotRect(2, out float d2x0, out float d2x1, out float d2y0, out float d2y1);
            win.MouseDown((d2x0 + d2x1) * 0.5f, (d2y0 + d2y1) * 0.5f); win.MouseUp();
            check.Expect(!WorkshopKnobs.Recursive.V, "clicking off-default dot on gated Workshop setting does nothing");

            win.SettingsDotRect(1, out float d1x0, out float d1x1, out float d1y0, out float d1y1);
            win.MouseDown((d1x0 + d1x1) * 0.5f, (d1y0 + d1y1) * 0.5f); win.MouseUp();
            check.Expect(WorkshopKnobs.Enabled.V && !WorkshopKnobs.Recursive.V,
                "clicking off-default dot on Workshop master resets only master to default on");

            win.SettingsDotRect(2, out d2x0, out d2x1, out d2y0, out d2y1);
            win.MouseMove((d2x0 + d2x1) * 0.5f, (d2y0 + d2y1) * 0.5f);
            check.Expect(win.Tip.Hovering && win.Tip.Text == "Reset to default (on)",
                $"hovering Workshop off-default dot shows reset tooltip ({win.Tip.Text})");
            win.MouseDown((d2x0 + d2x1) * 0.5f, (d2y0 + d2y1) * 0.5f); win.MouseUp();
            check.Expect(WorkshopKnobs.Recursive.V && WorkshopKnobs.Recursive.IsDefault,
                "clicking Workshop off-default dot resets setting to default");
        }
        finally
        {
            WorkshopKnobs.Recursive.Set(origWsRec);
            WorkshopKnobs.Enabled.Set(origWsEnabled);
            WorkshopKnobs.Recursive.Changed = prevRecChanged;
            WorkshopKnobs.Enabled.Changed = prevEnChanged;
        }

        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.Relayout();
        int prevSetAllCalls = setAllCalls;
        win.PaneAddSepRect(out float asx2, out float asx3, out float asy2, out float asy3);
        win.MouseDown((asx2 + asx3) * 0.5f, (asy2 + asy3) * 0.5f); win.MouseUp();
        check.Expect(win.CreatingSeparator, "+ Sep enters separator creation before gap-click check");
        win.SepCreateInputRect(out _, out float scix1, out float sciy0, out float sciy1);
        win.MouseDown(scix1 + 2f, (sciy0 + sciy1) * 0.5f); win.MouseUp();
        check.Expect(!win.CreatingSeparator && setAllCalls == prevSetAllCalls,
            "clicking gap in Active pane header dismisses + Sep without re-opening or Disable All");

        win.InspectorCol.Offset = win.InspectorCol.MaxOffset;
        float negOvY = win.InspectorOverlapRowTopScreenY(0) - 4f;
        check.Expect(win.SelectedUid == "ws:1001" && negOvY >= win.InspectorCol.Y && negOvY < win.InspectorCol.Y + win.InspectorCol.H,
            "Inspector negative-rel gap above Overlaps[0] is within column bounds");
        win.MouseDown(win.InspectorCol.X + 20f, negOvY); win.MouseUp();
        check.Expect(win.SelectedUid == "ws:1001" && !win.ConflictDrop.Open,
            "clicking negative-rel gap above Inspector Overlaps[0] does not hit row 0");

        check.Expect(WorkshopWindow.TrimLastRune("a\U0001F600") == "a" && WorkshopWindow.TrimLastRune("\U0001F600") == "",
            "TrimLastRune removes full surrogate pair cleanly");
        string sanitizedFit = WorkshopWindow.SanitizeSingleLinePaste("  /tmp/\r\nfoo\t\U0001F600  ", 10);
        string sanitizedClip = WorkshopWindow.SanitizeSingleLinePaste("  /tmp/\r\nfoo\t\U0001F600  ", 9);
        check.Expect(sanitizedFit == "/tmp/foo\U0001F600" && sanitizedClip == "/tmp/foo",
            $"SanitizeSingleLinePaste strips control chars and preserves surrogate pairs (fit='{sanitizedFit}', clip='{sanitizedClip}')");

        // Regression checks: icon viewport clamp, dropdown wheel/rename/drag/scroll & stale local pin.
        var clampedIcon = new MenuModsIcon();
        clampedIcon.PlaceBeside(1200f, 40f, 64f, 64f, 1f, iconGlyph, 1280f);
        check.Expect(clampedIcon.X + clampedIcon.W <= 1280f && clampedIcon.X == 1280f - iconGlyph.W,
            $"MenuModsIcon.PlaceBeside clamps X within viewport ({clampedIcon.X} + {clampedIcon.W} <= 1280)");

        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.InspectorCol.Offset = 0f;
        win.InspButtonRect(5, out float irnx0, out float irnx1, out float irny0, out float irny1);
        win.MouseDown((irnx0 + irnx1) * 0.5f, (irny0 + irny1) * 0.5f); win.MouseUp();
        float metaBeforeCancel = win.SelectedInspector.Overlaps.Length > 0 ? win.InspectorOverlapRowTopScreenY(0) : 0f;
        win.ProfileBtnRect(0, out float wPbx0, out float wPbx1, out float wPby0, out float wPby1);
        win.MouseDown((wPbx0 + wPbx1) * 0.5f, (wPby0 + wPby1) * 0.5f); win.MouseUp();
        float metaAfterCancel = win.SelectedInspector.Overlaps.Length > 0 ? win.InspectorOverlapRowTopScreenY(0) : 0f;
        check.Expect(!win.Renaming && win.ProfileDrop.Open && metaAfterCancel < metaBeforeCancel,
            "opening ProfileDrop clears _renaming and collapses rename row gap");
        check.Expect(win.MouseWheel(1), "MouseWheel consumes wheel when short ProfileDrop is open");
        win.TextInput("ignored_while_drop");
        win.KeyDown(0x1B, 0);
        check.Expect(!win.Renaming, "TextInput while ProfileDrop open does not revive or mutate rename");

        win.ActiveCol.Offset = 0f;
        float dragStartY = win.ActiveCol.Y + 1.0f * win.Em;
        win.MouseDown(win.ActiveCol.X + 40f, dragStartY);
        win.MouseMove(win.ActiveCol.X + 40f, dragStartY + 3f * win.Em);
        check.Expect(win.Dragging, "drag active before Escape cancel test");
        win.KeyDown(0x1B, 0);
        win.MouseUp();
        check.Expect(!win.Dragging && win.Open, "Escape while Dragging cancels drag without closing modal");

        win.InspectorCol.Offset = win.InspectorCol.MaxOffset;
        float scrolledRow1Y = win.ActiveCol.Y + 2.95f * win.Em + 1.0f * win.Em;
        win.MouseDown(win.ActiveCol.X + 40f, scrolledRow1Y); win.MouseUp();
        check.Expect(win.SelectedUid == "ws:1002" && win.InspectorCol.Offset == 0f,
            $"selecting another mod resets InspectorCol.Offset to 0 (got {win.InspectorCol.Offset})");
        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        win.FullCol.Offset = MathF.Min(win.FullCol.MaxOffset, 40f);
        win.SetView(WorkshopWindow.ManagerView.Settings);
        check.Expect(win.FullCol.Offset == 0f, $"SetView resets FullCol.Offset to 0 (got {win.FullCol.Offset})");

        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Mods = snap.Mods,
            UnmatchedPins = new[]
            {
                new WorkshopUnmatchedPinEntry
                {
                    Tier = 0,
                    TargetActive = false,
                    BucketLabel = "override",
                    Filename = "stale_local.tga",
                    PinnedTarget = WorkshopConflictEntry.LocalPinTarget,
                },
            },
        };
        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        win.Relayout();
        win.OverlapControlsRect(0, true, out float stPickX0, out float stPickX1, out _, out _, out float stCy0, out float stCy1);
        win.MouseDown((stPickX0 + stPickX1) * 0.5f, (stCy0 + stCy1) * 0.5f); win.MouseUp();
        check.Expect(win.ConflictDrop.Open
                     && win.ConflictDrop.Choices.Length >= 2
                     && Array.IndexOf(win.ConflictDrop.Choices, "override/ (local root) (missing/inactive)") >= 0,
            "stale local unmatched pin displays missing/inactive label in ConflictDrop");
        check.Expect(win.MouseWheel(1), "MouseWheel consumes wheel when short ConflictDrop is open");
        win.KeyDown(0x1B, 0);
        win.Close();

        // SettingsTab knob parity: every non-button User/Advanced knob in WorkshopKnobs is mapped in SettingsTab.
        foreach (Knob k in WorkshopKnobs.G.Knobs)
        {
            if (k is KnobButton || k.Tier is not (Tier.User or Tier.Advanced)) continue;
            bool mapped = false;
            for (int r = 0; r < WorkshopWindow.SettingsRowCount; r++)
            {
                if (ReferenceEquals(WorkshopWindow.SettingsKnob(r), k)) { mapped = true; break; }
            }
            check.Expect(mapped, $"SettingsTab maps WorkshopKnobs.{k.Name}");
        }

        // Regression checks for #22 (narrow drag ghost), #24 (collapsed separator/search stepping),
        // #48 (search split & JumpToMod unfilter/expand), #20 (/mods disabled stand-down), and #7 (grass motion fallback).
        int stepTargetCalled = -1;
        bool stepSepCollapsed = true;
        var stepMods = new WorkshopModEntry[]
        {
            new() { Id = 2000, Uid = "ws:2000", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "Zero Match" },
            new() { Id = 0, Uid = "sep:group", Tier = 0, Enabled = true, IsSeparator = true, SepCollapsed = true, DisplayTitle = "Group Match" },
            new() { Id = 2001, Uid = "ws:2001", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "Alpha Match" },
            new() { Id = 2002, Uid = "ws:2002", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "Beta Match" },
            new() { Id = 2003, Uid = "ovr:2003", Tier = 0, Enabled = false, Source = 0, SourceKind = 3, DisplayTitle = "Gamma Local" },
        };
        WorkshopSnapshotData BuildStepSnap()
        {
            stepMods[1] = new WorkshopModEntry { Id = 0, Uid = "sep:group", Tier = 0, Enabled = true, IsSeparator = true, SepCollapsed = stepSepCollapsed, DisplayTitle = "Group Match" };
            return new WorkshopSnapshotData
            {
                EnabledBoot = true,
                ActiveProfile = "default",
                Profiles = new[] { "default" },
                Mods = stepMods,
                Conflicts = Array.Empty<WorkshopConflictEntry>(),
            };
        }
        var regWin = new WorkshopWindow
        {
            SnapshotProvider = BuildStepSnap,
            OnActivateModUidAt = (_, _, idx) => stepTargetCalled = idx,
            OnSetSeparatorCollapsed = (_, _, col) => stepSepCollapsed = col,
        };
        regWin.OpenAt(320f, 240f, 14f, body, small);
        regWin.ActiveCol.Offset = 0f;
        regWin.MouseDown(regWin.InactiveCol.X + 20f, regWin.InactiveCol.Y + 0.5f * regWin.Em);
        regWin.MouseMove(regWin.InactiveCol.X + 20f, regWin.InactiveCol.Y + 3.0f * regWin.Em);
        vb.Reset(body.SolidU, body.SolidV);
        regWin.Emit(vb);
        check.Expect(regWin.Dragging && vb.VertexCount > 0, "narrow 320x240 drag ghost Emit succeeds without throwing");
        regWin.MouseUp();
        regWin.Close();

        regWin.OpenAt(1280f, 720f, 18f, body, small);
        regWin.SetView(WorkshopWindow.ManagerView.ModManager);
        regWin.MouseDown(regWin.ActiveCol.X + 20f, regWin.ActiveCol.Y + 3.5f * regWin.Em); regWin.MouseUp();
        regWin.InlineActiveBtnRect(1, 1, out float dvx0, out float dvx1, out float dvy0, out float dvy1);
        regWin.MouseDown((dvx0 + dvx1) * 0.5f, (dvy0 + dvy1) * 0.5f); regWin.MouseUp();
        check.Expect(stepTargetCalled == -1, "collapsed separator at bottom of Active cannot step down into its own section");

        regWin.SearchBoxRect(out float regSx0, out float regSx1, out float regSy0, out float regSy1);
        regWin.MouseDown((regSx0 + regSx1) * 0.5f, (regSy0 + regSy1) * 0.5f); regWin.MouseUp();
        regWin.TextInput("Match");
        check.Expect(regWin.ActiveRows.Count == 4 && regWin.SearchText == "Match",
            $"searching reveals matching mods inside collapsed section (rows={regWin.ActiveRows.Count})");
        regWin.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        check.Expect(regWin.SearchText == "", "AllOverlaps uses separate _overlapSearch from ModManager");
        regWin.SearchBoxRect(out float ovSx0, out float ovSx1, out float ovSy0, out float ovSy1);
        regWin.MouseDown((ovSx0 + ovSx1) * 0.5f, (ovSy0 + ovSy1) * 0.5f); regWin.MouseUp();
        regWin.TextInput("conflict_only");
        regWin.SetView(WorkshopWindow.ManagerView.ModManager);
        check.Expect(regWin.SearchText == "Match", "ModManager preserves _modSearch across AllOverlaps visit");

        regWin.MouseDown(regWin.ActiveCol.X + 20f, regWin.ActiveCol.Y + 0.5f * regWin.Em); regWin.MouseUp();
        regWin.InlineActiveBtnRect(0, 1, out float svx0, out float svx1, out float svy0, out float svy1);
        regWin.MouseDown((svx0 + svx1) * 0.5f, (svy0 + svy1) * 0.5f); regWin.MouseUp();
        check.Expect(stepTargetCalled == 1, $"stepping match moves to adjacent visible slot instead of skipping section (slot={stepTargetCalled})");

        regWin.SearchClearRect(out float sclx0, out float sclx1, out float scly0, out float scly1);
        regWin.MouseDown((sclx0 + sclx1) * 0.5f, (scly0 + scly1) * 0.5f); regWin.MouseUp();
        regWin.TextInput("Alpha");
        regWin.SourceFilterRect(2, out float sf2x0, out float sf2x1, out float sf2y0, out float sf2y1);
        regWin.MouseDown((sf2x0 + sf2x1) * 0.5f, (sf2y0 + sf2y1) * 0.5f); regWin.MouseUp();
        regWin.JumpToMod(0, "ws:2002");
        check.Expect(regWin.SelectedUid == "ws:2002" && regWin.SourceFilter == 0 && !stepSepCollapsed && regWin.SearchText == "",
            "JumpToMod clears blocking filter/search, expands collapsed parent separator, and selects target mod");

        // Regression: filtered ^/v button parity when RawActiveSlot > 0 at top of filtered list.
        stepTargetCalled = -1;
        stepSepCollapsed = false;
        regWin.Relayout();
        regWin.SearchBoxRect(out float fSx0, out float fSx1, out float fSy0, out float fSy1);
        regWin.MouseDown((fSx0 + fSx1) * 0.5f, (fSy0 + fSy1) * 0.5f); regWin.MouseUp();
        regWin.TextInput("Beta");
        check.Expect(regWin.ActiveRows.Count == 1
                     && regWin.ActiveRows[0].Uid == "ws:2002"
                     && regWin.ActiveRows[0].RawActiveSlot > 0
                     && !regWin.ActiveRows[0].CanStepUp
                     && !regWin.ActiveRows[0].CanStepDn
                     && !regWin.SelectedInspector.CanStepUp
                     && !regWin.SelectedInspector.CanStepDn,
            "filtered single active mod disables ^/v and Inspector Up/Dn despite RawActiveSlot > 0");
        regWin.InlineActiveBtnRect(0, 0, out float fupx0, out float fupx1, out float fupy0, out float fupy1);
        regWin.MouseDown((fupx0 + fupx1) * 0.5f, (fupy0 + fupy1) * 0.5f); regWin.MouseUp();
        check.Expect(stepTargetCalled == -1, "filtered top active row ^ click is a no-op matching !CanStepUp");
        regWin.SearchClearRect(out float fscl0, out float fscl1, out float fscly0, out float fscly1);
        regWin.MouseDown((fscl0 + fscl1) * 0.5f, (fscly0 + fscly1) * 0.5f); regWin.MouseUp();

        // Regression: truncated conflicts + 0-overlap selected mod allocates 0 bytes in Emit.
        WorkshopSnapshotData truncSnap = new()
        {
            EnabledBoot = true,
            ActiveProfile = "default",
            Profiles = new[] { "default" },
            TotalConflicts = 500,
            Mods = new[]
            {
                new WorkshopModEntry { Id = 3000, Uid = "ws:3000", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "No Overlap Mod" },
                new WorkshopModEntry { Id = 3001, Uid = "ws:3001", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "Other Winner" },
                new WorkshopModEntry { Id = 3002, Uid = "ws:3002", Tier = 0, Enabled = true, Source = 0, SourceKind = 0, DisplayTitle = "Other Loser" },
            },
            Conflicts = new[]
            {
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    BucketLabel = "override",
                    Filename = "other.tga",
                    WinnerUid = "ws:3001",
                    NaturalWinnerUid = "ws:3001",
                    ShadowedUids = new[] { "ws:3002" },
                },
            },
        };
        var truncWin = new WorkshopWindow { SnapshotProvider = () => truncSnap };
        truncWin.OpenAt(1280f, 720f, 18f, body, small);
        truncWin.MouseUp();
        truncWin.SetView(WorkshopWindow.ManagerView.ModManager);
        vb.Reset(body.SolidU, body.SolidV);
        truncWin.Emit(vb);
        AllocMark truncBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            truncWin.Emit(vb);
        }
        long truncAlloc = truncBeforeAlloc.Delta();
        check.Expect(truncWin.SelectedUid == "ws:3000" && truncWin.SelectedInspector.Overlaps.Length == 0 && truncAlloc == 0,
            $"truncated conflicts with 0 mod overlaps allocate 0 bytes in Emit ({truncAlloc} bytes)");
        truncWin.Close();

        // Regression: ADR-0062 Red state when HttpsAvailable == false, and boot-off Live-vs-Restart gating.
        WorkshopSnapshotData gatingSnap = new()
        {
            EnabledBoot = false,
            ActiveProfile = "default",
            Profiles = new[] { "default" },
            Mods = Array.Empty<WorkshopModEntry>(),
        };
        WorkshopKnobs.Enabled.V = true;
        WorkshopKnobs.Recursive.V = true;
        WorkshopKnobs.Metadata.V = false;
        WorkshopSteamApi.TestHttpsAvailableOverride = false;
        var gateWin = new WorkshopWindow { SnapshotProvider = () => gatingSnap };
        gateWin.OpenAt(1280f, 800f, 18f, body, small);
        gateWin.MouseUp();
        gateWin.SetView(WorkshopWindow.ManagerView.Settings);
        gateWin.Relayout();
        gateWin.SettingsRowStatusForCheck(9, out byte metaTone, out bool metaEd, out string? metaNote);
        gateWin.SettingsRowStatusForCheck(2, out byte recTone, out bool recEd, out string? recNote);
        gateWin.SettingsRowStatusForCheck(10, out byte pathTone, out bool pathEd, out string? pathNote);
        check.Expect(metaTone == 2 && !metaEd && !string.IsNullOrEmpty(metaNote),
            $"Metadata row turns Red (tone={metaTone}, ed={metaEd}) when HTTPS TLS is unavailable");
        check.Expect(recTone == 1 && !recEd && !string.IsNullOrEmpty(recNote) && pathTone == 0 && pathEd && pathNote == null,
            $"boot-off Settings disables Live RowRecursive (tone={recTone}, ed={recEd}) while keeping Restart RowPath editable (tone={pathTone}, ed={pathEd})");
        gateWin.FullCol.Offset = gateWin.FullCol.MaxOffset;
        gateWin.SettingsRowToggleRect(9, out float m9x0, out float m9x1, out float m9y0, out float m9y1);
        gateWin.MouseDown((m9x0 + m9x1) * 0.5f, (m9y0 + m9y1) * 0.5f); gateWin.MouseUp();
        gateWin.FullCol.Offset = 0f;
        gateWin.SettingsRowToggleRect(2, out float b2x0, out float b2x1, out float b2y0, out float b2y1);
        gateWin.MouseDown((b2x0 + b2x1) * 0.5f, (b2y0 + b2y1) * 0.5f); gateWin.MouseUp();
        check.Expect(!WorkshopKnobs.Metadata.V && WorkshopKnobs.Recursive.V,
            "Red Metadata row and boot-off Grey Recursive row reject clicks");
        vb.Reset(body.SolidU, body.SolidV);
        gateWin.Emit(vb);
        AllocMark gateBeforeAlloc = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            gateWin.Emit(vb);
        }
        long gateAlloc = gateBeforeAlloc.Delta();
        check.Expect(gateAlloc == 0, $"Settings Emit with Red/Grey ADR-0062 notes allocates 0 bytes ({gateAlloc} bytes)");
        gateWin.Close();

        regWin.Close();
        }
        finally
        {
            WorkshopSteamApi.TestHttpsAvailableOverride = savedHttpsOverride;
            WorkshopKnobs.Enabled.V = origUiEnabled;
            WorkshopKnobs.Recursive.V = origUiRec;
            WorkshopKnobs.Priority.V = origUiPrio;
            WorkshopKnobs.DevPriority.V = origUiDevPrio;
            WorkshopKnobs.DevWatch.V = origUiDevWatch;
            WorkshopKnobs.DevReloadToast.V = origUiDevToast;
            WorkshopKnobs.Metadata.V = origUiMeta;
            WorkshopKnobs.RestorePathForCheck(origUiPath);
            WorkshopKnobs.Scale.V = origUiScale;
            WorkshopKnobs.Opacity.V = origUiOpacity;
            WorkshopKnobs.Enabled.Changed = savedEnChanged;
            WorkshopKnobs.Recursive.Changed = savedRecChanged;
            WorkshopKnobs.Priority.Changed = savedPrioChanged;
            WorkshopKnobs.DevPriority.Changed = savedDevPrioChanged;
            WorkshopKnobs.DevWatch.Changed = savedDevWatchChanged;
            WorkshopKnobs.Metadata.Changed = savedMetaChanged;
        }

        check.Expect(HandleModsCommand("dev off", enabledBoot: false) == "Mods: Mod Manager is disabled"
                  && HandleModsCommand("profile default", enabledBoot: false) == "Mods: Mod Manager is disabled",
            "/mods mutating subcommands stand down cleanly when manager is disabled");

        // userpatch.ini archive (SourceKind = 11) badges as PATCH, filters under HAK, and displays userpatch.ini in Inspector.
        var upSnap = new WorkshopSnapshotData
        {
            EnabledBoot = true,
            BootScanned = true,
            ActiveProfile = "default",
            Profiles = new[] { "default" },
            Roots = new[] { "/nwn/userpatch.ini" },
            Mods = new[]
            {
                new WorkshopModEntry
                {
                    Id = 9001,
                    Uid = "patch:ctp_override.hak",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 1,
                    SourceKind = 11,
                    TitleSource = 1,
                    IsArchive = true,
                    OverrideFiles = 42,
                    TotalFiles = 42,
                    SizeBytes = 1024 * 64,
                    DisplayTitle = "ctp_override.hak",
                    SummaryDesc = "archive (42 entries)",
                    Description = "Mounted via userpatch.ini (PatchFile000)",
                    Tags = "userpatch, archive",
                    InstallPath = "/nwn/patch/ctp_override.hak",
                },
                new WorkshopModEntry
                {
                    Id = 9002,
                    SteamId = 9002,
                    Uid = "ws:9002",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 0,
                    SourceKind = 0,
                    TitleSource = 2,
                    OverrideFiles = 5,
                    TotalFiles = 5,
                    DisplayTitle = "Other Workshop Mod",
                    SummaryDesc = "override",
                    InstallPath = "/steam/9002",
                },
            },
        };
        var upWin = new WorkshopWindow { SnapshotProvider = () => upSnap };
        upWin.OpenAt(1280, 800, 18f, body, small);
        check.Expect(upWin.ActiveRows.Count == 2 && upWin.ActiveRows[0].SourceBadge == "PATCH",
            "userpatch.ini archive displays PATCH badge in Active list");
        check.Expect(upWin.SelectedInspector.KindBadge == "PATCH"
                  && upWin.SelectedInspector.MetaRows.Length > 0
                  && upWin.SelectedInspector.MetaRows[0].Val.StartsWith("userpatch.ini", StringComparison.Ordinal),
            "userpatch.ini archive inspector shows userpatch.ini source");
        upWin.SourceFilterRect(5, out float hfx0, out float hfx1, out float hfy0, out float hfy1); // HAK filter
        upWin.MouseDown((hfx0 + hfx1) * 0.5f, (hfy0 + hfy1) * 0.5f); upWin.MouseUp();
        check.Expect(upWin.ActiveRows.Count == 1 && upWin.ActiveRows[0].Uid == "patch:ctp_override.hak",
            "HAK source filter matches userpatch.ini archives");

        // Focus lost mid-gesture: a header move stops with no save, a row drag is dropped and does not resume on the
        // next motion, and the search field closes.
        int focusMoves = 0;
        upWin.OnMoved = (_, _) => focusMoves++;
        upWin.SetView(WorkshopWindow.ManagerView.ModManager);
        float hdrX = upWin.X + 0.5f * upWin.Em, hdrY = upWin.Y + 0.5f * upWin.Em;
        upWin.MouseDown(hdrX, hdrY);
        upWin.MouseMove(hdrX + 40f, hdrY + 30f);
        bool focusWasPlacing = upWin.Moving && upWin.Placing;
        upWin.FocusLost();
        upWin.MouseUp();
        check.Expect(focusWasPlacing && !upWin.Moving && !upWin.Placing && focusMoves == 0,
            $"focus lost ends a header move without saving it (was placing={focusWasPlacing}, saves={focusMoves})");
        float rowX = upWin.ActiveCol.X + 40f, rowY = upWin.ActiveCol.Y + 0.6f * upWin.Em;
        upWin.MouseDown(rowX, rowY);
        upWin.MouseMove(rowX, rowY + 3f * upWin.Em);
        bool focusWasDragging = upWin.Dragging;
        upWin.FocusLost();
        upWin.MouseMove(rowX, rowY + 4f * upWin.Em);
        check.Expect(focusWasDragging && !upWin.Dragging,
            $"focus lost drops a row drag and the next motion does not resume it (was dragging={focusWasDragging})");
        upWin.MouseUp();
        upWin.KeyDown(0x66, 0x0040);
        bool focusWasSearching = upWin.SearchFocused;
        upWin.FocusLost();
        check.Expect(focusWasSearching && !upWin.SearchFocused && !upWin.TextEditing,
            $"focus lost closes the search field (was focused={focusWasSearching})");
        upWin.Close();
        WorkshopMoveApprovedExamples.SelfCheck(log, body, small);

        // PLT palette live hot-reload slot matching (default + custom names, case-insensitive, all-slots flag).
        var palSet = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "PAL_SKIN01", "pal_tattoo01", "gui_panel" };
        int palMask = PltPalettes.MatchingSlotsMask(palSet, all: false, PltPalettes.Default);
        check.Expect(palMask == ((1 << 0) | (1 << 6)),
            $"PltPalettes.MatchingSlotsMask matches skin + tattoo slots case-insensitively (mask=0x{palMask:X})");
        check.Expect(PltPalettes.MatchingSlotsMask(new[] { "gui_panel" }, all: false, PltPalettes.Default) == 0,
            "PltPalettes.MatchingSlotsMask returns 0 for non-palette textures");
        check.Expect(PltPalettes.MatchingSlotsMask(null, all: true, PltPalettes.Default) == ((1 << PltPalettes.Slots) - 1),
            "PltPalettes.MatchingSlotsMask with all=true selects all 7 slots");
        string[] customSlots = { "pal_custom01", "pal_hair01", "pal_armor01", "pal_armor02", "pal_cloth01", "pal_leath01", "pal_tattoo01" };
        check.Expect(PltPalettes.MatchingSlotsMask(new[] { "pal_custom01" }, all: false, customSlots) == 1,
            "PltPalettes.MatchingSlotsMask matches server-custom palette slot names");
        if (!PltPalettes.Loaded)
            check.Expect(PltPalettes.ReloadMatching(palSet, all: false) == 0,
                "PltPalettes.ReloadMatching returns 0 cleanly when palettes have not been loaded yet");

        // Dev tier tab badge, unambiguous Dev Tier: ON/OFF button + 0-alloc hover tooltip, and cross-tier source chip switching.
        bool uxDevMasterOff = false;
        WorkshopSnapshotData BuildDevUxSnap() => new()
        {
            EnabledBoot = true,
            DevMasterOff = uxDevMasterOff,
            MountedOverrideMods = 1,
            MountedOverrideFiles = 3,
            MountedDevMods = uxDevMasterOff ? 0u : 1u,
            MountedDevFiles = uxDevMasterOff ? 0u : 7u,
            ActiveProfile = "default",
            Profiles = new[] { "default" },
            Mods = new[]
            {
                new WorkshopModEntry
                {
                    Id = 5001,
                    Uid = "ovr:pal_pack",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    SourceKind = 3,
                    OverrideFiles = 3,
                    TotalFiles = 3,
                    DisplayTitle = "Override Pack",
                },
                new WorkshopModEntry
                {
                    Id = 6001,
                    Uid = "dev:pal_test",
                    Tier = 1,
                    Enabled = true,
                    Mounted = !uxDevMasterOff,
                    SourceKind = 6,
                    OverrideFiles = 7,
                    TotalFiles = 7,
                    DisplayTitle = "Dev Palette Folder",
                },
            },
        };
        var devUxWin = new WorkshopWindow
        {
            SnapshotProvider = BuildDevUxSnap,
            OnSetDevMasterOff = off => uxDevMasterOff = off,
        };
        devUxWin.OpenAt(1280f, 800f, 18f, body, small);
        devUxWin.MouseUp();
        check.Expect(devUxWin.DevTierTabLabel == "Dev (1)" && devUxWin.DevMasterButtonLabel == "Dev Tier: ON",
            $"active Dev package shows Dev (1) tab badge and Dev Tier: ON button (tab='{devUxWin.DevTierTabLabel}', btn='{devUxWin.DevMasterButtonLabel}')");
        devUxWin.DevMasterBtnRect(out float uxdmx0, out float uxdmx1, out float uxdmy0, out float uxdmy1);
        devUxWin.MouseMove((uxdmx0 + uxdmx1) * 0.5f, (uxdmy0 + uxdmy1) * 0.5f);
        check.Expect(devUxWin.Tip.Hovering && devUxWin.Tip.Text.Contains("Development tier is ON", StringComparison.Ordinal),
            $"hovering Dev Tier: ON shows active status tooltip ('{devUxWin.Tip.Text}')");
        var uxVb = new VertexBatch(body.SolidU, body.SolidV);
        devUxWin.Emit(uxVb);
        AllocMark uxTipBefore = AllocMark.Start();
        for (int i = 0; i < 100; i++)
        {
            uxVb.Reset(body.SolidU, body.SolidV);
            devUxWin.Emit(uxVb);
        }
        long uxTipAlloc = uxTipBefore.Delta();
        check.Expect(uxTipAlloc == 0, $"100 Emit frames hovering Dev Tier toggle allocate 0 bytes ({uxTipAlloc})");

        // Clicking DEV chip while on Override tier switches cleanly to Dev tier instead of showing empty lists.
        devUxWin.SourceFilterRect(4, out float uxDevX0, out float uxDevX1, out float uxDevY0, out float uxDevY1);
        devUxWin.MouseDown((uxDevX0 + uxDevX1) * 0.5f, (uxDevY0 + uxDevY1) * 0.5f); devUxWin.MouseUp();
        check.Expect(devUxWin.ActiveTier == 1 && devUxWin.SourceFilter == 4 && devUxWin.ActiveRows.Count == 1 && devUxWin.ActiveRows[0].Uid == "dev:pal_test",
            $"clicking DEV chip on Override tier switches to Dev tier and shows dev:pal_test (tier={devUxWin.ActiveTier}, rows={devUxWin.ActiveRows.Count})");
        // Clicking OVR chip while on Dev tier switches back to Override tier cleanly.
        devUxWin.SourceFilterRect(2, out float uxOvrX0, out float uxOvrX1, out float uxOvrY0, out float uxOvrY1);
        devUxWin.MouseDown((uxOvrX0 + uxOvrX1) * 0.5f, (uxOvrY0 + uxOvrY1) * 0.5f); devUxWin.MouseUp();
        check.Expect(devUxWin.ActiveTier == 0 && devUxWin.SourceFilter == 2 && devUxWin.ActiveRows.Count == 1 && devUxWin.ActiveRows[0].Uid == "ovr:pal_pack",
            $"clicking OVR chip on Dev tier switches back to Override tier (tier={devUxWin.ActiveTier}, rows={devUxWin.ActiveRows.Count})");
        // Manual SetTier(1) clears Override-only filter (OVR) back to All.
        devUxWin.SetTier(1);
        check.Expect(devUxWin.ActiveTier == 1 && devUxWin.SourceFilter == 0 && devUxWin.ActiveRows.Count == 1,
            "switching to Dev tier resets Override-only source filter back to All");

        // Toggling Dev Tier: ON -> OFF updates both tab badge and button label + tooltip cleanly.
        devUxWin.DevMasterBtnRect(out uxdmx0, out uxdmx1, out uxdmy0, out uxdmy1);
        devUxWin.MouseDown((uxdmx0 + uxdmx1) * 0.5f, (uxdmy0 + uxdmy1) * 0.5f); devUxWin.MouseUp();
        check.Expect(uxDevMasterOff && devUxWin.DevTierTabLabel == "Dev (OFF)" && devUxWin.DevMasterButtonLabel == "Dev Tier: OFF",
            $"toggling Dev Tier button sets Dev (OFF) and Dev Tier: OFF (tab='{devUxWin.DevTierTabLabel}', btn='{devUxWin.DevMasterButtonLabel}')");
        devUxWin.MouseMove((uxdmx0 + uxdmx1) * 0.5f, (uxdmy0 + uxdmy1) * 0.5f);
        check.Expect(devUxWin.Tip.Hovering && devUxWin.Tip.Text.Contains("Development tier is OFF", StringComparison.Ordinal),
            $"hovering Dev Tier: OFF shows paused status tooltip ('{devUxWin.Tip.Text}')");
        devUxWin.Close();

        Func<string, ushort, byte[]?>? prevGrassOverride = ShaderResource.FreshLooseOverride;
        try
        {
            ShaderResource.FreshLooseOverride = static (rr, rt) => rr == GrassField.ShdGrassVs && rt == ShaderResource.ResTypeShd
                ? System.Text.Encoding.ASCII.GetBytes("#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n")
                : null;
            bool motionNull = VkPrograms.GlText(VkPrograms.Id.GrassMotion, log, embeddedOnly: false) == null;
            bool embeddedNonNull = VkPrograms.GlText(VkPrograms.Id.GrassMotion, log, embeddedOnly: true) != null;
            check.Expect(motionNull && embeddedNonNull && !AlloyRenderer.GrassAuxiliaryAllowsFallback(false) && AlloyRenderer.GrassAuxiliaryAllowsFallback(true),
                "overridden grass VS without CX_MOTION refuses embedded fallback for GrassMotion");
        }
        finally
        {
            ShaderResource.FreshLooseOverride = prevGrassOverride;
        }

        log.Info(check.Ok ? "WorkshopService.SelfCheck: passed" : "WorkshopService.SelfCheck: FAILED");
    }

    /// <summary>Off-device scene/shader hot-reload regressions (skipped when running inside the real client).</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void OffDeviceFixtureSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WorkshopService.OffDeviceFixtureSelfCheck");
        if (EngineLink.InClient())
        {
            check.Skip("off-device scene/shader fixtures");
            log.Info("WorkshopService.OffDeviceFixtureSelfCheck: skipped (in-client)");
            return;
        }

        Programs.ProgramsState prevProgState = Programs.State;
        bool prevReloadWanted = prevProgState.ShaderReloadWanted;
        try
        {
            Programs.State.SpliceStale = false;
            AlloyRenderer.RequestShaderReload();
            Programs.DropSpliced();
            check.Expect(Programs.State.ShaderReloadWanted,
                "Programs.DropSpliced preserves ShaderReloadWanted until VkHotReloadShaders runs");
        }
        finally
        {
            Programs.State = prevProgState;
            prevProgState.ShaderReloadWanted = prevReloadWanted;
        }

        int skinGenBefore = NuiSkinFontLoad.Gen;
        NuiSkinFontLoad.Reset();
        check.Expect(NuiSkinFontLoad.Gen == skinGenBefore + 1,
            $"NuiSkinFontLoad.Reset increments Gen ({skinGenBefore} -> {NuiSkinFontLoad.Gen})");

        TileBuild.GridSnapshot prevTileGrid = TileBuild.SnapshotGridState();
        TileBuild.Attach(log);
        DrawRecipe.Attach();
        IModelSource? prevModelSrc = ModelCache.Source;
        DbId scScene = SceneDb.Scenes.Alloc();
        ModelDef v1 = MakeSelfCheckTileModel("cx_sc_hot_tile", 0f);
        ModelDef v2 = MakeSelfCheckTileModel("cx_sc_hot_tile", 2f);
        DbId hostObj = default, riderObj = default, childObj = default, lodObj = default, subObj = default, graftObj = default;
        var extraModels = new List<ModelDef>();
        try
        {
            var src = new SelfCheckTileSource();
            src.Models["cx_sc_hot_tile"] = v1;
            ModelCache.SetSource(src);
            TileBuild.ResetAll();
            TileBuild.BorderWindow(false);
            TileBuild.InitGrid(scScene, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);

            int t = TileBuild.Place(scScene, ModelCache.Acquire("cx_sc_hot_tile")!, TileBuild.CellPos(1, 1, 0), 0, 0);
            ModelCache.Release(v1);
            check.Expect(t >= 0 && TileBuild.Placements == 1, $"self-check tile placed cleanly (t={t}, placements={TileBuild.Placements})");
            SceneDb.TileFade[t] = 0.65f;
            SceneDb.TileReveal[t] = 0.4f;

            ModelCache.Invalidate("cx_sc_hot_tile");
            src.Models["cx_sc_hot_tile"] = v2;
            int swapped = ModelHotReload.Reload(new[] { "cx_sc_hot_tile" });
            check.Expect(swapped == 1 && SceneDb.Tiles.LiveAt(t) && ReferenceEquals(SceneDb.TileModel[t], v2) && TileBuild.Placements == 1,
                $"TileBuild.HotReloadModel swaps single detached tile in-place without destroying it (swapped={swapped}, live={SceneDb.Tiles.LiveAt(t)}, placements={TileBuild.Placements})");
            DbId obj = SceneDb.TileObj[t];
            int firstP = SceneDb.Objects.Valid(obj) ? SceneDb.ObjPartFirst[obj.Index] : -1;
            int partCount = SceneDb.Objects.Valid(obj) ? SceneDb.ObjPartCount[obj.Index] : 0;
            int fadeParts = 0;
            bool allPartsOk = firstP >= 0 && partCount > 0;
            for (int pk = firstP; pk < firstP + partCount; pk++)
            {
                bool isFade = SceneDb.PartMtl[pk].TileFade == 1;
                if (isFade) fadeParts++;
                float expectedFade = isFade ? 0.65f : 1f;
                if (MathF.Abs(SceneDb.PartFade[pk] - expectedFade) >= 1e-4f || MathF.Abs(SceneDb.PartReveal[pk] - 0.4f) >= 1e-4f)
                    allPartsOk = false;
            }
            check.Expect(fadeParts >= 1 && allPartsOk,
                "TileBuild.HotReloadModel preserves tile fade and fog reveal on rebuilt parts");

            // DbXform.AttachScale with grafted rider whose ObjAttachPart == -1 must not throw / index OOB.
            ModelDef hostDef = MakeSelfCheckModel("cx_sc_host", null, withSubtreeMesh: true);
            ModelDef riderDef = MakeSelfCheckModel("cx_sc_rider", null, withSubtreeMesh: false);
            extraModels.Add(hostDef);
            extraModels.Add(riderDef);
            hostObj = SpawnSelfCheckModelObj(scScene, hostDef);
            riderObj = SpawnSelfCheckModelObj(scScene, riderDef);
            SceneDb.ObjAttachTo[riderObj.Index] = hostObj;
            SceneDb.SetAttachPart(riderObj.Index, -1);
            SceneDb.ObjSeamFlags[riderObj.Index] |= (uint)SeamFlag.Composed;
            DbAnim.ComposeFor(riderObj);
            check.Expect(MathF.Abs(SceneDb.ObjWorld[riderObj.Index].M11 - 1f) < 1e-4f,
                "DbXform.AttachScale safely composes grafted rider with ObjAttachPart == -1");
            SceneDb.ObjSeamFlags[riderObj.Index] &= ~(uint)SeamFlag.Composed;
            SceneDb.ObjAttachTo[riderObj.Index] = default;

            // ModelHotReload supermodel recovery (when child loaded while super was missing) & broken supermodel preservation.
            ModelDef childV1 = MakeSelfCheckModel("cx_sc_sup_child", "cx_sc_super_miss", withSubtreeMesh: true);
            ModelDef childV2 = MakeSelfCheckModel("cx_sc_sup_child", "cx_sc_super_miss", withSubtreeMesh: true);
            ModelDef superV1 = MakeSelfCheckModel("cx_sc_super_miss", null, withSubtreeMesh: false);
            extraModels.Add(childV1);
            extraModels.Add(childV2);
            extraModels.Add(superV1);
            src.Models["cx_sc_sup_child"] = childV1;
            ModelDef? acquiredChild = ModelCache.Acquire("cx_sc_sup_child");
            childObj = SpawnSelfCheckModelObj(scScene, acquiredChild!);
            src.Models["cx_sc_super_miss"] = superV1;
            src.Models["cx_sc_sup_child"] = childV2;
            int supRecoverSwap = ModelHotReload.Reload(new[] { "cx_sc_super_miss" });
            check.Expect(supRecoverSwap >= 1
                         && ReferenceEquals(SceneDb.ObjModel[childObj.Index], childV2)
                         && ReferenceEquals(SceneDb.ObjModel[childObj.Index]?.Super, superV1),
                $"ModelHotReload discovers dependent child via SuperName even when prior Super was null (swapped={supRecoverSwap})");

            // Broken supermodel edit keeps live child & its valid supermodel intact.
            src.Models.Remove("cx_sc_super_miss");
            int brokenSupSwap = ModelHotReload.Reload(new[] { "cx_sc_super_miss" });
            check.Expect(brokenSupSwap == 0
                         && ReferenceEquals(SceneDb.ObjModel[childObj.Index], childV2)
                         && ReferenceEquals(SceneDb.ObjModel[childObj.Index]?.Super, superV1),
                "ModelHotReload drops broken supermodel probe without stripping live child dependents");

            // mainModel == null LOD-only swap.
            ModelDef lodV1 = MakeSelfCheckModel("cx_sc_lod1", null, withSubtreeMesh: true);
            ModelDef lodV2 = MakeSelfCheckModel("cx_sc_lod1", null, withSubtreeMesh: true);
            extraModels.Add(lodV1);
            extraModels.Add(lodV2);
            src.Models["cx_sc_lod1"] = lodV1;
            ModelDef? acquiredLod = ModelCache.Acquire("cx_sc_lod1");
            lodObj = SpawnSelfCheckModelObj(scScene, acquiredLod!);
            SceneDb.ObjModel[lodObj.Index] = null;
            SceneDb.ObjSeamLodModel1[lodObj.Index] = acquiredLod;
            src.Models["cx_sc_lod1"] = lodV2;
            int lodSwapped = ModelHotReload.Reload(new[] { "cx_sc_lod1" });
            check.Expect(lodSwapped == 1
                         && SceneDb.ObjModel[lodObj.Index] == null
                         && ReferenceEquals(SceneDb.ObjSeamLodModel1[lodObj.Index], lodV2),
                $"ModelHotReload swaps ObjSeamLodModel1 when ObjModel is null (swapped={lodSwapped})");

            // Explicit SetSubtreeEnabled(false) on geometry part survives grafted rider ancestor enabling during hot-reload.
            ModelDef subV1 = MakeSelfCheckModel("cx_sc_subtree", null, withSubtreeMesh: true);
            ModelDef subV2 = MakeSelfCheckModel("cx_sc_subtree", null, withSubtreeMesh: true);
            ModelDef graftDef = MakeSelfCheckModel("cx_sc_graft", null, withSubtreeMesh: true);
            extraModels.Add(subV1);
            extraModels.Add(subV2);
            extraModels.Add(graftDef);
            src.Models["cx_sc_subtree"] = subV1;
            src.Models["cx_sc_graft"] = graftDef;
            ModelDef? acqSub = ModelCache.Acquire("cx_sc_subtree");
            ModelDef? acqGraft = ModelCache.Acquire("cx_sc_graft");
            subObj = SpawnSelfCheckModelObj(scScene, acqSub!);
            graftObj = SpawnSelfCheckModelObj(scScene, acqGraft!);
            int subFirst = SceneDb.ObjPartFirst[subObj.Index];
            SceneDb.ObjAttachTo[graftObj.Index] = subObj;
            SceneDb.SetAttachPart(graftObj.Index, subFirst + 2);
            SceneDb.ObjSeamFlags[graftObj.Index] |= (uint)SeamFlag.Composed;
            SceneDb.PartEnabled[subFirst + 1] = false; // explicit SetSubtreeEnabled(false) on geometry-bearing parent part

            src.Models["cx_sc_subtree"] = subV2;
            int subSwapped = ModelHotReload.Reload(new[] { "cx_sc_subtree" });
            int newSubFirst = SceneDb.ObjPartFirst[subObj.Index];
            check.Expect(subSwapped >= 1
                         && ReferenceEquals(SceneDb.ObjModel[subObj.Index], subV2)
                         && SceneDb.ObjAttachPart[graftObj.Index] == newSubFirst + 2
                         && !SceneDb.PartEnabled[newSubFirst + 1]
                         && SceneDb.PartEnabled[newSubFirst],
                "ModelHotReload preserves explicit SetSubtreeEnabled(false) override after graft ancestor enabling");
            SceneDb.ObjSeamFlags[graftObj.Index] &= ~(uint)SeamFlag.Composed;
            SceneDb.ObjAttachTo[graftObj.Index] = default;
        }
        finally
        {
            foreach (DbId cleanId in new[] { graftObj, subObj, lodObj, childObj, riderObj, hostObj })
                if (!cleanId.IsNull && SceneDb.Objects.Valid(cleanId)) ObjectSlots.DestroyRecord(cleanId);
            TileBuild.ResetAll();
            TileBuild.RestoreGridState(prevTileGrid);
            DrawRecipe.Forget(v1);
            DrawRecipe.Forget(v2);
            TileBuild.Forget(v1);
            TileBuild.Forget(v2);
            foreach (ModelDef em in extraModels)
            {
                DrawRecipe.Forget(em);
                TileBuild.Forget(em);
            }
            ModelCache.Clear();
            ModelCache.SetSource(prevModelSrc);
            MeshArena.FrameEdgeForCheck();
            DbInputs.Reset();
            SceneDb.Scenes.Free(scScene);
            SceneDb.Parts.TakeDirty();
            SceneDb.Objects.TakeDirty();
            SceneDb.Tiles.TakeDirty();
        }

        log.Info(check.Ok ? "WorkshopService.OffDeviceFixtureSelfCheck: passed" : "WorkshopService.OffDeviceFixtureSelfCheck: FAILED");
    }

    private static DbId SpawnSelfCheckModelObj(DbId scene, ModelDef model)
    {
        DbId obj = SceneDb.Objects.Alloc();
        int o = obj.Index;
        SceneDb.ObjKindOf[o] = ObjKind.Model;
        SceneDb.ObjModel[o] = model;
        SceneDb.ObjScene[o] = scene;
        SceneDb.ObjPos[o] = Vector3.Zero;
        SceneDb.ObjRot[o] = Quaternion.Identity;
        SceneDb.ObjScale[o] = 1f;
        SceneDb.ObjVisible[o] = true;
        SceneDb.ObjAttachTo[o] = default;
        SceneDb.ObjAttachPart[o] = -1;
        SceneDb.ObjAttachMode[o] = 0;
        SceneDb.TextPosOffset[o] = default;
        PartTree.Build(obj, model);
        DbAnim.ObjectCreated(obj);
        return obj;
    }

    private static ModelDef MakeSelfCheckModel(string name, string? superName, bool withSubtreeMesh)
    {
        MeshDef? mesh1 = withSubtreeMesh ? MakeSelfCheckTileModel(name, 0f).Nodes[1].Mesh : null;
        MeshDef? mesh2 = withSubtreeMesh ? MakeSelfCheckTileModel(name, 1f).Nodes[1].Mesh : null;
        var root = new NodeDef { Name = name, Index = 0, Parent = -1, Kind = NodeKind.Dummy, Children = new[] { 1 } };
        var branch = new NodeDef
        {
            Name = "branch",
            Index = 1,
            Parent = 0,
            Kind = withSubtreeMesh ? NodeKind.TriMesh : NodeKind.Dummy,
            Mesh = mesh1,
            Children = withSubtreeMesh ? new[] { 2 } : Array.Empty<int>(),
        };
        NodeDef[] nodes = withSubtreeMesh
            ? new[]
            {
                root,
                branch,
                new NodeDef { Name = "tip", Index = 2, Parent = 1, Kind = NodeKind.TriMesh, Mesh = mesh2, Children = Array.Empty<int>() },
            }
            : new[] { root, branch };
        var model = new ModelDef
        {
            Name = name,
            SuperName = superName ?? "",
            Nodes = nodes,
            BMin = withSubtreeMesh ? mesh1!.BMin : new Vector3(-1f),
            BMax = withSubtreeMesh ? mesh2!.BMax : new Vector3(1f),
        };
        for (int i = 0; i < nodes.Length; i++)
            model.NodeByName[nodes[i].Name] = i;
        return model;
    }

    private sealed class SelfCheckTileSource : IModelSource
    {
        public readonly Dictionary<string, ModelDef> Models = new(StringComparer.OrdinalIgnoreCase);
        public object? Locate(string resref, out string? why)
        {
            bool have = Models.ContainsKey(resref);
            why = have ? null : "not in fixture";
            return have ? resref : null;
        }
        public ModelDef? Parse(object token, out string? why)
        {
            why = null;
            return Models[(string)token];
        }
    }

    private static ModelDef MakeSelfCheckTileModel(string name, float zOffset)
    {
        var mesh = new MeshDef
        {
            Positions = new[]
            {
                new Vector3(-5f, -5f, zOffset),
                new Vector3(5f, -5f, zOffset),
                new Vector3(5f, 5f, zOffset),
                new Vector3(-5f, 5f, zOffset),
            },
            Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
            Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
            Textures = new[] { "cx_sc_tile_tex", "", "", "" },
            TileFade = 1,
            BMin = new Vector3(-5f, -5f, zOffset),
            BMax = new Vector3(5f, 5f, zOffset),
            Average = new Vector3(0f, 0f, zOffset),
            Radius = 7.1f,
        };
        mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
        var root = new NodeDef { Name = name, Index = 0, Parent = -1, Kind = NodeKind.Dummy, Children = new[] { 1 } };
        var child = new NodeDef { Name = "floor0", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = mesh };
        var model = new ModelDef
        {
            Name = name,
            Classification = 2,
            Nodes = new[] { root, child },
            BMin = mesh.BMin,
            BMax = mesh.BMax,
        };
        model.NodeByName[root.Name] = 0;
        model.NodeByName[child.Name] = 1;
        return model;
    }
}
