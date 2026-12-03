using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin panel layout facade backed by <c>cx_host::services::nui_widget</c>.
/// </summary>
internal static unsafe class NuiNuklear
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Box
    {
        public byte* Panel;
        public float Left, X, Y, W, H, ClipX, ClipY, ClipW, ClipH;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RowSave
    {
        private byte _moved;
        public int Index;
        public float AtY, ItemOffset;

        public bool Moved
        {
            readonly get => _moved != 0;
            set => _moved = value ? (byte)1 : (byte)0;
        }
    }

    internal static RowSave StartRow(byte* panel)
    {
        RustNuiRowSave r = RustHost.NuiNuklearStartRow((nint)panel);
        return new RowSave { Moved = r.Moved, Index = r.Index, AtY = r.AtY, ItemOffset = r.ItemOffset };
    }

    internal static void EndRow(byte* panel, in RowSave save)
    {
        var r = new RustNuiRowSave { Moved = save.Moved, Index = save.Index, AtY = save.AtY, ItemOffset = save.ItemOffset };
        RustHost.NuiNuklearEndRow((nint)panel, in r);
    }

    internal static void ReadClip(byte* panel, ref Box b)
    {
        var r = new RustNuiWidgetBox { Panel = (nint)b.Panel, Left = b.Left, X = b.X, Y = b.Y, W = b.W, H = b.H };
        RustHost.NuiNuklearReadClip((nint)panel, ref r);
        b.ClipX = r.ClipX; b.ClipY = r.ClipY; b.ClipW = r.ClipW; b.ClipH = r.ClipH;
    }

    internal static bool TryBox(IntPtr self, IntPtr ctx, out Box b)
    {
        bool ok = RustHost.NuiNuklearTryBox(self, ctx, out RustNuiWidgetBox r);
        b = ToBox(in r);
        return ok;
    }

    internal static Box ToBox(in RustNuiWidgetBox r) => new()
    {
        Panel = (byte*)r.Panel,
        Left = r.Left,
        X = r.X,
        Y = r.Y,
        W = r.W,
        H = r.H,
        ClipX = r.ClipX,
        ClipY = r.ClipY,
        ClipW = r.ClipW,
        ClipH = r.ClipH,
    };

    internal static RustNuiWidgetBox FromBox(in Box b) => new()
    {
        Panel = (nint)b.Panel,
        Left = b.Left,
        X = b.X,
        Y = b.Y,
        W = b.W,
        H = b.H,
        ClipX = b.ClipX,
        ClipY = b.ClipY,
        ClipW = b.ClipW,
        ClipH = b.ClipH,
    };
}
