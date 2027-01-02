using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Numerics;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

/// <summary><b>The stable half of a draw, interned per <c>(ModelDef, node)</c>.</b> Every term in it is a
/// property of the MODEL, not of the instance -- a thousand doors of one resref share one recipe -- so a part
/// needs only <see cref="SceneDb.PartRecipe"/>. Interned, not cached: a recipe is immutable and lives as long as
/// its <see cref="ModelDef"/>, so its index is safe to hold across frames and threads with no identity test.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>Distinct recipes held at once: a long session's worth of areas. A full table evicts idle models to
    /// make room (<see cref="MakeRoom"/>), so only what the area draws can fill it.</summary>
    internal const int Max = 1 << 16;

    /// <summary>Texture slots a recipe names: diffuse, the seven map slots (five maps, flow, AO), then the
    /// four PALETTE slots. The palette four are held but never BOUND -- the lit stage spends texture units
    /// 0..30, so they reach their one reader as handles in <see cref="ContentTable"/>' row.</summary>
    internal const int TexSlots = 1 + AlloyRenderer.MapSlots + AlloyRenderer.PalSlots;
    /// <summary>The map slot of <c>texture6</c>, which a content pair's stage reads as <c>texUnit6</c>. An unlit env-mapped
    /// part's record has the map it reflects there.</summary>
    internal const int FlowSlot = 5;
    /// <summary>The recipe slot of the AO map, which reads <c>.mtr</c> <c>texture11</c>, not <c>texture7</c>.</summary>
    private const int AoRecipeSlot = 1 + AlloyRenderer.AoSlot;
    /// <summary>The first PALETTE recipe slot, which reads <c>.mtr</c> <see cref="AlloyRenderer.PalTexture0"/>
    /// (<c>texture7</c>); the other three follow it in <c>.mtr</c> order.</summary>
    private const int PalRecipeSlot0 = 1 + AlloyRenderer.MapSlots;

    /// <summary>The <c>.mtr</c> <c>textureN</c> a recipe slot reads: its own index, except the AO slot and the
    /// four palette slots, which sit past the map block and read <c>texture7</c>..<c>texture10</c>.</summary>
    internal static int MtrTextureOf(int s)
        => s == AoRecipeSlot ? AlloyRenderer.AoTexture
         : s >= PalRecipeSlot0 ? AlloyRenderer.PalTexture0 + (s - PalRecipeSlot0) : s;

    /// <summary>The recipe slot holding material unit <paramref name="unit"/> (<c>texUnit1</c>..<c>texUnit10</c>): the map
    /// block's own index up to <c>texUnit6</c>, then the four palette slots past the AO slot.</summary>
    internal static int SlotOfUnit(int unit) => unit < AlloyRenderer.PalTexture0 ? unit : PalRecipeSlot0 + unit - AlloyRenderer.PalTexture0;

    /// <summary>The <see cref="ContentTable"/> row a part of object <paramref name="obj"/> reads on recipe
    /// <paramref name="recipe"/>: the object's own when it carries values, else the material's. -1 for no content pair,
    /// and for a full table with no material row.</summary>
    internal static int ContentRowFor(int recipe, DbId obj) => ContentRowFor(recipe, obj, out _);

    /// <summary>The <see cref="ContentTable"/> row a part of object <paramref name="obj"/> reads on recipe
    /// <paramref name="recipe"/>: the object's own when it carries values, else the material's. Sets
    /// <paramref name="spilled"/> when the full table refused the row so the caller can recover it once room frees.</summary>
    internal static int ContentRowFor(int recipe, DbId obj, out bool spilled, bool allowAlloc = true)
    {
        spilled = false;
        if (!ShaderFeatures.IsContent((int)FeatF(recipe, 0))) return -1;
        if (Seam.MaterialParams.HasContent(obj))
        {
            int own = allowAlloc ? ContentTable.ObjectRow(recipe, obj.Value) : ContentTable.TryObjectRow(recipe, obj.Value);
            if (own >= 0) return own;
            spilled = true;
            return (int)FeatF(recipe, 2);
        }
        int matRow = (int)FeatF(recipe, 2);
        if (matRow < 0 && Held(recipe))
        {
            matRow = allowAlloc ? ContentTable.Alloc(recipe) : -1;
            if (matRow >= 0)
            {
                cxrs_recipes_row(_table, recipe, matRow);
            }
            else spilled = true;
        }
        return matRow;
    }

    /// <summary>The slot-mask bit a bound recipe slot sets: none for the diffuse, the slot-6 and the four palette
    /// slots only for a content pair, the stages that can name them (vanilla's own <c>texture6Bound</c> test), and AO
    /// on its own out-of-line bit.</summary>
    internal static int MaskBitOf(int s, int feat)
        => s == 0 ? 0
         : s >= PalRecipeSlot0
             ? (ShaderFeatures.ReadsExtraSlots(feat) ? AlloyRenderer.PalSlotBit(s - PalRecipeSlot0) : 0)
         : s - 1 == FlowSlot && !ShaderFeatures.ReadsExtraSlots(feat) ? 0
         : AlloyRenderer.SlotBit(s - 1);

    /// <summary>The resref recipe slot <paramref name="s"/> binds: the material's <c>textureN</c> where it
    /// declares one (<see cref="AlloyRenderer.PictureTexture"/> ahead of the diffuse and the normal map), else the MODEL's own word for that slot -- which past the diffuse only counts on a mesh
    /// that has a tangent frame (<see cref="ModelMaps"/>). The material's spec, roughness, height and
    /// self-illumination maps count only where the engine's stage reads them (<see cref="StageReadsMaps"/>).</summary>
    internal static string SlotName(int s, MtrDef? mtr, MeshDef mesh, bool swapped = false)
    {
        int src = MtrTextureOf(s);
        if (s <= NormalRecipeSlot && States(mtr, AlloyRenderer.PictureTexture + s)) src = AlloyRenderer.PictureTexture + s;
        bool hasMtrTex = States(mtr, src);
        string name;
        if (hasMtrTex)
        {
            bool gated = swapped
                ? s is >= NormalRecipeSlot and <= IllumRecipeSlot && !SwappedStageReadsMaps(mtr!, mesh)
                : s is >= SpecRecipeSlot and <= IllumRecipeSlot && !StageReadsMaps(mtr!, mesh);
            name = gated ? "" : mtr!.Textures[src];
        }
        else
            name = s != 0 && !ModelMaps(mesh) ? ""
                 : src < mesh.Textures.Length ? mesh.Textures[src] : "";
        // "null" is the MDL's NO TEXTURE; taken as a resref the slot fails and the part draws black
        return name.Equals("null", StringComparison.OrdinalIgnoreCase) ? "" : name;
    }

    internal static bool States([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] MtrDef? mtr, int texture)
        => mtr != null && mtr.Textures[texture].Length > 0 && !mtr.Textures[texture].Equals("null", StringComparison.OrdinalIgnoreCase);

    /// <summary>Do this mesh's own <c>texture1</c>..<c>texture3</c> reach the map slots? Only with a tangent
    /// frame: <c>GLRender::GetShaderByAttributes</c> @0x5cfa40 picks a <c>*_nm</c> program only for a vertex
    /// object carrying both the tangent and bitangent streams, and no other stock program so much as declares
    /// those sampler units -- so on any other mesh the words name a texture the engine never reads.</summary>
    private static bool ModelMaps(MeshDef mesh) => mesh.Tangents.Length != 0 || mesh.RenderHintId is 2 or 3;

    /// <summary>The recipe slots of <c>texture1</c> (normal) through <c>texture5</c> (self-illumination): the maps
    /// <c>fslit</c> compiles out and every <c>*_nm</c> stage reads.</summary>
    private const int NormalRecipeSlot = 1, SpecRecipeSlot = 2, IllumRecipeSlot = 5;

    /// <summary>Does the stage the engine draws <paramref name="mesh"/> with read <paramref name="mtr"/>'s spec,
    /// roughness, height and self-illumination maps? A named pair always runs (<c>GLRender::RenderVertexData</c>
    /// @0x5d0570 skips <c>GetShaderByAttributes</c> for it); otherwise only a <c>*_nm</c> stage, a tangent frame's (the model's, or the material's hint where the node states none).</summary>
    private static bool StageReadsMaps(MtrDef mtr, MeshDef mesh)
        => mtr.ShaderVs.Length != 0 && mtr.ShaderFs.Length != 0 || mesh.RenderHintId == 0 && mtr.RenderHint is 2 or 3 || ModelMaps(mesh);

    /// <summary>On a runtime <c>.mtr</c> swap, <c>MdlNodeTriMesh::CalculateTangentSpaceBasis</c> (@0x457710) does
    /// not re-run: a mesh built without tangents keeps running <c>fslit</c> (color only) unless the swapped material
    /// binds a custom shader pair (<c>GLRender::RenderVertexData</c> @0x5d0570 / <c>GetShaderByAttributes</c> @0x5cfa40),
    /// which reads every map and draws black in the stock client where it needs the tangents (<see cref="StockDrawsBlack"/>).</summary>
    private static bool SwappedStageReadsMaps(MtrDef mtr, MeshDef mesh)
        => (mtr.ShaderVs.Length != 0 && mtr.ShaderFs.Length != 0) || ModelMaps(mesh);

    /// <summary>Does <paramref name="mtr"/> draw <paramref name="mesh"/> black in the stock client? A named pair runs on any mesh, and
    /// <c>inc_transform</c> normalizes the vertex tangent as soon as a normal map is bound. A mesh built without
    /// tangents gives it zero, so the light it works out is no number. A height map alone draws fine there, as seen in the
    /// client. Alloy takes its frame from the picture's derivatives instead. False while the pair's text is not read.</summary>
    internal static bool StockDrawsBlack(MtrDef? mtr, MeshDef mesh, bool swapped)
    {
        if (mtr == null || mtr.ShaderVs.Length == 0 || mtr.ShaderFs.Length == 0 || ModelMaps(mesh)) return false;
        if (!swapped && mesh.RenderHintId == 0 && mtr.RenderHint is 2 or 3) return false;   // tangents made as the model loads
        return States(mtr, NormalRecipeSlot) && MtrFeed.ShaderText(mtr.ShaderFs) is { } text
               && (CX.Framework.RustHost.P17AcMapSlotBits(text) & 1) != 0;
    }

    /// <summary>Palette slot <paramref name="k"/>'s bindless handle on recipe <paramref name="r"/>, for the
    /// one reader that takes them that way (<see cref="ContentTable.Upload"/>). 0 until the texture is resident.</summary>
    internal static ulong PalHandle(int r, int k)
        => (uint)r < Max && (uint)k < AlloyRenderer.PalSlots ? TexHandle(r, PalRecipeSlot0 + k) : 0ul;

    /// <summary>What there is beside the table Rust keeps.</summary>
    private sealed class SlotState
    {
        public readonly ModelNumbers Models = new();
        public uint[] RangeWaitBuf = Array.Empty<uint>();
        /// <summary><see cref="MeshArena.ReclaimEpoch"/> on which a full sweep of the waiting ranges last found no
        /// newly fitting ones: <see cref="Pump"/> skips them until the arena actually frees space.</summary>
        public int RangeWaitEpoch = -1;
        /// <summary>The frame line's recipe counts.</summary>
        public Tally Counts = new() { BoxGrownFirst = "" };
        /// <summary>A self-check's smaller table (<see cref="CapOverride"/>), or null for <see cref="Max"/>.</summary>
        public int? CapOverride;
        /// <summary><c>.mtr</c> reads that landed, against what the last <see cref="Reclassify"/> saw.</summary>
        public int MtrSerial, MtrSeen;
        public CX.Framework.ExtenderLog? Log;
    }
    private static SlotState _own = new();

    /// <summary>The frame line's recipe counts, one value so the session edge zeroes them all at once.</summary>
    internal record struct Tally
    {
        public int TwinRefused, BoxGrown;
        /// <summary>Models evicted this period to make room in the table, beside the memory and texture budgets'.</summary>
        public int RoomEvicted;
        public string BoxGrownFirst;
    }

    /// <summary>The session's frame line starts from no recipe counts.</summary>
    internal static void SessionBegins()
    {
        _own.Counts = new() { BoxGrownFirst = "" };
        _own.RangeWaitEpoch = -1;
        cxrs_recipes_reset_counts(_table);
    }

    /// <summary>The log the ownership refusals are said on. Set by the feed.</summary>
    internal static CX.Framework.ExtenderLog? Log { get => _own.Log; set => _own.Log = value; }

    /// <summary>Recipe <paramref name="r"/>'s parsed <c>.mtr</c>, or null.</summary>
    internal static MtrDef? Mtr(int r) => (uint)r < Max ? _refs[r].Mtr : null;

    /// <summary>Slot <paramref name="r"/>'s current hand-out generation.</summary>
    internal static uint Gen(int r) => _gen.Or0(r);

    /// <summary>What to keep of recipe <paramref name="r"/> past this call; none for -1.</summary>
    internal static RecipeId IdOf(int r) => (uint)r < Max ? new(r, _gen[r]) : default;

    /// <summary>Is <paramref name="id"/>'s slot still the recipe it named?</summary>
    internal static bool Live(RecipeId id) => !id.IsNull && Held(id.Slot) && _gen.Or0(id.Slot) == id.Gen;

    /// <summary>Does <paramref name="part"/> draw recipe <paramref name="id"/>, and not one that took its slot since?</summary>
    internal static bool Draws(int part, RecipeId id) => Live(id) && SceneDb.PartRecipe[part] == id.Slot;

    /// <summary>Is slot <paramref name="r"/> handed out? A retired slot keeps its columns until a new tenant
    /// fills them, so a walk of the whole table asks this before reading one.</summary>
    internal static bool Held(int r) => _held.Or0(r);

    /// <summary>What <see cref="Reclassify"/> gathers and goes through.</summary>
    private sealed class LandedState
    {
        public readonly object MtrGate = new();
        public readonly HashSet<string> MtrLanded = new(StringComparer.OrdinalIgnoreCase);
        public readonly List<string> MtrDrain = new(32);
        public bool MtrFull;
        public readonly List<int> CovSlots = new(64);
        public int[] Under = new int[64];
    }
    private static readonly LandedState _landed = new();

    /// <summary>Recipes whose class/flags/blend moved in the last <see cref="Reclassify"/> call.</summary>
    internal static ReadOnlySpan<int> LastMovedRecipes => _moved.Slice(0, _head->MovedNamed);

    /// <summary>True when the last <see cref="Reclassify"/> affected too many recipes to pass individually.</summary>
    internal static bool LastMovedFull => _head->MovedMore != 0;

    /// <summary>Recipes in use: the slots ever handed out, less the retired ones waiting or free.</summary>
    internal static int Count => _head->Count;

    /// <summary>Recipes the table holds at once: <see cref="Max"/>, or a self-check's smaller
    /// <see cref="CapOverride"/>.</summary>
    internal static int Cap => _head->Cap;
    /// <summary>A smaller table for the self-checks ONLY, so an example can fill it off-device.</summary>
    internal static int? CapOverride
    {
        get => _own.CapOverride;
        set
        {
            _own.CapOverride = value;
            cxrs_recipes_cap(_table, value ?? 0);
        }
    }

    /// <summary>A slot for a new recipe: a retired one past its quarantine, else a fresh one; -1 when full. A node of
    /// <paramref name="model"/> is answered with it from now on, unless it is <paramref name="dynamic"/>.</summary>
    private static int Take(ModelDef? model, int nodeKey, MeshDef? mesh, string? over, bool dynamic)
    {
        int r;
        fixed (char* text = over)
            r = cxrs_recipes_take(_table, model == null ? 0 : _own.Models.Of(model), nodeKey, text, over?.Length ?? -1, dynamic ? 1 : 0);
        if (r >= 0) _refs[r] = new Refs { Model = model, Mesh = mesh, Override = over ?? "" };
        else if (model != null) ForgetGone(model);
        return r;
    }

    /// <summary>Point part <paramref name="p"/> at recipe <paramref name="r"/> (-1 = none). The one writer of
    /// <see cref="SceneDb.PartRecipe"/>: it keeps the per-slot user count the retire paths read.</summary>
    internal static void Assign(int p, int r)
    {
        int was = SceneDb.PartRecipe[p];
        if (was == r) return;
        SceneDb.PartRecipe[p] = r;
        int retired = cxrs_recipes_assign(_table, was, r);
        if (retired >= 0) LetGo(retired);
    }

    /// <summary>The last part has left recipe <paramref name="r"/>, whose model went before.</summary>
    private static void LetGo(int r)
    {
        Gone gone;
        if (cxrs_recipes_let_go(_table, r, &gone) != 0) GiveBackLast(r, gone);
    }

    /// <summary><see cref="GiveBack"/> for a recipe that may outlive its model's place in the cache.</summary>
    private static void GiveBackLast(int r, in Gone gone)
    {
        ModelDef? model = _refs[r].Model;
        GiveBack(r, gone);
        if (model != null) ForgetGone(model);
    }

    /// <summary>A model the cache let go of already is not told of again by <see cref="Forget"/>: a recipe made of it since numbered
    /// it anew, and with the last such recipe its number goes, which would keep it in memory.</summary>
    private static void ForgetGone(ModelDef model)
    {
        if (ModelCache.Holds(model)) return;
        uint number = _own.Models.Find(model);
        if (number != 0 && cxrs_recipes_of_model(_table, number, 0) < 0) _own.Models.Forget(model);
    }

    /// <summary>Recipe <paramref name="r"/> went, and with it what it held: its range, its content row with any object rows over
    /// it (even if the material row itself spilled), and its textures.</summary>
    private static void GiveBack(int r, in Gone gone)
    {
        if (gone.Range >= 0) MeshArena.Release(gone.Range);
        GiveMaterialBack(r, gone);
        _refs[r] = default;
    }

    private static void GiveMaterialBack(int r, in Gone gone)
    {
        ContentTable.Free(gone.Row, r);
        _refs[r].Mtr = null;
        foreach (TexId id in gone.Textures) TexRegistry.Release(id);
        Array.Clear(_tex, r * TexSlots, TexSlots);
    }

    /// <summary>Give back what recipe <paramref name="r"/>'s material holds, ahead of filling it with another.</summary>
    private static void ReleaseMaterial(int r)
    {
        Gone gone;
        if (cxrs_recipes_strip(_table, r, &gone) != 0) GiveMaterialBack(r, gone);
    }

    /// <summary>The material override name held by recipe <paramref name="recipe"/> when overridden, else empty.</summary>
    internal static string OverrideNameOf(int recipe)
        => (_said.Or0(recipe) & Said.Overridden) != 0 ? _refs[recipe].Override ?? "" : "";

    /// <summary>The name of the material recipe <paramref name="r"/>, of <paramref name="mesh"/>, draws with now, before a row of
    /// <see cref="MaterialRows"/>; empty where a script left it its bitmap alone.</summary>
    private static string UnderOf(int r, MeshDef mesh) => (_said[r] & Said.Overridden) != 0 ? OverrideNameOf(r) : MtrDef.NameOf(mesh);

    /// <summary>The node recipe <paramref name="r"/> is of, null for one of no model.</summary>
    private static NodeDef? NodeOf(int r) => _refs[r].Model is { } m && (uint)_node[r] < (uint)m.Nodes.Length ? m.Nodes[_node[r]] : null;

    /// <summary>A server's override changed the materials in <paramref name="names"/>: every held recipe drawing one
    /// of them, or having one laid over its own, works its material terms and texture slots out again, in place, so the parts on it
    /// keep their recipe. Answers how many did. Game thread, cold.</summary>
    internal static int Refresh(HashSet<string> names)
        => Refill((model, nd, mesh, under) => under.Length != 0 && names.Contains(under)
                                              || MaterialRows.Over(model, nd, mesh, under) is { Length: > 0 } over && names.Contains(over), null);

    /// <summary><see cref="MaterialRows"/> read another table than <paramref name="was"/>: every held recipe that has another material
    /// laid over its own by it is filled again as in <see cref="Refresh"/>, and goes on <paramref name="which"/>.</summary>
    internal static int RowsMoved(MaterialRows.Table? was, HashSet<int> which)
        => Refill((model, nd, mesh, under) => !string.Equals(MaterialRows.Over(was, model, nd, mesh, under), MaterialRows.Over(model, nd, mesh, under),
                                                             StringComparison.OrdinalIgnoreCase), which);

    private static int Refill(Func<ModelDef, NodeDef, MeshDef, string, bool> wanted, HashSet<int>? which)
    {
        int n = 0, high = High;
        bool reclassified = false;
        for (int r = 0; r < high; r++)
        {
            MeshDef? mesh = _refs[r].Mesh;
            ModelDef? model = _refs[r].Model;
            if (!Held(r) || mesh == null || model == null || NodeOf(r) is not { } nd) continue;
            bool overridden = (_said[r] & Said.Overridden) != 0;
            string name = UnderOf(r, mesh);
            if (!wanted(model, nd, mesh, name)) continue;
            which?.Add(r);
            byte wasCls = _cls[r], wasDst = _dst[r];
            int wasFeat = _feat[r];
            RecipeFlag wasFlags = _flags[r];
            ReleaseMaterial(r);
            // a dynamic dangly recipe draws solved vertices and carries no palette, whatever the node's rig says
            FillMaterial(r, nd, mesh, overridden, overridden ? MtrDef.Resolve(name) : null, wasFlags & RecipeFlag.Skinned);
            TexRegistry.WatchMask(Tex(r, 0));
            if (_cls[r] != wasCls || _flags[r] != wasFlags || _dst[r] != wasDst || _feat[r] != wasFeat)
            {
                if (_cls[r] != wasCls) _head->Reclassified++;
                if (ShaderFeatures.IsContent(_feat[r]) || ShaderFeatures.IsContent(wasFeat))
                    System.Threading.Interlocked.Increment(ref _head->ContentSerial);
                reclassified = true;
            }
            n++;
        }
        if (reclassified) AlloyRenderer.DbReclassified();
        return n;
    }

    /// <summary>Off-device: a held slot carrying exactly <paramref name="flags"/> and no model, mesh, range or
    /// texture, for a check that drives a path keyed on the flags; -1 when the table is full.
    /// <see cref="ReleaseForCheck"/> hands it back.</summary>
    internal static int FlagsForCheck(RecipeFlag flags)
    {
        int r = Take(null, 0, null, null, dynamic: false);
        if (r >= 0) cxrs_recipes_put_for_check(_table, r, flags, 0, 0);
        return r;
    }

    /// <summary>Off-device: recipe <paramref name="r"/> reads as a content pair's, on material row <paramref name="row"/>.</summary>
    internal static void ContentForCheck(int r, int feat, int row) => cxrs_recipes_put_for_check(_table, r, _flags[r], feat, row);

    /// <summary>Off-device: recipe <paramref name="r"/> draws arena range <paramref name="range"/> WITHOUT holding a
    /// reference on it; set it back to -1 before <see cref="ReleaseForCheck"/>, which would release it.</summary>
    internal static void RangeForCheck(int r, int range) => cxrs_recipes_range(_table, r, range, 0);

    /// <summary>Give back a slot <see cref="FlagsForCheck"/> handed out.</summary>
    internal static void ReleaseForCheck(int r)
    {
        if (r < 0) return;
        Gone gone;
        if (cxrs_recipes_retire(_table, r, &gone) == Went.Now) GiveBack(r, gone);
    }

    /// <summary>A retire refused because the slot was not held: it would have reached the free list twice.</summary>
    internal static int DoubleRetire => _head->DoubleRetire;
    /// <summary>Recipes whose model was evicted while a part still named them: kept until that part lets go.</summary>
    internal static int RetiredInUse => _head->RetiredInUse;

    /// <summary>How many recipes actually have a resolved diffuse, and how many are drawing a stand-in.
    /// "Most surfaces are untextured" is a question about these two numbers and nothing else.</summary>
    internal static (int named, int resolved, int standIn) DiffuseCensus()
    {
        int named = 0, resolved = 0, standIn = 0, high = High;
        for (int r = 0; r < high; r++)
        {
            if (_refs[r].Mesh == null) continue;
            int o = r * TexSlots;
            if (string.IsNullOrEmpty(_tex[o])) continue;
            named++;
            if (TexRegistry.Handle(_texId[o]) != 0) resolved++; else standIn++;
        }
        return (named, resolved, standIn);
    }
    /// <summary>Recipes refused for want of a table slot. Loud, counted, never a quiet hole.</summary>
    internal static int Spilled => _head->Spilled;
    /// <summary>Nodes not drawn because a later coincident twin covers them (<see cref="TwinShadowed"/>).</summary>
    internal static int TwinRefused => _own.Counts.TwinRefused;
    /// <summary>Record a static node dropped during merge planning because a later opaque sibling covers it.</summary>
    internal static void NoteTwinRefused() => _own.Counts.TwinRefused++;
    /// <summary>Recipes whose file-stated box did not hold their own vertices, and the first one's model:node.
    /// The cull sphere and the area index's box are this box, so an unfixed one culls a visible mesh.</summary>
    internal static int BoxGrown => _own.Counts.BoxGrown;
    internal static string BoxGrownFirst => _own.Counts.BoxGrownFirst;

    /// <summary>Siblings past this many are not compared.</summary>
    private const int TwinMaxFanOut = 32;

    /// <summary>Stock content carries coincident sibling tri-meshes -- same placement and vertices, different
    /// textures (<c>ashlw_072.mdl</c>). Vanilla draws both in tree order under LEQUAL so only the LATER opaque
    /// one's pixels survive; Alloy's culled batches have no stable order, so the earlier twin is dropped instead.
    /// A later twin that is animated, translucent, additive, water, or in a different <c>tilefade</c> class may
    /// show pixels beneath it and does not shadow the earlier sibling.</summary>
    internal static bool TwinShadowed(ModelDef model, int node)
    {
        if ((uint)node >= (uint)model.Nodes.Length) return false;
        NodeDef nd = model.Nodes[node];
        MeshDef? m = nd.Mesh;
        if (m == null || nd.Kind != NodeKind.TriMesh || nd.Skin != null || TileBuild.Animated(model, nd) || nd.Parent < 0)
            return false;
        ReadOnlySpan<int> kids = model.Nodes[nd.Parent].Children;
        if (kids.Length > TwinMaxFanOut) return false;
        bool later = false;
        foreach (int k in kids)
        {
            if (k == node) { later = true; continue; }
            if (!later || (uint)k >= (uint)model.Nodes.Length) continue;
            NodeDef t = model.Nodes[k];
            MeshDef? tm = t.Mesh;
            if (tm == null || t.Kind != NodeKind.TriMesh || !tm.Render || tm.Indices.Length < 3
                || tm.Positions.Length == 0 || t.Skin != null || TileBuild.Animated(model, t)) continue;
            if (!OpaqueShadow(model, t, tm, m)) continue;
            if (t.Position != nd.Position || t.Orientation != nd.Orientation || t.Scale != nd.Scale) continue;
            if (tm.Positions.Span.SequenceEqual(m.Positions) && tm.Indices.Span.SequenceEqual(m.Indices)) return true;
        }
        return false;
    }

    /// <summary>Can later twin <paramref name="t"/> opaquely cover <paramref name="m"/>? A hint-blended,
    /// partially transparent, additive, water, or differently-fading sibling can let pixels beneath it show.</summary>
    private static bool OpaqueShadow(ModelDef model, NodeDef t, MeshDef tm, MeshDef m)
    {
        if (tm.TransparencyHint > 0) return false;
        if (tm.TileFade != m.TileFade) return false;
        if (PartTree.RestAlpha(t) < 1f) return false;
        if (tm.RenderHint.Equals("additive", StringComparison.OrdinalIgnoreCase)
            || tm.RenderHint.Equals("water", StringComparison.OrdinalIgnoreCase)) return false;
        MtrDef? mtr = MaterialRows.Drawn(model, t, tm, MtrDef.NameOf(tm), MtrDef.Of(tm));
        if (mtr != null && (mtr.Transparency || mtr.Volumetric || mtr.SampleFramebuffer != 0 || mtr.AlphaMode == 2))
            return false;
        return true;
    }

    internal static MeshDef? Mesh(int r) => _refs[r].Mesh;
    internal static ModelDef? Model(int r) => _refs[r].Model;
    internal static int Cls(int r) => _cls[r];
    /// <summary>Is recipe <paramref name="r"/> water by its content: a declared water mesh or a bumpy-shiny diffuse,
    /// whether or not <c>g_nEnableBumpyWater</c> has the renderer draw it as water?</summary>
    internal static bool WaterContent(int r) => (_said[r] & Said.Water) != 0 || TexRegistry.BumpyShiny(Tex(r, 0));
    /// <summary>The diffuse's alpha blends (<see cref="TexRegistry.Graded"/>): a soft edge, not a punch-through.</summary>
    internal static bool Graded(int r) => TexRegistry.Graded(Tex(r, 0));
    /// <summary>The diffuse's coverage is measured, so <see cref="Cls"/> is no longer the conservative guess.</summary>
    internal static bool Measured(int r) => TexRegistry.Coverage(Tex(r, 0)) != TexCoverage.Unknown;
    internal static RecipeFlag Flags(int r) => _flags[r];
    /// <summary>What stands for the diffuse of a part that draws this recipe as class <paramref name="cls"/>: one that <paramref name="comes"/>
    /// is still loading, any other is null or failed. <paramref name="env"/> when its alpha is how much the part reflects.</summary>
    internal static StandIn StandInOf(int r, bool comes, byte cls, bool env) => cxrs_recipes_stand_in(comes ? 1 : 0, cls, _flags[r], env ? 1 : 0);
    internal static int Src(int r) => _src[r];
    internal static int Dst(int r) => _dst[r];
    internal static int Feat(int r) => _feat[r];
    /// <summary>Slots ever handed out: the bound of a walk over the whole table, free and retired ones included
    /// (each reads as its last tenant until a new one fills it).</summary>
    internal static int High => _head->High;
    /// <summary>Bumped whenever a <c>.mtr</c> resource lands in the cache, so readers keyed on material overrides can skip walking.</summary>
    internal static int MtrSerial => System.Threading.Volatile.Read(ref _own.MtrSerial);
    /// <summary>Bumped whenever a CONTENT recipe is interned or reclassified, so a reader keyed on the content
    /// set walks the table only when its answer can have moved.</summary>
    internal static int ContentSerial => System.Threading.Volatile.Read(ref _head->ContentSerial);
    internal static int Content(int r) => _content[r];
    internal static int Slots(int r) => _slots[r];
    internal static Vector4 Ambient(int r) => _amb[r];
    internal static Vector4 Diffuse(int r) => _dif[r];
    /// <summary>The turn of a recipe's own over its part's: none, as every mesh is in its model's space.</summary>
    internal const float Cos = 1f, Sin = 0f;
    internal static Vector3 Centre(int r) => _centre[r];
    internal static float Radius(int r) => _radius[r];
    /// <summary>The mesh-arena range this recipe draws from, -1 when the arena could not hold it.</summary>
    internal static int Range(int r) => _range[r];
    /// <summary>The material terms this recipe stages into its record.</summary>
    internal static ParamRow Params(int r) => _param[r];

    internal static float FeatF(int r, int k) => _featF[r * 4 + k];
    /// <summary>The resident bindless handle for one texture slot, or 0 -- which the draw submits a
    /// stand-in for: an explicit, counted state, never a hole.</summary>
    internal static ulong TexHandle(int r, int s) => TexRegistry.Handle(Tex(r, s));
    /// <summary>The registry slot one texture slot names, so a record feed can register the part it is
    /// writing as a dependent (<c>TexRegistry.AddDependent</c>) and be TOLD when the texture lands
    /// instead of re-resolving it every frame.</summary>
    internal static TexId Tex(int r, int s) => _texId[r * TexSlots + s];
    internal static string TexName(int r, int s) => _tex[r * TexSlots + s] ?? "";

    /// <summary>The recipe for node <paramref name="node"/> of <paramref name="model"/>, building it on first
    /// ask; -1 when the node draws nothing or the table is full. <paramref name="plan"/> says whether the PART
    /// asking was built through the merge plan: one model is placed both ways (a static placeable takes the tile
    /// path, a usable one of the same model the plain tree), so the two get separate recipes.</summary>
    internal static int Intern(ModelDef model, int node, bool plan = true)
    {
        if ((uint)node >= (uint)model.Nodes.Length) return -1;
        uint number = _own.Models.Find(model);
        int r = number == 0 ? -1 : cxrs_recipes_find(_table, number, plan ? ~node : node, null, -1);
        return r >= 0 ? r : InternCore(model, node, plan, mtrOverride: false, overrideMtr: null);
    }

    /// <summary>The recipe for node <paramref name="node"/> of <paramref name="model"/> under a runtime material
    /// override (<paramref name="mtr"/>, or null for an explicit drop of <c>materialname</c>). Interned per
    /// <c>(model, nodeKey, mtrName)</c> so instances swapped to the same material share one recipe without mutating
    /// un-swapped instances of the model.</summary>
    internal static int InternOverride(ModelDef model, int node, MtrDef? mtr, bool plan = true)
    {
        if ((uint)node >= (uint)model.Nodes.Length) return -1;
        uint number = _own.Models.Find(model);
        int r = -1;
        if (number != 0)
        {
            string name = mtr?.Name ?? "";
            int nodeKey = plan ? ~node : node;
            r = cxrs_recipes_find_overridden(_table, number, nodeKey);
            if (r >= 0 && !string.Equals(_refs[r].Override, name, StringComparison.OrdinalIgnoreCase))
                fixed (char* text = name) r = cxrs_recipes_find(_table, number, nodeKey, text, name.Length);
        }
        return r >= 0 ? r : InternCore(model, node, plan, mtrOverride: true, overrideMtr: mtr);
    }

    private static int InternCore(ModelDef model, int node, bool plan, bool mtrOverride, MtrDef? overrideMtr)
    {
        NodeDef nd = model.Nodes[node];
        MeshDef? mesh = nd.Mesh;
        MeshDef? planned = null;
        // CX-114: on a TILE model the geometry a node draws is the merge plan's, not its own -- a bucket head
        // draws the merged model-space mesh (which is why its part's pose is zeroed) and a node the bucket
        // swallowed draws nothing at all. Resolving `nd.Mesh` here drew every tile's UNMERGED pieces at the
        // head's zeroed pose AND drew the swallowed ones on top: the flat lavender mass.
        if (plan)
        {
            planned = PartTree.PlanMeshFor(model, node, out bool swallowed);
            if (swallowed) return -1;
            if (planned != null) mesh = planned;
        }
        if (mesh == null || !mesh.Render || mesh.Indices.Length == 0) return -1;
        // Merge-plan bucket heads already excluded shadowed members in TileBuild.BuildPlan; re-testing raw
        // siblings on a bucket head drops the merged bucket (including its surviving twin and unrelated members).
        if (planned == null && TwinShadowed(model, node)) { _own.Counts.TwinRefused++; return -1; }
        int r = Take(model, plan ? ~node : node, mesh, mtrOverride ? overrideMtr?.Name ?? "" : null, dynamic: false);
        if (r < 0) return -1;
        Fill(r, nd, mesh, mtrOverride, overrideMtr);
        return r;
    }

    /// <summary>Maximum waiting recipes retried against <see cref="MeshArena"/> in one frame once space is
    /// reclaimed, preventing a single frame from freezing when hundreds of deferred meshes recover together.</summary>
    private const int RangeRetryPerFrame = 64;

    /// <summary>Re-ask the mesh arena and the texture registry for every recipe whose answer was deferred.
    /// Called once per frame from the feed, so a mesh or texture that lands late joins its draws on the next
    /// frame rather than on the next area change. Allocation-free.</summary>
    internal static int Pump()
    {
        cxrs_recipes_pump(_table);
        MakeRoom();
        AskRefusedAgain();
        int landed = 0;
        // R1-7: the ranges that were NOT resident, drained only when the arena has actually reclaimed space
        // since the last unsuccessful sweep, and paced per frame so recovery never hitches.
        int waitLen = _head->RangeWaits;
        int reclaimEpoch = MeshArena.ReclaimEpoch;
        if (waitLen > 0 && reclaimEpoch != _own.RangeWaitEpoch)
        {
            if (_own.RangeWaitBuf.Length < waitLen) _own.RangeWaitBuf = new uint[Math.Max(waitLen, 64)];
            int drained;
            fixed (uint* dst = _own.RangeWaitBuf)
                drained = cxrs_recipes_range_waits(_table, dst, _own.RangeWaitBuf.Length);
            int tried = 0, stillWaiting = 0;
            bool capped = false;
            for (int k = 0; k < drained; k++)
            {
                int r = (int)_own.RangeWaitBuf[k];
                if (_refs[r].Mesh is not { } mesh) continue;
                int range = _range[r];
                if (range < 0)
                {
                    if (tried >= RangeRetryPerFrame)
                    {
                        capped = true;
                        stillWaiting++;
                        cxrs_recipes_range(_table, r, -1, 1);
                        continue;
                    }
                    tried++;
                    ModelDef? m = _refs[r].Model;
                    int node = _node[r];
                    SkinDef? skin = m != null && (uint)node < (uint)m.Nodes.Length && ReferenceEquals(mesh, m.Nodes[node].Mesh)
                                  ? m.Nodes[node].Skin ?? m.Nodes[node].Rig?.Skin : null;
                    range = MeshArena.Acquire(mesh, skin);
                    cxrs_recipes_range(_table, r, range, 1);
                }
                if (range >= 0) landed++;
                else stillWaiting++;
            }
            // Latch this reclaim epoch only after every waiting entry has been attempted on it without room.
            if (!capped && stillWaiting > 0) _own.RangeWaitEpoch = reclaimEpoch;
            else if (stillWaiting == 0) _own.RangeWaitEpoch = -1;
        }
        return _head->TexWaits == 0 ? landed : landed + cxrs_recipes_textures_landed(_table);
    }

    /// <summary>Does this material blend an alpha its own stage writes? The <c>.mtr</c> declares <c>transparency</c>,
    /// which <c>Material::GetIsOpaque</c> @0x5c6190 reads first, and its content pair sets the alpha after lighting.</summary>
    private static bool StageBlends(MtrDef? mtr, int feat) => mtr is { Transparency: true } && ContentPrograms.SetsAlpha(feat);

    /// <summary>Is this material DECLARED water, i.e. water by a term the MODEL carries? <c>sample_framebuffer 2</c>
    /// only routes to the water pass when the material also carries a custom shader (<see cref="ShaderFeatures.IsContent"/>):
    /// in vanilla (<c>PartTriMesh::Draw</c> @0x5513d0), stock shaders never run <c>vswater</c>/<c>fswater</c> without a
    /// cubemap <c>bumpyshinytexture</c>, so a stock-shader <c>sample_framebuffer 2</c> material draws lit/blended rather
    /// than as water. Two terms are CX's own and vanilla ignores both: any <c>cx_fluid_*</c> parameter makes a
    /// stock-shader material water, and <c>cx_fluid_surface 1</c> makes any material water, its own shader pair
    /// included -- the way to keep a material's vanilla look and still have CX draw it as a fluid surface.</summary>
    private static bool DeclaredWater(MeshDef mesh, MtrDef? mtr, int feat)
    {
        if (mtr != null && mtr.HasFluidParams && mtr.FluidMode < 0) return false;
        if (mtr is { FluidSurface: true }) return true;
        if (mesh.RenderHint.Equals("water", StringComparison.OrdinalIgnoreCase)) return true;
        if (mtr != null && mtr.SampleFramebuffer == AlloyCensus.SampleFbWater && ShaderFeatures.IsContent(feat)) return true;
        return mtr != null && mtr.HasFluidParams && mtr.ShaderFs.Length == 0;
    }

    /// <summary>Maximum distinct material names queued for targeted reclassification before falling back to a full scan.</summary>
    private const int MaxTargetedMaterials = 128;

    /// <summary>Re-ask the class -- and the latched bumpy-shiny half of
    /// <see cref="RecipeFlag.RotateTexture"/> -- of every recipe whose diffuse or <c>.mtr</c> has landed since it was
    /// interned, and report how many MOVED. A move means the records of every part on that recipe have to be
    /// rewritten, which is what the texture's own arrival edge already marks them for.</summary>
    internal static int Reclassify()
    {
        // Every input is a landed texture's answer, a landed .mtr or one of the two switches; a frame where
        // none moved has nothing to re-ask (this walked all recipes with string compares, twice a frame).
        int serial = TexRegistry.CoverageSerial;
        int landed = System.Threading.Volatile.Read(ref _own.MtrSerial);
        bool covMoved = serial != _classSerial;
        bool material = landed != _own.MtrSeen;
        bool routesMoved = Routes != _classRoutes;
        if (!covMoved && !routesMoved && !material) return 0;
        _classSerial = serial; _classRoutes = Routes;
        _own.MtrSeen = landed;
        LandedState idx = _landed;
        cxrs_recipes_moved_none(_table);
        bool hasCov = TexRegistry.TakeCovChanged(idx.CovSlots, out bool covFull);
        bool mtrFull = false;
        idx.MtrDrain.Clear();
        if (material)
        {
            lock (idx.MtrGate)
            {
                mtrFull = idx.MtrFull;
                idx.MtrFull = false;
                if (!mtrFull)
                {
                    foreach (string name in idx.MtrLanded) idx.MtrDrain.Add(name);
                }
                idx.MtrLanded.Clear();
            }
            if (!mtrFull && idx.MtrDrain.Count == 0) mtrFull = true;
        }
        bool fullWalk = mtrFull || routesMoved || (covMoved && (covFull || !hasCov));
        int moved = 0;
        if (!fullWalk)
        {
            if (idx.CovSlots.Count != 0)
                fixed (int* slots = CollectionsMarshal.AsSpan(idx.CovSlots))
                    moved = cxrs_recipes_landed(_table, slots, idx.CovSlots.Count, _classRoutes);
            foreach (string name in idx.MtrDrain)
                foreach (int r in Under(name))
                    if (LookAgain(r, material: true)) moved++;
            BuildWanted();
            return moved;
        }
        int high = High;
        for (int r = 0; r < high; r++)
            if (LookAgain(r, material)) moved++;
        BuildWanted();
        return moved;
    }

    /// <summary>The recipes drawn under material <paramref name="name"/>.</summary>
    private static ReadOnlySpan<int> Under(string name)
    {
        while (true)
        {
            int n;
            fixed (char* text = name) fixed (int* to = _landed.Under)
                n = cxrs_recipes_under(_table, text, name.Length, to, _landed.Under.Length);
            if (n <= _landed.Under.Length) return _landed.Under.AsSpan(0, n);
            _landed.Under = new int[2 * n];
        }
    }

    /// <summary>Asks recipe <paramref name="r"/>'s class, blend and flags again: is any of them another? With
    /// <paramref name="material"/> also the terms its <c>.mtr</c> states, which nothing else asks once it was filled -- a mode-2
    /// material read late would never reach the coverage layer, and a late sample_framebuffer never the water pass.</summary>
    private static bool LookAgain(int r, bool material, bool noted = true)
    {
        if (_refs[r].Mesh is not { } mesh) return false;
        if (!material) return cxrs_recipes_look(_table, r, null, Routes, noted ? 1 : 0) != 0;
        string under = UnderOf(r, mesh);
        MtrDef? late = MaterialRows.Drawn(_refs[r].Model, NodeOf(r), mesh, under, MtrDef.Resolve(under));
        int feat = _feat[r];
        var terms = new Late { Content = GuiContent.Key(late), Said = SaidBy(mesh, late, feat), Faces = FacesOf(late) };
        if (late is { SampleFramebuffer: AlloyCensus.SampleFbWater, FluidSurface: false } && ShaderFeatures.IsContent(feat))
            ContentPrograms.WantWater(feat);
        return cxrs_recipes_look(_table, r, &terms, Routes, noted ? 1 : 0) != 0;
    }

    /// <summary>What the material alone says that the class is worked out from.</summary>
    private static Said SaidBy(MeshDef mesh, MtrDef? mtr, int feat)
        => (DeclaredWater(mesh, mtr, feat) ? Said.Water : 0) | (mtr is { AlphaMode: 2 } ? Said.Coverage : 0) | (StageBlends(mtr, feat) ? Said.StageBlends : 0);

    /// <summary>Has the content pairs built that a class worked out since the last call draws blended or under alpha to coverage.</summary>
    private static void BuildWanted()
    {
        while (_head->Wants != 0)
        {
            int feat, how = cxrs_recipes_want(_table, &feat);
            if ((how & 1) != 0) ContentPrograms.WantBlended(feat);
            if ((how & 2) != 0) ContentPrograms.WantCoverage(feat);
        }
    }

    /// <summary>The <c>.mtr</c> face terms: <c>twosided</c>, <c>volumetric</c>, and any <c>sample_framebuffer</c>.</summary>
    private const byte FaceTwoSided = 1, FaceVolumetric = 2, FaceSamplesFb = 4;

    /// <summary>The face terms a parsed <c>.mtr</c> states; none for a mesh with no material.</summary>
    private static byte FacesOf(MtrDef? mtr) => mtr == null ? (byte)0 : (byte)(
        (mtr.TwoSided ? FaceTwoSided : 0) | (mtr.Volumetric ? FaceVolumetric : 0)
        | (mtr.SampleFramebuffer != 0 ? FaceSamplesFb : 0));

    private static int _classSerial = -1;
    private static int _classRoutes;

    /// <summary>The switches a class hangs on, <c>cx_core::alloy::db::recipe_class::Routes</c>'s bits: the engine's own for
    /// bumpy water, and glass (<see cref="Glass.Draws"/>).</summary>
    private static int Routes => (PartTable.BumpyWaterOn ? 1 : 0) | (Glass.Draws ? 2 : 0);

    /// <summary>The resource layer read a <c>.mtr</c> that was not cached before, so the next
    /// <see cref="Reclassify"/> re-asks the material's own terms. Called from the feed that read it.</summary>
    /// <summary>Record that a <c>.mtr</c> resource (or content-program alpha fact when <paramref name="name"/> is null)
    /// landed so the next <see cref="Reclassify"/> visits only the matching recipes (or all recipes when untargeted).</summary>
    internal static void MaterialLanded(string? name = null)
    {
        LandedState idx = _landed;
        lock (idx.MtrGate)
        {
            if (string.IsNullOrEmpty(name)) idx.MtrFull = true;
            else if (!idx.MtrFull)
            {
                if (idx.MtrLanded.Count < MaxTargetedMaterials) idx.MtrLanded.Add(name);
                else idx.MtrFull = true;
            }
        }
        System.Threading.Interlocked.Increment(ref _own.MtrSerial);
    }

    /// <summary>Recipes whose class moved once their diffuse's coverage was known.</summary>
    internal static int Reclassified => _head->Reclassified;

    /// <summary>The water census: how many recipes are classified water, how many have a diffuse whose
    /// <c>.txi</c> names a bumpy-shiny map, and whether the engine's own gate on that route is live. "The
    /// water shader does not run" is a question about these three and nothing else.</summary>
    internal static string WaterNote()
    {
        int water = 0, bumpy = 0, declared = 0, high = High;
        for (int r = 0; r < high; r++)
        {
            if (_refs[r].Mesh == null) continue;
            if (_cls[r] == (byte)AlloyClass.Water) water++;
            if (TexRegistry.BumpyShiny(Tex(r, 0))) bumpy++;
            if ((_said[r] & Said.Water) != 0) declared++;
        }
        return $"water {water} recipe(s) ({bumpy} bumpy-shiny diffuse, {declared} declared, "
             + $"{AlloyRenderer.DbReclassSlots} slot(s) reclassified), "
             + $"g_nEnableBumpyWater {(PartTable.BumpyWaterOn ? "on" : "OFF")}";
    }

    private static void Fill(int r, NodeDef nd, MeshDef mesh, bool mtrOverride = false, MtrDef? overrideMtr = null, int existingRange = -1)
    {
        // A dangly part on a range of its own is the one drawing SOLVED vertices, which is the stock path: it
        // has no palette, whatever its node's rig would have given the shared recipe.
        FillMaterial(r, nd, mesh, mtrOverride, overrideMtr, existingRange >= 0 && nd.Kind == NodeKind.Dangly ? RecipeFlag.None : null);
        // A compiled mesh's bmin/bmax is the compiler's word, and community compilers get it wrong; the draw
        // culls on this box, so it is grown over the vertices the arena actually draws.
        Vector3 lo = mesh.BMin, hi = mesh.BMax, flo = lo, fhi = hi;
        foreach (Vector3 v in mesh.Positions) { lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v); }
        if (lo != flo || hi != fhi)
        {
            if (_own.Counts.BoxGrown++ == 0) _own.Counts.BoxGrownFirst = $"{_refs[r].Model?.Name}:{nd.Name} {flo}..{fhi} -> {lo}..{hi}";
        }
        if (existingRange < 0)
        {
            SkinDef? skin = ReferenceEquals(mesh, nd.Mesh) ? nd.Skin ?? nd.Rig?.Skin : null;
            existingRange = MeshArena.Acquire(mesh, skin);
        }
        PlaceAt(r, lo, hi, existingRange);
    }

    private static void PlaceAt(int r, Vector3 lo, Vector3 hi, int range)
    {
        var at = new Place { Centre = (lo + hi) * 0.5f, Radius = 0.5f * (hi - lo).Length(), Box = new Box { Min = lo, Max = hi } };
        cxrs_recipes_place(_table, r, &at, range);
    }

    /// <summary>Every term of recipe <paramref name="r"/> that comes from its material, and the texture slots it
    /// names: what <see cref="Refresh"/> works out again when a server's override changes the material.</summary>
    private static void FillMaterial(int r, NodeDef nd, MeshDef mesh, bool mtrOverride = false, MtrDef? overrideMtr = null, RecipeFlag? skinned = null)
    {
        // #126's blend pair as the engine states it: an .mdl declares none, so the default pair is the
        // engine's own (SRC_ALPHA, ONE_MINUS_SRC_ALPHA) and a renderhint is what moves it.
        bool additive = nd.ContentFlags != 0 && mesh.RenderHint.Equals("additive", StringComparison.OrdinalIgnoreCase);
        // Material::GetTexture @0x5c5810: the .mtr's texture wins wherever it states one.
        string under = mtrOverride ? OverrideNameOf(r) : MtrDef.NameOf(mesh);
        MtrDef? own = mtrOverride ? overrideMtr : MtrDef.Of(mesh);
        MtrDef? mtr = MaterialRows.Drawn(_refs[r].Model, nd, mesh, under, own);
        MtrParams.NoteStockBlack(own, mesh, _refs[r].Model?.Name ?? "", mtrOverride, Log);
        // any pair the material names runs translated, unless both its halves add nothing to stock
        int feat = ContentPrograms.Register(mtr);
        // sample_framebuffer 2 VFX shaders (refraction/volume spells) are often short-lived: queue their pair
        // build at material intern time instead of waiting for their first drawn frame. Regular water planes
        // (renderhint water / bumpyshinytexture) stay on stock water and never run custom shaders forward.
        if (mtr is { SampleFramebuffer: AlloyCensus.SampleFbWater, FluidSurface: false } && ShaderFeatures.IsContent(feat))
            ContentPrograms.WantWater(feat);
        // TransparencyHint is the engine's child-order sort key and never a blend (MdlNode::ReorderChildren
        // @0x558120 is its one reader); a flat sheet still keeps it, through RecipeFlag.HintBlended.
        Said said = SaidBy(mesh, mtr, feat) | Said.Meshed | (additive ? Said.Additive : 0) | (mesh.TransparencyHint > 0 ? Said.Hinted : 0);
        // R1-8. The engine's own test is Material::GetIsOpaque @0x5c6190, and its terms are: the SharedMaterial's
        // `transparency` keyword, an env map, a non-default destination blend, and -- last -- whether the DIFFUSE
        // actually carries alpha coverage, which it asks the texture's own vtable -- CAurTexture::HasAlpha
        // @0x584630, the image's mean alpha under 1, or a `.txi` alphamean line overriding it.
        // The first three are model state and are read here. The fourth is a DECODE question (texture-coverage-is-a-decode-question) and
        // the texture is not resident when a recipe is interned, so it cannot be answered yet.
        // The fourth term is answerable now (CX-117): the decode decides a texture's coverage and the arrival
        // re-dirties its dependents, so a recipe interned before its diffuse landed is reclassified the frame
        // it does. Unknown keeps the conservative guess -- CUTOUT, which is safe rather than merely
        // convenient: a cutout is alpha-tested AND depth-writing, so a diffuse that turns out to be fully
        // opaque passes the 0.2 discard on every texel and draws identically. Guessing OPAQUE the other way
        // would punch the alpha out of every graded leaf and fringe in the game.
        // R1-9. The engine reads the Material's blend flag (mat+0x98): set means it sends flat white
        // and the part is fullbright. `!Lightmapped` was plainly wrong -- a lightmapped tile is still SHADED
        // in vanilla (lightmap x diffuse), so that unlit every tile in the game. The model-side equivalent of
        // the blend flag is the additive renderhint, which is what the materials carrying it declare.
        RecipeFlag f = RecipeFlag.None;
        // no env-map term: Material::HasEnvMap is per instance, asked per part by AlloyRenderer.DbEnvMapped
        if (mesh.RotateTexture) f |= RecipeFlag.RotateTexture;
        if (nd.Kind == NodeKind.Dangly) f |= RecipeFlag.Dangly;
        // A rigged dangly node draws as a skinned part (docs/spec/dangly-motions.md section 4a): the flag is
        // what enrols its slot for a bone base. With no palette at all there is nothing to enrol it for.
        if (nd.Kind == NodeKind.Dangly && nd.Rig?.Skin != null && AlloyRenderer.Skinning) f |= RecipeFlag.Skinned;
        if (nd.Kind == NodeKind.Skin) f |= RecipeFlag.Skinned;
        if (nd.Kind == NodeKind.AnimMesh) f |= RecipeFlag.AnimMesh;
        if (!mesh.Shadow) f |= RecipeFlag.NoShadow;
        if (mesh.Beaming) f |= RecipeFlag.Beaming;
        if (mesh.TileFade != 0) f |= RecipeFlag.Fades;
        if (FacesUp(mesh)) f |= RecipeFlag.FacesUp;
        if (IsSheet(mesh)) f |= RecipeFlag.Wash;
        if (skinned is { } kept) f = (f & ~RecipeFlag.Skinned) | kept;
        _refs[r].Mtr = mtr;
        MtrParams.NoteCustomPair(mtr, feat, Log);
        // The GUI pass interns the same pair of its own; its build asks the same stock verdict, so a part
        // of this material draws Alloy's own GUI program there exactly as it draws Alloy's own lit stage here.
        var t = new Terms
        {
            Ambient = new Vector4(mesh.Ambient, 1f), Diffuse = new Vector4(mesh.Diffuse, 1f), Feat = feat, Content = GuiContent.Key(mtr),
            Row = -1, Flags = f, Said = said, Faces = FacesOf(mtr), Src = BlendSrcAlpha,
        };
        // The stock PBR vec4s: 0 means "not declared" and the shader synthesises it. NOT the MDL's shininess:
        // the engine never turns it into a roughness, and 1 - shininess/128 read PLT armour as rough metal.
        MtrParams.ResetExt(ref t.Params.Ext);
        t.FeatF.X = feat;
        Span<float> featF = MemoryMarshal.CreateSpan(ref t.FeatF.X, 4);
        MtrParams.Fold(mtr, ref t.Params, featF);
        // CxSolid fills the box of its mesh, and one that a tile's plan made of several nodes has no box of any of them
        if (t.Params.Body != default && nd.Mesh is { } alone && alone.Positions.Length != mesh.Positions.Length) t.Params.Body = default;
        // ...and its row carries its material's own uniforms and palette maps, the record its INDEX in feat.z; -1 (the
        // table full) leaves the pair reading every uniform's default, which CxContentRow makes a defined read
        if (ShaderFeatures.IsContent(feat)) t.FeatF.Z = t.Row = ContentTable.Alloc(r);
        for (int s = 0; s < TexSlots; s++)
        {
            string name = SlotName(s, mtr, mesh, swapped: mtrOverride);
            int o = r * TexSlots + s;
            _tex[o] = name;
            Name(ref t, s, name, cuts: s == 0 && !additive);
            if (!string.IsNullOrEmpty(name)) t.Slots |= MaskBitOf(s, feat);
        }
        fixed (char* text = under) cxrs_recipes_fill(_table, r, &t, text, under.Length, Routes);
        BuildWanted();
    }

    /// <summary>Asks the registry for what texture slot <paramref name="s"/> names, "" for nothing.</summary>
    private static void Name(ref Terms t, int s, string name, bool cuts)
    {
        if (string.IsNullOrEmpty(name)) return;
        TexId id = TexRegistry.Acquire(name, cuts: cuts, priority: s == 0);
        t.Textures[s] = id;
        if (id.IsNull) t.Refused = true;
        else if (!TexRegistry.Resident(id)) t.Waits |= (ushort)(1 << s);
    }

    /// <summary>R1-15 + tex-3: retire every recipe of <paramref name="model"/>. Subscribed to
    /// <c>ModelCache.Evicting</c>, which is the ONE edge that says a model is going: without it a recipe held
    /// a strong reference to the <see cref="ModelDef"/> and a reference to each of its texture slots, so the
    /// model cache could never actually free a model and <c>texcache_mb</c> could never evict a texture.</summary>
    internal static void Forget(ModelDef model)
    {
        uint number = _own.Models.Find(model);
        if (number == 0) return;
        for (int r = -1; (r = cxrs_recipes_of_model(_table, number, r + 1)) >= 0;)
        {
            Gone gone;
            Went how = cxrs_recipes_retire(_table, r, &gone);
            if (how == Went.Now) GiveBack(r, gone);
            else if (how == Went.Orphaned && _head->RetiredInUse <= 8)
                Log?.Always($"DrawRecipe: model '{model.Name}' was evicted while {cxrs_recipes_users(_table, r)} part(s) still draw "
                          + $"node {_node[r]} -- the recipe is kept until they let go (a model reference was dropped too early)");
        }
        _own.Models.Forget(model);
    }

    /// <summary>Looks through a 64th of the recipes, the content rows, the parts and the draw seats for what names something that is
    /// gone, or what nothing names any more, for <see cref="Audited"/>. It changes nothing, as <see cref="SceneDb.Audit"/>, which goes
    /// with it. A seat is a part, a recipe and four floats of <paramref name="feat"/>. Answers the whole passes made so far.</summary>
    internal static long Audit(ReadOnlySpan<int> partOf, ReadOnlySpan<int> recipeOf, ReadOnlySpan<float> feat)
    {
        fixed (int* parts = partOf, recipes = recipeOf) fixed (float* feats = feat)
        {
            var seats = new Seats { PartOf = parts, RecipeOf = recipes, Feat = feats, Count = Math.Min(Math.Min(partOf.Length, recipeOf.Length), feat.Length / 4) };
            return cxrs_recipes_audit(_table, ContentTable.TableForAudit, &seats);
        }
    }

    /// <summary>What the last whole pass found, by kind; the kinds it found none of are left out.</summary>
    internal static string Audited()
    {
        var all = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_recipes_audited(k, &name, &len)) >= 0; k++)
            if (found != 0) all.Append(all.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return all.ToString();
    }

    /// <summary>The share of the table <see cref="MakeRoom"/> keeps free, and of the texture slots: a sixteenth.</summary>
    internal const int RoomShare = 16;
    /// <summary>Idle models one frame evicts at most to make room: each eviction walks the table in <see cref="Forget"/>.</summary>
    private const int RoomPerFrame = 16;

    /// <summary>Evict idle models, least recently used first, until a sixteenth of the table, the texture slots,
    /// <see cref="ContentTable"/>, and <see cref="MeshArena"/> are free (at least one recipe), at most
    /// <see cref="RoomPerFrame"/> a frame. A model an area draws is never idle. Game thread.</summary>
    private static void MakeRoom()
    {
        int want = Math.Max(1, Cap / RoomShare);
        for (int k = 0; k < RoomPerFrame && (Cap - Count < want || TexRegistry.SlotsShort(TexRegistry.MaxSlots / RoomShare) || ContentTable.Short(RoomShare) || MeshArena.Short(RoomShare)); k++)
            if (!EvictForRoom()) return;
    }

    /// <summary>Evict the least recently used idle model and count it against the table; false when none is idle.</summary>
    private static bool EvictForRoom()
    {
        if (!ModelCache.EvictLeastRecent()) return false;
        _own.Counts.RoomEvicted++;
        return true;
    }

    /// <summary>The share of the table the area change leaves in use at most: a quarter.</summary>
    private const int AreaKeepShare = 4;

    /// <summary>The frame line's key for the models evicted to make room in the table.</summary>
    internal const string EvictedKey = "models evicted for recipes";

    /// <summary>The frame line's key for new recipes the full table refused.</summary>
    internal const string SpilledKey = "RECIPES SPILLED";

    /// <summary>The frame line's key for recipes retired while a part still named them.</summary>
    internal const string InUseKey = "RECIPES EVICTED IN USE";

    /// <summary>The frame line's key for recipes retired a second time.</summary>
    internal const string TwiceKey = "RECIPES RETIRED TWICE";

    /// <summary>The boot line naming every recipe fault key, so a grader reads the keys from the session it grades.</summary>
    internal const string FaultKeysLine = "dbfeed: recipe fault keys: " + SpilledKey + "|" + EvictedKey + "|" + InUseKey + "|" + TwiceKey;

    /// <summary>The share of <see cref="MeshArena"/> left occupied across an area edge: at most half, keeping
    /// reusable tiles warm across area hops while preventing unbounded element/vertex growth.</summary>
    private const int ArenaAreaKeepShare = 2;

    /// <summary>The area change: the model cache's own edge, then idle models evicted, least recently used first,
    /// until at most a quarter of the recipe/<see cref="ContentTable"/> tables and half of <see cref="MeshArena"/>
    /// are in use. Runs behind the loading screen.</summary>
    internal static void AreaEdge()
    {
        ModelCache.AreaEdge();
        int rowTarget = (ContentTable.CapOverride ?? ContentTable.SoftRowLimit) / AreaKeepShare;
        while ((Count > Cap / AreaKeepShare || ContentTable.Used > rowTarget || MeshArena.AboveShare(ArenaAreaKeepShare)) && EvictForRoom()) { }
    }

    /// <summary>Models evicted this period to make room in the table.</summary>
    internal static int RoomEvicted => _own.Counts.RoomEvicted;

    /// <summary>Start a new frame-line period.</summary>
    internal static void ResetPeriod() => _own.Counts.RoomEvicted = 0;

    /// <summary>Recipes retired with their model.</summary>
    internal static int Retired => _head->Retired;

    /// <summary>Bytes of the textures that only recipes of idle cached models hold: a texture a held model also draws,
    /// and one no recipe holds, count nothing. A retired recipe has no model, and an orphan's model has left the cache.</summary>
    internal static long IdleModelTextureBytes()
    {
        int high = High;
        for (int r = 0; r < high; r++)
        {
            if (_refs[r].Model is not ModelDef m || !ModelCache.Idle(m)) continue;
            for (int s = 0; s < TexSlots; s++) TexRegistry.Tally(Tex(r, s));
        }
        return TexRegistry.TakeSoleBytes();
    }

    /// <summary>Subscribe to the model cache's eviction edge. Multicast (<c>+=</c>), because the cache's other
    /// listeners are not ours to replace.</summary>
    internal static void Attach()
    {
        if (_attached) return;
        _attached = true;
        ModelCache.Evicting += Forget;
    }

    private static bool _attached;

    /// <summary>How far from +Z a <see cref="RecipeFlag.FacesUp"/> mesh's normals may lean: cos 45 degrees.</summary>
    private const float UpCos = 0.7f;

    /// <summary>Every normal of the mesh within <see cref="UpCos"/> of +Z: a sheet laid over the ground.</summary>
    internal static bool FacesUp(MeshDef mesh)
    {
        if (mesh.Normals.Length == 0) return false;
        foreach (Vector3 n in mesh.Normals)
            if (!(n.Z >= UpCos * n.Length())) return false;
        return true;
    }

    /// <summary>How much of a mesh's surface is seen from straight above when it is ground at any size, and when it is at least
    /// <see cref="FloorSpanM"/> metres across, as a hill and its cliff are. Less than that is a boulder or a tuft, which stands on the ground.</summary>
    private const float FloorAtAnySize = 0.9f, FloorWhenWide = 0.5f, FloorSpanM = 4f;

    /// <summary>Is the mesh ground, and no thing that stands on it? Judged off the triangles and kept on the mesh: blades, trunks and walls show
    /// next to nothing from straight above.</summary>
    internal static bool IsFloor(MeshDef mesh)
    {
        if (mesh.Floor == 0) mesh.Floor = Floor(mesh) ? (sbyte)1 : (sbyte)-1;
        return mesh.Floor > 0;
    }

    private static bool Floor(MeshDef mesh)
    {
        ReadOnlySpan<uint> ix = mesh.Indices;
        ReadOnlySpan<Vector3> p = mesh.Positions;
        float above = 0f, all = 0f;
        Vector3 lo = new(float.MaxValue), hi = new(float.MinValue);
        for (int t = 0; t + 2 < ix.Length; t += 3)
        {
            if (ix[t] >= p.Length || ix[t + 1] >= p.Length || ix[t + 2] >= p.Length) return false;
            Vector3 a = p[(int)ix[t]], b = p[(int)ix[t + 1]], c = p[(int)ix[t + 2]], n = Vector3.Cross(b - a, c - a);
            above += MathF.Max(n.Z, 0f);
            all += n.Length();
            lo = Vector3.Min(lo, Vector3.Min(a, Vector3.Min(b, c)));
            hi = Vector3.Max(hi, Vector3.Max(a, Vector3.Max(b, c)));
        }
        if (!(above > 0f)) return false;
        return above >= FloorAtAnySize * all || (above >= FloorWhenWide * all && MathF.Max(hi.X - lo.X, hi.Y - lo.Y) >= FloorSpanM);
    }

    /// <summary>Does <paramref name="model"/> carry a ground sheet: a rendered mesh its file hints as see-through
    /// (<c>transparencyhint</c>) that faces up and is a single sheet, which is how a tileset lays a road or a splotch
    /// over its ground? Read off the model alone, so the answer is the same before and after its parts seat, and
    /// kept on the model. Two threads asking at once write the same value.</summary>
    internal static bool CarriesGroundSheet(ModelDef model)
    {
        sbyte known = model.GroundSheet;
        if (known != 0) return known > 0;
        bool any = false;
        foreach (NodeDef nd in model.Nodes)
        {
            MeshDef? m = nd.Mesh;
            if (nd.Kind != NodeKind.TriMesh || m == null || !m.Render || m.TransparencyHint == 0) continue;
            if (FacesUp(m) && IsSheet(m)) { any = true; break; }
        }
        model.GroundSheet = any ? (sbyte)1 : (sbyte)-1;
        return any;
    }

    /// <summary>Does <paramref name="model"/> carry a non-horizontal sheet whose material opts into decals
    /// (<c>parameter int CxWallDecal 1</c>)? Not cached on the model: a material can arrive after the model
    /// loads, change on <c>MtrDef.Forget()</c>, or be replaced through <see cref="MaterialRows.Drawn"/>.</summary>
    internal static bool CarriesWallDecal(ModelDef model)
    {
        foreach (NodeDef nd in model.Nodes)
        {
            MeshDef? m = nd.Mesh;
            if (nd.Kind != NodeKind.TriMesh || m == null || !m.Render || m.TransparencyHint == 0) continue;
            if (FacesUp(m) || !IsSheet(m)) continue;
            MtrDef? mtr = MaterialRows.Drawn(model, nd, m, MtrDef.NameOf(m), MtrDef.Of(m));
            if (mtr == null) continue;
            ParamRow p = default;
            MtrParams.ResetExt(ref p.Ext);
            Span<float> featF = stackalloc float[4];
            featF.Clear();
            MtrParams.Fold(mtr, ref p, featF);
            if ((p.SlotFlags & AlloyRenderer.WallDecalBit) != 0) return true;
        }
        return false;
    }

    /// <summary>A single sheet laid over another surface, judged off the triangles whatever their authored normals say:
    /// every triangle within <see cref="UpCos"/> of horizontal, or of the first triangle's plane, and not stacked in
    /// vertical layers as a tree crown is.</summary>
    internal static bool IsSheet(MeshDef mesh)
        => (Within(mesh, Vector3.UnitZ) || Within(mesh, FirstAxis(mesh))) && !Layered(mesh);

    /// <summary>Vertical gap (metres) above which two XY-overlapping triangles read as stacked canopy layers rather
    /// than a single draped surface.</summary>
    private const float LayerGap = 0.20f;

    /// <summary>Does <paramref name="mesh"/> stack triangles vertically over one another in XY (e.g. a multi-tier tree
    /// crown whose normals all face up)? A single draped ground decal, even over a hill, has no triangle sitting above
    /// another at the same XY.</summary>
    internal static bool Layered(MeshDef mesh)
    {
        ReadOnlySpan<uint> ix = mesh.Indices;
        ReadOnlySpan<Vector3> p = mesh.Positions;
        if (ix.Length < 6 || p.Length < 3) return false;
        float minZ = float.MaxValue, maxZ = float.MinValue;
        for (int i = 0; i < p.Length; i++)
        {
            float z = p[i].Z;
            if (z < minZ) minZ = z;
            if (z > maxZ) maxZ = z;
        }
        if (maxZ - minZ <= LayerGap) return false;
        int tris = ix.Length / 3;
        int stride = (tris > 128 ? tris / 128 : 1) * 3;
        for (int a = 0; a + 2 < ix.Length; a += stride)
        {
            uint i0 = ix[a], i1 = ix[a + 1], i2 = ix[a + 2];
            if (i0 >= p.Length || i1 >= p.Length || i2 >= p.Length) continue;
            Vector3 p0 = p[(int)i0], p1 = p[(int)i1], p2 = p[(int)i2];
            float cx = (p0.X + p1.X + p2.X) * (1f / 3f);
            float cy = (p0.Y + p1.Y + p2.Y) * (1f / 3f);
            float cz = (p0.Z + p1.Z + p2.Z) * (1f / 3f);
            for (int b = 0; b + 2 < ix.Length; b += stride)
            {
                if (a == b) continue;
                uint j0 = ix[b], j1 = ix[b + 1], j2 = ix[b + 2];
                if (j0 >= p.Length || j1 >= p.Length || j2 >= p.Length) continue;
                Vector3 q0 = p[(int)j0], q1 = p[(int)j1], q2 = p[(int)j2];
                float qzMin = MathF.Min(q0.Z, MathF.Min(q1.Z, q2.Z));
                float qzMax = MathF.Max(q0.Z, MathF.Max(q1.Z, q2.Z));
                if (cz >= qzMin - LayerGap && cz <= qzMax + LayerGap) continue;
                float d1 = (cx - q1.X) * (q0.Y - q1.Y) - (q0.X - q1.X) * (cy - q1.Y);
                float d2 = (cx - q2.X) * (q1.Y - q2.Y) - (q1.X - q2.X) * (cy - q2.Y);
                float d3 = (cx - q0.X) * (q2.Y - q0.Y) - (q2.X - q0.X) * (cy - q0.Y);
                if ((d1 < 0f || d2 < 0f || d3 < 0f) && (d1 > 0f || d2 > 0f || d3 > 0f)) continue;
                float denom = (q1.Y - q2.Y) * (q0.X - q2.X) + (q2.X - q1.X) * (q0.Y - q2.Y);
                if (MathF.Abs(denom) <= 1e-8f) continue;
                float w0 = ((q1.Y - q2.Y) * (cx - q2.X) + (q2.X - q1.X) * (cy - q2.Y)) / denom;
                float w1 = ((q2.Y - q0.Y) * (cx - q2.X) + (q0.X - q2.X) * (cy - q2.Y)) / denom;
                float qz = w0 * q0.Z + w1 * q1.Z + (1f - w0 - w1) * q2.Z;
                if (MathF.Abs(cz - qz) > LayerGap) return true;
            }
        }
        return false;
    }

    /// <summary>The unit normal of the mesh's first non-degenerate triangle, zero for none.</summary>
    private static Vector3 FirstAxis(MeshDef mesh)
    {
        ReadOnlySpan<uint> ix = mesh.Indices;
        ReadOnlySpan<Vector3> p = mesh.Positions;
        for (int t = 0; t + 2 < ix.Length; t += 3)
        {
            if (ix[t] >= p.Length || ix[t + 1] >= p.Length || ix[t + 2] >= p.Length) return Vector3.Zero;
            Vector3 n = Vector3.Cross(p[(int)ix[t + 1]] - p[(int)ix[t]], p[(int)ix[t + 2]] - p[(int)ix[t]]);
            if (n.Length() >= 1e-8f) return Vector3.Normalize(n);
        }
        return Vector3.Zero;
    }

    /// <summary>Every triangle within <see cref="UpCos"/> of <paramref name="axis"/>, either side; false for none.</summary>
    private static bool Within(MeshDef mesh, Vector3 axis)
    {
        ReadOnlySpan<uint> ix = mesh.Indices;
        ReadOnlySpan<Vector3> p = mesh.Positions;
        bool any = false;
        for (int t = 0; t + 2 < ix.Length; t += 3)
        {
            if (ix[t] >= p.Length || ix[t + 1] >= p.Length || ix[t + 2] >= p.Length) return false;
            Vector3 n = Vector3.Cross(p[(int)ix[t + 1]] - p[(int)ix[t]], p[(int)ix[t + 2]] - p[(int)ix[t]]);
            float len = n.Length();
            if (len < 1e-8f) continue;
            if (MathF.Abs(Vector3.Dot(n, axis)) < UpCos * len) return false;
            any = true;
        }
        return any;
    }

    /// <summary>The recipe's local box.</summary>
    internal static Box ModelBox(int r) => _box[r];

    /// <summary>Create a dynamic ref-counted recipe for a merged <see cref="TileHlod"/> proxy chunk, cloning
    /// material terms and texture references from <paramref name="templateRecipe"/> and taking ownership of
    /// <paramref name="range"/>. Released via <see cref="RetireDynamic"/>. Returns -1 when invalid or full
    /// (caller retains <paramref name="range"/>).</summary>
    internal static int InternHlod(int templateRecipe, int range, Vector3 bmin, Vector3 bmax, bool isBorder = false)
    {
        if ((uint)templateRecipe >= Max || !Held(templateRecipe) || range < 0) return -1;
        int r = Take(null, -1, null, null, dynamic: true);
        if (r < 0) return -1;
        var t = new Terms { Slots = isBorder ? AlloyRenderer.BorderBit : 0, Flags = RecipeFlag.Lit | RecipeFlag.NoShadow, Src = BlendSrcAlpha };
        for (int s = 0; s < TexSlots; s++)
            Name(ref t, s, _tex[r * TexSlots + s] = TexName(templateRecipe, s), cuts: s == 0);
        cxrs_recipes_fill_like(_table, r, templateRecipe, &t);
        PlaceAt(r, bmin, bmax, range);
        return r;
    }

    /// <summary><c>Aurora::AuroraBlendModes</c> values, which <see cref="Issue.BlendGl"/> translates to
    /// <c>glBlendFunc</c> factors. These are INDICES into the engine's <c>blendTranslationTable</c> @0x12f5040,
    /// which <c>GLRender::SetBlendFunc</c> @0x5cb0c0 indexes with both arguments; in .rodata that table is
    /// <c>SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ZERO, DST_COLOR, SRC_COLOR, ONE_MINUS_DST_ALPHA</c>.</summary>
    internal const byte BlendSrcAlpha = 0, BlendInvSrcAlpha = 1, BlendOne = 2;

}

/// <summary>What a <see cref="DrawRecipe"/> says about its node, in place of the engine vtable probes and
/// material-flag reads the draw used to make per frame.</summary>
[Flags]
internal enum RecipeFlag : ushort
{
    None = 0,
    /// <summary>The engine would draw this part LIT (it is not lightmapped into its own vertices).</summary>
    Lit = 1 << 0,
    /// <summary>The recipe blends for its diffuse's soft alpha alone (ADR-0065), so an env map the game names on the
    /// instance makes that part solid again (<c>AlloyRenderer.DbClsOf</c>).</summary>
    SoftAlpha = 1 << 1,
    /// <summary>The part draws its back faces too, with face culling off (<see cref="DrawRecipe.DrawsBackFaces"/>).</summary>
    TwoSided = 1 << 2,
    /// <summary>The mesh is a sheet (<see cref="DrawRecipe.IsSheet"/>): drawn see-through, it is a wash laid over
    /// another surface, and is drawn pulled toward the eye so it cannot z-fight what it lies on.</summary>
    Wash = 1 << 3,
    /// <summary>A dangly mesh: a permanent shadow mover, posed by the solver.</summary>
    Dangly = 1 << 4,
    /// <summary>A skinmesh: posed by a bone palette.</summary>
    Skinned = 1 << 5,
    /// <summary>An animmesh: its vertices are morphed per frame.</summary>
    AnimMesh = 1 << 6,
    /// <summary>The mesh asked not to cast.</summary>
    NoShadow = 1 << 7,
    /// <summary>The mesh's <c>beaming</c> keyword.</summary>
    Beaming = 1 << 8,
    /// <summary>The mesh takes part in tile fade (its <c>tilefade</c> is non-zero).</summary>
    Fades = 1 << 9,
    /// <summary>The mesh's texture rotates (<c>rotatetexture</c>).</summary>
    RotateTexture = 1 << 10,
    /// <summary>A cutout whose material asks for alpha-to-coverage (<c>NWN_ALPHA_MODE 2</c>).</summary>
    Coverage = 1 << 11,
    /// <summary>Every normal leans less than 45 degrees off +Z (<see cref="DrawRecipe.FacesUp"/>): a ground decal
    /// can be one of these.</summary>
    FacesUp = 1 << 13,
    /// <summary>The model's <c>transparencyhint</c> would have blended this part. Only a flat sheet acts on it
    /// (<see cref="AlloyClasses.SlotClass"/>): vanilla reads the hint as a child draw order, never a blend.</summary>
    HintBlended = 1 << 14,
}
