using System;
using CX.Alloy.Db;
using CX.Alloy.Mdl;

namespace CX.Alloy.Seam;

/// <summary>The per-object texture overrides behind <c>Gob::ReplaceTexture</c> / <c>RestoreTexture</c>, and the
/// instance environment map behind <c>SetEnvironmentMap</c>. An override lives in <see cref="SceneDb.PartTexId"/>,
/// which is per PART rather than on a material every instance of the model shares; the feed's stage uses it when
/// non-zero and the recipe's texture otherwise, so it is one column write plus <see cref="Dirty.Texture"/>.</summary>
internal static class ObjectTex
{
    /// <summary>Point every part of <paramref name="obj"/> whose current texture in slot <paramref name="slot"/> is
    /// named <paramref name="from"/> at <paramref name="to"/>; a null or empty <paramref name="from"/> matches every
    /// part. Returns how many parts changed. <paramref name="rows"/> are PLT layer rows for the MATCHED parts
    /// (<c>CNWCAnimBaseParts::ReplaceTexture</c> @0xad8b10); <paramref name="kind"/> narrows what <paramref name="to"/> is.</summary>
    internal static int Replace(DbId obj, string? from, string? to, int slot = 0, bool subtree = false,
                                ReadOnlySpan<int> rows = default, TexKind kind = TexKind.Auto)
    {
        if (string.IsNullOrEmpty(to) || (uint)slot >= PartSlots.Slots) return 0;
        // `subtree` changes nothing: CX's part range already IS the object root's subtree, and the only caller
        // that passes it is the whole-object case -- accepted rather than ignored silently.
        var v = new Replacer { From = from, To = to, Rows = rows, Kind = kind };
        return PartSlots.ForEach(obj, slot, grafts: true, ref v);
    }

    /// <summary>One slot of one part taken by <see cref="Replace"/>: the PLT layer rows go on with the
    /// texture, since they are the matched part's (<c>CNWCAnimBaseParts::ReplaceTexture</c> @0xad8b10).</summary>
    private ref struct Replacer : IPartSlots
    {
        internal string? From;
        internal string To;
        internal ReadOnlySpan<int> Rows;
        internal TexKind Kind;
        internal bool Touched;

        public int At(int p, int slot)
        {
            Match m = Matches(p, slot, From);
            if (m != Match.Takes) { if (m == Match.MtrKept) NoteMtrKept(p, slot, From); return 0; }
            int at = p * PartSlots.Slots + slot;
            if (ShowsOverride(p, slot, To))
            {
                var cur = new TexId((uint)SceneDb.PartTexId[at]);
                if (!TexRegistry.SourceChanged(cur, To, Kind))
                {
                    if (!Rows.IsEmpty) { PltColors.SetPartRows(p, Rows); Touched = true; }
                    return 1;
                }
                Refresh(p, slot);
            }
            var old = new TexId((uint)SceneDb.PartTexId[at]);
            SceneDb.PartTexId[at] = (int)TexRegistry.Swap(old, To, Kind).Value;
            if (!Rows.IsEmpty) PltColors.SetPartRows(p, Rows);
            Touched = true;
            return 1;
        }

        public void Done(DbId obj, int changed) { if (Touched) SceneDb.Touch(obj, Dirty.Texture); }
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

    /// <summary>Drop every override on <paramref name="obj"/> so each part falls back to its recipe's own
    /// texture -- <c>Gob::RestoreTexture</c>.</summary>
    internal static int Restore(DbId obj)
    {
        var v = default(Restorer);
        return PartSlots.ForEach(obj, -1, grafts: true, ref v);
    }

    /// <summary>One slot of one part dropped back to the recipe's texture; slot 0 takes the part's PLT layer
    /// rows with it, those having been set alongside the diffuse override.</summary>
    private struct Restorer : IPartSlots
    {
        public int At(int p, int slot)
        {
            int at = p * PartSlots.Slots + slot;
            if (SceneDb.PartTexId[at] == 0) return 0;
            if (slot == 0) PltColors.ClearPart(p);
            TexRegistry.Release(new TexId((uint)SceneDb.PartTexId[at]));
            SceneDb.PartTexId[at] = 0;
            return 1;
        }

        public void Done(DbId obj, int changed) { if (changed > 0) SceneDb.Touch(obj, Dirty.Texture); }
    }

    /// <summary>Release the overrides a dying record holds; nothing else owns those texture references.</summary>
    internal static void Free(DbId obj) => Restore(obj);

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
            Facade.Log?.Info($"seam: env map {(name == null ? "cleared" : $"\"{name}\"")} on o={i} -- kept in "
                             + "its own column; material slot 3 stays the roughness map");
        }
        foreach (DbId c in SceneDb.Pieces(obj)) SetEnvMapIn(c, name, depth + 1);
    }

    /// <summary>Point every part of <paramref name="obj"/> whose RESOLVED texture name in slot
    /// <paramref name="slot"/> is <paramref name="from"/> at <paramref name="to"/>, or -- <paramref name="to"/> null
    /// or empty -- back at its own texture; returns how many parts changed. The tile swap needs the resolved
    /// <see cref="SceneDb.PartTexName"/>, not <see cref="Matches"/>, whose model-node mesh a tile merges away.</summary>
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
    /// <c>CreateBodyParts</c> @0x734440 issues <c>ReplaceTexture(from = the part's model resref, to = its PLT)</c>,
    /// and many body models declare a different bitmap (<c>pfh0_chest003</c>'s mesh says <c>pfh0_chest001</c>), so
    /// the model name has to match too or those torsos and pelvises stay on the default body.</summary>
    private static bool GraftNamed(int p, int slot, string? from)
    {
        if (slot != 0 || string.IsNullOrEmpty(from)) return false;
        ModelDef? m = SceneDb.PartModel[p];
        int n = SceneDb.PartNode[p];
        if (m == null || (uint)n >= (uint)m.Nodes.Length || m.Nodes[n].Mesh == null) return false;
        return string.Equals(m.Name, from, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Is part <paramref name="p"/>'s slot <paramref name="slot"/> the texture named
    /// <paramref name="from"/>? Against the slot's EFFECTIVE name -- the <c>.mtr</c>'s when the file supplies
    /// that slot, else the mesh's own bitmap or the graft model's name -- and never against an override in
    /// place, which is how <c>AurTextureReplaceSingleReference</c> @0x48d960 matches.</summary>
    private static Match Matches(int p, int slot, string? from)
    {
        if (string.IsNullOrEmpty(from)) return Match.Takes;
        if (MtrTex(p, slot) is string mtr)
            return string.Equals(mtr, from, StringComparison.OrdinalIgnoreCase) ? Match.Takes
                 : Named(p, slot, from) ? Match.MtrKept : Match.No;
        return Named(p, slot, from) ? Match.Takes : Match.No;
    }

    /// <summary>What <see cref="Matches"/> decided, so the caller need not re-ask the same three predicates.
    /// <see cref="MtrKept"/> is the one worth a line: the part WOULD have taken the replace on its bitmap or
    /// graft model, and the <c>.mtr</c>'s own texture stood it down.</summary>
    private enum Match { No, Takes, MtrKept }

    /// <summary>The bitmap lane: the mesh's own name for the slot, or -- slot 0 -- the graft model's.</summary>
    private static bool Named(int p, int slot, string? from)
        => MeshNamed(p, slot, from) || GraftNamed(p, slot, from);

    /// <summary>Slot <paramref name="slot"/>'s name from the part's <c>.mtr</c>, null when the file names none.
    /// <c>Material::BindAllStandardTextures</c> @0x4c6e30 binds a material's own slot only where the shared
    /// material leaves it empty and then lets the file's textures over the top, so a slot the <c>.mtr</c>
    /// names is the one the part draws -- and the one a replace has to be aimed at.</summary>
    private static string? MtrTex(int p, int slot)
    {
        MtrDef? m = SceneDb.PartMtr[p];
        return m != null && (uint)slot < (uint)m.Textures.Length && m.Textures[slot].Length > 0
             ? m.Textures[slot] : null;
    }

    /// <summary>Count and name a replace the part's <c>.mtr</c> stood down (<see cref="Match.MtrKept"/>): the
    /// authored texture stays, as it does in vanilla, where the shared material's texture is bound over the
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

    /// <summary>Does the part's MESH declare <paramref name="from"/> in slot <paramref name="slot"/>? The
    /// bitmap lane of <see cref="Matches"/>: <c>CGuiInvbox::SetObjectHilite</c> @0x691d50 un-highlights with
    /// ("gui_boxes_ingame", "gui_boxes_ingame") over a part showing "gui_inv_hilite".</summary>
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
