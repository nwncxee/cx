// FSR 3.1 upscaling, its frame generation and FidelityFX DoF behind a flat C API for cx_managed (DirectPInvoke
// "cxfsr"): each effect's context and its dispatch. Also the Vulkan entry points AMD's backend calls by name, forwarded to the host's
// instance and device -- cx_managed links no Vulkan loader. Extension enumeration reports only
// VK_KHR_shader_float16_int8 when the host device enabled FP16+Int16+16-bit storage, so the backend selects its
// wave32 _16bit permutations on capable GPUs (and falls back to fp32 otherwise); wave64 names stay aliased to wave32.
#include <FidelityFX/host/ffx_fsr3upscaler.h>
#include <FidelityFX/host/ffx_dof.h>
#include <FidelityFX/host/ffx_opticalflow.h>
#include <FidelityFX/host/ffx_frameinterpolation.h>
#include <FidelityFX/host/backends/vk/ffx_vk.h>
#include <stdlib.h>
#include <string.h>

static_assert(sizeof(FfxGpuJobDescription) < 4096, "an FFX job holds its 69 KB pipeline by value: native/ffx/sdk-1.1.4.patch, 20");

// ponytail: one host device at a time; a second device would need these per context.
static PFN_vkGetInstanceProcAddr s_gipa;
static VkInstance s_instance;
static PFN_vkGetDeviceProcAddr s_gdpa;
static bool s_fp16;

template <typename T> static T Inst(const char* name) { return (T)s_gipa(s_instance, name); }

extern "C" {
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceProperties(VkPhysicalDevice p, VkPhysicalDeviceProperties* o)
{ Inst<PFN_vkGetPhysicalDeviceProperties>("vkGetPhysicalDeviceProperties")(p, o); }
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceProperties2(VkPhysicalDevice p, VkPhysicalDeviceProperties2* o)
{ Inst<PFN_vkGetPhysicalDeviceProperties2>("vkGetPhysicalDeviceProperties2")(p, o); }
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures(VkPhysicalDevice p, VkPhysicalDeviceFeatures* o)
{ Inst<PFN_vkGetPhysicalDeviceFeatures>("vkGetPhysicalDeviceFeatures")(p, o); }
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures2(VkPhysicalDevice p, VkPhysicalDeviceFeatures2* o)
{ Inst<PFN_vkGetPhysicalDeviceFeatures2>("vkGetPhysicalDeviceFeatures2")(p, o); }
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceMemoryProperties(VkPhysicalDevice p, VkPhysicalDeviceMemoryProperties* o)
{ Inst<PFN_vkGetPhysicalDeviceMemoryProperties>("vkGetPhysicalDeviceMemoryProperties")(p, o); }
VKAPI_ATTR VkResult VKAPI_CALL vkEnumerateDeviceExtensionProperties(VkPhysicalDevice, const char* layer, uint32_t* n, VkExtensionProperties* p)
{
    if (!n) return VK_SUCCESS;
    if (layer || !s_fp16) { *n = 0; return VK_SUCCESS; }
    if (!p) { *n = 1; return VK_SUCCESS; }
    if (*n == 0) return VK_INCOMPLETE;
    memset(p, 0, sizeof(*p));
    static const char kExt[] = VK_KHR_SHADER_FLOAT16_INT8_EXTENSION_NAME;
    memcpy(p[0].extensionName, kExt, sizeof(kExt));
    p[0].specVersion = 1;
    *n = 1;
    return VK_SUCCESS;
}
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetDeviceProcAddr(VkDevice d, const char* name) { return s_gdpa(d, name); }
VKAPI_ATTR VkResult VKAPI_CALL vkCreateBuffer(VkDevice d, const VkBufferCreateInfo* i, const VkAllocationCallbacks* a, VkBuffer* b)
{ return ((PFN_vkCreateBuffer)s_gdpa(d, "vkCreateBuffer"))(d, i, a, b); }

// The frame-interpolation swapchain is not built; the backend still names this.
FfxErrorCode ffxSetFrameGenerationConfigToSwapchainVK(FfxFrameGenerationConfig const*) { return FFX_ERROR_INVALID_ARGUMENT; }
}

#if defined(__GLIBCXX__)
// std::mutex::lock's failure path, the one libstdc++ symbol left once the SDK builds without exceptions: cx_managed
// links no C++ runtime, and only the render thread takes FSR's lock.
namespace std { void __throw_system_error(int) { abort(); } }
#endif

// Alloy's colour is linear HDR and its world depth reversed-Z, finite. tools/ffx/ffx_shaders.py compiles only the
// permutations these flags reach; change them together.
#define CXFSR_FLAGS (FFX_FSR3UPSCALER_ENABLE_HIGH_DYNAMIC_RANGE | FFX_FSR3UPSCALER_ENABLE_DEPTH_INVERTED)
#define CXDOF_FLAGS FFX_DOF_REVERSE_DEPTH
#define CXFG_FLAGS FFX_FRAMEINTERPOLATION_ENABLE_DEPTH_INVERTED

// AMD's backend for one effect: its interface and the scratch memory it keeps its state in.
struct CxBackend
{
    FfxInterface iface;
    void* scratch;
};

struct CxFsr
{
    FfxFsr3UpscalerContext ctx;
    CxBackend backend;
    FfxResourceInternal shared[3];
};

struct CxDof
{
    FfxDofContext ctx;
    CxBackend backend;
};

// Frame generation: optical flow over the display-size frames, and the interpolation that reads it. One backend holds
// both. shared: the flow vectors, the scene-change answer, then the dilated depth, dilated motion and reconstructed
// depth the prepare writes for the generate on a frame the upscaler has not written them for.
struct CxFg
{
    FfxOpticalflowContext of;
    FfxFrameInterpolationContext fi;
    CxBackend backend;
    FfxResourceInternal shared[5];
    uint64_t frameId;
};

// The host's device, as cxfsr_create takes it. packedDot: it was opened with integer dot products, and is fast at the
// packed unsigned one.
struct CxFsrDevice
{
    VkInstance instance;
    PFN_vkGetInstanceProcAddr gipa;
    VkPhysicalDevice physical;
    VkDevice device;
    PFN_vkGetDeviceProcAddr gdpa;
    uint32_t fp16, packedDot;
};

// One image of a dispatch. The inputs are in SHADER_READ_ONLY_OPTIMAL and the output (uav) in GENERAL, and the
// backend leaves each in that layout again.
struct CxFsrImage
{
    VkImage image;
    VkFormat format;
    uint32_t width, height, uav;
};

struct CxDofDispatch
{
    VkCommandBuffer cmd;
    CxFsrImage color, depth, output;
    float cocScale, focusNear, focusFar, depthA, depthB, depthMin, depthMax, jitterUvX, jitterUvY;
};

struct CxFsrDispatch
{
    VkCommandBuffer cmd;
    CxFsrImage color, depth, motion, exposure, reactive, output;
    float jitterX, jitterY, mvScaleX, mvScaleY;
    uint32_t renderW, renderH;
    float frameMs, cameraNear, cameraFar, fovY;
    uint32_t reset;
};

// A frame with no UI on it yet, and the render-size depth and motion it was drawn from. Every image of the prepare and the
// generate holds its rows in one order, but for the frame as shown. fsr: the upscaler whose last dispatch read the same
// depth and motion at the same size, for what it dilated of them; null when none did.
struct CxFgPrepare
{
    VkCommandBuffer cmd;
    CxFsrImage hudless, depth, motion;
    float mvScaleX, mvScaleY;
    uint32_t renderW, renderH;
    float frameMs, cameraNear, cameraFar, fovY;
    uint32_t reset;
    CxFsr* fsr;
};

// The frame as shown (UI on it), its rows the other way up; the same frame without the UI; what that was at the last
// generate (with reset any image, unread); and the frame made between the last one and it. fsr: as in its prepare, and
// not dispatched since.
struct CxFgGenerate
{
    VkCommandBuffer cmd;
    CxFsrImage shown, hudless, previous, output;
    uint32_t renderW, renderH;
    float frameMs, cameraNear, cameraFar, fovY;
    uint32_t reset, debugView;
    CxFsr* fsr;
};

static FfxResource Wrap(const CxFsrImage& i, const wchar_t* name)
{
    if (!i.image) return FfxResource{};
    VkImageCreateInfo c = {};
    c.imageType = VK_IMAGE_TYPE_2D;
    c.format = i.format;
    c.extent = { i.width, i.height, 1 };
    c.mipLevels = 1;
    c.arrayLayers = 1;
    c.usage = VK_IMAGE_USAGE_SAMPLED_BIT | (i.uav ? VK_IMAGE_USAGE_STORAGE_BIT : 0);
    return ffxGetResourceVK((void*)i.image, ffxGetImageResourceDescriptionVK(i.image, c), name,
                            i.uav ? FFX_RESOURCE_STATE_UNORDERED_ACCESS : FFX_RESOURCE_STATE_COMPUTE_READ);
}

// The device taken and AMD's backend made over zeroed scratch memory, for the contexts of one feature.
static FfxErrorCode BackendCreate(const CxFsrDevice* dev, CxBackend* b, size_t contexts = 1)
{
    s_instance = dev->instance; s_gipa = dev->gipa; s_gdpa = dev->gdpa; s_fp16 = dev->fp16 != 0;
    size_t size = ffxGetScratchMemorySizeVK(dev->physical, contexts);
    // zeroed: the backend reads a reference count out of it before it writes one
    b->scratch = calloc(1, size);
    if (!b->scratch) return FFX_ERROR_OUT_OF_MEMORY;
    VkDeviceContext vk = { dev->device, dev->physical, dev->gdpa };
    FfxErrorCode e = ffxGetInterfaceVK(&b->iface, ffxGetDeviceVK(&vk), b->scratch, size, contexts);
    if (e != FFX_OK) free(b->scratch);
    return e;
}

extern "C" {

// An FfxErrorCode: 0 is a context in *out, ready to dispatch.
int cxfsr_create(const CxFsrDevice* dev, uint32_t maxRenderW, uint32_t maxRenderH, uint32_t displayW, uint32_t displayH,
                 CxFsr** out)
{
    *out = nullptr;
    CxFsr* f = (CxFsr*)calloc(1, sizeof(CxFsr));
    if (!f) return FFX_ERROR_OUT_OF_MEMORY;
    FfxErrorCode e = BackendCreate(dev, &f->backend);
    if (e != FFX_OK)
    {
        free(f);
        return e;
    }
    FfxFsr3UpscalerContextDescription d = {};
    d.flags = CXFSR_FLAGS;
    d.maxRenderSize = { maxRenderW, maxRenderH };
    d.maxUpscaleSize = { displayW, displayH };
    d.backendInterface = f->backend.iface;
    e = ffxFsr3UpscalerContextCreate(&f->ctx, &d);
    if (e == FFX_OK)
    {
        FfxFsr3UpscalerSharedResourceDescriptions s = {};
        e = ffxFsr3UpscalerGetSharedResourceDescriptions(&f->ctx, &s);
        const FfxCreateResourceDescription* rs[3] = { &s.dilatedDepth, &s.dilatedMotionVectors, &s.reconstructedPrevNearestDepth };
        int made = 0;
        for (; made < 3 && e == FFX_OK; made++) e = f->backend.iface.fpCreateResource(&f->backend.iface, rs[made], 0, &f->shared[made]);
        if (e != FFX_OK)
        {
            for (int i = 0; i < made - 1; i++) f->backend.iface.fpDestroyResource(&f->backend.iface, f->shared[i], 0);
            ffxFsr3UpscalerContextDestroy(&f->ctx);
        }
    }
    if (e != FFX_OK)
    {
        free(f->backend.scratch);
        free(f);
        return e;
    }
    *out = f;
    return FFX_OK;
}

// One upscale recorded into d->cmd; an FfxErrorCode.
int cxfsr_dispatch(CxFsr* f, const CxFsrDispatch* d)
{
    FfxFsr3UpscalerDispatchDescription x = {};
    x.commandList = ffxGetCommandListVK(d->cmd);
    x.color = Wrap(d->color, L"cx colour");
    x.depth = Wrap(d->depth, L"cx depth");
    x.motionVectors = Wrap(d->motion, L"cx velocity");
    x.exposure = Wrap(d->exposure, L"cx exposure");
    // The reactive mask the accumulate reads unconditionally -- no permutation of CXFSR_FLAGS switches it on, so
    // tools/ffx/ffx_shaders.py compiles nothing new for it. transparencyAndComposition stays empty: CX marks the
    // blended class's coverage and what the beam, particle, halo and weather passes changed, which is this input's job.
    x.reactive = Wrap(d->reactive, L"cx reactive");
    x.output = Wrap(d->output, L"cx upscaled");
    x.dilatedDepth = f->backend.iface.fpGetResource(&f->backend.iface, f->shared[0]);
    x.dilatedMotionVectors = f->backend.iface.fpGetResource(&f->backend.iface, f->shared[1]);
    x.reconstructedPrevNearestDepth = f->backend.iface.fpGetResource(&f->backend.iface, f->shared[2]);
    x.jitterOffset = { d->jitterX, d->jitterY };
    x.motionVectorScale = { d->mvScaleX, d->mvScaleY };
    x.renderSize = { d->renderW, d->renderH };
    x.upscaleSize = { d->output.width, d->output.height };
    x.frameTimeDelta = d->frameMs;
    x.preExposure = 1.0f;
    x.reset = d->reset != 0;
    x.cameraNear = d->cameraNear;
    x.cameraFar = d->cameraFar;
    x.cameraFovAngleVertical = d->fovY;
    x.viewSpaceToMetersFactor = 1.0f;
    return ffxFsr3UpscalerContextDispatch(&f->ctx, &x);
}

// The context's device memory, in bytes; 0 when the backend cannot say.
uint64_t cxfsr_vram(CxFsr* f)
{
    FfxEffectMemoryUsage u = {};
    return ffxFsr3UpscalerContextGetGpuMemoryUsage(&f->ctx, &u) == FFX_OK ? u.totalUsageInBytes : 0;
}

// The dispatches AMD's backend rings its constants and descriptor sets over, for either effect.
int cxffx_ring() { return FFX_MAX_QUEUED_FRAMES; }

// FSR's jitter sequence length.
int cxfsr_phase_count(int renderW, int displayW) { return ffxFsr3UpscalerGetJitterPhaseCount(renderW, displayW); }

// Free a context once no submit can still reach it.
void cxfsr_destroy(CxFsr* f)
{
    if (!f) return;
    for (int i = 0; i < 3; i++) f->backend.iface.fpDestroyResource(&f->backend.iface, f->shared[i], 0);
    ffxFsr3UpscalerContextDestroy(&f->ctx);
    free(f->backend.scratch);
    free(f);
}

// An FfxErrorCode: 0 is a context in *out for w x h frames, with rings kernel rings and the blur's limit a fraction of h.
int cxdof_create(const CxFsrDevice* dev, uint32_t w, uint32_t h, uint32_t rings, float cocLimitFactor, CxDof** out)
{
    *out = nullptr;
    CxDof* c = (CxDof*)calloc(1, sizeof(CxDof));
    if (!c) return FFX_ERROR_OUT_OF_MEMORY;
    FfxErrorCode e = BackendCreate(dev, &c->backend);
    if (e != FFX_OK)
    {
        free(c);
        return e;
    }
    FfxDofContextDescription d = {};
    d.flags = CXDOF_FLAGS;
    d.quality = rings;
    d.resolution = { w, h };
    d.backendInterface = c->backend.iface;
    d.cocLimitFactor = cocLimitFactor;
    e = ffxDofContextCreate(&c->ctx, &d);
    if (e != FFX_OK)
    {
        free(c->backend.scratch);
        free(c);
        return e;
    }
    *out = c;
    return FFX_OK;
}

// One depth of field recorded into d->cmd; an FfxErrorCode.
int cxdof_dispatch(CxDof* c, const CxDofDispatch* d)
{
    FfxDofDispatchDescription x = {};
    x.commandList = ffxGetCommandListVK(d->cmd);
    x.color = Wrap(d->color, L"cx dof colour");
    x.depth = Wrap(d->depth, L"cx dof depth");
    x.output = Wrap(d->output, L"cx dof output");
    x.cocScale = d->cocScale;
    x.cocFocusNear = d->focusNear;
    x.cocFocusFar = d->focusFar;
    x.cocDepthA = d->depthA;
    x.cocDepthB = d->depthB;
    x.cocDepthMin = d->depthMin;
    x.cocDepthMax = d->depthMax;
    x.cocJitterX = d->jitterUvX;
    x.cocJitterY = d->jitterUvY;
    return ffxDofContextDispatch(&c->ctx, &x);
}

// Free a context once no submit can still reach it.
void cxdof_destroy(CxDof* c)
{
    if (!c) return;
    ffxDofContextDestroy(&c->ctx);
    free(c->backend.scratch);
    free(c);
}

// Free what a create made: the first `made` shared images, and the contexts that exist.
static void FgFree(CxFg* g, int made, bool of, bool fi)
{
    for (int i = 0; i < made; i++) g->backend.iface.fpDestroyResource(&g->backend.iface, g->shared[i], 0);
    if (fi) ffxFrameInterpolationContextDestroy(&g->fi);
    if (of) ffxOpticalflowContextDestroy(&g->of);
    free(g->backend.scratch);
    free(g);
}

// An FfxErrorCode: 0 is a context in *out for displayW x displayH frames, each stored as R8G8B8A8_UNORM.
int cxfg_create(const CxFsrDevice* dev, uint32_t maxRenderW, uint32_t maxRenderH, uint32_t displayW, uint32_t displayH, CxFg** out)
{
    *out = nullptr;
    CxFg* g = (CxFg*)calloc(1, sizeof(CxFg));
    if (!g) return FFX_ERROR_OUT_OF_MEMORY;
    FfxErrorCode e = BackendCreate(dev, &g->backend, 2);
    if (e != FFX_OK)
    {
        free(g);
        return e;
    }
    FfxOpticalflowContextDescription o = {};
    o.backendInterface = g->backend.iface;
    o.resolution = { displayW, displayH };
    o.flags = dev->packedDot ? FFX_OPTICALFLOW_ENABLE_PACKED_DOT_PRODUCT : 0;
    e = ffxOpticalflowContextCreate(&g->of, &o);
    if (e != FFX_OK)
    {
        FgFree(g, 0, false, false);
        return e;
    }
    FfxFrameInterpolationContextDescription d = {};
    d.flags = CXFG_FLAGS;
    d.maxRenderSize = { maxRenderW, maxRenderH };
    d.displaySize = { displayW, displayH };
    d.backBufferFormat = FFX_SURFACE_FORMAT_R8G8B8A8_UNORM;
    d.previousInterpolationSourceFormat = FFX_SURFACE_FORMAT_R8G8B8A8_UNORM;
    d.backendInterface = g->backend.iface;
    e = ffxFrameInterpolationContextCreate(&g->fi, &d);
    if (e != FFX_OK)
    {
        FgFree(g, 0, true, false);
        return e;
    }
    FfxOpticalflowSharedResourceDescriptions os = {};
    FfxFrameInterpolationSharedResourceDescriptions fs = {};
    e = ffxOpticalflowGetSharedResourceDescriptions(&g->of, &os);
    if (e == FFX_OK) e = ffxFrameInterpolationGetSharedResourceDescriptions(&g->fi, &fs);
    const FfxCreateResourceDescription* rs[5] = { &os.opticalFlowVector, &os.opticalFlowSCD, &fs.dilatedDepth, &fs.dilatedMotionVectors,
                                                  &fs.reconstructedPrevNearestDepth };
    int made = 0;
    while (made < 5 && e == FFX_OK)
    {
        e = g->backend.iface.fpCreateResource(&g->backend.iface, rs[made], 0, &g->shared[made]);
        if (e == FFX_OK) made++;
    }
    if (e != FFX_OK)
    {
        FgFree(g, made, true, true);
        return e;
    }
    *out = g;
    return FFX_OK;
}

static FfxResource FgShared(CxFg* g, int i) { return g->backend.iface.fpGetResource(&g->backend.iface, g->shared[i]); }

// A frame's dilated depth (0), dilated motion (1) or reconstructed depth (2): the upscaler's, or our own without one.
static FfxResource FgDilated(CxFg* g, CxFsr* f, int i)
{
    return f ? f->backend.iface.fpGetResource(&f->backend.iface, f->shared[i]) : FgShared(g, 2 + i);
}

// The optical flow of a frame, and its depth and motion dilated without an upscaler's, recorded into p->cmd; an
// FfxErrorCode.
int cxfg_prepare(CxFg* g, const CxFgPrepare* p)
{
    FfxOpticalflowDispatchDescription o = {};
    o.commandList = ffxGetCommandListVK(p->cmd);
    o.color = Wrap(p->hudless, L"cx fg frame without UI");
    o.opticalFlowVector = FgShared(g, 0);
    o.opticalFlowSCD = FgShared(g, 1);
    o.reset = p->reset != 0;
    o.backbufferTransferFunction = FFX_BACKBUFFER_TRANSFER_FUNCTION_SRGB;
    FfxErrorCode e = ffxOpticalflowContextDispatch(&g->of, &o);
    if (e != FFX_OK || p->fsr) return e;
    FfxFrameInterpolationPrepareDescription x = {};
    x.commandList = o.commandList;
    x.renderSize = { p->renderW, p->renderH };
    x.motionVectorScale = { p->mvScaleX, p->mvScaleY };
    x.frameTimeDelta = p->frameMs;
    x.cameraNear = p->cameraNear;
    x.cameraFar = p->cameraFar;
    x.cameraFovAngleVertical = p->fovY;
    x.viewSpaceToMetersFactor = 1.0f;
    x.frameID = g->frameId + 1;
    x.depth = Wrap(p->depth, L"cx fg depth");
    x.motionVectors = Wrap(p->motion, L"cx fg velocity");
    x.dilatedDepth = FgShared(g, 2);
    x.dilatedMotionVectors = FgShared(g, 3);
    x.reconstructedPrevDepth = FgShared(g, 4);
    return ffxFrameInterpolationPrepare(&g->fi, &x);
}

// The frame between the last one generated from and the one just prepared recorded into p->cmd; an FfxErrorCode.
int cxfg_generate(CxFg* g, const CxFgGenerate* p)
{
    const uint32_t w = p->output.width, h = p->output.height;
    FfxFrameInterpolationDispatchDescription x = {};
    x.flags = p->debugView ? FFX_FRAMEINTERPOLATION_DISPATCH_DRAW_DEBUG_VIEW : 0;
    x.commandList = ffxGetCommandListVK(p->cmd);
    x.displaySize = { w, h };
    x.renderSize = { p->renderW, p->renderH };
    x.currentBackBuffer = Wrap(p->shown, L"cx fg frame");
    x.currentBackBuffer_HUDLess = Wrap(p->hudless, L"cx fg frame without UI");
    x.previousInterpolationSource = Wrap(p->previous, L"cx fg last frame without UI");
    x.output = Wrap(p->output, L"cx fg generated");
    x.interpolationRect = { 0, 0, (int32_t)w, (int32_t)h };
    x.opticalFlowVector = FgShared(g, 0);
    x.opticalFlowSceneChangeDetection = FgShared(g, 1);
    x.opticalFlowBlockSize = 8;
    x.opticalFlowScale = { 1.0f / w, 1.0f / h };
    x.dilatedDepth = FgDilated(g, p->fsr, 0);
    x.dilatedMotionVectors = FgDilated(g, p->fsr, 1);
    x.reconstructedPrevDepth = FgDilated(g, p->fsr, 2);
    x.frameTimeDelta = p->frameMs;
    x.cameraNear = p->cameraNear;
    x.cameraFar = p->cameraFar;
    x.cameraFovAngleVertical = p->fovY;
    x.viewSpaceToMetersFactor = 1.0f;
    x.reset = p->reset != 0;
    x.backBufferTransferFunction = FFX_BACKBUFFER_TRANSFER_FUNCTION_SRGB;
    x.frameID = ++g->frameId;
    return ffxFrameInterpolationDispatch(&g->fi, &x);
}

// The device memory of both effects, in bytes; the images shared between them are not in it.
uint64_t cxfg_vram(CxFg* g)
{
    FfxEffectMemoryUsage o = {}, f = {};
    ffxOpticalflowContextGetGpuMemoryUsage(&g->of, &o);
    ffxFrameInterpolationContextGetGpuMemoryUsage(&g->fi, &f);
    return o.totalUsageInBytes + f.totalUsageInBytes;
}

// Free a context once no submit can still reach it.
void cxfg_destroy(CxFg* g)
{
    if (g) FgFree(g, 5, true, true);
}
}
