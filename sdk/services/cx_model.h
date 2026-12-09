/* cx.model (version 1): rewrite a model's meshes after CX parses it.
 *
 *   const CxModelService* md = host->service(self, "cx.model", 1);
 *   host->on(self, "model.parsed", CX_AFTER, fn, user);
 *
 * model.parsed fires once per model CX's renderer parses, before the model cache files it, with a CxModelCtx. It has
 * no work of its own: register CX_AFTER (a CX_BEFORE's CX_SKIP only skips the replace).
 *
 * Threads: it fires on the thread that parsed the model, normally the cache's loader thread, and on the game thread
 * for the engine-read fallback, so two firings (for different models) can run at once. Touch no frame or render
 * state, keep no pointer past the callback, and keep your own counters thread-safe. The model is the callback's
 * alone: nothing else reads it until the callback returns.
 *
 * Arrays: mesh_array hands a node's array in place (NULL when empty); writes go straight into the model. mesh_resize
 * replaces the array with one of `count` elements (the old ones copied, the rest zero) and returns it; every pointer
 * to the old array is dead from then on. A mesh a plugin touches (mesh_array or mesh_resize) must keep every invariant
 * it held when first touched: per-vertex arrays (normals, tangents, uv sets, colours) as long as the positions or
 * empty, indices whole triangles inside the vertices, one face per triangle whose corners are vertices. A mesh that
 * breaks one gets its model refused, so do the work in your own memory and write it back at the end.
 */
#ifndef CX_MODEL_H
#define CX_MODEL_H
#include "../cx_plugin.h"

/* Which array of a mesh. */
enum CxMeshArray
{
    CX_MESH_POSITIONS = 0, /* float[3] per vertex, model space */
    CX_MESH_NORMALS = 1,   /* float[3] per vertex, unit */
    CX_MESH_TANGENTS = 2,  /* float[4] per vertex: xyz unit, w handedness; empty when the mesh has no UVs */
    CX_MESH_UV0 = 3,       /* float[2] per vertex; UV1..UV3 follow (4..6), each empty when absent */
    CX_MESH_COLORS = 7,    /* uint32 RGBA8 per vertex, or empty */
    CX_MESH_INDICES = 8,   /* uint32, three per triangle, in face order */
    CX_MESH_FACES = 9,     /* CxModelFace, one per triangle */
};

/* A node's kind, as CX's model reader names it. */
enum CxNodeKind
{
    CX_NODE_DUMMY = 0, CX_NODE_LIGHT = 1, CX_NODE_EMITTER = 2, CX_NODE_CAMERA = 3, CX_NODE_REFERENCE = 4,
    CX_NODE_TRIMESH = 5, CX_NODE_SKIN = 6, CX_NODE_ANIMMESH = 7, CX_NODE_DANGLY = 8, CX_NODE_AABB = 9,
    CX_NODE_TRIGGER = 10,
};

/* Context of model.parsed; pass it back to the service as is. Strings are valid for the callback only. */
typedef struct CxModelCtx
{
    const char* name;   /* the name the file states inside it */
    const char* resref; /* the resref it was asked for (a walkmesh ends in ".wok") */
    int32_t nodes;      /* node count; nodes are 0..nodes-1 */
    int32_t reserved;
    void* call;         /* the host's own */
} CxModelCtx;

typedef struct CxModelNode
{
    int32_t kind;     /* CxNodeKind */
    int32_t parent;   /* node index, -1 for the root */
    int32_t has_mesh; /* the node carries a mesh the service reaches */
    int32_t render;   /* the mesh draws (render = 1) */
    int32_t walkmesh; /* the mesh was authored as a walkmesh/AABB */
    int32_t vertices, indices, faces;
} CxModelNode;

/* One triangle: its corners, smoothing group, surface id, edge-adjacent faces (-1 none) and plane. */
typedef struct CxModelFace
{
    int32_t v0, v1, v2;
    int32_t smooth_group, surface;
    int32_t adj0, adj1, adj2;
    float plane_normal[3];
    float plane_distance;
} CxModelFace;

/* A mesh's model-space bounds, its average point, bounding radius about it, and its face area. */
typedef struct CxMeshBounds
{
    float bmin[3], bmax[3], average[3];
    float radius, surface_area;
} CxMeshBounds;

typedef struct CxModelService
{
    uint32_t version, size;
    /* Fills out for node; 0, or -1 for a bad node. */
    int32_t (*node)(const CxModelCtx* ctx, int32_t node, CxModelNode* out);
    /* Copies the node's name (NUL-terminated, cut at cap-1 bytes); its full length, or -1. */
    int32_t (*node_name)(const CxModelCtx* ctx, int32_t node, char* out, int32_t cap);
    /* The node's mesh array (CxMeshArray) and its element count; NULL when empty or absent. */
    void* (*mesh_array)(const CxModelCtx* ctx, int32_t node, int32_t which, int32_t* count);
    /* Replaces the array with count elements (old ones kept, the rest zero); the new array, NULL for 0 or refused. */
    void* (*mesh_resize)(const CxModelCtx* ctx, int32_t node, int32_t which, int32_t count);
    /* Reads or writes the mesh's bounds; 0, or -1 for a node without a mesh (or a bad radius). */
    int32_t (*mesh_bounds)(const CxModelCtx* ctx, int32_t node, CxMeshBounds* out);
    int32_t (*mesh_set_bounds)(const CxModelCtx* ctx, int32_t node, const CxMeshBounds* in);
} CxModelService;

#endif
