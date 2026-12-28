using System;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Effect materials: a <c>.mtr</c> that says <c>CxEffect</c> gives an emitter's particles a look of their own
/// (<see cref="EffectLook"/>), drawn by a program of their own into the linear scene. The emitter still says how many there
/// are, where they go, how large they are and for how long. The material is the one of the texture the emitter names, as for
/// <c>fEmissive</c>.
/// </summary>
internal static unsafe partial class Particles
{
    /// <summary>The looks in use, numbered from 1; an area's end empties it.</summary>
    private sealed class Looks
    {
        /// <summary>Different looks at once. Past it an emitter draws as in vanilla.</summary>
        internal const int Max = 1024;
        private EffectLook[] _all = new EffectLook[16];
        private int _n;
        private bool _said;

        internal ref readonly EffectLook this[int number] => ref _all[number - 1];
        internal void Clear() => _n = 0;

        /// <summary>The number of <paramref name="look"/>, 0 where there is no room for another. Cold: once an emitter.</summary>
        internal int Number(in EffectLook look)
        {
            for (int i = 0; i < _n; i++)
                if (EffectLook.Same(in _all[i], in look)) return i + 1;
            if (_n == Max)
            {
                if (!_said) _log?.Always($"Particles: more than {Max} different effect materials in one area -- the emitters past them draw as in vanilla");
                _said = true;
                return 0;
            }
            if (_n == _all.Length) _all = GrowArr(_all, _n, _n * 2);
            _all[_n++] = look;
            return _n;
        }
    }

    /// <summary>With their program refused, an emitter draws as if its material did not ask.</summary>
    internal static bool EffectsDraw => !AlloyRenderer.VkPartEffectsRefused;

    /// <summary>The number of the look that <paramref name="drawn"/>, an <see cref="Emit.Emissive"/>, stands for; 0 for none.</summary>
    private static int LookAt(float drawn) => drawn < 0f ? (int)-drawn : 0;

    /// <summary>Look <paramref name="number"/>, from 1.</summary>
    internal static ref readonly EffectLook VkLook(int number) => ref _st.Looks[number];

    /// <summary>Does look <paramref name="number"/> make balls of gas, which read no texture?</summary>
    private static bool IsGas(int number) => VkLook(number).Volume.X > 0f;

    /// <summary>Puts this pass's emitters in the order that balls of gas ask for (<c>order_round_gas</c>) and marks those behind
    /// one. False, and the engine's order kept, where there is none.</summary>
    private static bool OrderRoundGas()
    {
        PartTableState st = _st;
        bool any = false;
        for (int i = 0; i < st.OrderN && !any; i++) any = st.Order[i] < st.TabN && st.Tab[st.Order[i]].Emissive < 0f && IsGas(LookAt(st.Tab[st.Order[i]].Emissive));
        if (!any) return false;
        for (int i = 0; i < st.OrderN; i++)
        {
            int s = st.Order[i], look = s < st.TabN ? LookAt(st.Tab[s].Emissive) : 0;
            st.Keys[i] = EmitterSim.DrawKeyOf(s < st.TabN ? st.Tab[s].Part : -1, s);
            st.Keys[i].Pad0 = (short)(look > 0 && IsGas(look) ? 1 : 0);
        }
        fixed (EmitterSim.NativeDrawKey* keys = st.Keys)
            if (EmitterSim.cxrs_emitter_order_round_gas(keys, (nuint)st.OrderN) == 0) return false;
        for (int i = 0; i < st.OrderN; i++) (st.Order[i], st.Behind[i]) = ((int)st.Keys[i].Slot, st.Keys[i].Pad0 != 0);
        return true;
    }

    /// <summary>The number of the look that adds an emitter's own light to the scene, <paramref name="emissive"/> times.</summary>
    private static int GlowNumber(float emissive)
        => _st.Looks.Number(new EffectLook { Body = new(emissive, 0f, 1f, 0f), Size = System.Numerics.Vector2.One });

    /// <summary>What part <paramref name="part"/>'s emitter draws with: its look's number below zero, or its <c>fEmissive</c>.
    /// <paramref name="settled"/> as <see cref="EmissiveOfPart"/> has it.</summary>
    private static float DrawnOfPart(int part, out bool settled)
    {
        float emissive = EmissiveOfPart(part, out settled);
        string name = MaterialOfPart(part);
        if (name.Length == 0 || MtrDef.Resolve(name) is not { } mtr) return emissive;
        bool adds = SceneDb.PartModel[part]!.Nodes[SceneDb.PartNode[part]].Emitter!.BlendType == 2;
        return mtr.Effect(adds, out EffectLook look) && _st.Looks.Number(in look) is > 0 and int k ? -k : emissive;
    }
}
