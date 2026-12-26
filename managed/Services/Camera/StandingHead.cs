using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Services.Camera;

/// <summary>How high a scene-database body's head stands, for the camera offset that fits the character
/// (<c>cx_host::services::camera::stature</c>, which walks the engine's own models when Alloy is off). The rule that
/// finds the head is Rust's; this feeds it the body's nodes.</summary>
internal static unsafe class StandingHead
{
    /// <summary>A player body's standing animation, and a monster body's.</summary>
    private static readonly string[] Standing = ["pause1", "cpause1"];

    /// <summary>The body last measured, and its head height before any visual scale.</summary>
    private sealed class MeasuredState { public ExtenderLog? Log; public ModelDef? Model; public int Appearance; public float Head; }
    private static readonly MeasuredState _s = new();

    internal static void Init(ExtenderLog log) => _s.Log = log;

    /// <summary>Metres from the floor to the head, the visual transform's scale included; 0 when there is no body or no head.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static float Of(nint gob, int appearance)
    {
        DbId o = PoseRig.Obj(gob);
        if (!SceneDb.Objects.Valid(o) || SceneDb.ObjModel[o.Index] is not { } model || SceneDb.ObjPartCount[o.Index] <= 0) return 0f;
        if (!ReferenceEquals(model, _s.Model) || appearance != _s.Appearance)
        {
            var (bone, text) = RigMap.Head(appearance);
            _s.Head = Measure(o, model, bone.AsSpan().TrimEnd((byte)0));
            (_s.Model, _s.Appearance) = (model, appearance);
            _s.Log?.Info(FormattableString.Invariant($"CameraService: '{model.Name}' stands with its head at {_s.Head:0.00} m (bone '{text}')"));
        }
        return _s.Head * (ObjectBridge.ObjectAdjustedScale?.Invoke(o) ?? SceneDb.ObjScale[o.Index]);
    }

    /// <summary>The head height of <paramref name="o"/> in its own frame, with the first frame of its standing animation on it. Cold.</summary>
    internal static float Measure(DbId o, ModelDef model, ReadOnlySpan<byte> bone)
    {
        AnimDef stand = Stance(model, out float scale);
        var pick = default(RustHeadPick);
        Span<byte> buf = stackalloc byte[MaxName];
        int first = SceneDb.ObjPartFirst[o.Index], n = SceneDb.ObjPartCount[o.Index];
        for (int p = first; p < first + n; p++)
        {
            int node = SceneDb.PartNode[p];
            if (!ReferenceEquals(SceneDb.PartModel[p], model) || (uint)node >= (uint)model.Nodes.Length) continue;
            NodeDef d = model.Nodes[node];
            if (d.Name.Length > MaxName) continue;
            int len = Encoding.Latin1.GetBytes(d.Name, buf);
            bool mesh = d.Kind is NodeKind.TriMesh or NodeKind.AnimMesh or NodeKind.Dangly;
            RustHost.CameraHeadNote(ref pick, buf[..len], mesh, DbAnim.SampledPos(p, stand, 0f, scale).Z, bone);
        }
        return RustHost.CameraHeadHeight(in pick);
    }

    /// <summary><paramref name="model"/>'s standing animation and the scale its positions play at, or the rest pose when it has none.</summary>
    internal static AnimDef Stance(ModelDef model, out float scale)
    {
        foreach (string name in Standing)
        {
            // a name the model does not know resolves to its default animation, which is no stand
            ModelCache.AnimLookup got = ModelCache.Resolve(model, name);
            if (got.Anim == null || !string.Equals(got.Anim.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
            scale = got.Scale;
            return got.Anim;
        }
        scale = 1f;
        return Rest;
    }

    /// <summary>No keys: every node keeps its rest pose.</summary>
    internal static readonly AnimDef Rest = new() { Name = "rest" };

    /// <summary>Longest node name read; an MDL node name is a <c>char[32]</c>.</summary>
    private const int MaxName = 64;
}
