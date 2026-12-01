using System.Buffers.Binary;
using System.Collections;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// An immutable list of text items with value equality: what a <see cref="KnobKind.List"/> knob holds. Empty items
/// are dropped. The cfg / chat form is one line joined with <c>|</c>, escaping <c>|</c> and <c>\</c> with <c>\</c>.
/// </summary>
public sealed unsafe class TextList : IReadOnlyList<string>, IEquatable<TextList>
{
    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_text_list_format(byte* packedPtr, nuint packedLen, byte* outBuf, nuint cap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_text_list_parse(byte* rawPtr, nuint rawLen, byte* outPacked, nuint cap);

    public static readonly TextList Empty = new(Array.Empty<string>());

    private readonly string[] _items;

    public TextList(IEnumerable<string> items)
    {
        var kept = new List<string>();
        foreach (string s in items) if (s.Length > 0) kept.Add(s);
        _items = kept.ToArray();
    }

    public int Count => _items.Length;
    public string this[int i] => _items[i];
    public IEnumerator<string> GetEnumerator() => ((IEnumerable<string>)_items).GetEnumerator();
    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();

    /// <summary>A copy with <paramref name="item"/> appended; an empty item leaves the list as it is.</summary>
    public TextList Add(string item) => item.Length == 0 ? this : new TextList(_items.Append(item));

    /// <summary>A copy with item <paramref name="i"/> replaced; an empty replacement removes it.</summary>
    public TextList With(int i, string item)
    {
        if ((uint)i >= (uint)_items.Length) return this;
        var next = (string[])_items.Clone();
        next[i] = item;
        return new TextList(next);
    }

    /// <summary>A copy without item <paramref name="i"/>.</summary>
    public TextList RemoveAt(int i) => With(i, "");

    public bool Equals(TextList? o) => o != null && _items.AsSpan().SequenceEqual(o._items);
    public override bool Equals(object? o) => Equals(o as TextList);
    public override int GetHashCode()
    {
        var h = new HashCode();
        foreach (string s in _items) h.Add(s);
        return h.ToHashCode();
    }

    /// <summary>The one-line cfg / chat form.</summary>
    public string Format()
    {
        if (_items.Length == 0) return "";
        var packed = new List<byte>(_items.Length * 16);
        Span<byte> lb = stackalloc byte[4];
        foreach (string item in _items)
        {
            byte[] ib = Encoding.UTF8.GetBytes(item);
            BinaryPrimitives.WriteUInt32LittleEndian(lb, (uint)ib.Length);
            packed.Add(lb[0]); packed.Add(lb[1]); packed.Add(lb[2]); packed.Add(lb[3]);
            packed.AddRange(ib);
        }
        byte[] arr = packed.ToArray();
        Span<byte> stk = stackalloc byte[512];
        nuint need;
        fixed (byte* ap = arr, sp = stk)
            need = cxrs_text_list_format(ap, (nuint)arr.Length, sp, 512);
        int len = (int)need;
        if (len <= 512) return Encoding.UTF8.GetString(stk[..len]);
        byte[] big = new byte[len];
        fixed (byte* ap = arr, bp = big)
            cxrs_text_list_format(ap, (nuint)arr.Length, bp, (nuint)len);
        return Encoding.UTF8.GetString(big, 0, len);
    }

    /// <summary>The list <see cref="Format"/> wrote. Never fails: a trailing lone <c>\</c> is kept as itself.</summary>
    public static TextList Parse(string s)
    {
        if (s.Length == 0) return Empty;
        byte[] raw = Encoding.UTF8.GetBytes(s);
        int initCap = Math.Max(raw.Length * 2 + 16, 256);
        byte[] packed = new byte[initCap];
        nuint need;
        fixed (byte* rp = raw, pp = packed)
            need = cxrs_text_list_parse(rp, (nuint)raw.Length, pp, (nuint)initCap);
        int plen = (int)need;
        if (plen == 0) return Empty;
        if (plen > initCap)
        {
            packed = new byte[plen];
            fixed (byte* rp = raw, pp = packed)
                cxrs_text_list_parse(rp, (nuint)raw.Length, pp, (nuint)plen);
        }
        var items = new List<string>();
        int pos = 0;
        while (pos + 4 <= plen)
        {
            int ilen = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            if (pos + ilen > plen) break;
            items.Add(Encoding.UTF8.GetString(packed, pos, ilen));
            pos += ilen;
        }
        return items.Count == 0 ? Empty : new TextList(items);
    }

    /// <summary>Off-device proof of the value semantics and the one-line form.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        var a = new TextList(new[] { ";bow *bows*", "", "a|b", "back\\slash", "x\\" });
        check.Expect(a.Count == 4 && a[1] == "a|b", "empty items are dropped, the rest kept in order");
        check.Expect(TextList.Parse(a.Format()).Equals(a), $"the one-line form round-trips separators and escapes ({a.Format()})");
        check.Expect(a.Format().Split('\n').Length == 1 && TextList.Parse("").Count == 0 && TextList.Parse("|||").Count == 0, "one line; blank and bare separators are an empty list");
        check.Expect(new TextList(new[] { "p", "q" }).Equals(TextList.Parse("p|q")) && EqualityComparer<TextList>.Default.Equals(TextList.Parse(""), Empty),
                     "equality compares items, so a fresh empty list is the default");
        var b = a.Add("new").With(0, ";nod *nods*").RemoveAt(1);
        check.Expect(b.Count == 4 && b[0] == ";nod *nods*" && b[1] == "back\\slash" && b[3] == "new" && a.Count == 4 && a[0] == ";bow *bows*",
                     "Add / With / RemoveAt return copies and leave the original alone");
        check.Expect(ReferenceEquals(a.Add(""), a) && ReferenceEquals(a.With(9, "z"), a) && a.With(0, "").Count == 3, "an empty add and an out-of-range edit change nothing; an empty edit removes");
        log.Info(check.Ok ? "TextList.SelfCheck PASS" : "TextList.SelfCheck had FAILURES");
    }
}
