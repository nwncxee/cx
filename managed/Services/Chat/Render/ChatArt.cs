using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Render;

/// <summary>The art of the game's own chat, drawn from the game's sheets by name, so a UI mod's version shows as it does
/// in the stock chat. What goes where is <c>cx_core::services::chat_look</c>'s; this only replays the quads.</summary>
internal static class ChatArt
{
    /// <summary>Room for one window's art, one input line's or one list's at the end of <paramref name="art"/>;
    /// <see cref="Close"/> gives back what it did not take.</summary>
    internal static System.Span<CxArtQuad> Open(List<CxArtQuad> art)
    {
        int at = art.Count;
        CollectionsMarshal.SetCount(art, at + RustHost.ChatMaxQuads());
        return CollectionsMarshal.AsSpan(art)[at..];
    }

    internal static void Close(List<CxArtQuad> art, System.Span<CxArtQuad> room, int taken)
        => CollectionsMarshal.SetCount(art, art.Count - room.Length + System.Math.Min(taken, room.Length));

    /// <summary>The sheets in drawing order, indexed by <see cref="CxArtQuad.Sheet"/>.</summary>
    private static readonly string[] _sheets = { "qb_but", "gui_boxes_ingame", "gui_scrollbar", "gui_chr_arrowbtn", "gui_spl_btn_up" };

    private sealed class ChatArtState
    {
        public readonly VertexBatch[] Batches = System.Array.ConvertAll(_sheets, static _ => new VertexBatch(0f, 0f));
    }

    private static readonly ChatArtState _s = new();

    /// <summary>Draws one slice of a frame's art, one draw per sheet. Render thread; allocates nothing.</summary>
    internal static void Draw(CxArtQuad[] quads, int from, int to)
    {
        if (from >= to) return;
        VertexBatch[] batches = _s.Batches;
        for (int i = 0; i < batches.Length; i++) batches[i].Clear();
        for (int i = from; i < to; i++)
        {
            ref readonly CxArtQuad q = ref quads[i];
            if (q.Sheet >= batches.Length) continue;
            VertexBatch b = batches[q.Sheet];
            float c = 1f - q.Dark;
            if (q.Turned == 0) b.Tex(q.X0, q.Y0, q.X1, q.Y1, q.U0, q.V0, q.U1, q.V1, c, c, c, 1f);
            else b.TexQuad4(q.X0, q.Y0, q.U0, q.V0, q.X1, q.Y0, q.U0, q.V1, q.X1, q.Y1, q.U1, q.V1, q.X0, q.Y1, q.U1, q.V0, c, c, c, 1f);
        }
        for (int i = 0; i < batches.Length; i++)
        {
            if (batches[i].VertexCount == 0) continue;
            int tid = TextRig.ResolveSized(_sheets[i], out _, out _);
            if (tid != 0) TextRig.DrawSkin(tid, batches[i].AsSpan(), batches[i].VertexCount, 1f);
        }
    }
}
