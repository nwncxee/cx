using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The persisted side of the chatbox: the per-window <c>cx.cfg</c> round trip (LoadConfig / SaveConfig via the
/// <c>chat</c> group's Hidden bag) and the server-synced game clock the timestamps read.</summary>
public sealed unsafe partial class ChatService
{
    // *g_pAppManager, for the game clock (below) and the Tell player resolver. The in-game gate that used to
    // walk this chain now lives in UiHostService; chat reads GameGate.InGame / GameGate.InModule instead.
    private static readonly IntPtr _appMgr = Native.Sym(SymbolMap.AppManager);

    // In-game game clock (chat game-time timestamps). The server syncs ONLY the game HOUR to the client, into
    // CNWCModule+0x16c (verified: the free-running CWorldTimer is never anchored to module time, which is why
    // reading it showed a wrong hour). CClientExoApp::GetModule(app) fetches the module off the same
    // *g_pAppManager chain the gate walks. minute/second aren't on the wire, so we anchor real-time to each
    // hour edge (PollGameClock, per frame) and interpolate a sub-hour minute at ingest.

    private static int _gmHour = -1;    // last polled server game hour (0..23); -1 = none seen -> local fallback
    private static long _gmHourMs;      // TickCount64 when _gmHour last changed (sub-hour interpolation anchor)
    private static int _gmMph = 2;      // module MinutesPerHour (real minutes per game hour); 2 = engine default

    /// <summary>The client CNWCModule (server-synced state), or Zero off a module (main menu / run-demo). All
    /// guarded pointer reads off *g_pAppManager, then CClientExoApp::GetModule(app).</summary>
    private static IntPtr GameModule()
    {
        if (_appMgr == IntPtr.Zero || EngineFn.GetModule == null) return IntPtr.Zero;
        IntPtr mgr = *(IntPtr*)_appMgr; if (mgr == IntPtr.Zero) return IntPtr.Zero;
        IntPtr app = *(IntPtr*)mgr;     if (app == IntPtr.Zero) return IntPtr.Zero;
        return new CClientExoApp(app).GetModule().Ptr;
    }

    /// <summary>Track the server-synced game hour each frame so ingest can interpolate a sub-hour minute. Hot,
    /// zero-alloc: pointer reads + one call. Resets to "unseen" off a module. An out-of-range hour (e.g. a
    /// wrong offset, or the field still zero pre-first-update reading as a valid midnight) is treated as unseen.</summary>
    private static void PollGameClock()
    {
        IntPtr module = GameModule();
        if (module == IntPtr.Zero) { _gmHour = -1; return; }
        var mod = new CNWCModule(module);
        int hour = mod.Hour;
        if ((uint)hour > 23u) { _gmHour = -1; return; }   // guards a bad offset -> local fallback
        int mph = mod.MinutesPerHour;
        _gmMph = mph > 0 ? mph : 2;
        if (hour != _gmHour) { _gmHour = hour; _gmHourMs = Environment.TickCount64; }   // hour edge -> re-anchor
    }

    /// <summary>Current in-game time, or an invalid <see cref="GameStamp"/> (caller falls back to local) before
    /// any server hour is seen. The hour is server-synced; minute/second are extrapolated from real time since
    /// the hour edge and self-correct at each rollover. Cold (ingest). ponytail: the wire carries only the hour,
    /// so minute/second drift or pin under pause/timestop; fall back to HH-only if this reads wrong live.</summary>
    private static GameStamp GameNow()
    {
        int hour = _gmHour;
        if (hour < 0) return default;
        long hourLenMs = (long)_gmMph * 60000L;
        if (hourLenMs <= 0) return new GameStamp(hour, 0, 0);
        double frac = (Environment.TickCount64 - _gmHourMs) / (double)hourLenMs;
        if (frac < 0) frac = 0; else if (frac > 1) frac = 1;   // clamp into the hour (pause / just-past-rollover slop)
        int minute = (int)(frac * 60); if (minute > 59) minute = 59;
        int second = (int)(frac * 3600) % 60;
        return new GameStamp(hour, minute, second);
    }

    /// <summary>Restore the per-window state from the <c>chat</c> group's Hidden bag (bound from <c>cx.cfg</c>
    /// pre-main, so this runs at Initialize) and apply it to every window (rect/toggles/input side/send
    /// channel/tabs). Creates additional windows from the config up to the cap.</summary>
    private static void LoadConfig()
    {
        if (_layout == null) return;
        ChatConfig config = ChatConfig.From(ChatKnobs.Windows.Pairs);
        ApplyConfig(_layout, config);
        if (config.RetiredColorKeys > 0)
            _log?.Info($"[chat] {config.RetiredColorKeys} retired per-window colour key(s) in cx.cfg ignored "
                     + "-- chat follows the shared look (ui.look / ui.palette); they leave the file on the next save");
    }

    /// <summary>The player's layout before anything is loaded into it: Main with a single All tab.</summary>
    private static ChatLayout NewLayout()
        => new(new ChatWindow(ChatWindow.DefaultX, ChatWindow.DefaultY, ChatWindow.DefaultW, ChatWindow.DefaultH,
            [new Tab("All", 0xffffffff)])) { Persists = true };

    /// <summary>A pasted setup replaced <paramref name="parts"/>. With the chat windows among them, rebuild those from
    /// the bag, first dropping any drag, typed line or open gear panel that points at the old ones.</summary>
    private static void ReloadConfig(SetupParts parts)
    {
        if (_layout is not { Persists: true } old) return;
        if ((parts & SetupParts.Chat) == 0) { DirtyAll(); Rebuild(); return; }
        CloseActiveInput();
        CancelPointer(old, out _);
        _editPress = _editDrag = _anyTabDrag = false;
        _hoverIndex = -1;
        _settings.Reset();
        _layout = Rebuilt(old, ChatConfig.From(ChatKnobs.Windows.Pairs));
        SyncWindowFaces();
        DirtyAll();
        Rebuild();
    }

    /// <summary>A new layout holding <paramref name="config"/>'s windows, with the open tells of <paramref name="old"/>
    /// moved into its Main window and still tied to the server they came from.</summary>
    internal static ChatLayout Rebuilt(ChatLayout old, ChatConfig config)
    {
        ChatLayout fresh = NewLayout();
        ApplyConfig(fresh, config);
        foreach (ChatWindow win in old.Windows)
            foreach (Tab tab in win.Tabs)
                if (tab.Ephemeral) fresh.Main.AddTab(tab);
        if (old.World is string world) fresh.EnterWorld(world);
        fresh.WorldPending = old.WorldPending;
        return fresh;
    }

    /// <summary>Apply a parsed <see cref="ChatConfig"/> onto <paramref name="layout"/>: restores window rects,
    /// look fields and non-ephemeral tabs with their text filters. Any Tell-only tab (or non-Main window holding only Tell tabs) left by
    /// an older <c>cx.cfg</c> is dropped on load.</summary>
    internal static void ApplyConfig(ChatLayout layout, ChatConfig config)
    {
        for (int i = 0; i < config.Windows.Count; i++)
        {
            var wc = config.Windows[i];
            var kept = new System.Collections.Generic.List<Tab>(wc.Tabs.Count);
            var byIndex = new Tab?[wc.Tabs.Count];
            for (int j = 0; j < wc.Tabs.Count; j++)
            {
                var tab = new Tab(wc.Tabs[j].Label, wc.Tabs[j].Mask);
                if (!tab.Ephemeral) { kept.Add(tab); byIndex[j] = tab; }
            }
            foreach (var (ti, bit, kind, withName, pattern) in wc.Filters)
                if ((uint)ti < (uint)byIndex.Length && byIndex[ti] is Tab filtered)
                    filtered.Filters = TabFilters.With(filtered.Filters, bit, kind, withName, pattern);
            if (i > 0 && wc.Tabs.Count > 0 && kept.Count == 0) continue;

            ChatWindow win;
            if (i == 0)
            {
                win = layout.Main;
            }
            else
            {
                // Only create additional windows for config entries with a real rect (skip gap-filled defaults).
                if (wc.W < ChatWindow.MinW || wc.H < ChatWindow.MinH) continue;
                win = new ChatWindow(wc.X, wc.Y,
                    System.Math.Max(wc.W, ChatWindow.MinW), System.Math.Max(wc.H, ChatWindow.MinH),
                    new[] { new Tab("All", 0xffffffff) });
                if (layout.AddWindow(win) == null) break;
            }
            if (wc.W >= ChatWindow.MinW && wc.H >= ChatWindow.MinH)
            { win.X = wc.X; win.Y = wc.Y; win.W = wc.W; win.H = wc.H; win.SavedW = wc.W; win.SavedH = wc.H; }
            wc.ApplyTo(win);
            win.ClampToMin();
            if (kept.Count > 0) win.SetTabs(kept.ToArray());
        }
    }

    /// <summary>Build the persisted <see cref="ChatConfig"/> from <paramref name="layout"/>. Ephemeral Tell tabs
    /// are always excluded, and a non-Main window whose tabs are all ephemeral is dropped entirely.</summary>
    internal static ChatConfig BuildConfig(ChatLayout layout)
    {
        var config = new ChatConfig();
        ChatWindow[] wins = layout.Windows;
        for (int i = 0; i < wins.Length; i++)
        {
            ChatWindow win = wins[i];
            if (i > 0)
            {
                bool allEph = true;
                var tabs = win.Tabs;
                for (int j = 0; j < tabs.Count; j++) if (!tabs[j].Ephemeral) { allEph = false; break; }
                if (allEph) continue;
            }
            var wc = WindowConfig.Capture(win);
            for (int j = 0; j < win.Tabs.Count; j++)
            {
                if (win.Tabs[j].Ephemeral) continue;
                if (win.Tabs[j].Filters is TabFilters filters)
                    foreach (ChannelFilter f in filters.Items)
                        if (f.Pattern.Length > 0) wc.Filters.Add((wc.Tabs.Count, f.Bit, f.Kind, f.WithName, f.Pattern));
                wc.Tabs.Add((win.Tabs[j].Label, win.Tabs[j].ChannelMask));
            }
            config.Windows.Add(wc);
        }
        return config;
    }

    /// <summary>Sync every window-owned field into the <c>chat</c> group's Hidden bag (a whole replace, so a
    /// closed window's keys leave the file) and arm the <c>cx.cfg</c> writer. Only the player's own layout saves.</summary>
    private static void SaveConfig()
    {
        if (_layout is not { Persists: true }) return;
        ChatKnobs.Windows.Replace(BuildConfig(_layout).Pairs());
    }
}
