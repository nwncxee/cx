using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Services.Anim;
using CX.Services.Camera;

namespace CX.Services.Nui;

/// <summary>Where a creature's head is, for a view that frames the face (<c>fitface</c>). A height slice finds it on what stands upright; a dragon's,
/// a cow's or a spider's is elsewhere, so the head is the node its <c>appearance.2da</c> row names, else one with <c>head</c> in its name.</summary>
internal static class NuiModelFace
{
    /// <summary>How much of what is round the head shows, as a multiple of the head's own box.</summary>
    private const float Room = 1.5f;
    /// <summary>What a head object may measure on its longest side, in metres.</summary>
    private const float MinHead = 0.05f, MaxHead = 3f;

    /// <summary>The box round the head of the doll <paramref name="gob"/> as it stands, in the doll's own space. Null while the scene has no such body yet, false when its
    /// model has no head to measure. Cold.</summary>
    internal static bool? Of(IntPtr gob, int appearance, out Vector3 min, out Vector3 max)
    {
        min = max = default;
        DbId o = PoseRig.Obj(gob);
        if (!SceneDb.Objects.Valid(o) || SceneDb.ObjModel[o.Index] is not { } model || SceneDb.ObjPartCount[o.Index] <= 0) return null;
        int head = Head(model, RigMap.Head(appearance).Text, out min, out max);
        if (head < 0) return false;
        int first = SceneDb.ObjPartFirst[o.Index], n = SceneDb.ObjPartCount[o.Index];
        for (int p = first; p < first + n; p++)
        {
            if (SceneDb.PartNode[p] != head || !ReferenceEquals(SceneDb.PartModel[p], model)) continue;
            Vector3 moved = DbAnim.SampledPos(p, StandingHead.Stance(model, out float scale), 0f, scale) - DbAnim.SampledPos(p, StandingHead.Rest, 0f, 1f);
            Widen(ref min, ref max, moved);
            return float.IsFinite(min.LengthSquared()) && float.IsFinite(max.LengthSquared());
        }
        return false;
    }

    /// <summary>The model's head node and its box at rest, or -1.</summary>
    private static int Head(ModelDef model, string named, out Vector3 min, out Vector3 max)
    {
        for (int i = 0; i < model.Nodes.Length; i++)
            if (string.Equals(model.Nodes[i].Name, named, StringComparison.OrdinalIgnoreCase) && NuiModelBounds.MeshBox(model, i, out min, out max)) return i;
        for (int i = 0; i < model.Nodes.Length; i++)
            if (model.Nodes[i].Name.Contains("head", StringComparison.OrdinalIgnoreCase) && NuiModelBounds.MeshBox(model, i, out min, out max)) return i;
        min = max = default;
        return -1;
    }

    /// <summary>The box round a head object of <paramref name="size"/> about <paramref name="middle"/>. False for a size no head has: one without bounds yet, or a stray one.</summary>
    internal static bool Around(Vector3 middle, Vector3 size, out Vector3 min, out Vector3 max)
    {
        (min, max) = (middle - size * 0.5f, middle + size * 0.5f);
        Widen(ref min, ref max, Vector3.Zero);
        float largest = MathF.Max(size.X, MathF.Max(size.Y, size.Z));
        return largest is > MinHead and < MaxHead && float.IsFinite(middle.LengthSquared());
    }

    private static void Widen(ref Vector3 min, ref Vector3 max, Vector3 moved)
    {
        Vector3 centre = (min + max) * 0.5f + moved, half = (max - min) * 0.5f * Room;
        (min, max) = (centre - half, centre + half);
    }

    /// <summary>Oracle: a cow written out by hand, its head at the front of a body that is higher.</summary>
    internal static void SelfCheck(CX.Framework.ExtenderLog log)
    {
        var check = new CX.Framework.Checker(log);
        var cow = new ModelDef
        {
            Nodes = new[]
            {
                new NodeDef { Name = "cow" },
                new NodeDef { Name = "body", Index = 1, Parent = 0, Mesh = Box(new Vector3(-0.4f, -1f, 0f), new Vector3(0.4f, 1f, 1.6f)) },
                new NodeDef { Name = "headgear", Index = 2, Parent = 1 },
                new NodeDef { Name = "Ox_head", Index = 3, Parent = 1, Position = new Vector3(0, 1.2f, 1f), Mesh = Box(new Vector3(-0.2f), new Vector3(0.2f)) },
            },
        };
        check.Expect(Head(cow, "ox_head", out Vector3 min, out Vector3 max) == 3 && Near(min, new Vector3(-0.2f, 1f, 0.8f)) && Near(max, new Vector3(0.2f, 1.4f, 1.2f)),
                     "the head is the node the row names, in any case, with the box its mesh fills");
        check.Expect(Head(cow, "****", out _, out _) == 3 && Head(cow, "body", out _, out _) == 1, "a row that names none is searched for a node called head that has a mesh, and a name is taken at its word");
        Widen(ref min, ref max, new Vector3(0, 0, 0.5f));
        check.Expect(Near(min, new Vector3(-0.3f, 0.9f, 1.2f)) && Near(max, new Vector3(0.3f, 1.5f, 1.8f)), "the box moves with the head as the creature stands, half as large again");
        check.Expect(Around(new Vector3(0, 0, 1.7f), new Vector3(0.2f, 0.2f, 0.4f), out min, out max) && Near(min, new Vector3(-0.15f, -0.15f, 1.4f)) && Near(max, new Vector3(0.15f, 0.15f, 2f)),
                     "a head object 0.4 tall at 1.7 is framed from 1.4 to 2");
        check.Expect(!Around(default, default, out _, out _) && !Around(default, new Vector3(9), out _, out _), "a head with no bounds yet, or of nine metres, is not");
        check.Expect(Head(new ModelDef { Nodes = new[] { new NodeDef { Name = "ooze", Mesh = Box(new Vector3(-1), new Vector3(1)) } } }, "head_g", out _, out _) < 0, "an ooze has no head");

        static bool Near(Vector3 a, Vector3 b) => (a - b).Length() < 1e-4f;
        static MeshDef Box(Vector3 lo, Vector3 hi) => new() { Render = true, Positions = new[] { lo, hi }, BMin = lo, BMax = hi };
    }
}
