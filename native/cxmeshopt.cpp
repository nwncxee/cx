// The P/Invoke surface over vendored meshoptimizer (native/meshoptimizer/, MIT):
// vertex-cache/overdraw/fetch optimization and fast QEM/sloppy LOD simplification with no 87k-tri ceiling.
// Built into cx_managed.so / version.dll beside xatlas (DirectPInvoke "cxmeshopt"). Compiled with
// -fno-exceptions -fno-rtti -DMESHOPTIMIZER_ALLOC_EXPORT and backed by malloc/free so it needs no libstdc++.
#ifndef MESHOPTIMIZER_ALLOC_EXPORT
#define MESHOPTIMIZER_ALLOC_EXPORT
#endif
#define MESHOPTIMIZER_NO_WRAPPERS
#include "meshoptimizer/meshoptimizer.h"

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define CX_EXPORT extern "C"

static void* MESHOPTIMIZER_ALLOC_CALLCONV cx_meshopt_alloc(size_t size)
{
    return malloc(size);
}

static void MESHOPTIMIZER_ALLOC_CALLCONV cx_meshopt_free(void* ptr)
{
    free(ptr);
}

meshopt_Allocator::Storage& meshopt_Allocator::storage()
{
    static Storage s = { cx_meshopt_alloc, cx_meshopt_free };
    return s;
}

static bool cx_validate_indices(const uint16_t* idx, uint32_t idxCount, uint32_t vertCount)
{
    if (!idx || idxCount < 3 || (idxCount % 3u) != 0 || vertCount == 0 || vertCount > 65536u)
        return false;
    for (uint32_t i = 0; i < idxCount; i++)
        if ((uint32_t)idx[i] >= vertCount) return false;
    return true;
}

static bool cx_validate_pos(const float* pos, uint32_t vertCount)
{
    if (!pos) return false;
    for (uint64_t i = 0; i < (uint64_t)vertCount * 3u; i++)
        if (!isfinite(pos[i])) return false;
    return true;
}

// Reorder a triangle index run for GPU post-transform vertex cache and (when pos != NULL and
// overdrawThreshold > 0) pixel overdraw. Supports in-place (dst == src). Returns 1 on success, 0 on refusal.
CX_EXPORT int cx_meshopt_optimize_indices(uint16_t* dst, const uint16_t* src, uint32_t idxCount,
                                          const float* pos, uint32_t vertCount, float overdrawThreshold)
{
    if (!dst || !cx_validate_indices(src, idxCount, vertCount)) return 0;
    if (pos && overdrawThreshold > 0.0f && !cx_validate_pos(pos, vertCount)) pos = NULL;

    uint32_t* tmpA = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    uint32_t* tmpB = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    if (!tmpA || !tmpB)
    {
        free(tmpA);
        free(tmpB);
        return 0;
    }

    for (uint32_t i = 0; i < idxCount; i++) tmpA[i] = src[i];
    meshopt_optimizeVertexCache(tmpB, tmpA, idxCount, vertCount);

    const uint32_t* finalIdx = tmpB;
    if (pos && overdrawThreshold > 0.0f && isfinite(overdrawThreshold))
    {
        meshopt_optimizeOverdraw(tmpA, tmpB, idxCount, pos, vertCount, sizeof(float) * 3u, overdrawThreshold);
        finalIdx = tmpA;
    }

    for (uint32_t i = 0; i < idxCount; i++) dst[i] = (uint16_t)finalIdx[i];
    free(tmpA);
    free(tmpB);
    return 1;
}

// Reorder a static interleaved vertex buffer for vertex-fetch cache locality based on LOD0 (idx0),
// remapping idx0 (and optional LOD1/LOD2 runs idx1/idx2) in place. Keeps vertexCount unchanged so
// every vertex slot stays addressable. dstVerts must not alias srcVerts. Returns 1 on success, 0 on refusal.
CX_EXPORT int cx_meshopt_optimize_vertex_fetch(void* dstVerts,
                                               uint16_t* idx0, uint32_t n0,
                                               uint16_t* idx1, uint32_t n1,
                                               uint16_t* idx2, uint32_t n2,
                                               const void* srcVerts, uint32_t vertCount, uint32_t vertexStrideBytes)
{
    if (!dstVerts || !srcVerts || dstVerts == srcVerts || vertexStrideBytes == 0) return 0;
    if (!cx_validate_indices(idx0, n0, vertCount)) return 0;
    if (idx1 && n1 > 0 && !cx_validate_indices(idx1, n1, vertCount)) return 0;
    if (idx2 && n2 > 0 && !cx_validate_indices(idx2, n2, vertCount)) return 0;

    uint32_t* u0 = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)n0);
    uint32_t* remap = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)vertCount);
    if (!u0 || !remap)
    {
        free(u0);
        free(remap);
        return 0;
    }

    for (uint32_t i = 0; i < n0; i++) u0[i] = idx0[i];
    size_t unique = meshopt_optimizeVertexFetchRemap(remap, u0, n0, vertCount);

    // Keep unreferenced vertices packed at the tail so vertexCount and every secondary index run remain valid.
    uint32_t next = (uint32_t)unique;
    for (uint32_t v = 0; v < vertCount; v++)
    {
        if (remap[v] == ~0u) remap[v] = next++;
    }

    const uint8_t* srcBytes = (const uint8_t*)srcVerts;
    uint8_t* dstBytes = (uint8_t*)dstVerts;
    for (uint32_t v = 0; v < vertCount; v++)
        memcpy(dstBytes + (size_t)remap[v] * vertexStrideBytes,
               srcBytes + (size_t)v * vertexStrideBytes,
               vertexStrideBytes);

    for (uint32_t i = 0; i < n0; i++) idx0[i] = (uint16_t)remap[idx0[i]];
    if (idx1 && n1 > 0)
        for (uint32_t i = 0; i < n1; i++) idx1[i] = (uint16_t)remap[idx1[i]];
    if (idx2 && n2 > 0)
        for (uint32_t i = 0; i < n2; i++) idx2[i] = (uint16_t)remap[idx2[i]];

    free(u0);
    free(remap);
    return 1;
}

// Simplify a 16-bit indexed mesh with meshopt_simplify (or meshopt_simplifyWithAttributes when uv != NULL),
// then optimize the surviving index run for vertex cache and overdraw. Returns surviving index count (0 = failed).
CX_EXPORT uint32_t cx_meshopt_simplify(const uint16_t* idx, uint32_t idxCount,
                                       const float* pos, uint32_t vertCount,
                                       const float* uv,
                                       uint32_t targetIdxCount, float targetError, uint32_t options,
                                       uint16_t* outIdx, uint32_t outCap, float* outError)
{
    if (outError) *outError = 0.0f;
    if (!outIdx || outCap < idxCount) return 0;
    if (!cx_validate_indices(idx, idxCount, vertCount) || !cx_validate_pos(pos, vertCount)) return 0;
    if (!(targetError >= 0.0f) || !isfinite(targetError)) return 0;

    bool useUv = uv != NULL;
    if (useUv)
    {
        for (uint64_t i = 0; i < (uint64_t)vertCount * 2u; i++)
        {
            if (!isfinite(uv[i])) { useUv = false; break; }
        }
    }

    uint32_t* in32 = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    uint32_t* out32 = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    if (!in32 || !out32)
    {
        free(in32);
        free(out32);
        return 0;
    }

    for (uint32_t i = 0; i < idxCount; i++) in32[i] = idx[i];

    float err = 0.0f;
    size_t got = 0;
    if (useUv)
    {
        static const float kUvWeights[2] = { 0.5f, 0.5f };
        got = meshopt_simplifyWithAttributes(out32, in32, idxCount,
                                             pos, vertCount, sizeof(float) * 3u,
                                             uv, sizeof(float) * 2u, kUvWeights, 2u,
                                             NULL, targetIdxCount, targetError, options, &err);
    }
    else
    {
        got = meshopt_simplify(out32, in32, idxCount,
                               pos, vertCount, sizeof(float) * 3u,
                               targetIdxCount, targetError, options, &err);
    }

    if (outError) *outError = err;
    if (got < 3 || (got % 3u) != 0 || got > outCap)
    {
        free(in32);
        free(out32);
        return 0;
    }

    meshopt_optimizeVertexCache(in32, out32, got, vertCount);
    meshopt_optimizeOverdraw(out32, in32, got, pos, vertCount, sizeof(float) * 3u, 1.05f);
    for (size_t i = 0; i < got; i++) outIdx[i] = (uint16_t)out32[i];

    free(in32);
    free(out32);
    return (uint32_t)got;
}

// Spatial-grid sloppy simplification for disconnected leaf-card foliage soup at far LOD2 / shadow distance,
// followed by vertex cache + overdraw optimization. Returns surviving index count (0 = failed).
CX_EXPORT uint32_t cx_meshopt_simplify_sloppy(const uint16_t* idx, uint32_t idxCount,
                                              const float* pos, uint32_t vertCount,
                                              uint32_t targetIdxCount, float targetError,
                                              uint16_t* outIdx, uint32_t outCap, float* outError)
{
    if (outError) *outError = 0.0f;
    if (!outIdx || outCap < idxCount) return 0;
    if (!cx_validate_indices(idx, idxCount, vertCount) || !cx_validate_pos(pos, vertCount)) return 0;
    if (!(targetError >= 0.0f) || !isfinite(targetError)) return 0;

    uint32_t* in32 = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    uint32_t* out32 = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)idxCount);
    if (!in32 || !out32)
    {
        free(in32);
        free(out32);
        return 0;
    }

    for (uint32_t i = 0; i < idxCount; i++) in32[i] = idx[i];
    float err = 0.0f;
    size_t got = meshopt_simplifySloppy(out32, in32, idxCount,
                                        pos, vertCount, sizeof(float) * 3u,
                                        NULL, targetIdxCount, targetError, &err);
    if (outError) *outError = err;
    if (got < 3 || (got % 3u) != 0 || got > outCap)
    {
        free(in32);
        free(out32);
        return 0;
    }

    meshopt_optimizeVertexCache(in32, out32, got, vertCount);
    meshopt_optimizeOverdraw(out32, in32, got, pos, vertCount, sizeof(float) * 3u, 1.05f);
    for (size_t i = 0; i < got; i++) outIdx[i] = (uint16_t)out32[i];

    free(in32);
    free(out32);
    return (uint32_t)got;
}
