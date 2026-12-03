using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Anim;

internal static unsafe partial class RigMap
{
    /// <summary>Seats <paramref name="rows"/> as this module's map, forgetting every resolved rig and head, and hands
    /// back the map it replaced: a self-check names its own skeletons where <see cref="Of"/> reads them.</summary>
    internal static Dictionary<string, string[]>? SwapRows(Dictionary<string, string[]>? rows)
    {
        ReadOnlySpan<byte> packed = rows == null ? default : EncodeRows(rows);
        byte[]? prevBytes = RustHost.AnimRigSwapRowsRaw(packed, rows != null);
        _s.Gen = RustHost.AnimRigCacheGen();
        _s.Rigs.Clear();
        _s.Heads.Clear();
        return prevBytes == null ? null : DecodeRows(prevBytes);
    }

    private static byte[] EncodeRows(Dictionary<string, string[]> rows)
    {
        var buf = new List<byte>(256);
        Span<byte> u = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(u, (uint)rows.Count);
        buf.AddRange(u);
        foreach (var kv in rows)
        {
            byte[] mb = Encoding.Latin1.GetBytes(kv.Key);
            BinaryPrimitives.WriteUInt16LittleEndian(u, (ushort)mb.Length);
            buf.AddRange(u[..2]);
            buf.AddRange(mb);
            for (int i = 0; i < StockNames.Length; i++)
            {
                string col = i < kv.Value.Length ? kv.Value[i] : "";
                byte[] cb = Encoding.Latin1.GetBytes(col);
                BinaryPrimitives.WriteUInt16LittleEndian(u, (ushort)cb.Length);
                buf.AddRange(u[..2]);
                buf.AddRange(cb);
            }
        }
        return buf.ToArray();
    }

    private static Dictionary<string, string[]> DecodeRows(ReadOnlySpan<byte> data)
    {
        var map = new Dictionary<string, string[]>(StringComparer.OrdinalIgnoreCase);
        if (data.Length < 4) return map;
        uint count = BinaryPrimitives.ReadUInt32LittleEndian(data);
        int pos = 4;
        for (uint r = 0; r < count && pos + 2 <= data.Length; r++)
        {
            int mlen = BinaryPrimitives.ReadUInt16LittleEndian(data[pos..]);
            pos += 2;
            if (pos + mlen > data.Length) break;
            string model = Encoding.Latin1.GetString(data.Slice(pos, mlen));
            pos += mlen;
            var cols = new string[StockNames.Length];
            for (int i = 0; i < cols.Length; i++)
            {
                if (pos + 2 > data.Length) { cols[i] = ""; continue; }
                int clen = BinaryPrimitives.ReadUInt16LittleEndian(data[pos..]);
                pos += 2;
                cols[i] = pos + clen <= data.Length ? Encoding.Latin1.GetString(data.Slice(pos, clen)) : "";
                pos += clen;
            }
            map[model] = cols;
        }
        return map;
    }
}
