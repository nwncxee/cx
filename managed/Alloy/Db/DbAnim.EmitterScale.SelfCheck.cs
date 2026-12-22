using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>A lightsaber's blade against its hilt: one long sprite centred 0.66 up the weapon and 1.21 long, so it
    /// starts 0.055 from the hand (the SWLOR weapon models' own numbers). Whatever scales the hilt moves that start
    /// by the same factor. Oracle: 0.055 times the scale, by hand.</summary>
    private static void EmitterScale(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId wearer = Subject(Chain(), scene, out int body);
        SceneDb.ObjPos[wearer.Index] = new Vector3(10f, 0f, 0f);
        SceneDb.ObjRot[wearer.Index] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.7f);
        Moved(wearer.Index);
        ComposeObject(wearer);

        int hand = body + 2;
        DbId saber = Subject(Saber(), scene, out int hilt);
        SceneDb.ObjAttachTo[saber.Index] = wearer;
        SceneDb.ObjAttachPart[saber.Index] = hand;
        BladeStart(check, saber, hilt, 0.055f, "on an unscaled wearer the blade starts inside the hilt");

        SetVisualScale(wearer, 1.15f, 0f);
        BladeStart(check, saber, hilt, 0.06325f, "a wearer scaled up by 1.15 does not push the blade off the hilt");

        SetVisualScale(wearer, 0.5f, 0f);
        BladeStart(check, saber, hilt, 0.0275f, "a wearer scaled to a half does not pull the blade through the hand");

        SetVisualScale(wearer, 1.15f, 0f);
        SceneDb.ObjScale[saber.Index] = 0.9f;
        BladeStart(check, saber, hilt, 0.056925f, "the weapon's own scale and its wearer's multiply");

        // The same piece appended into the wearer's own part tree, on a creature the game scaled by 2.
        SetVisualScale(wearer, 1f, 0f);
        SceneDb.ObjScale[saber.Index] = 1f;
        SceneDb.ObjScale[wearer.Index] = 2f;
        SceneDb.ObjSeamFlags[saber.Index] |= (uint)SeamFlag.Composed;
        Moved(wearer.Index);
        BladeStart(check, saber, hilt, 0.11f, "a grafted piece's blade takes its creature's scale");

        SceneDb.ObjSeamFlags[saber.Index] &= ~(uint)SeamFlag.Composed;
        Drop(saber);
        Drop(wearer);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>Compose, then measure hand to blade start in all three emitter fills: the full one, the draw's and the
    /// simulation's.</summary>
    private static void BladeStart(Checker check, DbId saber, int hilt, float want, string what)
    {
        ComposeObject(SceneDb.ObjAttachTo[saber.Index]);
        ComposeObject(saber);
        int blade = hilt + 2;
        Vector3 hand = Translation(SceneDb.PartWorld[hilt]), centre = Translation(SceneDb.PartWorld[blade]);
        Emitter full = default, draw = default, sim = default;
        bool filled = EmitterSim.FillDb(blade, ref full) && EmitterSim.FillDbForRender(blade, ref draw)
                      && EmitterSim.CullDbFast(blade, saber, centre, out EmitterSim.EmitterPre pre)
                      && EmitterSim.FillDbForSim(in pre, ref sim);
        check.Expect(filled, "the blade's emitter fills");
        float reach = Vector3.Distance(centre, hand);
        float a = reach - 1.21f * full.Scale / 2f, b = reach - 1.21f * draw.Scale / 2f, c = reach - 1.21f * sim.Scale / 2f;
        check.Expect(MathF.Abs(a - want) < 1e-4f && MathF.Abs(b - want) < 1e-4f && MathF.Abs(c - want) < 1e-4f,
                     $"{what} (starts at {a:F4} / {b:F4} / {c:F4}, want {want:F4})");
    }

    /// <summary>A hilt whose tip carries the blade: a fountain drawing one 0.2 by 1.21 sprite.</summary>
    private static ModelDef Saber()
    {
        static ControllerTrack Key(int type, float v)
            => new() { Type = type, Columns = 1, Times = new[] { 0f }, Values = new[] { v } };
        var m = new ModelDef { Name = "cx_selfcheck_saber", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "hilt", Index = 1, Parent = 0, Children = new[] { 2 }, Kind = NodeKind.Dummy },
            new NodeDef
            {
                Name = "blade", Index = 2, Parent = 1, Children = Array.Empty<int>(), Kind = NodeKind.Emitter,
                Position = new Vector3(0f, 0.66f, 0f),
                Emitter = new EmitterDef { Update = "Fountain", Render = "Billboard_to_Local_Z", Blend = "Lighten" },
                Controllers = new[]
                {
                    Key(Ctl.EmBirthRate, 60f), Key(Ctl.EmLifeExp, 0.05f), Key(Ctl.EmYSize, 1.93f),
                    Key(Ctl.EmSizeStart, 0.2f), Key(Ctl.EmSizeEnd, 0.2f),
                    Key(Ctl.EmSizeStartY, 1.21f), Key(Ctl.EmSizeEndY, 1.21f),
                },
            },
        };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;
        return m;
    }
}
