using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class Particles
{
    /// <summary>The Vulkan pass's sort scratch: distance keys and record indices, grown with the frame's particles.</summary>
    private sealed class PartVkState
    {
        public float[] Keys = new float[MinRecs];
        public uint[] Vals = new uint[MinRecs];
        public NativeBuffer<ParticleRec> Upload;
        /// <summary>Records <see cref="Upload"/> holds for the frame last staged.</summary>
        public int Packed;
    }

    private static PartVkState _vk = new();

    /// <summary>One draw group as the Vulkan pass issues it.</summary>
    internal readonly record struct VkGroup(int Start, int Parts, int Cls, bool Cull, uint Tex, float Emissive)
    {
        /// <summary>The number of the look its material gives it (<see cref="VkLook"/>), 0 for none.</summary>
        internal int Look => LookAt(Emissive);
    }

    /// <summary>The alpha-blended class: sorted back to front, blended over, lit when <see cref="Lit"/> holds.</summary>
    internal const int VkBlend = ClsBlend;
    /// <summary>The additive class, and the punch-through one that writes depth.</summary>
    internal const int VkAdd = ClsAdd, VkPunch = ClsPunch;
    /// <summary>The class draws into the display-space glow layer, as the stock client adds it to its 8-bit target,
    /// and not into the linear scene: the additive class alone.</summary>
    internal static bool VkInGlow(int cls) => cls == VkAdd;
    /// <summary>Class <paramref name="cls"/>'s colour is in the upscaler's input, so its reactive and velocity count there.
    /// A jittered frame (<paramref name="jittered"/>) resolves the glow layer on its own, so that class claims no share.</summary>
    internal static bool VkFeedsUpscaler(int cls, bool jittered) => !(jittered && VkInGlow(cls));
    /// <summary>The alpha cut of the punch-through class and of every other.</summary>
    internal const float VkPunchCut = PunchDiscard, VkNoCut = NoDiscard;

    /// <summary>The Vulkan pass draws particles: switched on and not stood down. Off, it builds nothing.</summary>
    internal static bool VkOn => !_off && Enabled.V;

    /// <summary>The pass's staging for the Vulkan frame: the records built, the draw-order list filled with the blended
    /// groups sorted back to front on the CPU (GL's compute sort, same key), and every emitter stamped as drawn.
    /// The particles placed; 0 = nothing to draw. ponytail: a CPU sort, a few thousand keys a frame at most.</summary>
    internal static int StageVk(Matrix4x4* view, bool lightingOn, out Vector3 eye, out bool lit, out int groups)
    {
        _frame++;
        eye = default; lit = false; groups = 0;
        PartTableState st = _st;
        if (!VkOn || st.OrderN == 0) return 0;
        int at = Build(view, lightingOn, out eye, out lit, out groups);
        if (at == 0) return 0;
        PartVkState s = _vk;
        if (s.Upload.Length < at && !s.Upload.Grow(_idx.Length)) return 0;
        for (int i = 0; i < st.DrawN; i++)
            for (int j = 0; j < st.Wrote[i]; j++)
                _idx[(int)st.Span[i * 4 + 2] + j] = st.Span[i * 4] + (uint)j;
        for (int gi = 0; gi < groups; gi++)
        {
            int n = st.GParts[gi], from = st.GStart[gi];
            if (!Sort.V || !WillSort(st.GCls[gi], n)) continue;
            if (s.Keys.Length < n) { s.Keys = new float[n * 2]; s.Vals = new uint[n * 2]; }
            ReadOnlySpan<ParticleRec> recs = _recs.Span;
            for (int k = 0; k < n; k++)
            {
                uint r = _idx[from + k];
                Vector3 d = recs[(int)r].Centre - eye;
                s.Keys[k] = -d.LengthSquared();
                s.Vals[k] = r;
            }
            Array.Sort(s.Keys, s.Vals, 0, n);
            for (int k = 0; k < n; k++) _idx[from + k] = s.Vals[k];
            _sorted++;
        }
        for (int i = 0; i < st.DrawN; i++)
            if (st.Wrote[i] > 0) { st.Tab[st.SSlot[st.Draw[i]]].IssuedGen = AlloyRenderer.PassGen; _emitters++; }
        _groups += groups;
        s.Packed = PackVkRecords(_recs.Span, _idx.Span[..at], s.Upload.Span).Length;
        return at;
    }

    /// <summary>This frame's records, packed in draw order, as the vertex stage indexes them.</summary>
    internal static ReadOnlySpan<ParticleRec> VkRecords => _vk.Upload.Span[.._vk.Packed];

    /// <summary>Gather the sorted records once for both colour and motion. The CPU keeps its persistent
    /// emitter slots for motion history. On the GPU each draw-list entry indexes its packed position.</summary>
    private static ReadOnlySpan<ParticleRec> PackVkRecords(ReadOnlySpan<ParticleRec> history,
                                                          Span<uint> order, Span<ParticleRec> upload)
    {
        for (int i = 0; i < order.Length; i++)
        {
            upload[i] = history[(int)order[i]];
            order[i] = (uint)i;
        }
        return upload[..order.Length];
    }

    /// <summary>This frame's draw-order list, <paramref name="at"/> entries.</summary>
    internal static ReadOnlySpan<uint> VkIndices(int at) => _idx.Span[..at];

    /// <summary>Draw group <paramref name="gi"/>: a DB emitter's texture is its registry name, an engine emitter's
    /// none (it draws the stand-in, counted by the caller).</summary>
    internal static VkGroup VkGroupAt(int gi)
    {
        PartTableState st = _st;
        return new(st.GStart[gi], st.GParts[gi], st.GCls[gi], st.GCull[gi] != 0,
                   st.GDb[gi] ? (uint)(nint)st.GTexObj[gi] : 0u, st.GEmis[gi]);
    }

    /// <summary><c>/particles soft</c>, <c>shadows</c> and <c>viz</c>, for the Vulkan pass.</summary>
    internal static bool SoftOn => Soft.V;
    internal static bool ShadowsOn => Shadows.V;
    internal static int VizMode => Viz.V;
    /// <summary><c>particles.sampler</c>: every particle texture through the pass's own un-mipmapped clamp sampler.</summary>
    internal static bool OwnedSampler => Sampler.Boot;
}
