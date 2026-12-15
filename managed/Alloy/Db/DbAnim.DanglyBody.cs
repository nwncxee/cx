using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>A worn strand's body collision (docs/spec/dangly-motions.md, section 5c): the wearer's rigid parts as
/// capsules, refilled every frame because the body animates under the strand.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>How deep the wearer's pieces nest: body parts, then what is grafted onto them.</summary>
    private const int BodyDepth = 3;

    private sealed class DanglyBodyCacheState
    {
        public readonly uint[] WearerId = new uint[SceneDb.MaxParts];
        public readonly uint[] PartObjId = new uint[SceneDb.MaxParts];
        public readonly uint[] WearerGen = new uint[SceneDb.MaxParts];
        public readonly uint[] TopoHash = new uint[SceneDb.MaxParts];
        public int Reused;
    }

    private static readonly DanglyBodyCacheState _bodyCache = new();

    /// <summary>Hash of the wearer's visible/enabled rigid-part topology so visibility, enable, or graft changes
    /// invalidate cached collision capsules even when <c>RootComposeGen</c> did not advance.</summary>
    private static uint BodyTopologyHash(DbId obj, DbId self, int depth)
    {
        if (depth > BodyDepth || !SceneDb.Objects.Valid(obj)) return 0u;
        int o = obj.Index;
        uint h = 2166136261u ^ obj.Value;
        h = RustHost.P18DbAnimDanglyBodyHashMix(h, SceneDb.ObjVisible[o] ? 1u : 0u);
        if (obj.Value != self.Value && SceneDb.ObjVisible[o])
        {
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            h = RustHost.P18DbAnimDanglyBodyHashMix(h, (uint)first);
            h = RustHost.P18DbAnimDanglyBodyHashMix(h, (uint)count);
            for (int p = first; p < first + count; p++)
            {
                PartKind k = SceneDb.PartKindOf[p];
                if (k != PartKind.Mesh && k != PartKind.Dangly) continue;
                uint bit = (SceneDb.PartEnabled[p] && SceneDb.PartMeshDef[p] != null) ? 1u : 0u;
                h = RustHost.P18DbAnimDanglyBodyHashMix(h, ((uint)p << 1) | bit);
            }
        }
        foreach (DbId c in SceneDb.Pieces(obj))
            h = RustHost.P18DbAnimDanglyBodyHashMix(h, BodyTopologyHash(c, self, depth + 1));
        return h;
    }

    /// <summary>The body <paramref name="part"/> keeps out of this frame, or null when it is no worn strand or
    /// the strand knob holds strands like clothing. Reuses the cached capsule list when the wearer has not
    /// recomposed or changed visible/enabled rigid topology since the last gather (e.g. on rate-skipped frames).</summary>
    private static DanglyBody? DanglyBodyOf(int part, DanglyRig rig, DbId wearer, bool worn)
    {
        DanglyState d = _dangly;
        if (!worn || !rig.Strand || !(Dangly.Strand.V > 0f))
        {
            d.Bodies[part] = null;
            _bodyCache.WearerId[part] = 0;
            return null;
        }
        DbId selfObj = SceneDb.PartObj[part];
        uint partObjVal = selfObj.Value;
        uint wearerGen = _anchor.RootComposeGen[wearer.Index];
        uint topoHash = BodyTopologyHash(wearer, selfObj, 0);
        DanglyBody? cached = d.Bodies[part];
        if (cached != null
            && _bodyCache.WearerId[part] == wearer.Value
            && _bodyCache.PartObjId[part] == partObjVal
            && _bodyCache.WearerGen[part] == wearerGen
            && _bodyCache.TopoHash[part] == topoHash)
        {
            _bodyCache.Reused++;
            d.StrandParts++;
            d.Capsules += cached.Count;
            return cached;
        }
        DanglyBody body = cached ?? (d.Bodies[part] = new DanglyBody());
        body.Clear();
        BodyParts(body, wearer, selfObj, 0);
        _bodyCache.WearerId[part] = wearer.Value;
        _bodyCache.PartObjId[part] = partObjVal;
        _bodyCache.WearerGen[part] = wearerGen;
        _bodyCache.TopoHash[part] = topoHash;
        d.StrandParts++;
        d.Capsules += body.Count;
        d.CapsulesDropped += body.Dropped;
        return body;
    }

    /// <summary>Offer <paramref name="body"/> every rigid mesh part of <paramref name="obj"/> and of the pieces
    /// grafted onto it, except the strand's own object.</summary>
    private static void BodyParts(DanglyBody body, DbId obj, DbId self, int depth)
    {
        if (depth > BodyDepth || !SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index;
        if (obj.Value != self.Value && SceneDb.ObjVisible[o])
        {
            int first = SceneDb.ObjPartFirst[o];
            for (int p = first; p < first + SceneDb.ObjPartCount[o]; p++)
            {
                PartKind k = SceneDb.PartKindOf[p];
                if ((k != PartKind.Mesh && k != PartKind.Dangly) || !SceneDb.PartEnabled[p]
                    || SceneDb.PartMeshDef[p] == null) continue;
                body.AddBox(SceneDb.PartBMin[p], SceneDb.PartBMax[p], in SceneDb.PartWorld[p]);
            }
        }
        foreach (DbId c in SceneDb.Pieces(obj)) BodyParts(body, c, self, depth + 1);
    }

    /// <summary>The period's body clause, empty when no worn strand swung.</summary>
    private static string DanglyBodyPeriod(int frames)
    {
        DanglyState d = _dangly;
        if (d.StrandParts == 0) return "";
        string s = $" | strands: {(frames > 0 ? d.StrandParts / frames : 0)} part(s)/frame, "
                 + $"{d.Capsules / d.StrandParts} body capsule(s) each"
                 + (_bodyCache.Reused > 0 ? $" ({_bodyCache.Reused} cached)" : "");
        if (d.CapsulesDropped != 0) s += $", {d.CapsulesDropped} body part(s) past the {DanglyBody.MaxCapsules} cap";
        d.StrandParts = d.Capsules = d.CapsulesDropped = 0;
        _bodyCache.Reused = 0;
        return s;
    }
}
