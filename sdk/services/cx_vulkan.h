/* cx.vulkan (version 1): Vulkan extensions and features a plugin needs on Alloy's device, and that device's handles.
 *
 *   const CxVulkanService* vk = host->service(self, "cx.vulkan", 1);
 *
 * Requests (inside cx_plugin_init only). instance_extensions() and device_extensions() name what the plugin needs
 * before CX creates its Vulkan instance and device. CX enables each name the loader or the device offers and skips
 * (and logs) the rest. A device request may be limited to one GPU vendor (PCI id, 0 = any) and may need features
 * (CX_VK_FEATURE_*): on another vendor's GPU, or where a feature or every name is missing, the request is dropped
 * whole. Each call returns a request id (negative when refused); granted(id) says, from vulkan.ready on, how many of
 * its names were enabled (0 = dropped) and why not.
 *
 * Handles. The host point "vulkan.ready" fires once the device is up, ctx a const CxVulkanDevice*; "vulkan.lost"
 * fires with the same ctx when the device goes (context loss or shutdown), after it has idled and before anything on
 * it is destroyed: free what the plugin made on it there. The handles are valid from vulkan.ready until vulkan.lost
 * returns and invalid after; a new device (the renderer back after a loss) fires vulkan.ready again. device() returns
 * the same struct, or NULL outside ready..lost. Register CX_AFTER on both (a CX_BEFORE's verdict is ignored). Both
 * fire on the render thread, and only under the Alloy renderer.
 *
 * The queue is CX's graphics queue and CX's render thread owns it: record into the command buffers CX hands out (for
 * example cx.upscale's record), never submit to it yourself. Resolve Vulkan functions through the two GetProcAddr
 * pointers; a plugin links no Vulkan loader.
 */
#ifndef CX_VULKAN_H
#define CX_VULKAN_H
#include "../cx_plugin.h"

/* Features a device request may need; the device is opened with them when the request is granted. */
#define CX_VK_FEATURE_BUFFER_DEVICE_ADDRESS 0x1u /* VkPhysicalDeviceVulkan12Features.bufferDeviceAddress */

typedef struct CxVulkanDevice
{
    uint32_t version, size;
    void* instance;               /* VkInstance */
    void* physical_device;        /* VkPhysicalDevice */
    void* device;                 /* VkDevice */
    void* queue;                  /* VkQueue: the graphics queue, CX's own (see above) */
    uint32_t queue_family;        /* its family index */
    uint32_t vendor_id;           /* VkPhysicalDeviceProperties.vendorID */
    uint32_t api_version;         /* the instance's apiVersion (VK_API_VERSION_1_3) */
    uint32_t features;            /* CX_VK_FEATURE_* the device was opened with */
    void* get_instance_proc_addr; /* PFN_vkGetInstanceProcAddr */
    void* get_device_proc_addr;   /* PFN_vkGetDeviceProcAddr */
} CxVulkanDevice;

typedef struct CxVulkanService
{
    uint32_t version, size;
    /* Instance extensions; returns a request id, negative when refused or after init. */
    int32_t (*instance_extensions)(CxPlugin self, const char* const* names, int32_t count);
    /* Device extensions on a vendor's GPU (0 = any), with CX_VK_FEATURE_* features; a request id, negative refused. */
    int32_t (*device_extensions)(CxPlugin self, const char* const* names, int32_t count, uint32_t vendor_id,
                                 uint32_t features);
    /* How many of the request's names were enabled (0 = dropped, -1 = unknown request or not decided yet); `why`
       (cut at cap-1 bytes, NUL-terminated, may be NULL) says why some or all were not. */
    int32_t (*granted)(int32_t request, char* why, int32_t cap);
    /* The live device, or NULL outside vulkan.ready..vulkan.lost. */
    const CxVulkanDevice* (*device)(void);
} CxVulkanService;

#endif
