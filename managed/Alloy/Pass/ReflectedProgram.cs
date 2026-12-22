using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Hands a Rust pass one content-overridable program (<c>cx_alloy::reflect</c>): the override lookup
/// and the translation
/// (<see cref="VkGlsl"/>) stay with the caller, the text is compiled here, and Rust gets the two
/// modules with the translator's declarations, reflects <c>CxLoose</c> from those very modules and plans its
/// bindings. A program whose text did not translate or compile reaches Rust as empty modules, so the pass's slot
/// learns of the refusal the same way. Cold: once per program load.</summary>
internal static unsafe class ReflectedProgram
{
    /// <summary>One program as it is handed over: the pass, its slot (the GUI pass's program id), the modules, empty for a
    /// text that did not compile, and whether it is the last text the caller has.</summary>
    internal readonly record struct Offer(byte Pass, uint Slot, string Label, byte[] Vs, byte[] Fs, bool Last);

    /// <summary>Who takes the programs.</summary>
    internal sealed class HandOver
    {
        /// <summary>Self-check seam: takes each program in place of Rust, and answers its code; null in the client.</summary>
        public Func<Offer, byte>? Taker;
    }

    internal static readonly HandOver Over = new();

    /// <summary>Compute stage <paramref name="cs"/> into slot <paramref name="slot"/> of pass <paramref name="pass"/>; empty
    /// is a refusal, for good under <paramref name="last"/>. False when the slot did not take it.</summary>
    internal static bool LoadCompute(VkBackend vk, byte pass, byte slot, string label, byte[] cs, bool last)
    {
        if (Over.Taker is { } take) return take(new Offer(pass, slot, label, cs, [], last)) == 0;
        fixed (byte* p = cs)
            return RustHost.cxrs_alloy_program_load(vk.Handle, pass, slot, p, (nuint)cs.Length, null, 0, last ? (byte)1 : (byte)0) == 0;
    }

    /// <summary>Slot <paramref name="slot"/> of pass <paramref name="pass"/> (<c>RustHost.Pass*</c>) from its
    /// translated text <paramref name="t"/>. <paramref name="last"/>: the caller has no other text for the slot (an override failed and
    /// the shipped text did too), so a refusal is final. <paramref name="declared"/>, when given, takes the program's
    /// opaque declarations as translated. 0, or the refusal code Rust answered.</summary>
    internal static byte Load(VkBackend vk, byte pass, byte slot, VkProgramText t, string label, bool last, ExtenderLog log,
                              List<VkOpaque>? declared = null)
        => Hand(vk, pass, slot, 0, false, t, label, last, log, declared);

    /// <summary>Program <paramref name="id"/> of the GUI pass (<c>cx_alloy::gui</c>'s ids, <see cref="RustHost.GuiProgGui"/>
    /// and on) from its translated text, as <see cref="Load"/> does; <paramref name="accum"/>: a weighted variant, which
    /// writes the accumulation targets. 0, or the refusal code Rust answered.</summary>
    internal static byte LoadGui(VkBackend vk, uint id, VkProgramText t, string label, bool accum, bool last, ExtenderLog log)
        => Hand(vk, RustHost.PassGui, 0, id, accum, t, label, last, log, null);

    private static byte Hand(VkBackend vk, byte pass, byte slot, uint guiId, bool accum, VkProgramText t, string label, bool last,
                             ExtenderLog log, List<VkOpaque>? declared)
    {
        byte[]? vb = null, fb = null;
        if (t.Error != null) log.Always($"ReflectedProgram: {label} did not translate -- {t.Error}");
        else
        {
            vb = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderStage.Vertex, out string ve);
            fb = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderStage.Fragment, out string fe);
            if (vb == null || fb == null) log.Always($"ReflectedProgram: {label} did not compile -- {(vb == null ? ve : fe)}");
        }
        if (vb == null || fb == null) { vb = []; fb = []; }
        else declared?.AddRange(t.Opaques);
        byte rc = Over.Taker is { } take
            ? take(new Offer(pass, pass == RustHost.PassGui ? guiId : slot, label, vb, fb, last))
            : ToRust(vk, pass, slot, guiId, accum, t, vb, fb, label, last);
        if (rc != 0 && vb.Length != 0) log.Always($"ReflectedProgram: {label} was REFUSED by its pass ({rc})");
        return rc;
    }

    private static byte ToRust(VkBackend vk, byte pass, byte slot, uint guiId, bool accum, VkProgramText t, byte[] vb, byte[] fb,
                               string label, bool last)
    {
        var names = new StringBuilder();
        uint at = 0;
        RustAlloySpan Put(string s)
        {
            var span = new RustAlloySpan { At = at, Len = (uint)Encoding.UTF8.GetByteCount(s) };
            names.Append(s);
            at += span.Len;
            return span;
        }
        var loose = new RustAlloyLoose[t.Error == null ? t.Loose.Count : 0];
        for (int i = 0; i < loose.Length; i++)
            loose[i] = new RustAlloyLoose { Name = Put(t.Loose[i].Name), Type = Put(t.Loose[i].Type), Count = t.Loose[i].Count };
        var opaques = new RustAlloyOpaque[t.Error == null ? t.Opaques.Count : 0];
        for (int i = 0; i < opaques.Length; i++)
        {
            VkOpaque o = t.Opaques[i];
            opaques[i] = new RustAlloyOpaque { Name = Put(o.Name), Type = Put(o.Type), Set = o.Set, Binding = o.Binding, Kind = (byte)o.Kind };
        }
        byte[] nameBytes = Encoding.UTF8.GetBytes(names.ToString());
        byte[] labelBytes = Encoding.UTF8.GetBytes(label);
        fixed (byte* pv = vb, pf = fb, pn = nameBytes, pl = labelBytes)
        fixed (RustAlloyLoose* plo = loose)
        fixed (RustAlloyOpaque* po = opaques)
        {
            var src = new RustAlloyReflected
            {
                Vs = pv, VsLen = (nuint)vb.Length, Fs = pf, FsLen = (nuint)fb.Length,
                Loose = plo, LooseN = (nuint)loose.Length, Opaques = po, OpaqueN = (nuint)opaques.Length,
                Names = pn, NamesLen = (nuint)nameBytes.Length, Label = pl, LabelLen = (nuint)labelBytes.Length,
            };
            return pass == RustHost.PassGui
                ? RustHost.cxrs_alloy_gui_load(vk.Handle, guiId, &src, accum ? (byte)1 : (byte)0, last ? (byte)1 : (byte)0)
                : RustHost.cxrs_alloy_program_load_reflected(vk.Handle, pass, slot, &src, last ? (byte)1 : (byte)0);
        }
    }

    /// <summary>Tells slot <paramref name="slot"/> the caller has no program for it this time (a text refused before
    /// translation): empty modules, which Rust refuses as any failed text. The refusal code.</summary>
    internal static byte Refuse(VkBackend vk, byte pass, byte slot, string label, bool last)
    {
        if (Over.Taker is { } take) return take(new Offer(pass, slot, label, [], [], last));
        byte[] labelBytes = Encoding.UTF8.GetBytes(label);
        fixed (byte* pl = labelBytes)
        {
            var src = new RustAlloyReflected { Label = pl, LabelLen = (nuint)labelBytes.Length };
            return RustHost.cxrs_alloy_program_load_reflected(vk.Handle, pass, slot, &src, last ? (byte)1 : (byte)0);
        }
    }

    /// <summary>The handed-over structs match Rust's.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ReflectedProgram.SelfCheck");
        check.Expect(RustHost.cxrs_alloy_reflected_abi_size(0) == (nuint)sizeof(RustAlloyReflected)
                  && RustHost.cxrs_alloy_reflected_abi_size(1) == (nuint)sizeof(RustAlloyLoose)
                  && RustHost.cxrs_alloy_reflected_abi_size(2) == (nuint)sizeof(RustAlloyOpaque),
            $"a reflected program, loose uniform and declaration are {sizeof(RustAlloyReflected)}, {sizeof(RustAlloyLoose)} and "
          + $"{sizeof(RustAlloyOpaque)} bytes here and {RustHost.cxrs_alloy_reflected_abi_size(0)}, "
          + $"{RustHost.cxrs_alloy_reflected_abi_size(1)} and {RustHost.cxrs_alloy_reflected_abi_size(2)} in Rust");
        return check.Ok;
    }
}
