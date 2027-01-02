using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>The TEXTURE and material-parameter half of the Aurora seam: the <see cref="SeamBridge"/> entries
/// standing in for <c>Gob::SetTextureAttributes</c> @0x43f9d0, <c>SetOverrideTextureFilter</c> @0x43b600 and
/// <c>SetMaterialParam</c> @0x43cb20, over <see cref="TexRegistry"/> and <see cref="DrawRecipe"/>. Each is
/// change-driven: it writes a column and marks the records that read it, never per frame.</summary>
internal static partial class TexSeam
{
    private static ExtenderLog? _log;

    /// <summary>Point every bridge entry at its implementation. Called from <c>SeamService.Initialize</c>,
    /// beside the other streams' assignments.</summary>
    internal static void Wire(ExtenderLog log)
    {
        _log = log;
        SeamBridge.SetTextureAttributes = TextureAttributes;
        SeamBridge.SetTextureFilterOverride = FilterOverride;
        SeamBridge.SetMaterialParam = MaterialParam;
    }

    // ---- textures ----
    //
    // ReplaceTexture / RestoreTexture / SetEnvironmentMap are NOT here. ObjectSlots reaches ObjectTex (and,
    // for the PLT form's layer rows, PltColors.SetRows) directly, so a bridge entry for them would be a
    // delegate nothing calls -- a refusal counter that can never fire and a second place to look. The
    // round-trip they have to satisfy is still checked below, against the real ObjectTex.

    /// <summary><c>Gob::SetTextureAttributes(texName, txiName)</c>. <b><paramref name="txiName"/> is a RESREF,
    /// not inline text</b>: <c>CAurTextureBasic::Init</c> @0x488940 does <c>AurResGet(txiName, ".txi")</c> and
    /// parses it. Alloy honours the sampler keys <c>clamp</c>, <c>filter</c> and <c>mipmap</c>, names the rest
    /// once, returns non-zero when the object HAS that texture, and marks only the asking object's records.</summary>
    private static int TextureAttributes(DbId obj, string? texName, string? txiName)
    {
        if (!SceneDb.Objects.Valid(obj) || string.IsNullOrEmpty(txiName)) return 0;
        string? txi = Txi(txiName!);
        if (txi == null)
        {
            _txiMissing++;
            if (_unhandledOnce.Add("res:" + txiName))
                _log?.Always($"TexSeam: SetTextureAttributes(\"{texName}\", \"{txiName}\") names a .txi resource "
                           + "that is not in the resource tables -- nothing is applied");
            return 0;
        }
        _txiCalls++;
        Parse(txi, out bool? clamp, out bool? nearest, out bool? mipmap, out string? unknown);
        if (unknown != null)
        {
            // Counted per distinct KEY, not per call: one GUI texture pack is applied to every GUI texture,
            // and 282 copies of one unmodelled field is one gap, not 282.
            if (_unhandledOnce.Add(unknown))
            {
                _unhandled++;
                _log?.Always($"TexSeam: {txiName}.txi names \"{unknown}\", which is not sampler state Alloy's "
                           + "registry models -- that key is IGNORED (clamp, filter and mipmap are honoured). "
                           + "Nothing else about the texture changes");
            }
        }
        var v = new SamplerApply { TexName = texName, Clamp = clamp, Nearest = nearest, Mipmap = mipmap };
        _txiApplied += PartSlots.ForEach(obj, -1, grafts: false, ref v);
        return v.Hits > 0 ? 1 : 0;   // the engine's own answer: it found textures, not that a field took
    }

    /// <summary>One slot's sampler state, from the <c>.txi</c>. <see cref="Hits"/> counts the textures the
    /// name matched, which is what the engine answers on; the return counts the ones that took.</summary>
    private struct SamplerApply : IPartSlots
    {
        internal string? TexName;
        internal bool? Clamp, Nearest, Mipmap;
        internal int Hits;

        public int At(int p, int slot)
        {
            TexId id = SceneDb.PartTex(p, slot);
            if (id.IsNull) return 0;
            if (!string.IsNullOrEmpty(TexName)
                && !string.Equals(TexRegistry.ResrefOf(id), TexName, StringComparison.OrdinalIgnoreCase)) return 0;
            Hits++;
            if (!TexRegistry.RequestSampler(id, Clamp, Nearest, Mipmap)) return 0;
            SceneDb.TouchPart(p, Dirty.Texture);
            return 1;
        }

        public void Done(DbId obj, int changed) { if (changed > 0) SceneDb.Touch(obj, Dirty.Texture); }
    }

    /// <summary>The text of the <c>.txi</c> resource named <paramref name="name"/>, or null. Game thread: it
    /// reads the engine's resource tables, which is where <c>AurResGet</c> read it too.</summary>
    private static string? Txi(string name)
    {
        if (_txiCache.TryGetValue(name, out string? had)) return had;
        string? text = TexRegistry.ReadResourceText(name, TxiResType);
        _txiCache[name] = text;
        return text;
    }
    /// <summary>The module edge: a server's <c>.txi</c> must not be shadowed by the previous module's answer.</summary>
    internal static void ModuleEdge() => _txiCache.Clear();
    /// <summary>A server's override changed which <c>.txi</c> <paramref name="name"/> resolves to: the next apply reads it.</summary>
    internal static void ForgetTxi(string name) => _txiCache.Remove(name);
    /// <summary><c>CResHelper&lt;CResTXI, 2022&gt;</c>.</summary>
    private const ushort TxiResType = 2022;   // not-an-offset: restype id (TXI)
    private static readonly Dictionary<string, string?> _txiCache = new(StringComparer.OrdinalIgnoreCase);

    /// <summary><c>Gob::SetOverrideTextureFilter</c>: nearest rather than linear on every texture of the object.
    /// Vanilla scoped it to the part's material; this sets the shared registry slot, so every user of the texture
    /// in either pass follows, and the first call is named with its caller chain.</summary>
    private static void FilterOverride(DbId obj, bool on)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        if (_unhandledOnce.Add("SetOverrideTextureFilter"))
            _log?.Always($"TexSeam: SetOverrideTextureFilter({on}) reached on o={obj.Value} model='{SceneDb.ObjSeamModelName[obj.Index]}' "
                       + $"by {SeamCallers.Chain(4)} -- applied to the SHARED texture, so every GUI and world user of it changes");
        var v = new FilterApply { On = on };
        PartSlots.ForEach(obj, -1, grafts: false, ref v);
    }

    /// <summary>The nearest/linear override on one slot. Only the PART is marked: the sampler lives on the
    /// shared registry slot, so no record of the object has to be re-derived for it.</summary>
    private struct FilterApply : IPartSlots
    {
        internal bool On;

        public int At(int p, int slot)
        {
            TexId id = SceneDb.PartTex(p, slot);
            if (id.IsNull || !TexRegistry.RequestSampler(id, null, On, null)) return 0;
            SceneDb.TouchPart(p, Dirty.Texture);
            return 1;
        }

        public void Done(DbId obj, int changed) { }
    }

    /// <summary>The object record is going: drop the state kept beside it. A <see cref="DbId"/> index is
    /// RECYCLED, and neither the PLT colour rows nor a material-param override is derived from what the next
    /// tenant sets, so without this edge a new creature inherits the dead one's skin, hair and armour colours.
    /// Called from <c>ObjectSlots.ReleaseRecord</c>, beside the other per-record frees.</summary>
    internal static void ObjectDied(DbId obj)
    {
        PltColors.Free(obj);
        MaterialParams.Forget(obj);
        Spills.Died(obj);
        if ((uint)obj.Index < SceneDb.MaxObjects) SceneDb.ObjEnvMap[obj.Index] = null;
    }

    /// <summary>A <c>.txi</c> fragment, for the three keys that are sampler state. False with
    /// <paramref name="unknown"/> set when it names something else -- which is reported, not ignored.</summary>
    internal static bool Parse(string attrs, out bool? clamp, out bool? nearest, out bool? mipmap, out string? unknown)
    {
        clamp = nearest = mipmap = null; unknown = null;
        if (string.IsNullOrEmpty(attrs)) return true;
        byte[] utf8 = Encoding.UTF8.GetBytes(attrs);
        if (!RustHost.P18SaTexSeamParseTxiAttrs(utf8, out RustSaTxiSamplerParse r)) return false;
        if (r.Clamp >= 0) clamp = r.Clamp != 0;
        if (r.Nearest >= 0) nearest = r.Nearest != 0;
        if (r.Mipmap >= 0) mipmap = r.Mipmap != 0;
        if (r.Ok == 0 && r.UnknownLen > 0)
            unknown = Encoding.UTF8.GetString(utf8, (int)r.UnknownStart, (int)r.UnknownLen);
        return r.Ok != 0;
    }

    private static long _unhandled, _txiMissing, _txiApplied, _txiCalls;
    private static readonly HashSet<string> _unhandledOnce = new(StringComparer.OrdinalIgnoreCase);

    // ---- material parameters ----

    /// <summary><c>Gob::SetMaterialParam</c>. The arguments are the engine's, in the engine's order:
    /// <paramref name="paramName"/> is matched against each parameter's name, <paramref name="value"/> is the
    /// new value (<b>empty resets it</b> to the material's declared default), and
    /// <paramref name="materialFilter"/> restricts it to parts whose <c>.mtr</c> is named that.</summary>
    private static void MaterialParam(DbId obj, string? paramName, string? value, string? materialFilter)
        => MaterialParams.Set(obj, paramName, value, materialFilter, _log);

    internal static string Note()
        => (_txiCalls + _txiMissing == 0 ? ""
            : $"txi: {_txiCalls} call(s), {_txiApplied} sampler change(s), {_unhandled} distinct key(s) IGNORED"
              + (_txiMissing == 0 ? "" : $", {_txiMissing} resource(s) MISSING") + "; ")
         + MaterialParams.Note();

    /// <summary>Off-device: a replace followed by a restore round-trips a part's texture id, the PLT form
    /// carries its rows, and the <c>.txi</c> parse keeps what it can and names what it cannot.</summary>
    internal static unsafe bool SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexSeam.SelfCheck: {what}");
        }

        Expect(Parse("clamp 1\nfilter 0\nmipmap 1", out bool? c, out bool? n, out bool? m, out _)
            && c == true && n == true && m == true, "\"clamp 1 / filter 0 / mipmap 1\" did not parse");
        Expect(Parse("clamp 0", out c, out _, out _, out _) && c == false, "\"clamp 0\" is not false");
        Expect(!Parse("proceduretype cycle", out _, out _, out _, out string? un) && un == "proceduretype",
            "an unmodelled .txi key was not reported");
        Expect(Parse("", out c, out n, out m, out _) && c == null && n == null && m == null,
            "an empty fragment claimed a key");

        // A real object with one part, so the round-trip runs through the production columns.
        DbId obj = SceneDb.Objects.Alloc();
        Expect(!obj.IsNull, "the object table would not allocate");
        if (obj.IsNull) return ok;
        DbId part = SceneDb.Parts.Alloc();
        Expect(!part.IsNull, "the part table would not allocate");
        if (part.IsNull) { SceneDb.Objects.Free(obj); return ok; }
        int p = part.Index;
        int svFirst = SceneDb.ObjPartFirst[obj.Index], svCount = SceneDb.ObjPartCount[obj.Index];
        SceneDb.ObjPartFirst[obj.Index] = p;
        SceneDb.ObjPartCount[obj.Index] = 1;
        SceneDb.PartObj[p] = obj;
        for (int t = 0; t < 4; t++) SceneDb.PartTexId[p * 4 + t] = 0;
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();

        Expect(SceneDb.PartTexId[p * 4] == 0, "the part did not start with no override");
        Expect(ObjectTex.Replace(obj, null, "cx_selfcheck_swap") == 1, "a whole-object replace did not report a hit");
        int after = SceneDb.PartTexId[p * 4];
        Expect(after != 0, "the replace left no override on the part");
        Expect(string.Equals(TexRegistry.ResrefOf(new TexId((uint)after)), "cx_selfcheck_swap",
                             StringComparison.Ordinal),
            "the override does not name the texture that was asked for");
        Expect((SceneDb.Objects.DirtyAt(obj.Index) & Dirty.Texture) != 0, "the replace did not mark the object");

        // ...and a replace that names the WRONG current texture must not take.
        Expect(ObjectTex.Replace(obj, "cx_selfcheck_other", "cx_selfcheck_third") == 0,
            "a replace matched a part whose texture is named something else");
        Expect(SceneDb.PartTexId[p * 4] == after, "a refused replace changed the override anyway");
        // ...nor one that names the override: the engine matches the model's own name, never the swap's.
        Expect(ObjectTex.Replace(obj, "cx_selfcheck_swap", "cx_selfcheck_third") == 0,
            "a replace matched the override's name rather than the model's");

        Expect(ObjectTex.Restore(obj) == 1, "the restore did not report a hit");
        Expect(SceneDb.PartTexId[p * 4] == 0,
            "RESTORE did not round-trip the part's texture id back to the model's own");
        Expect(ObjectTex.Restore(obj) == 0, "a second restore found something to undo");

        // ...a replace carrying rows pins them on the part it swapped, and they win over the object's.
        Span<int> partRows = stackalloc int[SceneDb.PltLayers];
        for (int l = 0; l < SceneDb.PltLayers; l++) partRows[l] = (l << 8) | 5;
        Expect(ObjectTex.Replace(obj, null, "cx_selfcheck_plt", rows: partRows) == 1, "a replace with rows missed");
        Expect(SceneDb.PartPltOwn[p] && SceneDb.PartPltRow[p * SceneDb.PltLayers + 2] == (2 << 8 | 5),
            "the replace's rows did not land on the part it swapped");
        Expect(ObjectTex.Restore(obj) == 1 && !SceneDb.PartPltOwn[p], "a restore left the part's own rows in place");

        // ...and the death edge: a recycled object index must not inherit the dead tenant's PLT colours.
        Span<int> rows = stackalloc int[SceneDb.PltLayers];
        for (int l = 0; l < SceneDb.PltLayers; l++) rows[l] = l * 7 + 3;
        PltColors.SetRows(obj, rows);
        MaterialParams.Set(obj, "CxRoughness", "0.25", null, null);
        for (int l = 0; l < SceneDb.PltLayers; l++)
            Expect(PltColors.Row(obj, l) == l * 7 + 3, $"the PLT scheme's row {l} did not land");
        ObjectDied(obj);
        for (int l = 0; l < SceneDb.PltLayers; l++)
            Expect(PltColors.Row(obj, l) == 0,
                $"row {l} survived the object's death -- the next tenant of this index inherits its colours");
        var leftover = new ParamRow();
        MaterialParams.Apply(obj, ref leftover);
        Expect(leftover.Ext.Ext0.Y == 0f, "a material-param override survived the object's death");

        SceneDb.ObjPartFirst[obj.Index] = svFirst;
        SceneDb.ObjPartCount[obj.Index] = svCount;
        SceneDb.Parts.Free(part);
        SceneDb.Objects.Free(obj);
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        ok &= MaterialParams.SelfCheck(log);
        ok &= EnvMapCheck(log);
        log.Info(ok ? "TexSeam.SelfCheck: passed" : "TexSeam.SelfCheck: FAILED");
        return ok;
    }

    /// <summary>Off-device: an env map named on the object does NOT take the material's slot-3 roughness map
    /// with it, and the env bit still reaches the stage. The oracle is the two hand-written resrefs below --
    /// the roughness one from the <c>MeshDef</c> this check builds, the env map's from the call -- read back
    /// through the selection the draw resolves and the stage's own env-bit test.</summary>
    private static bool EnvMapCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexSeam.SelfCheck: {what}");
        }

        var model = new ModelDef { Name = "cx_sc_env", ContentHash = 0xE0E0E0E0UL };
        model.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
            new NodeDef
            {
                Name = "body", Index = 1, Parent = 0, Kind = NodeKind.TriMesh,
                Mesh = new MeshDef
                {
                    Positions = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
                    Indices = new uint[] { 0, 1, 2 },
                    BMin = -Vector3.One, BMax = Vector3.One,
                    Textures = new[] { "cx_sc_skin", "", "", "cx_sc_rough" },
                    RenderHintId = 2,   // without a tangent-frame hint a model's texture1+ is no map slot
                },
            },
        };
        model.NodeByName["root"] = 0;
        model.NodeByName["body"] = 1;

        DbId obj = SceneDb.Objects.Alloc();
        Expect(!obj.IsNull, "the object table would not allocate");
        if (obj.IsNull) return ok;
        DbId part = SceneDb.Parts.Alloc();
        Expect(!part.IsNull, "the part table would not allocate");
        if (part.IsNull) { SceneDb.Objects.Free(obj); return ok; }
        int p = part.Index;
        int svFirst = SceneDb.ObjPartFirst[obj.Index], svCount = SceneDb.ObjPartCount[obj.Index];
        SceneDb.ObjPartFirst[obj.Index] = p;
        SceneDb.ObjPartCount[obj.Index] = 1;
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = model;
        SceneDb.PartNode[p] = 1;
        SceneDb.PartMtr[p] = null;
        SceneDb.PartMtrOverride[p] = false;
        SceneDb.PartMeshDef[p] = model.Nodes[1].Mesh;
        for (int t = 0; t < 4; t++) SceneDb.PartTexId[p * 4 + t] = 0;
        int recipe = DrawRecipe.Intern(model, 1);
        Expect(recipe >= 0, "the recipe table would not intern the check's mesh");
        DrawRecipe.Assign(p, recipe);
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();

        TexId rough = SceneDb.PartTex(p, 3);
        Expect(string.Equals(TexRegistry.ResrefOf(rough), "cx_sc_rough", StringComparison.OrdinalIgnoreCase),
            "slot 3 does not start on the material's own roughness map");
        Expect(!SceneDb.PartEnvMapped(p), "the part is env-mapped before anything named an env map");

        Expect(ObjectTex.SetEnvMap(obj, "cx_sc_chrome") == 1, "SetEnvironmentMap did not answer the engine's 1");
        Expect(string.Equals(SceneDb.ObjEnvMap[obj.Index], "cx_sc_chrome", StringComparison.Ordinal),
            "the env map is not kept in the object's own column");
        Expect(SceneDb.PartTex(p, 3).Value == rough.Value,
            "the env map REPLACED the material's roughness map in slot 3");
        Expect(string.Equals(TexRegistry.ResrefOf(SceneDb.PartTex(p, 3)), "cx_sc_rough",
                             StringComparison.OrdinalIgnoreCase),
            "the texture slot 3 resolves to is no longer the roughness map");
        Expect(SceneDb.PartTex(p, 3).Value == rough.Value, "the sampler path and the stage disagree about slot 3");
        Expect(AlloyRenderer.DbEnvMapped(p, SceneDb.PartTex(p, 0)),
            "the env map named on the object does not reach the stage's env bit");
        Expect((DrawRecipe.Slots(recipe) & AlloyRenderer.EnvSlot) == 0,
            "the recipe declared the env bit itself, so the instance half proves nothing");
        Expect((SceneDb.Objects.DirtyAt(obj.Index) & Dirty.Texture) != 0,
            "the env map did not mark the object, so no record would re-derive the bit");

        Expect(ObjectTex.SetEnvMap(obj, "NULL") == 1, "clearing the env map did not answer the engine's 1");
        Expect(SceneDb.ObjEnvMap[obj.Index] == null && !SceneDb.PartEnvMapped(p),
            "\"NULL\" did not clear the env map");
        Expect(SceneDb.PartTex(p, 3).Value == rough.Value, "clearing the env map disturbed slot 3");

        DrawRecipe.Assign(p, -1);
        SceneDb.ObjPartFirst[obj.Index] = svFirst;
        SceneDb.ObjPartCount[obj.Index] = svCount;
        SceneDb.Parts.Free(part);
        SceneDb.Objects.Free(obj);
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        return ok;
    }
}

/// <summary>A <c>Gob::SetMaterialParam</c> override, which cannot live on the recipe:
/// <see cref="DrawRecipe"/> is interned per <c>(ModelDef, node)</c> and shared by every instance, so a
/// parameter written there would repaint every creature wearing the model. The overrides are keyed on the
/// OBJECT as a sparse list, and the stage consults it only for an object that has any.</summary>
internal static class MaterialParams
{
    /// <summary>One override: which parameter of the record, and the value. The parameter is resolved from the
    /// engine's name once, here -- there is no second vocabulary.</summary>
    private readonly record struct Over(ParamName Param, float Value);

    /// <summary>An override a CONTENT stage reads (<see cref="Db.ContentRows"/>): any parameter name that is not one
    /// of the record's own, kept as the engine hands it over -- a material filter, the name, the value string -- and
    /// read under the type the material's own <c>.mtr</c> line gives it.</summary>
    internal readonly record struct ContentOverride(string Filter, string Name, string Value)
    {
        /// <summary>Does it reach material <paramref name="mtr"/>? An empty filter reaches every material.</summary>
        public bool Applies(string mtr) => Filter.Length == 0 || SameMaterial(Filter, mtr);

        /// <summary>Do two material names name one <c>.mtr</c>, as the engine compares them: case-blind over its
        /// <see cref="ShaderResource.ResRefBytes"/>-character resref field.</summary>
        public static bool SameMaterial(string a, string b)
            => string.Compare(a, 0, b, 0, ShaderResource.ResRefBytes, StringComparison.OrdinalIgnoreCase) == 0;
    }

    /// <summary>A per-object <c>CxBuoyancy</c> override kept out of <see cref="ContentState"/> so it never
    /// allocates a content side-table row.</summary>
    private readonly record struct BuoyOver(string Filter, uint Milli);

    private static readonly Dictionary<uint, List<Over>> _byObj = new();
    private static readonly Dictionary<uint, BuoyOver> _buoyByObj = new();
    private static long _sets, _resets, _unknown, _applied;
    private static readonly HashSet<string> _unknownOnce = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The content overrides, per object, and their counters: one owner.</summary>
    private sealed class ContentState
    {
        public readonly Dictionary<uint, List<ContentOverride>> ByObj = new();
        public long Sets;
    }

    private static ContentState _content = new();

    /// <summary>Does any object carry an override of the record's own terms? The stage's gate, so a scene that never
    /// calls this pays one bool.</summary>
    internal static bool Any => _byObj.Count > 0;

    /// <summary>Does any object carry a per-instance <c>CxBuoyancy</c> override?</summary>
    internal static bool HasAnyBuoyancy => _buoyByObj.Count > 0;

    /// <summary>Look up a per-instance <c>CxBuoyancy</c> override (clamped milli-units <c>0..2000</c>).</summary>
    internal static bool TryGetBuoyancyMilli(DbId obj, out uint milli)
    {
        if (!obj.IsNull && _buoyByObj.Count > 0 && _buoyByObj.TryGetValue(obj.Value, out BuoyOver bo))
        {
            milli = bo.Milli;
            return true;
        }
        milli = 0;
        return false;
    }

    /// <summary>Does <paramref name="obj"/> carry a content override? A content part of it then takes a side-table
    /// row of its own (<see cref="Db.ContentTable.ObjectRow"/>).</summary>
    internal static bool HasContent(DbId obj) => _content.ByObj.ContainsKey(obj.Value);

    /// <summary>Object <paramref name="obj"/>'s content overrides in the order they were set, or null.</summary>
    internal static IReadOnlyList<ContentOverride>? ContentOverrides(uint obj)
        => obj != 0 && _content.ByObj.TryGetValue(obj, out List<ContentOverride>? l) ? l : null;

    /// <summary>Set one material parameter on <paramref name="obj"/> and on every piece grafted on it, or with an empty
    /// <paramref name="value"/> reset them: <c>Part::SetMaterialParam</c> @0x43cab0 descends the part tree, which holds
    /// what <c>Gob::Append</c> grafted, and a graft is a child object here. Game thread, cold.</summary>
    internal static void Set(DbId obj, string? paramName, string? value, string? materialFilter, ExtenderLog? log)
        => Set(obj, paramName, value, materialFilter, log, 0);

    private static void Set(DbId obj, string? paramName, string? value, string? materialFilter, ExtenderLog? log, int depth)
    {
        if (depth >= SceneDb.PieceDepthCap || !SceneDb.Objects.Valid(obj)) return;
        SetOne(obj, paramName, value, materialFilter, log);
        foreach (DbId c in SceneDb.Pieces(obj)) Set(c, paramName, value, materialFilter, log, depth + 1);
    }

    private static void SetOne(DbId obj, string? paramName, string? value, string? materialFilter, ExtenderLog? log)
    {
        // Material::SetMaterialParam @0x4c5d70 resets EVERY parameter of the matching materials on an empty value,
        // whatever the name -- the ("", "", "") every replay of an object's list opens with
        if (string.IsNullOrEmpty(value)) { Reset(obj, materialFilter ?? ""); return; }
        if (string.IsNullOrEmpty(paramName)) return;
        if (paramName!.Equals("cxbuoyancy", StringComparison.OrdinalIgnoreCase))
        {
            SetBuoyancy(obj, value!, materialFilter ?? "", log);
            return;
        }
        if (Spills.Set(obj, paramName!, value!)) return;
        ParamName lane = ParamOf(paramName!);
        if (lane == ParamName.None)
        {
            SetContent(obj, paramName!, value!, materialFilter ?? "", log);
            return;
        }
        // The engine's third argument filters on the SharedMaterial's name to 16 characters. CX keeps the
        // .mtr per part, so the filter picks the parts rather than the materials -- and an override that
        // matches no part is still recorded, because the engine recorded it on the material either way and a
        // later part of the same object may arrive with that .mtr.
        if (!float.TryParse(FirstWord(value!), NumberStyles.Float, CultureInfo.InvariantCulture, out float v))
        {
            _unknown++;
            if (_unknownOnce.Add(value!))
                log?.Always($"MaterialParams: SetMaterialParam(\"{paramName}\") was given \"{value}\", which is "
                          + "not a number -- IGNORED (the engine's own path sscanf's one token out of it)");
            return;
        }
        _sets++;
        if (!_byObj.TryGetValue(obj.Value, out List<Over>? list)) _byObj[obj.Value] = list = new List<Over>(4);
        list.RemoveAll(o => o.Param == lane);
        list.Add(new Over(lane, v));
        if (!string.IsNullOrEmpty(materialFilter)) _filtered++;
        TouchParts(obj);
    }
    private static long _filtered;

    /// <summary>A content stage's parameter: replaces an earlier override of the same name and filter, else joins
    /// the list. Kept whatever the name -- whether a stage declares it is the material's business, asked at the fill.</summary>
    private static void SetContent(DbId obj, string name, string value, string filter, ExtenderLog? log)
    {
        ContentState c = _content;
        if (!c.ByObj.TryGetValue(obj.Value, out List<ContentOverride>? list)) c.ByObj[obj.Value] = list = new List<ContentOverride>(4);
        list.RemoveAll(o => o.Name.Equals(name, StringComparison.OrdinalIgnoreCase) && ContentOverride.SameMaterial(o.Filter, filter));
        list.Add(new ContentOverride(filter, name, value));
        c.Sets++;
        if (_unknownOnce.Add(name))
            log?.Info($"MaterialParams: SetMaterialParam names \"{name}\" -- kept for the object's content stages, "
                    + "which read it wherever the material's own .mtr declares it");
        Db.ContentTable.TouchObject(obj.Value);
        TouchParts(obj);
    }

    private static void SetBuoyancy(DbId obj, string value, string filter, ExtenderLog? log)
    {
        string word = FirstWord(value);
        Span<byte> buf = stackalloc byte[Math.Min(word.Length, 64)];
        for (int i = 0; i < buf.Length; i++)
            buf[i] = word[i] < 128 ? (byte)word[i] : (byte)'?';
        if (!RustHost.FluidWaterParseBuoyancyCellMilli(buf, out uint milli))
        {
            _unknown++;
            if (_unknownOnce.Add($"cxbuoyancy:{value}"))
                log?.Always($"MaterialParams: SetMaterialParam(\"CxBuoyancy\") was given \"{value}\", which is not a valid non-negative number -- IGNORED");
            return;
        }
        _sets++;
        _buoyByObj[obj.Value] = new BuoyOver(filter, milli);
        if (!string.IsNullOrEmpty(filter)) _filtered++;
    }

    /// <summary>The engine's reset: every parameter of the materials <paramref name="filter"/> names (all of them when
    /// it is empty) back to its <c>.mtr</c> value. The record's own terms carry no filter, so a reset clears them
    /// whatever it names; a content override goes when its filter is the reset's, or the reset names none.</summary>
    private static void Reset(DbId obj, string filter)
    {
        _resets++;
        bool had = _byObj.Remove(obj.Value);
        if (_buoyByObj.TryGetValue(obj.Value, out BuoyOver bo)
            && (filter.Length == 0 || ContentOverride.SameMaterial(bo.Filter, filter)))
        {
            _buoyByObj.Remove(obj.Value);
            had = true;
        }
        if (_content.ByObj.TryGetValue(obj.Value, out List<ContentOverride>? list))
        {
            had |= list.RemoveAll(o => filter.Length == 0 || ContentOverride.SameMaterial(o.Filter, filter)) > 0;
            if (list.Count == 0) { _content.ByObj.Remove(obj.Value); Db.ContentTable.FreeObject(obj.Value); }
            else Db.ContentTable.TouchObject(obj.Value);
        }
        if (had) TouchParts(obj);
    }

    private static void TouchParts(DbId obj)
    {
        int first = SceneDb.ObjPartFirst[obj.Index], count = SceneDb.ObjPartCount[obj.Index];
        for (int p = first; p < first + count; p++) SceneDb.TouchPart(p, Dirty.Material);
        SceneDb.Touch(obj, Dirty.Material);
    }

    /// <summary>Drop every override on an object -- what <c>RestoreTexture</c> and a record's death do.</summary>
    internal static int Forget(DbId obj)
    {
        bool had = _byObj.Remove(obj.Value);
        had |= _buoyByObj.Remove(obj.Value);
        if (_content.ByObj.Remove(obj.Value)) { had = true; Db.ContentTable.FreeObject(obj.Value); }
        if (!had) return 0;
        if (!SceneDb.Objects.Valid(obj)) return 1;
        TouchParts(obj);
        return 1;
    }

    /// <summary>Lay this object's overrides over the parameter row the recipe just wrote into the
    /// record. Called from the DB stage, and only for an object that has any.</summary>
    internal static void Apply(DbId obj, ref ParamRow param)
    {
        if (_byObj.Count == 0 || !_byObj.TryGetValue(obj.Value, out List<Over>? list)) return;
        for (int i = 0; i < list.Count; i++) { param.Set(list[i].Param, list[i].Value); _applied++; }
    }

    /// <summary>The engine's parameter name -> the record's parameter. A multi-component parameter names its
    /// first component, and the engine's own setter writes one scalar too.</summary>
    internal static ParamName ParamOf(string name)
        => name.ToLowerInvariant() switch
        {
            "specularity" => ParamName.Specularity,
            "roughness" => ParamName.Roughness,
            "metallicness" => ParamName.Metallicness,
            "customspecularcolor" => ParamName.CustomSpecularColor,
            "cxmetallic" => ParamName.CxMetallic,
            "cxroughness" => ParamName.CxRoughness,
            "cxclearcoat" => ParamName.CxClearcoat,
            "cxclearcoatroughness" => ParamName.CxClearcoatRoughness,
            "cxsheencolor" => ParamName.CxSheenColor,
            "cxsheenroughness" => ParamName.CxSheenRoughness,
            "cxemissivestrength" => ParamName.CxEmissiveStrength,
            "cxorm" => ParamName.CxOrm,
            "cxsnowcover" => ParamName.CxSnowCover,
            "cxrainwetness" => ParamName.CxRainWetness,
            "cxfootprints" => ParamName.CxFootprints,
            "cxskin" => ParamName.CxSkin,
            "cxskinsoftness" => ParamName.CxSkinSoftness,
            "cxthinness" => ParamName.CxThinness,
            "cxstrand" => ParamName.CxStrand,
            "cxstrandroughness" => ParamName.CxStrandRoughness,
            "cxstrandangle" => ParamName.CxStrandAngle,
            "cxstrandsecond" => ParamName.CxStrandSecond,
            _ => ParamName.None,
        };

    /// <summary>The engine reads one token out of the value (<c>sscanf(value, "%s %*s", ...)</c> on a
    /// single-component parameter), so "0.4 junk" is 0.4 there and here.</summary>
    private static string FirstWord(string v)
    {
        int i = v.IndexOfAny(new[] { ' ', '\t' });
        return i < 0 ? v : v[..i];
    }

    internal static string Note()
        => _sets + _resets + _unknown + _content.Sets == 0 ? ""
           : $"matparam: {_sets} set, {_resets} reset, {_applied} applied, {_byObj.Count} object(s) hold one"
             + (_content.Sets == 0 ? "" : $", {_content.Sets} content set(s) on {_content.ByObj.Count} object(s)")
             + (_filtered == 0 ? "" : $", {_filtered} carried a material filter")
             + (_unknown == 0 ? "" : $", {_unknown} IGNORED");

    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"MaterialParams.SelfCheck: {what}");
        }
        Expect(ParamOf("Roughness") == ParamName.Roughness && ParamOf("roughness") == ParamName.Roughness, "Roughness is not the roughness parameter, case-insensitively");
        Expect(ParamOf("CxRoughness") == ParamName.CxRoughness, "CxRoughness is not the extension roughness");
        Expect(ParamOf("CxSnowCover") == ParamName.CxSnowCover && ParamOf("cxsnowcover") == ParamName.CxSnowCover,
            "CxSnowCover is not mapped to its ParamName, case-insensitively");
        Expect(ParamOf("CxRainWetness") == ParamName.CxRainWetness && ParamOf("cxrainwetness") == ParamName.CxRainWetness,
            "CxRainWetness is not mapped to its ParamName, case-insensitively");
        Expect(ParamOf("CxFootprints") == ParamName.CxFootprints && ParamOf("cxfootprints") == ParamName.CxFootprints,
            "CxFootprints is not mapped to its ParamName, case-insensitively");
        Expect(ParamOf("CxSkin") == ParamName.CxSkin && ParamOf("cxskinsoftness") == ParamName.CxSkinSoftness
               && ParamOf("CXTHINNESS") == ParamName.CxThinness && ParamOf("CxStrand") == ParamName.CxStrand
               && ParamOf("CxStrandRoughness") == ParamName.CxStrandRoughness && ParamOf("cxstrandangle") == ParamName.CxStrandAngle
               && ParamOf("CXSTRANDSECOND") == ParamName.CxStrandSecond,
            "the words of skin and strands are not mapped to their ParamNames, case-insensitively");
        Expect(ParamOf("NotAParam") == ParamName.None, "an unknown parameter name resolved to a parameter");

        (long sv_s, long sv_r, long sv_u, long sv_a, long sv_f) = (_sets, _resets, _unknown, _applied, _filtered);
        DbId obj = SceneDb.Objects.Alloc();
        if (obj.IsNull) { Expect(false, "the object table would not allocate"); return ok; }
        SceneDb.ObjPartFirst[obj.Index] = 0; SceneDb.ObjPartCount[obj.Index] = 0;
        SceneDb.Objects.TakeDirty();
        var p = new ParamRow();

        Set(obj, "CxRoughness", "0.25", null, null);
        Expect((SceneDb.Objects.DirtyAt(obj.Index) & Dirty.Material) != 0, "a set did not mark the object");
        Apply(obj, ref p);
        Expect(Math.Abs(p.Ext.Ext0.Y - 0.25f) < 1e-6f, "the override did not reach its lane");
        Expect(p.Specularity == 0f, "the override touched another lane");

        Set(obj, "CxRoughness", "0.5 trailing junk", null, null);
        p = default;
        Apply(obj, ref p);
        Expect(Math.Abs(p.Ext.Ext0.Y - 0.5f) < 1e-6f,
            "a second set did not replace the first, or the value was not read as one token");

        Set(obj, "CxRoughness", "", null, null);     // the engine's reset-to-default form
        p = default;
        Apply(obj, ref p);
        Expect(p.Ext.Ext0.Y == 0f, "an empty value did not RESET the override");
        Expect(!Any, "the table kept an entry for an object with no overrides left");

        Set(obj, "CxSnowCover", "0", null, null);
        p = default;
        Apply(obj, ref p);
        Expect((p.SlotFlags & AlloyRenderer.NoSnowBit) == AlloyRenderer.NoSnowBit, "CxSnowCover 0 override did not set NoSnowBit");
        Set(obj, "CxRainWetness", "0", null, null);
        p = default;
        Apply(obj, ref p);
        Expect((p.SlotFlags & (AlloyRenderer.NoSnowBit | AlloyRenderer.NoWetBit)) == (AlloyRenderer.NoSnowBit | AlloyRenderer.NoWetBit),
            "CxRainWetness 0 override did not set NoWetBit alongside NoSnowBit");
        Set(obj, "CxRainWetness", "1", null, null);
        p = new ParamRow { SlotFlags = AlloyRenderer.NoSnowBit | AlloyRenderer.NoWetBit };
        Apply(obj, ref p);
        Expect((p.SlotFlags & (AlloyRenderer.NoSnowBit | AlloyRenderer.NoWetBit)) == AlloyRenderer.NoSnowBit,
            "CxRainWetness 1 override did not clear NoWetBit while preserving NoSnowBit");
        Set(obj, "CxSnowCover", "1", null, null);
        p = new ParamRow { SlotFlags = AlloyRenderer.NoSnowBit };
        Apply(obj, ref p);
        Expect((p.SlotFlags & AlloyRenderer.NoSnowBit) == 0, "CxSnowCover 1 override did not clear NoSnowBit");
        Set(obj, "CxSnowCover", "0.25", null, null);
        p = new ParamRow { SlotFlags = AlloyRenderer.NoSnowBit };
        Apply(obj, ref p);
        Expect(p.SlotFlags == 6 << AlloyRenderer.SnowLessShift, "CxSnowCover 0.25 override is not a quarter of the snow");
        Set(obj, "CxSnowCover", "", null, null);
        p = default;
        Apply(obj, ref p);
        Expect(p.SlotFlags == 0 && !Any, "an empty CxSnowCover reset left an override behind");

        Set(obj, "CxFootprints", "3", null, null);
        p = default;
        p.SetOrm(true);
        Apply(obj, ref p);
        Expect(p.Footprints == FootprintMode.Sand && p.Orm, "CxFootprints 3 override did not land or disturbed CxOrm");
        Set(obj, "CxFootprints", "0", null, null);
        p = default;
        Apply(obj, ref p);
        Expect(p.Footprints == FootprintMode.Off && !p.Orm, "CxFootprints 0 override did not set Off");
        Set(obj, "CxFootprints", "", null, null);
        p = default;
        Apply(obj, ref p);
        Expect(p.Footprints == FootprintMode.Auto && !Any, "an empty CxFootprints reset left an override behind");

        Set(obj, "CxBuoyancy", "1.5 0.0 0.0 0.0", "cx", null);
        Expect(HasAnyBuoyancy && !HasContent(obj) && TryGetBuoyancyMilli(obj, out uint bm) && bm == 1500,
            "CxBuoyancy vec4 override did not parse into _buoyByObj without touching content state");
        Set(obj, "cxbuoyancy", "0", "cx", null);
        Expect(TryGetBuoyancyMilli(obj, out bm) && bm == 0, "CxBuoyancy 0 override did not replace previous value");
        Set(obj, "", "", "other_mat", null);
        Expect(TryGetBuoyancyMilli(obj, out _), "filtered reset for another material cleared CxBuoyancy");
        Set(obj, "", "", "CX", null);
        Expect(!HasAnyBuoyancy && !TryGetBuoyancyMilli(obj, out _), "matching filtered reset did not clear CxBuoyancy");
        Set(obj, "CxBuoyancy", "1.25", "cx", null);
        Set(obj, "", "", "", null);
        Expect(!HasAnyBuoyancy, "reset-all did not clear CxBuoyancy");
        Set(obj, "CxBuoyancy", "-0.5", "cx", null);
        Expect(!HasAnyBuoyancy, "negative CxBuoyancy was recorded");

        Set(obj, "Specularity", "0.9", null, null);
        Expect(Forget(obj) == 1 && !Any, "Forget did not drop the object's overrides");
        Set(obj, "fRamboScale", "12.000000", "", null);
        Set(obj, "vRamboBase", "0.1 0.2 0.3 1.0", "rambo_mat", null);
        Expect(!Any && HasContent(obj) && ContentOverrides(obj.Value) is { Count: 2 },
            "a content stage's parameter was taken for one of the record's own, or not kept for the object");
        Set(obj, "FRAMBOSCALE", "13.0", "", null);
        Expect(ContentOverrides(obj.Value) is { Count: 2 } l2 && l2[1].Value == "13.0",
            "a second set of the same name and filter did not replace the first, case-blind");
        Set(obj, "", "", "RAMBO_MAT", null);   // a reset naming one material
        Expect(ContentOverrides(obj.Value) is { Count: 1 } l1 && l1[0].Name == "FRAMBOSCALE",
            "a filtered reset did not drop exactly that material's override");
        Set(obj, "", "", "", null);            // the engine's ("", "", "") replay opener
        Expect(!HasContent(obj), "the engine's reset-all left a content override standing");
        Set(obj, "Roughness", "not-a-number", null, null);
        Expect(!Any, "an unparseable value was recorded anyway");

        // a body part grafted on is in the part tree the engine's walk descends, and a piece on that piece too
        DbId piece = SceneDb.Objects.Alloc(), beside = SceneDb.Objects.Alloc(), inner = SceneDb.Objects.Alloc(), rider = SceneDb.Objects.Alloc();
        if (piece.IsNull || beside.IsNull || inner.IsNull || rider.IsNull) { Expect(false, "the object table would not allocate"); return ok; }
        foreach (DbId o in (ReadOnlySpan<DbId>)[piece, beside, inner, rider]) { SceneDb.ObjPartFirst[o.Index] = 0; SceneDb.ObjPartCount[o.Index] = 0; }
        Expect(SceneDb.PieceLink(obj, beside) && SceneDb.PieceLink(obj, piece) && SceneDb.PieceLink(piece, inner),
            "the composition would not link");
        SceneDb.SetAttachTo(rider.Index, obj);
        Set(obj, "fRamboScale", "12.0", "", null);
        Expect(ContentOverrides(piece.Value) is { Count: 1 } && ContentOverrides(beside.Value) is { Count: 1 } && ContentOverrides(inner.Value) is { Count: 1 },
            "a value set on a body did not reach every piece grafted on it, or a piece on that piece");
        Expect(!HasContent(rider), "a value set on a body reached an object merely attached to it, which is outside the part tree");
        Set(obj, "CxRoughness", "0.25", null, null);
        p = default;
        Apply(piece, ref p);
        Expect(Math.Abs(p.Ext.Ext0.Y - 0.25f) < 1e-6f, "a record's own parameter set on a body did not reach a grafted piece");
        Set(piece, "fRamboScale", "13.0", "", null);
        Expect(ContentOverrides(obj.Value) is { Count: 1 } up && up[0].Value == "12.0", "a value set on a piece climbed to its body");
        Set(obj, "", "", "", null);
        Expect(!HasContent(piece) && !HasContent(beside) && !HasContent(inner), "the engine's reset-all left a grafted piece's values standing");
        // A composition grafted deeper than the depth cap: the descent stops AT the cap rather than following
        // the data down, so the far end of the chain keeps nothing.
        DbId[] chain = new DbId[10];   // deeper than the 8 levels a descent covers
        bool built = true;
        for (int i = 0; i < chain.Length; i++)
        {
            chain[i] = SceneDb.Objects.Alloc();
            built &= !chain[i].IsNull;
            if (!built) break;
            SceneDb.PieceForget(chain[i].Index);
            SceneDb.ObjPartFirst[chain[i].Index] = 0;
            SceneDb.ObjPartCount[chain[i].Index] = 0;
            if (i > 0) built &= SceneDb.PieceLink(chain[i - 1], chain[i]);
        }
        Expect(built, "the deep composition would not build");
        if (built)
        {
            Set(chain[0], "fRamboScale", "14.0", "", null);
            Expect(HasContent(chain[7]), "the descent stopped short of the 8 levels of composition it covers");
            Expect(!HasContent(chain[8]), "the descent went past the 8 levels of composition it covers");
            Set(chain[0], "", "", "", null);
        }
        for (int i = chain.Length - 1; i >= 0; i--)
        {
            if (chain[i].IsNull) continue;
            SceneDb.PieceForget(chain[i].Index);
            SceneDb.Objects.Free(chain[i]);
        }

        SceneDb.PieceForget(obj.Index);
        SceneDb.PieceForget(piece.Index);
        SceneDb.SetAttachTo(rider.Index, default);
        SceneDb.Objects.Free(rider);
        SceneDb.Objects.Free(inner);
        SceneDb.Objects.Free(beside);
        SceneDb.Objects.Free(piece);

        SceneDb.Objects.Free(obj);
        SceneDb.Objects.TakeDirty();
        (_sets, _resets, _unknown, _applied, _filtered) = (sv_s, sv_r, sv_u, sv_a, sv_f);
        _byObj.Clear();
        _buoyByObj.Clear();
        _content = new ContentState();
        return ok;
    }
}
