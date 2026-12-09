/* cx.creature (version 1): the creatures standing near a point, as CX's scene database holds them.
 *
 *   const CxCreatureService* cr = host->service(self, "cx.creature", 1);
 *
 * nearby(x, y, radius, out, cap) writes up to cap creatures whose position lies within radius metres of (x, y),
 * horizontally, and returns how many it wrote; with more in range it keeps the nearest. A creature is the body CX
 * draws for it in the scene the player's area is in: a visible model hanging from nothing (a head, a held weapon or a
 * mount's rider piece is part of a body, not one), with a hit box. Bodies the game has faded out are not drawn and are
 * not listed.
 *
 * Velocity is CX's own: the position change since the body's previous sample (any caller's), over the time between,
 * so call it once a frame from one place. CX_CREATURE_FRESH marks a body with no usable previous sample (first seen,
 * or not sampled for 0.5 s): its velocity is 0. A second call inside the same millisecond keeps the velocity.
 *
 * Not offered: whether a creature stands in water. CX reads no per-frame wading state; a plugin that needs one tests the
 * position against the ground it knows (cx.snow walk_faces carries each walkmesh face's surfacemat.2da row).
 *
 * Cheap enough for a hot point: no allocation, no lock. Main/render thread only (where frame points and record
 * callbacks run).
 */
#ifndef CX_CREATURE_H
#define CX_CREATURE_H
#include "../cx_plugin.h"

#define CX_CREATURE_FRESH 1 /* no previous sample: the velocity is 0 */

typedef struct CxCreature
{
    uint32_t id;       /* the body's scene id: stable while it lives, reused after */
    int32_t flags;     /* CX_CREATURE_* */
    float x, y, z;     /* the body's root position, metres (z is where it stands) */
    float vx, vy, vz;  /* its velocity, metres a second */
    float radius;      /* half the larger horizontal side of its hit box, metres (0.1..6) */
    float height;      /* its hit box's height, metres */
} CxCreature;

typedef struct CxCreatureService
{
    uint32_t version, size;
    int32_t (*nearby)(float x, float y, float radius, CxCreature* out, int32_t cap);
} CxCreatureService;

#endif
