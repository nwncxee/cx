using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Services.Anim;

namespace CX.Alloy;

/// <summary>A footfall read off the creature's own body: its feet are the rig's foot parts where its rig names
/// them, else its leaf mesh parts and each bone's share of its skins; each foot planted on the ground at that moment
/// presses a print its own size.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Feet read off one body, at most: a skin's every bone slot may be one.</summary>
    private const int FeetMax = AlloyRenderer.BoneCount;
    /// <summary>Metres over the ground line under which a foot is planted: a lifted paw and a tail held 3 cm up clear it.</summary>
    private const float PlantedTol = 0.025f;
    /// <summary>The planted feet a grade must reach before a flatter one is taken over one that plants more.</summary>
    private const int StanceFeet = 2;
    /// <summary>The steepest ground a stride is read on, rise over run along the heading.</summary>
    private const float GradeMax = 1f;
    /// <summary>Metres along the heading a foot must sit off the centre to set the ground's grade.</summary>
    private const float GradeRunMin = 0.05f;
    /// <summary>Maximum vertical drift between the creature's origin and its lowest foot for the level fallback plane:
    /// covers walking animations whose feet dip below or hover above the origin while refusing floating upper-body meshes.</summary>
    private const float GroundDriftMax = 0.25f;
    /// <summary>The smallest half-size a pad is pressed at, so a leg tip still shows at the field's texel.</summary>
    private const float PadMinHalf = 0.03f;
    /// <summary>Height above a foot's lowest vertex that presses at full depth, and the ceiling above which the mesh
    /// no longer contacts the ground (metres): captures flat/pitched soles and raised arches while rejecting flared cuffs.</summary>
    private const float SoleFlatContact = 0.018f, SoleContactMax = 0.065f;
    /// <summary>Horizontal soft bevel around ground-contact triangles (metres, 1 track texel): keeps thin pointed
    /// tips continuous across texel centres and gives smooth snow walls.</summary>
    private const float SoleEdgeBevel = TrackPeriodM / TrackSize;
    /// <summary>Maximum width or height (texels) of one rasterized biped foot (0.80 m at 1.25 cm/texel).</summary>
    private const int MaxRasterDim = 64;
    /// <summary>Minimum world-up Z of a foot's animated up axis for stride un-tilting (~70 deg max tilt).</summary>
    private const float UntiltMinUpZ = 0.35f;
    /// <summary>Height band above <c>lowZ</c> used to compute the ground-contact pivot before un-tilting a pitched foot.</summary>
    private const float ContactPivotBand = 0.02f;
    /// <summary>A mounted body's hoof nodes, front left, front right, hind left, hind right: its horse's feet.</summary>
    private static readonly string[] MountHoofNodes = ["lhand_h", "rhand_h", "lfoot_h", "rfoot_h"];
    /// <summary>A horse hoof's half-sizes, along and across the heading: the hoof nodes are dummies with no mesh to measure.</summary>
    private const float HoofHalfLen = 0.07f, HoofHalfWide = 0.05f;

    /// <summary>Reusable CPU scratch buffers for biped mesh-contact footprint rasterization (game thread, zero per-step
    /// allocation once sized to the largest skinned boot encountered).</summary>
    private sealed class FootScratchState
    {
        public readonly float[] Grid = new float[MaxRasterDim * MaxRasterDim];
        public Vector3[] Verts = new Vector3[512];
        public byte[] Sides = new byte[512];

        public void EnsureVerts(int count)
        {
            if (Verts.Length >= count) return;
            int cap = Math.Max(count, Verts.Length * 2);
            Verts = new Vector3[cap];
            Sides = new byte[cap];
        }
    }
    private static readonly FootScratchState _footScratch = new();

    /// <summary>Points gathered in the heading's frame: their lowest height and their spans along and across.</summary>
    private struct Span3
    {
        public float Low, ALo, AHi, CLo, CHi;

        /// <summary>Nothing gathered yet.</summary>
        public static Span3 Empty => new() { Low = float.MaxValue, ALo = float.MaxValue, AHi = float.MinValue, CLo = float.MaxValue, CHi = float.MinValue };

        /// <summary>Takes in world point <paramref name="v"/>, seen along heading <paramref name="h"/>.</summary>
        public void Add(Vector3 v, Vector2 h)
        {
            float along = v.X * h.X + v.Y * h.Y, across = h.Y * v.X - h.X * v.Y;
            Low = MathF.Min(Low, v.Z);
            ALo = MathF.Min(ALo, along); AHi = MathF.Max(AHi, along);
            CLo = MathF.Min(CLo, across); CHi = MathF.Max(CHi, across);
        }

        /// <summary>The foot these points make; false when none were gathered or one was not finite.</summary>
        public readonly bool ToFoot(out Foot f)
        {
            f = default;
            if (!float.IsFinite(Low) || !float.IsFinite(AHi - ALo) || !float.IsFinite(CHi - CLo)) return false;
            f = new Foot
            {
                Along = (ALo + AHi) * 0.5f, Across = (CLo + CHi) * 0.5f, Low = Low,
                Len = MathF.Max((AHi - ALo) * 0.5f, PadMinHalf), Wide = MathF.Max((CHi - CLo) * 0.5f, PadMinHalf),
            };
            return true;
        }
    }

    /// <summary>One foot in the heading's frame: its centre along and across, its lowest point, its half-sizes,
    /// and its biped rig side (0 = generic pad, 1 = right rig foot, 2 = left rig foot).</summary>
    private struct Foot
    {
        public float Along, Across, Low, Len, Wide;
        public bool Down;
        public byte RigSide;
    }

    /// <summary>Presses a print under each planted foot of <paramref name="s"/>'s body and throws one splash at the first;
    /// false when the body gives no foot geometry near the ground, so the caller presses the stand-in stamp.</summary>
    private static bool OwnFeet(in StepFacts s, float now)
    {
        if (s.Body.IsNull || !float.IsFinite(s.At.X) || !float.IsFinite(s.At.Y) || !float.IsFinite(s.At.Z)) return false;
        Vector2 h = Heading(s.Facing);
        Span<Foot> feet = stackalloc Foot[FeetMax];
        int n = ReadFeet(s.Body, h, feet, out int rFoot, out int lFoot);
        if (n == 0 || !Plant(feet[..n], Vector2.Dot(new Vector2(s.At.X, s.At.Y), h), s.At.Z)) return false;
        if (!Footfall(s.Id, now, out _)) return true;
        bool weatherOn = !_off && Enabled.V;
        bool pressed = false, splashed = false, dusted = false;
        foreach (ref readonly Foot f in feet[..n])
        {
            if (!f.Down) continue;
            Vector2 at = h * f.Along + new Vector2(h.Y, -h.X) * f.Across;
            Vector3 footPos = new(at, f.Low);
            int surf = SurfaceAt(s.AreaPtr, footPos, s.Surface);
            PrintKind kind = ResolvePrintKind(s.Open, surf, AlloyRenderer.FootprintOverrideAt(footPos));
            if (weatherOn && kind != PrintKind.None)
            {
                if (f.RigSide != 0 && TryPressBipedFoot(s.Body, rFoot, lFoot, f.RigSide, f.Low, at, now, kind, out bool meshPressed))
                {
                    pressed |= meshPressed;
                }
                else
                {
                    PrintShape pad = PrintShape.Pad(f.Len, f.Wide);
                    pressed |= PressInto(at, f.Low, h, now, in pad, kind);
                }
            }
            if (!dusted && (kind == PrintKind.Dirt || kind == PrintKind.Sand))
            {
                ThrowDust(footPos, h, kind, s.Open, MathF.Max(f.Len, f.Wide) / 0.085f);
                dusted = true;
            }
            if (weatherOn && s.Open && !splashed) { ThrowSplash(footPos, now); splashed = true; }
        }
        if (pressed) _prints++;
        return true;
    }

    /// <summary>The body's feet into <paramref name="feet"/>: a mounted body's four hooves, else its rig's two foot parts
    /// when the rig names both, else every unskinned leaf mesh part and each skinned part's bone slots. Returns how many.</summary>
    private static int ReadFeet(DbId body, Vector2 h, Span<Foot> feet, out int rFoot, out int lFoot)
    {
        rFoot = lFoot = -1;
        Span<int> hooves = stackalloc int[MountHoofNodes.Length];
        if (MountHooves(body, hooves))
        {
            int k = 0;
            foreach (int p in hooves)
                if (Hoof(p, h, out feet[k])) k++;
            return k;
        }
        nint shell = Seam.Facade.ObjectShell(body);
        var bones = default(PoseService.Bones);
        if (shell != 0) PoseRig.FindBones(body, RigMap.Of(shell, -1), ref bones);
        int n = 0;
        if (bones.RFoot != 0 && bones.LFoot != 0)
        {
            int rf = PoseRig.Index(bones.RFoot), lf = PoseRig.Index(bones.LFoot);
            if (MeasureBipedFeet(body, rf, lf, h, out feet[0], out feet[1]))
            {
                rFoot = rf; lFoot = lf;
                return 2;
            }
        }
        int first = SceneDb.ObjPartFirst[body.Index], count = SceneDb.ObjPartCount[body.Index];
        for (int p = first; p < first + count && n < feet.Length; p++)
            if (IsLeafMesh(p)) { if (Measure(p, h, out feet[n])) n++; }
            else n += MeasureSkin(p, h, feet[n..]);
        return n;
    }

    /// <summary>Whether <paramref name="body"/> is a mounted body, naming all four of its horse's hoof nodes; their parts
    /// into <paramref name="hooves"/>.</summary>
    private static bool MountHooves(DbId body, Span<int> hooves)
    {
        for (int k = 0; k < MountHoofNodes.Length; k++)
            if ((hooves[k] = DbAnim.PartByName(body, MountHoofNodes[k])) < 0) return false;
        return true;
    }

    /// <summary>Hoof part <paramref name="p"/> as a foot: a hoof-sized pad on its node's place in the world.
    /// ponytail: the dummy's pivot is taken as the hoof's sole; read the horse mesh's hoof bounds if a live look shows it high.</summary>
    private static bool Hoof(int p, Vector2 h, out Foot f)
    {
        Span3 s = Span3.Empty;
        s.Add(DbAnim.PartWorld(p).Translation, h);
        if (!s.ToFoot(out f)) return false;
        f.Len = HoofHalfLen;
        f.Wide = HoofHalfWide;
        return true;
    }

    /// <summary>Part <paramref name="p"/>'s skin as feet: each bone slot's vertices, those it weighs most, posed by the
    /// part's palette into the world. None for an unskinned part or a skin binding no bones. Returns how many.</summary>
    private static int MeasureSkin(int p, Vector2 h, Span<Foot> feet)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (m == null || (uint)node >= (uint)m.Nodes.Length || m.Nodes[node].Mesh is not { } mesh) return 0;
        if (DbAnim.PartSkin(p) is not { } skin) return 0;
        BonePalette pal = default;
        if (!DbAnim.SkinPalette(p, &pal)) return 0;
        ReadOnlySpan<Matrix4x4> bones = pal;
        Matrix4x4 w = DbAnim.PartWorld(p);
        Span<Span3> slots = stackalloc Span3[AlloyRenderer.BoneCount];
        slots.Fill(Span3.Empty);
        int count = Math.Min(mesh.Positions.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
        for (int i = 0; i < count; i++)
        {
            int slot = HeaviestSlot(skin.Weights[i], skin.Bones[i]);
            if (slot < 0 || slot >= bones.Length) continue;
            slots[slot].Add(Vector3.Transform(skin.Skin(i, mesh.Positions[i], bones), w), h);
        }
        int n = 0;
        foreach (ref readonly Span3 s in slots)
            if (n < feet.Length && s.ToFoot(out feet[n])) n++;
        return n;
    }

    /// <summary>The bone slot of the largest of a vertex's four weights; -1 when it weighs none.</summary>
    private static int HeaviestSlot(Vector4 weight, uint slots)
    {
        int best = -1;
        float top = 0f;
        for (int k = 0; k < 4; k++)
            if (weight[k] > top) { top = weight[k]; best = (int)((slots >> (8 * k)) & 0xFF); }
        return best;
    }

    /// <summary>Whether part <paramref name="p"/> carries an unskinned mesh and no child of its node carries one.</summary>
    private static bool IsLeafMesh(int p)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (m == null || (uint)node >= (uint)m.Nodes.Length) return false;
        NodeDef d = m.Nodes[node];
        if (d.Mesh == null || d.Skin != null) return false;
        foreach (int k in d.Children)
            if ((uint)k < (uint)m.Nodes.Length && m.Nodes[k].Mesh != null) return false;
        return true;
    }

    /// <summary>Part <paramref name="p"/>'s mesh bounds in the world, in heading <paramref name="h"/>'s frame.</summary>
    private static bool Measure(int p, Vector2 h, out Foot f)
    {
        f = default;
        Span3 s = Span3.Empty;
        return AddBounds(p, h, ref s) && s.ToFoot(out f);
    }

    /// <summary>Measures both rig feet of a biped from the foot parts themselves and every piece hung from either foot,
    /// posing skinned boots (including dual-foot skinmesh boots hung from one foot bone) and keeping only vertices within
    /// <see cref="SoleContactMax"/> of each foot's lowest point so flared cuffs and ankle shafts never bloat the print.</summary>
    private static bool MeasureBipedFeet(DbId body, int rFoot, int lFoot, Vector2 h, out Foot rf, out Foot lf)
    {
        rf = lf = default;
        Vector3 rBone = DbAnim.PartWorld(rFoot).Translation, lBone = DbAnim.PartWorld(lFoot).Translation;
        float rLow = float.MaxValue, lLow = float.MaxValue;
        CollectLowestZ(rFoot, 1, rBone, lBone, ref rLow, ref lLow);
        CollectLowestZ(lFoot, 2, rBone, lBone, ref rLow, ref lLow);
        foreach (DbId c in SceneDb.Pieces(body))
        {
            int att = SceneDb.ObjAttachPart[c.Index];
            if (att != rFoot && att != lFoot) continue;
            byte side = att == rFoot ? (byte)1 : (byte)2;
            int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
            for (int p = first; p < first + count; p++) CollectLowestZ(p, side, rBone, lBone, ref rLow, ref lLow);
        }
        if (!float.IsFinite(rLow) || !float.IsFinite(lLow)) return false;
        float rCeil = rLow + SoleContactMax, lCeil = lLow + SoleContactMax;
        Span3 rSpan = Span3.Empty, lSpan = Span3.Empty;
        CollectSoleSpan(rFoot, 1, rBone, lBone, rCeil, lCeil, h, ref rSpan, ref lSpan);
        CollectSoleSpan(lFoot, 2, rBone, lBone, rCeil, lCeil, h, ref rSpan, ref lSpan);
        foreach (DbId c in SceneDb.Pieces(body))
        {
            int att = SceneDb.ObjAttachPart[c.Index];
            if (att != rFoot && att != lFoot) continue;
            byte side = att == rFoot ? (byte)1 : (byte)2;
            int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
            for (int p = first; p < first + count; p++)
                CollectSoleSpan(p, side, rBone, lBone, rCeil, lCeil, h, ref rSpan, ref lSpan);
        }
        if (!rSpan.ToFoot(out rf) || !lSpan.ToFoot(out lf)) return false;
        rf.RigSide = 1;
        lf.RigSide = 2;
        return true;
    }

    private static MeshDef? PartMesh(int p)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        return m != null && (uint)node < (uint)m.Nodes.Length ? m.Nodes[node].Mesh : null;
    }

    private static byte PickFootSide(Vector3 wp, Vector3 rBone, Vector3 lBone)
        => Vector3.DistanceSquared(wp, rBone) <= Vector3.DistanceSquared(wp, lBone) ? (byte)1 : (byte)2;

    /// <summary>Updates <paramref name="rLow"/> / <paramref name="lLow"/> with the lowest world Z of part <paramref name="p"/>'s
    /// mesh; skinned meshes pose each vertex and assign it to the nearer foot bone so dual-foot skinmesh boots split cleanly.</summary>
    private static void CollectLowestZ(int p, byte attachedSide, Vector3 rBone, Vector3 lBone, ref float rLow, ref float lLow)
    {
        if (PartMesh(p) is not { } mesh) return;
        Matrix4x4 w = DbAnim.PartWorld(p);
        Vector3[] pos = mesh.Positions;
        if (DbAnim.PartSkin(p) is { } skin && pos.Length > 0)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int count = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            for (int i = 0; i < count; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                if (PickFootSide(wp, rBone, lBone) == 1) rLow = MathF.Min(rLow, wp.Z);
                else lLow = MathF.Min(lLow, wp.Z);
            }
            return;
        }
        ref float dst = ref (attachedSide == 1 ? ref rLow : ref lLow);
        if (pos.Length > 0)
        {
            for (int i = 0; i < pos.Length; i++) dst = MathF.Min(dst, Vector3.Transform(pos[i], w).Z);
            return;
        }
        for (int k = 0; k < 8; k++)
            dst = MathF.Min(dst, Vector3.Transform(new Vector3((k & 1) != 0 ? mesh.BMax.X : mesh.BMin.X,
                (k & 2) != 0 ? mesh.BMax.Y : mesh.BMin.Y, (k & 4) != 0 ? mesh.BMax.Z : mesh.BMin.Z), w).Z);
    }

    /// <summary>Accumulates ground-contact vertices of part <paramref name="p"/> into <paramref name="rSpan"/> /
    /// <paramref name="lSpan"/>.</summary>
    private static void CollectSoleSpan(int p, byte attachedSide, Vector3 rBone, Vector3 lBone, float rCeil, float lCeil,
                                        Vector2 h, ref Span3 rSpan, ref Span3 lSpan)
    {
        if (PartMesh(p) is not { } mesh) return;
        Vector3[] pos = mesh.Positions;
        if (pos.Length == 0)
        {
            if (attachedSide == 1) AddBounds(p, h, ref rSpan);
            else AddBounds(p, h, ref lSpan);
            return;
        }
        Matrix4x4 w = DbAnim.PartWorld(p);
        if (DbAnim.PartSkin(p) is { } skin)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int count = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            for (int i = 0; i < count; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                if (PickFootSide(wp, rBone, lBone) == 1) { if (wp.Z <= rCeil) rSpan.Add(wp, h); }
                else { if (wp.Z <= lCeil) lSpan.Add(wp, h); }
            }
            return;
        }
        float ceil = attachedSide == 1 ? rCeil : lCeil;
        ref Span3 dst = ref (attachedSide == 1 ? ref rSpan : ref lSpan);
        for (int i = 0; i < pos.Length; i++)
        {
            Vector3 wp = Vector3.Transform(pos[i], w);
            if (wp.Z <= ceil) dst.Add(wp, h);
        }
    }

    /// <summary>Minimal rotation that removes the instantaneous stride pitch and roll of <paramref name="footPart"/>
    /// relative to its standing rest pose while preserving its horizontal yaw. Footstep events frequently fire at
    /// heel-strike or toe-off when the foot bone is pitched 25-45 deg; levelling the mesh around its ground contact
    /// point imprints the full sole instead of slicing off a tiny toe/heel stub.</summary>
    private static Quaternion FootUntilt(int footPart)
    {
        Matrix4x4 restRot = Matrix4x4.Identity;
        for (int p = footPart, hop = 0; hop < 32; hop++)
        {
            if ((uint)p >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) break;
            ModelDef? m = SceneDb.PartModel[p];
            int node = SceneDb.PartNode[p];
            if (m == null || (uint)node >= (uint)m.Nodes.Length) break;
            restRot *= Matrix4x4.CreateFromQuaternion(m.Nodes[node].Orientation);
            int up = SceneDb.PartParent[p];
            if (up < 0) break;
            p = up;
        }
        Vector3 upLocal = Vector3.TransformNormal(Vector3.UnitZ, Matrix4x4.Transpose(restRot));
        Vector3 upLive = Vector3.TransformNormal(upLocal, DbAnim.PartWorld(footPart));
        float lenSq = upLive.LengthSquared();
        if (lenSq < 1e-8f) return Quaternion.Identity;
        upLive /= MathF.Sqrt(lenSq);
        if (upLive.Z < UntiltMinUpZ || upLive.Z > 0.99999f) return Quaternion.Identity;
        Vector3 axis = Vector3.Cross(upLive, Vector3.UnitZ);
        float axisLen = axis.Length();
        if (axisLen < 1e-6f) return Quaternion.Identity;
        return Quaternion.CreateFromAxisAngle(axis / axisLen, MathF.Acos(Math.Clamp(upLive.Z, -1f, 1f)));
    }

    private static Vector3 LevelPoint(Vector3 wp, Vector3 pivot, Quaternion untilt, bool hasTilt)
        => hasTilt ? pivot + Vector3.Transform(wp - pivot, untilt) : wp;

    /// <summary>Rasterizes the actual ground-contact triangles of biped foot <paramref name="wantSide"/> into the track
    /// map, un-pitching instantaneous stride tilt around the ground contact point so running heel-strike / toe-off frames
    /// imprint the full sole rather than a clipped stub while keeping flared upper cuffs clipped away. Returns false when
    /// no triangle mesh is available or the foot exceeds <see cref="MaxRasterDim"/>, letting the caller fall back to a pad.</summary>
    private static bool TryPressBipedFoot(DbId body, int rFoot, int lFoot, byte wantSide, float lowZ, Vector2 at,
                                          float now, PrintKind kind, out bool pressed)
    {
        pressed = false;
        int footPart = wantSide == 1 ? rFoot : lFoot;
        Quaternion untilt = FootUntilt(footPart);
        bool hasTilt = untilt != Quaternion.Identity;
        Vector3 rBone = DbAnim.PartWorld(rFoot).Translation, lBone = DbAnim.PartWorld(lFoot).Translation;
        Vector3 pivot = new(at.X, at.Y, lowZ);
        float flatLowZ = lowZ;
        if (hasTilt)
        {
            float pivX = 0f, pivY = 0f;
            int pivN = 0;
            float pivCeil = lowZ + ContactPivotBand;
            CollectContactPivot(rFoot, 1, wantSide, rBone, lBone, pivCeil, ref pivX, ref pivY, ref pivN);
            CollectContactPivot(lFoot, 2, wantSide, rBone, lBone, pivCeil, ref pivX, ref pivY, ref pivN);
            foreach (DbId c in SceneDb.Pieces(body))
            {
                int att = SceneDb.ObjAttachPart[c.Index];
                if (att != rFoot && att != lFoot) continue;
                byte side = att == rFoot ? (byte)1 : (byte)2;
                int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
                for (int p = first; p < first + count; p++)
                    CollectContactPivot(p, side, wantSide, rBone, lBone, pivCeil, ref pivX, ref pivY, ref pivN);
            }
            if (pivN > 0) pivot = new Vector3(pivX / pivN, pivY / pivN, lowZ);
            flatLowZ = float.MaxValue;
            CollectFlatLowestZ(rFoot, 1, wantSide, rBone, lBone, pivot, untilt, ref flatLowZ);
            CollectFlatLowestZ(lFoot, 2, wantSide, rBone, lBone, pivot, untilt, ref flatLowZ);
            foreach (DbId c in SceneDb.Pieces(body))
            {
                int att = SceneDb.ObjAttachPart[c.Index];
                if (att != rFoot && att != lFoot) continue;
                byte side = att == rFoot ? (byte)1 : (byte)2;
                int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
                for (int p = first; p < first + count; p++)
                    CollectFlatLowestZ(p, side, wantSide, rBone, lBone, pivot, untilt, ref flatLowZ);
            }
            if (!float.IsFinite(flatLowZ)) return false;
        }
        float ceilZ = flatLowZ + SoleContactMax;
        float minX = float.MaxValue, minY = float.MaxValue, maxX = float.MinValue, maxY = float.MinValue;
        bool hasTris = false;
        CollectContactBox(rFoot, 1, wantSide, rBone, lBone, pivot, untilt, hasTilt, ceilZ, ref minX, ref minY, ref maxX, ref maxY, ref hasTris);
        CollectContactBox(lFoot, 2, wantSide, rBone, lBone, pivot, untilt, hasTilt, ceilZ, ref minX, ref minY, ref maxX, ref maxY, ref hasTris);
        foreach (DbId c in SceneDb.Pieces(body))
        {
            int att = SceneDb.ObjAttachPart[c.Index];
            if (att != rFoot && att != lFoot) continue;
            byte side = att == rFoot ? (byte)1 : (byte)2;
            int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
            for (int p = first; p < first + count; p++)
                CollectContactBox(p, side, wantSide, rBone, lBone, pivot, untilt, hasTilt, ceilZ, ref minX, ref minY, ref maxX, ref maxY, ref hasTris);
        }
        if (!hasTris || !float.IsFinite(minX) || !float.IsFinite(maxX) || maxX < minX || maxY < minY) return false;

        const float tpm = TrackSize / TrackPeriodM;
        int gx0 = (int)MathF.Floor((minX - SoleEdgeBevel) * tpm);
        int gx1 = (int)MathF.Floor((maxX + SoleEdgeBevel) * tpm);
        int gy0 = (int)MathF.Floor((minY - SoleEdgeBevel) * tpm);
        int gy1 = (int)MathF.Floor((maxY + SoleEdgeBevel) * tpm);
        int gw = gx1 - gx0 + 1, gh = gy1 - gy0 + 1;
        if (gw <= 0 || gh <= 0 || gw > MaxRasterDim || gh > MaxRasterDim) return false;

        Span<float> grid = _footScratch.Grid.AsSpan(0, gw * gh);
        grid.Clear();
        RasterizeFootPart(rFoot, 1, wantSide, rBone, lBone, pivot, untilt, hasTilt, flatLowZ, ceilZ, gx0, gy0, gw, gh, grid);
        RasterizeFootPart(lFoot, 2, wantSide, rBone, lBone, pivot, untilt, hasTilt, flatLowZ, ceilZ, gx0, gy0, gw, gh, grid);
        foreach (DbId c in SceneDb.Pieces(body))
        {
            int att = SceneDb.ObjAttachPart[c.Index];
            if (att != rFoot && att != lFoot) continue;
            byte side = att == rFoot ? (byte)1 : (byte)2;
            int first = SceneDb.ObjPartFirst[c.Index], count = SceneDb.ObjPartCount[c.Index];
            for (int p = first; p < first + count; p++)
                RasterizeFootPart(p, side, wantSide, rBone, lBone, pivot, untilt, hasTilt, flatLowZ, ceilZ, gx0, gy0, gw, gh, grid);
        }
        pressed = PressRaster(gx0, gy0, gw, gh, grid, at, lowZ, now, kind);
        return true;
    }

    private static void CollectContactPivot(int p, byte attachedSide, byte wantSide, Vector3 rBone, Vector3 lBone,
                                            float pivCeil, ref float sumX, ref float sumY, ref int count)
    {
        if (PartMesh(p) is not { } mesh || mesh.Positions.Length == 0 || mesh.Indices.Length < 3) return;
        Matrix4x4 w = DbAnim.PartWorld(p);
        Vector3[] pos = mesh.Positions;
        if (DbAnim.PartSkin(p) is { } skin)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int vc = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            for (int i = 0; i < vc; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                if (wp.Z > pivCeil || PickFootSide(wp, rBone, lBone) != wantSide) continue;
                sumX += wp.X; sumY += wp.Y; count++;
            }
            return;
        }
        if (attachedSide != wantSide) return;
        for (int i = 0; i < pos.Length; i++)
        {
            Vector3 wp = Vector3.Transform(pos[i], w);
            if (wp.Z > pivCeil) continue;
            sumX += wp.X; sumY += wp.Y; count++;
        }
    }

    private static void CollectFlatLowestZ(int p, byte attachedSide, byte wantSide, Vector3 rBone, Vector3 lBone,
                                           Vector3 pivot, Quaternion untilt, ref float flatLowZ)
    {
        if (PartMesh(p) is not { } mesh || mesh.Positions.Length == 0 || mesh.Indices.Length < 3) return;
        Matrix4x4 w = DbAnim.PartWorld(p);
        Vector3[] pos = mesh.Positions;
        if (DbAnim.PartSkin(p) is { } skin)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int vc = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            for (int i = 0; i < vc; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                if (PickFootSide(wp, rBone, lBone) != wantSide) continue;
                flatLowZ = MathF.Min(flatLowZ, LevelPoint(wp, pivot, untilt, true).Z);
            }
            return;
        }
        if (attachedSide != wantSide) return;
        for (int i = 0; i < pos.Length; i++)
        {
            Vector3 wp = Vector3.Transform(pos[i], w);
            flatLowZ = MathF.Min(flatLowZ, LevelPoint(wp, pivot, untilt, true).Z);
        }
    }

    private static void CollectContactBox(int p, byte attachedSide, byte wantSide, Vector3 rBone, Vector3 lBone,
                                          Vector3 pivot, Quaternion untilt, bool hasTilt, float ceilZ,
                                          ref float minX, ref float minY, ref float maxX, ref float maxY, ref bool hasTris)
    {
        if (PartMesh(p) is not { } mesh || mesh.Positions.Length == 0 || mesh.Indices.Length < 3) return;
        Matrix4x4 w = DbAnim.PartWorld(p);
        Vector3[] pos = mesh.Positions;
        if (DbAnim.PartSkin(p) is { } skin)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int count = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            for (int i = 0; i < count; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                if (PickFootSide(wp, rBone, lBone) != wantSide) continue;
                Vector3 fp = LevelPoint(wp, pivot, untilt, hasTilt);
                if (fp.Z > ceilZ) continue;
                minX = MathF.Min(minX, fp.X); maxX = MathF.Max(maxX, fp.X);
                minY = MathF.Min(minY, fp.Y); maxY = MathF.Max(maxY, fp.Y);
                hasTris = true;
            }
            return;
        }
        if (attachedSide != wantSide) return;
        for (int i = 0; i < pos.Length; i++)
        {
            Vector3 fp = LevelPoint(Vector3.Transform(pos[i], w), pivot, untilt, hasTilt);
            if (fp.Z > ceilZ) continue;
            minX = MathF.Min(minX, fp.X); maxX = MathF.Max(maxX, fp.X);
            minY = MathF.Min(minY, fp.Y); maxY = MathF.Max(maxY, fp.Y);
            hasTris = true;
        }
    }

    private static void RasterizeFootPart(int p, byte attachedSide, byte wantSide, Vector3 rBone, Vector3 lBone,
                                          Vector3 pivot, Quaternion untilt, bool hasTilt,
                                          float lowZ, float ceilZ, int gx0, int gy0, int gw, int gh, Span<float> grid)
    {
        if (PartMesh(p) is not { } mesh || mesh.Positions.Length == 0 || mesh.Indices.Length < 3) return;
        Vector3[] pos = mesh.Positions;
        uint[] idx = mesh.Indices;
        Matrix4x4 w = DbAnim.PartWorld(p);
        if (DbAnim.PartSkin(p) is { } skin)
        {
            BonePalette pal = default;
            if (!DbAnim.SkinPalette(p, &pal)) return;
            ReadOnlySpan<Matrix4x4> bones = pal;
            int vc = Math.Min(pos.Length, Math.Min(skin.Weights.Length, skin.Bones.Length));
            _footScratch.EnsureVerts(vc);
            Vector3[] verts = _footScratch.Verts;
            byte[] sides = _footScratch.Sides;
            for (int i = 0; i < vc; i++)
            {
                Vector3 wp = Vector3.Transform(skin.Skin(i, pos[i], bones), w);
                sides[i] = PickFootSide(wp, rBone, lBone);
                verts[i] = LevelPoint(wp, pivot, untilt, hasTilt);
            }
            for (int t = 0; t + 2 < idx.Length; t += 3)
            {
                uint i0 = idx[t], i1 = idx[t + 1], i2 = idx[t + 2];
                if (i0 >= (uint)vc || i1 >= (uint)vc || i2 >= (uint)vc) continue;
                int onSide = (sides[i0] == wantSide ? 1 : 0) + (sides[i1] == wantSide ? 1 : 0) + (sides[i2] == wantSide ? 1 : 0);
                if (onSide < 2) continue;
                Vector3 a = verts[i0], b = verts[i1], c = verts[i2];
                if (a.Z > ceilZ && b.Z > ceilZ && c.Z > ceilZ) continue;
                ClipAndRasterizeTri(a, b, c, lowZ, ceilZ, gx0, gy0, gw, gh, grid);
            }
            return;
        }
        if (attachedSide != wantSide) return;
        int nVerts = pos.Length;
        for (int t = 0; t + 2 < idx.Length; t += 3)
        {
            uint i0 = idx[t], i1 = idx[t + 1], i2 = idx[t + 2];
            if (i0 >= (uint)nVerts || i1 >= (uint)nVerts || i2 >= (uint)nVerts) continue;
            Vector3 a = LevelPoint(Vector3.Transform(pos[i0], w), pivot, untilt, hasTilt);
            Vector3 b = LevelPoint(Vector3.Transform(pos[i1], w), pivot, untilt, hasTilt);
            Vector3 c = LevelPoint(Vector3.Transform(pos[i2], w), pivot, untilt, hasTilt);
            if (a.Z > ceilZ && b.Z > ceilZ && c.Z > ceilZ) continue;
            ClipAndRasterizeTri(a, b, c, lowZ, ceilZ, gx0, gy0, gw, gh, grid);
        }
    }

    /// <summary>Clips triangle (<paramref name="a"/>, <paramref name="b"/>, <paramref name="c"/>) against the horizontal
    /// plane <c>z &lt;= ceilZ</c> and rasterizes the 1 or 2 resulting sub-triangles into <paramref name="grid"/>.</summary>
    private static void ClipAndRasterizeTri(Vector3 a, Vector3 b, Vector3 c, float lowZ, float ceilZ,
                                            int gx0, int gy0, int gw, int gh, Span<float> grid)
    {
        if (a.Z <= ceilZ && b.Z <= ceilZ && c.Z <= ceilZ)
        {
            RasterizeTri(a, b, c, lowZ, gx0, gy0, gw, gh, grid);
            return;
        }
        Span<Vector3> poly = stackalloc Vector3[4];
        int n = 0;
        ClipEdge(a, b, ceilZ, poly, ref n);
        ClipEdge(b, c, ceilZ, poly, ref n);
        ClipEdge(c, a, ceilZ, poly, ref n);
        if (n >= 3) RasterizeTri(poly[0], poly[1], poly[2], lowZ, gx0, gy0, gw, gh, grid);
        if (n == 4) RasterizeTri(poly[0], poly[2], poly[3], lowZ, gx0, gy0, gw, gh, grid);

        static void ClipEdge(Vector3 p0, Vector3 p1, float ceil, Span<Vector3> dst, ref int count)
        {
            bool in0 = p0.Z <= ceil, in1 = p1.Z <= ceil;
            if (in0 && count < 4) dst[count++] = p0;
            if (in0 != in1 && count < 4)
            {
                float dz = p1.Z - p0.Z;
                float t = MathF.Abs(dz) > 1e-8f ? Math.Clamp((ceil - p0.Z) / dz, 0f, 1f) : 0f;
                dst[count++] = new Vector3(p0.X + (p1.X - p0.X) * t, p0.Y + (p1.Y - p0.Y) * t, ceil);
            }
        }
    }

    /// <summary>Rasterizes one ground-contact triangle with soft horizontal bevel (<see cref="SoleEdgeBevel"/>) and
    /// height-weighted ground penetration into <paramref name="grid"/>.</summary>
    private static void RasterizeTri(Vector3 a, Vector3 b, Vector3 c, float lowZ, int gx0, int gy0, int gw, int gh, Span<float> grid)
    {
        const float tpm = TrackSize / TrackPeriodM;
        const float bevelSq = SoleEdgeBevel * SoleEdgeBevel;
        float tMinX = MathF.Min(a.X, MathF.Min(b.X, c.X)) - SoleEdgeBevel;
        float tMaxX = MathF.Max(a.X, MathF.Max(b.X, c.X)) + SoleEdgeBevel;
        float tMinY = MathF.Min(a.Y, MathF.Min(b.Y, c.Y)) - SoleEdgeBevel;
        float tMaxY = MathF.Max(a.Y, MathF.Max(b.Y, c.Y)) + SoleEdgeBevel;
        int x0 = Math.Max(gx0, (int)MathF.Floor(tMinX * tpm));
        int x1 = Math.Min(gx0 + gw - 1, (int)MathF.Floor(tMaxX * tpm));
        int y0 = Math.Max(gy0, (int)MathF.Floor(tMinY * tpm));
        int y1 = Math.Min(gy0 + gh - 1, (int)MathF.Floor(tMaxY * tpm));
        if (x0 > x1 || y0 > y1) return;

        for (int gy = y0; gy <= y1; gy++)
        {
            float py = (gy + 0.5f) / tpm;
            int row = (gy - gy0) * gw;
            for (int gx = x0; gx <= x1; gx++)
            {
                float px = (gx + 0.5f) / tpm;
                ClosestPointOnTri2D(px, py, a, b, c, out float d2, out float z);
                if (d2 >= bevelSq) continue;
                float ew = 1f;
                if (d2 > 0f)
                {
                    float u = MathF.Sqrt(d2) / SoleEdgeBevel;
                    ew = 1f - u * u * (3f - 2f * u);
                }
                float ht = Math.Clamp((z - lowZ - SoleFlatContact) / (SoleContactMax - SoleFlatContact), 0f, 1f);
                float vw = 1f - ht * ht * (3f - 2f * ht);
                float val = ew * vw;
                ref float cell = ref grid[row + (gx - gx0)];
                if (val > cell) cell = val;
            }
        }
    }

    /// <summary>Closest point in XY on triangle (<paramref name="a"/>, <paramref name="b"/>, <paramref name="c"/>) to
    /// (<paramref name="px"/>, <paramref name="py"/>), returning squared XY distance <paramref name="d2"/> and
    /// barycentric-interpolated world height <paramref name="z"/> (preferring lowest Z on degenerate vertical faces).</summary>
    private static void ClosestPointOnTri2D(float px, float py, Vector3 a, Vector3 b, Vector3 c, out float d2, out float z)
    {
        float abx = b.X - a.X, aby = b.Y - a.Y;
        float acx = c.X - a.X, acy = c.Y - a.Y;
        if (MathF.Abs(abx * acy - aby * acx) < 1e-9f)
        {
            ClosestOnSeg2D(px, py, a, b, out d2, out z);
            ClosestOnSeg2D(px, py, b, c, out float d2bc, out float zbc);
            if (d2bc < d2 - 1e-9f || (MathF.Abs(d2bc - d2) <= 1e-9f && zbc < z)) { d2 = d2bc; z = zbc; }
            ClosestOnSeg2D(px, py, c, a, out float d2ca, out float zca);
            if (d2ca < d2 - 1e-9f || (MathF.Abs(d2ca - d2) <= 1e-9f && zca < z)) { d2 = d2ca; z = zca; }
            return;
        }
        float apx = px - a.X, apy = py - a.Y;
        float d1 = abx * apx + aby * apy, d2v = acx * apx + acy * apy;
        if (d1 <= 0f && d2v <= 0f) { d2 = apx * apx + apy * apy; z = a.Z; return; }

        float bpx = px - b.X, bpy = py - b.Y;
        float d3 = abx * bpx + aby * bpy, d4 = acx * bpx + acy * bpy;
        if (d3 >= 0f && d4 <= d3) { d2 = bpx * bpx + bpy * bpy; z = b.Z; return; }

        float vc = d1 * d4 - d3 * d2v;
        if (vc <= 0f && d1 >= 0f && d3 <= 0f)
        {
            float v = d1 != d3 ? d1 / (d1 - d3) : 0f;
            float dx = px - (a.X + v * abx), dy = py - (a.Y + v * aby);
            d2 = dx * dx + dy * dy; z = a.Z + v * (b.Z - a.Z); return;
        }

        float cpx = px - c.X, cpy = py - c.Y;
        float d5 = abx * cpx + aby * cpy, d6 = acx * cpx + acy * cpy;
        if (d6 >= 0f && d5 <= d6) { d2 = cpx * cpx + cpy * cpy; z = c.Z; return; }

        float vb = d5 * d2v - d1 * d6;
        if (vb <= 0f && d2v >= 0f && d6 <= 0f)
        {
            float w = d2v != d6 ? d2v / (d2v - d6) : 0f;
            float dx = px - (a.X + w * acx), dy = py - (a.Y + w * acy);
            d2 = dx * dx + dy * dy; z = a.Z + w * (c.Z - a.Z); return;
        }

        float va = d3 * d6 - d5 * d4;
        if (va <= 0f && (d4 - d3) >= 0f && (d5 - d6) >= 0f)
        {
            float denomEdge = (d4 - d3) + (d5 - d6);
            float w = denomEdge != 0f ? (d4 - d3) / denomEdge : 0f;
            float dx = px - (b.X + w * (c.X - b.X)), dy = py - (b.Y + w * (c.Y - b.Y));
            d2 = dx * dx + dy * dy; z = b.Z + w * (c.Z - b.Z); return;
        }

        float denom = va + vb + vc;
        if (denom <= 1e-12f) { d2 = apx * apx + apy * apy; z = MathF.Min(a.Z, MathF.Min(b.Z, c.Z)); return; }
        float inv = 1f / denom;
        float bv = vb * inv, bw = vc * inv, bu = 1f - bv - bw;
        d2 = 0f;
        z = bu * a.Z + bv * b.Z + bw * c.Z;

        static void ClosestOnSeg2D(float px, float py, Vector3 p0, Vector3 p1, out float segD2, out float segZ)
        {
            float ex = p1.X - p0.X, ey = p1.Y - p0.Y;
            float lenSq = ex * ex + ey * ey;
            if (lenSq <= 1e-12f)
            {
                float dx0 = px - p0.X, dy0 = py - p0.Y;
                segD2 = dx0 * dx0 + dy0 * dy0;
                segZ = MathF.Min(p0.Z, p1.Z);
                return;
            }
            float t = Math.Clamp(((px - p0.X) * ex + (py - p0.Y) * ey) / lenSq, 0f, 1f);
            float dx = px - (p0.X + ex * t), dy = py - (p0.Y + ey * t);
            segD2 = dx * dx + dy * dy;
            segZ = p0.Z + (p1.Z - p0.Z) * t;
        }
    }

    /// <summary>Takes part <paramref name="p"/>'s mesh bounds, in the world, into <paramref name="s"/>; false when it has no mesh.</summary>
    private static bool AddBounds(int p, Vector2 h, ref Span3 s)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (m == null || (uint)node >= (uint)m.Nodes.Length || m.Nodes[node].Mesh is not { } mesh) return false;
        Matrix4x4 w = DbAnim.PartWorld(p);
        for (int k = 0; k < 8; k++)
            s.Add(Vector3.Transform(new Vector3((k & 1) != 0 ? mesh.BMax.X : mesh.BMin.X, (k & 2) != 0 ? mesh.BMax.Y : mesh.BMin.Y,
                                                (k & 4) != 0 ? mesh.BMax.Z : mesh.BMin.Z), w), h);
        return true;
    }

    /// <summary>Marks the planted feet. Prefers the flattest ground line through the creature's centre that no foot
    /// sinks below, planting up to two feet; when no centre-pinned line plants any, falls back to a level plane at the
    /// lowest foot if it sits within <see cref="GroundDriftMax"/> of <paramref name="ground"/>. Returns true when at
    /// least one foot was planted.
    /// ponytail: no slope across the heading is read; read the walkmesh's normal under the creature if one shows.</summary>
    private static bool Plant(Span<Foot> feet, float centre, float ground)
    {
        int most = 0;
        for (int c = -1; c < feet.Length; c++)
            if (Grade(feet, c, centre, ground, out float g)) most = Math.Max(most, PlantedCount(feet, centre, ground, g));
        int need = Math.Min(most, StanceFeet);
        bool found = false;
        float grade = 0f;
        for (int c = -1; c < feet.Length && need > 0; c++)
            if (Grade(feet, c, centre, ground, out float g) && PlantedCount(feet, centre, ground, g) >= need
                && (!found || MathF.Abs(g) < MathF.Abs(grade))) { found = true; grade = g; }
        if (found)
        {
            for (int i = 0; i < feet.Length; i++)
                feet[i].Down = feet[i].Low - ground - grade * (feet[i].Along - centre) < PlantedTol;
            return true;
        }
        float low = float.MaxValue;
        for (int i = 0; i < feet.Length; i++) low = MathF.Min(low, feet[i].Low);
        if (!float.IsFinite(low) || MathF.Abs(low - ground) > GroundDriftMax)
        {
            for (int i = 0; i < feet.Length; i++) feet[i].Down = false;
            return false;
        }
        for (int i = 0; i < feet.Length; i++) feet[i].Down = feet[i].Low - low < PlantedTol;
        return true;
    }

    /// <summary>The grade the ground line takes through foot <paramref name="c"/>, flat for -1; false for a foot too near
    /// the centre to set one, or a grade steeper than <see cref="GradeMax"/>.</summary>
    private static bool Grade(ReadOnlySpan<Foot> feet, int c, float centre, float ground, out float g)
    {
        g = 0f;
        if (c < 0) return true;
        float run = feet[c].Along - centre;
        if (MathF.Abs(run) < GradeRunMin) return false;
        g = (feet[c].Low - ground) / run;
        return MathF.Abs(g) <= GradeMax;
    }

    /// <summary>How many feet stand on the ground line at grade <paramref name="g"/>; 0 when one sinks below it.</summary>
    private static int PlantedCount(ReadOnlySpan<Foot> feet, float centre, float ground, float g)
    {
        int n = 0;
        foreach (ref readonly Foot f in feet)
        {
            float over = f.Low - ground - g * (f.Along - centre);
            if (over < -PlantedTol) return 0;
            if (over < PlantedTol) n++;
        }
        return n;
    }
}
