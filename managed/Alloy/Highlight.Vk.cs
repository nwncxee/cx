using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

using static CX.Alloy.AlloyRenderer;

namespace CX.Alloy;

internal static unsafe partial class Highlight
{
    /// <summary>This frame's outline and glow-occluder draws on Vulkan, the roots' colours, which roots the mask
    /// covers, and generation-stamped per-object lookup tables so target collection and draw matching stay O(1).</summary>
    private sealed class HlVkState
    {
        public int[] Draw = new int[InitHlDraws], Root = new int[InitHlDraws], Grp = new int[InitHlDraws];
        public bool[] Cut = new bool[InitHlDraws];
        public int[] GlowDraw = new int[InitHlDraws], GlowGrp = new int[InitHlDraws];
        public readonly Vector3[] Cols = new Vector3[MaxHlRoots];
        public readonly bool[] Masked = new bool[MaxHlRoots];
        public readonly bool[] OutlineRoot = new bool[MaxHlRoots];
        public readonly int[] TargetStamp = new int[SceneDb.MaxObjects];
        public readonly ushort[] TargetRoot = new ushort[SceneDb.MaxObjects];
        public readonly int[] GlowStamp = new int[SceneDb.MaxObjects];
        public int N, GlowN, Roots, Stamp, GlowStampSeq;
        public bool OutlineActive;
    }

    private static readonly HlVkState _vkHl = new();

    /// <summary>Initial and ceiling draw capacities for the Vulkan mask and glow-occluder passes; grows on demand.</summary>
    private const int InitHlDraws = 4096, MaxHlDraws = 65536;

    /// <summary>Advance a generation stamp, clearing <paramref name="stamps"/> only on 32-bit wrap.</summary>
    private static int NextStamp(int[] stamps, ref int seq)
    {
        int next = unchecked(++seq);
        if (next != 0) return next;
        Array.Clear(stamps);
        seq = 1;
        return 1;
    }

    /// <summary>Double the outline draw arrays up to <see cref="MaxHlDraws"/>; false at the ceiling.</summary>
    private static bool GrowOutline(HlVkState s)
    {
        int cap = s.Draw.Length;
        if (cap >= MaxHlDraws) return false;
        int next = Math.Min(cap * 2, MaxHlDraws);
        Array.Resize(ref s.Draw, next);
        Array.Resize(ref s.Root, next);
        Array.Resize(ref s.Grp, next);
        Array.Resize(ref s.Cut, next);
        return true;
    }

    /// <summary>Double the glow-occluder draw arrays up to <see cref="MaxHlDraws"/>; false at the ceiling.</summary>
    private static bool GrowGlowOccl(HlVkState s)
    {
        int cap = s.GlowDraw.Length;
        if (cap >= MaxHlDraws) return false;
        int next = Math.Min(cap * 2, MaxHlDraws);
        Array.Resize(ref s.GlowDraw, next);
        Array.Resize(ref s.GlowGrp, next);
        return true;
    }

    /// <summary>Mark every transitive rider of <paramref name="parent"/> that inherits its highlight into
    /// <see cref="HlVkState.TargetStamp"/> / <see cref="HlVkState.TargetRoot"/>, keeping any already-stamped root.</summary>
    private static void MarkAttached(HlVkState s, DbId parent, ushort rootSlot, int stamp, int depth)
    {
        if (depth >= MaxAttachDepth) return;
        for (int k = SceneDb.FirstRider(parent.Index); k != 0; k = SceneDb.NextRider(k - 1))
        {
            int c = k - 1;
            if (!SceneDb.Objects.LiveAt(c) || SceneDb.RiderParent(c).Value != parent.Value) continue;
            if (s.TargetStamp[c] == stamp) continue;
            if (IncludeAttached(c))
            {
                s.TargetStamp[c] = stamp;
                s.TargetRoot[c] = rootSlot;
            }
            // Walk past excluded containers too, matching Gob::GetAttachedGobs's transitive closure.
            MarkAttached(s, SceneDb.Objects.IdAt(c), rootSlot, stamp, depth + 1);
        }
    }

    /// <summary>Is a part of draw class <paramref name="cls"/> a surface the outline goes round? Water and glows are not.</summary>
    internal static bool Outlined(int cls) => cls is <= (int)AlloyClass.Blended or (int)AlloyClass.Glass;

    internal static bool OutlineKind(bool mixed, int kind) => !mixed || kind == EngineLayout.GobKindPlaceable;

    /// <summary>The outline's draws on Vulkan, gathered off the staged batches: every highlighted root the source
    /// hook claimed and its transitive propagating attachments, matched against the staged batches up to the blended
    /// class's end, and glass. A root with no masked draw is left to <see cref="StageGlowVk"/>. Returns the draws gathered.</summary>
    internal static int GatherVk(int groups)
    {
        HlVkState s = _vkHl;
        s.N = 0;
        s.OutlineActive = Renderer.OutlineHighlight;
        DbId dbScene = AlloyRenderer.DbPassScene;
        int nGobs = Math.Min(SceneFeed.HighlightCount(dbScene), MaxHlRoots);
        s.Roots = nGobs;
        Array.Clear(s.Masked, 0, nGobs);
        for (int i = 0; i < nGobs; i++)
        {
            SceneFeed.HighlightAt(dbScene, i, out _, out Vector3 c);
            s.Cols[i] = c;
        }
        if (nGobs == 0 || !s.OutlineActive) return 0;
        bool mixed = Renderer.Highlight.V == "mixed";
        int stamp = NextStamp(s.TargetStamp, ref s.Stamp);
        bool any = false;
        // Mark owned roots first so an independently highlighted child keeps its own root colour.
        for (int i = 0; i < nGobs; i++)
        {
            SceneFeed.HighlightAt(dbScene, i, out DbId o, out _);
            s.OutlineRoot[i] = false;
            if (!SceneDb.Objects.Valid(o)) continue;
            if (mixed && !OutlineKind(mixed, FacadeParts.ExternalDataType(o)))
            {
                // Reserve an independent glow root so a parent cannot claim its attachments.
                s.TargetStamp[o.Index] = stamp;
                s.TargetRoot[o.Index] = 0;
                continue;
            }
            if (!OwnedHighlightDb(o)) continue;
            s.OutlineRoot[i] = true;
            s.TargetStamp[o.Index] = stamp;
            s.TargetRoot[o.Index] = (ushort)(i + 1);
            any = true;
        }
        if (!any) return 0;
        for (int i = 0; i < nGobs; i++)
        {
            SceneFeed.HighlightAt(dbScene, i, out DbId o, out _);
            if (!SceneDb.Objects.Valid(o) || s.TargetStamp[o.Index] != stamp || s.TargetRoot[o.Index] != (ushort)(i + 1)) continue;
            MarkAttached(s, o, (ushort)(i + 1), stamp, 0);
        }
        for (int g = 0; g < groups; g++)
        {
            if (!Outlined(_batch[g].Cls)) continue;
            if (ShaderFeatures.OutOfPrepass(_batch[g].Feat) && !AlloyRenderer.VkMaskTwinReady(_batch[g].Feat)) continue;
            for (int j = _batch[g].Start; j < _batch[g].Start + _batch[g].Len; j++)
            {
                int slot = _dSlot[j];
                if (!DbSlot(slot)) continue;
                int part = _oDbPart[slot];
                if (SceneDb.PartAlpha[part] <= 0f || AlloyRenderer.DbUntextured(slot)) continue;
                DbId po = SceneDb.PartObj[part];
                if (!SceneDb.Objects.Valid(po) || s.TargetStamp[po.Index] != stamp) continue;
                int root = s.TargetRoot[po.Index] - 1;
                if (root < 0) continue;
                if (s.N == s.Draw.Length && !GrowOutline(s)) return s.N;
                s.Draw[s.N] = j; s.Grp[s.N] = g; s.Root[s.N] = root; s.Cut[s.N] = _batch[g].Cls == (byte)AlloyClass.Cutout;
                s.Masked[root] = true;
                s.N++;
            }
        }
        return s.N;
    }

    /// <summary>The mask drew nothing this frame (its program or target was refused), so every root falls to the glow.</summary>
    internal static void UnmaskVk()
    {
        _vkHl.OutlineActive = false;
        Array.Clear(_vkHl.Masked, 0, _vkHl.Roots);
    }

    /// <summary>Does <paramref name="obj"/> itself carry any enabled, textured opaque/cutout/blended/glass mesh part that
    /// the outline mask can draw when visible? False for invisible or untextured proxy placeables.</summary>
    internal static bool ObjectHasOutlineMesh(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return false;
        int first = SceneDb.ObjPartFirst[obj.Index], count = SceneDb.ObjPartCount[obj.Index];
        for (int p = first; p < first + count; p++)
        {
            if (SceneDb.PartMerged[p] || SceneDb.PartAlpha[p] <= 0f) continue;
            int recipe = SceneDb.PartRecipe[p];
            if (recipe < 0 || !Outlined(DrawRecipe.Cls(recipe))) continue;
            if (SceneDb.PartTex(p, recipe, 0).IsNull) continue;
            bool enabled = true;
            for (int a = p; a >= first; a = SceneDb.PartParent[a])
            {
                if (!SceneDb.PartEnabled[a]) { enabled = false; break; }
                if (SceneDb.PartParent[a] < 0) break;
            }
            if (enabled) return true;
        }
        return false;
    }

    /// <summary>Does <paramref name="root"/> or any transitive propagating rider carry outlineable geometry?</summary>
    private static bool HasOutlineGeometry(HlVkState s, DbId root, int stamp)
        => ObjectHasOutlineMesh(root) || RidersHaveOutlineMesh(s, root, stamp, 0);

    private static bool RidersHaveOutlineMesh(HlVkState s, DbId parent, int stamp, int depth)
    {
        if (depth >= MaxAttachDepth) return false;
        for (int k = SceneDb.FirstRider(parent.Index); k != 0; k = SceneDb.NextRider(k - 1))
        {
            int c = k - 1;
            if (!SceneDb.Objects.LiveAt(c) || SceneDb.RiderParent(c).Value != parent.Value) continue;
            if (s.GlowStamp[c] == stamp) continue;
            s.GlowStamp[c] = stamp;
            DbId cid = SceneDb.Objects.IdAt(c);
            if (IncludeAttached(c) && ObjectHasOutlineMesh(cid)) return true;
            if (RidersHaveOutlineMesh(s, cid, stamp, depth + 1)) return true;
        }
        return false;
    }

    /// <summary>Stage every transitive rider of <paramref name="parent"/> that inherits its glow.</summary>
    private static void StageGlowAttached(HlVkState s, DbId parent, Vector3 rgb, int stamp, int depth)
    {
        if (depth >= MaxAttachDepth) return;
        for (int k = SceneDb.FirstRider(parent.Index); k != 0; k = SceneDb.NextRider(k - 1))
        {
            int c = k - 1;
            if (!SceneDb.Objects.LiveAt(c) || SceneDb.RiderParent(c).Value != parent.Value) continue;
            if (s.GlowStamp[c] == stamp) continue;
            s.GlowStamp[c] = stamp;
            DbId cid = SceneDb.Objects.IdAt(c);
            if (IncludeAttached(c)) GobGlow.StageTree(cid, rgb);
            StageGlowAttached(s, cid, rgb, stamp, depth + 1);
        }
    }

    /// <summary>Stage every highlighted root the mask does not cover into <see cref="GobGlow"/>: unclaimed channels,
    /// un-outlineable objects (e.g. invisible placeables), or all roots when outline mode is off. Owned outlineable
    /// objects culled out of this frame's draws do not fall back to glow. Returns the quads staged.</summary>
    internal static int StageGlowVk(Vector3 eye)
    {
        HlVkState s = _vkHl;
        if (s.Roots == 0) return 0;
        DbId dbScene = AlloyRenderer.DbPassScene;
        GobGlow.Begin(dbScene, eye);
        for (int i = 0; i < s.Roots; i++)
        {
            if (s.Masked[i]) continue;
            SceneFeed.HighlightAt(dbScene, i, out DbId root, out _);
            if (!SceneDb.Objects.Valid(root)) continue;
            if (s.OutlineActive && s.OutlineRoot[i])
            {
                int checkStamp = NextStamp(s.GlowStamp, ref s.GlowStampSeq);
                s.GlowStamp[root.Index] = checkStamp;
                if (HasOutlineGeometry(s, root, checkStamp)) continue;
            }
            Vector3 rgb = GobGlow.RootColour(root, s.Cols[i]);
            int stamp = NextStamp(s.GlowStamp, ref s.GlowStampSeq);
            s.GlowStamp[root.Index] = stamp;
            GobGlow.StageTree(root, rgb);
            StageGlowAttached(s, root, rgb, stamp, 0);
        }
        return GobGlow.Staged().Length;
    }

    /// <summary>Gathered draw <paramref name="k"/>: its draw index, its batch, its root's colour and its depth rule.</summary>
    internal static (int Draw, int Group, Vector3 Colour, bool Cutout) VkDraw(int k)
    {
        HlVkState s = _vkHl;
        return (s.Draw[k], s.Grp[k], s.Cols[s.Root[k]], s.Cut[k]);
    }

    /// <summary>Opaque, cutout and blended draws of every highlighted root the outline did not cover (and everything
    /// riding it), for the glow occluder mask. A blended draw counts by its alpha, so hair and cloth hide the glow as
    /// vanilla's do and a fading or concealed creature still shows it through itself; one that adds to the screen
    /// instead of covering it hides nothing and is left out.</summary>
    internal static int GatherGlowOcclVk(int groups)
    {
        HlVkState s = _vkHl;
        s.GlowN = 0;
        if (s.Roots == 0) return 0;
        DbId dbScene = AlloyRenderer.DbPassScene;
        int stamp = NextStamp(s.GlowStamp, ref s.GlowStampSeq);
        bool any = false;
        for (int i = 0; i < s.Roots; i++)
        {
            if (s.Masked[i]) continue;
            SceneFeed.HighlightAt(dbScene, i, out DbId o, out _);
            if (!SceneDb.Objects.Valid(o)) continue;
            s.GlowStamp[o.Index] = stamp;
            any = true;
        }
        if (!any) return 0;
        int end = groups < _gBlendEnd ? groups : _gBlendEnd;
        for (int g = 0; g < end; g++)
        {
            if (g >= _gOpaqueEnd && _batch[g].Dst != Issue.AuroraOneMinusSrcAlpha) continue;
            if (ShaderFeatures.OutOfPrepass(_batch[g].Feat) && !AlloyRenderer.VkMaskTwinReady(_batch[g].Feat)) continue;
            for (int j = _batch[g].Start; j < _batch[g].Start + _batch[g].Len; j++)
            {
                int slot = _dSlot[j];
                if (!DbSlot(slot)) continue;
                int part = _oDbPart[slot];
                if (SceneDb.PartAlpha[part] <= 0f || AlloyRenderer.DbUntextured(slot)) continue;
                DbId po = SceneDb.PartObj[part];
                if (!SceneDb.Objects.Valid(po)) continue;
                DbId run = SceneDb.ObjRunRoot[po.Index];
                if (s.GlowStamp[po.Index] != stamp && (!SceneDb.Objects.Valid(run) || s.GlowStamp[run.Index] != stamp)) continue;
                if (s.GlowN == s.GlowDraw.Length && !GrowGlowOccl(s)) return s.GlowN;
                s.GlowDraw[s.GlowN] = j; s.GlowGrp[s.GlowN] = g;                s.GlowN++;
            }
        }
        return s.GlowN;
    }

    /// <summary>Gathered glow-occluder draw <paramref name="k"/>: its draw index and its batch, with no colour of its own and the
    /// biased depth rule.</summary>
    internal static (int Draw, int Group, Vector3 Colour, bool Cutout) VkGlowOcclDraw(int k)
    {
        HlVkState s = _vkHl;
        return (s.GlowDraw[k], s.GlowGrp[k], Vector3.One, false);
    }

    /// <summary>The fill's opacity in mode <paramref name="mode"/>: none where only the outline is wanted.</summary>
    internal static float FillOf(string mode) => mode == Renderer.HighlightOutlineOnly ? 0f : FillAlpha;

    /// <summary>The mask's bias toward the viewer.</summary>
    internal const float VkBiasFactor = MaskOffsetFactor, VkBiasUnits = MaskOffsetUnits;

    /// <summary>Oracle: the Rust mirrors' sizes, hand-worked channel priority tables, and synthetic attachment trees
    /// (composite weapon sub-parts, grafted body parts, effect-classified exclusions, and >300 targets).</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Highlight.SelfCheck");
        check.Expect(OutlineKind(true, EngineLayout.GobKindPlaceable), "Mixed outlines placeables");
        check.Expect(!OutlineKind(true, EngineLayout.GobKindCreature) && !OutlineKind(true, 0), "Mixed keeps creatures and unknown roots on glow");
        check.Expect(OutlineKind(false, EngineLayout.GobKindCreature), "The original outline mode still includes creatures");
        check.Expect(Renderer.Outlines("outline") && Renderer.Outlines("mixed") && Renderer.Outlines(Renderer.HighlightOutlineOnly) && !Renderer.Outlines("glow"),
                     "every mode but glow runs the outline's mask");
        check.Expect(FillOf(Renderer.HighlightOutlineOnly) == 0f && FillOf("outline") == FillAlpha && FillOf("mixed") == FillAlpha,
                     "the outline-only mode, and no other, draws no fill over the model");
        check.Expect(RustHost.cxrs_alloy_highlight_abi_size() == (nuint)sizeof(RustAlloyHlFrame)
                  && RustHost.cxrs_alloy_highlight_out_size() == (nuint)sizeof(RustAlloyHlOut),
                     $"the highlight's mirrors are {sizeof(RustAlloyHlFrame)} and {sizeof(RustAlloyHlOut)} bytes here and "
                   + $"{RustHost.cxrs_alloy_highlight_abi_size()} and {RustHost.cxrs_alloy_highlight_out_size()} in Rust");

        Span<int> active = stackalloc int[HiliteChannels], glow = stackalloc int[HiliteChannels];
        active[2] = 1; glow[2] = 1;
        check.Expect(ClaimDecision(active, glow, DefHlChannels, out int w1, out bool c1) && w1 == 2 && c1,
                     "Tab channel (2) with glow on claims the outline");
        active[1] = 1; glow[1] = 0;
        check.Expect(!ClaimDecision(active, glow, DefHlChannels, out int w2, out _) && w2 == 1,
                     "winning channel with glow off leaves any existing claim untouched");
        active.Clear();
        check.Expect(!OutlineChannel(active, DefHlChannels), "with no channel active no highlight colour is the outline's");
        active[3] = 1;
        check.Expect(!OutlineChannel(active, DefHlChannels), "a spell's own highlight keeps its tint in every mode");
        active[2] = 1;
        check.Expect(OutlineChannel(active, DefHlChannels), "a hover that wins over the spell is the outline's");
        active.Clear(); glow.Clear();
        active[3] = 1; glow[3] = 1;
        check.Expect(ClaimDecision(active, glow, DefHlChannels, out int w3, out bool c3) && w3 == 3 && !c3,
                     "VFX channel (3) with glow on releases the outline claim to engine glow");
        active.Clear(); glow.Clear();
        check.Expect(ClaimDecision(active, glow, DefHlChannels, out int w4, out bool c4) && w4 == -1 && !c4,
                     "no active channel drops the outline claim");

        CheckAttachments(check);
        return check.Ok;
    }

    /// <summary>Exercises transitive attachment collection over temporary SceneDb objects and cleans them all up.</summary>
    private static void CheckAttachments(Checker check)
    {
        const int crowdCount = 300;
        var owned = new DbId[9 + crowdCount];
        int nOwned = 0;
        DbId Alloc(uint flags, ModelDef? model = null)
        {
            DbId id = SceneDb.Objects.Alloc();
            if (id.IsNull) return default;
            owned[nOwned++] = id;
            int i = id.Index;
            SceneDb.ObjSeamFlags[i] = flags;
            SceneDb.ObjModel[i] = model;
            SceneDb.ObjAttachPart[i] = -1;
            return id;
        }
        try
        {
            uint prop = (uint)SeamFlag.PropagateHighlight;
            uint grafted = (uint)SeamFlag.Composed;
            var fxModel = new ModelDef { Name = "cx_hl_fx", Classification = HitTest.ClassEffect };
            var solidModel = new ModelDef { Name = "cx_hl_solid", Classification = 0 };

            DbId creature = Alloc(prop, solidModel);
            DbId bodyGraft = Alloc(grafted, fxModel);
            DbId refOnGraft = Alloc(prop | grafted, solidModel);
            DbId weaponPart1 = Alloc(prop, solidModel);
            DbId weaponPart2 = Alloc(prop, solidModel);
            DbId weaponPart3 = Alloc(prop, solidModel);
            DbId noPropMid = Alloc(0u, solidModel);
            DbId grandKid = Alloc(prop, solidModel);
            DbId fxRider = Alloc(prop, fxModel);
            if (fxRider.IsNull) { check.Expect(false, "could not allocate fixture objects"); return; }

            SceneDb.SetAttachTo(bodyGraft.Index, creature);
            SceneDb.SetAttachTo(refOnGraft.Index, bodyGraft);
            SceneDb.SetAttachTo(weaponPart1.Index, creature);
            SceneDb.SetAttachTo(weaponPart2.Index, weaponPart1);
            SceneDb.SetAttachTo(weaponPart3.Index, weaponPart1);
            SceneDb.SetAttachTo(noPropMid.Index, creature);
            SceneDb.SetAttachTo(grandKid.Index, noPropMid);
            SceneDb.SetAttachTo(fxRider.Index, creature);

            for (int k = 0; k < crowdCount; k++)
            {
                DbId piece = Alloc(prop | grafted, solidModel);
                if (!piece.IsNull) SceneDb.SetAttachTo(piece.Index, creature);
            }

            var st = new HlVkState();
            int stamp = NextStamp(st.TargetStamp, ref st.Stamp);
            st.TargetStamp[creature.Index] = stamp;
            st.TargetRoot[creature.Index] = 1;
            // Independent root on weaponPart3 must keep its own slot (2) when creature's walk reaches it.
            st.TargetStamp[weaponPart3.Index] = stamp;
            st.TargetRoot[weaponPart3.Index] = 2;
            MarkAttached(st, creature, 1, stamp, 0);

            check.Expect(st.TargetStamp[bodyGraft.Index] == stamp && st.TargetRoot[bodyGraft.Index] == 1,
                         "grafted body piece inherits parent highlight regardless of PropagateHighlight or Classification");
            check.Expect(st.TargetStamp[refOnGraft.Index] == stamp && st.TargetRoot[refOnGraft.Index] == 1,
                         "depth-2 attachment on a grafted piece is captured");
            check.Expect(st.TargetStamp[weaponPart1.Index] == stamp && st.TargetStamp[weaponPart2.Index] == stamp
                         && st.TargetRoot[weaponPart2.Index] == 1,
                         "held composite weapon part1 (depth 1) and part2 (depth 2) are both captured");
            check.Expect(st.TargetStamp[weaponPart3.Index] == stamp && st.TargetRoot[weaponPart3.Index] == 2,
                         "an independently highlighted child keeps its own root slot");
            check.Expect(st.TargetStamp[noPropMid.Index] != stamp && st.TargetStamp[grandKid.Index] == stamp,
                         "non-propagating container is skipped while propagating descendants below it are still reached");
            check.Expect(st.TargetStamp[fxRider.Index] != stamp,
                         "effect-classified attached model is excluded as in Scene::DoHighlightGob");

            int markedCrowd = 0;
            for (int k = 9; k < nOwned; k++)
                if (st.TargetStamp[owned[k].Index] == stamp && st.TargetRoot[owned[k].Index] == 1) markedCrowd++;
            check.Expect(markedCrowd == crowdCount,
                         "all 300 attached pieces are captured with no 256-target cutoff");

            int gStamp = NextStamp(st.GlowStamp, ref st.GlowStampSeq);
            st.GlowStamp[creature.Index] = gStamp;
            check.Expect(!HasOutlineGeometry(st, creature, gStamp),
                         "an object with no staged textured parts reports no outline geometry so invisible placeables fall back to glow");
        }
        finally
        {
            for (int k = nOwned - 1; k >= 0; k--)
            {
                DbId id = owned[k];
                if (!SceneDb.Objects.Valid(id)) continue;
                SceneDb.SetAttachTo(id.Index, default);
                SceneDb.ObjAttachPart[id.Index] = -1;
                SceneDb.ObjSeamFlags[id.Index] = 0;
                SceneDb.ObjModel[id.Index] = null;
                SceneDb.Objects.Free(id);
            }
        }
    }
}
