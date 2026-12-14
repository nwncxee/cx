using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// What scene light does to a lit particle (E1-E6). Oracle: in stock <c>PartEmitter::RenderEmitter</c>,
/// untinted emitters draw unlit (factor 1, so light past 1 only adds), while <c>m_isTinted</c> emitters
/// (e.g. <c>fx_step_dust</c>, smoke, debris) multiply by <c>LightManager::GetEmitterLighting</c> and
/// darken naturally down to 0 in dim, night, and shadowed areas.
/// </summary>
internal static partial class GpuGolden
{
    private static void ParticleLightSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string part = Function(ShaderSource.Get("cx_part_vmain.glsl"), "vec3 CxPartLight(");
        string floor = Function(ShaderSource.Get("cx_lightfrag.glsl"), "vec3 CxLitFloor(");
        check.Expect(part.Length > 0 && floor.Length > 0, "particle light: cx_part_vmain declares CxPartLight");
        if (part.Length == 0 || floor.Length == 0) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + floor + part + CaseBlocks(4, 3) + """
            void main()
            {
                int i = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                vec3 r = CxPartLight(vec3(uIn[i], uIn[i + 1], uIn[i + 2]), uIn[i + 3] > 0.5);
                uOut[o] = r.x; uOut[o + 1] = r.y; uOut[o + 2] = r.z;
            }
            """, "golden particle light");
        // Untinted (E1-E3): dim night forest, no light, bright orange torch.
        // Tinted (E4-E6, m_isTinted=1): dim night forest, negative/zero light, bright orange torch.
        float[] cases =
        [
            0.08f, 0.12f, 0.06f, 0f,
            0f,    0f,    0f,    0f,
            2.0f,  1.2f,  0.4f,  0f,
            0.08f, 0.12f, 0.06f, 1f,
            -0.2f, 0f,    0f,    1f,
            2.0f,  1.2f,  0.4f,  1f,
        ];
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 6, cases, 18, "golden particle light");
        vk.Destroy(pipe);
        check.Expect(got != null, "particle light: the stage was refused (logged above)");
        if (got == null) return;
        log.Info(FormattableString.Invariant(
            $"GpuGolden: particle light untinted dim ({got[0]:F3}, {got[1]:F3}, {got[2]:F3}) dark ({got[3]:F3}, {got[4]:F3}, {got[5]:F3}) torch ({got[6]:F3}, {got[7]:F3}, {got[8]:F3}) | tinted dim ({got[9]:F3}, {got[10]:F3}, {got[11]:F3}) dark ({got[12]:F3}, {got[13]:F3}, {got[14]:F3}) torch ({got[15]:F3}, {got[16]:F3}, {got[17]:F3})"));

        // Given an untinted lit particle in an area whose ambient, sun and point light sum below 1, as a forest at night
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then the factor is 1 in every channel: the particle draws as the stock client draws it
        check.Expect(Near(got[0], 1f) && Near(got[1], 1f) && Near(got[2], 1f),
                     FormattableString.Invariant($"E1: a dim area darkens an untinted lit particle ({got[0]:F3}, {got[1]:F3}, {got[2]:F3})"));

        // Given an untinted lit particle where no light reaches it at all
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then the factor is still 1: light never hides an untinted particle
        check.Expect(Near(got[3], 1f) && Near(got[4], 1f) && Near(got[5], 1f),
                     FormattableString.Invariant($"E2: no light hides an untinted lit particle ({got[3]:F3}, {got[4]:F3}, {got[5]:F3})"));

        // Given an untinted lit particle beside a torch whose light sums past 1 in red and green
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then those channels take the light and the blue one stays at 1
        check.Expect(Near(got[6], 2.0f) && Near(got[7], 1.2f) && Near(got[8], 1f),
                     FormattableString.Invariant($"E3: a torch does not brighten and tint an untinted lit particle ({got[6]:F3}, {got[7]:F3}, {got[8]:F3})"));

        // Given an m_isTinted lit particle (such as fx_step_dust) in a dim night area
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then it keeps the dim scene lighting instead of clamping up to 1
        check.Expect(Near(got[9], 0.08f) && Near(got[10], 0.12f) && Near(got[11], 0.06f),
                     FormattableString.Invariant($"E4: a dim area does not darken a tinted particle ({got[9]:F3}, {got[10]:F3}, {got[11]:F3})"));

        // Given an m_isTinted lit particle in pitch darkness or under a subtractive light
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then it floors at 0 (never negative, never glowing at 1)
        check.Expect(Near(got[12], 0f) && Near(got[13], 0f) && Near(got[14], 0f),
                     FormattableString.Invariant($"E5: pitch darkness does not floor a tinted particle at 0 ({got[12]:F3}, {got[13]:F3}, {got[14]:F3})"));

        // Given an m_isTinted lit particle beside a warm orange torch
        // When the vertex stage turns the light rig into the particle's colour factor
        // Then every channel follows the torch's actual rig (including dimmed blue)
        check.Expect(Near(got[15], 2.0f) && Near(got[16], 1.2f) && Near(got[17], 0.4f),
                     FormattableString.Invariant($"E6: a torch does not light a tinted particle faithfully ({got[15]:F3}, {got[16]:F3}, {got[17]:F3})"));
    }
}
