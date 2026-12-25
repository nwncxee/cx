using CX.Engine;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The ownership table, fed from the scene database: the ONE writer of a slot's ownership columns,
/// keyed by a <c>(DbId part, int recipe)</c> pair and driven by a dirty bit rather than a table scan.
/// <para>A DB slot is told apart by <see cref="_oDbPart"/> (-1 for an engine slot); its <c>_oTri</c> holds a
/// NEGATIVE sentinel, so "slot vacated" tests still read right and a forgotten DB branch faults at once.</para>
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The scene-database part this slot draws, -1 for a slot fed from the engine's scene graph.
    /// Filled with -1 rather than left zeroed: part 0 is a real index, so a zero default would read every
    /// engine slot in the table as the database's.</summary>
    internal static readonly int[] _oDbPart = Minus1(new int[MaxOwned]);
    /// <summary>The slot's interned <see cref="DrawRecipe"/> -- the stable half the engine path re-read off
    /// <c>Part</c>/<c>MdlNode</c>/<c>Material</c>/<c>VertexPrimitive</c> every frame.</summary>
    internal static readonly int[] _oDbRecipe = Minus1(new int[MaxOwned]);
    private sealed class PlayerLodState { public int PlayerRoot; }
    private static readonly PlayerLodState _playerLod = new();

    /// <summary>Reset cached player root object index on area transitions.</summary>
    internal static void ResetPlayerRoot() => _playerLod.PlayerRoot = 0;

    /// <summary>Override cached player root object index for off-device self-checks.</summary>
    internal static void SetPlayerRootForCheck(int rootObj) => _playerLod.PlayerRoot = rootObj;

    private static int ResolvePlayerRoot()
    {
        if (!SceneDb.Scenes.Valid(_dbPassScene) || !SceneDb.SceneIsWorld[_dbPassScene.Index])
            return 0;
        uint sceneVal = _dbPassScene.Value;
        IntPtr me = CX.Services.Camera.CameraService.PlayerCreature();
        if (me != IntPtr.Zero)
        {
            IntPtr body = new CNWCCreature(me).GetModel(0xff, 1);
            if (body != IntPtr.Zero)
            {
                DbId id = Seam.Facade.ObjectId(body);
                if (SceneDb.Objects.Valid(id))
                {
                    DbId root = SceneDb.ObjRunRoot[id.Index];
                    int idx = SceneDb.Objects.Valid(root) ? root.Index : id.Index;
                    if (SceneDb.ObjScene[idx].Value == sceneVal || SceneDb.ObjScene[id.Index].Value == sceneVal)
                        return idx;
                }
            }
        }
        DbId cam = SceneInputs.DbWorldCamera;
        if (SceneDb.Cameras.Valid(cam))
        {
            DbId follow = SceneDb.CamFollow[cam.Index];
            if (SceneDb.Objects.Valid(follow))
            {
                DbId root = SceneDb.ObjRunRoot[follow.Index];
                int idx = SceneDb.Objects.Valid(root) ? root.Index : follow.Index;
                if (SceneDb.ObjScene[idx].Value == sceneVal || SceneDb.ObjScene[follow.Index].Value == sceneVal)
                    return idx;
            }
        }
        int rateRoot = DbAnim.RatePlayerRoot;
        if (rateRoot > 0 && SceneDb.Objects.LiveAt(rateRoot))
        {
            DbId root = SceneDb.ObjRunRoot[rateRoot];
            int idx = SceneDb.Objects.Valid(root) ? root.Index : rateRoot;
            if (SceneDb.ObjScene[idx].Value == sceneVal || SceneDb.ObjScene[rateRoot].Value == sceneVal)
                return idx;
        }
        return 0;
    }

    private static void RefreshPlayerRoot()
    {
        int cur = ResolvePlayerRoot();
        int prev = _playerLod.PlayerRoot;
        _playerLod.PlayerRoot = cur;
        if (cur == prev) return;
        bool changed = false;
        for (int i = 0; i < _ownCount; i++)
        {
            if (!DbSlot(i) || _dSph[i].Radius >= NeverCull) continue;
            float want = CullBoxFlags(i, _dSph[i].Radius);
            if (_dBox[i].Max.W == want) continue;
            _dBox[i].Max.W = want;
            MarkSphereDirty(i);
            changed = true;
        }
        if (changed)
        {
            CasterPass.ListChanged();
            CasterPass.ShadowInvalidate();
        }
    }

    /// <summary>Classify whether DB slot <paramref name="i"/> belongs to a character (creature or attached gear)
    /// and/or to the local player character.</summary>
    internal static void ClassifySlotCharacter(int i, out bool isChar, out bool isPlayer)
    {
        isChar = false;
        isPlayer = false;
        if (!DbSlot(i)) return;
        int part = _oDbPart[i];
        if ((uint)part >= (uint)SceneDb.MaxParts) return;
        DbId o = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(o)) return;
        int playerRoot = _playerLod.PlayerRoot;
        DbId runRoot = SceneDb.ObjRunRoot[o.Index];
        if (SceneDb.Objects.Valid(runRoot))
        {
            int ri = runRoot.Index;
            if (playerRoot > 0 && ri == playerRoot)
            {
                isChar = true;
                isPlayer = true;
                return;
            }
            if ((SceneDb.ObjFlags[ri] & ObjFlag.Creature) != 0
                || (SceneDb.ObjSeamFlags[ri] & (uint)SeamFlag.Character) != 0)
                isChar = true;
        }
        for (int hop = 0; hop < 8 && SceneDb.Objects.Valid(o); hop++)
        {
            int oi = o.Index;
            if (playerRoot > 0 && oi == playerRoot)
            {
                isChar = true;
                isPlayer = true;
                return;
            }
            if ((SceneDb.ObjFlags[oi] & ObjFlag.Creature) != 0
                || (SceneDb.ObjSeamFlags[oi] & (uint)SeamFlag.Character) != 0)
                isChar = true;
            o = SceneDb.ObjAttachTo[oi];
        }
    }

    /// <summary>Encoded <see cref="CullBox.Max"/> W tag bits for DB slot <paramref name="i"/>.</summary>
    internal static float CullBoxFlags(int i, float rad)
    {
        ClassifySlotCharacter(i, out bool isChar, out bool isPlayer);
        bool isSmall = !isChar && SmallPropFlag(i, rad) > 0.5f;
        return RustHost.P19AsyncLodBoxFlags(isChar, isPlayer, isSmall);
    }

    private static bool DbCharacterFullDetail(int slot)
    {
        ClassifySlotCharacter(slot, out bool isChar, out bool isPlayer);
        return isChar && (!Lod.Chars.V || (Lod.PlayerFull.V && isPlayer));
    }

    /// <summary>Per-record tight world AABBs and cull tags (<c>CxCullBox</c>, binding 15), parallel to
    /// <see cref="_dSph"/>: <c>Min.xyz..Max.xyz</c> is the tight world box, <c>Min.W</c> is the encoded HLOD
    /// chunk-switch tag (<see cref="CullPass.EncodeHlod"/>), and <c>Max.W</c> carries cull tag bits
    /// (<see cref="CullPass.BoxFlagSmallProp"/>, <see cref="CullPass.BoxFlagCharacter"/>, <see cref="CullPass.BoxFlagPlayer"/>).</summary>
    private static readonly CullBox[] _dBox = new CullBox[MaxRecords];

    /// <summary>Stamp slot <paramref name="slot"/>'s HLOD chunk-switch tag (<see cref="CullPass.EncodeHlod"/>)
    /// into <see cref="_dBox"/> and mark bounds dirty for <see cref="CullPassVk"/>.</summary>
    internal static void SetSlotHlod(int slot, float encoded)
    {
        if ((uint)slot >= (uint)_dBox.Length) return;
        if (_dBox[slot].Min.W == encoded) return;
        _dBox[slot].Min.W = encoded;
        MarkSphereDirty(slot);
    }

    /// <summary>Read slot <paramref name="slot"/>'s current HLOD chunk-switch tag from <see cref="_dBox"/>.</summary>
    internal static float GetSlotHlod(int slot)
        => (uint)slot < (uint)_dBox.Length ? _dBox[slot].Min.W : 0f;

    /// <summary>High-water mark of the ownership table, for <see cref="TileHlod"/>'s static tile scan.</summary>
    internal static int DbOwnCount => _ownCount;

    /// <summary>A share of <see cref="DrawRecipe.Audit"/>, over the seats there are; answers the whole passes so far.</summary>
    internal static long AuditRecipes()
    {
        int seats = Math.Min(_ownCount, _oDbPart.Length);
        return DrawRecipe.Audit(_oDbPart.AsSpan(0, seats), _oDbRecipe.AsSpan(0, seats), _oFeat.AsSpan(0, seats * 4));
    }

    /// <summary>Current draw class of seated slot <paramref name="slot"/> (255 when out of range), for
    /// <see cref="TileHlod"/>'s live invalidation check.</summary>
    internal static byte DbSlotCls(int slot) => (uint)slot < (uint)_oCls.Length ? _oCls[slot] : (byte)255;

    /// <summary>Read-only ownership facts needed by <see cref="TileHlod"/>'s eligibility filter and world-space
    /// bucketing for slot <paramref name="slot"/>. Returns false when the slot is not a live DB slot.</summary>
    internal static bool DbHlodFacts(int slot, out int part, out int recipe, out byte cls, out bool lit, out int bone,
                                     out float feat0, out byte wash, out byte decal, out bool a2c, out bool noCull,
                                     out float cos, out float sin, out int slotsMask, out ParamRow param, out Box worldBox)
    {
        if (!DbSlot(slot))
        {
            part = -1; recipe = -1; cls = 0; lit = false; bone = -1; feat0 = 0f;
            wash = 0; decal = 0; a2c = false; noCull = false; cos = 1f; sin = 0f;
            slotsMask = 0; param = default; worldBox = default;
            return false;
        }
        part = _oDbPart[slot];
        recipe = _oDbRecipe[slot];
        cls = _oCls[slot];
        lit = _oLit[slot];
        bone = _oBone[slot];
        feat0 = MemoryMarshal.Cast<float, Vector4>(_oFeat.AsSpan())[slot].X;
        wash = _oWash[slot];
        decal = _oDecal[slot];
        a2c = _oA2c[slot];
        noCull = _oNoCull[slot];
        cos = _oCos[slot];
        sin = _oSin[slot];
        slotsMask = _oSlots[slot];
        param = _oParam[slot];
        worldBox = _oBox[slot];
        return true;
    }

    /// <summary>Intrusive doubly-linked list from recipe index to seated ownership slots so
    /// <see cref="DbReclassified(ReadOnlySpan{int})"/> updates only affected slots instead of scanning all owned parts.</summary>
    private sealed class RecipeSlotListState
    {
        public readonly int[] Head = Minus1(new int[DrawRecipe.Max]);
        public readonly int[] Recipe = Minus1(new int[MaxOwned]);
        public readonly int[] Prev = Minus1(new int[MaxOwned]);
        public readonly int[] Next = Minus1(new int[MaxOwned]);
    }
    private static readonly RecipeSlotListState _recSlots = new();

    private static void UnlinkSlotRecipe(int slot)
    {
        RecipeSlotListState rs = _recSlots;
        int r = rs.Recipe[slot];
        if (r < 0) return;
        int prev = rs.Prev[slot], next = rs.Next[slot];
        if (prev >= 0) rs.Next[prev] = next;
        else rs.Head[r] = next;
        if (next >= 0) rs.Prev[next] = prev;
        rs.Recipe[slot] = -1;
        rs.Prev[slot] = -1;
        rs.Next[slot] = -1;
    }

    private static void LinkSlotRecipe(int slot, int recipe)
    {
        RecipeSlotListState rs = _recSlots;
        if (rs.Recipe[slot] == recipe) return;
        UnlinkSlotRecipe(slot);
        if ((uint)recipe >= (uint)DrawRecipe.Max) return;
        int head = rs.Head[recipe];
        rs.Recipe[slot] = recipe;
        rs.Prev[slot] = -1;
        rs.Next[slot] = head;
        if (head >= 0) rs.Prev[head] = slot;
        rs.Head[recipe] = slot;
    }

    /// <summary>Separates static slot-membership/box edges (requiring <see cref="AreaGrid"/> rebuild), mover
    /// seat/release edges (refreshing only <see cref="_dynList"/> and order ranks), and class-only reclassifications
    /// (refreshing only radix order and visible-set class ranges).</summary>
    private sealed class GridOrderState
    {
        public long Enclosed;
        public int GridGen = 1;
        public int OrderGridGen;
        public int DynGen = 1;
        public int OrderDynGen;
        public int VisOrderGen;
        public int VisOrderSeen;
        public int VisDynGen;
        public int VisDynSeen;
    }
    private static readonly GridOrderState _gridOrder = new();

    private static int[] Minus1(int[] a) { Array.Fill(a, -1); return a; }

    /// <summary>Is slot <paramref name="i"/> the database's?</summary>
    internal static bool DbSlot(int i) => (uint)i < (uint)_oDbPart.Length && _oDbPart[i] >= 0;

    /// <summary>Does this DB slot's object ship <c>.lod</c> alternates? Its levels are then the content's own, and
    /// <see cref="MeshLod"/>'s generated runs stay off it in colour and shadow alike, or the two thin it twice.</summary>
    internal static bool DbAuthoredLod(int i)
    {
        if (!DbSlot(i)) return false;
        DbId o = SceneDb.PartObj[_oDbPart[i]];
        return SceneDb.Objects.Valid(o) && SceneDb.ObjSeamLodModel1[o.Index] != null;
    }

    /// <summary>Triangles past which a tile part that is not itself a flat sheet keeps its generated levels beside a
    /// ground sheet: the ground a road lies on measured 50 to 300 triangles in the tilesets surveyed, and a tree or a
    /// building standing in the same tile is far past it and is no surface a sheet lies on.</summary>
    internal const int DecalGroundMaxTris = 512;

    /// <summary>Is this DB slot ground a tileset's road or splotch sheet may lie on? A part of a tile whose model
    /// carries a ground sheet (<see cref="DrawRecipe.CarriesGroundSheet"/>), flat itself or small enough to be the
    /// ground (<see cref="DecalGroundMaxTris"/>). Such a part draws its authored triangles at every distance and joins
    /// no <see cref="TileHlod"/> proxy: a simplified run lifts the ground centimetres over a sheet authored 1 cm above
    /// it (35 mm at level 1 and 68 mm at level 2 on a measured road tile), and the buried sheet reads as holes in the
    /// road that open as the camera pulls back. Asked of the model, not of the slots seated so far, so a ground part
    /// staged before its sheet answers the same.</summary>
    internal static bool DbDecalGround(int i)
    {
        if (!DbSlot(i)) return false;
        int part = _oDbPart[i], recipe = _oDbRecipe[i];
        DbId o = SceneDb.PartObj[part];
        if (recipe < 0 || !SceneDb.Objects.Valid(o) || (SceneDb.ObjFlags[o.Index] & ObjFlag.Tile) == 0) return false;
        Mdl.ModelDef? model = SceneDb.PartModel[part] ?? SceneDb.ObjModel[o.Index];
        if (model == null || !DrawRecipe.CarriesGroundSheet(model)) return false;
        if ((DrawRecipe.Flags(recipe) & RecipeFlag.Wash) != 0) return true;
        Mdl.MeshDef? mesh = DrawRecipe.Mesh(recipe);
        return mesh == null || mesh.Indices.Length / 3 <= DecalGroundMaxTris;
    }

    /// <summary>Does this DB slot draw its base run at every distance in the colour passes? A model that ships its own
    /// <c>.lod</c> (<see cref="DbAuthoredLod"/>), or ground a decal sheet lies on (<see cref="DbDecalGround"/>).</summary>
    internal static bool DbBaseRunOnly(int i) => DbAuthoredLod(i) || DbDecalGround(i);

    /// <summary>May the lightmap bake take this DB slot? Lit, still geometry of a Static object (a tile or a
    /// Static placeable) and nothing else -- a baked mover would keep the light of wherever it stood when it
    /// enrolled, and a charted copy of a dangly, skinned or animmesh range is its vertices frozen at the offer.</summary>
    internal static bool DbBakeable(int i)
    {
        if (!DbSlot(i) || !_oLit[i] || TileHlod.IsProxySlot(i)) return false;
        if (_oDbRecipe[i] < 0 || (DrawRecipe.Flags(_oDbRecipe[i]) & (RecipeFlag.Dangly | RecipeFlag.Skinned | RecipeFlag.AnimMesh)) != 0) return false;
        DbId o = SceneDb.PartObj[_oDbPart[i]];
        return SceneDb.Objects.Valid(o) && (SceneDb.ObjFlags[o.Index] & (ObjFlag.Static | ObjFlag.Sky)) == ObjFlag.Static;
    }

    /// <summary>Is this part a ground decal, folded into the surface under it (<see cref="DecalLayer"/>)? A lit
    /// sheet facing up whose <c>transparencyhint</c> would blend it (<see cref="RecipeFlag.HintBlended"/>), on a static object, with no self-illumination, env map, weather opt-out,
    /// vertex-moving content stage, nothing posed or morphed. Never an alpha-tested cover: it hides its ground, normal and material too. A content stage's
    /// decal folds what its own body made (<see cref="ContentPrograms.WritesDecal"/>), so one that alters coverage or alpha and has no such writer is refused.</summary>
    internal static bool DbDecal(int recipe, RecipeFlag rf, ObjFlag of, bool env)
    {
        ParamRow p = DrawRecipe.Params(recipe);
        return DbDecal(recipe, rf, of, env, p.SlotFlags, p.Footprints);
    }

    /// <inheritdoc cref="DbDecal(int, RecipeFlag, ObjFlag, bool)"/>
    internal static bool DbDecal(int recipe, RecipeFlag rf, ObjFlag of, bool env, int slotFlags, FootprintMode footprints = FootprintMode.Auto)
        => (slotFlags & WeatherOptOutBits) == 0 && footprints == FootprintMode.Auto && (rf & RecipeFlag.HintBlended) != 0
           && (rf & (RecipeFlag.Lit | RecipeFlag.FacesUp | RecipeFlag.Wash)) == (RecipeFlag.Lit | RecipeFlag.FacesUp | RecipeFlag.Wash)
           && (rf & (RecipeFlag.Dangly | RecipeFlag.Skinned | RecipeFlag.AnimMesh | RecipeFlag.Fades)) == 0
           && (of & (ObjFlag.Static | ObjFlag.Sky)) == ObjFlag.Static
           && DrawRecipe.Src(recipe) == DrawRecipe.BlendSrcAlpha && DrawRecipe.Dst(recipe) == DrawRecipe.BlendInvSrcAlpha
           && (DrawRecipe.Slots(recipe) & IllumBit) == 0 && !env
           && !ContentPrograms.MayMove(DrawRecipe.Feat(recipe))
           && (!ContentPrograms.MayAlterAlpha(DrawRecipe.Feat(recipe)) || ContentPrograms.WritesDecal(DrawRecipe.Feat(recipe)));

    /// <summary>Does this part draw as a wash: a see-through sheet laid over a surface (<see cref="RecipeFlag.Wash"/>) on a
    /// static object, pulled toward the eye (<see cref="WorldDepth.Pull"/>) so it cannot z-fight the surface it lies on? Never opaque -- the opaque
    /// class keeps its prepass depth exactly -- nor additive, which writes no depth to fight over; nor a coverage or
    /// env-mapped material (whose alpha is not a sheet's edge) or a posed mesh. A GUI panel's objects are not static.</summary>
    internal static bool DbWash(int recipe, RecipeFlag rf, ObjFlag of, bool env)
        => (rf & RecipeFlag.Wash) != 0 && DrawRecipe.Cls(recipe) is (int)AlloyClass.Cutout or (int)AlloyClass.Blended
           && (rf & (RecipeFlag.Dangly | RecipeFlag.Skinned | RecipeFlag.AnimMesh | RecipeFlag.Coverage)) == 0
           && !env && (of & (ObjFlag.Static | ObjFlag.Sky)) == ObjFlag.Static;

    /// <summary>The class a slot draws in (<see cref="AlloyClasses.SlotClass"/>): blended for a ground decal, a wash
    /// with <see cref="RecipeFlag.HintBlended"/>, or a graded cutout wash (vanilla's blend plus 0.2 test,
    /// <c>Scene::RenderSinglePass</c> @0x56e5f0); otherwise the recipe's class.</summary>
    internal static byte DbClass(int recipe, bool wash, bool decal)
        => AlloyClasses.SlotClass(DrawRecipe.Cls(recipe), (DrawRecipe.Flags(recipe) & RecipeFlag.HintBlended) != 0,
                                  DrawRecipe.Graded(recipe), wash, decal);

    /// <summary>The <c>_oWash</c> value: 0 not a wash; <see cref="WashWhole"/>; or <see cref="WashSplit"/>, a blending
    /// wash that is not a decal.</summary>
    internal static byte DbWashMode(bool wash, byte cls, bool decal)
        => !wash ? (byte)0 : cls == (byte)AlloyClass.Blended && !decal ? WashSplit : WashWhole;

    /// <summary><see cref="DbWashMode"/>'s values: a wash drawn in one piece, or one whose fully covered interior
    /// draws solid with the cutouts and whose graded rest blends.</summary>
    internal const byte WashWhole = 1, WashSplit = 2;

    /// <summary>Not a wash: a blended body (<see cref="BodySplits"/>), split like <see cref="WashSplit"/> -- solid
    /// interior, blended rest -- but kept at its depth and under its test.</summary>
    internal const byte WashBody = 3;

    /// <summary>Not a wash: a stock-shader, bare-matte soft-alpha blended body (tree crowns, bushes) whose OIT
    /// accumulation writes weighted material inputs per layer and lights the average surface once per pixel
    /// (<c>light.oitfoliage</c>); its solid interior (&gt;= 0.99) splits like <see cref="WashBody"/>.</summary>
    internal const byte WashFoliage = 4;

    /// <summary>Is an <c>_oWash</c> value a wash, pulled toward the eye and maybe drawn without the depth test?</summary>
    internal static bool WashPulls(byte wash) => wash is WashWhole or WashSplit;

    /// <summary>Does an <c>_oWash</c> value draw its fully covered texels solid ahead of a blended rest?</summary>
    internal static bool WashSplits(byte wash) => wash is WashSplit or WashBody or WashFoliage;

    /// <summary>Slot-mask bits that keep a soft-alpha blended body on the forward <c>LitBlended</c> path instead of
    /// <see cref="WashFoliage"/>: spec, rough, height, illum, env, AO, no-shadow, and rain-wetness opt-out. Normal
    /// maps (<c>1 &lt;&lt; 0</c>) stay eligible.</summary>
    private const int FoliageDisallowBits = (1 << 1) | (1 << 2) | (1 << 3) | IllumBit | (1 << 6) | AoBit | NoShadowBit | NoWetBit;

    /// <summary>May a split blended body accumulate material inputs in OIT and light once per pixel? Stock-shader,
    /// lit, textured, non-PLT, non-env, non-emissive, bare-matte soft-alpha bodies with matching ambient/diffuse and
    /// standard SrcAlpha/OneMinusSrcAlpha blending.</summary>
    internal static bool FoliageOitEligible(bool lit, bool hasTex, bool plt, bool softAlpha, bool env, int feat,
                                            int src, int dst, int slots, in ParamRow p,
                                            in Vector3 amb, in Vector3 dif, in Vector3 emi)
        => lit && hasTex && !plt && softAlpha && !env
           && !ShaderFeatures.IsContent(feat)
           && src == DrawRecipe.BlendSrcAlpha && dst == DrawRecipe.BlendInvSrcAlpha
           && ((slots | p.SlotFlags) & FoliageDisallowBits) == 0
           && p.Specularity <= 0f && p.Roughness <= 0f && p.Metallicness <= 0f && p.CustomDeclared <= 0f
           && p.Ext.Ext0.X < 0f && p.Ext.Ext0.Y < 0f && p.Ext.Ext0.Z <= 0f
           && p.Ext.Ext1.X <= 0f && p.Ext.Ext1.Y <= 0f && p.Ext.Ext1.Z <= 0f
           && !p.Orm
           && emi == Vector3.Zero
           && Vector3.DistanceSquared(amb, dif) <= 1e-4f;

    /// <summary>Does a blended body that is no wash or decal draw its fully covered texels solid, deferred-lit and writing
    /// depth? A palette part wearing a graded colour does, and so does a texture whose own alpha blends it (vanilla's
    /// <c>HasAlpha</c>): only its edges pay the blend. Never an env-mapped one, whose alpha is reflectivity, nor a
    /// soft texture under a content stage that alters coverage or alpha.</summary>
    internal static bool BodySplits(bool plt, bool softAlpha, bool env, bool altersAlpha) => !env && (plt || softAlpha && !altersAlpha);

    /// <summary>Does the depth prepass lay a split's solid interior, so its G-buffer draw shades each pixel once where
    /// leaves or snowdrifts overlap? Any blended split whose shader leaves alpha untouched does (plain or settled
    /// content pair without own alpha/depth); a pulled wash, an alpha-altering content pair, and a batch drawn in
    /// another class (a slot reclassified mid-frame keeps its wash for that frame) do not.</summary>
    internal static bool BodyPrepasses(byte cls, byte wash, bool altersAlpha, int src, int dst, bool twin = false)
        => cls == (byte)AlloyClass.Blended && !altersAlpha && !WashPulls(wash)
           && Issue.SplitsSolid(wash, twin, decal: false, src, dst);

    /// <summary>The <c>_oWash</c> a slot takes: <see cref="DbWashMode"/>'s, <see cref="WashFoliage"/> for
    /// deferred-OIT-eligible matte soft-alpha bodies, or <see cref="WashBody"/> where <see cref="BodySplits"/> says so.</summary>
    private static byte DbWashOf(int part, int recipe, bool washes, byte cls, bool decal)
    {
        byte w = DbWashMode(washes, cls, decal);
        if (w != 0 || decal || cls != (byte)AlloyClass.Blended) return w;
        TexId diffuse = DbTexOf(part, recipe, 0);
        bool plt = TexRegistry.KindOf(diffuse) == TexKind.Plt;
        RecipeFlag rf = DrawRecipe.Flags(recipe);
        bool soft = (rf & RecipeFlag.SoftAlpha) != 0;
        bool env = DbEnvMapped(part, diffuse);
        int feat = DrawRecipe.Feat(recipe);
        if (!BodySplits(plt, soft, env, ContentPrograms.MayAlterAlpha(feat))) return w;
        ParamRow p = DrawRecipe.Params(recipe);
        Vector4 a4 = DrawRecipe.Ambient(recipe), d4 = DrawRecipe.Diffuse(recipe);
        DbId po = SceneDb.PartObj[part];
        Vector3 emi = SceneDb.PartSelfIllum[part] + (SceneDb.Objects.Valid(po) ? Highlight.DrawEmissive(po.Index) : Vector3.Zero);
        return FoliageOitEligible((rf & RecipeFlag.Lit) != 0, !diffuse.IsNull, plt, soft, env, feat,
                                  DrawRecipe.Src(recipe), DrawRecipe.Dst(recipe), DrawRecipe.Slots(recipe),
                                  in p, new Vector3(a4.X, a4.Y, a4.Z), new Vector3(d4.X, d4.Y, d4.Z), in emi)
             ? WashFoliage : WashBody;
    }

    /// <summary>Derive the decal, class and wash routing for a DB part from its recipe and effective material flags.</summary>
    private static void DbRouteOf(int part, int recipe, RecipeFlag rf, ObjFlag of, bool lit, int slotFlags, FootprintMode footprints,
                                  out byte decal, out byte cls, out byte wash, out bool env)
    {
        env = DbEnvMapped(part, SceneDb.PartTex(part, recipe, 0));
        bool washes = DbWash(recipe, rf, of, env);
        // before the class: a decal slot draws blended
        decal = lit && DbDecal(recipe, rf, of, env, slotFlags, footprints) ? (byte)1 : (byte)0;
        cls = DbClsOf(part, recipe, washes, decal != 0);
        wash = DbWashOf(part, recipe, washes, cls, decal != 0);
    }

    /// <summary>Name a slot's wash in the log once its diffuse is measured -- before that its class is the
    /// conservative cutout guess, which is every tile's ground.</summary>
    private static void DbNoteWash(int recipe, RecipeFlag rf, ObjFlag of, bool lit, byte cls, byte decal, byte wash, bool env, int slotFlags, FootprintMode footprints)
    {
        if (decal == 0 && WashPulls(wash) && DrawRecipe.Measured(recipe))
            DecalLayer.NoteRefused(recipe, (AlloyClass)cls, DbDecalWhyNot(recipe, rf, of, lit, env, slotFlags, footprints));
    }

    /// <summary>The first term <see cref="DbDecal"/> refuses a flat see-through sheet on, for the log.</summary>
    private static string DbDecalWhyNot(int recipe, RecipeFlag rf, ObjFlag of, bool lit, bool env, int slotFlags, FootprintMode footprints)
        => (slotFlags & NoSnowBit) != 0 ? "snow cover disabled"
         : (slotFlags & NoWetBit) != 0 ? "rain wetness disabled"
         : footprints != FootprintMode.Auto ? "footprints override declared"
         : (rf & RecipeFlag.HintBlended) == 0 ? "no transparencyhint that would blend it"
         : (rf & RecipeFlag.FacesUp) == 0 ? "its normals do not face up"
         : (rf & RecipeFlag.Wash) == 0 ? "not a single sheet"
         : (rf & RecipeFlag.Fades) != 0 ? "tilefades"
         : !lit || (rf & RecipeFlag.Lit) == 0 ? "unlit"
         : (rf & (RecipeFlag.Dangly | RecipeFlag.Skinned | RecipeFlag.AnimMesh)) != 0 ? "posed or morphed"
         : (of & (ObjFlag.Static | ObjFlag.Sky)) != ObjFlag.Static ? "not a static object"
         : DrawRecipe.Src(recipe) != DrawRecipe.BlendSrcAlpha || DrawRecipe.Dst(recipe) != DrawRecipe.BlendInvSrcAlpha
             ? $"blend pair {DrawRecipe.Src(recipe)}/{DrawRecipe.Dst(recipe)}"
         : (DrawRecipe.Slots(recipe) & IllumBit) != 0 ? "self-illumination map"
         : env ? "env map"
         : ContentPrograms.MayMove(DrawRecipe.Feat(recipe)) ? "a content vertex half that may move it"
         : ContentPrograms.MayAlterAlpha(DrawRecipe.Feat(recipe)) && !ContentPrograms.WritesDecal(DrawRecipe.Feat(recipe))
             ? (ContentPrograms.Settled(DrawRecipe.Feat(recipe))
                 ? "a content fragment half that alters its alpha or coverage and the lit colour"
                 : "an unsettled content fragment half")
         : "?";

    /// <summary>The self-illumination map's mask bit (map slot 4, the stage's <c>CX_SLOT_ILLUM</c>).</summary>
    private const int IllumBit = 1 << 4;

    /// <summary>The sentinel a DB slot's <c>_oTri</c> carries: non-zero (so "vacated" still means vacated) and
    /// non-canonical (so an unbranched dereference faults rather than reads).</summary>
    private static IntPtr DbTri(int part) => (IntPtr)(-2L - part);

    /// <summary>Seat database part <paramref name="part"/> in an ownership slot and write its stable columns.
    /// Returns the slot, or -1 when the table is full (counted, logged once by the feed -- never a quiet drop).
    /// Idempotent: a part that already holds a slot keeps it, which is what makes the change-driven build's
    /// "update" path a column rewrite rather than a reseat.</summary>
    internal static int DbSeat(int part, int recipe)
    {
        int held = SceneDb.PartSlot[part];
        // R1-6: a part that already holds its slot with the same recipe has NOTHING stable to rewrite -- its
        // move is a per-frame field, which StageDbPart compares into place. Rewriting the columns (and
        // unstamping the record with them) on every move forced a full stable rebuild and a whole-record
        // resend per moving part per frame, which is exactly the delta scheme #242 exists to avoid.
        if (held >= 0 && _oDbPart[held] == part)
        {
            if (_oDbRecipe[held] != recipe)
            {
                DbInvalidatePltRecipe(_oDbRecipe[held]);
                DbInvalidatePltRecipe(recipe);
                // A recipe swap (e.g. rigged dangly -> stock dynamic) can drop RecipeFlag.Skinned before PoseSkinned
                // runs, stranding _oBone on a Fmt.Static draw; clear it and rebuild order/casters.
                int b = _oBone[held];
                if ((uint)b < (uint)_boneTop && _boneOwner[b] == held) FreeBoneSlot(b);
                _oBone[held] = -1;
                DbWriteColumns(held, part, recipe);
                DbSetGen++;
                DbId po = SceneDb.PartObj[part];
                bool world = !SceneDb.Objects.Valid(po) || (SceneDb.ObjFlags[po.Index] & ObjFlag.Static) != 0;
                if (world) _gridOrder.GridGen++; else _gridOrder.DynGen++;
                if (IsTileOrStaticObj(part)) StaticDbSetGen++;
                if (IsStaticTileObj(part) && !TileHlod.IsProxyPart(part)) StaticTileSetGen++;
                CasterGen++;
                CasterPass.ListChanged();
                if (world) CasterPass.ShadowInvalidate();
            }
            return held;
        }
        if (_ownLive >= MaxOwned) { _capacitySpill++; return -1; }
        // R1-3: DB mode has no enrolment, so nothing ever advances _freeAvail -- the engine path's floor is
        // raised by EnrollBegin, and none of those run here. Without this the free list is never drawn from,
        // _ownCount climbs past MaxOwned on the first busy area, and the table walks off its own arrays.
        // A DB slot is freed by one told edge and may be reused immediately: there is no cross-frame walk
        // whose floor it could violate.
        if (_freeAvail < _freeCount) _freeAvail = _freeCount;
        int i = AllocSlot();
        if (i >= MaxOwned) { _ownCount = MaxOwned; _capacitySpill++; return -1; }
        _ownLive++;
        _oBone[i] = -1; _oDpAt[i] = -1;
        _dBox[i] = default;
        UnstampRecord(i);
        SetCastOk(i, false);
        // CX-120: the tenancy stamp is minted HERE, for THIS slot, and is unique to this seating -- the one
        // thing every reader of it means by it ("the slot changed hands"). It used to be the generation
        // current at the seat, with DbOrder re-stamping every live slot afterwards; see DbOrder.
        _gate[i].EnrollGen = ++_enrollGen;
        DbInvalidatePltRecipe(recipe);
        DbWriteColumns(i, part, recipe);
        SceneDb.PartSlot[part] = i;
        _dbSeated++;
        DbSetChanged(_churn.Seat(i, part, out bool tileStatic));
        if (tileStatic) StaticDbSetGen++;
        return i;
    }

    /// <summary>A seated part's dynamic recipe mutated its material in place (<see cref="DrawRecipe.SetDynamicMaterial"/>):
    /// rewrite its seat columns, dirty its texture memo, and bump order and caster generations.</summary>
    internal static void DbRecipeChanged(int part)
    {
        int held = SceneDb.PartSlot[part];
        int recipe = SceneDb.PartRecipe[part];
        if (held < 0 || recipe < 0 || (uint)held >= (uint)_oDbPart.Length || _oDbPart[held] != part) return;
        DbInvalidatePltRecipe(recipe);
        DbWriteColumns(held, part, recipe);
        DbTexDirty(held);
        DbSetGen++;
        DbId po = SceneDb.PartObj[part];
        bool world = !SceneDb.Objects.Valid(po) || (SceneDb.ObjFlags[po.Index] & ObjFlag.Static) != 0;
        if (world) _gridOrder.GridGen++; else _gridOrder.DynGen++;
        if (IsTileOrStaticObj(part)) StaticDbSetGen++;
        if (IsStaticTileObj(part) && !TileHlod.IsProxyPart(part)) StaticTileSetGen++;
        CasterGen++;
        CasterPass.ListChanged();
        if (world) CasterPass.ShadowInvalidate();
    }

    /// <summary>Release the slot database part <paramref name="part"/> held, if any. The one destruction edge:
    /// the game destroyed the object (or its part range changed), so there is nothing to infer.</summary>
    internal static void DbRelease(int part)
    {
        int i = SceneDb.PartSlot[part];
        if (i < 0) return;
        SceneDb.PartSlot[part] = -1;
        if ((uint)i >= (uint)_oDbPart.Length || _oDbPart[i] != part) return;
        bool hadHlod = _dBox[i].Min.W != 0f;
        _oDbPart[i] = -1; _oDbRecipe[i] = -1;
        _dBox[i] = default;
        if (hadHlod) MarkSphereDirty(i);
        _contentSpill.Set(i, false);
        TileHlod.OnSlotReleased(i);
        FreeSlot(i);
        _dbReleased++;
        DbSetChanged(_churn.Release(i, part, out bool tileStatic));
        if (tileStatic) StaticDbSetGen++;
    }

    internal static int TexKeyOf(uint tex) => tex == 0 ? 0 : (int)((tex * 2654435761u >> 8) % (MaxMats - 1)) + 1;

    /// <summary>Everything about a draw that does not change while this part holds this slot.</summary>
    private static void DbWriteColumns(int i, int part, int recipe)
    {
        DbId obj = SceneDb.PartObj[part];
        int o = obj.Index;
        RecipeFlag rf = DrawRecipe.Flags(recipe);
        ObjFlag of = (uint)o < SceneDb.MaxObjects ? SceneDb.ObjFlags[o] : ObjFlag.None;
        _oDbPart[i] = part; _oDbRecipe[i] = recipe;
        _moverSlots.Set(i, (of & ObjFlag.Static) == 0);
        LinkSlotRecipe(i, recipe);
        SyncPltSlotTrack(i, part, recipe);
        _oEntry[i] = -1;
        _oTri[i] = DbTri(part);
        _oNode[i] = IntPtr.Zero;
        _oItem[i] = -1; _oPrim[i] = 0;
        // Every DB draw comes out of the one mesh arena, so there is no per-VDO VAO to name and no harvest
        // to wait for: the slot's VAO term is the arena's bit and the range is the part's.
        _oVao[i] = 0; _oLodBit[i] = DbArenaVaoBit;
        _oRotBits[i] = 0;
        // R1-18: the batch sort's texture digit. The recipe's diffuse TexId folded into the key space, so
        // parts sharing a texture sort contiguous exactly as the engine path's interned CAurTexture* did.
        uint tex0 = DrawRecipe.Tex(recipe, 0).Value;
        _oTexKey[i] = TexKeyOf(tex0);
        DbWriteTexRot(i, o, recipe, rf);
        // Every DB part is matrix-class: its world matrix is composed, never baked into its vertices. The
        // arena holds MODEL-space geometry (that is what makes one range serve every instance), which is
        // exactly the case `_oMx` names.
        _oMx[i] = true;
        _oLit[i] = (rf & RecipeFlag.Lit) != 0 && _lighting;
        if ((rf & RecipeFlag.Lit) != 0 && (of & (ObjFlag.Static | ObjFlag.Sky)) == ObjFlag.Static && !TileHlod.IsProxyPart(part))
            MeshArena.WantBake(DrawRecipe.Range(recipe));
        DbWriteObjectTerms(i, part, recipe);
        int slotFlags = _oParam[i].SlotFlags;
        FootprintMode footprints = _oParam[i].Footprints;
        DbRouteOf(part, recipe, rf, of, _oLit[i], slotFlags, footprints, out byte decal, out byte cls, out byte wash, out bool env);
        _oDecal[i] = decal;
        _oCls[i] = cls;
        _oA2c[i] = (rf & RecipeFlag.Coverage) != 0;
        _oSrc[i] = (byte)DrawRecipe.Src(recipe); _oDst[i] = (byte)DrawRecipe.Dst(recipe);
        _oWash[i] = wash;
        if (wash != 0) DbNoteWash(recipe, rf, of, _oLit[i], cls, decal, wash, env, slotFlags, footprints);
        _oNoCull[i] = (rf & RecipeFlag.TwoSided) != 0;
        _oBucket[i] = 0;
        // No gob pointer exists in DB mode; the questions it answered are columns.
        _oGob[i] = IntPtr.Zero;
        _oTileGob[i] = (of & ObjFlag.Tile) != 0;
        _oDangly[i] = (rf & RecipeFlag.Dangly) != 0;
        _oFadeTile[i] = IntPtr.Zero; _oTile[i] = IntPtr.Zero;
        Vector3 c = DrawRecipe.Centre(recipe);
        _oCx[i] = c.X; _oCy[i] = c.Y; _oCz[i] = c.Z;
        _oR[i] = DrawRecipe.Radius(recipe);
        // The WORLD box the area index files on, written here as well as at every stage: the index is built
        // from a slot-set edge and the stage that would fill it can be deferred (no geometry resident yet), so
        // a slot filed between the two would be indexed with a zero box -- i.e. unbounded, i.e. routed every
        // pass for the life of the area. Correct either way, needlessly expensive one way.
        DbWriteWorldBox(i, recipe, SceneDb.PartWorld[part]);
        _oBx[i] = c.X; _oBy[i] = c.Y; _oBz[i] = c.Z; _oBr[i] = _oR[i];
        _oSlots[i] = DrawRecipe.Slots(recipe) | (env ? EnvSlot : 0) | ((of & ObjFlag.Border) != 0 ? BorderBit : 0);
        if (env) _dbEnv++;
        UnstampRecord(i);
    }

    /// <summary>What a draw reads of its object's own material values: the record's parameters and the content row.</summary>
    private static void DbWriteObjectTerms(int i, int part, int recipe, bool allowAlloc = true)
    {
        int fo = i * 4;
        _oParam[i] = DrawRecipe.Params(recipe);
        // CX-117: Gob::SetMaterialParam's per-OBJECT overrides, over the recipe's shared floats. Gated on the
        // table being non-empty, so a scene that never calls it pays one bool.
        if (Seam.MaterialParams.Any) Seam.MaterialParams.Apply(SceneDb.PartObj[part], ref _oParam[i]);
        _footprintSlots.Set(i, _oParam[i].Footprints != FootprintMode.Auto);
        for (int k = 0; k < 4; k++) _oFeat[fo + k] = DrawRecipe.FeatF(recipe, k);
        // CX-303: ...and an object carrying SetMaterialShaderUniform values reads them from a side-table row of its own
        bool spilled = false;
        if (ShaderFeatures.IsContent((int)_oFeat[fo]))
            _oFeat[fo + 2] = DrawRecipe.ContentRowFor(recipe, SceneDb.PartObj[part], out spilled, allowAlloc);
        _contentSpill.Set(i, spilled);
    }

    /// <summary>A seated part's object changed its material values: the part keeps its slot, so these terms are asked
    /// again, and the record is rebuilt only when an answer moved. A replay frees the object's row, and a part left
    /// on it reads whatever row takes its place.</summary>
    internal static void DbObjectValuesChanged(int i, bool allowAlloc = true)
    {
        int fo = i * 4, part = _oDbPart[i], recipe = _oDbRecipe[i];
        ParamRow wasParam = _oParam[i];
        float wasRow = _oFeat[fo + 2];
        DbWriteObjectTerms(i, part, recipe, allowAlloc);
        bool routeMoved = false;
        if (((wasParam.SlotFlags ^ _oParam[i].SlotFlags) & WeatherOptOutBits) != 0
            || wasParam.Footprints != _oParam[i].Footprints)
        {
            RecipeFlag rf = DrawRecipe.Flags(recipe);
            int o = SceneDb.PartObj[part].Index;
            ObjFlag of = (uint)o < (uint)SceneDb.ObjFlags.Length ? SceneDb.ObjFlags[o] : ObjFlag.None;
            int slotFlags = _oParam[i].SlotFlags;
            FootprintMode footprints = _oParam[i].Footprints;
            DbRouteOf(part, recipe, rf, of, _oLit[i], slotFlags, footprints, out byte decal, out byte cls, out byte wash, out bool env);
            if (_oDecal[i] != decal || _oCls[i] != cls || _oWash[i] != wash)
            {
                bool castMoved = _oCls[i] != cls || _oDecal[i] != decal;
                _oDecal[i] = decal; _oCls[i] = cls; _oWash[i] = wash;
                if (wash != 0) DbNoteWash(recipe, rf, of, _oLit[i], cls, decal, wash, env, slotFlags, footprints);
                if (castMoved) { DbSyncCastOk(i); CasterGen++; CasterPass.ListChanged(); }
                if (!IsMover(i)) InvalidateStaticOrder();
                DbSetGen++;
                routeMoved = true;
            }
        }
        if (routeMoved || wasRow != _oFeat[fo + 2]
            || !MemoryMarshal.AsBytes(new ReadOnlySpan<ParamRow>(in wasParam)).SequenceEqual(MemoryMarshal.AsBytes(new ReadOnlySpan<ParamRow>(in _oParam[i]))))
            UnstampRecord(i);
    }

    /// <summary>Re-resolve content rows for seated DB parts that spilled when <see cref="ContentTable"/> was full.</summary>
    internal static void DbRetrySpilledContent()
    {
        if (_contentSpill.Count == 0) return;
        long serial = ContentTable.FreeSerial;
        if (serial == _contentSpill.LastFreeSerial && !ContentTable.HasRoom) return;
        bool moved = false;
        for (int k = _contentSpill.Count - 1; k >= 0; k--)
        {
            int slot = _contentSpill.Slots[k];
            if (!DbSlot(slot)) { _contentSpill.Set(slot, false); continue; }
            float wasRow = MemoryMarshal.Cast<float, Vector4>(_oFeat.AsSpan())[slot].Z;
            DbObjectValuesChanged(slot, allowAlloc: ContentTable.HasRoom);
            if (wasRow != MemoryMarshal.Cast<float, Vector4>(_oFeat.AsSpan())[slot].Z)
            {
                moved = true;
                DbStage(slot);
            }
        }
        if (!moved && !ContentTable.HasRoom) _contentSpill.LastFreeSerial = serial;
    }

    /// <summary>The slot's tile TEXTURE rotation, as the record's <c>rot.xy</c>: <c>orient * 90</c> degrees on
    /// a mesh whose <c>rotatetexture</c> is set or whose material is bumpy-shiny (one
    /// <see cref="RecipeFlag.RotateTexture"/> covers both). Per PLACEMENT, so it comes off
    /// <see cref="SceneDb.ObjTexRotate"/>, not the recipe -- identity defeats tile anti-repetition.</summary>
    private static void DbWriteTexRot(int i, int o, int recipe, RecipeFlag rf)
    {
        int qt = (rf & RecipeFlag.RotateTexture) != 0 && (uint)o < SceneDb.MaxObjects
               ? SceneDb.ObjTexRotate[o] & 3 : 0;
        if (qt == 0) { _oCos[i] = DrawRecipe.Cos; _oSin[i] = DrawRecipe.Sin; return; }
        _oCos[i] = TexRotCos[qt]; _oSin[i] = TexRotSin[qt];
    }

    /// <summary>(cos, sin) of 0/90/180/270 degrees, exact rather than <c>MathF</c>'s, which leaves 1e-7 in the
    /// zero terms and skews a rotated tile's UVs by a texel at grazing angles.
    /// <para>Sign convention, verified: the engine's <c>aurMatrixStack::Rotate((0,0,1), angle)</c> @0x5dafe0
    /// gives GL columns <c>(c, s)</c> and <c>(-s, c)</c>, so the pair is unnegated and unswapped.</para></summary>
    private static readonly float[] TexRotCos = [1f, 0f, -1f, 0f];
    /// <inheritdoc cref="TexRotCos"/>
    private static readonly float[] TexRotSin = [0f, 1f, 0f, -1f];

    /// <summary>The <c>(cos, sin)</c> <paramref name="quarterTurns"/> puts in a record, for the self-check
    /// that ties the table to the engine's <c>orient * 90</c> degrees.</summary>
    internal static (float Cos, float Sin) DbTexRot(int quarterTurns)
        => (TexRotCos[quarterTurns & 3], TexRotSin[quarterTurns & 3]);

    /// <summary><c>_oLodBit</c>'s DB value: this slot draws out of the mesh arena. Above
    /// <see cref="ChartVaoBit"/> so it cannot collide with either engine-mode arena bit.</summary>
    internal const int DbArenaVaoBit = 1 << 22;

    /// <summary>The slot's class: <see cref="DbClass"/>'s, but an env-mapped instance takes <see cref="AlloyClasses.EnvClass"/>, and an
    /// opaque PLT with no env map cuts, or blends where it wears a graded colour (<see cref="PltClass"/>). <c>Material::GetIsOpaque</c>
    /// @0x4c6190 answers opaque for an env-mapped gob unasked; else it asks <c>HasAlpha</c>, which every PLT answers yes
    /// (alpha mean 0.5), so the palette alpha is coverage -- palette row 61 is alpha 0 throughout, the "ragged cloak" colour.</summary>
    private static byte DbClsOf(int part, int recipe, bool wash, bool decal)
    {
        byte cls = DbClass(recipe, wash, decal);
        if (!wash && !decal)
            cls = AlloyClasses.EnvClass(cls, (DrawRecipe.Flags(recipe) & RecipeFlag.SoftAlpha) != 0, SceneDb.PartEnvMapped(part));
        if (cls != (byte)AlloyClass.Opaque) return cls;
        TexId diffuse = DbTexOf(part, recipe, 0);
        // ponytail: the shadow keeps the solid silhouette -- the caster cut samples the pair texture, whose alpha
        // is 1; resolve the palette in cx_castmaskcut if a ragged cloak's shadow ever matters.
        bool plt = TexRegistry.KindOf(diffuse) == TexKind.Plt;
        return PltClass(cls, plt, plt && DbEnvMapped(part, diffuse), plt && DbPltGraded(part, diffuse));
    }

    /// <summary>An opaque recipe's class once its diffuse is known. A PLT with no env map takes its alpha from the
    /// palette, so it cuts at 0.2 as bucket 3 does, and blends where a row it wears is graded
    /// (<see cref="PltPalettes.GradedRows"/>): vanilla blends that part, and a cutout drew its 0.2..1 shades solid.</summary>
    internal static byte PltClass(byte cls, bool plt, bool envMapped, bool graded)
        => cls != (byte)AlloyClass.Opaque || !plt || envMapped ? cls
           : graded ? (byte)AlloyClass.Blended : (byte)AlloyClass.Cutout;

    /// <summary>Does a layer the PLT uses resolve, on this part, to a graded row? Its own rows where it has them,
    /// else its object's.</summary>
    private static bool DbPltGraded(int part, TexId diffuse)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return false;
        bool own = SceneDb.PartPltOwn[part];
        DbId obj = SceneDb.PartObj[part];
        if (!own && !SceneDb.Objects.Valid(obj)) return false;
        ReadOnlySpan<ushort> rows = own
            ? SceneDb.PartPltRow.AsSpan(part * SceneDb.PltLayers, SceneDb.PltLayers)
            : SceneDb.ObjPltRow.AsSpan(obj.Index * SceneDb.PltLayers, SceneDb.PltLayers);
        return WearsGraded(TexRegistry.PltLayersOf(diffuse), rows, PltPalettes.GradedRows);
    }

    /// <summary>Does any layer in <paramref name="layers"/> name a graded row? A mask of 0 is a PLT not decoded yet,
    /// asked across every layer so a graded colour never draws solid while it loads.</summary>
    internal static bool WearsGraded(int layers, ReadOnlySpan<ushort> rows, ReadOnlySpan<bool> graded)
    {
        if (layers == 0) layers = (1 << rows.Length) - 1;
        for (int l = 0; l < rows.Length; l++)
            if ((layers & (1 << l)) != 0 && rows[l] < graded.Length && graded[rows[l]]) return true;
        return false;
    }

    /// <summary>A recipe's CLASS moves once its diffuse lands (<see cref="DrawRecipe.Reclassify"/>), so every
    /// slot drawing it is told: the class columns are written at the seat and read by the route every pass, so
    /// a part interned before its texture arrived would otherwise keep the conservative cutout guess for ever.
    /// <para>Whole-table walk for global edges (palette/content settle, override refresh); normal texture
    /// arrivals use <see cref="DbReclassified(ReadOnlySpan{int})"/> to visit only affected slots.</para></summary>
    internal static void DbReclassified()
    {
        int moved = 0;
        bool castListDirty = false;
        for (int i = 0; i < _ownCount; i++)
            if (DbReclassifySlot(i, ref castListDirty)) moved++;
        _dbReclassSlots += moved;
        if (moved > 0) DbSetGen++;   // order-only rebuild: slot membership and world boxes did not move
        if (castListDirty) { CasterGen++; CasterPass.ListChanged(); }
    }

    /// <summary>Targeted <see cref="DbReclassified()"/> for normal texture streaming: visits only the ownership
    /// slots bound to <paramref name="recipes"/> instead of scanning the full ownership table.</summary>
    internal static void DbReclassified(ReadOnlySpan<int> recipes)
    {
        int moved = 0;
        bool castListDirty = false;
        RecipeSlotListState rs = _recSlots;
        for (int k = 0; k < recipes.Length; k++)
        {
            int r = recipes[k];
            if ((uint)r >= (uint)DrawRecipe.Max) continue;
            for (int i = rs.Head[r]; i >= 0; i = rs.Next[i])
                if (DbReclassifySlot(i, ref castListDirty)) moved++;
        }
        _dbReclassSlots += moved;
        if (moved > 0) DbSetGen++;   // order-only rebuild: slot membership and world boxes did not move
        if (castListDirty) { CasterGen++; CasterPass.ListChanged(); }
    }

    /// <summary>Recipe <paramref name="r"/> was given textures it had been refused (<see cref="DrawRecipe.AwaitsTexture"/>):
    /// the parts seated on it, and no other, resolve theirs again in this frame's fold.</summary>
    internal static void DbTexturesGiven(int r)
    {
        RecipeSlotListState rs = _recSlots;
        for (int i = rs.Head[r]; i >= 0; i = rs.Next[i]) SceneDb.TouchPart(_oDbPart[i], Dirty.Texture);
    }

    /// <summary>...and <paramref name="diffuse"/> among them: those parts sort by it, and the shadows cut by its alpha are
    /// baked again, now if it is here already and else when it lands.</summary>
    internal static void DbDiffuseGiven(int r, TexId diffuse)
    {
        RecipeSlotListState rs = _recSlots;
        if (rs.Head[r] < 0) return;
        for (int i = rs.Head[r]; i >= 0; i = rs.Next[i]) _oTexKey[i] = TexKeyOf(diffuse.Value);
        DbSetGen++;
        if (TexRegistry.Resident(diffuse)) CasterPass.NotifyStreamMask(diffuse);
        else TexRegistry.WatchStreamMask(diffuse, anyArrival: true);
    }

    /// <summary>Targeted <see cref="DbReclassified()"/> for PLT palette/colour writes: visits only seated slots
    /// whose diffuse texture is <see cref="TexKind.Plt"/> or unresolved <see cref="TexKind.Auto"/>.</summary>
    internal static void DbReclassifiedPlt()
    {
        if (_pltSlots.Count == 0) return;
        int moved = 0;
        bool castListDirty = false;
        for (int k = _pltSlots.Count - 1; k >= 0; k--)
        {
            int i = _pltSlots.Slots[k];
            if (_oDbPart[i] < 0 || _oDbRecipe[i] < 0) { _pltSlots.Set(i, false); continue; }
            if (DbReclassifySlot(i, ref castListDirty)) moved++;
        }
        _dbReclassSlots += moved;
        if (moved > 0) DbSetGen++;   // order-only rebuild: slot membership and world boxes did not move
        if (castListDirty) { CasterGen++; CasterPass.ListChanged(); }
    }

    private static void SyncPltSlotTrack(int slot, int part, int recipe)
    {
        TexId diffuse = DbTexOf(part, recipe, 0);
        bool track = !diffuse.IsNull && TexRegistry.KindOf(diffuse) != TexKind.Plain;
        _pltSlots.Set(slot, track);
    }

    private static bool DbReclassifySlot(int i, ref bool castListDirty)
    {
        int recipe = _oDbRecipe[i];
        if (_oDbPart[i] < 0 || recipe < 0) return false;
        SyncPltSlotTrack(i, _oDbPart[i], recipe);
        RecipeFlag rf = DrawRecipe.Flags(recipe);
        int o = SceneDb.PartObj[_oDbPart[i]].Index;
        ObjFlag of = (uint)o < (uint)SceneDb.ObjFlags.Length ? SceneDb.ObjFlags[o] : ObjFlag.None;
        // ...and the two routes the class decides: a wash (see-through and flat) and a ground decal (blended)
        bool lit = (rf & RecipeFlag.Lit) != 0 && _lighting;
        int slotFlags = _oParam[i].SlotFlags;
        FootprintMode footprints = _oParam[i].Footprints;
        DbRouteOf(_oDbPart[i], recipe, rf, of, lit, slotFlags, footprints, out byte decal, out byte cls, out byte wash, out bool env);
        // ...and the texture rotation with it: the bumpy-shiny half of RecipeFlag.RotateTexture latches
        // when the diffuse's .txi lands, which is after the slot took its columns.
        float wasCos = _oCos[i], wasSin = _oSin[i];
        DbWriteTexRot(i, o, recipe, rf);
        // ...and the .txi's blend pair and fullbright flag, which an offer that waited reads late.
        bool a2c = (rf & RecipeFlag.Coverage) != 0;
        if (wash != 0) DbNoteWash(recipe, rf, of, lit, cls, decal, wash, env, slotFlags, footprints);
        if (_oCls[i] == cls && _oDecal[i] == decal && _oWash[i] == wash && _oCos[i] == wasCos && _oSin[i] == wasSin
            && _oDst[i] == DrawRecipe.Dst(recipe) && _oLit[i] == lit && _oA2c[i] == a2c)
        {
            if (ShaderFeatures.IsContent(DrawRecipe.Feat(recipe)))
            {
                bool wasOk = _castOk[i];
                DbSyncCastOk(i);
                int wantContent = CasterContentFeature(i, _oCls[i] == (byte)AlloyClass.Blended);
                if (_castOk[i] != wasOk || (_castOk[i] && CasterPass.SlotContent(i) != wantContent))
                    castListDirty = true;
            }
            return false;
        }
        byte oldCls = _oCls[i];
        byte oldDecal = _oDecal[i];
        bool oldA2c = _oA2c[i];
        bool oldLit = _oLit[i];
        bool isContent = ShaderFeatures.IsContent(DrawRecipe.Feat(recipe));
        bool casterFactsMoved = oldCls != cls || oldDecal != decal || oldA2c != a2c || oldLit != lit || isContent;
        bool oldCastOk = _castOk[i], oldCastFaded = _castFaded[i];
        bool oldCover = oldCls == (byte)AlloyClass.Cutout && oldA2c;
        bool newCover = cls == (byte)AlloyClass.Cutout && a2c;
        bool oldBlended = oldCls == (byte)AlloyClass.Blended;
        bool newBlended = cls == (byte)AlloyClass.Blended;
        _oCls[i] = cls; _oLit[i] = lit; _oA2c[i] = a2c; _oDecal[i] = decal; _oWash[i] = wash;
        if (!IsMover(i)) InvalidateStaticOrder();
        _oSrc[i] = (byte)DrawRecipe.Src(recipe); _oDst[i] = (byte)DrawRecipe.Dst(recipe);
        if (casterFactsMoved)
        {
            DbSyncCastOk(i);
            int wantContent = isContent ? CasterContentFeature(i, _oCls[i] == (byte)AlloyClass.Blended) : 0;
            if (_castOk[i] != oldCastOk || _castFaded[i] != oldCastFaded
                || oldCover != newCover || oldBlended != newBlended
                || (_castOk[i] && CasterPass.SlotContent(i) != wantContent))
                castListDirty = true;
        }
        // The slot moves between passes, so its staged record and batch row are both stale.
        UnstampRecord(i);
        return true;
    }

    private static int _dbReclassSlots;
    /// <summary>Slots whose class column followed their recipe's reclassification.</summary>
    internal static int DbReclassSlots => _dbReclassSlots;

    private static int _pcSaid;
    private static long _pcAt;
    private static uint _pcScene, _pcWas;

    /// <summary>PC dumps a session: the boot one plus a few area edges.</summary>
    private const int MaxPcDumps = 6;
    private static int _blackProbed;

    /// <summary>Parts the black probe names per area. Enough for a pattern, few enough to read.</summary>
    private const int BlackProbes = 24;

    /// <summary>A new area is a new budget. <see cref="DbBlackProbe"/>.</summary>
    internal static void DbBlackProbeAreaEdge() => _blackProbed = 0;

    /// <summary>What draws BLACK: an unresolved diffuse samples the white stand-in and zero material terms
    /// shade to nothing, which look identical on screen -- so this names the model, node, texture asked for,
    /// what the registry did with it, and the terms, for the first few NON-TILE offenders. One-shot per AREA,
    /// so the first area cannot spend the whole budget.</summary>
    internal static void DbBlackProbe(int part, int recipe, uint h0)
    {
        if (_blackProbed >= BlackProbes || _dbPasses < 300) return;
        DbId po = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(po)) return;
        ObjFlag of = SceneDb.ObjFlags[po.Index];
        if ((of & ObjFlag.Tile) != 0) return;
        TexId id = DbTexOf(part, recipe, 0);
        Vector4 dif = DrawRecipe.Diffuse(recipe);
        Vector4 tint = SceneDb.ObjTint[po.Index];
        bool noTex = h0 == 0 || id.IsNull;
        bool blackTerms = dif.X + dif.Y + dif.Z <= 0.001f;
        if (!noTex && !blackTerms) return;
        _blackProbed++;
        CX.Alloy.Mdl.MeshDef? m = DrawRecipe.Mesh(recipe);
        _log?.Info($"AlloyRenderer: [db black] part={part} obj={po.Value} model='{SceneDb.ObjSeamModelName[po.Index]}' "
                   + $"node='{PartTree.NameOf(part)}' flags={of} kind={SceneDb.PartKindOf[part]} "
                   + $"| tex0='{(m != null ? m.Textures[0] : "?")}' id={id.Value} resref='{TexRegistry.ResrefOf(id)}' "
                   + $"state={TexRegistry.StateOf(id)} h0={(h0 != 0 ? "yes" : "NO")} cov={TexRegistry.Coverage(id)} "
                   + $"cls={(AlloyClass)DrawRecipe.Cls(recipe)} | diffuse=({dif.X:F2},{dif.Y:F2},{dif.Z:F2}) "
                   + $"tint=({tint.X:F2},{tint.Y:F2},{tint.Z:F2},{tint.W:F2}) alpha={SceneDb.PartAlpha[part]:F2} "
                   + $"selfillum=({SceneDb.PartSelfIllum[part].X:F2},{SceneDb.PartSelfIllum[part].Y:F2},"
                   + $"{SceneDb.PartSelfIllum[part].Z:F2}) "
                   + $"| world.t=({SceneDb.PartWorld[part].Translation.X:F1},{SceneDb.PartWorld[part].Translation.Y:F1},{SceneDb.PartWorld[part].Translation.Z:F1})");
    }

    /// <summary>Why the player character does not draw. The camera FOLLOWS the PC, so its object is named
    /// without guessing: dump the object, then every part of it and of everything attached to it, with the
    /// term that would refuse each one. One-shot, once the camera has settled.</summary>
    internal static void DbPcProbe(DbId camera)
    {
        // Once the camera has settled, and again on every AREA EDGE: the body a creature carries across one is
        // the recurring DB question (a column kept from the slot's previous tenant, a texture the engine freed
        // under us), and a dump taken only at boot can never answer it. Capped, and keyed on the PC's scene
        // rather than a frame count, which is the edge itself.
        if (_pcSaid >= MaxPcDumps) return;
        DbId pc = SceneDb.Cameras.Valid(camera) ? SceneDb.CamFollow[camera.Index] : default;
        if (!SceneDb.Objects.Valid(pc)) return;
        DbId sc = SceneDb.ObjScene[pc.Index];
        if (_pcSaid == 0) { if (_dbPasses < 600) return; }
        else if (sc.Value == _pcScene && pc.Value == _pcWas) return;
        else if (_dbPasses < _pcAt + 120) return;   // let the new area's first frames settle
        _pcScene = sc.Value; _pcWas = pc.Value; _pcAt = _dbPasses;
        _pcSaid++;
        Pc(pc, "follow", 0);
        PcBelow(pc, 1);
    }

    /// <summary>Everything hanging off <paramref name="obj"/>, both ways down: the pieces <c>Gob::Append</c>
    /// grafted into its tree, and the separate gobs the game ATTACHED to one of its nodes -- cloak, tail,
    /// wings, robe, a wielded item, and the part models a composite weapon is built from. One-shot, so the
    /// table scan per level costs nothing per frame.</summary>
    private static void PcBelow(DbId obj, int depth)
    {
        if (depth > 3) return;
        foreach (DbId c in SceneDb.Pieces(obj)) Pc(c, "append", depth);
        for (int o = 0; o < SceneDb.MaxObjects; o++)
            if (SceneDb.Objects.LiveAt(o) && SceneDb.ObjAttachTo[o].Value == obj.Value
                && (SceneDb.ObjSeamFlags[o] & (uint)SeamFlag.Composed) == 0)
            {
                DbId c = SceneDb.Objects.IdAt(o);
                Pc(c, $"attached at \"{SceneDb.ObjAttachNode[o] ?? "(root)"}\"", depth);
                PcBelow(c, depth + 1);
            }
    }

    private static void Pc(DbId obj, string why, int depth)
    {
        int o = obj.Index;
        int first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
        int withMesh = 0, withRecipe = 0, seated = 0, withRange = 0, drawn = 0, skins = 0, skinned = 0;
        string firstBad = "", tex = "";
        for (int k = 0; k < n; k++)
        {
            int p = first + k;
            CX.Alloy.Mdl.ModelDef? pm = SceneDb.PartModel[p];
            int pn = SceneDb.PartNode[p];
            if (pm != null && (uint)pn < (uint)pm.Nodes.Length && pm.Nodes[pn].Skin != null)
            { skins++; if (SceneDb.PartBoneBase[p] >= 0) skinned++; }
            if (SceneDb.PartMeshDef[p] == null) continue;
            withMesh++;
            int rec = SceneDb.PartRecipe[p];
            if (rec < 0) { if (firstBad.Length == 0) firstBad = $"part {k} '{PartTree.NameOf(p)}' has NO RECIPE"; continue; }
            withRecipe++;
            if (tex.Length == 0)
            {
                TexId d = DrawRecipe.Tex(rec, 0);
                tex = $" tex0={(d.IsNull ? "(none)" : TexRegistry.ResrefOf(d))}"
                    + $" {TexRegistry.KindOf(d)}/{TexRegistry.StateOf(d)}"
                    + $" cls={(AlloyClass)DbClsOf(p, rec, false, false)} env={(SceneDb.PartEnvMapped(p) ? 1 : 0)} reveal={SceneDb.PartReveal[p]:F2}"
                    + $" alpha={SceneDb.PartAlpha[p]:F2} fade={SceneDb.PartFade[p]:F2}";
            }
            int rng = DrawRecipe.Range(rec);
            if (rng < 0) { if (firstBad.Length == 0) firstBad = $"part {k} '{PartTree.NameOf(p)}' recipe {rec} has NO RANGE"; continue; }
            withRange++;
            int slot = SceneDb.PartSlot[p];
            if (slot < 0) { if (firstBad.Length == 0) firstBad = $"part {k} '{PartTree.NameOf(p)}' is NOT SEATED"; continue; }
            seated++;
            if (_cIdx[slot] > 0) drawn++;
            else if (firstBad.Length == 0) firstBad = $"part {k} '{PartTree.NameOf(p)}' slot {slot} has ZERO index count";
        }
        _log?.Info($"AlloyRenderer: [db pc] {new string(' ', depth * 2)}{why} obj={obj.Value} "
                   + $"model='{SceneDb.ObjSeamModelName[o]}' flags={SceneDb.ObjFlags[o]} visible={SceneDb.ObjVisible[o]} "
                   + $"scene={SceneDb.ObjScene[o].Value} attachTo={SceneDb.ObjAttachTo[o].Value} "
                   + $"pos=({SceneDb.ObjPos[o].X:F1},{SceneDb.ObjPos[o].Y:F1},{SceneDb.ObjPos[o].Z:F1}) "
                   + $"world.t=({SceneDb.ObjWorld[o].Translation.X:F1},{SceneDb.ObjWorld[o].Translation.Y:F1},{SceneDb.ObjWorld[o].Translation.Z:F1}) "
                   + $"sphere.r={SceneDb.ObjSphere[o].W:F1} | parts={n} withMesh={withMesh} recipe={withRecipe} "
                   + $"range={withRange} seated={seated} drawn={drawn} skinned={skinned}/{skins} "
                   + $"anim='{CX.Alloy.Db.DbAnim.CurrentAnimation(obj) ?? "-"}'"
                   + (CX.Alloy.Db.DbAnim.IsAnimating(obj) ? "" : " NOT ANIMATING") + tex
                   + (firstBad.Length > 0 ? $" | FIRST REFUSAL: {firstBad}" : ""));
    }

    /// <summary>A DB slot's BASE index range, for a consumer that would otherwise walk the VDO item tables.
    /// <para>Resolved live off the arena, never out of <c>_dCount</c>/<c>_dOff</c>/<c>_dBase</c>: those are
    /// indexed by DRAW rank and rewritten by every batch build, so reading them by slot hands a caster another
    /// part's mesh. The arena's offset is in BYTES of <c>GL_UNSIGNED_SHORT</c>, so the index form is half.</para></summary>
    internal static bool DbCasterRange(int slot, out int idxCount, out uint first, out uint baseVert)
    {
        idxCount = 0; first = 0; baseVert = 0;
        if (!DbSlot(slot)) return false;   // the one already defined above: this slot holds a DB part
        int range = DrawRecipe.Range(_oDbRecipe[slot]);
        if (range < 0 || !MeshArenaDraw.Draw(range, 0, out int n, out nint off, out int bv) || n <= 0)
            return false;
        idxCount = n;
        first = (uint)((long)off / 2);
        baseVert = (uint)bv;
        return true;
    }

    /// <summary>An arena range's two coarse runs in the staged record's form -- counts and FIRST INDICES, as
    /// <see cref="DbCasterRange"/> spells them, because the indirect command takes elements where the arena
    /// stores bytes. A count of 0 is a level the simplifier declined, and the dispatch that reads the record
    /// bakes the finer run it does have.</summary>
    internal static bool ArenaLevels(int range, out uint cnt1, out uint first1, out uint cnt2, out uint first2)
    {
        cnt1 = 0; first1 = 0; cnt2 = 0; first2 = 0;
        if (range < 0 || !MeshArena.Levels(range, out nint o1, out int n1, out nint o2, out int n2)) return false;
        cnt1 = (uint)n1; first1 = (uint)((long)o1 / 2);
        cnt2 = (uint)n2; first2 = (uint)((long)o2 / 2);
        return true;
    }

    /// <summary>A DB caster's two coarse runs, for the staging the per-view dispatch picks a level out of.
    /// False (and zeros) = not a DB part, one whose model ships a <c>.lod</c>, or a character held at full detail.</summary>
    internal static bool DbCasterLevels(int slot, out uint cnt1, out uint first1, out uint cnt2, out uint first2)
    {
        cnt1 = 0; first1 = 0; cnt2 = 0; first2 = 0;
        return DbSlot(slot) && !DbAuthoredLod(slot) && !DbCharacterFullDetail(slot)
               && ArenaLevels(DrawRecipe.Range(_oDbRecipe[slot]), out cnt1, out first1, out cnt2, out first2);
    }

    /// <summary>A DB caster's alpha-mask registry slot: the part's diffuse override when set, else its recipe's
    /// diffuse.</summary>
    internal static TexId DbCasterTexId(int slot)
        => DbSlot(slot) ? SceneDb.PartTex(_oDbPart[slot], _oDbRecipe[slot], 0) : default;

    /// <summary>A DB caster's alpha-mask texture: the diffuse slot's <see cref="TexId"/> value -- a REGISTRY SLOT,
    /// not a GL name and not an engine tid: the mask's identity, for a key or a counter. A stage that BINDS one
    /// wants <see cref="DbCasterMask"/>.</summary>
    internal static int DbCasterTid(int slot) => (int)DbCasterTexId(slot).Value;

    /// <summary>A DB caster's mask as the masked DEPTH stage needs it: the GL name it binds and what the decode
    /// said that texture's alpha carries (<paramref name="holes"/> and <paramref name="graded"/> fractions in
    /// <c>[0, 1]</c>, conservative <c>1f</c> until decoded). False = nothing to alpha-test against, and the caster casts solid.
    /// <para>Never through <c>OwnedTextures</c>: database textures skip the engine's upload funnel, so its
    /// tables know none of them.</para></summary>
    internal static bool DbCasterMask(int slot, out int name, out float holes, out float graded, bool anyArrival = false)
    {
        name = 0; holes = 0f; graded = 0f;
        TexId id = DbCasterTexId(slot);
        if (id.IsNull) return false;
        TexRegistry.WatchStreamMask(id, anyArrival);
        if (!TexRegistry.TryDrawable(id, out uint gl, out _)) return false;
        name = (int)gl;
        if ((_oSlots[slot] & EnvSlot) != 0 || DbEnvMapped(_oDbPart[slot], id))
            return true;
        TexCoverage cov = TexRegistry.Coverage(id);
        switch (cov)
        {
            case TexCoverage.Opaque: break;                             // a slab: the solid stage
            case TexCoverage.Unknown: holes = 1f; break;                // unloaded/unknown: conservative cutout until arrival
            case TexCoverage.Blended:
                bool punch = TexRegistry.TxiPunchthrough(id);
                if (!TexRegistry.MaskStats(id, out holes, out graded)) { holes = 1f; graded = punch ? 0f : 1f; }
                else if (punch) graded = 0f;
                break;
            default:                                                    // Cutout: real fraction; clamp > 0 so mask=1 always alpha-tests
                if (!TexRegistry.MaskStats(id, out holes, out _)) holes = 1f;
                else if (holes == 0f) holes = 1f / 255f;
                break;
        }
        return true;
    }

    /// <summary>Write slot <paramref name="i"/>'s per-draw record from the database columns -- the DB-mode
    /// counterpart of <c>StagePart</c>'s record half, with every term a column read instead of a pointer
    /// chase. Returns false when the part has no resident geometry yet (counted, re-asked next frame).</summary>
    internal static bool DbStage(int i)
    {
        int part = _oDbPart[i];
        if (part < 0) return false;
        int recipe = _oDbRecipe[i];
        int range = DrawRecipe.Range(recipe);
        if (range < 0) { _dbNoRange++; return false; }
        // the BASE run is the residency probe; the drawn level is the batch row's (CX-50)
        if (!MeshArenaDraw.Draw(range, 0, out _, out _, out _))
        { _dbNoRange++; return false; }

        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) { DbSyncCastOk(i); return false; }
        int o = obj.Index;
        ref DrawRecordBlock r = ref _dData[i];
        bool enrolledNew = _gate[i].RecEnroll != _gate[i].EnrollGen;
        bool fresh = _gate[i].RecGen != _recEpoch || enrolledNew;
        var f = default(RecordFrameState);
        f.HasModel = true;
        f.Model = SceneDb.PartWorld[part];
        if (FluidWater.HasAnyBob) FluidWater.ApplyBuoyancyModel(WetRootObj(o), ref f.Model);
        // The keyhole lane is the stage's (1 = dissolving, gated on lit and feature); PartDissolve is the
        // inverse sense, and writing it here flipped every folded solid part to dissolving until the stage
        // flipped it back -- two record rewrites a fold, enough to push the frame into a whole-table upload.
        f.Dissolve = fresh ? 0f : r.Dissolve;
        Vector4 tint = Highlight.DrawTint(o);
        f.Lit = _oLit[i];
        float partAlpha = SceneDb.PartAlpha[part], partFade = SceneDb.PartFade[part];
        float unseenAlpha = Unseen.Alpha(o, tint.W, f.Lit);
        int cls = _oCls[i] <= (byte)AlloyClass.Cutout && partAlpha * partFade * unseenAlpha < 1f
                ? (int)AlloyClass.Blended : _oCls[i];
        f.Alpha = partAlpha * partFade * GhostAlpha(i, cls, unseenAlpha);
        int feat = (int)_oFeat[i * 4];
        if (f.Lit)
        {
            Vector4 amb = DrawRecipe.Ambient(recipe), dif = DrawRecipe.Diffuse(recipe);
            f.AmbR = amb.X * tint.X; f.AmbG = amb.Y * tint.Y; f.AmbB = amb.Z * tint.Z;
            f.DifR = dif.X * tint.X; f.DifG = dif.Y * tint.Y; f.DifB = dif.Z * tint.Z;
            Vector3 emi = SceneDb.PartSelfIllum[part] + Highlight.DrawEmissive(o);
            f.EmiR = emi.X; f.EmiG = emi.Y; f.EmiB = emi.Z;
            int baseSlots;
            if (!fresh && _recTexStamp[i] != 0)
                baseSlots = _recSlotMask[i];
            else
            {
                baseSlots = _oSlots[i];
                for (int s = 1; s < TexHandles.MaterialSlots; s++)
                    if (TexRegistry.Handle(DbTexOf(part, recipe, s)) == 0)
                        baseSlots &= ~DrawRecipe.MaskBitOf(s, feat);
            }
            if (cls == (int)AlloyClass.Blended && DbUntextured(i)) baseSlots |= NoShadowBit;
            f.Slots = Unseen.Slots(o, baseSlots | _oParam[i].SlotFlags);
        }
        f.FeatX = ShaderFeatures.WithPose(feat, _oBone[i] >= 0);
        f.FeatY = _oBone[i] >= 0 ? _oBone[i] : _oFeat[i * 4 + 1];

        DbId sc = SceneDb.ObjScene[o];
        bool world = SceneDb.Scenes.Valid(sc) && SceneDb.SceneIsWorld[sc.Index];
        float castAlpha = partAlpha * unseenAlpha;
        uint castKey = (1u << 14)
            | (world ? (1u << 0) : 0u)
            | ((SceneDb.ObjFlags[o] & (ObjFlag.NoShadow | ObjFlag.Sky)) == 0 ? (1u << 1) : 0u)
            | (SceneDb.ObjVisible[o] ? (1u << 2) : 0u)
            | (SceneDb.PartEnabled[part] ? (1u << 3) : 0u)
            | (!SceneDb.PartMerged[part] ? (1u << 4) : 0u)
            | (partFade < 1f ? (1u << 5) : 0u)
            | (tint.W <= 0f ? (1u << 6) : 0u)
            | ((uint)(castAlpha <= 0f ? 0 : castAlpha < 1f ? 1 : 2) << 7)
            | (!SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o]) ? (1u << 9) : 0u)
            | ((uint)(_oCls[i] & 7) << 10)
            | (_oBone[i] >= 0 ? (1u << 13) : 0u)
            | (_oCls[i] == (byte)AlloyClass.Blended && _oBone[i] >= 0 && CasterContentFeature(i, blended: true) != 0 ? (1u << 15) : 0u)
            | (_oDecal[i] != 0 ? (1u << 16) : 0u);
        bool castChanged = fresh || _sphDirty.CastKey[i] != castKey;

        float prevExt2Y = r.Ext.Ext2.Y;
        float prevExt2W = r.Ext.Ext2.W;
        if (fresh) DbWriteStable(ref r, i);
        float hidden = 1f - SceneDb.PartReveal[part];
        bool revealMoved = prevExt2W != hidden;
        r.Ext.Ext2.W = hidden;
        bool wetMoved = false;
        if (f.Lit)
        {
            float wantExt2Y = FluidWater.PackExt2Y(_oParam[i].Ext.Ext2.Y, WetRootObj(o));
            wetMoved = prevExt2Y != wantExt2Y;
            r.Ext.Ext2.Y = wantExt2Y;
        }
        // #302's mover level, stamped HERE as well as in StageDbPart: this fold write consumes the move, so the
        // stage that runs after it in the same frame sees the model already in place and would never stamp it.
        var (casterMoved, moverMoved) = MoveLevels(in r.Model, in f.Model);
        // A second fold in one frame must keep the same previous model as the previous skin palette.
        bool roll = _gate[i].RecFrame != _frameSeq;
        bool moved = WritePerFrame(ref r, in f, roll: roll, fresh: fresh);
        if (fresh || moved || revealMoved || wetMoved) MarkRecordDirty(i);
        StampCasterMove(i, in f.Model, casterMoved, moverMoved, enrolledNew);
        if (moverMoved) _mvMovedAt[i] = _frameSeq;
        _gate[i].RecGen = _recEpoch; _gate[i].RecEnroll = _gate[i].EnrollGen; _gate[i].RecFrame = _frameSeq;
        if (fresh || casterMoved || moverMoved) DbWriteSphere(i, in f);
        if (fresh || moved)
        {
            DbWriteWorldBox(i, recipe, in f.Model);
            AppendCasterTouched(i);
        }
        if (castChanged)
        {
            DbSyncCastOk(i);
            _sphDirty.CastKey[i] = castKey;
        }
        return true;
    }

    /// <summary>Cast admission and fade state for DB slot <paramref name="i"/>, shared by the fold
    /// (<see cref="DbStage"/>, <see cref="DbReclassified"/>, <see cref="DbRefreshObjectCast"/>) and the colour
    /// walk (<see cref="StageDbPart"/>) so off-frustum static casters match visible ones.</summary>
    private static bool DbCastAdmission(int i, int part, int o, bool lit, out bool fading, out bool faded)
    {
        fading = false; faded = false;
        if (_gate[i].EnrollGen == 0 || _gate[i].RecEnroll != _gate[i].EnrollGen) return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj) || obj.Index != o) return false;
        DbId sc = SceneDb.ObjScene[o];
        if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) return false;
        if ((SceneDb.ObjFlags[o] & (ObjFlag.NoShadow | ObjFlag.Sky)) != 0) return false;
        if (!SceneDb.ObjVisible[o] || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part]) return false;
        fading = SceneDb.PartFade[part] < 1f;
        Vector4 tint = SceneDb.ObjTint[o];
        float castAlpha = SceneDb.PartAlpha[part] * Unseen.Alpha(o, tint.W, lit);
        faded = castAlpha < 1f && _oCls[i] <= (byte)AlloyClass.Cutout;
        if (fading || tint.W <= 0f || castAlpha <= 0f) return false;
        if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) return false;
        // Ground decals (roads, splotches, dirt/shadow overlays) decorate opaque terrain that already casts; on
        // sloped tiles opposite quad diagonals lift the sheet centimetres above the ground, so admitting it casts a
        // shadow onto the very terrain it sits on.
        if (_oDecal[i] != 0) return false;
        return _oCls[i] <= (byte)AlloyClass.Cutout
            || (_oCls[i] == (byte)AlloyClass.Blended && (_oBone[i] < 0 || CasterContentFeature(i, blended: true) != 0));
    }

    /// <summary>Synchronise cast admission on the main thread from live DB columns.</summary>
    private static void DbSyncCastOk(int i)
    {
        _sphDirty.CastKey[i] = 0;
        int part = _oDbPart[i];
        if (part < 0 || !SceneDb.Parts.LiveAt(part))
        {
            _oFading[i] = false;
            if (_castFaded[i]) { _castFaded[i] = false; CasterGen++; }
            SetCastOk(i, false);
            return;
        }
        DbId obj = SceneDb.PartObj[part];
        int o = SceneDb.Objects.Valid(obj) ? obj.Index : -1;
        bool fading = false, faded = false;
        bool castOk = o >= 0 && DbCastAdmission(i, part, o, _oLit[i], out fading, out faded);
        _oFading[i] = fading;
        if (faded != _castFaded[i]) { _castFaded[i] = faded; CasterGen++; }
        if (castOk != _castOk[i]) System.Threading.Interlocked.Increment(ref castOk ? ref _dbCastOn : ref _dbCastOff);
        SetCastOk(i, castOk);
    }

    /// <summary>Re-evaluate cast admission for all seated parts of object <paramref name="o"/> on visibility or scene changes.</summary>
    internal static void DbRefreshObjectCast(int o, int first, int count)
    {
        for (int p = first; p < first + count; p++)
        {
            if (!SceneDb.Parts.LiveAt(p)) continue;
            int slot = SceneDb.PartSlot[p];
            if (slot >= 0 && _oDbPart[slot] == p) DbSyncCastOk(slot);
        }
    }

    /// <summary>The DB-mode stable half: the same record fields <c>WriteStable</c> writes, sourced from the
    /// recipe and the object's flags instead of <c>_oTri</c>'s vtable and <c>_oGob</c>'s attachment chain.</summary>
    private static void DbWriteStable(ref DrawRecordBlock r, int i)
    {
        int recipe = _oDbRecipe[i], part = _oDbPart[i];
        int o = SceneDb.PartObj[part].Index;
        ObjFlag of = (uint)o < SceneDb.MaxObjects ? SceneDb.ObjFlags[o] : ObjFlag.None;
        r.Cos = _oCos[i]; r.Sin = _oSin[i];
        int fo = i * 4;
        r.FeatZ = _oFeat[fo + 2];
        // feat.w carries dangly in its sign (< 0) and CarriesUvSets in bit 1 of abs(feat.w).
        bool dangly = (DrawRecipe.Flags(recipe) & RecipeFlag.Dangly) != 0;
        bool uvSets = MeshArena.CarriesUvSets(MeshArena.PubFormat(DrawRecipe.Range(recipe)));
        r.FeatW = DrawRecordBlock.EncodeFeatW(dangly, uvSets);
        if (!_oLit[i]) return;
        // emi.w, the contact-shadow receiver class and the snow gate: 1 tileset, 0 object, -1 creature. Up the
        // ATTACHMENT chain (CreaturePart), because a body piece, a held weapon or a creature's VFX is its own
        // object and only the body carries the flag -- the object's own flags snowed on every PC's limbs. An
        // EFFECT-class model (a VFX) is no surface for snow either.
        bool fx = ((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0;
        r.EmiW = (of & ObjFlag.Tile) != 0 ? 1f : fx || CreaturePart(i) ? -1f : 0f;
        if (r.EmiW < 0f) RecCreature++; else if (r.EmiW > 0f) RecTile++; else RecObject++;
        ref ParamRow p = ref _oParam[i];
        r.PbrR = p.Specularity; r.PbrG = p.Roughness; r.PbrB = p.Metallicness;
        r.PbrX = p.CustomR; r.PbrY = p.CustomG; r.PbrZ = p.CustomB; r.PbrW = p.CustomDeclared;
        r.Ext = p.Ext;
        r.AmbW = p.DisplacementOffset; r.DifW = p.DisplacementMultiplier;
    }

    /// <summary>The DB-mode cull sphere: the recipe's model-space centre and radius through the part's world
    /// matrix. The three exemptions are the engine path's own and for the same reason -- a posed skin, a
    /// dangly and a displacing feature all move their vertices under a matrix that does not.</summary>
    private static void DbWriteSphere(int i, in RecordFrameState f)
    {
        RecipeFlag rf = DrawRecipe.Flags(_oDbRecipe[i]);
        bool exempt = _oBone[i] >= 0 || (rf & RecipeFlag.Dangly) != 0
                      || ContentPrograms.MayMove((int)_oFeat[i * 4]) || !(_oR[i] > 0f);
        float cx, cy, cz, rad;
        float scale = DbScaleOf(in f.Model);
        if (exempt) { cx = 0f; cy = 0f; cz = 0f; rad = NeverCull; }
        else
        {
            Vector3 c = Vector3.Transform(new Vector3(_oCx[i], _oCy[i], _oCz[i]), f.Model);
            cx = c.X; cy = c.Y; cz = c.Z;
            rad = _oR[i] * scale;
        }
        _dSph[i] = new Sphere { Center = new Vector3(cx, cy, cz), Radius = rad };
        ref CullBox cb = ref _dBox[i];
        float hlodW = cb.Min.W;
        if (exempt)
        {
            cb.Min = new Vector4(1f, 0f, 0f, hlodW);
            cb.Max = new Vector4(-1f, 0f, 0f, 0f);
        }
        else
        {
            float boxFlags = CullBoxFlags(i, rad);
            if (cb.Min.X > cb.Max.X && HasBox(in _oBox[i]))
            {
                ref Box ob = ref _oBox[i];
                cb.Min = new Vector4(ob.Min, hlodW);
                cb.Max = new Vector4(ob.Max, boxFlags);
            }
            else
            {
                cb.Max.W = boxFlags;
            }
        }
        // The caster sphere is the same bound, GEOMETRIC even for the exempted kinds, with a skinned part's
        // pose slack: a bind-pose box does not reach where an extended arm or a swinging cloak does.
        Vector3 gc = Vector3.Transform(new Vector3(_oBx[i], _oBy[i], _oBz[i]), f.Model);
        float gr = _oBr[i] * scale;
        float bare = gr;
        // A rigged dangly part leaves its rest pose by its own authored cage, not by a creature's reach, and
        // its recipe carries BOTH flags -- so this branch has to come first.
        if ((rf & RecipeFlag.Dangly) != 0 && _oBone[i] >= 0)
            gr += DbAnim.DanglyCasterSlack(_oDbPart[i]) * scale;
        else if ((rf & RecipeFlag.Skinned) != 0) gr = MathF.Max(gr + 2f, 3f);
        if (!(gr > 0f)) gr = DegenerateCasterRadius;
        _dCastSlack[i] = bare > 0f ? gr - bare : 0f;
        _dCastSph[i] = new Sphere { Center = gc, Radius = gr };
        MarkSphereDirty(i);
    }

    /// <summary>1f for small non-tile, non-creature, non-sky clutter props (<c>0 &lt; rad &lt;= 2.5m</c>,
    /// and neither the owning object nor its run-root exceeds <c>2.5m</c> radius when known), else 0f.</summary>
    private static float SmallPropFlag(int i, float rad)
    {
        if (!(rad > 0f && rad <= 2.5f)) return 0f;
        int part = _oDbPart[i];
        if ((uint)part >= (uint)SceneDb.MaxParts) return 0f;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return 0f;
        int oi = obj.Index;
        if ((SceneDb.ObjFlags[oi] & (ObjFlag.Tile | ObjFlag.Creature | ObjFlag.Sky)) != 0) return 0f;
        if (SceneDb.ObjSphere[oi].W > 2.5f) return 0f;
        DbId root = SceneDb.ObjRunRoot[oi];
        if (SceneDb.Objects.Valid(root) && SceneDb.ObjSphere[root.Index].W > 2.5f) return 0f;
        return CreaturePart(i) ? 0f : 1f;
    }

    /// <summary>Dirty slot rings for incremental GPU sphere uploads: a two-frame bank ring for
    /// <see cref="CullPassVk"/> (whose storage buffers rotate at N-2) and a one-frame list for
    /// <see cref="CasterGatherVk"/>'s single persistent buffer. Overflows past <see cref="SphereDirtyState.Cap"/>
    /// fall back to a whole-buffer upload.</summary>
    private sealed class SphereDirtyState
    {
        public const int Cap = 4096;
        public readonly int[] SphA = new int[Cap];
        public readonly int[] SphB = new int[Cap];
        public int CurrBank;
        public int CurrN, PrevN;
        public bool CurrFull = true, PrevFull = true;
        public readonly int[] Cast = new int[Cap];
        public int CastN;
        public bool CastFull = true;
        public readonly uint[] CastKey = new uint[MaxOwned];
    }

    private static readonly SphereDirtyState _sphDirty = new();

    private static void MarkSphereDirty(int slot)
    {
        SphereDirtyState d = _sphDirty;
        if (!d.CurrFull)
        {
            int[] buf = d.CurrBank == 0 ? d.SphA : d.SphB;
            int n = System.Threading.Interlocked.Increment(ref d.CurrN) - 1;
            if (n < SphereDirtyState.Cap) buf[n] = slot;
            else d.CurrFull = true;
        }
        if (!d.CastFull)
        {
            int n = System.Threading.Interlocked.Increment(ref d.CastN) - 1;
            if (n < SphereDirtyState.Cap) d.Cast[n] = slot;
            else d.CastFull = true;
        }
    }

    private static void ResetSphereDirty()
    {
        SphereDirtyState d = _sphDirty;
        d.CurrN = d.PrevN = d.CastN = 0;
        d.CurrFull = d.PrevFull = d.CastFull = true;
    }

    /// <summary>Drain the 2-frame <c>_dSph</c> dirty ring for <c>CullPassVk</c>. Render thread only, after staging.</summary>
    internal static void TakeCullSphereDirty(out ReadOnlySpan<int> dirtyPrev, out ReadOnlySpan<int> dirtyCurr, out bool full)
    {
        SphereDirtyState d = _sphDirty;
        bool currFull = d.CurrFull || d.CurrN > SphereDirtyState.Cap;
        full = currFull || d.PrevFull;
        int[] currBuf = d.CurrBank == 0 ? d.SphA : d.SphB;
        int[] prevBuf = d.CurrBank == 0 ? d.SphB : d.SphA;
        int currN = currFull ? 0 : d.CurrN;
        int prevN = d.PrevFull ? 0 : d.PrevN;
        dirtyCurr = currBuf.AsSpan(0, currN);
        dirtyPrev = prevBuf.AsSpan(0, prevN);
        d.PrevFull = currFull;
        d.PrevN = currN;
        d.CurrBank ^= 1;
        d.CurrN = 0;
        d.CurrFull = false;
    }

    /// <summary>Drain the 1-frame <c>_dCastSph</c> dirty list for <c>CasterGatherVk</c>. Render/main thread only.</summary>
    internal static void TakeCastSphereDirty(out ReadOnlySpan<int> dirty, out bool full)
    {
        SphereDirtyState d = _sphDirty;
        full = d.CastFull || d.CastN > SphereDirtyState.Cap;
        dirty = full ? ReadOnlySpan<int>.Empty : d.Cast.AsSpan(0, d.CastN);
        d.CastN = 0;
        d.CastFull = false;
    }

    /// <summary>The largest axis scale a composed matrix applies -- the factor a radius has to carry so a
    /// scaled object culls about its own silhouette rather than its pivot (the scaled-gob-cull lesson).</summary>
    private static float DbScaleOf(in Matrix4x4 m)
    {
        float a = new Vector3(m.M11, m.M12, m.M13).Length();
        float b = new Vector3(m.M21, m.M22, m.M23).Length();
        float c = new Vector3(m.M31, m.M32, m.M33).Length();
        return MathF.Max(a, MathF.Max(b, c));
    }

    /// <summary>Off-device: <see cref="DbWriteSphere"/>'s caster bound over the harbour ship's mast, whose box
    /// and placement are hand-written here and whose three expected radii were worked out by hand from them --
    /// the box bound through the model, the skinned part's pose slack, and the stand-in a degenerate box takes.
    /// Scratch slot 0, restored.</summary>
    private static bool CasterBoundSelfCheck(ExtenderLog log)
    {
        const int i = 0;
        int plain = DrawRecipe.FlagsForCheck(0);
        int skinned = DrawRecipe.FlagsForCheck(RecipeFlag.Skinned);
        if (plain < 0 || skinned < 0)
        {
            DrawRecipe.ReleaseForCheck(plain); DrawRecipe.ReleaseForCheck(skinned);
            log.Info("AlloyRenderer.CasterBoundSelfCheck: FAILED -- the recipe table had no free slot to drive the bound with");
            return false;
        }
        int wasRecipe = _oDbRecipe[i], wasBone = _oBone[i];
        float wasFeat = _oFeat[i * 4];
        float bx = _oBx[i], by = _oBy[i], bz = _oBz[i], br = _oBr[i];
        float ccx = _oCx[i], ccy = _oCy[i], ccz = _oCz[i], cr = _oR[i];
        Sphere wasCull = _dSph[i], wasCast = _dCastSph[i];
        CullBox wasBox = _dBox[i];
        float wasSlack = _dCastSlack[i];

        var lo = new Vector3(-0.5f, -2.5f, 3.2f); var hi = new Vector3(0.5f, -1.7f, 12.3f);   // the harbour ship's mast
        Vector3 c = 0.5f * (lo + hi);
        _oBx[i] = c.X; _oBy[i] = c.Y; _oBz[i] = c.Z; _oBr[i] = 0.5f * Vector3.Distance(lo, hi);
        _oCx[i] = 0f; _oCy[i] = 0f; _oCz[i] = 0f; _oR[i] = 12.21f;
        _oBone[i] = -1; _oFeat[i * 4] = 0f;
        var f = default(RecordFrameState);
        f.HasModel = true;
        f.Model = Matrix4x4.CreateScale(1.5f) * Matrix4x4.CreateFromYawPitchRoll(0.7f, 0.2f, 0.4f) * Matrix4x4.CreateTranslation(40f, 7f, -3f);

        _oDbRecipe[i] = plain;
        DbWriteSphere(i, in f);
        CasterSphere(i, out float sx, out float sy, out float sz, out float sr);
        bool inside = true;
        for (int k = 0; k < 8; k++)
        {
            var p = new Vector3((k & 1) != 0 ? hi.X : lo.X, (k & 2) != 0 ? hi.Y : lo.Y, (k & 4) != 0 ? hi.Z : lo.Z);
            inside &= Vector3.Distance(Vector3.Transform(p, f.Model), new Vector3(sx, sy, sz)) <= sr * 1.0001f;
        }
        // hand-worked: the box diagonal is sqrt(1 + 0.64 + 82.81) = 9.1897, so its half-diagonal through a
        // uniform 1.5 scale is 6.892 -- against 18.315 for the node-origin radius the cull sphere carries.
        float cullR = _dSph[i].Radius;
        bool tight = MathF.Abs(sr - 6.892f) < 1e-2f && MathF.Abs(cullR - 18.315f) < 1e-2f;

        _oDbRecipe[i] = skinned;
        DbWriteSphere(i, in f);
        CasterSphere(i, out _, out _, out _, out float skinR);
        // ...and a skinned part culls at that bound plus 2 m of pose slack, while FRAMING on the bare bound
        float frameR = CasterFrameRadius(i);
        bool framed = MathF.Abs(skinR - 8.892f) < 1e-2f && MathF.Abs(frameR - 6.892f) < 1e-2f;

        _oDbRecipe[i] = plain; _oBr[i] = 0f;
        DbWriteSphere(i, in f);
        CasterSphere(i, out _, out _, out _, out float degenR);
        bool degen = MathF.Abs(degenR - DegenerateCasterRadius) < 1e-4f;

        _oDbRecipe[i] = wasRecipe; _oBone[i] = wasBone; _oFeat[i * 4] = wasFeat;
        _oBx[i] = bx; _oBy[i] = by; _oBz[i] = bz; _oBr[i] = br;
        _oCx[i] = ccx; _oCy[i] = ccy; _oCz[i] = ccz; _oR[i] = cr;
        _dSph[i] = wasCull; _dCastSph[i] = wasCast; _dCastSlack[i] = wasSlack;
        _dBox[i] = wasBox;
        DrawRecipe.ReleaseForCheck(plain); DrawRecipe.ReleaseForCheck(skinned);

        if (!inside || !tight)
            log.Info($"AlloyRenderer.CasterBoundSelfCheck: FAILED -- the caster sphere (r={sr:F3}, want 6.892) does not hold its "
                   + $"own vertex box through the model, or still sits about the node origin (cull r={cullR:F3}, want 18.315)");
        if (!framed)
            log.Info($"AlloyRenderer.CasterBoundSelfCheck: FAILED -- a skinned part culls at {skinR:F3} (want 8.892) and frames "
                   + $"at {frameR:F3} (want 6.892): the pose slack is missing, or it leaks into the framing");
        if (!degen)
            log.Info($"AlloyRenderer.CasterBoundSelfCheck: FAILED -- a part with a degenerate box takes radius {degenR:F3} "
                   + $"instead of the one-tile stand-in {DegenerateCasterRadius:F3}, so it admits at infinite reach");
        return inside && tight && framed && degen;
    }

    /// <summary>Off-device: a rigged dangly part swapping between its shared skinned recipe and a stock
    /// dynamic recipe clears its bone slot, updates the draw order and caster list, and never poses a static
    /// arena range. Oracle: hand-built 3-vertex rigged dangly fixture and explicit bone bases 128/160.</summary>
    private static bool RecipeBoneSwapSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.RecipeBoneSwapSelfCheck");
        bool wasSkinning = SelfCheckSkinning(true);
        DbSnapshot snap = DbTableSnapshot();
        int wasBoneSlots = _boneSlots;
        DbId obj = default, part = default;
        int dynRange = -1, dynRecipe = -1, badRecipe = -1;
        RecipeId dynId = default;
        Mdl.ModelDef? model = null;
        try
        {
            var mesh = new Mdl.MeshDef
            {
                Positions = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
                Indices = new uint[] { 0, 1, 2 },
                BMin = Vector3.Zero, BMax = new Vector3(1f, 1f, 0.1f),
                Textures = new[] { "", "", "", "" },
            };
            var skin = new Mdl.SkinDef
            {
                Bones = new uint[] { 0u, 1u, 1u },
                Weights = new[] { Vector4.UnitX, Vector4.UnitX, Vector4.UnitX },
            };
            model = new Mdl.ModelDef { Name = "cx_bone_swap_check", ContentHash = 0xB04E_50A9UL };
            var node = new Mdl.NodeDef
            {
                Name = "cloth", Index = 1, Parent = 0, Kind = Mdl.NodeKind.Dangly, Mesh = mesh,
                Rig = new Physics.DanglyRig { Skin = skin, BoneJoint = new[] { -1, 0 } },
            };
            model.Nodes = new[] { new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy }, node };

            int shared = DrawRecipe.Intern(model, 1, plan: false);
            check.Expect(shared >= 0 && MeshArena.SkinnedRange(DrawRecipe.Range(shared)),
                         "DrawRecipe.Intern acquires a skinned arena range for a rigged dangly node on its own");

            obj = SceneDb.Objects.Alloc();
            part = SceneDb.Parts.Alloc();
            int oi = obj.Index, pi = part.Index;
            DbFeed.InitObject(oi);
            DbFeed.InitPart(pi);
            SceneDb.ObjKindOf[oi] = ObjKind.Model;
            SceneDb.ObjModel[oi] = model;
            SceneDb.ObjWorld[oi] = Matrix4x4.Identity;
            SceneDb.ObjTint[oi] = Vector4.One;
            SceneDb.ObjVisible[oi] = true;
            SceneDb.ObjPartFirst[oi] = pi;
            SceneDb.ObjPartCount[oi] = 1;
            SceneDb.PartObj[pi] = obj;
            SceneDb.PartModel[pi] = model;
            SceneDb.PartNode[pi] = 1;
            SceneDb.PartWorld[pi] = Matrix4x4.Identity;
            SceneDb.PartEnabled[pi] = true;

            DrawRecipe.Assign(pi, shared);
            int slot = DbSeat(pi, shared);
            check.Expect(slot >= 0, "the rigged dangly part seats");
            SceneDb.PartBoneBase[pi] = 128;
            DbOrder();
            PoseSkinned();
            check.Expect(slot >= 0 && _oBone[slot] == 128 && SlotSkinned(slot)
                         && TryCasterGeom(slot, out CasterFacts cfRig) && cfRig.Skinned,
                         "on the shared skinned recipe, PoseSkinned latches bone base 128 for colour and casters");

            dynRange = MeshArena.AcquireDynamic(mesh, 0xB04E_50A9_0000_0001UL);
            dynRecipe = DrawRecipe.InternDynamic(model, 1, dynRange);
            dynId = DrawRecipe.IdOf(dynRecipe);
            check.Expect(dynRecipe >= 0 && !MeshArena.SkinnedRange(DrawRecipe.Range(dynRecipe)),
                         "the stock dynamic dangly recipe uses an unskinned Fmt.Static arena range");

            SceneDb.PartBoneBase[pi] = -1;
            DrawRecipe.Assign(pi, dynRecipe);
            int setBefore = DbSetGen, castBefore = CasterGen;
            int slot2 = DbSeat(pi, dynRecipe);
            check.Expect(slot2 == slot && DbSetGen != setBefore && CasterGen != castBefore,
                         "switching a seated part's recipe keeps its slot and bumps both DbSetGen and CasterGen");
            check.Expect(slot >= 0 && _oBone[slot] == -1 && !SlotSkinned(slot),
                         "switching to the unskinned stock recipe immediately clears _oBone");

            DbOrder();
            PoseSkinned();
            DbStage(slot);
            check.Expect(slot >= 0 && _oBone[slot] == -1 && _dData[slot].FeatX == 0f
                         && TryCasterGeom(slot, out CasterFacts cfDyn) && !cfDyn.Skinned,
                         "after RebuildOrder + PoseSkinned on the stock recipe, neither colour nor casters skin it");

            SceneDb.PartBoneBase[pi] = 160;
            DrawRecipe.Assign(pi, shared);
            DbSeat(pi, shared);
            DbOrder();
            PoseSkinned();
            check.Expect(slot >= 0 && _oBone[slot] == 160 && SlotSkinned(slot),
                         "switching back to the shared skinned recipe re-enrols the slot and latches bone base 160");

            badRecipe = DrawRecipe.FlagsForCheck(RecipeFlag.Skinned | RecipeFlag.Dangly);
            DrawRecipe.RangeForCheck(badRecipe, dynRange);
            _oDbRecipe[slot] = badRecipe;
            SceneDb.PartBoneBase[pi] = 128;
            DbSetGen++;
            DbOrder();
            PoseSkinned();
            check.Expect(slot >= 0 && _oBone[slot] == -1,
                         "PoseSkinned refuses to latch a bone base onto a recipe whose arena range is not skinned");
            DrawRecipe.RangeForCheck(badRecipe, -1);
            _oDbRecipe[slot] = shared;

            DrawRecipe.Assign(pi, -1);
            DbRelease(pi);
        }
        finally
        {
            if (badRecipe >= 0) { DrawRecipe.RangeForCheck(badRecipe, -1); DrawRecipe.ReleaseForCheck(badRecipe); }
            if (part.Value != 0 && SceneDb.Parts.Valid(part))
            {
                DrawRecipe.Assign(part.Index, -1);
                DbRelease(part.Index);
                SceneDb.PartBoneBase[part.Index] = -1;
                SceneDb.Parts.Free(part);
            }
            if (obj.Value != 0 && SceneDb.Objects.Valid(obj)) SceneDb.Objects.Free(obj);
            DrawRecipe.RetireDynamic(dynId);
            if (model != null) DrawRecipe.Forget(model);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            DbTableRestore(snap);
            DbSetGen++;
            DbOrder();
            _boneSlots = wasBoneSlots;
            SelfCheckSkinning(wasSkinning);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
        log.Info(check.Ok ? "AlloyRenderer.RecipeBoneSwapSelfCheck: passed"
                          : "AlloyRenderer.RecipeBoneSwapSelfCheck: FAILED -- a recipe swap stranded a bone base on an unskinned draw");
        return check.Ok;
    }

    /// <summary>Off-device: <see cref="DbStage"/> evaluates full cast admission at fold time so off-frustum static
    /// world geometry casts shadows immediately without waiting for <c>StageDbPart</c>, while excluding GUI scenes,
    /// <see cref="ObjFlag.Sky"/>, <see cref="ObjFlag.NoShadow"/>, hidden/fading/merged/LOD-hidden parts and preserving
    /// prior colour-build <c>CasterTouched</c> entries across <see cref="AppendCasterTouched"/>.</summary>
    private static bool DbStageCastAdmissionSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.DbStageCastAdmissionSelfCheck");
        DbSnapshot snap = DbTableSnapshot();
        DbId worldScene = default, guiScene = default, obj = default, part = default;
        Mdl.ModelDef? model = null;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            guiScene = SceneDb.Scenes.Alloc();
            obj = SceneDb.Objects.Alloc();
            part = SceneDb.Parts.Alloc();
            int wi = worldScene.Index, gi = guiScene.Index, oi = obj.Index, pi = part.Index;
            SceneDb.SceneIsWorld[wi] = true;
            SceneDb.SceneIsWorld[gi] = false;
            DbFeed.InitObject(oi);
            DbFeed.InitPart(pi);

            var mesh = new Mdl.MeshDef
            {
                Positions = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
                Indices = new uint[] { 0, 1, 2 },
                BMin = Vector3.Zero,
                BMax = new Vector3(1f, 1f, 0.1f),
                Textures = new[] { "", "", "", "" },
            };
            model = new Mdl.ModelDef { Name = "cx_dbstage_cast_check", ContentHash = 0xCA57_5EEDUL };
            model.Nodes = new[] { new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                                  new Mdl.NodeDef { Name = "wall", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = mesh } };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            check.Expect(recipe >= 0, "the cast-admission fixture interned a recipe");

            SceneDb.ObjKindOf[oi] = ObjKind.Model;
            SceneDb.ObjModel[oi] = model;
            SceneDb.ObjScene[oi] = worldScene;
            SceneDb.ObjFlags[oi] = ObjFlag.Static;
            SceneDb.ObjWorld[oi] = Matrix4x4.Identity;
            SceneDb.ObjTint[oi] = Vector4.One;
            SceneDb.ObjVisible[oi] = true;
            SceneDb.ObjLodShown[oi] = 0;
            SceneDb.ObjPartFirst[oi] = pi;
            SceneDb.ObjPartCount[oi] = 1;
            SceneDb.PartObj[pi] = obj;
            SceneDb.PartModel[pi] = model;
            SceneDb.PartNode[pi] = 1;
            SceneDb.PartWorld[pi] = Matrix4x4.Identity;
            SceneDb.PartEnabled[pi] = true;
            SceneDb.PartMerged[pi] = false;
            SceneDb.PartFade[pi] = 1f;
            SceneDb.PartAlpha[pi] = 1f;
            SceneDb.PartLodTree[pi] = 0;

            DrawRecipe.Assign(pi, recipe);
            int slot = DbSeat(pi, recipe);
            check.Expect(slot >= 0 && !CastOk(slot), "a freshly seated slot starts with CastOk == false before DbStage");

            int gen0 = CasterGen;
            ResetCasterTouched();
            check.Expect(DbStage(slot) && CastOk(slot) && CasterGen != gen0,
                         "DbStage admits an off-frustum static world caster immediately and bumps CasterGen");

            const int otherSlot = MaxOwned - 1;
            ResetCasterTouched();
            NoteCasterTouched(otherSlot);
            SceneDb.PartWorld[pi] = Matrix4x4.CreateTranslation(2f, 0f, 0f);
            check.Expect(DbStage(slot) && CasterTouchedCount == 2
                         && CasterTouchedSlot(0) == otherSlot && CasterTouchedSlot(1) == slot,
                         "DbStage appends fold mover touches without discarding prior colour-build entries");

            SceneDb.PartFade[pi] = 0.5f;
            check.Expect(DbStage(slot) && !CastOk(slot), "tilefading under 1 revokes cast admission in DbStage");
            SceneDb.PartFade[pi] = 1f;
            check.Expect(DbStage(slot) && CastOk(slot), "restoring PartFade == 1 restores cast admission in DbStage");

            SceneDb.PartReveal[pi] = 0f;
            _gate[slot].RecGen = _recEpoch - 1;
            check.Expect(DbStage(slot) && _dData[slot].Ext.Ext2.W == 1f,
                         "fresh DbStage writes fog-of-war hidden lane after DbWriteStable without clobbering it");
            SceneDb.PartReveal[pi] = 1f;
            check.Expect(DbStage(slot) && _dData[slot].Ext.Ext2.W == 0f,
                         "restoring PartReveal == 1 clears fog-of-war hidden lane in DbStage");

            SceneDb.ObjVisible[oi] = false;
            DbRefreshObjectCast(oi, pi, 1);
            check.Expect(!CastOk(slot), "hiding the object revokes cast admission without requiring frustum staging");
            SceneDb.ObjVisible[oi] = true;
            DbRefreshObjectCast(oi, pi, 1);
            check.Expect(CastOk(slot), "showing the object restores cast admission");

            SceneDb.ObjFlags[oi] = ObjFlag.Static | ObjFlag.NoShadow;
            check.Expect(DbStage(slot) && !CastOk(slot), "ObjFlag.NoShadow refuses cast admission in DbStage");
            SceneDb.ObjFlags[oi] = ObjFlag.Static | ObjFlag.Sky;
            check.Expect(DbStage(slot) && !CastOk(slot), "ObjFlag.Sky refuses cast admission in DbStage");
            SceneDb.ObjFlags[oi] = ObjFlag.Static;
            check.Expect(DbStage(slot) && CastOk(slot), "clearing NoShadow/Sky restores cast admission");

            SceneDb.ObjScene[oi] = guiScene;
            DbRefreshObjectCast(oi, pi, 1);
            check.Expect(!CastOk(slot), "moving into a non-world scene revokes cast admission");
            SceneDb.ObjScene[oi] = worldScene;
            DbRefreshObjectCast(oi, pi, 1);
            check.Expect(CastOk(slot), "moving back into a world scene restores cast admission");

            SceneDb.PartEnabled[pi] = false;
            check.Expect(DbStage(slot) && !CastOk(slot), "a disabled part refuses cast admission");
            SceneDb.PartEnabled[pi] = true;
            SceneDb.PartMerged[pi] = true;
            check.Expect(DbStage(slot) && !CastOk(slot), "a merged part refuses cast admission");
            SceneDb.PartMerged[pi] = false;
            SceneDb.PartLodTree[pi] = 1;
            SceneDb.ObjLodShown[oi] = 1;
            check.Expect(DbStage(slot) && !CastOk(slot), "a hidden LOD alternate refuses cast admission");
            SceneDb.PartLodTree[pi] = 0;
            SceneDb.ObjLodShown[oi] = 0;
            check.Expect(DbStage(slot) && CastOk(slot), "restoring enabled/unmerged/active LOD restores cast admission");

            DrawRecipe.Assign(pi, -1);
            DbRelease(pi);
        }
        finally
        {
            if (part.Value != 0 && SceneDb.Parts.Valid(part))
            {
                DrawRecipe.Assign(part.Index, -1);
                DbRelease(part.Index);
                SceneDb.Parts.Free(part);
            }
            if (obj.Value != 0 && SceneDb.Objects.Valid(obj)) SceneDb.Objects.Free(obj);
            if (worldScene.Value != 0 && SceneDb.Scenes.Valid(worldScene))
            { SceneDb.SceneIsWorld[worldScene.Index] = false; SceneDb.Scenes.Free(worldScene); }
            if (guiScene.Value != 0 && SceneDb.Scenes.Valid(guiScene))
            { SceneDb.SceneIsWorld[guiScene.Index] = false; SceneDb.Scenes.Free(guiScene); }
            if (model != null) DrawRecipe.Forget(model);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            DbTableRestore(snap);
            ResetCasterTouched();
            DbSetGen++;
            DbOrder();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
        log.Info(check.Ok ? "AlloyRenderer.DbStageCastAdmissionSelfCheck: passed"
                          : "AlloyRenderer.DbStageCastAdmissionSelfCheck: FAILED -- off-frustum static cast admission regressed");
        return check.Ok;
    }

    /// <summary>The slot-table bookkeeping a self-check has to put back, so exercising the DB path at
    /// Initialize cannot leave the live table holding scratch tenants.</summary>
    internal readonly record struct DbSnapshot(int OwnCount, int OwnLive, int FreeCount, int FreeAvail);

    internal static DbSnapshot DbTableSnapshot() => new(_ownCount, _ownLive, _freeCount, _freeAvail);

    /// <summary>The ownership table's high-water mark, for the self-check that asserts a released DB slot is
    /// handed back out rather than the table only ever growing (R1-3).</summary>
    internal static int OwnHighForSelfCheck => _ownCount;

    /// <summary>The content row a seated slot's draw reads, for the feed's check.</summary>
    internal static int DbRowForSelfCheck(int slot)
    {
        int fo = slot * 4;
        return (int)_oFeat[fo + 2];
    }

    /// <summary>The record parameters a seated slot holds, for the feed's check.</summary>
    internal static ParamRow DbParamForSelfCheck(int slot) => _oParam[slot];

    /// <summary>The staged slot mask a seated slot's record carries, for the reset check.</summary>
    internal static int DbRecordSlotsForSelfCheck(int slot) => (int)_dData[slot].Slots;

    /// <summary>The slot's record says its current row, or will be rebuilt from it at its next stage.</summary>
    internal static bool DbRecordRowCurrentForSelfCheck(int slot)
        => _gate[slot].RecGen != _recEpoch || (int)_dData[slot].FeatZ == DbRowForSelfCheck(slot);

    /// <summary>The class a seated slot carries, for the order check's own assertions.</summary>
    internal static int ClsOfForSelfCheck(int slot) => _oCls[slot];

    /// <summary>The decal bit a seated slot carries, for the content-settle promotion self-check.</summary>
    internal static byte DbDecalForSelfCheck(int slot) => _oDecal[slot];

    internal static void DbTableRestore(DbSnapshot s)
    {
        // R1-26: every slot at or above the snapshot's high-water mark, plus any the check seated below it
        // (DbRelease already cleared those). A scratch tenant left in _oDbPart would make a live engine slot
        // read as the database's.
        for (int i = 0; i < _ownCount && i < MaxOwned; i++)
            if (i >= s.OwnCount || _oDbPart[i] >= 0)
            { UnlinkSlotRecipe(i); _moverSlots.Set(i, false); _footprintSlots.Set(i, false); ClearStageDepMask(i); _oDbPart[i] = -1; _oDbRecipe[i] = -1; _oTri[i] = IntPtr.Zero; _oMx[i] = false; _contentSpill.Set(i, false); _castOk[i] = false; _oFading[i] = false; _castFaded[i] = false; _gate[i] = default; _dBox[i] = default; }
        _contentSpill.LastFreeSerial = -1;
        _ownCount = s.OwnCount; _ownLive = s.OwnLive;
        _freeCount = s.FreeCount; _freeAvail = s.FreeAvail;
        _dbSeated = 0; _dbReleased = 0; _dbNoRange = 0;
        InvalidateStaticOrder();
        _gridOrder.GridGen++;
        _gridOrder.DynGen++;
        ResetSphereDirty();
    }

    /// <summary>Bumped whenever the DB slot SET changes (a seat or a release). The order and the area index are
    /// rebuilt off this edge and no other, so a frame in which nothing was created or destroyed re-sorts
    /// nothing.</summary>
    internal static int DbSetGen = 1;

    /// <summary>Bumped only when a <see cref="ObjFlag.Tile"/> or <see cref="ObjFlag.Static"/> slot is seated,
    /// released, or changes recipe, so static-only consumers skip creature/FX churn.</summary>
    internal static int StaticDbSetGen { get => _churn.StaticSetGen; set => _churn.StaticSetGen = value; }

    /// <summary>Bumped only when a non-proxy <see cref="ObjFlag.Tile"/> + <see cref="ObjFlag.Static"/> slot is seated,
    /// released, or changes recipe, so <see cref="TileHlod"/> ignores unrelated static placeable churn.</summary>
    internal static int StaticTileSetGen { get => _churn.TileSetGen; set => _churn.TileSetGen = value; }

    private static bool IsTileOrStaticObj(int part)
    {
        DbId po = SceneDb.PartObj[part];
        return SceneDb.Objects.Valid(po) && (SceneDb.ObjFlags[po.Index] & (ObjFlag.Tile | ObjFlag.Static)) != 0;
    }

    private static bool IsStaticTileObj(int part)
    {
        DbId po = SceneDb.PartObj[part];
        return SceneDb.Objects.Valid(po)
            && (SceneDb.ObjFlags[po.Index] & (ObjFlag.Tile | ObjFlag.Static)) == (ObjFlag.Tile | ObjFlag.Static);
    }

    /// <summary>The slot set changed: a DB part was seated or released.
    /// <para>A STATIC part also has to reach the shadow side: the sun's staleness predicate is
    /// <c>invalidate || keyChanged || hadMover || hasMover</c>, and a static DB world trips none of them. A
    /// mover's arrival and departure are the predicate's own appeared and ghost terms, scoped to its views.</para></summary>
    private static void DbSetChanged(bool world = true)
    {
        DbSetGen++;
        if (world)
        {
            _gridOrder.GridGen++;
            CasterPass.ShadowInvalidate();
        }
        else
        {
            _gridOrder.DynGen++;
        }
    }
    private static int _dbOrderGen;

    /// <summary>Rebuild the draw order and only the spatial/dynamic index slice affected since the last build;
    /// returns the live order count. Static membership/box edges rebuild <see cref="AreaGrid"/>, mover seat/release
    /// edges refresh <see cref="_dynList"/> and rebuild the visible set, and class-only reclassifications refresh
    /// order ranks and <see cref="_dynList"/> while re-sorting the visible set in place.</summary>
    internal static int DbOrder()
    {
        if (_dbOrderGen == DbSetGen) return _orderCount;
        OrderIndexMode mode = _gridOrder.OrderGridGen != _gridOrder.GridGen ? OrderIndexMode.FullGrid
                            : _gridOrder.OrderDynGen != _gridOrder.DynGen ? OrderIndexMode.DynOnly
                            : OrderIndexMode.RankOnly;
        _dbOrderGen = DbSetGen;
        _gridOrder.OrderGridGen = _gridOrder.GridGen;
        _gridOrder.OrderDynGen = _gridOrder.DynGen;
        long t0 = FrameZones.Now;
        RebuildOrder(mode);
        _churn.Rebuilds++; _churn.Ticks += FrameZones.Now - t0;
        return _orderCount;
    }

    /// <summary>Off-device: the DB draw ORDER. Every live slot appears exactly once, the order is grouped by
    /// class, and each class's [start, end) range covers exactly its own slots -- a slot that fell out is
    /// invisible geometry, and an overlapping range draws parts in the wrong pass. Neither errors.</summary>
    internal static bool DbOrderSelfCheck(ExtenderLog log, int[] slots, int[] wantCls)
    {
        var check = new Checker(log, "AlloyRenderer.DbOrderSelfCheck");
        DbSetChanged();
        _dbOrderGen = DbSetGen - 1;
        int live = DbOrder();
        check.Expect(live == slots.Length,
                     $"the order holds the {slots.Length} slot(s) the caller seated and nothing else ({live})");

        int found = 0;
        for (int k = 0; k < _orderCount; k++)
        {
            int i = _order[k];
            for (int s = 0; s < slots.Length; s++) if (slots[s] == i) { found++; break; }
        }
        check.Expect(found == slots.Length,
                     $"every seated DB slot is in the order exactly once ({found} of {slots.Length})");

        // The order is grouped by class, and each class's range holds only its own.
        bool grouped = true, ranged = true;
        byte last = 0;
        for (int k = 0; k < _orderCount; k++)
        {
            byte c = _oCls[_order[k]];
            if (c < last) grouped = false;
            last = c;
        }
        for (int c = 0; c < AlloyClasses.Count; c++)
            for (int k = _clsStart[c]; k < _clsEnd[c]; k++)
                if (_oCls[_order[k]] != c) ranged = false;
        check.Expect(grouped, "the order walks grouped by class, so each pass owns a contiguous run");
        check.Expect(ranged, "...and each class's range holds only that class's slots");

        int covered = 0;
        for (int c = 0; c < AlloyClasses.Count; c++) covered += _clsEnd[c] - _clsStart[c];
        check.Expect(covered == _orderCount, "the class ranges cover the order exactly once over");
        for (int s = 0; s < slots.Length && s < wantCls.Length; s++)
            check.Expect(_oCls[slots[s]] == wantCls[s], $"slot {s} kept the class its recipe gave it");

        // Chunked persistent-buffer growth avoids reallocating on every incremental slot arrival.
        check.Expect(NextRecordOwnCap(0, 0) == 0
                     && NextRecordOwnCap(1, 0) == RecOwnCapChunk
                     && NextRecordOwnCap(RecOwnCapChunk, RecOwnCapChunk) == RecOwnCapChunk
                     && NextRecordOwnCap(RecOwnCapChunk + 1, RecOwnCapChunk) == RecOwnCapChunk * 2
                     && NextRecordOwnCap(MaxOwned, MaxOwned - 10) == MaxOwned,
                     "NextRecordOwnCap grows in fixed chunks and clamps at MaxOwned");

        // Snapshot full radix output, then run a DynOnly incremental merge rebuild and verify bit-for-bit parity.
        int[] fullOrder = new int[_orderCount];
        int[] fullRank = new int[slots.Length];
        int[] fullStart = new int[AlloyClasses.Count];
        int[] fullEnd = new int[AlloyClasses.Count];
        int fullLit = _litCount;
        int fullSkin = _skinCount;
        Array.Copy(_order, fullOrder, _orderCount);
        for (int s = 0; s < slots.Length; s++) fullRank[s] = _orderRank[slots[s]];
        Array.Copy(_clsStart, fullStart, AlloyClasses.Count);
        Array.Copy(_clsEnd, fullEnd, AlloyClasses.Count);

        // A mover-only edge (DbSetChanged(world: false)) must hit the cached-static merge path and refresh order
        // ranks and _dynList without triggering an AreaGrid rebuild (_visIndexGen stays put).
        int idxGenBefore = _visIndexGen;
        int dynVisBefore = _gridOrder.VisDynGen;
        long fastBefore = _orderSort.DynFastRebuilds;
        DbSetChanged(world: false);
        int liveMover = DbOrder();
        bool orderParity = liveMover == fullOrder.Length && _litCount == fullLit && _skinCount == fullSkin;
        for (int k = 0; orderParity && k < liveMover; k++) orderParity &= _order[k] == fullOrder[k];
        for (int s = 0; orderParity && s < slots.Length; s++) orderParity &= _orderRank[slots[s]] == fullRank[s];
        for (int c = 0; orderParity && c < AlloyClasses.Count; c++)
            orderParity &= _clsStart[c] == fullStart[c] && _clsEnd[c] == fullEnd[c];
        check.Expect(liveMover == slots.Length && _visIndexGen == idxGenBefore && _gridOrder.VisDynGen == dynVisBefore + 1
                     && _orderSort.DynFastRebuilds == fastBefore + 1 && orderParity,
                     "a mover-only order rebuild uses the cached-static linear merge with exact parity and skips AreaGrid rebuild");

        // Invalidating static order keys forces a fresh static cache build rather than reusing stale static keys.
        long fastBeforeInval = _orderSort.DynFastRebuilds;
        InvalidateStaticOrder();
        DbSetChanged(world: false);
        int liveAfterInval = DbOrder();
        check.Expect(liveAfterInval == slots.Length && _orderSort.DynFastRebuilds == fastBeforeInval && _orderSort.StaticValid,
                     "InvalidateStaticOrder bypasses the cached-static fast path and refreshes the static cache");
        return check.Ok;
    }

    /// <summary>Off-device: <see cref="OrderIndexMode.RankOnly"/> reclassifications (both mover-only cached-static
    /// merges and full-radix static+mover reclassifications, plus the fallback <see cref="RefreshOrderRank"/>) keep
    /// <see cref="_dynList"/> strictly ordered by <see cref="_orderRank"/> so <see cref="RoutePartsFromCache"/>'s
    /// <c>UseDynFastRoute</c> never drops or misroutes <c>Opaque</c>/<c>Cutout</c> movers.</summary>
    internal static bool DbRankOnlyDynRouteSelfCheck(ExtenderLog log, int[] moverSlots, int[] staticSlots)
    {
        var check = new Checker(log, "AlloyRenderer.DbRankOnlyDynRouteSelfCheck");
        if (moverSlots.Length < 4 || staticSlots.Length < 2)
        {
            check.Expect(false, "fixture supplied fewer than 4 movers and 2 statics");
            return false;
        }
        int total = moverSlots.Length + staticSlots.Length;
        var savedCls = new byte[total];
        for (int k = 0; k < moverSlots.Length; k++) savedCls[k] = _oCls[moverSlots[k]];
        for (int k = 0; k < staticSlots.Length; k++) savedCls[moverSlots.Length + k] = _oCls[staticSlots[k]];
        DbId savedScene = _dbPassScene;
        bool savedFrustumOk = _passFrustumOk;

        static bool DynListMatchesOrder(int expectedMovers)
        {
            if (_dynN != expectedMovers) return false;
            int prevRank = -1;
            int di = 0;
            for (int k = 0; k < _orderCount; k++)
            {
                int s = _order[k];
                if (!IsMover(s)) continue;
                if (di >= _dynN || _dynList[di] != s) return false;
                int rank = _orderRank[s];
                if (rank != k || rank <= prevRank) return false;
                prevRank = rank;
                di++;
            }
            return di == _dynN;
        }

        var cacheSlot = new BatchCacheSlot
        {
            Valid = true,
            FullAreaStatic = true,
            UseDynFastRoute = true,
        };

        bool VerifyFastRoute(int[] movers, int[] statics, int uncachedStaticSlot, out string why)
        {
            cacheSlot.UncachedStaticOcCount = uncachedStaticSlot >= 0 ? 1 : 0;
            if (uncachedStaticSlot >= 0) cacheSlot.UncachedStaticOc[0] = uncachedStaticSlot;
            Span<int> dynFrom = stackalloc int[StaticCacheBuckets];
            Span<int> dynTo = stackalloc int[StaticCacheBuckets];
            RoutePartsFromCache(cacheSlot, dynFrom, dynTo, out int dynOcCount);

            int expectedOc = 0;
            for (int k = 0; k < movers.Length; k++)
                if (_oCls[movers[k]] <= (byte)AlloyClass.Cutout) expectedOc++;
            if (uncachedStaticSlot >= 0 && _oCls[uncachedStaticSlot] <= (byte)AlloyClass.Cutout) expectedOc++;
            if (dynOcCount != expectedOc)
            {
                why = $"uc={uncachedStaticSlot} dynOcCount={dynOcCount} expected={expectedOc} clsEnd=[{_clsEnd[0]},{_clsEnd[1]}] dynN={_dynN}";
                return false;
            }

            for (int k = 0; k < movers.Length; k++)
            {
                int s = movers[k];
                byte want = _oCls[s];
                if (want > (byte)AlloyClass.Cutout) continue;
                bool found = false;
                for (int r = 0; r < dynOcCount; r++)
                    if (_pass[r] == s && _passCls[r] == want) { found = true; break; }
                if (!found) { why = $"uc={uncachedStaticSlot} missing mover slot={s} want={want} rank={_orderRank[s]}"; return false; }
            }
            if (uncachedStaticSlot >= 0 && _oCls[uncachedStaticSlot] <= (byte)AlloyClass.Cutout)
            {
                bool found = false;
                byte want = _oCls[uncachedStaticSlot];
                for (int r = 0; r < dynOcCount; r++)
                    if (_pass[r] == uncachedStaticSlot && _passCls[r] == want) { found = true; break; }
                if (!found) { why = $"uc={uncachedStaticSlot} missing static slot want={want} rank={_orderRank[uncachedStaticSlot]}"; return false; }
            }
            _ = statics;
            why = "ok";
            return true;
        }

        try
        {
            _dbPassScene = SceneDb.ObjScene[SceneDb.PartObj[_oDbPart[moverSlots[0]]].Index];
            _passFrustumOk = false;

            // Baseline FullGrid build: 2 Opaque movers, 1 Cutout mover, 1 Blended mover + 2 Opaque/Cutout statics.
            _oCls[moverSlots[0]] = (byte)AlloyClass.Opaque;
            _oCls[moverSlots[1]] = (byte)AlloyClass.Opaque;
            _oCls[moverSlots[2]] = (byte)AlloyClass.Cutout;
            _oCls[moverSlots[3]] = (byte)AlloyClass.Blended;
            _oCls[staticSlots[0]] = (byte)AlloyClass.Opaque;
            _oCls[staticSlots[1]] = (byte)AlloyClass.Cutout;
            DbSetChanged(world: true);
            DbOrder();
            check.Expect(DynListMatchesOrder(moverSlots.Length),
                         "baseline FullGrid order builds _dynList strictly ordered by _orderRank");

            // Case 1: RankOnly mover-only reclassification (hits cached-static linear merge).
            // Reclassify earliest Opaque mover -> Blended, second Opaque -> Cutout, Blended -> Opaque.
            int earliestOpaque = _dynList[0];
            int secondOpaque = _dynList[1];
            int blendedMover = _dynList[3];
            _oCls[earliestOpaque] = (byte)AlloyClass.Blended;
            _oCls[secondOpaque] = (byte)AlloyClass.Cutout;
            _oCls[blendedMover] = (byte)AlloyClass.Opaque;
            long fastBefore = _orderSort.DynFastRebuilds;
            int visOrderBefore = _gridOrder.VisOrderGen;
            int visDynBefore = _gridOrder.VisDynGen;
            DbSetGen++;
            DbOrder();
            check.Expect(_orderSort.DynFastRebuilds == fastBefore + 1
                         && _gridOrder.VisOrderGen == visOrderBefore + 1
                         && _gridOrder.VisDynGen == visDynBefore
                         && DynListMatchesOrder(moverSlots.Length),
                         "mover-only RankOnly reclassification reuses cached static keys, avoids AreaGrid re-query, and keeps _dynList sorted by _orderRank");
            bool r1a = VerifyFastRoute(moverSlots, staticSlots, -1, out string w1a);
            bool r1b = VerifyFastRoute(moverSlots, staticSlots, staticSlots[0], out string w1b);
            check.Expect(r1a && r1b,
                         $"RoutePartsFromCache (ucN==0 and ucN>0) routes all remaining Opaque/Cutout movers with exact classes after mover-only RankOnly ({w1a}; {w1b})");

            // Case 2: RankOnly full packed-key radix (static + mover reclassification, e.g. streaming textures landing).
            int nextOpaque = _dynList[0];
            _oCls[nextOpaque] = (byte)AlloyClass.Blended;
            _oCls[earliestOpaque] = (byte)AlloyClass.Opaque;
            _oCls[staticSlots[1]] = (byte)AlloyClass.Opaque;
            InvalidateStaticOrder();
            long fastBeforeFull = _orderSort.DynFastRebuilds;
            DbSetGen++;
            DbOrder();
            check.Expect(_orderSort.DynFastRebuilds == fastBeforeFull && DynListMatchesOrder(moverSlots.Length),
                         "static+mover RankOnly reclassification rebuilds _dynList in _orderRank order on the full radix path");
            bool r2a = VerifyFastRoute(moverSlots, staticSlots, -1, out string w2a);
            bool r2b = VerifyFastRoute(moverSlots, staticSlots, staticSlots[0], out string w2b);
            check.Expect(r2a && r2b,
                         $"RoutePartsFromCache routes every Opaque/Cutout mover after static+mover RankOnly reclassification ({w2a}; {w2b})");

            // Case 3: Fallback RefreshOrderRank keeps _dynList aligned with _order after an out-of-order class change.
            _dynList[0] = nextOpaque;
            _dynList[moverSlots.Length - 1] = earliestOpaque;
            RefreshOrderRank();
            check.Expect(DynListMatchesOrder(moverSlots.Length),
                         "RefreshOrderRank refreshes _dynList in _orderRank order on the fallback radix path");
        }
        finally
        {
            for (int k = 0; k < moverSlots.Length; k++) _oCls[moverSlots[k]] = savedCls[k];
            for (int k = 0; k < staticSlots.Length; k++) _oCls[staticSlots[k]] = savedCls[moverSlots.Length + k];
            _dbPassScene = savedScene;
            _passFrustumOk = savedFrustumOk;
            InvalidateStaticOrder();
            DbSetChanged(world: true);
            DbOrder();
        }
        return check.Ok;
    }

    /// <summary>Slots seated, released and refused for want of resident geometry since arming -- the feed's
    /// period line, so a hole is a number rather than an absence.</summary>
    internal static int _dbSeated, _dbReleased, _dbNoRange;
    /// <summary>Whole-table revokes that stood down because the slot space is the feed's. Counted so a DB
    /// session that is tearing down every frame is visible rather than merely slow.</summary>
    internal static int _dbRevokeAll;

    internal static string DbTableNote()
        => $"db: seated {_dbSeated} released {_dbReleased} no-geometry {_dbNoRange} live {_ownLive}"
         + (_capacitySpill > 0 ? $" SPILLED {_capacitySpill}" : "") + _churn.Note();

    private static readonly OrderChurnState _churn = new();
    private static readonly ContentSpillState _contentSpill = new();
    private static readonly PltSlotSetState _pltSlots = new();
    private static readonly PltSlotSetState _footprintSlots = new();

    /// <summary>The most triangles one <see cref="FootprintOverrideAt"/> tests. A mesh that does not fit what is left is
    /// passed over, so content tagging huge meshes costs a footfall a bounded walk and at worst the automatic print.</summary>
    private const int FootprintTriBudget = 16384;

    /// <summary>Material <c>CxFootprints</c> override on the highest upward-facing ground surface directly under
    /// <paramref name="footWorld"/> (within <see cref="Weather.TrackZTol"/> vertically), or <see cref="FootprintMode.Auto"/>
    /// when no live part in the scene carries an explicit override there. Zero-cost when no part overrides.</summary>
    internal static FootprintMode FootprintOverrideAt(Vector3 footWorld)
    {
        if (_footprintSlots.Count == 0) return FootprintMode.Auto;
        int budget = FootprintTriBudget;
        FootprintMode bestMode = FootprintMode.Auto;
        float bestZ = float.NegativeInfinity;
        float zLo = footWorld.Z - Weather.TrackZTol, zHi = footWorld.Z + Weather.TrackZTol;
        for (int k = 0; k < _footprintSlots.Count; k++)
        {
            int slot = _footprintSlots.Slots[k];
            int part = _oDbPart[slot];
            if (part < 0 || !SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part]) continue;
            int o = SceneDb.PartObj[part].Index;
            if ((uint)o >= (uint)SceneDb.ObjFlags.Length) continue;
            ObjFlag of = SceneDb.ObjFlags[o];
            bool fx = ((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0;
            if ((of & ObjFlag.Tile) == 0 && (fx || CreaturePart(slot))) continue;
            ref Box b = ref _oBox[slot];
            if (footWorld.X < b.Min.X || footWorld.X > b.Max.X || footWorld.Y < b.Min.Y || footWorld.Y > b.Max.Y
                || zHi < b.Min.Z || zLo > b.Max.Z)
                continue;
            Mdl.MeshDef? mesh = SceneDb.PartMeshDef[part];
            if (mesh == null || mesh.Positions.Length == 0 || mesh.Indices.Length < 3) continue;
            int tris = mesh.Indices.Length / 3;
            if (tris > budget) continue;
            budget -= tris;
            if (TryVerticalHitZ(mesh, in SceneDb.PartWorld[part], footWorld.X, footWorld.Y, zLo, zHi, out float hitZ)
                && hitZ > bestZ)
            {
                bestZ = hitZ;
                bestMode = _oParam[slot].Footprints;
            }
        }
        return bestMode;
    }

    /// <summary>Highest upward-facing triangle intersection along the vertical segment
    /// <c>(x, y, zHi) -> (x, y, zLo)</c> on <paramref name="mesh"/> placed by <paramref name="world"/>.</summary>
    private static bool TryVerticalHitZ(Mdl.MeshDef mesh, in Matrix4x4 world, float x, float y, float zLo, float zHi, out float bestZ)
    {
        bestZ = float.NegativeInfinity;
        if (!Matrix4x4.Invert(world, out Matrix4x4 inv)) return false;
        Vector3 ro = Vector3.Transform(new Vector3(x, y, zHi), inv);
        Vector3 re = Vector3.Transform(new Vector3(x, y, zLo), inv);
        Vector3 rd = re - ro;
        ReadOnlySpan<Vector3> pos = mesh.Positions;
        ReadOnlySpan<uint> idx = mesh.Indices;
        bool hit = false;
        for (int i = 0; i + 2 < idx.Length; i += 3)
        {
            uint i0 = idx[i], i1 = idx[i + 1], i2 = idx[i + 2];
            if (i0 >= (uint)pos.Length || i1 >= (uint)pos.Length || i2 >= (uint)pos.Length) continue;
            Vector3 v0 = pos[(int)i0], e1 = pos[(int)i1] - v0, e2 = pos[(int)i2] - v0;
            Vector3 h = Vector3.Cross(rd, e2);
            float det = Vector3.Dot(e1, h);
            if (MathF.Abs(det) < 1e-7f) continue;
            float invDet = 1f / det;
            Vector3 s = ro - v0;
            float u = invDet * Vector3.Dot(s, h);
            if (u < 0f || u > 1f) continue;
            Vector3 q = Vector3.Cross(s, e1);
            float v = invDet * Vector3.Dot(rd, q);
            if (v < 0f || u + v > 1f) continue;
            float t = invDet * Vector3.Dot(e2, q);
            if (t < 0f || t > 1f) continue;
            Vector3 wn = Vector3.TransformNormal(Vector3.Cross(e1, e2), world);
            float lenSq = wn.LengthSquared();
            if (lenSq < 1e-12f || wn.Z * wn.Z <= 0.25f * lenSq) continue;
            float hz = zHi + t * (zLo - zHi);
            if (hz > bestZ) { bestZ = hz; hit = true; }
        }
        return hit;
    }
    private static readonly PltSlotSetState _moverSlots = new();

    /// <summary>Compact dense set of seated DB slots whose diffuse texture is <see cref="TexKind.Plt"/> or still
    /// <see cref="TexKind.Auto"/>, so PLT colour/palette writes never walk non-PLT world geometry.</summary>
    private sealed class PltSlotSetState
    {
        public readonly int[] Index = Minus1(new int[MaxOwned]);
        public readonly int[] Slots = new int[MaxOwned];
        public int Count;

        public void Set(int slot, bool track)
        {
            int idx = Index[slot];
            if (track)
            {
                if (idx >= 0) return;
                Index[slot] = Count;
                Slots[Count++] = slot;
            }
            else if (idx >= 0)
            {
                int last = Slots[--Count];
                if (idx != Count) { Slots[idx] = last; Index[last] = idx; }
                Index[slot] = -1;
            }
        }

        public void Clear()
        {
            for (int k = 0; k < Count; k++) Index[Slots[k]] = -1;
            Count = 0;
        }
    }

    /// <summary>Seated DB slots whose <see cref="ContentTable"/> allocation spilled, recovered once space frees.</summary>
    private sealed class ContentSpillState
    {
        public readonly int[] Index = Minus1(new int[MaxOwned]);
        public readonly int[] Slots = new int[MaxOwned];
        public int Count;
        public long LastFreeSerial = -1;

        public void Set(int slot, bool spilled)
        {
            int idx = Index[slot];
            if (spilled)
            {
                if (idx >= 0) return;
                Index[slot] = Count;
                Slots[Count++] = slot;
            }
            else if (idx >= 0)
            {
                int last = Slots[--Count];
                if (idx != Count) { Slots[idx] = last; Index[last] = idx; }
                Index[slot] = -1;
            }
        }
    }

    /// <summary>What moved the slot set this period: order rebuilds and their cost, and the seats and releases
    /// behind them split static/mover, with the objects that churned most.</summary>
    private sealed class OrderChurnState
    {
        internal int StaticSetGen = 1;
        internal int TileSetGen = 1;
        internal int Rebuilds, Static, Mover;
        internal long Ticks, IndexTicks;
        private readonly int[] _byObj = new int[SceneDb.MaxObjects];

        /// <summary>Was the slot's tenant a static object when it was seated? Read back at the release, when
        /// the object row may already be dead or recycled.</summary>
        private readonly bool[] _static = new bool[MaxOwned];
        private readonly bool[] _tileStatic = new bool[MaxOwned];
        private readonly bool[] _staticTile = new bool[MaxOwned];

        /// <summary>Count one seat; true when the part belongs to a static object, or to none that can be named,
        /// which is treated as the world. <paramref name="tileStatic"/> tracks <see cref="ObjFlag.Tile"/> or
        /// <see cref="ObjFlag.Static"/> membership for <see cref="StaticDbSetGen"/>.</summary>
        internal bool Seat(int slot, int part, out bool tileStatic)
        {
            DbId o = SceneDb.PartObj[part];
            bool valid = SceneDb.Objects.Valid(o);
            ObjFlag flags = valid ? SceneDb.ObjFlags[o.Index] : ObjFlag.None;
            bool world = !valid || (flags & ObjFlag.Static) != 0;
            tileStatic = valid && (flags & (ObjFlag.Tile | ObjFlag.Static)) != 0;
            bool staticTile = valid && (flags & (ObjFlag.Tile | ObjFlag.Static)) == (ObjFlag.Tile | ObjFlag.Static)
                              && !TileHlod.IsProxyPart(part);
            if (valid) _byObj[o.Index]++;
            _static[slot] = world;
            _tileStatic[slot] = tileStatic;
            _staticTile[slot] = staticTile;
            if (staticTile) TileSetGen++;
            return Count(world);
        }

        /// <summary>Count one release, by the static-ness its seat recorded.</summary>
        internal bool Release(int slot, int part, out bool tileStatic)
        {
            DbId o = SceneDb.PartObj[part];
            if (SceneDb.Objects.Valid(o)) _byObj[o.Index]++;
            tileStatic = _tileStatic[slot];
            _tileStatic[slot] = false;
            if (_staticTile[slot])
            {
                _staticTile[slot] = false;
                TileSetGen++;
            }
            return Count(_static[slot]);
        }

        private bool Count(bool world)
        {
            if (world) Static++; else Mover++;
            return world;
        }

        internal string Note()
        {
            Span<int> top = stackalloc int[3];
            top.Fill(-1);
            for (int o = 0; o < _byObj.Length; o++)
            {
                int c = _byObj[o];
                if (c == 0) continue;
                for (int t = 0; t < top.Length; t++)
                {
                    if (top[t] >= 0 && _byObj[top[t]] >= c) continue;
                    for (int u = top.Length - 1; u > t; u--) top[u] = top[u - 1];
                    top[t] = o;
                    break;
                }
            }
            var sb = new System.Text.StringBuilder(
                $"; order rebuilt {Rebuilds}x ({Ticks * 1000.0 / System.Diagnostics.Stopwatch.Frequency:F1} ms, index "
                + $"{IndexTicks * 1000.0 / System.Diagnostics.Stopwatch.Frequency:F1}) "
                + $"off {Static} static / {Mover} mover seat+release(s), most:");
            foreach (int o in top)
                if (o >= 0)
                    sb.Append($" '{SceneDb.ObjSeamModelName[o]}' x{_byObj[o]} flags={SceneDb.ObjFlags[o]}");
            Rebuilds = Static = Mover = 0; Ticks = IndexTicks = 0;
            Array.Clear(_byObj);
            return sb.ToString();
        }
    }
}
