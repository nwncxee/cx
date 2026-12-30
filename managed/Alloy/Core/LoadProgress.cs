using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Ui;

namespace CX.Alloy;

/// <summary>What an area load still owes the screen, for whoever waits on it (the loading picture, the area-change effect) and
/// whoever keeps out of its way (the chart cleanup). The counts are Rust's (<c>tex_work</c>, <c>load_builds</c>), and so is the
/// wait (<c>load_wait</c>).</summary>
internal static unsafe class LoadProgress
{
    [DllImport("cxrs")] private static extern void cxrs_load_build_waits(char* what, int len);
    [DllImport("cxrs")] private static extern nuint cxrs_load_build_named(byte* to, nuint cap);
    [DllImport("cxrs")] private static extern void cxrs_load_frame_ends();
    [DllImport("cxrs")] private static extern int cxrs_load_builds();
    [DllImport("cxrs")] private static extern int cxrs_load_builds_so_far();
    [DllImport("cxrs")] private static extern void cxrs_load_wait_arm();
    [DllImport("cxrs")] private static extern void cxrs_load_wait_end();
    [DllImport("cxrs")] private static extern byte cxrs_load_wait_owed();
    [DllImport("cxrs")] private static extern void cxrs_load_wait_step(IntPtr seats, IntPtr recipes, byte placed, byte picture, Vector3* from, int most, Waits* w);
    [DllImport("cxrs")] private static extern nuint cxrs_load_wait_size();

    /// <summary>Textures asked for that have neither landed nor failed. Any thread.</summary>
    internal static int Textures => TexRegistry.InFlight;

    /// <summary>Texture results filed since the start, landed or failed: it grows for as long as textures keep arriving. Any
    /// thread.</summary>
    internal static long TexturesFiled => TexRegistry.Filed;

    /// <summary>These are the next whole images to load. Game thread.</summary>
    internal static void Prefer(ReadOnlySpan<TexId> ids) => TexRegistry.Prefer(ids);

    /// <summary>Draws and passes that sat the last frame out because their program or pipeline is still being built.</summary>
    internal static int Builds => cxrs_load_builds();

    /// <summary>What the first to sit out waits for, in the frame being recorded or else in the last one; "" where none does. Cold:
    /// for the log.</summary>
    internal static string BuildNamed
    {
        get
        {
            Span<byte> text = stackalloc byte[128];
            nuint n;
            fixed (byte* p = text) n = cxrs_load_build_named(p, (nuint)text.Length);
            return Encoding.UTF8.GetString(text[..(int)Math.Min(n, (nuint)text.Length)]);
        }
    }

    /// <summary>A draw or a pass sits this frame out until <paramref name="what"/> is built, and nothing else draws the same in
    /// its place. Rust passes call <c>load_builds::waits</c>.</summary>
    internal static void BuildWaits(string what)
    {
        fixed (char* p = what) cxrs_load_build_waits(p, what.Length);
    }

    /// <summary>Those of the frame being recorded so far. A pass whose result is kept reads it before and after, and does not
    /// keep one that something is missing from.</summary>
    internal static int BuildsSoFar => cxrs_load_builds_so_far();

    /// <summary>The frame has been presented.</summary>
    internal static void FrameEnds() => cxrs_load_frame_ends();

    /// <summary>What a frame was to the wait, <c>load_wait</c>'s events: its first, or the one it was over on, because nothing was
    /// missing any more, nothing came any more, its time was up, or no picture is up and the player sees the area.</summary>
    internal enum WaitEvent : byte { Nothing, Began, In, Stalled, Cap, Seen }

    /// <summary>What the picture of an area load is to do, matching <c>cx_core::services::load_wait::Waits</c> (20 bytes).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Waits
    {
        /// <summary>Seconds since the area was first shown, and how much of what was missing has come, 0 to 1.</summary>
        public float Time, Done;
        /// <summary>Missing near the player.</summary>
        public int Textures, Builds;
        private byte _stays, _cover, _says;
        public WaitEvent Event;

        /// <summary>The picture that is up stays; where none is up, one goes up; it has to say what it waits for.</summary>
        public readonly bool Stays => _stays != 0;
        public readonly bool Cover => _cover != 0;
        public readonly bool Says => _says != 0;
    }

    /// <summary>An area is loaded, and is about to be shown: <see cref="WaitStep"/> says from its first frame on whether the picture
    /// of the load stays for what the player would see missing.</summary>
    internal static void WaitArm() => cxrs_load_wait_arm();

    /// <summary>The wait is over, or does not come to be.</summary>
    internal static void WaitEnd() => cxrs_load_wait_end();

    /// <summary>Armed or under way.</summary>
    internal static bool WaitOwed => cxrs_load_wait_owed() != 0;

    /// <summary>One frame of the wait; <paramref name="placed"/> when it shows the area, with the player in it, and
    /// <paramref name="picture"/> when something is before it.</summary>
    internal static Waits WaitStep(bool placed, bool picture)
    {
        Vector3 from = AlloyRenderer.PlayerPos;
        bool drawn = Renderer.On;
        Waits w;
        cxrs_load_wait_step(drawn ? SeatTable.Table : 0, drawn ? DrawRecipe.Table : 0, placed ? (byte)1 : (byte)0, picture ? (byte)1 : (byte)0, &from, UiKnobs.LoadWait.V, &w);
        return w;
    }

    /// <summary><see cref="Waits"/> is Rust's size.</summary>
    internal static bool WaitsMatch => cxrs_load_wait_size() == (nuint)sizeof(Waits);
}
