using System;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>The per-object texture and material overrides behind <c>Gob::ReplaceTexture</c> /
/// <c>RestoreTexture</c>, and the instance environment map behind <c>SetEnvironmentMap</c>. Plain texture
/// overrides live in <see cref="SceneDb.PartTexId"/>; runtime material swaps live in
/// <see cref="SceneDb.PartMtrOverride"/> / <see cref="SceneDb.PartMtr"/> so each instance gets its own
/// <see cref="DrawRecipe"/> without mutating the shared model.</summary>
internal static class ObjectTex
{
    /// <summary>Vanilla <c>Gob::ReplaceTexture</c> (@0x43e980 / Win RVA 0x94040) and its PLT overload
    /// (@0x43eb30). Synchronous <c>.mtr</c> lookup swaps materials; plain/PLT swaps match only when
    /// the part's current material leaves <paramref name="slot"/> empty, matching
    /// <c>Material::BindAllStandardTextures</c> (@0x4c6e30). A PLT swap's rows are the part's own either way.
    /// Returns how many parts matched/changed.</summary>
    internal static int Replace(DbId obj, string? from, string? to, int slot = 0, bool subtree = false,
                                ReadOnlySpan<int> rows = default, TexKind kind = TexKind.Auto)
    {
        if (!RustHost.P18SaObjTexClassifyReplace(slot, to?.Length ?? 0, !rows.IsEmpty, subtree, (byte)kind, out RustSaObjectTexReplaceMode mode)
            || mode.Valid == 0)
            return 0;
        bool isPlt = mode.IsPlt != 0;
        MtrDef? toMtr = mode.UseMtr != 0 ? MtrDef.ResolveImmediate(to!) : null;
        var v = new Replacer { From = from, To = to!, ToMtr = toMtr, Rows = rows, Kind = kind, IsPlt = isPlt, Root = -1 };
        return PartSlots.ForEach(obj, slot, grafts: true, ref v);
    }

    /// <summary><c>Gob::ReplaceTextureSubtree</c> @0x43ed40: <c>FindPart</c> resolves <paramref name="part"/> as a
    /// NODE name, then every mesh in that subtree takes the PLT, whatever its bitmap is called, and no mesh outside
    /// it does. Matching bitmaps across the composition instead let the neck's swap repaint a chest:
    /// <c>pfh0_chest005</c>'s mesh names <c>pfh0_neck001</c>, and the neck is dressed after it. Returns how many
    /// parts took it, or -1 when no node has that name.</summary>
    internal static int ReplaceSubtree(DbId obj, string? part, string plt, ReadOnlySpan<int> rows)
    {
        int root = string.IsNullOrEmpty(part) ? -1 : ObjectSlots.PartByName(obj, part);
        if (root < 0) return -1;
        var v = new Replacer { From = part, To = plt, Rows = rows, Kind = TexKind.Plt, IsPlt = true, Root = root };
        return PartSlots.ForEach(obj, 0, grafts: true, ref v);
    }

    /// <summary>Is part <paramref name="p"/> in the subtree rooted at part <paramref name="root"/>? A graft is a
    /// child object here, so the climb goes on from a piece's own root to the part it hangs on.</summary>
    private static bool InSubtree(int p, int root)
    {
        for (int depth = 0; depth < SceneDb.PieceDepthCap && p >= 0; depth++)
        {
            for (int q = p; q >= 0; q = SceneDb.PartParent[q]) if (q == root) return true;
            DbId owner = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(owner)) return false;
            p = SceneDb.ObjAttachPart[owner.Index];
        }
        return false;
    }

    /// <summary>One slot of one part taken by <see cref="Replace"/>.</summary>
    private ref struct Replacer : IPartSlots
    {
        internal string? From;
        internal string To;
        internal MtrDef? ToMtr;
        internal ReadOnlySpan<int> Rows;
        internal TexKind Kind;
        internal bool IsPlt;
        /// <summary>The part whose subtree is taken whole, or -1 to match parts by name.</summary>
        internal int Root;
        internal Dirty ObjDirty;

        public int At(int p, int slot)
        {
            if (SceneDb.PartModel[p] != null && SceneDb.PartMeshDef[p] == null) return 0;
            if (Root >= 0 && !InSubtree(p, Root)) return 0;
            if (IsPlt) return ReplacePlt(p, slot);
            if (ToMtr != null) return ReplaceWithMtr(p, slot);
            return ReplacePlainTex(p, slot);
        }

        public void Done(DbId obj, int changed)
        {
            if (ObjDirty == Dirty.None) return;
            SceneDb.Touch(obj, ObjDirty);
            ObjDirty = Dirty.None;
        }

        private int ReplaceWithMtr(int p, int slot)
        {
            if (SceneDb.PartMeshDef[p] is MeshDef mesh
                && (string.IsNullOrEmpty(From)
                    || string.Equals(From, CurrentMaterialName(p, mesh), StringComparison.OrdinalIgnoreCase)))
            {
                bool texCleared = ClearPartTextures(p);
                bool wantOverride = !string.Equals(MtrDef.NameOf(mesh), ToMtr!.Name, StringComparison.OrdinalIgnoreCase);
                bool matChanged = ApplyPartMaterial(p, mesh, wantOverride, ToMtr);
                if (texCleared || matChanged) ObjDirty |= Dirty.Material | Dirty.Texture;
                return 1;
            }
            return ReplacePlainTex(p, slot);
        }

        private int ReplacePlainTex(int p, int slot)
        {
            if (MtrTex(p, slot) != null)
            {
                if (string.IsNullOrEmpty(From) || MeshNamed(p, slot, From)) NoteMtrKept(p, slot, From);
                return 0;
            }
            if (!string.IsNullOrEmpty(From) && !MeshNamed(p, slot, From)) return 0;
            return ApplyTexSwap(p, slot);
        }

        private int ReplacePlt(int p, int slot)
        {
            bool matched = Root >= 0
                || string.IsNullOrEmpty(From)
                || MeshNamed(p, slot, From)
                || GraftNamed(p, slot, From)
                || (SceneDb.PartMeshDef[p] is MeshDef m0
                    && string.Equals(CurrentMaterialName(p, m0), From, StringComparison.OrdinalIgnoreCase));
            if (!matched) return 0;
            bool matChanged = false;
            if (SceneDb.PartMeshDef[p] is MeshDef mesh)
            {
                MtrDef? baseMtr = MtrDef.ResolveImmediate(MtrDef.NameOf(mesh));
                if (ApplyPartMaterial(p, mesh, wantOverride: false, baseMtr))
                {
                    ClearPartTextures(p);
                    ObjDirty |= Dirty.Material | Dirty.Texture;
                    matChanged = true;
                }
            }
            if (MtrTex(p, slot) != null)
            {
                NoteMtrKept(p, slot, From);
                // Material::ReplaceTexturePLT @0x4c7a10 keeps the rows on the MATERIAL whichever texture is bound,
                // and a .mtr's texture0 may itself be a PLT: without them it wears the last dressed part's colours.
                if (Rows.IsEmpty) return matChanged ? 1 : 0;
                PltColors.SetPartRows(p, Rows);
                ObjDirty |= Dirty.Texture;
                return 1;
            }
            return ApplyTexSwap(p, slot);
        }

        private int ApplyTexSwap(int p, int slot)
        {
            int at = p * PartSlots.Slots + slot;
            if (ShowsOverride(p, slot, To))
            {
                var cur = new TexId((uint)SceneDb.PartTexId[at]);
                if (!TexRegistry.SourceChanged(cur, To, Kind))
                {
                    if (!Rows.IsEmpty) { PltColors.SetPartRows(p, Rows); ObjDirty |= Dirty.Texture; }
                    return 1;
                }
                Refresh(p, slot);
            }
            var old = new TexId((uint)SceneDb.PartTexId[at]);
            SceneDb.PartTexId[at] = (int)TexRegistry.Swap(old, To, Kind).Value;
            if (!Rows.IsEmpty) PltColors.SetPartRows(p, Rows);
            ObjDirty |= Dirty.Texture;
            return 1;
        }
    }

    /// <summary>The step <c>Gob::ReplaceTexture</c> @0x43eb30 runs on a part that ALREADY shows the texture being
    /// asked for: drop back to the model's own name, then match <paramref name="slot"/> again. That is what lets
    /// the same <c>(from, to)</c> pair mean something twice -- the load panel re-issues one pair per save while
    /// swapping the file behind <c>to</c>. The texture is also FORGOTTEN, or the registry re-serves its pixels.</summary>
    private static void Refresh(int p, int slot)
    {
        int at = p * PartSlots.Slots + slot;
        if (SceneDb.PartTexId[at] == 0) return;              // already the model's own texture
        var had = new TexId((uint)SceneDb.PartTexId[at]);
        string resref = TexRegistry.ResrefOf(had);
        TexRegistry.Release(had);
        SceneDb.PartTexId[at] = 0;
        TexRegistry.Forget(resref);
    }

    /// <summary>Does part <paramref name="p"/>'s slot already carry an override named <paramref name="name"/>?</summary>
    private static bool ShowsOverride(int p, int slot, string name)
    {
        int ov = SceneDb.PartTexId[p * PartSlots.Slots + slot];
        return ov != 0 && string.Equals(TexRegistry.ResrefOf(new TexId((uint)ov)), name, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Drop every override on <paramref name="obj"/> and refresh materials from each mesh's
    /// <c>bitmap</c> (<c>Gob::RestoreTexture</c> @0x43b510 / Win RVA 0x94790).</summary>
    internal static int Restore(DbId obj)
    {
        var v = default(Restorer);
        return PartSlots.ForEach(obj, -1, grafts: true, ref v);
    }

    /// <summary>One slot of one part restored to the mesh's bitmap and refreshed material.</summary>
    private struct Restorer : IPartSlots
    {
        internal Dirty ObjDirty;

        public int At(int p, int slot)
        {
            if (SceneDb.PartModel[p] != null && SceneDb.PartMeshDef[p] == null) return 0;
            int changed = 0;
            int at = p * PartSlots.Slots + slot;
            if (SceneDb.PartTexId[at] != 0)
            {
                if (slot == 0) PltColors.ClearPart(p);
                TexRegistry.Release(new TexId((uint)SceneDb.PartTexId[at]));
                SceneDb.PartTexId[at] = 0;
                ObjDirty |= Dirty.Texture;
                changed = 1;
            }
            else if (slot == 0 && SceneDb.PartPltOwn[p])
            {
                PltColors.ClearPart(p);
                ObjDirty |= Dirty.Texture;
                changed = 1;
            }
            if (slot == 0 && SceneDb.PartMeshDef[p] is MeshDef mesh)
            {
                // Vanilla calls Material::Refresh with mesh.Textures[0] (bitmap), not materialname.
                string bitmap = mesh.Textures[0];
                MtrDef? wantMtr = MtrDef.ResolveImmediate(bitmap);
                bool wantOverride = !string.Equals(MtrDef.NameOf(mesh), bitmap, StringComparison.OrdinalIgnoreCase);
                if (ApplyPartMaterial(p, mesh, wantOverride, wantMtr))
                {
                    ObjDirty |= Dirty.Material | Dirty.Texture;
                    changed = 1;
                }
            }
            return changed;
        }

        public void Done(DbId obj, int changed)
        {
            if (ObjDirty == Dirty.None) return;
            SceneDb.Touch(obj, ObjDirty);
            ObjDirty = Dirty.None;
        }
    }

    /// <summary>Release the overrides a dying record holds; no material resolution or dirty marking.</summary>
    internal static void Free(DbId obj)
    {
        var v = default(Freer);
        PartSlots.ForEach(obj, -1, grafts: true, ref v);
    }

    private struct Freer : IPartSlots
    {
        public int At(int p, int slot)
        {
            int at = p * PartSlots.Slots + slot;
            if (SceneDb.PartTexId[at] != 0)
            {
                TexRegistry.Release(new TexId((uint)SceneDb.PartTexId[at]));
                SceneDb.PartTexId[at] = 0;
            }
            if (slot == 0)
            {
                if (SceneDb.PartPltOwn[p]) PltColors.ClearPart(p);
                SceneDb.PartMtrOverride[p] = false;
            }
            return 0;
        }

        public void Done(DbId obj, int changed) { }
    }

    // ---- the instance environment map ----

    /// <summary><c>Gob::SetEnvironmentMap</c> @0x43f530: the map the whole GOB reflects. The engine kept ONE
    /// texture pointer for it (<c>gob+0x480</c>) and never a material texture slot, so it goes in
    /// <see cref="SceneDb.ObjEnvMap"/> and slot 3 stays the material's roughness map. A null, empty or
    /// <c>"NULL"</c> name clears it, as the engine's own compare does; 1 is the engine's answer, always.</summary>
    internal static int SetEnvMap(DbId obj, string? name)
    {
        bool clear = string.IsNullOrEmpty(name)
                  || string.Equals(name, "NULL", StringComparison.OrdinalIgnoreCase);
        SetEnvMapIn(obj, clear ? null : name, 0);
        return 1;
    }

    /// <summary>Give a freshly grafted piece the env map of the object it was grafted onto: one pointer per
    /// gob covered every part in vanilla, the body pieces appended after the call included.</summary>
    internal static void InheritEnvMap(DbId child, DbId from)
    {
        if ((uint)from.Index < SceneDb.MaxObjects) SetEnvMapIn(child, SceneDb.ObjEnvMap[from.Index], 0);
    }

    private sealed class EnvLogState
    {
        public int Left = 8;
    }

    private static readonly EnvLogState _envLog = new();

    /// <summary>The object, then every piece <c>Gob::Append</c> grafted onto it: one gob's env map covered a
    /// creature's torso, arms and cloak, each of which is a child object here.</summary>
    private static void SetEnvMapIn(DbId obj, string? name, int depth)
    {
        if (depth >= SceneDb.PieceDepthCap || !SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        if (!string.Equals(SceneDb.ObjEnvMap[i], name, StringComparison.Ordinal))
        {
            SceneDb.ObjEnvMap[i] = name;
            // The stage memoises the env bit per record, so the records that read it have to be told.
            SceneDb.Touch(obj, Dirty.Texture);
            if (_envLog.Left > 0)
            {
                int rem = --_envLog.Left;
                Facade.Log?.Info($"seam: env map {(name == null ? "cleared" : $"\"{name}\"")} on o={i} -- kept in "
                                 + "its own column; material slot 3 stays the roughness map"
                                 + (rem == 0 ? " (further env-map bindings are muted)" : ""));
            }
        }
        foreach (DbId c in SceneDb.Pieces(obj)) SetEnvMapIn(c, name, depth + 1);
    }

    /// <summary>Point every part of <paramref name="obj"/> whose RESOLVED texture name in slot
    /// <paramref name="slot"/> is <paramref name="from"/> at <paramref name="to"/>, or -- <paramref name="to"/> null
    /// or empty -- back at its own texture; returns how many parts changed. The tile swap needs the resolved
    /// <see cref="SceneDb.PartTexName"/>, not <see cref="MeshNamed"/>, whose model-node mesh a tile merges away.</summary>
    internal static int ReplaceByTexName(DbId obj, string from, string? to, int slot = 0)
    {
        if (string.IsNullOrEmpty(from) || (uint)slot >= PartSlots.Slots) return 0;
        var v = new TexNameReplacer { From = from, To = to };
        return PartSlots.ForEach(obj, slot, grafts: false, ref v);
    }

    /// <inheritdoc cref="ReplaceByTexName"/>
    private struct TexNameReplacer : IPartSlots
    {
        internal string From;
        internal string? To;

        public int At(int p, int slot)
        {
            if (!string.Equals(SceneDb.PartTexName(p, slot), From, StringComparison.OrdinalIgnoreCase)) return 0;
            int at = p * PartSlots.Slots + slot;
            var old = new TexId((uint)SceneDb.PartTexId[at]);
            if (string.IsNullOrEmpty(To))
            {
                if (SceneDb.PartTexId[at] == 0) return 0;   // already its own texture
                TexRegistry.Release(old);
                SceneDb.PartTexId[at] = 0;
            }
            else SceneDb.PartTexId[at] = (int)TexRegistry.Swap(old, To).Value;
            return 1;
        }

        public void Done(DbId obj, int changed) { if (changed > 0) SceneDb.Touch(obj, Dirty.Texture); }
    }

    /// <summary>Is part <paramref name="p"/> a mesh of the graft MODEL named <paramref name="from"/>?
    /// For the whole-object form alone: a body part's swap goes through <see cref="ReplaceSubtree"/>, which matches
    /// no texture name at all.</summary>
    private static bool GraftNamed(int p, int slot, string? from)
    {
        if (slot != 0 || string.IsNullOrEmpty(from)) return false;
        ModelDef? m = SceneDb.PartModel[p];
        int n = SceneDb.PartNode[p];
        if (m == null || (uint)n >= (uint)m.Nodes.Length || m.Nodes[n].Mesh == null) return false;
        return string.Equals(m.Name, from, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Current material name on part <paramref name="p"/>: the attached <c>.mtr</c>'s name if loaded,
    /// else the mesh's bitmap (<c>Material::sharedMaterial ? name : bitmap</c>).</summary>
    private static string CurrentMaterialName(int p, MeshDef mesh)
        => SceneDb.PartMtr[p] is MtrDef mtr ? mtr.Name : mesh.Textures[0];

    /// <summary>Release every per-part texture override and PLT layer row across all slots of part
    /// <paramref name="p"/>, matching <c>Material::ClearTextures</c> during <c>Material::Refresh</c>.</summary>
    private static bool ClearPartTextures(int p)
    {
        bool cleared = SceneDb.PartPltOwn[p];
        if (cleared) PltColors.ClearPart(p);
        for (int s = 0; s < PartSlots.Slots; s++)
        {
            int at = p * PartSlots.Slots + s;
            if (SceneDb.PartTexId[at] == 0) continue;
            TexRegistry.Release(new TexId((uint)SceneDb.PartTexId[at]));
            SceneDb.PartTexId[at] = 0;
            cleared = true;
        }
        return cleared;
    }

    /// <summary>Update part <paramref name="p"/>'s material columns and recipe (in-place for dynamic recipes,
    /// deferred re-intern on the feed fold otherwise).</summary>
    internal static bool ApplyPartMaterial(int p, MeshDef mesh, bool wantOverride, MtrDef? wantMtr)
    {
        if (SceneDb.PartMtrOverride[p] == wantOverride && ReferenceEquals(SceneDb.PartMtr[p], wantMtr))
            return false;
        SceneDb.PartMtrOverride[p] = wantOverride;
        SceneDb.PartMtr[p] = wantMtr;
        PartMaterial m = SceneDb.PartMtl[p];
        m.RenderHint = wantMtr != null && wantMtr.RenderHint != 0 ? wantMtr.RenderHint : MtrDef.Hint(mesh.RenderHint);
        SceneDb.PartMtl[p] = m;
        int cur = SceneDb.PartRecipe[p];
        if (cur >= 0 && DrawRecipe.IsDynamic(cur))
        {
            DrawRecipe.SetDynamicMaterial(cur, wantOverride, wantMtr);
            AlloyRenderer.DbRecipeChanged(p);
        }
        else
            DrawRecipe.Assign(p, -1);
        return true;
    }

    /// <summary>Slot <paramref name="slot"/>'s name from the part's <c>.mtr</c>, null when the file names none
    /// (or <c>"null"</c>). <c>Material::BindAllStandardTextures</c> @0x4c6e30 binds the shared material's
    /// texture over the material's own slot wherever non-null.</summary>
    private static string? MtrTex(int p, int slot)
    {
        MtrDef? m = SceneDb.PartMtr[p];
        if (m == null || (uint)slot >= (uint)m.Textures.Length) return null;
        string t = m.Textures[slot];
        return t.Length > 0 && !t.Equals("null", StringComparison.OrdinalIgnoreCase) ? t : null;
    }

    /// <summary>Count and name a plain/PLT replace a part's <c>.mtr</c> stood down: the authored
    /// texture stays, as it does in vanilla, where the shared material's texture is bound over the
    /// material's own. One line per power of two: re-dressing a crowd must not fill the log.</summary>
    private static void NoteMtrKept(int p, int slot, string? from)
    {
        MtrDiffuseKept++;
        if ((MtrDiffuseKept & (MtrDiffuseKept - 1)) != 0) return;
        Facade.Log?.Info($"ObjectTex: ReplaceTexture(\"{from}\") kept part {p}'s material texture {slot} "
                       + $"\"{MtrTex(p, slot)}\" from {SceneDb.PartMtr[p]?.Name}.mtr ({MtrDiffuseKept} so far)");
    }

    /// <summary>How many replaces a part's own <c>.mtr</c> has stood down.</summary>
    internal static long MtrDiffuseKept { get; private set; }

    /// <summary>Does the part's MESH declare <paramref name="from"/> in slot <paramref name="slot"/>?
    /// <c>CGuiInvbox::SetObjectHilite</c> @0x691d50 un-highlights with ("gui_boxes_ingame", "gui_boxes_ingame")
    /// over a part showing "gui_inv_hilite".</summary>
    private static bool MeshNamed(int p, int slot, string? from)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int n = SceneDb.PartNode[p];
        if (m == null || (uint)n >= (uint)m.Nodes.Length) return false;
        // The texture names are the MESH's, not the node's: a node with no mesh has none to match.
        MeshDef? mesh = m.Nodes[n].Mesh;
        if (mesh == null || (uint)slot >= (uint)mesh.Textures.Length) return false;
        return string.Equals(mesh.Textures[slot], from, StringComparison.OrdinalIgnoreCase);
    }
}
