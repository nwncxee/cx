using System;
using CX.Alloy.Db;

namespace CX.Alloy;

/// <summary>The stage of the parts a fold changed, ahead of any pass, so that who is out of view casts from where it stands now. C# asks
/// the arena, the registry and the content programs what they know of each; Rust writes a run of them with one call
/// (<see cref="StageTable.Fold"/>).</summary>
public sealed unsafe partial class AlloyRenderer
{
    private sealed class FoldStageState
    {
        /// <summary>The seats one call takes.</summary>
        public const int Room = 256;
        public readonly StageTable.Seated[] Named = StageTable.Pinned<StageTable.Seated>(Room);
        public int N;
        public readonly StageTable.Pass[] Pass = StageTable.Pinned<StageTable.Pass>(1);
        /// <summary><see cref="Pass"/> was filled for this fold, whose next run is staged with the same.</summary>
        public bool Filled;
        public readonly int[] Dirty = StageTable.Pinned<int>(2 * Room), Touched = StageTable.Pinned<int>(2 * Room), Bounds = StageTable.Pinned<int>(2 * Room);
    }
    private static readonly FoldStageState _foldStage = new();

    /// <summary>Stages slot <paramref name="i"/> now. False when its part has no resident geometry yet (counted, asked again next
    /// frame).</summary>
    internal static bool DbStage(int i)
    {
        bool named = DbNameStage(i);
        DbStageNamed();
        return named;
    }

    /// <summary>Names slot <paramref name="i"/> for the next <see cref="DbStageNamed"/>; false as <see cref="DbStage"/> has it.</summary>
    internal static bool DbNameStage(int i)
    {
        int part = _oDbPart[i];
        if (part < 0) return false;
        int recipe = _oDbRecipe[i], range = DrawRecipe.Range(recipe);
        // the base run is the residency probe; the drawn level is the batch row's
        if (range < 0 || !MeshArenaDraw.Draw(range, 0, out _, out _, out _)) { _dbNoRange++; return false; }
        if (!SceneDb.Objects.Valid(SceneDb.PartObj[part])) { DbSyncCastOk(i); return false; }

        int feat = (int)PlacedColumns()->Feat[i].X;
        bool posed = _oBone[i] >= 0, lit = _oLit[i];
        bool fresh = _gate[i].RecGen != _recEpoch || _gate[i].RecEnroll != _gate[i].EnrollGen;
        StageTable.Fact facts = 0;
        if (fresh && ((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0) facts |= StageTable.Fact.Effect;
        if (lit && DbUntextured(i)) facts |= StageTable.Fact.Bare;
        if (ContentPrograms.MayMove(feat)) facts |= StageTable.Fact.Deforms;
        if (posed && _oCls[i] == (byte)AlloyClass.Blended && CasterContentFeature(i, blended: true) != 0) facts |= StageTable.Fact.Casts;
        if (!SceneDb.Parts.LiveAt(part)) facts |= StageTable.Fact.Gone;
        FoldStageState f = _foldStage;
        if (f.N == FoldStageState.Room) DbStageNamed(goesOn: true);
        f.Named[f.N++] = new()
        {
            Slot = i, Facts = facts, Feat = ShaderFeatures.WithPose(feat, posed),
            Slack = posed && (DrawRecipe.Flags(recipe) & RecipeFlag.Dangly) != 0 ? DbAnim.DanglyCasterSlack(part) : 0f,
            Maps = !lit ? 0 : fresh || _recTexStamp[i] == 0 ? BoundMaps(i, part, recipe, feat) : _recSlotMask[i],
        };
        return true;
    }

    /// <summary>The slot mask of a part no pass has resolved yet: without the maps that are not there.</summary>
    private static int BoundMaps(int i, int part, int recipe, int feat)
    {
        int maps = _oSlots[i];
        for (int s = 1; s < TexHandles.MaterialSlots; s++)
            if (TexRegistry.Handle(DbTexOf(part, recipe, s)) == 0) maps &= ~DrawRecipe.MaskBitOf(s, feat);
        return maps;
    }

    /// <summary>Stages the slots that were named, and sends what that wrote. An area that comes has a run for every part, so while the
    /// fold <paramref name="goesOn"/> only what its own lines can move is told anew.</summary>
    internal static void DbStageNamed(bool goesOn = false)
    {
        FoldStageState f = _foldStage;
        int n = f.N;
        bool filled = f.Filled;
        f.Filled = goesOn && (filled || n != 0);
        if (n == 0) return;
        f.N = 0;
        ref StageTable.Pass pass = ref f.Pass[0];
        if (filled)
        {
            pass.Epoch = _recEpoch; pass.Frame = _frameSeq; pass.Poses = Math.Min(_boneSlots, PoseTable.Slots);
            pass.AnyWet = FluidWater.HasAnyWet; pass.AnyBob = FluidWater.HasAnyBob;
        }
        else
        {
            pass = StagePassOf(0, false);
            pass.Dirty = StageTable.Place(f.Dirty); pass.Touched = StageTable.Place(f.Touched); pass.Bounds = StageTable.Place(f.Bounds);
        }
        StageTable.Wrote did = StageTable.Fold(StageTable.Place(f.Pass), StageTable.Place(f.Named), n);

        foreach (int slot in f.Dirty.AsSpan(0, did.Dirty)) MarkRecordDirty(slot);
        foreach (int one in f.Touched.AsSpan(0, did.Touched))
        {
            int slot = one >> StageTable.Touch.Shift;
            if ((one & StageTable.Touch.Flipped) != 0) { CastFlipped(slot, (one & StageTable.Touch.Casts) != 0); continue; }
            // the last pass's list goes on: the shadow pass has yet to read it
            AppendCasterTouched(slot);
            if ((one & StageTable.Touch.StillBox) == 0) continue;
            _staticBox.Gen++;
            if (InStaticBatch(slot)) _staticBox.BatchGen++;
        }
        foreach (int slot in f.Bounds.AsSpan(0, did.Bounds)) MarkSphereDirty(slot);
        CasterGen += did.Fades;
        BoxGen += did.Boxes;
        _dbCastOn += did.CastsOn; _dbCastOff += did.CastsOff;
        RecTile += did.Tiles; RecObject += did.Objects; RecCreature += did.Creatures;
    }
}
