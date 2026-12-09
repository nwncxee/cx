/* cx.grade (version 1): the vec4 the post chain's resolve hands the "grade" splice slot.
 *
 *   const CxGradeService* gr = host->service(self, "cx.grade", 1);
 *
 * The resolve (cx_resolve_f) binds no pass block, so cx.shader's parameters (uCxPlug) do not reach it. A plugin that
 * fills the "grade" slot (cx.shader splice) reads this vector there as uCxGrade instead: it is a push constant of the
 * resolve, all zero until set, so a plugin's GLSL should treat zero as neutral. set() may be called any time and is
 * cheap (no allocation); a non-finite lane resets the vector to zero.
 */
#ifndef CX_GRADE_H
#define CX_GRADE_H
#include "../cx_plugin.h"

typedef struct CxGradeService
{
    uint32_t version, size;
    void (*set)(float x, float y, float z, float w);
} CxGradeService;

#endif
