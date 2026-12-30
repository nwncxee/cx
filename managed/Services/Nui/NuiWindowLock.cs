using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>Bridge to <c>cx_host::services::nui::window_lock</c>, which keeps locked server windows from being
/// dragged, and the menu a right click on a server window's title bar opens to lock or unlock it.</summary>
internal static class NuiWindowLock
{
    private const int TagWindow = 1, TagAll = 2;
    /// <summary>Room for the longest list Rust keeps: 128 ids of 51 bytes, each escaped to three, and separators.</summary>
    private const int TextCap = 128 * (51 * 3 + 1);

    private sealed class LockState
    {
        public readonly ContextMenu Menu = new();
        public ExtenderLog? Log;
        public Window? Win;
        public byte[] Target = System.Array.Empty<byte>();
        public bool Saving;
    }

    private static readonly LockState _s = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = UiKnobs.LockWindows;
        if (!RustHost.NuiLockInit(hooks)) return;
        Load();
        _s.Win = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DrawContent = static () => { if (_s.Menu.Open) _s.Menu.Draw(_s.Log, TextRig.ViewportW, TextRig.ViewportH); },
            OnMouseButton = static (down, btn, x, y) => _s.Menu.MouseButton(down, btn, x, y),
            OnMouseMotion = static (x, y) => _s.Menu.MouseMove(x, y),
            OnMouseWheel = static dy => _s.Menu.MouseWheel(dy),
            OnKey = static (k, m) => _s.Menu.Key(k, m),
            HitTestOverride = static (_, _) => _s.Menu.Open,
        };
    }

    /// <summary>The setting changed, or was read: Rust takes the list from its text.</summary>
    internal static void Load()
    {
        if (!_s.Saving) RustHost.NuiLockLoad(Encoding.UTF8.GetBytes(NuiKnobs.LockedWindows.V));
    }

    /// <summary>A right press over server windows: on a title bar it opens the menu, and is taken.</summary>
    internal static bool OnRightPress(int mx, int my)
    {
        if (_s.Win is not Window win) return false;
        System.Span<byte> id = stackalloc byte[NuiHit.TokenCap];
        int n = RustHost.NuiLockTitleAtPointer(id, out bool locked);
        if (n <= 0) return false;
        _s.Target = id[..n].ToArray();
        var items = new[]
        {
            new CascadeItem(locked ? "Unlock position" : "Lock position", tag: TagWindow),
            new CascadeItem(UiKnobs.LockWindows.V ? "Unlock all windows" : "Lock all windows", tag: TagAll) { RuleAbove = true },
        };
        if (!_s.Menu.OpenAt(items, mx, my, TextRig.ViewportW, TextRig.ViewportH, OnPick, onClosed: OnClosed)) return false;
        win.SuppressChords = true;
        UiHost.BringToFront(win);
        return true;
    }

    private static void OnPick(object? tag)
    {
        if (tag is TagAll) UiKnobs.LockWindows.Set(!UiKnobs.LockWindows.Own);
        else if (tag is TagWindow) Toggle(_s.Target);
    }

    private static void OnClosed()
    {
        if (_s.Win is Window win) win.SuppressChords = false;
    }

    private static void Toggle(byte[] id)
    {
        var text = new byte[TextCap];
        int n = RustHost.NuiLockToggle(id, text);
        if (n > text.Length) return;
        _s.Saving = true;
        try { NuiKnobs.LockedWindows.Set(Encoding.UTF8.GetString(text, 0, n)); }
        finally { _s.Saving = false; }
    }

    /// <summary>The list Rust reads and writes, over the real setting.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "NuiWindowLock.SelfCheck");
        string saved = NuiKnobs.LockedWindows.V;
        try
        {
            NuiKnobs.LockedWindows.V = "";
            Load();
            Toggle(Encoding.UTF8.GetBytes("party bar"));
            Toggle(Encoding.UTF8.GetBytes("journal"));
            check.Expect(NuiKnobs.LockedWindows.V == "party%20bar;journal", "locking two windows writes both ids, blanks escaped");
            Load();
            Toggle(Encoding.UTF8.GetBytes("party bar"));
            check.Expect(NuiKnobs.LockedWindows.V == "journal", "a lock read back from the setting is lifted by its window's id");
            check.Expect(NuiKnobs.LockedWindows.Tier == Tier.Hidden, "the list is Hidden state");
        }
        finally
        {
            NuiKnobs.LockedWindows.Set(saved);
            Load();
        }
        log.Info(check.Ok ? "NuiWindowLock.SelfCheck: passed" : "NuiWindowLock.SelfCheck: FAILED");
    }
}
