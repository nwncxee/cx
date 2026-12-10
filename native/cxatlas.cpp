// The P/Invoke surface over the vendored xatlas (native/xatlas/, MIT): one mesh in, one charted mesh out.
// Built into cx_managed.so / version.dll beside funchook (DirectPInvoke "cxatlas"); the C# side is
// managed/Alloy/MeshChart.cs. Single-threaded on purpose (XA_MULTITHREADED=0): the charter runs one mesh
// per worker call and the result has to be byte-identical across runs, which xatlas's own thread pool is not.
#include "xatlas/xatlas.h"
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// Static link (DirectPInvoke): plain C linkage, nothing exported from the shipped image.
#define CX_EXPORT extern "C"

// Mirrors CX.Alloy.MeshChart.ChartOut field for field.
struct CxChartResult
{
    void* atlas;             // opaque; cx_chart_free takes it
    const float* uv;         // 2 per output vertex, atlas TEXEL units
    const uint32_t* xref;    // output vertex -> input vertex
    const uint32_t* index;   // output index run (indexes output vertices), indexCount long
    uint32_t vertexCount, indexCount, chartCount, width, height, looseVerts;
};

// The size caps, the same numbers as MeshChart.MaxExtentTexels / MaxSurfaceTexels (keep them in step), so
// this entry is safe on its own: a server's content picks every position, and xatlas's chart images grow with
// the mesh's size in texels -- a 2000 m quad costs 354 MB and seconds, a 32 km one overran its heap.
// Widest extent on any axis, in texels: 1024 m at 8 texels a metre, three times a 32x32-tile area.
static const double kMaxExtentTexels = 8192.0;
// Most surface, in texels: 2^25, about 724 m square at 8 texels a metre.
static const double kMaxSurfaceTexels = 33554432.0;
// Widest gutter: Alloy asks for 2; anything near this is not a gutter.
static const uint32_t kMaxPadding = 64;
// Widest chart, in texels, the packer keeps: twice kMaxExtentTexels, so only a chart that unrolls to more
// than twice the mesh's own widest extent (no real model) is scaled down, instead of sizing images to it.
static const uint32_t kMaxChartSize = 16384;

// 0 ok; 1 bad input (also a non-finite position); 2 xatlas AddMesh refused; 3 no atlas came out;
// 4 the output overflowed 16-bit indexing (Alloy draws everything as GL_UNSIGNED_SHORT);
// 5 the mesh is past the size caps above.
CX_EXPORT int cx_chart(const float* pos, const float* nrm, const float* uv, uint32_t vertCount,
                       const uint16_t* idx, uint32_t idxCount, float texelsPerUnit, uint32_t padding,
                       CxChartResult* out)
{
    if (!out) return 1;
    memset(out, 0, sizeof(*out));
    if (!pos || !idx || vertCount == 0 || idxCount < 3 || idxCount % 3 != 0) return 1;
    if (!(texelsPerUnit > 0.0f) || !isfinite(texelsPerUnit) || padding > kMaxPadding) return 1;
    double lo[3] = { HUGE_VAL, HUGE_VAL, HUGE_VAL }, hi[3] = { -HUGE_VAL, -HUGE_VAL, -HUGE_VAL };
    for (uint64_t i = 0; i < (uint64_t)vertCount * 3u; i++)
    {
        if (!isfinite(pos[i])) return 1;
        uint32_t a = (uint32_t)(i % 3u);
        if (pos[i] < lo[a]) lo[a] = pos[i];
        if (pos[i] > hi[a]) hi[a] = pos[i];
    }
    for (int a = 0; a < 3; a++)
        if ((hi[a] - lo[a]) * texelsPerUnit > kMaxExtentTexels) return 5;
    // twice the area of each triangle, summed in double; an index past vertCount is AddMesh's to refuse
    double area2 = 0.0;
    for (uint32_t t = 0; t + 2 < idxCount; t += 3)
    {
        if (idx[t] >= vertCount || idx[t + 1] >= vertCount || idx[t + 2] >= vertCount) continue;
        const float* p0 = pos + idx[t] * 3u; const float* p1 = pos + idx[t + 1] * 3u; const float* p2 = pos + idx[t + 2] * 3u;
        double ux = (double)p1[0] - p0[0], uy = (double)p1[1] - p0[1], uz = (double)p1[2] - p0[2];
        double vx = (double)p2[0] - p0[0], vy = (double)p2[1] - p0[1], vz = (double)p2[2] - p0[2];
        double cx = uy * vz - uz * vy, cy = uz * vx - ux * vz, cz = ux * vy - uy * vx;
        area2 += sqrt(cx * cx + cy * cy + cz * cz);
    }
    if (area2 * 0.5 * (double)texelsPerUnit * texelsPerUnit > kMaxSurfaceTexels) return 5;
    xatlas::Atlas* atlas = xatlas::Create();
    if (!atlas) return 3;
    xatlas::MeshDecl decl;
    decl.vertexCount = vertCount;
    decl.vertexPositionData = pos; decl.vertexPositionStride = 12;
    if (nrm) { decl.vertexNormalData = nrm; decl.vertexNormalStride = 12; }
    if (uv) { decl.vertexUvData = uv; decl.vertexUvStride = 8; }
    decl.indexData = idx; decl.indexCount = idxCount; decl.indexFormat = xatlas::IndexFormat::UInt16;
    if (xatlas::AddMesh(atlas, decl) != xatlas::AddMeshError::Success) { xatlas::Destroy(atlas); return 2; }
    xatlas::ChartOptions co;
    xatlas::PackOptions po;
    po.texelsPerUnit = texelsPerUnit;
    po.padding = padding;
    po.bilinear = true;
    po.blockAlign = false;
    po.bruteForce = false;
    po.maxChartSize = kMaxChartSize;
    xatlas::Generate(atlas, co, po);
    if (atlas->meshCount != 1 || atlas->width == 0 || atlas->height == 0) { xatlas::Destroy(atlas); return 3; }
    const xatlas::Mesh& m = atlas->meshes[0];
    if (m.vertexCount == 0) { xatlas::Destroy(atlas); return 3; }
    if (m.vertexCount > 65535) { xatlas::Destroy(atlas); return 4; }
    // a vertex in no chart is one no kept face references (loose or degenerate): it takes uv 0, the
    // mesh charts. The faces xatlas kept all have a chart; a whole mesh refused for a loose vertex was
    // the statue that never baked (#674 live).
    // malloc, not new: with XA_MULTITHREADED=0 xatlas needs no libstdc++ and neither does this file.
    uint32_t loose = 0;
    float* uvs = (float*)malloc(sizeof(float) * (size_t)m.vertexCount * 2u);
    uint32_t* xref = (uint32_t*)malloc(sizeof(uint32_t) * (size_t)m.vertexCount);
    if (!uvs || !xref) { free(uvs); free(xref); xatlas::Destroy(atlas); return 3; }
    for (uint32_t i = 0; i < m.vertexCount; i++)
    {
        bool in = m.vertexArray[i].atlasIndex >= 0;
        if (!in) loose++;
        uvs[i * 2] = in ? m.vertexArray[i].uv[0] : 0.0f; uvs[i * 2 + 1] = in ? m.vertexArray[i].uv[1] : 0.0f;
        xref[i] = m.vertexArray[i].xref;
    }
    out->atlas = atlas; out->uv = uvs; out->xref = xref; out->index = m.indexArray;
    out->vertexCount = m.vertexCount; out->indexCount = m.indexCount; out->chartCount = m.chartCount;
    out->width = atlas->width; out->height = atlas->height; out->looseVerts = loose;
    return 0;
}

CX_EXPORT void cx_chart_free(CxChartResult* r)
{
    if (!r) return;
    free((void*)r->uv); free((void*)r->xref);
    if (r->atlas) xatlas::Destroy((xatlas::Atlas*)r->atlas);
    memset(r, 0, sizeof(*r));
}
