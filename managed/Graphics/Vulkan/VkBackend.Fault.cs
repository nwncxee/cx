using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Framework;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// GPU field-triage forensics: full driver fingerprint (<c>VK_KHR_driver_properties</c> / Vulkan 1.2 core),
/// optional <c>VK_EXT_device_fault</c> info on <c>VK_ERROR_DEVICE_LOST</c>, a 4-byte host-visible pass breadcrumb
/// buffer the GPU fills at the head of each graphics command list (and at every label outside a render pass under
/// <c>alloy.gpudebug=1</c>), and <c>VkDebugUtilsMessengerEXT</c> routed into <c>cx.log</c> under <c>alloy.gpudebug=1</c>.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    private static ReadOnlySpan<byte> DeviceFaultExt => "VK_EXT_device_fault\0"u8;

    private const int CrumbCap = 256;
    private const int MaxValidationLogs = 200;

    private sealed class FaultState
    {
        public bool HasDeviceFault;
        /// <summary><c>alloy.gpudebug=1</c>: every label outside a render pass leaves a breadcrumb, not only each list's head.</summary>
        public bool EveryLabel;
        public bool ReportedLost;
        public VkBuffer CrumbBuf;
        public VmaAllocation CrumbAlloc;
        public uint* CrumbPtr;
        public readonly string[] Names = new string[CrumbCap];
        public readonly Dictionary<ulong, uint> HashIds = new();
        public uint NextId = 1;
        public uint LastCpuPass;
        public VkDebugUtilsMessengerEXT Messenger;
        public GCHandle MessengerLogHandle;
        public int ValidationLogged;
        public string ActivePathSummary = "";
    }

    private readonly FaultState _fault = new();

    /// <summary>Format a compact single-line GPU + driver fingerprint from Vulkan 1.2 core properties.</summary>
    internal static string FormatDriverSummary(in VkPhysicalDeviceProperties props, in VkPhysicalDeviceDriverProperties drv)
    {
        string devName;
        fixed (byte* dn = props.deviceName) devName = new string((sbyte*)dn);
        string drvName, drvInfo;
        fixed (byte* p = drv.driverName) drvName = new string((sbyte*)p);
        fixed (byte* p = drv.driverInfo) drvInfo = new string((sbyte*)p);
        string drvPart = drvName.Length > 0
            ? (drvInfo.Length > 0 ? $"{drvName} ({drvInfo})" : drvName)
            : $"driver 0x{props.driverVersion:x}";
        ref readonly VkConformanceVersion cv = ref drv.conformanceVersion;
        string conf = cv.major != 0 ? $", CTS {cv.major}.{cv.minor}.{cv.subminor}.{cv.patch}" : "";
        return $"{devName} ({props.deviceType}, 0x{props.vendorID:x4}:0x{props.deviceID:x4}) · "
             + $"{drvPart} [raw 0x{props.driverVersion:x}], Vulkan {Version(props.apiVersion)}{conf}";
    }

    private void OpenFault(bool hasDeviceFault, bool gpuDebug)
    {
        _fault.HasDeviceFault = hasDeviceFault;
        _fault.EveryLabel = gpuDebug;
        if (HostBuffer(4, VkBufferUsageFlags.TransferDst,
                       VmaAllocationCreateFlags.HostAccessRandom | VmaAllocationCreateFlags.Mapped,
                       out VkBuffer buf, out VmaAllocation alloc))
        {
            VmaAllocationInfo info;
            Vma.vmaGetAllocationInfo(_vma, alloc, &info);
            if (info.pMappedData != null)
            {
                _fault.CrumbBuf = buf;
                _fault.CrumbAlloc = alloc;
                _fault.CrumbPtr = (uint*)info.pMappedData;
                *_fault.CrumbPtr = 0;
                Name(VkObjectType.Buffer, buf.Handle, "cx-pass-crumb");
            }
            else
            {
                Vma.vmaDestroyBuffer(_vma, buf, alloc);
            }
        }

        if (_labels && gpuDebug) OpenDebugMessenger();
    }

    private void OpenDebugMessenger()
    {
        if (!_fault.MessengerLogHandle.IsAllocated)
            _fault.MessengerLogHandle = GCHandle.Alloc(this);
        var ci = new VkDebugUtilsMessengerCreateInfoEXT
        {
            messageSeverity = VkDebugUtilsMessageSeverityFlagsEXT.Error | VkDebugUtilsMessageSeverityFlagsEXT.Warning,
            messageType = VkDebugUtilsMessageTypeFlagsEXT.Validation | VkDebugUtilsMessageTypeFlagsEXT.General
                        | VkDebugUtilsMessageTypeFlagsEXT.Performance,
            pfnUserCallback = &DebugMessengerCallback,
            pUserData = (void*)GCHandle.ToIntPtr(_fault.MessengerLogHandle),
        };
        if (_vki.vkCreateDebugUtilsMessengerEXT(&ci, null, out VkDebugUtilsMessengerEXT m) == VkResult.Success)
        {
            _fault.Messenger = m;
            _log.Always("VkBackend: VkDebugUtilsMessengerEXT armed (alloy.gpudebug=1) -- validation warnings/errors log to cx.log");
        }
    }

    [UnmanagedCallersOnly]
    private static uint DebugMessengerCallback(
        VkDebugUtilsMessageSeverityFlagsEXT severity,
        VkDebugUtilsMessageTypeFlagsEXT types,
        VkDebugUtilsMessengerCallbackDataEXT* data,
        void* userData)
    {
        if (userData == null || data == null || data->pMessage == null) return 0u;
        GCHandle handle = GCHandle.FromIntPtr((nint)userData);
        if (handle.Target is not VkBackend self) return 0u;
        int n = Interlocked.Increment(ref self._fault.ValidationLogged);
        if (n > MaxValidationLogs) return 0u;
        string msg = new((sbyte*)data->pMessage);
        string sev = (severity & VkDebugUtilsMessageSeverityFlagsEXT.Error) != 0 ? "ERR" : "WARN";
        self._log.Always($"VkValidation [{sev}]: {msg}" + (n == MaxValidationLogs ? " (limit reached; further messages muted)" : ""));
        return 0u;
    }

    /// <summary>Record a 4-byte GPU pass breadcrumb for <paramref name="nameZ"/>: a command list's own name
    /// (<paramref name="listHead"/>) always, a label inside it only under <c>alloy.gpudebug=1</c>, since each costs a
    /// barrier and a fill. Zero-allocation after the first occurrence of each name; the fill is recorded only on the
    /// graphics queue and outside a render pass, behind a barrier that orders it after the crumb before it.</summary>
    private void RecordPassCrumb(ReadOnlySpan<byte> nameZ, bool listHead)
    {
        int len = nameZ.Length;
        while (len > 0 && nameZ[len - 1] == 0) len--;
        if (len == 0) return;
        ulong h = 14695981039346656037UL;
        for (int i = 0; i < len; i++) { h ^= nameZ[i]; h *= 1099511628211UL; }
        if (!_fault.HashIds.TryGetValue(h, out uint id))
        {
            if (_fault.NextId < CrumbCap)
            {
                id = _fault.NextId++;
                _fault.Names[id] = Encoding.UTF8.GetString(nameZ[..len]);
                _fault.HashIds[h] = id;
            }
            else
            {
                id = 0;
            }
        }
        if (id == 0) return;
        _fault.LastCpuPass = id;
        if (!(listHead || _fault.EveryLabel) || _inPass || _rendering || _onAsync || _fault.CrumbBuf.IsNull || _cmd.IsNull) return;
        var mb = new VkMemoryBarrier2
        {
            srcStageMask = VkPipelineStageFlags2.AllTransfer, srcAccessMask = VkAccessFlags2.TransferWrite,
            dstStageMask = VkPipelineStageFlags2.AllTransfer, dstAccessMask = VkAccessFlags2.TransferWrite,
        };
        var di = new VkDependencyInfo { memoryBarrierCount = 1, pMemoryBarriers = &mb };
        _vkd.vkCmdPipelineBarrier2(_cmd, &di);
        _barrierN++;
        _vkd.vkCmdFillBuffer(_cmd, _fault.CrumbBuf, 0, 4, id);
    }

    private string CrumbName(uint id)
        => id > 0 && id < CrumbCap && _fault.Names[id] is string s ? s : "(none)";

    /// <summary>The name behind the breadcrumb the GPU last filled, as a device-loss report would print it.</summary>
    internal string LastGpuCrumb => CrumbName(_fault.CrumbPtr != null ? Volatile.Read(ref *_fault.CrumbPtr) : 0u);

    /// <summary>Log pass breadcrumbs and (when <paramref name="deviceLost"/> and <c>VK_EXT_device_fault</c> is active)
    /// driver fault info + faulting GPU virtual addresses. Safe to call once per session.</summary>
    private void ReportDeviceFault(bool deviceLost)
    {
        if (deviceLost)
        {
            if (_fault.ReportedLost) return;
            _fault.ReportedLost = true;
        }
        uint gpuId = _fault.CrumbPtr != null ? Volatile.Read(ref *_fault.CrumbPtr) : 0u;
        uint cpuId = _fault.LastCpuPass;
        _log.Always($"VkBackend: [fault] last GPU pass breadcrumb='{CrumbName(gpuId)}' (id={gpuId}), "
                  + $"last CPU-recorded pass='{CrumbName(cpuId)}' (id={cpuId}), "
                  + (_fault.EveryLabel ? "one per label outside a render pass" : "one per command list (alloy.gpudebug=1 leaves one per label)")
                  + $"; {_probe.DriverSummary}");
        if (!deviceLost || !_fault.HasDeviceFault) return;

        var counts = new VkDeviceFaultCountsEXT();
        VkResult r1 = _vkd.vkGetDeviceFaultInfoEXT(&counts, null);
        if (r1 != VkResult.Success && r1 != VkResult.Incomplete)
        {
            _log.Always($"VkBackend: [fault] vkGetDeviceFaultInfoEXT(counts) returned {r1}");
            return;
        }

        uint addrCap = Math.Min(counts.addressInfoCount, 16u);
        uint vendCap = Math.Min(counts.vendorInfoCount, 8u);
        VkDeviceFaultAddressInfoKHR* addrs = stackalloc VkDeviceFaultAddressInfoKHR[16];
        VkDeviceFaultVendorInfoKHR* vends = stackalloc VkDeviceFaultVendorInfoKHR[8];
        counts.addressInfoCount = addrCap;
        counts.vendorInfoCount = vendCap;
        counts.vendorBinarySize = 0;
        var info = new VkDeviceFaultInfoEXT { pAddressInfos = addrCap > 0 ? addrs : null, pVendorInfos = vendCap > 0 ? vends : null };
        VkResult r2 = _vkd.vkGetDeviceFaultInfoEXT(&counts, &info);
        if (r2 != VkResult.Success && r2 != VkResult.Incomplete)
        {
            _log.Always($"VkBackend: [fault] vkGetDeviceFaultInfoEXT(info) returned {r2}");
            return;
        }
        string desc = new((sbyte*)info.description);
        _log.Always($"VkBackend: [fault] VK_EXT_device_fault: '{desc}' (addresses={counts.addressInfoCount})");
        for (uint i = 0; i < counts.addressInfoCount; i++)
        {
            ref VkDeviceFaultAddressInfoKHR a = ref addrs[i];
            _log.Always($"VkBackend: [fault]   addr[{i}]: {a.addressType} @ 0x{a.reportedAddress:x16} (precision=0x{a.addressPrecision:x})");
        }
        for (uint i = 0; i < counts.vendorInfoCount && i < vendCap; i++)
        {
            VkDeviceFaultVendorInfoKHR* v = vends + i;
            string what = new((sbyte*)v->description);
            _log.Always($"VkBackend: [fault]   vendor[{i}]: '{what}' code=0x{v->vendorFaultCode:x} data=0x{v->vendorFaultData:x}");
        }
    }

    private void DisposeFault()
    {
        if (_fault.CrumbBuf.IsNotNull)
        {
            Vma.vmaDestroyBuffer(_vma, _fault.CrumbBuf, _fault.CrumbAlloc);
            _fault.CrumbBuf = default;
            _fault.CrumbAlloc = default;
            _fault.CrumbPtr = null;
        }
    }

    private void DisposeDebugMessenger()
    {
        if (_fault.Messenger.IsNotNull)
        {
            _vki.vkDestroyDebugUtilsMessengerEXT(_fault.Messenger, null);
            _fault.Messenger = default;
        }
        if (_fault.MessengerLogHandle.IsAllocated)
            _fault.MessengerLogHandle.Free();
    }
}
