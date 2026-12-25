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
    /// <summary>The map slot of <c>texture6</c>, which a content pair's stage reads as <c>texUnit6</c>.</summary>
    private const int FlowSlot = 5;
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
                _own.ContentRow[recipe] = matRow;
                MemoryMarshal.Cast<float, FeatRow>(_featF.AsSpan())[recipe].Row = matRow;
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
    /// declares one, else the MODEL's own word for that slot -- which past the diffuse only counts on a mesh
    /// that has a tangent frame (<see cref="ModelMaps"/>). The material's spec, roughness, height and
    /// self-illumination maps count only where the engine's stage reads them (<see cref="StageReadsMaps"/>).</summary>
    internal static string SlotName(int s, MtrDef? mtr, MeshDef mesh, bool swapped = false)
    {
        int src = MtrTextureOf(s);
        bool hasMtrTex = mtr != null && mtr.Textures[src].Length > 0
                         && !mtr.Textures[src].Equals("null", StringComparison.OrdinalIgnoreCase);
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
    /// binds a custom shader pair (<c>GLRender::RenderVertexData</c> @0x5d0570 / <c>GetShaderByAttributes</c> @0x5cfa40).</summary>
    private static bool SwappedStageReadsMaps(MtrDef mtr, MeshDef mesh)
        => (mtr.ShaderVs.Length != 0 && mtr.ShaderFs.Length != 0) || ModelMaps(mesh);

    /// <summary>Palette slot <paramref name="k"/>'s bindless handle on recipe <paramref name="r"/>, for the
    /// one reader that takes them that way (<see cref="ContentTable.Upload"/>). 0 until the texture is resident.</summary>
    internal static ulong PalHandle(int r, int k)
        => (uint)r < Max && (uint)k < AlloyRenderer.PalSlots ? TexHandle(r, PalRecipeSlot0 + k) : 0ul;


    private const byte RetireIgnored = 0, RetireNotHeld = 1, RetireOrphaned = 2, RetireNow = 3;

    [DllImport("cxrs")] private static extern IntPtr cxrs_recipe_slots_new();
    [DllImport("cxrs")] private static extern void cxrs_recipe_slots_free(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_high(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_count(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_cap(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_recipe_slots_set_cap(IntPtr s, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_is_held(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_is_orphan(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_recipe_slots_gen(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_users(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_spilled(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_retired_total(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_retired_in_use(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_double_retire(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_recipe_slots_reset_counts(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_take(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_assign(IntPtr s, int oldR, int newR);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_recipe_slots_request_retire(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_recipe_slots_retire_dynamic(IntPtr s, int r, uint expectedGen);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_recipe_slots_pump_quarantine(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_range_wait_len(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_enqueue_range_wait(IntPtr s, int r);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_recipe_slots_drain_range_wait(IntPtr s, uint* dst, int cap);

    private readonly struct NodeMtrKey : IEquatable<NodeMtrKey>
    {
        internal readonly ModelDef Model;
        internal readonly int NodeKey;
        internal readonly string MtrKey;

        internal NodeMtrKey(ModelDef model, int nodeKey, string mtrKey)
        {
            Model = model;
            NodeKey = nodeKey;
            MtrKey = mtrKey;
        }

        public bool Equals(NodeMtrKey other)
            => ReferenceEquals(Model, other.Model) && NodeKey == other.NodeKey
               && string.Equals(MtrKey, other.MtrKey, StringComparison.OrdinalIgnoreCase);

        public override bool Equals(object? obj) => obj is NodeMtrKey other && Equals(other);

        public override int GetHashCode()
            => HashCode.Combine(Model, NodeKey, StringComparer.OrdinalIgnoreCase.GetHashCode(MtrKey));
    }

    private static readonly Dictionary<(ModelDef, int), int> _byNode = new();
    /// <summary>Slot lifecycle and quarantine state backed by Verus-verified <c>cxrs</c> handle, plus C# material columns.</summary>
    private sealed class SlotState
    {
        public readonly IntPtr Slots = cxrs_recipe_slots_new();
        public uint[] RangeWaitBuf = Array.Empty<uint>();
        /// <summary><see cref="MeshArena.ReclaimEpoch"/> on which a full sweep of <c>range_wait</c> last found no
        /// newly fitting ranges: <see cref="Pump"/> skips draining <c>range_wait</c> until the arena actually frees space.</summary>
        public int RangeWaitEpoch = -1;
        public readonly Dictionary<NodeMtrKey, int> ByNodeMtr = new();
        public readonly bool[] MtrOverridden = new bool[Max];
        public readonly string[] MtrOverrideName = new string[Max];
        public readonly bool[] Dynamic = new bool[Max];
        /// <summary>Each recipe's row in <see cref="ContentTable"/>, or -1 -- the value a content record carries in
        /// <c>feat.z</c>. Seeded -1, because a zero-filled column would hand the plain majority row 0 and retire it
        /// out from under whoever owns it.</summary>
        public readonly int[] ContentRow = new int[Max];
        /// <summary>Each recipe's parsed <c>.mtr</c>, or null: what a content pair's row is filled from
        /// (<see cref="ContentRows"/>). Shared and immutable, so the column holds the reference.</summary>
        public readonly MtrDef?[] Mtr = new MtrDef?[Max];
        /// <summary>Each recipe's material face terms (<see cref="FacesOf"/>). Its own column because a late
        /// <c>.mtr</c> moves these terms but not <see cref="Mtr"/>, which the content row was built from.</summary>
        public readonly byte[] FaceTerms = new byte[Max];

        public SlotState()
        {
            System.Array.Fill(ContentRow, -1);
            System.Array.Fill(MtrOverrideName, "");
        }
        /// <summary>The frame line's recipe counts.</summary>
        public Tally Counts = new() { BoxGrownFirst = "" };
        /// <summary>A self-check's smaller table (<see cref="CapOverride"/>), or null for <see cref="Max"/>.</summary>
        public int? CapOverride;
        /// <summary><c>.mtr</c> reads that landed, against what the last <see cref="Reclassify"/> saw.</summary>
        public int MtrSerial, MtrSeen;
        /// <summary>Interns and reclassifications of a CONTENT recipe (<see cref="ContentSerial"/>).</summary>
        public int ContentSerial;
        public CX.Framework.ExtenderLog? Log;
    }
    private static SlotState _own = new();

    /// <summary>The frame line's recipe counts, one value so the session edge zeroes them all at once.</summary>
    internal record struct Tally
    {
        public int TwinRefused, BoxGrown, Reclassified;
        /// <summary>Models evicted this period to make room in the table, beside the memory and texture budgets'.</summary>
        public int RoomEvicted;
        public string BoxGrownFirst;
    }

    /// <summary>The session's frame line starts from no recipe counts.</summary>
    internal static void SessionBegins()
    {
        _own.Counts = new() { BoxGrownFirst = "" };
        _own.RangeWaitEpoch = -1;
        cxrs_recipe_slots_reset_counts(_own.Slots);
    }

    /// <summary>The log the ownership refusals are said on. Set by the feed.</summary>
    internal static CX.Framework.ExtenderLog? Log { get => _own.Log; set => _own.Log = value; }

    /// <summary>Recipe <paramref name="r"/>'s parsed <c>.mtr</c>, or null.</summary>
    internal static MtrDef? Mtr(int r) => (uint)r < Max ? _own.Mtr[r] : null;

    /// <summary>Slot <paramref name="r"/>'s current hand-out generation.</summary>
    internal static uint Gen(int r) => cxrs_recipe_slots_gen(_own.Slots, r);

    /// <summary>Is slot <paramref name="r"/> handed out? A retired slot keeps its columns until a new tenant
    /// fills them, so a walk of the whole table asks this before reading one.</summary>
    internal static bool Held(int r) => cxrs_recipe_slots_is_held(_own.Slots, r) != 0;

    // the interned columns, parallel arrays indexed by recipe
    private static readonly ModelDef?[] _model = new ModelDef?[Max];
    private static readonly int[] _node = new int[Max];
    private static readonly MeshDef?[] _mesh = new MeshDef?[Max];
    private static readonly byte[] _cls = new byte[Max];
    private static readonly RecipeFlag[] _flags = new RecipeFlag[Max];
    private static readonly byte[] _src = new byte[Max], _dst = new byte[Max], _prim = new byte[Max];
    private static readonly int[] _feat = new int[Max];
    private static readonly float[] _featF = new float[Max * 4];
    private static readonly ParamRow[] _param = new ParamRow[Max];
    private static readonly int[] _slots = new int[Max];
    private static readonly string[] _tex = new string[Max * TexSlots];
    /// <summary>The registry slot each texture slot names (<c>TexId.Value</c>; 0 = no texture). The bindless
    /// handle behind it is 64 bits, so the recipe keeps the HANDLE rather than an int id.</summary>
    private static readonly uint[] _texId = new uint[Max * TexSlots];
    /// <summary>1 while this texture slot's registry entry has not settled (arrived or failed).</summary>
    private static readonly byte[] _texWait = new byte[Max * TexSlots];
    /// <summary>How many of <see cref="_texWait"/> are still set. <see cref="Pump"/> skips its whole texture
    /// half while this is zero, so a settled area costs no re-ask at all.</summary>
    private static int _texPending;

    /// <summary>Compact pending texture-wait list and diffuse-slot / material-name -&gt; recipe reverse indices so
    /// <see cref="Pump"/> and <see cref="Reclassify"/> touch only affected entries instead of scanning the full table.</summary>
    private sealed class RecipeIndexState
    {
        public readonly List<int> TexWaitList = new(256);
        public readonly int[] TexWaitPos = FillMinus1(new int[Max * TexSlots]);
        public readonly int[] DiffHead = FillMinus1(new int[TexRegistry.MaxSlots]);
        public readonly int[] DiffSlot = FillMinus1(new int[Max]);
        public readonly int[] DiffPrev = FillMinus1(new int[Max]);
        public readonly int[] DiffNext = FillMinus1(new int[Max]);
        public readonly Dictionary<string, int> MatHead = new(StringComparer.OrdinalIgnoreCase);
        public readonly string?[] MatKey = new string?[Max];
        public readonly int[] MatPrev = FillMinus1(new int[Max]);
        public readonly int[] MatNext = FillMinus1(new int[Max]);
        public readonly object MtrGate = new();
        public readonly HashSet<string> MtrLanded = new(StringComparer.OrdinalIgnoreCase);
        public readonly List<string> MtrDrain = new(32);
        public bool MtrFull;
        public readonly bool[] HintAdditive = new bool[Max];
        public readonly List<int> CovSlots = new(64);
        public readonly List<int> Moved = new(64);
        public bool MovedFull;

        private static int[] FillMinus1(int[] a) { Array.Fill(a, -1); return a; }
    }
    private static readonly RecipeIndexState _idx = new();

    private static void AddTexWait(int o)
    {
        RecipeIndexState idx = _idx;
        if (idx.TexWaitPos[o] >= 0) return;
        idx.TexWaitPos[o] = idx.TexWaitList.Count;
        idx.TexWaitList.Add(o);
        _texWait[o] = 1;
        _texPending++;
    }

    private static void RemoveTexWait(int o)
    {
        RecipeIndexState idx = _idx;
        int pos = idx.TexWaitPos[o];
        if (pos < 0) return;
        int last = idx.TexWaitList.Count - 1;
        if (pos != last)
        {
            int moved = idx.TexWaitList[last];
            idx.TexWaitList[pos] = moved;
            idx.TexWaitPos[moved] = pos;
        }
        idx.TexWaitList.RemoveAt(last);
        idx.TexWaitPos[o] = -1;
        _texWait[o] = 0;
        _texPending--;
    }

    private static void UnlinkDiffuse(int r)
    {
        RecipeIndexState idx = _idx;
        int slot = idx.DiffSlot[r];
        if (slot < 0) return;
        int prev = idx.DiffPrev[r], next = idx.DiffNext[r];
        if (prev >= 0) idx.DiffNext[prev] = next;
        else idx.DiffHead[slot] = next;
        if (next >= 0) idx.DiffPrev[next] = prev;
        idx.DiffSlot[r] = -1;
        idx.DiffPrev[r] = -1;
        idx.DiffNext[r] = -1;
    }

    private static void LinkDiffuse(int r, TexId diffuse)
    {
        UnlinkDiffuse(r);
        UnlinkMat(r);
        if (diffuse.IsNull) return;
        int slot = diffuse.Index;
        if ((uint)slot >= (uint)TexRegistry.MaxSlots) return;
        RecipeIndexState idx = _idx;
        int head = idx.DiffHead[slot];
        idx.DiffSlot[r] = slot;
        idx.DiffPrev[r] = -1;
        idx.DiffNext[r] = head;
        if (head >= 0) idx.DiffPrev[head] = r;
        idx.DiffHead[slot] = r;
    }

    private static void UnlinkMat(int r)
    {
        RecipeIndexState idx = _idx;
        string? key = idx.MatKey[r];
        if (key == null) return;
        int prev = idx.MatPrev[r], next = idx.MatNext[r];
        if (prev >= 0) idx.MatNext[prev] = next;
        else if (next >= 0) idx.MatHead[key] = next;
        else idx.MatHead.Remove(key);
        if (next >= 0) idx.MatPrev[next] = prev;
        idx.MatKey[r] = null;
        idx.MatPrev[r] = -1;
        idx.MatNext[r] = -1;
    }

    private static void LinkMat(int r, string? name)
    {
        UnlinkMat(r);
        if (string.IsNullOrEmpty(name)) return;
        RecipeIndexState idx = _idx;
        int head = idx.MatHead.TryGetValue(name, out int h) ? h : -1;
        idx.MatKey[r] = name;
        idx.MatPrev[r] = -1;
        idx.MatNext[r] = head;
        if (head >= 0) idx.MatPrev[head] = r;
        idx.MatHead[name] = r;
    }

    /// <summary>Recipes whose class/flags/blend moved in the last <see cref="Reclassify"/> call.</summary>
    internal static ReadOnlySpan<int> LastMovedRecipes => System.Runtime.InteropServices.CollectionsMarshal.AsSpan(_idx.Moved);

    /// <summary>True when the last <see cref="Reclassify"/> affected too many recipes to pass individually.</summary>
    internal static bool LastMovedFull => _idx.MovedFull;
    private static readonly Vector4[] _amb = new Vector4[Max], _dif = new Vector4[Max];
    private static readonly float[] _cos = new float[Max], _sin = new float[Max];
    private static readonly Vector3[] _centre = new Vector3[Max];
    private static readonly float[] _radius = new float[Max];
    private static readonly Box[] _box = new Box[Max];
    private static readonly int[] _range = new int[Max];
    /// <summary>The recipe's material DECLARES water (<see cref="DeclaredWater"/>) -- the model-side half of
    /// the engine's water test, kept per recipe because <see cref="Reclassify"/> re-asks the class of every
    /// recipe every frame and resolving a <c>.mtr</c> there would be a dictionary lookup per recipe per
    /// frame.</summary>
    private static readonly bool[] _declWater = new bool[Max];
    /// <summary>The material's <c>NWN_ALPHA_MODE 2</c> -- draw this part through alpha-to-coverage
    /// (<see cref="RecipeFlag.Coverage"/>) instead of blending it. Kept per recipe for <see cref="Reclassify"/>.</summary>
    private static readonly bool[] _coverage = new bool[Max];
    /// <summary>The material declares <c>transparency</c> and its own fragment stage sets the fragment's alpha after
    /// its lighting call (<see cref="StageBlends"/>): the engine blends that alpha, so the part is blended.</summary>
    private static readonly bool[] _stageBlend = new bool[Max];
    /// <summary>The material's content-program key (<see cref="GuiContent.Key"/>; 0 = none), which a GUI part draws
    /// through. Re-read with the other late material terms.</summary>
    private static readonly int[] _content = new int[Max];

    /// <summary>Recipes in use: the slots ever handed out, less the retired ones waiting or free.</summary>
    internal static int Count => cxrs_recipe_slots_count(_own.Slots);

    /// <summary>Recipes the table holds at once: <see cref="Max"/>, or a self-check's smaller
    /// <see cref="CapOverride"/>.</summary>
    internal static int Cap => cxrs_recipe_slots_cap(_own.Slots);
    /// <summary>A smaller table for the self-checks ONLY, so an example can fill it off-device.</summary>
    internal static int? CapOverride
    {
        get => _own.CapOverride;
        set
        {
            _own.CapOverride = value;
            cxrs_recipe_slots_set_cap(_own.Slots, value ?? 0);
        }
    }

    /// <summary>A slot for a new recipe: a retired one past its quarantine, else a fresh one; -1 when full.</summary>
    private static int Take() => cxrs_recipe_slots_take(_own.Slots);

    /// <summary>Point part <paramref name="p"/> at recipe <paramref name="r"/> (-1 = none). The one writer of
    /// <see cref="SceneDb.PartRecipe"/>: it keeps the per-slot user count the retire paths read.</summary>
    internal static void Assign(int p, int r)
    {
        int was = SceneDb.PartRecipe[p];
        if (was == r) return;
        SceneDb.PartRecipe[p] = r;
        int retired = cxrs_recipe_slots_assign(_own.Slots, was, r);
        if (retired >= 0) ReleaseSlotResources(retired);
    }

    /// <summary>Hand slot <paramref name="r"/> back: its range and texture references go, and it enters the
    /// quarantine. Refused, and counted, for a slot that is not held.</summary>
    private static void Retire(int r)
    {
        if (cxrs_recipe_slots_request_retire(_own.Slots, r) == RetireNow)
            ReleaseSlotResources(r);
    }

    /// <summary>Release C# resources owned by a slot that just transitioned to retiring.</summary>
    private static void ReleaseSlotResources(int r)
    {
        if (_range[r] >= 0) MeshArena.Release(_range[r]);
        _range[r] = -1;
        ReleaseMaterial(r);
        _own.Dynamic[r] = false;
        _own.MtrOverridden[r] = false;
        _own.MtrOverrideName[r] = "";
        _model[r] = null; _mesh[r] = null;
    }

    /// <summary>Give back what recipe <paramref name="r"/>'s material holds: its content row, any object rows under
    /// it (even if the material row itself spilled), and its texture references.</summary>
    private static void ReleaseMaterial(int r)
    {
        ContentTable.Free(_own.ContentRow[r], r);
        _own.ContentRow[r] = -1;
        _own.Mtr[r] = null;
        _own.FaceTerms[r] = 0;
        UnlinkDiffuse(r);
        UnlinkMat(r);
        ForgetRefused(r);
        for (int s = 0; s < TexSlots; s++)
        {
            int o = r * TexSlots + s;
            TexRegistry.Release(new TexId(_texId[o]));
            _texId[o] = 0; _tex[o] = "";
            if (_texWait[o] != 0) RemoveTexWait(o);
        }
    }

    /// <summary>The material override name held by recipe <paramref name="recipe"/> when overridden, else empty.</summary>
    internal static string OverrideNameOf(int recipe)
        => (uint)recipe < Max && _own.MtrOverridden[recipe] ? _own.MtrOverrideName[recipe] : "";

    /// <summary>A server's override changed the materials in <paramref name="names"/>: every held recipe drawing one
    /// of them works its material terms and texture slots out again, in place, so the parts on it keep their recipe.
    /// Answers how many did. Game thread, cold.</summary>
    internal static int Refresh(HashSet<string> names)
    {
        int n = 0, high = High;
        bool reclassified = false;
        for (int r = 0; r < high; r++)
        {
            MeshDef? mesh = _mesh[r];
            ModelDef? model = _model[r];
            if (!Held(r) || mesh == null || model == null || (uint)_node[r] >= (uint)model.Nodes.Length) continue;
            bool overridden = _own.MtrOverridden[r];
            string name = overridden ? _own.MtrOverrideName[r] : MtrDef.NameOf(mesh);
            if (name.Length == 0 || !names.Contains(name)) continue;
            // a dynamic dangly recipe draws solved vertices and carries no palette, whatever the node's rig says
            RecipeFlag skinned = _flags[r] & RecipeFlag.Skinned;
            byte wasCls = _cls[r], wasDst = _dst[r];
            int wasFeat = _feat[r];
            RecipeFlag wasFlags = _flags[r];
            ReleaseMaterial(r);
            FillMaterial(r, model.Nodes[_node[r]], mesh, overridden, overridden ? MtrDef.Resolve(name) : null);
            _flags[r] = (_flags[r] & ~RecipeFlag.Skinned) | skinned;
            TexRegistry.WatchMask(Tex(r, 0));
            if (_cls[r] != wasCls || _flags[r] != wasFlags || _dst[r] != wasDst || _feat[r] != wasFeat)
            {
                if (_cls[r] != wasCls) _own.Counts.Reclassified++;
                if (ShaderFeatures.IsContent(_feat[r]) || ShaderFeatures.IsContent(wasFeat))
                    System.Threading.Interlocked.Increment(ref _own.ContentSerial);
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
        int r = Take();
        if (r < 0) return -1;
        // Take() leaves the columns as the last tenant left them, and a fresh slot's _range reads 0 --
        // a real range index, which Retire would hand back out from under its owner.
        _range[r] = -1;
        _own.Dynamic[r] = false;
        _own.MtrOverridden[r] = false;
        _own.MtrOverrideName[r] = "";
        _flags[r] = flags;
        return r;
    }

    /// <summary>A recipe's four feature lanes, by what a content pair's record reads of them.</summary>
    private struct FeatRow { public float Feat, Y, Row, W; }

    /// <summary>Off-device: recipe <paramref name="r"/> reads as a content pair's, on material row <paramref name="row"/>.</summary>
    internal static void ContentForCheck(int r, int feat, int row)
    {
        ref FeatRow f = ref MemoryMarshal.Cast<float, FeatRow>(_featF.AsSpan())[r];
        f.Feat = feat;
        f.Row = row;
    }

    /// <summary>Off-device: recipe <paramref name="r"/> draws arena range <paramref name="range"/> WITHOUT holding a
    /// reference on it; set it back to -1 before <see cref="ReleaseForCheck"/>, which would release it.</summary>
    internal static void RangeForCheck(int r, int range) => _range[r] = range;

    /// <summary>Give back a slot <see cref="FlagsForCheck"/> handed out.</summary>
    internal static void ReleaseForCheck(int r)
    {
        if (r < 0) return;
        _flags[r] = 0;
        Retire(r);
    }

    /// <summary>A retire refused because the slot was not held: it would have reached the free list twice.</summary>
    internal static int DoubleRetire => cxrs_recipe_slots_double_retire(_own.Slots);
    /// <summary>Recipes whose model was evicted while a part still named them: kept until that part lets go.</summary>
    internal static int RetiredInUse => cxrs_recipe_slots_retired_in_use(_own.Slots);

    /// <summary>How many recipes actually have a resolved diffuse, and how many are drawing the white stand-in.
    /// "Most surfaces are untextured" is a question about these two numbers and nothing else.</summary>
    internal static (int named, int resolved, int standIn) DiffuseCensus()
    {
        int named = 0, resolved = 0, standIn = 0, high = High;
        for (int r = 0; r < high; r++)
        {
            if (_mesh[r] == null) continue;
            int o = r * TexSlots;
            if (string.IsNullOrEmpty(_tex[o])) continue;
            named++;
            if (TexRegistry.Handle(new TexId(_texId[o])) != 0) resolved++; else standIn++;
        }
        return (named, resolved, standIn);
    }
    /// <summary>Recipes refused for want of a table slot. Loud, counted, never a quiet hole.</summary>
    internal static int Spilled => cxrs_recipe_slots_spilled(_own.Slots);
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
            if (!OpaqueShadow(t, tm, m)) continue;
            if (t.Position != nd.Position || t.Orientation != nd.Orientation || t.Scale != nd.Scale) continue;
            if (tm.Positions.Span.SequenceEqual(m.Positions) && tm.Indices.Span.SequenceEqual(m.Indices)) return true;
        }
        return false;
    }

    /// <summary>Can later twin <paramref name="t"/> opaquely cover <paramref name="m"/>? A hint-blended,
    /// partially transparent, additive, water, or differently-fading sibling can let pixels beneath it show.</summary>
    private static bool OpaqueShadow(NodeDef t, MeshDef tm, MeshDef m)
    {
        if (tm.TransparencyHint > 0) return false;
        if (tm.TileFade != m.TileFade) return false;
        if (PartTree.RestAlpha(t) < 1f) return false;
        if (tm.RenderHint.Equals("additive", StringComparison.OrdinalIgnoreCase)
            || tm.RenderHint.Equals("water", StringComparison.OrdinalIgnoreCase)) return false;
        MtrDef? mtr = MtrDef.Of(tm);
        if (mtr != null && (mtr.Transparency || mtr.Volumetric || mtr.SampleFramebuffer != 0 || mtr.AlphaMode == 2))
            return false;
        return true;
    }

    internal static MeshDef? Mesh(int r) => _mesh[r];
    internal static ModelDef? Model(int r) => _model[r];
    internal static int Cls(int r) => _cls[r];
    /// <summary>Is recipe <paramref name="r"/> water by its content: a declared water mesh or a bumpy-shiny diffuse,
    /// whether or not <c>g_nEnableBumpyWater</c> has the renderer draw it as water?</summary>
    internal static bool WaterContent(int r) => _declWater[r] || TexRegistry.BumpyShiny(Tex(r, 0));
    /// <summary>The diffuse's alpha blends (<see cref="TexRegistry.Graded"/>): a soft edge, not a punch-through.</summary>
    internal static bool Graded(int r) => TexRegistry.Graded(new TexId(_texId[r * TexSlots]));
    /// <summary>The diffuse's coverage is measured, so <see cref="Cls"/> is no longer the conservative guess.</summary>
    internal static bool Measured(int r) => TexRegistry.Coverage(new TexId(_texId[r * TexSlots])) != TexCoverage.Unknown;
    internal static RecipeFlag Flags(int r) => _flags[r];
    internal static int Src(int r) => _src[r];
    internal static int Dst(int r) => _dst[r];
    internal static int Prim(int r) => _prim[r];
    internal static int Feat(int r) => _feat[r];
    /// <summary>Slots ever handed out: the bound of a walk over the whole table, free and retired ones included
    /// (each reads as its last tenant until a new one fills it).</summary>
    internal static int High => cxrs_recipe_slots_high(_own.Slots);
    /// <summary>Bumped whenever a <c>.mtr</c> resource lands in the cache, so readers keyed on material overrides can skip walking.</summary>
    internal static int MtrSerial => System.Threading.Volatile.Read(ref _own.MtrSerial);
    /// <summary>Bumped whenever a CONTENT recipe is interned or reclassified, so a reader keyed on the content
    /// set walks the table only when its answer can have moved.</summary>
    internal static int ContentSerial => System.Threading.Volatile.Read(ref _own.ContentSerial);
    internal static int Content(int r) => _content[r];
    internal static int Slots(int r) => _slots[r];
    internal static Vector4 Ambient(int r) => _amb[r];
    internal static Vector4 Diffuse(int r) => _dif[r];
    internal static float Cos(int r) => _cos[r];
    internal static float Sin(int r) => _sin[r];
    internal static Vector3 Centre(int r) => _centre[r];
    internal static float Radius(int r) => _radius[r];
    /// <summary>The mesh-arena range this recipe draws from, -1 when the arena could not hold it.</summary>
    internal static int Range(int r) => _range[r];
    /// <summary>The material terms this recipe stages into its record.</summary>
    internal static ParamRow Params(int r) => _param[r];

    internal static float FeatF(int r, int k) => _featF[r * 4 + k];
    /// <summary>The resident bindless handle for one texture slot, or 0 -- which the draw submits the white
    /// stand-in for: an explicit, counted state, never a hole.</summary>
    internal static ulong TexHandle(int r, int s) => TexRegistry.Handle(new TexId(_texId[r * TexSlots + s]));
    /// <summary>The registry slot one texture slot names, so a record feed can register the part it is
    /// writing as a dependent (<c>TexRegistry.AddDependent</c>) and be TOLD when the texture lands
    /// instead of re-resolving it every frame.</summary>
    internal static TexId Tex(int r, int s) => new(_texId[r * TexSlots + s]);
    internal static string TexName(int r, int s) => _tex[r * TexSlots + s] ?? "";

    /// <summary>The recipe for node <paramref name="node"/> of <paramref name="model"/>, building it on first
    /// ask; -1 when the node draws nothing or the table is full. <paramref name="plan"/> says whether the PART
    /// asking was built through the merge plan: one model is placed both ways (a static placeable takes the tile
    /// path, a usable one of the same model the plain tree), so the two get separate recipes.</summary>
    internal static int Intern(ModelDef model, int node, bool plan = true)
    {
        if ((uint)node >= (uint)model.Nodes.Length) return -1;
        if (_byNode.TryGetValue((model, plan ? ~node : node), out int r)) return r;
        return InternCore(model, node, plan, mtrOverride: false, overrideMtr: null);
    }

    /// <summary>The recipe for node <paramref name="node"/> of <paramref name="model"/> under a runtime material
    /// override (<paramref name="mtr"/>, or null for an explicit drop of <c>materialname</c>). Interned per
    /// <c>(model, nodeKey, mtrName)</c> so instances swapped to the same material share one recipe without mutating
    /// un-swapped instances of the model.</summary>
    internal static int InternOverride(ModelDef model, int node, MtrDef? mtr, bool plan = true)
    {
        if ((uint)node >= (uint)model.Nodes.Length) return -1;
        int nodeKey = plan ? ~node : node;
        string mtrKey = mtr?.Name ?? "";
        if (_own.ByNodeMtr.TryGetValue(new NodeMtrKey(model, nodeKey, mtrKey), out int r)) return r;
        return InternCore(model, node, plan, mtrOverride: true, overrideMtr: mtr);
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
        int r = Take();
        if (r < 0) return -1;
        int nodeKey = plan ? ~node : node;
        string mtrKey = mtrOverride ? (overrideMtr?.Name ?? "") : "";
        if (mtrOverride) _own.ByNodeMtr[new NodeMtrKey(model, nodeKey, mtrKey)] = r;
        else _byNode[(model, nodeKey)] = r;
        _own.Dynamic[r] = false;
        _own.MtrOverridden[r] = mtrOverride;
        _own.MtrOverrideName[r] = mtrKey;
        _model[r] = model; _node[r] = node; _mesh[r] = mesh;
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
        cxrs_recipe_slots_pump_quarantine(_own.Slots);
        MakeRoom();
        AskRefusedAgain();
        int landed = 0;
        // R1-7: the ranges that were NOT resident, drained only when the arena has actually reclaimed space
        // since the last unsuccessful sweep, and paced per frame so recovery never hitches.
        int waitLen = cxrs_recipe_slots_range_wait_len(_own.Slots);
        int reclaimEpoch = MeshArena.ReclaimEpoch;
        if (waitLen > 0 && reclaimEpoch != _own.RangeWaitEpoch)
        {
            if (_own.RangeWaitBuf.Length < waitLen) _own.RangeWaitBuf = new uint[Math.Max(waitLen, 64)];
            int drained;
            fixed (uint* dst = _own.RangeWaitBuf)
                drained = cxrs_recipe_slots_drain_range_wait(_own.Slots, dst, _own.RangeWaitBuf.Length);
            int tried = 0, stillWaiting = 0;
            bool capped = false;
            for (int k = 0; k < drained; k++)
            {
                int r = (int)_own.RangeWaitBuf[k];
                if (_mesh[r] == null) continue;
                if (_range[r] < 0)
                {
                    if (tried >= RangeRetryPerFrame)
                    {
                        capped = true;
                        stillWaiting++;
                        cxrs_recipe_slots_enqueue_range_wait(_own.Slots, r);
                        continue;
                    }
                    tried++;
                    ModelDef? m = _model[r];
                    int node = _node[r];
                    SkinDef? skin = m != null && (uint)node < (uint)m.Nodes.Length && ReferenceEquals(_mesh[r], m.Nodes[node].Mesh)
                                  ? m.Nodes[node].Skin ?? m.Nodes[node].Rig?.Skin : null;
                    _range[r] = MeshArena.Acquire(_mesh[r]!, skin);
                }
                if (_range[r] >= 0) { landed++; continue; }
                stillWaiting++;
                cxrs_recipe_slots_enqueue_range_wait(_own.Slots, r);
            }
            // Latch this reclaim epoch only after every waiting entry has been attempted on it without room.
            if (!capped && stillWaiting > 0) _own.RangeWaitEpoch = reclaimEpoch;
            else if (stillWaiting == 0) _own.RangeWaitEpoch = -1;
        }
        if (_texPending == 0) return landed;
        // Walk only the compact pending wait list instead of scanning High * TexSlots every frame.
        List<int> list = _idx.TexWaitList;
        for (int k = list.Count - 1; k >= 0; k--)
        {
            int o = list[k];
            TexState st = TexRegistry.StateOf(new TexId(_texId[o]));
            if (st == TexState.Loading) continue;
            RemoveTexWait(o);
            landed++;
        }
        return landed;
    }

    /// <summary>This recipe's class from its content and its diffuse's measured coverage. Split out because it
    /// is re-asked: the first ask happens while the texture is still loading. Water is read here rather than taken
    /// from the caller because half of the term is the DIFFUSE's (<see cref="TexRegistry.BumpyShiny"/>), unknown
    /// until the texture lands -- the same deferral the coverage has, settled by the same <see cref="Reclassify"/>.</summary>
    private static AlloyClass ClassOf(int r, bool additive, bool declared)
    {
        var diffuse = new TexId(_texId[r * TexSlots]);
        TexCoverage cov = TexRegistry.Coverage(diffuse);
        bool opaque = cov == TexCoverage.Opaque;
        bool water = _declWater[r] || (PartTable.BumpyWaterOn && TexRegistry.BumpyShiny(diffuse));
        // ADR-0065: a soft-alpha diffuse blends, as CAurTexture::HasAlpha @0x484630 (alpha mean below 1) has
        // Material::GetIsOpaque @0x4c6190 answer. An env map's alpha is REFLECTIVITY (w_metal_tex.txi:
        // envmaptexture TTR01__ref01), and GetIsOpaque answers opaque for an env-mapped material without asking
        // the texture -- reading it as coverage once made every equipped weapon translucent. The instance's own
        // env map is the slot's half: AlloyRenderer.DbClsOf. A .txi blending punchthrough draws unblended: a cutout,
        // and that holds for the alpha a content stage writes too (a hair card under `transparency 1`).
        bool soft = TexRegistry.Graded(diffuse) && !TexRegistry.EnvMapped(diffuse);
        // CX-189: NWN_ALPHA_MODE 2 is the author saying "coverage, not blending" -- a declared transparency
        // on the same material is the vanilla fallback for clients without it, so it does not make this
        // blended. CX-224: nor does the measured diffuse make it opaque -- the classifier's own coverage term.
        // A content pair that makes its own coverage needs no class of its own: its program runs its discard in
        // whatever class the material lands in, and its depth twin makes the same one in the prepass.
        return AlloyClasses.Of(water: water, additive: additive, opaque: opaque,
                               declaredTransparent: declared,
                               alphaBelowOne: soft, coverage: _coverage[r], stageBlends: _stageBlend[r],
                               punchthrough: TexRegistry.TxiPunchthrough(diffuse));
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
        // Every input is a landed texture's answer, a landed .mtr or the bumpy-water global; a frame where
        // none moved has nothing to re-ask (this walked all recipes with string compares, twice a frame).
        int serial = TexRegistry.CoverageSerial;
        int landed = System.Threading.Volatile.Read(ref _own.MtrSerial);
        bool covMoved = serial != _classSerial;
        bool material = landed != _own.MtrSeen;
        bool waterMoved = PartTable.BumpyWaterOn != _classWater;
        if (!covMoved && !waterMoved && !material) return 0;
        _classSerial = serial; _classWater = PartTable.BumpyWaterOn;
        _own.MtrSeen = landed;
        RecipeIndexState idx = _idx;
        idx.Moved.Clear();
        idx.MovedFull = false;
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
        bool fullWalk = mtrFull || waterMoved || (covMoved && (covFull || !hasCov));
        int moved = 0;
        if (!fullWalk)
        {
            for (int c = 0; c < idx.CovSlots.Count; c++)
            {
                int texSlot = idx.CovSlots[c];
                if ((uint)texSlot >= (uint)TexRegistry.MaxSlots) continue;
                for (int r = idx.DiffHead[texSlot]; r >= 0; r = idx.DiffNext[r])
                    if (ReclassifyOne(r, material: false))
                    {
                        if (idx.Moved.Count < 256) idx.Moved.Add(r);
                        else idx.MovedFull = true;
                        moved++;
                    }
            }
            for (int m = 0; m < idx.MtrDrain.Count; m++)
            {
                if (!idx.MatHead.TryGetValue(idx.MtrDrain[m], out int head)) continue;
                for (int r = head; r >= 0; r = idx.MatNext[r])
                    if (ReclassifyOne(r, material: true))
                    {
                        if (idx.Moved.Count < 256) idx.Moved.Add(r);
                        else idx.MovedFull = true;
                        moved++;
                    }
            }
            return moved;
        }
        int high = High;
        for (int r = 0; r < high; r++)
        {
            if (!ReclassifyOne(r, material)) continue;
            if (idx.Moved.Count < 256) idx.Moved.Add(r);
            else idx.MovedFull = true;
            moved++;
        }
        return moved;
    }

    private static bool ReclassifyOne(int r, bool material)
    {
        MeshDef? mesh = _mesh[r];
        if (mesh == null) return false;
        // A .mtr the resource layer read only after this recipe was interned carries the two terms
        // Fill took from the material and nothing else re-asks -- so a mode-2 material discovered late
        // would never reach the coverage layer, and a late sample_framebuffer never the water pass.
        if (material)
        {
            MtrDef? late = _own.MtrOverridden[r]
                ? MtrDef.Resolve(_own.MtrOverrideName[r])
                : MtrDef.Of(mesh);
            _coverage[r] = late is { AlphaMode: 2 };
            _stageBlend[r] = StageBlends(late, _feat[r]);
            _own.FaceTerms[r] = FacesOf(late);
            _content[r] = GuiContent.Key(late);
            _declWater[r] = DeclaredWater(mesh, late, _feat[r]);
            if (late is { SampleFramebuffer: AlloyCensus.SampleFbWater, FluidSurface: false } && ShaderFeatures.IsContent(_feat[r]))
                ContentPrograms.WantWater(_feat[r]);
        }
        bool additive = _idx.HintAdditive[r];
        byte wasCls = _cls[r], wasDst = _dst[r];
        RecipeFlag wasFlags = _flags[r];
        TxiWords(r, additive, mesh.TransparencyHint > 0);
        if (TexRegistry.BumpyShiny(new TexId(_texId[r * TexSlots]))) _flags[r] |= RecipeFlag.RotateTexture;
        if (_cls[r] == wasCls && _flags[r] == wasFlags && _dst[r] == wasDst) return false;
        if (_cls[r] != wasCls) _own.Counts.Reclassified++;
        // ...and a content recipe whose state moved names pipeline keys the prewarm has not seen
        if (ShaderFeatures.IsContent(_feat[r])) System.Threading.Interlocked.Increment(ref _own.ContentSerial);
        return true;
    }

    /// <summary>The <c>.mtr</c> face terms: <c>twosided</c>, <c>volumetric</c>, and any <c>sample_framebuffer</c>.</summary>
    private const byte FaceTwoSided = 1, FaceVolumetric = 2, FaceSamplesFb = 4;

    /// <summary>The face terms a parsed <c>.mtr</c> states; none for a mesh with no material.</summary>
    private static byte FacesOf(MtrDef? mtr) => mtr == null ? (byte)0 : (byte)(
        (mtr.TwoSided ? FaceTwoSided : 0) | (mtr.Volumetric ? FaceVolumetric : 0)
        | (mtr.SampleFramebuffer != 0 ? FaceSamplesFb : 0));

    /// <summary>Does the engine draw this part's back faces (<c>Scene::AddPartsToDrawBuckets</c> @0x4751d0)? A
    /// <c>twosided</c> material, unless it is also volumetric; a volumetric one is drawn back faces then front, but
    /// only off the blended route, not when additive, water or <c>sample_framebuffer</c> files it first.</summary>
    private static bool DrawsBackFaces(byte faces, bool additive, AlloyClass cls)
        => (faces & FaceVolumetric) == 0
            ? (faces & FaceTwoSided) != 0
            : (faces & FaceSamplesFb) == 0 && !additive && cls != AlloyClass.Water;

    /// <summary>The diffuse <c>.txi</c>'s material words over the model's own (<c>Material::ParseField</c> @0x5c5850):
    /// <c>blending additive</c> is the (SRC_ALPHA, ONE) pair and so the additive class -- no depth write, no shadow --
    /// and <c>decal 1</c> is the fullbright flag. Known once the diffuse's acquire offered it, so <see cref="Fill"/>
    /// asks after its texture loop and <see cref="Reclassify"/> again for an offer that waited.</summary>
    private static void TxiWords(int r, bool hintAdditive, bool hinted)
    {
        var d = new TexId(_texId[r * TexSlots]);
        bool additive = hintAdditive || TexRegistry.TxiAdditive(d);
        _dst[r] = additive ? BlendOne : BlendInvSrcAlpha;
        if (hintAdditive || TexRegistry.TxiDecal(d)) _flags[r] &= ~RecipeFlag.Lit;
        else _flags[r] |= RecipeFlag.Lit;
        _cls[r] = (byte)ClassOf(r, additive, false);
        if ((_flags[r] & RecipeFlag.Lit) != 0 && ShaderFeatures.IsContent(_feat[r]))
        {
            if (_cls[r] == (byte)AlloyClass.Blended) ContentPrograms.WantBlended(_feat[r]);
            if (AlloyClasses.Covers(_cls[r], _coverage[r])) ContentPrograms.WantCoverage(_feat[r]);
        }
        if (AlloyClasses.SoftAlphaOnly((AlloyClass)_cls[r], _stageBlend[r])) _flags[r] |= RecipeFlag.SoftAlpha;
        else _flags[r] &= ~RecipeFlag.SoftAlpha;
        if (hinted && ClassOf(r, additive, true) == AlloyClass.Blended) _flags[r] |= RecipeFlag.HintBlended;
        else _flags[r] &= ~RecipeFlag.HintBlended;
        if (AlloyClasses.Covers(_cls[r], _coverage[r])) _flags[r] |= RecipeFlag.Coverage;
        else _flags[r] &= ~RecipeFlag.Coverage;
        // ponytail: volumetric's back-then-front is drawn as cull-off, exact under weighted OIT; alloy.oit 0 needs a front-culled draw first
        if (DrawsBackFaces(_own.FaceTerms[r], additive, (AlloyClass)_cls[r])) _flags[r] |= RecipeFlag.TwoSided;
        else _flags[r] &= ~RecipeFlag.TwoSided;
    }

    private static int _classSerial = -1;
    private static bool _classWater;

    /// <summary>The resource layer read a <c>.mtr</c> that was not cached before, so the next
    /// <see cref="Reclassify"/> re-asks the material's own terms. Called from the feed that read it.</summary>
    /// <summary>Record that a <c>.mtr</c> resource (or content-program alpha fact when <paramref name="name"/> is null)
    /// landed so the next <see cref="Reclassify"/> visits only the matching recipes (or all recipes when untargeted).</summary>
    internal static void MaterialLanded(string? name = null)
    {
        RecipeIndexState idx = _idx;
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
    internal static int Reclassified => _own.Counts.Reclassified;

    /// <summary>The water census: how many recipes are classified water, how many have a diffuse whose
    /// <c>.txi</c> names a bumpy-shiny map, and whether the engine's own gate on that route is live. "The
    /// water shader does not run" is a question about these three and nothing else.</summary>
    internal static string WaterNote()
    {
        int water = 0, bumpy = 0, declared = 0, high = High;
        for (int r = 0; r < high; r++)
        {
            if (_mesh[r] == null) continue;
            if (_cls[r] == (byte)AlloyClass.Water) water++;
            if (TexRegistry.BumpyShiny(new TexId(_texId[r * TexSlots]))) bumpy++;
            if (_declWater[r]) declared++;
        }
        return $"water {water} recipe(s) ({bumpy} bumpy-shiny diffuse, {declared} declared, "
             + $"{AlloyRenderer.DbReclassSlots} slot(s) reclassified), "
             + $"g_nEnableBumpyWater {(PartTable.BumpyWaterOn ? "on" : "OFF")}";
    }

    private static void Fill(int r, NodeDef nd, MeshDef mesh, bool mtrOverride = false, MtrDef? overrideMtr = null, int existingRange = -1)
    {
        FillMaterial(r, nd, mesh, mtrOverride, overrideMtr);
        _cos[r] = 1f; _sin[r] = 0f;
        // A compiled mesh's bmin/bmax is the compiler's word, and community compilers get it wrong; the draw
        // culls on this box, so it is grown over the vertices the arena actually draws.
        Vector3 lo = mesh.BMin, hi = mesh.BMax, flo = lo, fhi = hi;
        foreach (Vector3 v in mesh.Positions) { lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v); }
        if (lo != flo || hi != fhi)
        {
            if (_own.Counts.BoxGrown++ == 0) _own.Counts.BoxGrownFirst = $"{_model[r]?.Name}:{nd.Name} {flo}..{fhi} -> {lo}..{hi}";
        }
        _centre[r] = (lo + hi) * 0.5f;
        Vector3 ex = hi - lo;
        _radius[r] = 0.5f * ex.Length();
        _box[r] = new Box { Min = lo, Max = hi };
        if (existingRange >= 0)
        {
            _range[r] = existingRange;
        }
        else
        {
            SkinDef? skin = ReferenceEquals(mesh, nd.Mesh) ? nd.Skin ?? nd.Rig?.Skin : null;
            _range[r] = MeshArena.Acquire(mesh, skin);
            if (_range[r] < 0) cxrs_recipe_slots_enqueue_range_wait(_own.Slots, r);
        }
    }

    /// <summary>Every term of recipe <paramref name="r"/> that comes from its material, and the texture slots it
    /// names: what <see cref="Refresh"/> works out again when a server's override changes the material.</summary>
    private static void FillMaterial(int r, NodeDef nd, MeshDef mesh, bool mtrOverride = false, MtrDef? overrideMtr = null)
    {
        _amb[r] = new Vector4(mesh.Ambient, 1f);
        _dif[r] = new Vector4(mesh.Diffuse, 1f);
        // #126's blend pair as the engine states it: an .mdl declares none, so the default pair is the
        // engine's own (SRC_ALPHA, ONE_MINUS_SRC_ALPHA) and a renderhint is what moves it.
        bool additive = nd.ContentFlags != 0 && mesh.RenderHint.Equals("additive", StringComparison.OrdinalIgnoreCase);
        _src[r] = BlendSrcAlpha; _dst[r] = additive ? BlendOne : BlendInvSrcAlpha;
        // Material::GetTexture @0x5c5810: the .mtr's texture wins wherever it states one.
        MtrDef? mtr = mtrOverride ? overrideMtr : MtrDef.Of(mesh);
        // any pair the material names runs translated, unless both its halves add nothing to stock
        int feat = ContentPrograms.Register(mtr);
        _declWater[r] = DeclaredWater(mesh, mtr, feat);
        // sample_framebuffer 2 VFX shaders (refraction/volume spells) are often short-lived: queue their pair
        // build at material intern time instead of waiting for their first drawn frame. Regular water planes
        // (renderhint water / bumpyshinytexture) stay on stock water and never run custom shaders forward.
        if (mtr is { SampleFramebuffer: AlloyCensus.SampleFbWater, FluidSurface: false } && ShaderFeatures.IsContent(feat))
            ContentPrograms.WantWater(feat);
        _coverage[r] = mtr is { AlphaMode: 2 };
        _stageBlend[r] = StageBlends(mtr, feat);
        _own.FaceTerms[r] = FacesOf(mtr);
        // TransparencyHint is the engine's child-order sort key and never a blend (MdlNode::ReorderChildren
        // @0x558120 is its one reader); a flat sheet still keeps it, through RecipeFlag.HintBlended.
        bool hinted = mesh.TransparencyHint > 0;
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
        _cls[r] = (byte)ClassOf(r, additive, false);
        RecipeFlag f = RecipeFlag.None;
        // R1-9. The engine reads the Material's blend flag (mat+0x98): set means it sends flat white
        // and the part is fullbright. `!Lightmapped` was plainly wrong -- a lightmapped tile is still SHADED
        // in vanilla (lightmap x diffuse), so that unlit every tile in the game. The model-side equivalent of
        // the blend flag is the additive renderhint, which is what the materials carrying it declare.
        if (!additive) f |= RecipeFlag.Lit;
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
        _flags[r] = f;
        _prim[r] = 0;
        _feat[r] = feat;
        // CX-317: the prewarm's edge -- interning runs on the feed's workers, so the bump is atomic
        if (ShaderFeatures.IsContent(feat)) System.Threading.Interlocked.Increment(ref _own.ContentSerial);
        // ...and the GUI pass interns the same pair of its own; its build asks the same stock verdict, so a part
        // of this material draws Alloy's own GUI program there exactly as it draws Alloy's own lit stage here.
        _content[r] = GuiContent.Key(mtr);
        _own.Mtr[r] = mtr;
        MtrParams.NoteCustomPair(mtr, feat, Log);
        Span<float> featF = _featF.AsSpan(r * 4, 4);
        featF.Clear();
        featF[0] = feat;
        // The stock PBR vec4s: 0 means "not declared" and the shader synthesises it. NOT the MDL's shininess:
        // the engine never turns it into a roughness, and 1 - shininess/128 read PLT armour as rough metal.
        ref ParamRow param = ref _param[r];
        param = default;
        MtrParams.ResetExt(ref param.Ext);
        MtrParams.Fold(mtr, ref param, featF);
        // ...and its row carries its material's own uniforms and palette maps, the record its INDEX in feat.z; -1 (the
        // table full) leaves the pair reading every uniform's default, which CxContentRow makes a defined read
        _own.ContentRow[r] = -1;
        if (ShaderFeatures.IsContent(feat))
        {
            _own.ContentRow[r] = ContentTable.Alloc(r);
            featF[2] = _own.ContentRow[r];
        }
        _idx.HintAdditive[r] = additive;
        int mask = 0;
        for (int s = 0; s < TexSlots; s++)
        {
            string name = SlotName(s, mtr, mesh, swapped: mtrOverride);
            int o = r * TexSlots + s;
            _tex[o] = name;
            TexId id = string.IsNullOrEmpty(name) ? default : TexRegistry.Acquire(name, cuts: s == 0 && !additive, priority: s == 0);
            _texId[o] = id.Value;
            bool wait = !id.IsNull && !TexRegistry.Resident(id);
            if (wait) AddTexWait(o);
            else if (_texWait[o] != 0) RemoveTexWait(o);
            if (string.IsNullOrEmpty(name)) continue;
            mask |= MaskBitOf(s, feat);
            if (id.IsNull) NoteRefused(r);
        }
        LinkDiffuse(r, new TexId(_texId[r * TexSlots]));
        LinkMat(r, mtrOverride ? _own.MtrOverrideName[r] : MtrDef.NameOf(mesh));
        _slots[r] = mask;
        // The engine's second route into the tile texture rotation, and it LATCHES: SetPartTextureRotate
        // @0x561670 writes `mdlnode+0x2b9 = 1` on a material with a bumpy-shiny map, i.e. it turns the mesh's
        // own `rotatetexture` on for good. Re-asked in Reclassify because the diffuse's .txi is not read
        // until the texture lands, which is after the recipe is interned.
        if (TexRegistry.BumpyShiny(new TexId(_texId[r * TexSlots]))) _flags[r] |= RecipeFlag.RotateTexture;
        TxiWords(r, additive, hinted);
    }

    /// <summary>R1-15 + tex-3: retire every recipe of <paramref name="model"/>. Subscribed to
    /// <c>ModelCache.Evicting</c>, which is the ONE edge that says a model is going: without it a recipe held
    /// a strong reference to the <see cref="ModelDef"/> and a reference to each of its texture slots, so the
    /// model cache could never actually free a model and <c>texcache_mb</c> could never evict a texture.</summary>
    internal static void Forget(ModelDef model)
    {
        int high = High;
        for (int r = 0; r < high; r++)
        {
            if (!ReferenceEquals(_model[r], model) || cxrs_recipe_slots_is_orphan(_own.Slots, r) != 0) continue;
            if (!_own.Dynamic[r])
            {
                if (_own.MtrOverridden[r])
                {
                    string mk = _own.MtrOverrideName[r];
                    var k0 = new NodeMtrKey(model, _node[r], mk);
                    if (_own.ByNodeMtr.TryGetValue(k0, out int a) && a == r) _own.ByNodeMtr.Remove(k0);
                    var k1 = new NodeMtrKey(model, ~_node[r], mk);
                    if (_own.ByNodeMtr.TryGetValue(k1, out int b) && b == r) _own.ByNodeMtr.Remove(k1);
                }
                else
                {
                    if (_byNode.TryGetValue((model, _node[r]), out int a) && a == r) _byNode.Remove((model, _node[r]));
                    if (_byNode.TryGetValue((model, ~_node[r]), out int b) && b == r) _byNode.Remove((model, ~_node[r]));
                }
            }
            byte res = cxrs_recipe_slots_request_retire(_own.Slots, r);
            if (res == RetireOrphaned)
            {
                if (cxrs_recipe_slots_retired_in_use(_own.Slots) <= 8)
                    Log?.Always($"DrawRecipe: model '{model.Name}' was evicted while {cxrs_recipe_slots_users(_own.Slots, r)} part(s) still draw "
                              + $"node {_node[r]} -- the recipe is kept until they let go (a model reference was dropped too early)");
                continue;
            }
            if (res == RetireNow) ReleaseSlotResources(r);
        }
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
    internal static int Retired => cxrs_recipe_slots_retired_total(_own.Slots);

    /// <summary>Bytes of the textures that only recipes of idle cached models hold: a texture a held model also draws,
    /// and one no recipe holds, count nothing. A retired recipe has no model, and an orphan's model has left the cache.</summary>
    internal static long IdleModelTextureBytes()
    {
        int high = High;
        for (int r = 0; r < high; r++)
        {
            if (_model[r] is not ModelDef m || !ModelCache.Idle(m)) continue;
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
        int r = Take();
        if (r < 0) return -1;
        _own.Dynamic[r] = true;
        _own.MtrOverridden[r] = false;
        _own.MtrOverrideName[r] = "";
        _own.ContentRow[r] = -1;
        _own.Mtr[r] = null;
        _own.FaceTerms[r] = 0;
        _model[r] = null;
        _node[r] = -1;
        _mesh[r] = null;
        _cls[r] = (byte)AlloyClass.Opaque;
        _flags[r] = RecipeFlag.Lit | RecipeFlag.NoShadow;
        _src[r] = BlendSrcAlpha;
        _dst[r] = BlendInvSrcAlpha;
        _prim[r] = 0;
        _feat[r] = 0;
        _featF.AsSpan(r * 4, 4).Clear();
        _param[r] = _param[templateRecipe];
        _slots[r] = _slots[templateRecipe] | (isBorder ? AlloyRenderer.BorderBit : 0);
        _amb[r] = _amb[templateRecipe];
        _dif[r] = _dif[templateRecipe];
        _cos[r] = 1f;
        _sin[r] = 0f;
        _box[r] = new Box { Min = bmin, Max = bmax };
        _centre[r] = (bmin + bmax) * 0.5f;
        _radius[r] = 0.5f * (bmax - bmin).Length();
        _range[r] = range;
        _declWater[r] = false;
        _coverage[r] = false;
        _stageBlend[r] = false;
        _content[r] = 0;
        _idx.HintAdditive[r] = false;

        ReadOnlySpan<string> srcTex = _tex.AsSpan(templateRecipe * TexSlots, TexSlots);
        Span<string> dstTex = _tex.AsSpan(r * TexSlots, TexSlots);
        Span<uint> dstTexId = _texId.AsSpan(r * TexSlots, TexSlots);
        Span<byte> dstWait = _texWait.AsSpan(r * TexSlots, TexSlots);
        int dstBase = r * TexSlots;
        for (int s = 0; s < TexSlots; s++)
        {
            string name = srcTex[s] ?? "";
            dstTex[s] = name;
            TexId id = string.IsNullOrEmpty(name) ? default : TexRegistry.Acquire(name, cuts: s == 0, priority: s == 0);
            dstTexId[s] = id.Value;
            bool wait = !id.IsNull && !TexRegistry.Resident(id);
            if (wait) AddTexWait(dstBase + s);
            else if (dstWait[s] != 0) RemoveTexWait(dstBase + s);
            if (id.IsNull && name.Length != 0) NoteRefused(r);
        }
        LinkDiffuse(r, new TexId(dstTexId[0]));
        LinkMat(r, _idx.MatKey[templateRecipe]);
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
