using System.Text;
using System.Threading;
using CX.Engine;

namespace CX.Framework;

/// <summary>A modal OS message box, for the few things a player must be told even when no CX window can say them:
/// SDL's own, which the client exports on both OSes.</summary>
public static unsafe class OsDialog
{
    private const string Title = "NWNCX:EE";
    private const uint SdlMessageBoxWarning = 0x20;   // not-an-offset: SDL_MESSAGEBOX_WARNING

    /// <summary>Raise a warning box saying <paramref name="text"/> and log it. Never blocks: the box is modal on a thread
    /// of its own, because boot must not wait for a click. Nothing is raised under the self-checks, or when the client
    /// does not export the call.</summary>
    public static void Warn(ExtenderLog? log, string text)
    {
        log?.Always($"[dialog] {text.ReplaceLineEndings(" ")}");
        if (SelfCheckGuard.Enabled || SelfCheckGuard.Active) return;
        SdlShowSimpleMessageBoxFn show = EngineFn.SdlShowSimpleMessageBox;
        if (show == null) return;
        byte[] title = Encoding.UTF8.GetBytes(Title + "\0"), message = Encoding.UTF8.GetBytes(text + "\0");
        new Thread(() =>
        {
            // An exception escaping a bare thread kills the process, and no message is worth that.
            try
            {
                fixed (byte* t = title, m = message) show(SdlMessageBoxWarning, t, m, IntPtr.Zero);
            }
            catch { }
        }) { IsBackground = true, Name = "cx-dialog" }.Start();
    }
}
