using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>P/Invoke bindings for the Verus-verified BioWare GFF V3.2 parser in <c>cxrs</c>.</summary>
internal static unsafe class GffNative
{
    internal const byte ErrOk = 0, ErrNotV32 = 1, ErrHeaderWord = 2, ErrBlockPastFile = 3;

    [StructLayout(LayoutKind.Sequential)]
    internal struct Header
    {
        public int Structs, StructCount, Fields, FieldCount, Labels, LabelCount;
        public int Data, DataLen, FieldIdx, FieldIdxLen, ListIdx, ListIdxLen;
        public byte Err, ErrField, Pad0, Pad1;
        public ulong ErrVal;
        public long ErrLen;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct StructInfo
    {
        public byte Ok, Pad0, Pad1, Pad2;
        public uint StructType, DataOrOffset, FieldCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct FieldInfo
    {
        public byte Ok, ErrCode, Pad0, Pad1;
        public uint FieldType;
        public int LabelOff;
        public uint DataOrOffset, BadIndex;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct SpanInfo
    {
        public byte Ok, Pad0, Pad1, Pad2;
        public int At, Len;
        public uint RawLen;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ListInfo
    {
        public byte Ok, Pad0, Pad1, Pad2;
        public uint Count;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ListItem
    {
        public byte Ok, ErrCode, Pad0, Pad1;
        public uint StructIndex;
    }

    [DllImport("cxrs")] internal static extern byte cxrs_gff_parse_header(byte* raw, nuint rawLen, out Header hdr);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_struct(byte* raw, nuint rawLen, in Header hdr, uint index, out StructInfo info);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_struct_field(byte* raw, nuint rawLen, in Header hdr, uint dataOrOff, uint fieldCount, uint k, out FieldInfo info);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_data_span(nuint rawLen, in Header hdr, uint offset, int len, out SpanInfo span);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_text_span(byte* raw, nuint rawLen, in Header hdr, uint offset, byte isResref, out SpanInfo span);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_list_count(byte* raw, nuint rawLen, in Header hdr, uint listByteOff, out ListInfo info);
    [DllImport("cxrs")] internal static extern byte cxrs_gff_list_item(byte* raw, nuint rawLen, in Header hdr, uint listByteOff, uint k, out ListItem item);
}

/// <summary>A read-only GFF V3.2 file (BioWare's Generic File Format: <c>.git</c>, <c>.are</c>, <c>.ifo</c>, ...),
/// backed by the Verus-verified Rust header and span resolver; every bad offset throws <see cref="FormatException"/>.</summary>
public readonly unsafe struct Gff
{
    private const int LabelBytes = 16;

    /// <summary>GFF field types this reader names.</summary>
    public enum FieldType : uint
    {
        Byte = 0, Char = 1, Word = 2, Short = 3, Dword = 4, Int = 5, Dword64 = 6, Int64 = 7, Float = 8, Double = 9,
        ExoString = 10, ResRef = 11, ExoLocString = 12, Void = 13, Struct = 14, List = 15,
    }

    private readonly byte[] _b;
    private readonly GffNative.Header _h;

    private Gff(byte[] b)
    {
        _b = b;
        byte err;
        fixed (byte* p = b)
            err = GffNative.cxrs_gff_parse_header(p, (nuint)b.Length, out _h);
        if (err == GffNative.ErrNotV32) throw new FormatException("not a GFF V3.2 file");
        if (err == GffNative.ErrHeaderWord) throw new FormatException($"header word at {_h.ErrField} is {_h.ErrVal}");
        if (err != GffNative.ErrOk) throw new FormatException($"block {_h.ErrVal}+{_h.ErrLen} past the file");
    }

    /// <summary>Parse <paramref name="bytes"/>; null, with <paramref name="why"/>, when it is no readable GFF.</summary>
    public static Gff? TryParse(byte[] bytes, out string? why)
    {
        why = null;
        try { return new Gff(bytes); }
        catch (FormatException e) { why = e.Message; return null; }
    }

    /// <summary>The four-character file type, <c>"GIT "</c> for a <c>.git</c>.</summary>
    public string FileType => Encoding.ASCII.GetString(_b, 0, 4);
    internal byte[] RawBytes => _b;

    /// <summary>The top-level struct.</summary>
    public GffStruct Top => Struct(0);

    internal GffStruct Struct(uint index)
    {
        byte ok;
        GffNative.StructInfo info;
        fixed (byte* p = _b)
            ok = GffNative.cxrs_gff_struct(p, (nuint)_b.Length, in _h, index, out info);
        if (ok == 0) throw new FormatException($"struct {index} past {_h.StructCount}");
        return new GffStruct(this, info.StructType, info.DataOrOffset, info.FieldCount);
    }

    internal GffField StructField(uint dataOrOffset, uint fieldCount, uint k)
    {
        byte ok;
        GffNative.FieldInfo info;
        fixed (byte* p = _b)
            ok = GffNative.cxrs_gff_struct_field(p, (nuint)_b.Length, in _h, dataOrOffset, fieldCount, k, out info);
        if (ok == 0)
        {
            if (info.ErrCode == 1) throw new FormatException($"field {info.BadIndex} past {_h.FieldCount}");
            if (info.ErrCode == 2) throw new FormatException($"label {info.BadIndex} past {_h.LabelCount}");
            throw new FormatException("field index past its block");
        }
        string label = Native.FixedText(_b.AsSpan(info.LabelOff, LabelBytes));
        return new GffField(this, (FieldType)info.FieldType, label, info.DataOrOffset);
    }

    internal ReadOnlySpan<byte> Data(uint offset, int len)
    {
        if (GffNative.cxrs_gff_data_span((nuint)_b.Length, in _h, offset, len, out var span) == 0)
            throw new FormatException("field data past its block");
        return _b.AsSpan(span.At, span.Len);
    }

    internal string TextSpan(uint offset, bool isResref)
    {
        byte ok;
        GffNative.SpanInfo span;
        fixed (byte* p = _b)
            ok = GffNative.cxrs_gff_text_span(p, (nuint)_b.Length, in _h, offset, isResref ? (byte)1 : (byte)0, out span);
        if (ok == 0)
        {
            if (!isResref && span.RawLen > int.MaxValue) throw new FormatException($"string of {span.RawLen} bytes");
            throw new FormatException("field data past its block");
        }
        return Encoding.Latin1.GetString(_b.AsSpan(span.At, span.Len));
    }

    internal uint ListCount(uint listByteOffset)
    {
        byte ok;
        GffNative.ListInfo info;
        fixed (byte* p = _b)
            ok = GffNative.cxrs_gff_list_count(p, (nuint)_b.Length, in _h, listByteOffset, out info);
        if (ok == 0) throw new FormatException("list index past its block");
        return info.Count;
    }

    internal GffStruct ListItem(uint listByteOffset, uint k)
    {
        byte ok;
        GffNative.ListItem item;
        fixed (byte* p = _b)
            ok = GffNative.cxrs_gff_list_item(p, (nuint)_b.Length, in _h, listByteOffset, k, out item);
        if (ok == 0)
        {
            if (item.ErrCode == 2) throw new FormatException($"struct {item.StructIndex} past {_h.StructCount}");
            throw new FormatException("list index past its block");
        }
        return Struct(item.StructIndex);
    }
}

/// <summary>One struct of a <see cref="Gff"/>: its fields by label.</summary>
public readonly struct GffStruct
{
    private readonly Gff _g;
    private readonly uint _dataOrOffset, _fieldCount;

    /// <summary>The struct's type id (<c>0xFFFFFFFF</c> for the top struct).</summary>
    public uint Type { get; }

    internal GffStruct(Gff g, uint type, uint dataOrOffset, uint fieldCount)
    { _g = g; Type = type; _dataOrOffset = dataOrOffset; _fieldCount = fieldCount; }

    /// <summary>Every field, in file order.</summary>
    public IEnumerable<GffField> Fields
    {
        get
        {
            var all = new List<GffField>((int)Math.Min(_fieldCount, 4096u));
            for (uint k = 0; k < _fieldCount; k++)
                all.Add(_g.StructField(_dataOrOffset, _fieldCount, k));
            return all;
        }
    }

    /// <summary>The field labelled <paramref name="label"/> (labels are case-sensitive), or null.</summary>
    public GffField? Get(string label)
    {
        foreach (GffField f in Fields) if (f.Label == label) return f;
        return null;
    }
}

/// <summary>One field: its type, label and value.</summary>
public readonly struct GffField
{
    private readonly Gff _g;
    private readonly uint _d;
    public Gff.FieldType Type { get; }
    public string Label { get; }

    internal GffField(Gff g, Gff.FieldType type, string label, uint data) { _g = g; Type = type; Label = label; _d = data; }

    /// <summary>A whole-number field (BYTE..INT64) as a long; null for any other type.</summary>
    public long? Integer => Type switch
    {
        Gff.FieldType.Byte => (byte)_d, Gff.FieldType.Char => (sbyte)(byte)_d, Gff.FieldType.Word => (ushort)_d,
        Gff.FieldType.Short => (short)(ushort)_d, Gff.FieldType.Dword => _d, Gff.FieldType.Int => (int)_d,
        Gff.FieldType.Dword64 => (long)BinaryPrimitives.ReadUInt64LittleEndian(_g.Data(_d, 8)),
        Gff.FieldType.Int64 => BinaryPrimitives.ReadInt64LittleEndian(_g.Data(_d, 8)),
        _ => null,
    };

    /// <summary>A FLOAT or DOUBLE field; null for any other type.</summary>
    public double? Real => Type switch
    {
        Gff.FieldType.Float => BitConverter.Int32BitsToSingle((int)_d),
        Gff.FieldType.Double => BinaryPrimitives.ReadDoubleLittleEndian(_g.Data(_d, 8)),
        _ => null,
    };

    /// <summary>A CExoString or ResRef field's text (single-byte, as the engine stores it); null for any other type.</summary>
    public string? Text => Type switch
    {
        Gff.FieldType.ExoString => _g.TextSpan(_d, isResref: false),
        Gff.FieldType.ResRef => _g.TextSpan(_d, isResref: true),
        _ => null,
    };

    /// <summary>A scalar or text field as a knob value (<c>1</c>, <c>0.25</c>, <c>low</c>); null for a struct, list,
    /// localized string or void.</summary>
    public string? AsValue => Integer is long i ? i.ToString(CultureInfo.InvariantCulture)
                            : Real is double r ? ((float)r).ToString("R", CultureInfo.InvariantCulture)
                            : Text;

    /// <summary>A STRUCT field's struct; null for any other type.</summary>
    public GffStruct? Struct => Type == Gff.FieldType.Struct ? _g.Struct(_d) : null;

    /// <summary>A LIST field's structs; empty for any other type.</summary>
    public IEnumerable<GffStruct> List
    {
        get
        {
            if (Type != Gff.FieldType.List) return Array.Empty<GffStruct>();
            uint n = _g.ListCount(_d);
            var all = new List<GffStruct>((int)Math.Min(n, 4096u));
            for (uint k = 0; k < n; k++) all.Add(_g.ListItem(_d, k));
            return all;
        }
    }
}
