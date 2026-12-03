using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    // ---- NuiLayoutErrors ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_layout_err_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_layout_err_after_optimize_ptr();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_layout_err_mark_opt_failed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_layout_err_status(byte* outBroken, long* outExplained, long* outUnexplained);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_try_read_ptr(nint addr, nint* outVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_layout_err_all_dummies(nint row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_layout_err_sc_prove_explain(
        nint solver, nint row, nint adding, nint widthVar,
        byte* outBuf, nuint outCap, nuint* outLen,
        int* outRuleCount, byte* outAdded0, byte* outAdded1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_layout_err_sc_rules();

    internal static bool NuiLayoutErrorsInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_layout_err_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static nuint NuiLayoutErrorsAfterOptimizePtr()
        => cxrs_nui_layout_err_after_optimize_ptr();

    internal static void NuiLayoutErrorsMarkOptFailed()
        => cxrs_nui_layout_err_mark_opt_failed();

    internal static void NuiLayoutErrorsStatus(out bool broken, out long explained, out long unexplained)
    {
        byte b = 0; long e = 0, u = 0;
        cxrs_nui_layout_err_status(&b, &e, &u);
        broken = b != 0; explained = e; unexplained = u;
    }

    internal static bool NuiTryReadPtr(nint addr, out nint val)
    {
        nint v = 0;
        byte ok = cxrs_nui_try_read_ptr(addr, &v);
        val = v;
        return ok != 0;
    }

    internal static bool NuiLayoutErrAllDummies(nint row)
        => cxrs_nui_layout_err_all_dummies(row) != 0;

    internal static bool NuiLayoutErrScProveExplain(
        nint solver, nint row, nint adding, nint widthVar,
        out string text, out int ruleCount, out bool added0, out bool added1)
    {
        nuint need = 0;
        int rc = 0; byte a0 = 0, a1 = 0;
        cxrs_nui_layout_err_sc_prove_explain(solver, row, adding, widthVar, null, 0, &need, &rc, &a0, &a1);
        ruleCount = rc; added0 = a0 != 0; added1 = a1 != 0;
        if (need == 0) { text = ""; return false; }
        byte[] buf = new byte[(int)need];
        fixed (byte* bp = buf)
        {
            if (cxrs_nui_layout_err_sc_prove_explain(solver, row, adding, widthVar, bp, need, &need, &rc, &a0, &a1) == 0)
            {
                text = "";
                return false;
            }
        }
        text = Encoding.UTF8.GetString(buf);
        return true;
    }

    internal static bool NuiLayoutErrScRules() => cxrs_nui_layout_err_sc_rules() != 0;

    // ---- CxWindows + CxTranslate + NuiJsonRead + CxEvent ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_init(nint hooks, nint frames, nuint policySetCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_json_dump(nint json, byte abi, byte* outBuf, nuint outCap, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_json_read_string(byte* s, byte abi, byte* outBuf, nuint outCap, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_json_string_is(nint s, byte abi, byte* utf8Ptr, nuint utf8Len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_json_find_bind(nint json, byte abi, byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_cx_arena_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_cx_arena_free(nint arena);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_cx_arena_new_array(nint arena, byte abi, byte** ptrs, nuint* lens, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_cx_plan_translate(byte* winPtr, nuint winLen, byte* jsonPtr, nuint jsonLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_cx_plan_free(nint plan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_cx_plan_counts(nint plan, nuint* outSets, nuint* outRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_plan_headless(nint plan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_plan_payload_bind(
        nint plan,
        byte* bindBuf, nuint bindCap, nuint* bindLen,
        byte* outHasBind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_plan_set_at(
        nint plan, nuint idx,
        byte* keyBuf, nuint keyCap, nuint* keyLen,
        byte* valBuf, nuint valCap, nuint* valLen,
        byte* bindBuf, nuint bindCap, nuint* bindLen,
        byte* outHasBind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_plan_refusal_at(
        nint plan, nuint idx, byte* outKind,
        byte* keyBuf, nuint keyCap, nuint* keyLen,
        byte* valBuf, nuint valCap, nuint* valLen,
        byte* reasonBuf, nuint reasonCap, nuint* reasonLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_cx_event_push_refusal(
        nint window, byte kind,
        byte* keyPtr, nuint keyLen,
        byte* valPtr, nuint valLen,
        byte* reasonPtr, nuint reasonLen);

    internal static bool NuiCxInit(HookService hooks, nuint policySetCb)
        => cxrs_nui_cx_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, policySetCb) != 0;

    internal static bool NuiCxArmed => cxrs_nui_cx_armed() != 0;

    internal static string? NuiJsonDump(nint json, bool msvc)
    {
        byte abi = msvc ? (byte)1 : (byte)0;
        byte[] stack = new byte[4096];
        nuint need = 0;
        fixed (byte* p = stack)
        {
            if (cxrs_nui_json_dump(json, abi, p, (nuint)stack.Length, &need) != 0)
                return Encoding.UTF8.GetString(stack, 0, (int)need);
        }
        if (need == 0) return null;
        byte[] big = new byte[(int)need];
        fixed (byte* bp = big)
            return cxrs_nui_json_dump(json, abi, bp, need, &need) != 0 ? Encoding.UTF8.GetString(big, 0, (int)need) : null;
    }

    internal static string? NuiJsonReadString(byte* s, bool msvc)
    {
        byte abi = msvc ? (byte)1 : (byte)0;
        byte[] buf = new byte[1024];
        nuint need = 0;
        fixed (byte* p = buf)
        {
            if (cxrs_nui_json_read_string(s, abi, p, (nuint)buf.Length, &need) != 0)
                return Encoding.UTF8.GetString(buf, 0, (int)need);
        }
        if (need == 0) return null;
        byte[] big = new byte[(int)need];
        fixed (byte* bp = big)
            return cxrs_nui_json_read_string(s, abi, bp, need, &need) != 0 ? Encoding.UTF8.GetString(big, 0, (int)need) : null;
    }

    internal static bool NuiJsonStringIs(nint s, bool msvc, ReadOnlySpan<byte> utf8)
    {
        fixed (byte* p = utf8)
            return cxrs_nui_json_string_is(s, msvc ? (byte)1 : (byte)0, p, (nuint)utf8.Length) != 0;
    }

    internal static nint NuiJsonFindBind(nint json, bool msvc, string name)
    {
        byte[] b = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = b)
            return cxrs_nui_json_find_bind(json, msvc ? (byte)1 : (byte)0, p, (nuint)b.Length);
    }

    internal static nint NuiCxArenaNew() => cxrs_nui_cx_arena_new();
    internal static void NuiCxArenaFree(nint arena) => cxrs_nui_cx_arena_free(arena);

    internal static nint NuiCxArenaNewArray(nint arena, bool msvc, string[] items)
    {
        byte** ptrs = stackalloc byte*[items.Length];
        nuint* lens = stackalloc nuint[items.Length];
        byte[][] bufs = new byte[items.Length][];
        GCHandle[] pins = new GCHandle[items.Length];
        try
        {
            for (int i = 0; i < items.Length; i++)
            {
                bufs[i] = Encoding.UTF8.GetBytes(items[i]);
                pins[i] = GCHandle.Alloc(bufs[i], GCHandleType.Pinned);
                ptrs[i] = (byte*)pins[i].AddrOfPinnedObject();
                lens[i] = (nuint)bufs[i].Length;
            }
            return cxrs_nui_cx_arena_new_array(arena, msvc ? (byte)1 : (byte)0, ptrs, lens, (nuint)items.Length);
        }
        finally
        {
            for (int i = 0; i < pins.Length; i++) if (pins[i].IsAllocated) pins[i].Free();
        }
    }

    internal static nint NuiCxPlanTranslate(string windowId, string json)
    {
        byte[] wb = Encoding.UTF8.GetBytes(windowId);
        byte[] jb = Encoding.UTF8.GetBytes(json);
        fixed (byte* wp = wb)
        fixed (byte* jp = jb)
            return cxrs_nui_cx_plan_translate(wp, (nuint)wb.Length, jp, (nuint)jb.Length);
    }

    internal static void NuiCxPlanFree(nint plan) => cxrs_nui_cx_plan_free(plan);

    internal static void NuiCxPlanCounts(nint plan, out nuint sets, out nuint refused)
    {
        nuint s = 0, r = 0;
        cxrs_nui_cx_plan_counts(plan, &s, &r);
        sets = s; refused = r;
    }

    internal static bool NuiCxPlanHeadless(nint plan) => cxrs_nui_cx_plan_headless(plan) != 0;

    internal static string? NuiCxPlanPayloadBind(nint plan)
    {
        nuint bl = 0; byte hasBind = 0;
        cxrs_nui_cx_plan_payload_bind(plan, null, 0, &bl, &hasBind);
        if (hasBind == 0) return null;
        byte[] bb = new byte[(int)bl];
        fixed (byte* bp = bb)
            cxrs_nui_cx_plan_payload_bind(plan, bp, bl, &bl, &hasBind);
        return Encoding.UTF8.GetString(bb);
    }

    internal static (string Key, string Value, string? Bind) NuiCxPlanSetAt(nint plan, nuint idx)
    {
        nuint kl = 0, vl = 0, bl = 0; byte hasBind = 0;
        cxrs_nui_cx_plan_set_at(plan, idx, null, 0, &kl, null, 0, &vl, null, 0, &bl, &hasBind);
        byte[] kb = new byte[(int)kl], vb = new byte[(int)vl], bb = new byte[(int)bl];
        fixed (byte* kp = kb)
        fixed (byte* vp = vb)
        fixed (byte* bp = bb)
            cxrs_nui_cx_plan_set_at(plan, idx, kp, kl, &kl, vp, vl, &vl, bp, bl, &bl, &hasBind);
        return (
            Encoding.UTF8.GetString(kb),
            Encoding.UTF8.GetString(vb),
            hasBind != 0 ? Encoding.UTF8.GetString(bb) : null);
    }

    internal static (byte Kind, string Key, string Value, string Reason) NuiCxPlanRefusalAt(nint plan, nuint idx)
    {
        byte kind = 0; nuint kl = 0, vl = 0, rl = 0;
        cxrs_nui_cx_plan_refusal_at(plan, idx, &kind, null, 0, &kl, null, 0, &vl, null, 0, &rl);
        byte[] kb = new byte[(int)kl], vb = new byte[(int)vl], rb = new byte[(int)rl];
        fixed (byte* kp = kb)
        fixed (byte* vp = vb)
        fixed (byte* rp = rb)
            cxrs_nui_cx_plan_refusal_at(plan, idx, &kind, kp, kl, &kl, vp, vl, &vl, rp, rl, &rl);
        return (kind, Encoding.UTF8.GetString(kb), Encoding.UTF8.GetString(vb), Encoding.UTF8.GetString(rb));
    }

    internal static bool NuiCxEventPushRefusal(nint window, byte kind, string key, string value, string reason)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        byte[] vb = Encoding.UTF8.GetBytes(value);
        byte[] rb = Encoding.UTF8.GetBytes(reason);
        fixed (byte* kp = kb)
        fixed (byte* vp = vb)
        fixed (byte* rp = rb)
            return cxrs_nui_cx_event_push_refusal(window, kind, kp, (nuint)kb.Length, vp, (nuint)vb.Length, rp, (nuint)rb.Length) != 0;
    }
}
