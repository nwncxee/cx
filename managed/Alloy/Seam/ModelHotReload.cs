using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Alloy.Mdl;

namespace CX.Alloy.Seam;

/// <summary>
/// Live in-module hot-swap for <c>.mdl</c> and <c>.wok</c> assets: rebuilds live tiles, static placeables,
/// walkmeshes, world objects, body-part grafts, weapons/riders, and GUI dolls without returning to the main menu,
/// preserving external engine <c>CAurPart*</c> shells, riders, PLT rows, and runtime texture overrides.
/// </summary>
public static class ModelHotReload
{
    private const ushort MtrResType = 3008;   // not-an-offset: CResMTR restype id

    private struct PartOverrideSnapshot
    {
        public string NodeName;
        public byte LodTree;
        public bool Enabled;
        public bool MtrOverride;
        public string? MtrName;
        public uint Tex0, Tex1, Tex2, Tex3;
        public ushort[]? PltRows;
        public bool Consumed;
    }

    /// <summary>Reload all model/walkmesh resrefs in <paramref name="modelResRefs"/> and re-seat every live tile,
    /// static placeable, walkmesh, and object currently rendering them. When <paramref name="tangentUpgradedMtrs"/>
    /// is provided, also reloads any live model whose material gained normal/tangent rendering on a mesh lacking
    /// tangents. Returns the number of live instances updated.</summary>
    public static int Reload(
        IReadOnlyCollection<string>? modelResRefs,
        IReadOnlyCollection<string>? tangentUpgradedMtrs = null)
    {
        var keys = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (modelResRefs != null)
        {
            foreach (string r in modelResRefs)
                if (!string.IsNullOrEmpty(r)) keys.Add(r);
        }

        if (tangentUpgradedMtrs != null && tangentUpgradedMtrs.Count > 0)
            CollectTangentUpgradeModels(tangentUpgradedMtrs, keys);

        if (keys.Count == 0) return 0;

        int swapped = 0;
        foreach (string key in keys)
        {
            ModelCache.Invalidate(key);
            ModelDef? oldDef = FindLiveModel(key);
            if (oldDef == null) continue;

            ModelDef? newDef = ModelCache.Acquire(key, out _);
            if (newDef == null) continue;
            try
            {
                MtrFeed.Warm(newDef);
                swapped += TileBuild.HotReloadModel(oldDef, newDef);
                swapped += ReloadLiveObjects(oldDef, newDef);
            }
            finally
            {
                ModelCache.Release(newDef);
            }
        }

        if (swapped > 0)
        {
            CasterPass.ListChanged();
            CasterPass.ShadowInvalidate();
            AlloyRenderer.InvalidateRecords();
            GrassField.Rebake();
            LightmapBake.RekeyAll();
            EnvProbe.Revoke();
        }
        return swapped;
    }

    private static void CollectTangentUpgradeModels(IReadOnlyCollection<string> mtrs, HashSet<string> outKeys)
    {
        var upgraded = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (string m in mtrs)
        {
            if (string.IsNullOrEmpty(m)) continue;
            try
            {
                byte[]? bytes = TexRegistry.ReadResourceBytes(m, MtrResType, out _);
                if (bytes is { Length: > 0 } && MtrDef.Parse(bytes, m).RenderHint is 2 or 3)
                    upgraded.Add(m);
            }
            catch (Exception) { }
        }
        if (upgraded.Count == 0) return;

        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t)) continue;
            if (SceneDb.TileModel[t] is { } td && ModelNeedsTangentsFor(td, upgraded))
                outKeys.Add(td.Name);
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o) || SceneDb.ObjKindOf[o] != ObjKind.Model) continue;
            if (SceneDb.ObjModel[o] is { } m && ModelNeedsTangentsFor(m, upgraded))
            {
                outKeys.Add(m.Name);
                continue;
            }
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            for (int p = first; p < first + count; p++)
            {
                if (SceneDb.PartMtrOverride[p] && SceneDb.PartMeshDef[p] is { Tangents.Length: 0, Positions.Length: > 0 }
                    && SceneDb.PartMtr[p] is { } mtr && upgraded.Contains(mtr.Name)
                    && SceneDb.PartModel[p] is { } pm)
                {
                    outKeys.Add(pm.Name);
                    break;
                }
            }
        }
    }

    private static bool ModelNeedsTangentsFor(ModelDef model, HashSet<string> upgradedMtrs)
    {
        foreach (NodeDef n in model.Nodes)
        {
            MeshDef? mesh = n.Mesh;
            if (mesh == null || mesh.Tangents.Length != 0 || mesh.Positions.Length == 0) continue;
            string mname = MtrDef.NameOf(mesh);
            if (mname.Length > 0 && upgradedMtrs.Contains(mname)) return true;
        }
        return false;
    }

    private static ModelDef? FindLiveModel(string key)
    {
        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileModel[t] is { } tm
                && string.Equals(tm.Name, key, StringComparison.OrdinalIgnoreCase))
                return tm;
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            if (SceneDb.ObjModel[o] is { } om && string.Equals(om.Name, key, StringComparison.OrdinalIgnoreCase))
                return om;
            if (SceneDb.ObjSeamLodModel1[o] is { } l1 && string.Equals(l1.Name, key, StringComparison.OrdinalIgnoreCase))
                return l1;
            if (SceneDb.ObjSeamLodModel2[o] is { } l2 && string.Equals(l2.Name, key, StringComparison.OrdinalIgnoreCase))
                return l2;
        }
        return null;
    }

    private static int ReloadLiveObjects(ModelDef oldDef, ModelDef newDef)
    {
        var targets = new List<DbId>();
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o) || SceneDb.ObjKindOf[o] != ObjKind.Model) continue;
            if ((SceneDb.ObjFlags[o] & ObjFlag.Tile) != 0) continue;
            DbId obj = SceneDb.Objects.IdAt(o);
            if (TileBuild.IsStatic(obj)) continue;
            if (ReferenceEquals(SceneDb.ObjModel[o], oldDef)
                || ReferenceEquals(SceneDb.ObjSeamLodModel1[o], oldDef)
                || ReferenceEquals(SceneDb.ObjSeamLodModel2[o], oldDef))
            {
                targets.Add(obj);
            }
        }
        if (targets.Count == 0) return 0;

        int swapped = 0;
        foreach (DbId obj in targets)
        {
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            nint facadeShell = Facade.ObjectShell(obj);
            List<(nint Shell, string NodeName)> savedShells = PartShell.Snapshot(obj);

            // Destroy existing reference children so PartTree.Build respawns fresh ones cleanly.
            var refChildren = new HashSet<DbId>();
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            for (int p = first; p < first + count; p++)
            {
                DbId rc = SceneDb.PartRefObj[p];
                if (!rc.IsNull && SceneDb.Objects.Valid(rc))
                {
                    refChildren.Add(rc);
                    SceneDb.PartRefObj[p] = default;
                }
            }
            foreach (DbId rc in refChildren)
            {
                _ = SceneDb.PieceUnlink(obj, rc);
                ObjectSlots.DestroyRecord(rc);
            }

            // Snapshot non-reference riders (attached weapons, body-part grafts, UI panels) by attach node name.
            var riders = new List<(DbId Child, string NodeName, bool Grafted)>();
            for (int k = SceneDb.FirstRider(o); k != 0;)
            {
                int next = SceneDb.NextRider(k - 1);
                int c = k - 1;
                if (SceneDb.Objects.LiveAt(c) && SceneDb.ObjAttachTo[c].Value == obj.Value)
                {
                    int ap = SceneDb.ObjAttachPart[c];
                    if (ap >= first && ap < first + count)
                    {
                        string nodeName = NodeNameOfPart(ap);
                        riders.Add((SceneDb.Objects.IdAt(c), nodeName, DbAnim.Grafted(c)));
                        SceneDb.SetAttachPart(c, -1);
                    }
                }
                k = next;
            }

            // Snapshot per-part overrides/textures/PLT/disabled gates before PartTree.Build calls PartTree.Free.
            PartOverrideSnapshot[] partSnaps = SnapshotPartOverrides(first, count);

            // Swap model pointers while maintaining exact ModelCache refcounts per slot (defer oldDef release until PartTree.Build frees old parts).
            bool baseReplaced = ReferenceEquals(SceneDb.ObjModel[o], oldDef);
            bool l1Replaced = ReferenceEquals(SceneDb.ObjSeamLodModel1[o], oldDef);
            bool l2Replaced = ReferenceEquals(SceneDb.ObjSeamLodModel2[o], oldDef);
            int releaseOld = 0;
            if (baseReplaced)
            {
                ModelDef? acquired = ModelCache.Acquire(newDef.Name, out _);
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjModel[o] = acquired ?? newDef;
            }
            if (l1Replaced)
            {
                ModelDef? acquired = ModelCache.Acquire(newDef.Name, out _);
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjSeamLodModel1[o] = acquired ?? newDef;
            }
            if (l2Replaced)
            {
                ModelDef? acquired = ModelCache.Acquire(newDef.Name, out _);
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjSeamLodModel2[o] = acquired ?? newDef;
            }

            ModelDef mainModel = SceneDb.ObjModel[o]!;
            ModelDef? alt1 = SceneDb.ObjSeamLodModel1[o], alt2 = SceneDb.ObjSeamLodModel2[o];
            PartTree.Build(obj, mainModel, new PartTree.TreeOptions { Lod1 = alt1, Lod2 = alt2 });
            for (int r = 0; r < releaseOld; r++)
                if (ModelCache.Holds(oldDef)) ModelCache.Release(oldDef);

            int newFirst = SceneDb.ObjPartFirst[o], newCount = SceneDb.ObjPartCount[o];
            RestorePartOverrides(newFirst, newCount, partSnaps);
            ReleaseUnusedSnapshots(partSnaps);

            PartShell.Rebind(obj, savedShells, facadeShell);

            bool anyGraft = false;
            foreach (var (child, nodeName, grafted) in riders)
            {
                if (!SceneDb.Objects.Valid(child)) continue;
                int np = FindPartByNodeName(newFirst, newCount, nodeName);
                SceneDb.SetAttachPart(child.Index, np);
                if (grafted && np >= 0)
                {
                    anyGraft = true;
                    for (int ap = np; ap >= 0; ap = SceneDb.PartParent[ap]) SceneDb.PartEnabled[ap] = true;
                }
                SceneDb.Touch(child, Dirty.Tree | Dirty.Xform);
            }
            if (anyGraft) PartGate.Reflow(obj);

            if (alt1 != null) DbAnim.SetLodModels(obj, alt1, alt2);
            ObjectSlots.NoteSkinned(obj);
            DbAnim.TreeChanged(obj);
            DbAnim.ComposeFor(obj);
            if (facadeShell != 0) ObjectSlots.RecomputeBounds(obj, facadeShell);
            for (int p = newFirst; p < newFirst + newCount; p++) HitBounds.PartBox(p);
            HitBounds.Refresh(o);
            SceneDb.Touch(obj, Dirty.Tree | Dirty.Xform | Dirty.Material | Dirty.Texture);
            swapped++;
        }
        return swapped;
    }

    private static string NodeNameOfPart(int p)
    {
        ModelDef? pm = SceneDb.PartModel[p];
        int ni = SceneDb.PartNode[p];
        return pm != null && (uint)ni < (uint)pm.Nodes.Length ? pm.Nodes[ni].Name : "";
    }

    private static int FindPartByNodeName(int first, int count, string nodeName)
    {
        if (string.IsNullOrEmpty(nodeName)) return -1;
        for (int p = first; p < first + count; p++)
            if (string.Equals(NodeNameOfPart(p), nodeName, StringComparison.OrdinalIgnoreCase))
                return p;
        return -1;
    }

    private static PartOverrideSnapshot[] SnapshotPartOverrides(int first, int count)
    {
        if (count <= 0) return Array.Empty<PartOverrideSnapshot>();
        var snaps = new PartOverrideSnapshot[count];
        for (int k = 0; k < count; k++)
        {
            int p = first + k;
            int tBase = p * PartSlots.Slots;
            ushort[]? plt = null;
            if (SceneDb.PartPltOwn[p])
            {
                plt = new ushort[SceneDb.PltLayers];
                Array.Copy(SceneDb.PartPltRow, p * SceneDb.PltLayers, plt, 0, SceneDb.PltLayers);
                SceneDb.PartPltOwn[p] = false;
            }
            snaps[k] = new PartOverrideSnapshot
            {
                NodeName = NodeNameOfPart(p),
                LodTree = SceneDb.PartLodTree[p],
                Enabled = SceneDb.PartEnabled[p],
                MtrOverride = SceneDb.PartMtrOverride[p],
                MtrName = SceneDb.PartMtrOverride[p] ? SceneDb.PartMtr[p]?.Name : null,
                Tex0 = (uint)SceneDb.PartTexId[tBase],
                Tex1 = (uint)SceneDb.PartTexId[tBase + 1],
                Tex2 = (uint)SceneDb.PartTexId[tBase + 2],
                Tex3 = (uint)SceneDb.PartTexId[tBase + 3],
                PltRows = plt,
            };
            SceneDb.PartTexId[tBase] = SceneDb.PartTexId[tBase + 1] = SceneDb.PartTexId[tBase + 2] = SceneDb.PartTexId[tBase + 3] = 0;
        }
        return snaps;
    }

    private static void RestorePartOverrides(int newFirst, int newCount, PartOverrideSnapshot[] snaps)
    {
        if (snaps.Length == 0 || newCount <= 0) return;
        for (int p = newFirst; p < newFirst + newCount; p++)
        {
            string name = NodeNameOfPart(p);
            if (string.IsNullOrEmpty(name)) continue;
            byte lod = SceneDb.PartLodTree[p];
            int idx = -1;
            for (int k = 0; k < snaps.Length; k++)
            {
                if (!snaps[k].Consumed && snaps[k].LodTree == lod
                    && string.Equals(snaps[k].NodeName, name, StringComparison.OrdinalIgnoreCase))
                { idx = k; break; }
            }
            if (idx < 0)
            {
                for (int k = 0; k < snaps.Length; k++)
                {
                    if (!snaps[k].Consumed && string.Equals(snaps[k].NodeName, name, StringComparison.OrdinalIgnoreCase))
                    { idx = k; break; }
                }
            }
            if (idx < 0) continue;

            ref PartOverrideSnapshot snap = ref snaps[idx];
            snap.Consumed = true;

            int tBase = p * PartSlots.Slots;
            SceneDb.PartTexId[tBase] = (int)snap.Tex0;
            SceneDb.PartTexId[tBase + 1] = (int)snap.Tex1;
            SceneDb.PartTexId[tBase + 2] = (int)snap.Tex2;
            SceneDb.PartTexId[tBase + 3] = (int)snap.Tex3;

            if (snap.PltRows != null)
            {
                Array.Copy(snap.PltRows, 0, SceneDb.PartPltRow, p * SceneDb.PltLayers, SceneDb.PltLayers);
                SceneDb.PartPltOwn[p] = true;
            }
            if (snap.MtrOverride)
            {
                MtrDef? ovr = !string.IsNullOrEmpty(snap.MtrName) ? MtrDef.Resolve(snap.MtrName) : null;
                SceneDb.PartMtrOverride[p] = true;
                SceneDb.PartMtr[p] = ovr;
                if (SceneDb.PartMeshDef[p] is { } mesh)
                {
                    PartMaterial pm = SceneDb.PartMtl[p];
                    pm.RenderHint = ovr != null && ovr.RenderHint != 0 ? ovr.RenderHint : MtrDef.Hint(mesh.RenderHint);
                    SceneDb.PartMtl[p] = pm;
                }
            }
            if (!snap.Enabled)
                SceneDb.PartEnabled[p] = false;
        }
    }

    private static void ReleaseUnusedSnapshots(PartOverrideSnapshot[] snaps)
    {
        for (int k = 0; k < snaps.Length; k++)
        {
            if (snaps[k].Consumed) continue;
            if (snaps[k].Tex0 != 0) TexRegistry.Release(new TexId(snaps[k].Tex0));
            if (snaps[k].Tex1 != 0) TexRegistry.Release(new TexId(snaps[k].Tex1));
            if (snaps[k].Tex2 != 0) TexRegistry.Release(new TexId(snaps[k].Tex2));
            if (snaps[k].Tex3 != 0) TexRegistry.Release(new TexId(snaps[k].Tex3));
        }
    }
}
