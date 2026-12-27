using CX.Alloy.Db;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The SHADOW pass's view of the ownership table: the matrix, bone base, index range, VAO and world
/// sphere a depth bake needs, read from the records rather than a parallel copy (ADR 0019).
/// <para>Read-only and NON-CONSUMING -- the shadow bracket runs before the colour build, so a consuming read
/// would spend a mover signal the build needs. One frame late but coherent, so no bake is missed.</para>
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The frame this slot's record last CHANGED, stamped beside <see cref="RouteGate.RecFrame"/> (which is stamped
    /// every build, changed or not). The two being equal is the mover signal: the slot's most recent build
    /// was also a build that moved something.</summary>
    private static readonly int[] _recMovedAt = StageTable.Pinned<int>(MaxOwned);
    /// <summary>The model the slot's record held at its last <see cref="_recMovedAt"/> stamp: the pose the
    /// shadow bake last saw. The caster step is measured against THIS, not last frame's record, so a wheel
    /// turning under the step each frame still re-bakes once it has turned past it. Pages are touched only
    /// for slots that were ever stamped.</summary>
    private static readonly Matrix4x4[] _recCastModel = StageTable.Pinned<Matrix4x4>(MaxOwned);
    /// <summary>The caster's world sphere, written on the same edge as <c>_dSph</c> but always GEOMETRIC:
    /// centred on the part's own vertex box (<c>_oB*</c>), never <see cref="NeverCull"/>. A re-bake predicate
    /// needs bounds that name the views they dirty, which "somewhere" cannot.</summary>
    private static readonly Sphere[] _dCastSph = StageTable.Pinned<Sphere>(MaxRecords);
    /// <summary>The pose slack <c>_dCastSph</c>'s radius carries for a skinned part (0 otherwise): what a cull
    /// needs and a shadow FRAMING must not take, or a body's tile frames a 6 m ball round a 2 m creature.</summary>
    private static readonly float[] _dCastSlack = StageTable.Pinned<float>(MaxRecords);
    /// <summary>A <c>PartDanglyMesh</c>: its vertices move while its node matrix does not, so no record
    /// compare can infer motion for it. Captured at enrollment, as the caster pass captured it before.</summary>
    private static readonly bool[] _oDangly = StageTable.Pinned<bool>(MaxOwned);
    /// <summary>The frame the dangly solve last DISPLACED this slot's vertices past its still threshold
    /// (<see cref="NoteDanglyMoved"/>). Alloy owns the solve, so "is this banner moving" is a measurement
    /// and not a declaration: a settled cloak is a caster, not a mover. Stamp 0 = never moved.</summary>
    private static readonly int[] _oDanglyMovedAt = StageTable.Pinned<int>(MaxOwned);
    /// <summary>Path length the solve has displaced this slot's vertices since its last reported move. A
    /// one-frame test would miss slow continuous deformation (a banner's lean following the wandering breeze
    /// at well under the threshold per frame) and freeze its static shadow at the pose it was baked in.</summary>
    private static readonly float[] _oDanglyAcc = new float[MaxOwned];
    /// <summary>Frames a dangly slot stays a mover after its last measured displacement. Two covers either
    /// order of the Animate hook against the frame edge; the caster pass's own 8-frame hold sits on top.</summary>
    private const int DanglyMoveHold = 2;
    /// <summary>Casters admitted with an unknown (degenerate) sphere this frame -- each is a PERMANENT MOVER
    /// with infinite reach, so a nonzero steady value here means the re-bake predicate is being defeated and
    /// says by how much. Read and cleared by the caster period line.</summary>
    internal static int CasterDegenerate;

    /// <summary>Casters refused this frame for want of a record built for the slot's current tenant. Read
    /// and cleared by the caster period line; a number that stays high after an area settles means the colour
    /// build is skipping slots the bake wants.</summary>
    internal static int CasterNoRecord;

    /// <summary>May the shadow pass cast this slot? A LEVEL maintained on the record write edge -- true when a
    /// record landed for the slot's current tenant on a non-fading tile in a depth-writing class, false on
    /// every refusal. Every FLIP bumps <see cref="CasterGen"/>. One frame late like the record it rides
    /// with.</summary>
    private static readonly bool[] _castOk = StageTable.Pinned<bool>(MaxOwned);
    /// <summary>The slot's tile is mid-fade this frame, written by the route where the fade is
    /// chased for the colour route anyway. Read on the record write edge into <see cref="_castOk"/>.</summary>
    private static readonly bool[] _oFading = StageTable.Pinned<bool>(MaxOwned);
    /// <summary>A depth-writing slot whose object the game has faded under 1 (invisibility, a fade in or out): it casts
    /// through the masked stage at its record alpha, so its shadow fades with it. Written on the record write edge.</summary>
    private static readonly bool[] _castFaded = StageTable.Pinned<bool>(MaxOwned);

    /// <summary>The caster WORLD generation -- bumped whenever the set of castable slots, or a fact the bake
    /// caches about one (its class, material slots, VDO item, tenant), changes. <see cref="CasterPass"/> keeps
    /// its collected list across frames while this holds and walks only movers in between. Compared, never
    /// consumed (ADR 0017).</summary>
    internal static int CasterGen = 1;

    /// <summary>The record epoch, for the shadow side's insurance re-collect: a bump retires texture copies
    /// (an animated diffuse cycling, a dial), which is the one input the collect caches that no slot fact
    /// names. Roughly once a second in a torch-lit area.</summary>
    internal static int RecordEpoch => _recEpoch;

    /// <summary>The slots whose record CHANGED in the latest colour build -- the only slots whose mover level
    /// or caster sphere can differ from the frame before. Reset by the first note of a new frame, so the
    /// shadow bracket (which runs BEFORE the build) reads the previous build's list intact; compared, never
    /// consumed. Overflow sets the flag and the refresh falls back to the full walk for that frame.</summary>
    private static readonly int[] _castTouched = StageTable.Pinned<int>(MaxOwned);
    private static int _castTouchedN, _castTouchedFrame = -1;
    private static bool _castTouchedOverflow;

    internal static void NoteCasterTouched(int i)
    {
        BeginCasterTouched();
        AppendCasterTouched(i);
    }
    /// <summary>Append a slot touched by the fold (ahead of <see cref="CasterPass.OnPassSlot"/>) without
    /// resetting the previous colour build's list -- <see cref="BeginCasterTouched"/> clears both once
    /// <c>BuildBatches</c> runs after the shadow pass has read them.</summary>
    private static void AppendCasterTouched(int i)
    {
        // reserve-then-write: the stage's workers append concurrently, after the main thread's Begin
        int n = System.Threading.Interlocked.Increment(ref _castTouchedN) - 1;
        if (n < _castTouched.Length) _castTouched[n] = i; else _castTouchedOverflow = true;
    }
    /// <summary>The per-frame reset, hoisted so it runs on the main thread before any worker can append.</summary>
    private static void BeginCasterTouched()
    {
        if (_castTouchedFrame != _frameSeq) { _castTouchedFrame = _frameSeq; _castTouchedN = 0; _castTouchedOverflow = false; }
    }
    internal static int CasterTouchedCount => _castTouchedN;
    internal static int CasterTouchedSlot(int k) => _castTouched[k];
    internal static bool CasterTouchedOverflow => _castTouchedOverflow;
    /// <summary>Off-device only: the self-check seeds the list and clears it again.</summary>
    internal static void ResetCasterTouched() { _castTouchedN = 0; _castTouchedFrame = -1; _castTouchedOverflow = false; }

    /// <summary>Publish the slot's cast admission, updating <see cref="CasterPass"/> incrementally when the slot is already listed.</summary>
    private static void SetCastOk(int i, bool ok)
    {
        if (_castOk[i] == ok) return;
        _castOk[i] = ok;
        CastFlipped(i, ok);
    }

    /// <summary>What <see cref="CasterPass"/> has to know of a slot that was turned on or off ahead of a pass.</summary>
    private static void CastFlipped(int i, bool ok)
    {
        // Off (a freed slot, an inactive LOD) is handed to the standing list's off queue: its entry turns into
        // a ghost and a zero-count draw at the next refresh. Only an on-flip the list cannot absorb re-collects.
        if (!ok)
        {
            CasterPass.NoteSlotOff(i);
            if (CasterPass.FlipCollect) CasterGen++;
            return;
        }
        if (CasterPass.FlipCollect || !CasterPass.InList(i))
        {
            CasterPass.NoteSlotAdmit(i);
            CasterGen++;
        }
        else AppendCasterTouched(i);
    }
    /// <summary>The stage turned a slot's cast permission on or off. The generation bump is deferred to the fold, one per
    /// frame; consumers compare generations.
    /// <para>A flip is NOT a membership change while the caster list already holds this tenant -- its refresh
    /// turns the entry off or on. Only a slot turning on that the list never collected needs a re-collect.</para></summary>
    private static void NoteCastFlip(int i, bool ok, ref StageCounters c)
    {
        if (!CasterPass.FlipCollect && (!ok || CasterPass.InList(i))) return;
        if (ok) CasterPass.NoteSlotAdmit(i);
        c.CastChanged = true;
    }
    internal static bool CastOk(int slot) => _castOk[slot];

    /// <summary>Cold diagnostic: what a caster slot IS -- its DB object's model, flags, scene (and whether that
    /// scene is a world one), position and the stored caster sphere.</summary>
    internal static string DescribeCasterSlot(int slot)
    {
        CasterSphere(slot, out float cx, out float cy, out float cz, out float r);
        string sph = $"sphere=({cx:F1},{cy:F1},{cz:F1}) r={r:F1}";
        int part = _oDbPart[slot];
        if (part < 0) return $"slot {slot} UNSEATED {sph}";
        DbId o = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(o)) return $"slot {slot} part {part} ORPHAN {sph}";
        int i = o.Index;
        DbId sc = SceneDb.ObjScene[i];
        bool world = SceneDb.Scenes.Valid(sc) && SceneDb.SceneIsWorld[sc.Index];
        return $"slot {slot} part {part} '{PartTree.NameOf(part)}' model='{SceneDb.ObjSeamModelName[i]}' flags={SceneDb.ObjFlags[i]} "
             + $"scene={sc.Value}{(world ? "(world)" : "(NOT world)")} visible={SceneDb.ObjVisible[i]} cls={(AlloyClass)_oCls[slot]} "
             + $"pos=({SceneDb.ObjPos[i].X:F1},{SceneDb.ObjPos[i].Y:F1},{SceneDb.ObjPos[i].Z:F1}) {sph}";
    }

    /// <summary>Cold diagnostic: is this slot's DB object in a scene that is not a world scene (a GUI panel's)?</summary>
    internal static bool CasterNotWorld(int slot)
    {
        int part = _oDbPart[slot];
        if (part < 0) return false;
        DbId o = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(o)) return true;
        DbId sc = SceneDb.ObjScene[o.Index];
        return !SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index];
    }
    /// <summary>Off-device only: the caster self-check seeds admission for its synthetic slots.</summary>
    internal static void SelfCheckCastOk(int slot, bool ok) => _castOk[slot] = ok;
    /// <summary>Off-device only: seeds a slot's stored caster sphere, which the vanish sweep reads as a
    /// departing caster's last known bounds.</summary>
    internal static void SelfCheckCasterSphere(int slot, float cx, float cy, float cz, float r)
    {
        _dCastSph[slot] = new Sphere { Center = new Vector3(cx, cy, cz), Radius = r };
    }
    internal static int SlotEnrollGen(int slot) => _gate[slot].EnrollGen;

    /// <summary>The mover LEVEL for one slot: its most recent build was also a build that moved something,
    /// and that build was last frame's or this frame's. The route walk no longer stamps slots it skips, so
    /// without the frame test a slot that moved on its last build would read as a mover for as long as it
    /// stays out of view; the fold publishes a moved record ahead of the shadow bracket, hence "this".</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool SlotRecMoved(int slot)
        => (uint)slot < (uint)MaxOwned
           && _recMovedAt[slot] == _gate[slot].RecFrame
           && (_gate[slot].RecFrame == _frameSeq - 1 || _gate[slot].RecFrame == _frameSeq);
    /// <summary>A dangly slot whose solve displaced it within <see cref="DanglyMoveHold"/> frames. A LEVEL:
    /// the stamp is re-read, never consumed.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool SlotDangly(int slot)
        => (uint)slot < (uint)MaxOwned && _oDangly[slot] && _frameSeq - _oDanglyMovedAt[slot] <= DanglyMoveHold;
    /// <summary>Is the slot a <c>PartDanglyMesh</c> at all, moving or not. Its VDO is committed every frame
    /// the solve runs, so the vertex-dirty mover term must not speak for it -- the measured verdict does.</summary>
    internal static bool SlotIsDangly(int slot) => _oDangly[slot];

    /// <summary>The dangly solve's report for <paramref name="part"/>: this frame's largest per-vertex
    /// displacement, accumulated against <paramref name="still"/> (infinity forces a move). True when the
    /// slot became a mover. Hot (per dangly part per frame), allocation-free. A part not (yet) seated is not a
    /// caster and needs no stamp.</summary>
    internal static bool NoteDanglyMoved(int part, float dist, float still)
    {
        int i = SlotOfPart(part);
        if (i < 0 || !Accumulate(ref _oDanglyAcc[i], dist, still)) return false;
        _oDanglyMovedAt[i] = _frameSeq;
        return true;
    }

    /// <summary>The ownership slot database part <paramref name="part"/> is seated in, or -1.</summary>
    private static int SlotOfPart(int part)
    {
        int i = (uint)part < SceneDb.MaxParts ? SceneDb.PartSlot[part] : -1;
        return i >= 0 && _oDbPart[i] == part ? i : -1;
    }

    /// <summary>The mover verdict: the displacement path length since the last report crosses the threshold.
    /// A <paramref name="still"/> of 0 reports every frame with any motion.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Accumulate(ref float acc, float dist, float still)
    {
        if (!float.IsFinite(acc) || acc < 0f) acc = 0f;
        if (float.IsNaN(dist) || dist <= 0f) return false;
        if (float.IsInfinity(dist)) { acc = 0f; return true; }
        float thresh = float.IsNaN(still) || still < 0f ? 0f : still;
        acc += dist;
        if (!(acc > thresh)) return false;
        acc = 0f;
        return true;
    }

    /// <summary>Entries in the draw order -- the caster walk's own bound.</summary>
    internal static int OrderCount => _orderCount;
    /// <summary>The ownership slot at draw-order position <paramref name="k"/>. Grouped by class then VAO,
    /// which is the order a bake wants to batch in anyway.</summary>
    internal static int OrderSlot(int k) => _order[k];

    /// <summary>The draw order, for the caster list to be collected out of.</summary>
    internal static ReadOnlySpan<int> Order => _order.Slice(0, _orderCount);

    /// <summary>What the caster list reads of the renderer, as it stands now; the numbers of the shadow pass are its own to add.</summary>
    internal static CasterTable.Pass CasterPassOf()
    {
        CasterTable.Flag flags = 0;
        if (_castTouchedOverflow) flags |= CasterTable.Flag.TouchedMore;
        if (Lod.Chars.V) flags |= CasterTable.Flag.Characters;
        if (Lod.PlayerFull.V) flags |= CasterTable.Flag.PlayerWhole;
        return new()
        {
            Columns = PlacedColumns(), Held = StageTable.Place(_oTri), Bone = StageTable.Place(_oBone), Slots = StageTable.Place(_oSlots),
            Coverage = StageTable.Place(_oA2c), Cloth = StageTable.Place(_oDangly), ClothMoved = StageTable.Place(_oDanglyMovedAt),
            Authored = (nint*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(SceneDb.ObjSeamLodModel1)),
            EnvMap = (nint*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(SceneDb.ObjEnvMap)),
            Traits = ContentPrograms.CasterTraits(out int features), Features = features,
            Touched = StageTable.Place(_castTouched), TouchedCount = _castTouchedN,
            Turn = _frameSeq, Generation = CasterGen, Epoch = _recEpoch, Player = _playerLod.PlayerRoot, Flags = flags,
        };
    }

    /// <summary>Everything one shadow caster is, resolved out of the ownership table and the records. Values,
    /// not references: the bake stages an index range and a slot number, and reads the rest through
    /// <c>uDraw[slot]</c> on the GPU.</summary>
    internal struct CasterFacts
    {
        public int Item, Prim, Vao;
        /// <summary>The ownership slot these facts came from; the bake resolves its index range from the
        /// arena draw arguments (<c>AlloyRenderer.DbCasterRange</c>).</summary>
        public int Slot;
        /// <summary>World sphere: centre and radius, both from <see cref="_dCastSph"/>.</summary>
        public float Cx, Cy, Cz, R;
        /// <summary>The material's diffuse alpha is REFLECTIVITY rather than coverage (env-mapped), so its
        /// cutout runs at the threshold that only drops empty texels.</summary>
        public bool EnvAlpha;
        /// <summary>An opaque part -- its content caster twin runs without alpha cutout unless faded.</summary>
        public bool Opaque;
        /// <summary>A blended part -- it casts at its record alpha (<c>rot.w</c>), so it takes the masked
        /// stage whatever its diffuse says.</summary>
        public bool Blended;
        /// <summary>An opaque or cutout part its object's fade has taken under 1: it casts dithered at its record
        /// alpha through the masked stage, so a half see-through creature casts a half-strength shadow.</summary>
        public bool Faded;
        /// <summary>A declared coverage part whose coverage the mask stage can READ (the diffuse alpha): it
        /// casts at the layer's own cut, dithered, so the shadow follows the coverage the draw uses.</summary>
        public bool Coverage;
        /// <summary>The content pair whose caster twin this part casts through (its depth is its own: the pair moves
        /// it or cuts it), or 0 for the plain caster stages.</summary>
        public int Content;
        /// <summary>The record changed on its last build -- the matrix, the fade, a material colour.</summary>
        public bool RecMoved;
        /// <summary>A <c>PartDanglyMesh</c> the solve displaced this frame or last -- a mover no record compare
        /// can see. Still danglies are casters, not movers (<see cref="SlotDangly"/>).</summary>
        public bool Dangly;
        /// <summary>Posed by bones, so it is exempt from the sub-texel LOD cull for the same reason the
        /// colour cull exempts it: the player's own shadow must not flicker out in a far cascade.</summary>
        public bool Skinned;
    }

    /// <summary>Resolve one ownership slot as a shadow caster. False = this slot casts nothing: it is not an
    /// opaque or cutout part, its ownership was revoked, or the record write refused it (see
    /// <see cref="_castOk"/>). Never false for a slot whose record is merely epoch-stale: with agreeing
    /// tenancy it still carries the right geometry, and geometry is all the depth stages read.</summary>
    internal static bool TryCaster(int slot, out CasterFacts f)
    {
        f = default;
        if ((uint)slot >= (uint)MaxOwned) return false;
        // Opaque, cutout and (#363) blended -- the last at its alpha, through the masked stage's dither. An
        // additive part emits light and water is its own pass. Same rule the caster census applied.
        if (_oTri[slot] == IntPtr.Zero || _oCls[slot] > (byte)AlloyClass.Blended) return false;
        // #328: tenancy and tile fade, as the level the record write left -- deliberately NOT the record
        // epoch, see RouteGate.EnrollGen for the once-a-second flicker asking the wider question produced.
        if (!_castOk[slot]) { CasterNoRecord++; return false; }
        return TryCasterGeom(slot, out f);
    }

    /// <summary>The content feature with caster twins available for this slot, or 0.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int CasterContentFeature(int slot, bool blended)
    {
        if ((uint)slot >= (uint)MaxOwned) return 0;
        int feat = ShaderFeatures.WithPose((int)_oFeat[slot * 4], _oBone[slot] >= 0);
        // Both caster twins exist together; Vulkan dispatches the layered variant.
        return (ContentPrograms.HasDeferred(feat)
                || (!blended && ContentPrograms.IsForwardOnly(feat))
                || (blended && (ContentPrograms.Cuts(feat) || ContentPrograms.SetsAlpha(feat))))
               && ContentPrograms.OwnDepth(feat)
               && ContentPrograms.CastProgram(feat, false) != 0
               && ContentPrograms.CastProgram(feat, true) != 0 ? feat : 0;
    }

    /// <summary><see cref="TryCaster"/> without the admission gate: the geometry facts of a freshly seated
    /// slot whose record has not landed yet, so the standing caster list can take it as an OFF entry that the
    /// stage's admission turns on.</summary>
    internal static bool TryCasterGeom(int slot, out CasterFacts f)
    {
        f = default;
        if ((uint)slot >= (uint)MaxOwned) return false;
        if (_oTri[slot] == IntPtr.Zero || _oCls[slot] > (byte)AlloyClass.Blended) return false;
        byte cls = _oCls[slot];
        bool blended = cls == (byte)AlloyClass.Blended;
        int bone = _oBone[slot];
        int content = CasterContentFeature(slot, blended);
        if (blended && bone >= 0 && content == 0) return false;
        f.Opaque = cls == (byte)AlloyClass.Opaque;
        f.Blended = blended;
        f.Faded = !blended && _castFaded[slot];
        f.Slot = slot;
        f.Item = _oItem[slot]; f.Prim = _oPrim[slot]; f.Vao = CasterVaoId(slot);
        f.EnvAlpha = (_oSlots[slot] & EnvSlot) != 0;
        f.Content = content;
        f.Skinned = bone >= 0;
        f.Coverage = cls == (byte)AlloyClass.Cutout && _oA2c[slot]
            && CoverageLayer.HasCoverageSource(ShaderFeatures.WithPose((int)_oFeat[slot * 4], bone >= 0));
        f.Dangly = SlotDangly(slot);
        f.RecMoved = SlotRecMoved(slot);
        MoverSphere(slot, out f.Cx, out f.Cy, out f.Cz, out f.R);
        return true;
    }

    /// <summary>A caster's sphere as the bake ADMITS it: unknown BOUNDS mean cast (an unknown TENANT does not
    /// -- that is <see cref="_castOk"/>), and a degenerate sphere becomes an infinite radius, which passes
    /// every reach test and fails every sub-texel one, so such a caster is neither culled nor LOD-dropped.
    /// COUNTED: an infinite mover defeats the re-bake predicate in every view it reaches (ADR 0019 S3).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void MoverSphere(int slot, out float cx, out float cy, out float cz, out float r)
    {
        ref Sphere s = ref _dCastSph[slot];
        if (float.IsFinite(s.Radius) && s.Radius > 0f
            && float.IsFinite(s.Center.X) && float.IsFinite(s.Center.Y) && float.IsFinite(s.Center.Z))
        {
            cx = s.Center.X; cy = s.Center.Y; cz = s.Center.Z; r = s.Radius;
            return;
        }
        cx = 0f; cy = 0f; cz = 0f; r = NeverCull;
        CasterDegenerate++;
    }

    /// <summary>Cold, for the <c>/shadow movers</c> dump: the slot's diffuse texture name, the one label a
    /// human can read. A DB slot has no Material, so its diffuse is a registry slot. Borrowed pointers,
    /// resolved inside the pass slot.</summary>
    internal static string SlotTexNameDb(int slot)
        => _oDbPart[slot] >= 0 ? TexRegistry.ResrefOf(DrawRecipe.Tex(_oDbRecipe[slot], 0)) : "-";

    /// <summary>Is this ownership slot posed by bones? The cheap gate the caster walk uses to put the
    /// skinned casters at the head of its list without resolving every slot twice.</summary>
    internal static bool SlotSkinned(int slot) => _oBone[slot] >= 0;

    /// <summary>The root <see cref="SceneDb"/> object index owning slot <paramref name="slot"/> (its attachment
    /// run root when valid, else its direct part object), or -1 when unseated or orphan.</summary>
    internal static int SlotOwnerObj(int slot)
    {
        if (!DbSlot(slot)) return -1;
        int part = _oDbPart[slot];
        if ((uint)part >= (uint)SceneDb.MaxParts) return -1;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return -1;
        DbId root = SceneDb.ObjRunRoot[obj.Index];
        return SceneDb.Objects.Valid(root) ? root.Index : obj.Index;
    }

    /// <summary>The last sphere written for a slot, live or revoked. A caster that VANISHED leaves no live
    /// entry to name the views it was standing in, so its last known sphere is what invalidates them.</summary>
    /// <summary>The caster sphere's radius without its pose slack: the bound a shadow view frames on.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float CasterFrameRadius(int slot)
    {
        float r = _dCastSph[slot].Radius;
        if (!float.IsFinite(r) || r <= 0f) return 0f;
        float sl = _dCastSlack[slot];
        if (!float.IsFinite(sl) || sl <= 0f) return r;
        float res = r - sl;
        return res > 0f ? res : 0f;
    }

    internal static void CasterSphere(int slot, out float cx, out float cy, out float cz, out float r)
    {
        Sphere s = _dCastSph[slot];
        cx = s.Center.X; cy = s.Center.Y; cz = s.Center.Z; r = s.Radius;
    }

    /// <summary>The caster VAO id is DENSE across both geometry sources: an engine slot keeps its VDO slot
    /// number, a DB slot (no VDO at all) takes <c>MaxVdos + </c><see cref="MeshArena.Fmt"/>, so the caster
    /// grouping cuts the arena's static and skinned sections apart as it cuts two VDOs apart and every
    /// VDO-indexed table still works after one range test.</summary>
    internal const int DbVaoBase = MaxVdos;

    /// <summary>Is this caster VAO id the mesh arena's rather than a VDO slot's?</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsArenaVao(int v) => v >= DbVaoBase;

    /// <summary>The caster VAO id for an ownership slot, from whichever source it draws out of.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int CasterVaoId(int slot)
        => DbSlot(slot) ? DbVaoBase + (int)MeshArena.FormatOf(DrawRecipe.Range(_oDbRecipe[slot])) : _oVao[slot];

    /// <summary>The arena's vertex format always carries UVs (pos3 nrm3 uv2 ...), so a DB caster can always be
    /// alpha-masked; a caster VAO id that is not the arena's names no geometry Alloy draws.</summary>
    internal static bool VdoHasUv(int v) => IsArenaVao(v);

    /// <summary>Has this caster VAO id geometry on the device to bake from? Only the arena's sections hold
    /// any, and one is drawable once its vertex and index buffers are uploaded; false means the caster does
    /// not cast this frame.</summary>
    internal static bool CasterGeometry(int v)
        => IsArenaVao(v) && MeshArena.Resident((MeshArena.Fmt)(v - DbVaoBase));

    /// <summary>Triage: what the bake will transform this slot by, beside what the engine says it is right
    /// now. The record is the shadow pass's ONE input for placement, so a disagreement here is the whole bug.
    /// <para><paramref name="lag"/> is the record's translation, <paramref name="live"/> the node's this
    /// instant: one frame's motion apart on a mover, identical on a still part, wildly apart if never built.</para></summary>
    internal static void CasterProbe(int slot, out Vector3 lag, out Vector3 live,
                                     out bool mx, out bool known, out int feat)
    {
        ref DrawRecordBlock rec = ref _dData[slot];
        lag = new Vector3(rec.Model.M41, rec.Model.M42, rec.Model.M43);
        feat = (int)rec.FeatX;
        mx = _oMx[slot];
        known = _gate[slot].RecGen == _recEpoch;
        // CX-103: "live" is what Alloy composes for the slot THIS instant, not what the engine's draw-bucket
        // build left at vp+0x18 -- the record is built from the composition, so that is the pair that has to
        // agree. alloy.xformcheck is where the engine's matrix is compared.
        // CX-120 (R1-35): a DB slot's live matrix is its column -- there is nothing to compose and the
        // _oTri below is a sentinel that would fault if this diagnostic dereferenced it.
        live = _oDbPart[slot] >= 0 ? SceneDb.PartWorld[_oDbPart[slot]].Translation : Vector3.Zero;
    }
}
