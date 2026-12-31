using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>How a group's text is matched with an item's name; the values are Rust's <c>FilterKind</c>
/// (<c>cx_host::services::hud::chat_filter</c>). Capitals count in a <see cref="Regex"/> only.</summary>
internal enum NameMatch { Regex = 0, StartsWith = 1, Contains = 2, EndsWith = 3, Exact = 4 }

/// <summary>The player's own groups of items (<c>cx_host::services::hud::item_groups</c>): each a number that stays its own, a name,
/// and texts of each <see cref="NameMatch"/> that an item's name is matched with.</summary>
internal sealed unsafe class ItemGroups
{
    /// <summary>The most groups, and the most texts of one.</summary>
    internal const int Max = 16, MaxTexts = 100;

    private readonly nint _h;

    /// <summary>The groups of a text <see cref="Saved"/> gave.</summary>
    internal ItemGroups(string saved = "")
    {
        byte[] text = Encoding.UTF8.GetBytes(saved);
        fixed (byte* t = text) _h = RustHost.cxrs_item_groups_load(t, (nuint)text.Length);
    }

    ~ItemGroups() => RustHost.cxrs_item_groups_free(_h);

    /// <summary>The groups as the settings hold them, a <c>key=value</c> line each.</summary>
    internal string Saved => Read((dst, cap) => RustHost.cxrs_item_groups_save(_h, (byte*)dst, cap));

    /// <summary>A new group's number, -1 when there are <see cref="Max"/>.</summary>
    internal int Add()
    {
        int n = RustHost.cxrs_item_groups_add(_h);
        GC.KeepAlive(this);
        return n;
    }

    internal void Remove(int group)
    {
        RustHost.cxrs_item_groups_remove(_h, (nuint)group);
        GC.KeepAlive(this);
    }

    /// <summary>The group's name, "" when there is no such group.</summary>
    internal string Name(int group) => Read((dst, cap) => RustHost.cxrs_item_groups_name(_h, (nuint)group, (byte*)dst, cap));

    internal void Rename(int group, string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* t = text) RustHost.cxrs_item_groups_rename(_h, (nuint)group, t, (nuint)text.Length);
        GC.KeepAlive(this);
    }

    /// <summary>The group's <paramref name="nth"/> text of a kind, "" past the last; and why it is not a regular expression, "" when
    /// it is one.</summary>
    internal string Text(int group, NameMatch how, int nth) => Rule(group, how, nth, 0);
    internal string Wrong(int group, NameMatch how, int nth) => Rule(group, how, nth, 1);

    private string Rule(int group, NameMatch how, int nth, byte wrong)
        => Read((dst, cap) => RustHost.cxrs_item_groups_rule(_h, (nuint)group, (int)how, (nuint)nth, wrong, (byte*)dst, cap));

    /// <summary>Change the group's <paramref name="nth"/> text of a kind: past the last it is a new one, and an empty one goes.</summary>
    internal void Set(int group, NameMatch how, int nth, string to)
    {
        byte[] text = Encoding.UTF8.GetBytes(to);
        fixed (byte* t = text) RustHost.cxrs_item_groups_set_rule(_h, (nuint)group, (int)how, (nuint)nth, t, (nuint)text.Length);
        GC.KeepAlive(this);
    }

    /// <summary>The groups an item is in, as the bits a page's role has for them. <paramref name="name"/>: as the player reads it, its
    /// colour codes taken out.</summary>
    internal uint Bits(string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* t = text)
        {
            uint bits = RustHost.cxrs_item_groups_bits(_h, t, (nuint)text.Length);
            GC.KeepAlive(this);
            return bits;
        }
    }

    internal static uint Bit(int group) => 1u << RustHost.InvRoleGroupBit + group;

    /// <summary>A role without the groups there are no longer.</summary>
    internal uint Known(uint role)
    {
        for (int g = 0; g < Max; g++) if ((role & Bit(g)) != 0 && Name(g).Length == 0) role &= ~Bit(g);
        return role;
    }

    private string Read(Func<nint, nuint, nuint> give)
    {
        byte[] text = new byte[(int)give(0, 0)];
        fixed (byte* t = text) give((nint)t, (nuint)text.Length);
        GC.KeepAlive(this);
        return Encoding.UTF8.GetString(text);
    }
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nint cxrs_item_groups_load(byte* saved, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_item_groups_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_item_groups_save(nint h, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_item_groups_add(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_item_groups_remove(nint h, nuint group);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_item_groups_rename(nint h, nuint group, byte* name, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_item_groups_name(nint h, nuint group, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_item_groups_rule(nint h, nuint group, int kind, nuint nth, byte wrong, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_item_groups_set_rule(nint h, nuint group, int kind, nuint nth, byte* to, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_item_groups_bits(nint h, byte* name, nuint len);
}
