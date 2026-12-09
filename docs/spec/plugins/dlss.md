# dlss: NVIDIA DLSS Super Resolution as a plugin

DLSS used to be built into CX (`VkBackend.Dlss.cs`, `native/dlss/cxdlss.cpp` linked into `cx_managed`). It is now the
native plugin `dlss` (`plugins-src/dlss/`), reaching CX through two feature services. CX keeps FSR 3.1 built in.
Windows only: NGX has no Linux build here, and on Linux the plugin's init returns 1 and says so.

## Services

### cx.vulkan (v1, `sdk/services/cx_vulkan.h`, `managed/Services/Plugins/Host/VulkanHost.cs`)

| member | what it does |
|---|---|
| `instance_extensions(self, names, count)` | init only: instance extensions to add, where the loader offers them; a request id |
| `device_extensions(self, names, count, vendor, features)` | init only: device extensions to add on `vendor`'s GPU (0 any), with `CX_VK_FEATURE_*` features; dropped whole on another vendor, a missing feature, or none offered |
| `granted(request, why, cap)` | from `vulkan.ready` on: names enabled (0 dropped, -1 undecided) and why not all |
| `device()` | the live `CxVulkanDevice` (instance, physical device, device, graphics queue and family, vendor, API version, features, both GetProcAddr pointers), NULL outside ready..lost |

| point | context | fires |
|---|---|---|
| `vulkan.ready` | `const CxVulkanDevice*` | the device is up (end of `VkBackend`'s constructor); handles valid from here |
| `vulkan.lost` | `const CxVulkanDevice*` | the device is going (`VkBackend.Dispose`), after `vkDeviceWaitIdle`, before anything on it is destroyed; handles invalid once it returns |

`VkBackend.Plugins.cs` applies the requests: instance ones in `Open` (`PlugWidenInstance`), device ones in the
constructor (`PlugPlanDevice`, `PlugWiden`), each answered through `VulkanHost.Grant` and said on cx.log.
`bufferDeviceAddress` goes on the device (and VMA's flag) only when a granted request asked for it.

### cx.upscale (v1, `sdk/services/cx_upscale.h`, `managed/Services/Plugins/Host/UpscaleHost.cs`)

| member | what it does |
|---|---|
| `register_upscaler(self, id, label, ready, record, user)` | init only: adds `id` to `post.aa` under `label`, beside FSR 3.1 |
| `retire(fn, user)` | render thread: `fn(user)` once the GPU finished every frame recorded so far (allocates: on a size change only) |

`ready` is called when the sizes change (after they hold, as FSR's context is replaced); `record` is the hot path,
once per frame, inside `VkBackend.Upscale` where FSR's dispatch would go, with the inputs in SHADER_READ_ONLY and the
output in GENERAL. `CX_UPSCALE_REFUSE` from either stands the upscaler down for the session: FSR 3.1 draws instead
and the post panel says why. `post.aa` is an open dropdown, so a saved `dlss` survives a start without the plugin:
FSR draws and the panel says the plugin is not loaded.

## The plugin

- Init: loads `cxdlss.dll` from the folder of its own library, asks NGX for its extensions (`cxdlss_required`),
  requests them (device ones on NVIDIA, 0x10DE, with bufferDeviceAddress), registers the `dlss` upscaler
  ("DLSS") and `/dlsscheck`.
- `ready`: NGX up on the device (`cxdlss_init`, data path the OS temp folder), the old context retired.
- `record`: makes the context on the frame's command buffer when new (`cxdlss_create`), then `cxdlss_dispatch`.
- `vulkan.lost`: the context, then NGX, shut down.

| key | label | kind | default | tier | help |
|---|---|---|---|---|---|
| plugin_dlss.flipx | Flip jitter X | T | off | C | Turns the jitter's X sign handed to DLSS. (was `post.dlssflipx`) |
| plugin_dlss.flipy | Flip jitter Y | T | off | C | Turns the jitter's Y sign handed to DLSS. (was `post.dlssflipy`) |

`/dlsscheck` checks the plugin's pure logic: the layouts `cxdlss.cpp` reads (image 32 bytes, dispatch 168, device
40), the refusal texts, and the record-to-dispatch mapping with and without the jitter flips.

## Packaging

The plugin folder holds `plugin.json`, `cx_dlss.dll` (`dotnet publish plugins-src/dlss -r win-x64 -c Release`),
`cxdlss.dll` and NVIDIA's `nvngx_dlss.dll` (NGX loads it from beside the module that hosts NGX, here `cxdlss.dll`),
plus NVIDIA's licence text. `cxdlss.dll` is `plugins-src/dlss/native/cxdlss.cpp` linked as a DLL against
`build/deps/DLSS/lib/nvsdk_ngx_s.lib` with `libcpmt.lib`, `advapi32.lib` and `user32.lib` (what `cx_managed`
linked for it), Vulkan headers on the include path; NVIDIA's SDK stays out of the repository by licence
(`build/deps/DLSS/`). CX itself no longer builds or ships `cxdlss` or `nvngx_dlss.dll`.

CX loads a checked copy of the plugin's library from the OS temp folder, and the signed index vouches for
`plugin.json` and the library only, so the two helper DLLs are not yet beside the copy: until the host copies (and
vouches) a native plugin's helper files beside its library, `ready` refuses with "cxdlss.dll is not beside the
plugin" and FSR 3.1 draws.
