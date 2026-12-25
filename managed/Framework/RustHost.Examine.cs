using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One row of an examine as the host read it: a range of the snapshot's text, its section and its icon.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustExamineRow
{
    public uint Start, Len;
    public byte Section;
    private fixed byte _pad[3];
    public fixed byte Icon[16];
}

/// <summary>An examine the host read off a stock panel. The pointers hold only for the callback.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustExamineSnap
{
    public byte Kind, CanIdentify;
    private fixed byte _pad[2];
    public uint Oid;
    public byte* Text;
    public uint TextLen, RowCount;
    public RustExamineRow* Rows;
    public byte* Name;
    public uint NameLen;
    public fixed byte Icon[16];
    private uint _pad2;
}

/// <summary>One row of UTF-16 text to compare.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustExamineLine
{
    public uint Start, Len, Section;
}

/// <summary>How a row stands against the other item.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustExamineMark
{
    public byte State, HasDelta, Percent, Decimals;
    public sbyte Tone;
    private fixed byte _pad[3];
    public int Delta, Other;
}

/// <summary>How a row is laid out: its shape, where its name ends (0 for none) and where its value starts.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustExamineShape
{
    public byte Shape;
    private fixed byte _pad[3];
    public uint Label, Value;
}

/// <summary>One examine window as the placement rule sees it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustExamineSlot
{
    public ulong Subject, Stamp;
    public byte Open, Pinned;
    private fixed byte _pad[6];
}

public static unsafe partial class RustHost
{
    internal const byte ExamineItem = 0, ExamineCreature = 1, ExaminePlaceable = 2, ExamineTrap = 3, ExamineDoor = 4,
                        ExamineSpell = 5, ExamineFeat = 6;
    internal const byte ExamineShapeText = 0, ExamineShapeBlank = 1, ExamineShapeHeading = 2, ExamineShapeEntry = 3;
    internal const byte ExamineBody = 0, ExamineStat = 1, ExamineProperty = 2, ExamineEffect = 3;
    internal const byte ExamineMarkNone = 0, ExamineMarkSame = 1, ExamineMarkOnly = 2, ExamineMarkChanged = 3;
    internal const int ExamineItemWindows = 2, ExamineWindows = 8;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_examine_init(nint hooks, nint frames, nuint canTakeCb, nuint snapCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_examine_identify(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_examine_place(RustExamineSlot* slots, nuint count, byte item, ulong subject, byte multiple, int others);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_examine_compare(char* myText, nuint myLen, RustExamineLine* myRows, nuint myCount,
        char* otherText, nuint otherLen, RustExamineLine* otherRows, nuint otherCount, RustExamineMark* marks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_examine_difference(char* mine, nuint myLen, char* other, nuint otherLen, char* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_examine_stock_up();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_examine_stock_text(byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_examine_copy_text(byte* bytes, nuint len, int* lens, nuint count, nuint from, nuint to, byte* dst, nuint cap);

    internal static bool ExamineInit(HookService hooks, nuint canTakeCb, nuint snapCb)
        => cxrs_examine_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, canTakeCb, snapCb) != 0;

    internal static bool ExamineIdentify(uint oid) => cxrs_examine_identify(oid) != 0;

    /// <summary>The window <paramref name="subject"/> goes to, or -1.</summary>
    internal static int ExaminePlace(ReadOnlySpan<RustExamineSlot> slots, bool item, ulong subject, bool multiple, int others)
    {
        fixed (RustExamineSlot* p = slots)
            return cxrs_examine_place(p, (nuint)slots.Length, item ? (byte)1 : (byte)0, subject, multiple ? (byte)1 : (byte)0, others);
    }

    /// <summary>Mark each of <paramref name="mine"/> against <paramref name="other"/>, one mark a row.</summary>
    internal static void ExamineCompare(string myText, ReadOnlySpan<RustExamineLine> mine, string otherText,
                                        ReadOnlySpan<RustExamineLine> other, Span<RustExamineMark> marks)
    {
        if (marks.Length < mine.Length) throw new ArgumentException("one mark a row", nameof(marks));
        fixed (char* a = myText, b = otherText)
        fixed (RustExamineLine* ra = mine, rb = other)
        fixed (RustExamineMark* m = marks)
            cxrs_examine_compare(a, (nuint)myText.Length, ra, (nuint)mine.Length, b, (nuint)otherText.Length, rb, (nuint)other.Length, m);
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_examine_shapes(char* text, nuint len, RustExamineLine* rows, nuint count, RustExamineShape* shapes);

    /// <summary>How each of <paramref name="rows"/> is laid out.</summary>
    internal static void ExamineShapes(string text, ReadOnlySpan<RustExamineLine> rows, Span<RustExamineShape> shapes)
    {
        if (shapes.Length < rows.Length) throw new ArgumentException("one shape a row", nameof(shapes));
        fixed (char* t = text)
        fixed (RustExamineLine* r = rows)
        fixed (RustExamineShape* s = shapes)
            cxrs_examine_shapes(t, (nuint)text.Length, r, (nuint)rows.Length, s);
    }

    /// <summary>What a changed line held on the other item.</summary>
    internal static string ExamineDifference(string mine, string other)
    {
        char[] dst = new char[other.Length + 1];
        fixed (char* a = mine, b = other, d = dst)
        {
            nuint n = cxrs_examine_difference(a, (nuint)mine.Length, b, (nuint)other.Length, d, (nuint)dst.Length);
            return n <= (nuint)dst.Length ? new string(dst, 0, (int)n) : "";
        }
    }

    /// <summary>Whether one of the game's own examine, spell or feat panels is on screen.</summary>
    internal static bool ExamineStockUp() => cxrs_examine_stock_up() != 0;

    /// <summary>The stock examine panel on screen as plain engine text, or empty.</summary>
    internal static byte[] ExamineStockText()
    {
        nuint n = cxrs_examine_stock_text(null, 0);
        if (n == 0) return [];
        byte[] dst = new byte[(int)n];
        fixed (byte* d = dst) return cxrs_examine_stock_text(d, n) == n ? dst : [];
    }

    /// <summary>Bytes <c>[from, to)</c> of a stock text box, its lines joined, as plain engine text.</summary>
    internal static byte[] ExamineCopyText(ReadOnlySpan<byte> joined, ReadOnlySpan<int> lens, int from, int to)
    {
        if (joined.IsEmpty || lens.IsEmpty || to <= from) return [];
        byte[] dst = new byte[joined.Length + lens.Length];
        fixed (byte* b = joined, d = dst)
        fixed (int* l = lens)
        {
            nuint n = cxrs_examine_copy_text(b, (nuint)joined.Length, l, (nuint)lens.Length, (nuint)from, (nuint)to, d, (nuint)dst.Length);
            return n <= (nuint)dst.Length ? dst[..(int)n] : [];
        }
    }
}
