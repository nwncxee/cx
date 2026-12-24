using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>
/// Live in-module hot-swap for <c>.mdl</c> and <c>.wok</c> assets: rebuilds live tiles, static placeables,
/// walkmeshes, world objects, body-part grafts, weapons/riders, and GUI dolls without returning to the main menu,
/// preserving external engine <c>CAurPart*</c> shells, riders, PLT rows, and runtime texture overrides.
/// </summary>
public static class ModelHotReload
{
    private struct PartOverrideSnapshot
    {
        public string NodeName;
        public byte LodTree;
        public bool Enabled;
        public bool HadSubtreeGeometry;
        public bool MtrOverride;
        public string? MtrName;
        public uint Tex0, Tex1, Tex2, Tex3;
        public ushort[]? PltRows;
        public int TargetPart;
        public bool Consumed;
    }

    /// <summary>Reload all model/walkmesh resrefs in <paramref name="modelResRefs"/> and re-seat every live tile,
    /// static placeable, walkmesh, add-in animation set, and object currently rendering them. When
    /// <paramref name="tangentUpgradedMtrs"/> is provided, also reloads any live model whose material gained
    /// normal/tangent rendering on a mesh lacking tangents. Returns the number of live instances updated.</summary>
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

        Dictionary<string, int>? upgradedMtrs = ResolveUpgradedMtrs(tangentUpgradedMtrs);
        Dictionary<string, Dictionary<string, int>>? overrideNodeHints = null;
        if (upgradedMtrs != null)
            overrideNodeHints = CollectTangentUpgradeModels(upgradedMtrs, keys);

        if (keys.Count == 0) return 0;

        // Probe directly edited models BEFORE expanding supermodel dependents so a broken edit
        // keeps live dependents rendering/animating in their existing super chain instead of stripping them.
        var directKeys = new HashSet<string>(keys, StringComparer.OrdinalIgnoreCase);
        var preAcquired = new Dictionary<string, ModelDef>(StringComparer.OrdinalIgnoreCase);
        foreach (string dk in directKeys) ModelCache.Invalidate(dk);
        int swapped = 0;
        try
        {
            foreach (string dk in directKeys)
            {
                ModelDef? probed = ModelCache.Acquire(dk, out _);
                if (probed == null) keys.Remove(dk);
                else preAcquired[dk] = probed;
            }
            if (keys.Count == 0) return 0;

            ExpandDependentKeys(keys);
            ModelCache.InvalidateSuperDependents(keys);

            // Snapshot live ModelDef instances per key and invalidate remaining dependent keys BEFORE
            // acquiring replacements so supermodel chains and tile reference expansions bind cleanly.
            var oldByKey = new List<(string Key, HashSet<ModelDef> OldDefs)>();
            foreach (string key in keys)
            {
                var oldDefs = new HashSet<ModelDef>(ReferenceEqualityComparer.Instance);
                CollectLiveModels(key, oldDefs);
                if (!preAcquired.ContainsKey(key)) ModelCache.Invalidate(key);
                if (oldDefs.Count > 0) oldByKey.Add((key, oldDefs));
            }

            var acquired = new List<(ModelDef NewDef, HashSet<ModelDef> OldDefs)>(oldByKey.Count);
            try
            {
                foreach (var (key, oldDefs) in oldByKey)
                {
                    ModelDef? newDef = preAcquired.Remove(key, out ModelDef? ready)
                        ? ready
                        : ModelCache.Acquire(key, out _);
                    if (newDef == null) continue;
                    if (overrideNodeHints != null && overrideNodeHints.TryGetValue(key, out Dictionary<string, int>? nodeHints))
                    {
                        bool danglyGrew = false;
                        foreach (NodeDef n in newDef.Nodes)
                        {
                            if (n.Mesh is not { Tangents.Length: 0, Positions.Length: > 0 } md || MeshArena.Has(md)) continue;
                            if (!nodeHints.TryGetValue(n.Name, out int hint)) continue;
                            int prevHint = md.RenderHintId;
                            int prevVerts = md.Positions.Length;
                            md.RenderHintId = hint;
                            try { MdlParser.Tangents(md, n); }
                            finally { md.RenderHintId = prevHint; }
                            if (n.Kind == NodeKind.Dangly && n.Dangly != null && n.Rig != null && md.Positions.Length != prevVerts)
                                danglyGrew = true;
                        }
                        if (danglyGrew) CX.Alloy.Physics.DanglyRig.BuildAll(newDef);
                    }
                    MtrFeed.Warm(newDef);
                    acquired.Add((newDef, oldDefs));
                }
                foreach (var (newDef, oldDefs) in acquired)
                {
                    foreach (ModelDef oldDef in oldDefs)
                    {
                        if (ReferenceEquals(oldDef, newDef)) continue;
                        swapped += TileBuild.HotReloadModel(oldDef, newDef);
                        swapped += ReloadLiveObjects(oldDef, newDef);
                        swapped += DbAnim.ReloadAddIn(oldDef, newDef);
                    }
                }
            }
            finally
            {
                for (int i = 0; i < acquired.Count; i++)
                    ModelCache.Release(acquired[i].NewDef);
            }
        }
        finally
        {
            foreach (ModelDef leftover in preAcquired.Values)
                ModelCache.Release(leftover);
        }

        if (swapped > 0)
        {
            CasterPass.ListChanged();
            CasterPass.ShadowInvalidate();
            AlloyRenderer.InvalidateRecords();
            AlloyRenderer.CameraCut();
            GrassField.Rebake();
            LightmapBake.RekeyAll();
            EnvProbe.Revoke();
        }
        return swapped;
    }

    private static Dictionary<string, int>? ResolveUpgradedMtrs(IReadOnlyCollection<string>? mtrs)
    {
        if (mtrs == null || mtrs.Count == 0) return null;
        Dictionary<string, int>? upgraded = null;
        foreach (string m in mtrs)
        {
            if (string.IsNullOrEmpty(m)) continue;
            try
            {
                byte[]? bytes = TexRegistry.ReadResourceBytes(m, MtrFeed.MtrResType, out _);
                if (bytes is { Length: > 0 } && MtrDef.Parse(bytes, m).RenderHint is (2 or 3) and int hint)
                {
                    upgraded ??= new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
                    upgraded[m] = hint;
                }
            }
            catch (Exception e) { Facade.Log?.Info($"ModelHotReload: could not inspect '{m}.mtr': {e.Message}"); }
        }
        return upgraded;
    }

    private static Dictionary<string, Dictionary<string, int>>? CollectTangentUpgradeModels(
        Dictionary<string, int> upgraded, HashSet<string> outKeys)
    {
        Dictionary<string, Dictionary<string, int>>? overrideHints = null;

        void RecordOverrideParts(int o)
        {
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            for (int p = first; p < first + count; p++)
            {
                if (!SceneDb.PartMtrOverride[p] || SceneDb.PartMeshDef[p] is not { Tangents.Length: 0, Positions.Length: > 0 })
                    continue;
                if (PartMtrName(p) is not { Length: > 0 } mtrName || !upgraded.TryGetValue(mtrName, out int hint))
                    continue;
                if (SceneDb.PartModel[p] is not { } pm) continue;
                outKeys.Add(pm.Name);
                string nodeName = NodeNameOfPart(p);
                if (string.IsNullOrEmpty(nodeName)) continue;
                overrideHints ??= new Dictionary<string, Dictionary<string, int>>(StringComparer.OrdinalIgnoreCase);
                if (!overrideHints.TryGetValue(pm.Name, out Dictionary<string, int>? byNode))
                    overrideHints[pm.Name] = byNode = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
                byNode[nodeName] = hint;
            }
        }

        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t)) continue;
            ModelDef? td = SceneDb.TileModel[t];
            if (td != null && ModelNeedsTangentsFor(td, upgraded))
                outKeys.Add(td.Name);
            DbId obj = SceneDb.TileObj[t];
            if (!obj.IsNull && SceneDb.Objects.Valid(obj))
            {
                if (td != null && ObjectPartsNeedTangents(obj.Index, upgraded))
                    outKeys.Add(td.Name);
                RecordOverrideParts(obj.Index);
            }
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o) || SceneDb.ObjKindOf[o] != ObjKind.Model) continue;
            if (SceneDb.ObjModel[o] is { } m && ModelNeedsTangentsFor(m, upgraded))
                outKeys.Add(m.Name);
            if (SceneDb.ObjSeamLodModel1[o] is { } l1 && ModelNeedsTangentsFor(l1, upgraded))
                outKeys.Add(l1.Name);
            if (SceneDb.ObjSeamLodModel2[o] is { } l2 && ModelNeedsTangentsFor(l2, upgraded))
                outKeys.Add(l2.Name);
            RecordOverrideParts(o);
        }
        return overrideHints;
    }

    private static bool ModelNeedsTangentsFor(ModelDef model, Dictionary<string, int> upgradedMtrs)
    {
        foreach (NodeDef n in model.Nodes)
        {
            MeshDef? mesh = n.Mesh;
            if (mesh == null || mesh.Tangents.Length != 0 || mesh.Positions.Length == 0) continue;
            string mname = MtrDef.NameOf(mesh);
            if (mname.Length > 0 && upgradedMtrs.ContainsKey(mname)) return true;
        }
        return false;
    }

    private static string PartMtrName(int p)
        => SceneDb.PartMtr[p]?.Name ?? DrawRecipe.OverrideNameOf(SceneDb.PartRecipe[p]);

    private static bool ObjectPartsNeedTangents(int o, Dictionary<string, int> upgradedMtrs)
    {
        int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
        for (int p = first; p < first + count; p++)
        {
            if (SceneDb.PartMeshDef[p] is not { Tangents.Length: 0, Positions.Length: > 0 } mesh) continue;
            string mname = SceneDb.PartMtrOverride[p] ? PartMtrName(p) : MtrDef.NameOf(mesh);
            if (mname.Length > 0 && upgradedMtrs.ContainsKey(mname)) return true;
        }
        return false;
    }

    private static void ExpandDependentKeys(HashSet<string> keys)
    {
        bool changed;
        do
        {
            changed = false;
            for (int t = 1; t < SceneDb.Tiles.High; t++)
            {
                if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileModel[t] is not { } tm || keys.Contains(tm.Name)) continue;
                bool hit = UsesAnyInSuperChain(tm, keys) || ModelHasReferenceInKeys(tm, keys);
                if (!hit && SceneDb.TileObj[t] is var tobj && !tobj.IsNull && SceneDb.Objects.Valid(tobj))
                    hit = ObjectUsesSubModelKey(tobj.Index, tm, keys);
                if (hit && keys.Add(tm.Name)) changed = true;
            }
            for (int o = 1; o < SceneDb.Objects.High; o++)
            {
                if (!SceneDb.Objects.LiveAt(o) || SceneDb.ObjKindOf[o] != ObjKind.Model) continue;
                if (SceneDb.ObjModel[o] is { } om && !keys.Contains(om.Name))
                {
                    bool hit = UsesAnyInSuperChain(om, keys);
                    if (!hit && TileBuild.IsStatic(SceneDb.Objects.IdAt(o)))
                        hit = ModelHasReferenceInKeys(om, keys) || ObjectUsesSubModelKey(o, om, keys);
                    if (hit && keys.Add(om.Name)) changed = true;
                }
                if (SceneDb.ObjSeamLodModel1[o] is { } l1 && !keys.Contains(l1.Name)
                    && UsesAnyInSuperChain(l1, keys) && keys.Add(l1.Name)) changed = true;
                if (SceneDb.ObjSeamLodModel2[o] is { } l2 && !keys.Contains(l2.Name)
                    && UsesAnyInSuperChain(l2, keys) && keys.Add(l2.Name)) changed = true;
            }
            if (DbAnim.CollectAddInSuperDependents(keys)) changed = true;
        } while (changed);
    }

    private static bool UsesAnyInSuperChain(ModelDef model, HashSet<string> keys)
    {
        for (ModelDef? cur = model; cur != null; cur = cur.Super)
            if ((!ReferenceEquals(cur, model) && keys.Contains(cur.Name))
                || (cur.SuperName.Length > 0 && keys.Contains(cur.SuperName)))
                return true;
        return false;
    }

    private static bool ModelHasReferenceInKeys(ModelDef model, HashSet<string> keys)
    {
        foreach (NodeDef n in model.Nodes)
            if (n.Kind == NodeKind.Reference && n.Reference != null && n.Reference.Model.Length > 0
                && keys.Contains(n.Reference.Model)) return true;
        return false;
    }

    private static bool ObjectUsesSubModelKey(int o, ModelDef owner, HashSet<string> keys)
    {
        int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
        for (int p = first; p < first + count; p++)
        {
            ModelDef? pm = SceneDb.PartModel[p];
            if (pm != null && !ReferenceEquals(pm, owner) && (keys.Contains(pm.Name) || UsesAnyInSuperChain(pm, keys)))
                return true;
        }
        return false;
    }

    private static void CollectLiveModels(string key, HashSet<ModelDef> into)
    {
        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileModel[t] is { } tm
                && string.Equals(tm.Name, key, StringComparison.OrdinalIgnoreCase))
                into.Add(tm);
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            if (SceneDb.ObjModel[o] is { } om && string.Equals(om.Name, key, StringComparison.OrdinalIgnoreCase))
                into.Add(om);
            if (SceneDb.ObjSeamLodModel1[o] is { } l1 && string.Equals(l1.Name, key, StringComparison.OrdinalIgnoreCase))
                into.Add(l1);
            if (SceneDb.ObjSeamLodModel2[o] is { } l2 && string.Equals(l2.Name, key, StringComparison.OrdinalIgnoreCase))
                into.Add(l2);
        }
        DbAnim.CollectLiveAddIns(key, into);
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
            bool baseReplaced = ReferenceEquals(SceneDb.ObjModel[o], oldDef);
            bool l1Replaced = ReferenceEquals(SceneDb.ObjSeamLodModel1[o], oldDef);
            bool l2Replaced = ReferenceEquals(SceneDb.ObjSeamLodModel2[o], oldDef);
            if (!baseReplaced && SceneDb.ObjModel[o] == null)
            {
                bool newHeldLod = ModelCache.Holds(newDef);
                int releaseOldLod = 0;
                if (l1Replaced && (!newHeldLod || ModelCache.TryAddRef(newDef)))
                {
                    if (ModelCache.Holds(oldDef)) releaseOldLod++;
                    SceneDb.ObjSeamLodModel1[o] = newDef;
                }
                if (l2Replaced && (!newHeldLod || ModelCache.TryAddRef(newDef)))
                {
                    if (ModelCache.Holds(oldDef)) releaseOldLod++;
                    SceneDb.ObjSeamLodModel2[o] = newDef;
                }
                for (int r = 0; r < releaseOldLod; r++)
                    if (ModelCache.Holds(oldDef)) ModelCache.Release(oldDef);
                ModelDef? lod1 = SceneDb.ObjSeamLodModel1[o], lod2 = SceneDb.ObjSeamLodModel2[o];
                if (lod1 != null) DbAnim.SetLodModels(obj, lod1, lod2);
                SceneDb.Touch(obj, Dirty.Tree);
                swapped++;
                continue;
            }

            int rootIdx = DbAnim.GraftRoot(o);
            DbId rootObj = SceneDb.Objects.IdAt(rootIdx);
            bool hasSeparateRoot = rootIdx != o && SceneDb.Objects.Valid(rootObj);
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];

            // Evaluate pre-reload subtree geometry before mutating ref children or riders so we distinguish
            // explicit PartEnabled=false overrides from parts merely gated off for lacking geometry.
            PartGate.ComputeSubtreeGeometry(hasSeparateRoot ? rootObj : obj);
            PartOverrideSnapshot[] partSnaps = SnapshotPartOverrides(first, count);

            nint facadeShell = Facade.ObjectShell(obj);
            var savedShells = PartShell.SnapshotForPartRange(obj, obj, first, count);
            var savedRootShells = hasSeparateRoot
                ? PartShell.SnapshotForPartRange(rootObj, obj, first, count)
                : null;

            // Destroy existing reference children so PartTree.Build respawns fresh ones cleanly.
            var refChildren = new HashSet<DbId>();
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

            // Snapshot non-reference riders (attached weapons, body-part grafts, UI panels) by attach node name,
            // including riders whose node vanished in a prior edit (ObjAttachPart == -1 with ObjAttachNode preserved).
            var riders = new List<(DbId Child, string NodeName, bool Grafted, bool RootOrphan)>();
            var seenChildren = new HashSet<int>();
            void CollectRidersFrom(int hostIdx)
            {
                for (int k = SceneDb.FirstRider(hostIdx); k != 0;)
                {
                    int next = SceneDb.NextRider(k - 1);
                    int c = k - 1;
                    if (seenChildren.Add(c) && SceneDb.Objects.LiveAt(c))
                    {
                        DbId attachTo = SceneDb.ObjAttachTo[c];
                        if (attachTo.Value == obj.Value || (hasSeparateRoot && attachTo.Value == rootObj.Value))
                        {
                            int ap = SceneDb.ObjAttachPart[c];
                            if (ap >= first && ap < first + count)
                            {
                                string nodeName = NodeNameOfPart(ap);
                                riders.Add((SceneDb.Objects.IdAt(c), nodeName, DbAnim.Grafted(c), false));
                                SceneDb.SetAttachPart(c, -1);
                                SceneDb.ObjAttachNode[c] = string.IsNullOrEmpty(nodeName) ? null : nodeName;
                            }
                            else if (ap < 0 && !string.IsNullOrEmpty(SceneDb.ObjAttachNode[c]))
                            {
                                if (attachTo.Value == obj.Value)
                                    riders.Add((SceneDb.Objects.IdAt(c), SceneDb.ObjAttachNode[c]!, DbAnim.Grafted(c), false));
                                else if (hasSeparateRoot && attachTo.Value == rootObj.Value)
                                    riders.Add((SceneDb.Objects.IdAt(c), SceneDb.ObjAttachNode[c]!, DbAnim.Grafted(c), true));
                            }
                        }
                    }
                    k = next;
                }
            }
            CollectRidersFrom(o);
            if (hasSeparateRoot) CollectRidersFrom(rootIdx);

            // Snapshot part-attached cameras targeting this object's part range.
            var camRiders = new List<(DbId Cam, string NodeName)>();
            for (int c = 0; c < SceneDb.Cameras.High; c++)
            {
                if (!SceneDb.Cameras.LiveAt(c)) continue;
                DbId camTo = SceneDb.CamAttachTo[c];
                if (camTo.Value != obj.Value && (!hasSeparateRoot || camTo.Value != rootObj.Value)) continue;
                int cp = SceneDb.CamAttachPart[c];
                if (cp >= first && cp < first + count)
                {
                    camRiders.Add((SceneDb.Cameras.IdAt(c), NodeNameOfPart(cp)));
                    SceneDb.CamAttachPart[c] = -1;
                }
            }

            // Swap model pointers while maintaining exact ModelCache refcounts per slot (defer oldDef release until PartTree.Build frees old parts).
            bool newHeld = ModelCache.Holds(newDef);
            int releaseOld = 0;
            if (baseReplaced && (!newHeld || ModelCache.TryAddRef(newDef)))
            {
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjModel[o] = newDef;
            }
            if (l1Replaced && (!newHeld || ModelCache.TryAddRef(newDef)))
            {
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjSeamLodModel1[o] = newDef;
            }
            if (l2Replaced && (!newHeld || ModelCache.TryAddRef(newDef)))
            {
                if (ModelCache.Holds(oldDef)) releaseOld++;
                SceneDb.ObjSeamLodModel2[o] = newDef;
            }

            ModelDef? mainModel = SceneDb.ObjModel[o];
            ModelDef? alt1 = SceneDb.ObjSeamLodModel1[o], alt2 = SceneDb.ObjSeamLodModel2[o];
            if (mainModel == null)
            {
                for (int r = 0; r < releaseOld; r++)
                    if (ModelCache.Holds(oldDef)) ModelCache.Release(oldDef);
                ReleaseUnusedSnapshots(partSnaps);
                if (alt1 != null) DbAnim.SetLodModels(obj, alt1, alt2);
                SceneDb.Touch(obj, Dirty.Tree);
                swapped++;
                continue;
            }
            for (int p = first; p < first + count; p++)
            {
                if (SceneDb.PartSlot[p] >= 0)
                {
                    AlloyRenderer.DbRelease(p);
                    SceneDb.PartSlot[p] = -1;
                }
            }
            PartTree.Build(obj, mainModel, new PartTree.TreeOptions { Lod1 = alt1, Lod2 = alt2 });
            for (int r = 0; r < releaseOld; r++)
                if (ModelCache.Holds(oldDef)) ModelCache.Release(oldDef);

            int newFirst = SceneDb.ObjPartFirst[o], newCount = SceneDb.ObjPartCount[o];
            bool restoredDisable = RestorePartOverrides(newFirst, newCount, partSnaps);
            ReleaseUnusedSnapshots(partSnaps);

            PartShell.RebindForPartRange(obj, obj, savedShells, facadeShell);
            if (savedRootShells != null) PartShell.RebindForPartRange(rootObj, obj, savedRootShells, 0);

            bool anyGraft = false;
            foreach (var (child, nodeName, grafted, rootOrphan) in riders)
            {
                if (!SceneDb.Objects.Valid(child)) continue;
                int np = FindPartByNodeName(newFirst, newCount, nodeName);
                if (rootOrphan && np < 0) continue;
                SceneDb.SetAttachPart(child.Index, np);
                if (np < 0 && !string.IsNullOrEmpty(nodeName)) SceneDb.ObjAttachNode[child.Index] = nodeName;
                if (grafted && np >= 0)
                {
                    anyGraft = true;
                    for (int ap = np; ap >= 0; ap = SceneDb.PartParent[ap]) SceneDb.PartEnabled[ap] = true;
                }
                SceneDb.Touch(child, Dirty.Tree | Dirty.Xform);
            }
            if (restoredDisable)
            {
                for (int k = 0; k < partSnaps.Length; k++)
                {
                    ref PartOverrideSnapshot snap = ref partSnaps[k];
                    if (snap.Consumed && snap.TargetPart >= 0 && !snap.Enabled && snap.HadSubtreeGeometry)
                        SceneDb.PartEnabled[snap.TargetPart] = false;
                }
            }
            foreach (var (cam, camNodeName) in camRiders)
            {
                if (!SceneDb.Cameras.Valid(cam)) continue;
                SceneDb.CamAttachPart[cam.Index] = FindPartByNodeName(newFirst, newCount, camNodeName);
                SceneDb.TouchCam(cam, Dirty.Xform);
            }
            if (anyGraft || restoredDisable)
                PartGate.Reflow(obj);
            if (hasSeparateRoot)
            {
                int anchor = SceneDb.ObjAttachPart[o];
                if ((uint)anchor < (uint)SceneDb.MaxParts && SceneDb.Parts.LiveAt(anchor))
                    for (int ap = anchor; ap >= 0; ap = SceneDb.PartParent[ap]) SceneDb.PartEnabled[ap] = true;
                DbAnim.TreeChanged(rootObj);
                PartGate.Reflow(rootObj);
                ObjectSlots.NoteSkinned(rootObj);
                DbAnim.ComposeFor(rootObj);
            }

            if (alt1 != null) DbAnim.SetLodModels(obj, alt1, alt2);
            ObjectSlots.NoteSkinned(obj);
            DbAnim.TreeChanged(obj);
            DbAnim.RebindActiveRuns(obj);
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
            if (SceneDb.PartLodTree[p] <= 1 && string.Equals(NodeNameOfPart(p), nodeName, StringComparison.OrdinalIgnoreCase))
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
                SceneDb.PartPltRow.AsSpan(p * SceneDb.PltLayers, SceneDb.PltLayers).CopyTo(plt);
                SceneDb.PartPltOwn[p] = false;
            }
            snaps[k] = new PartOverrideSnapshot
            {
                NodeName = NodeNameOfPart(p),
                LodTree = SceneDb.PartLodTree[p],
                Enabled = SceneDb.PartEnabled[p],
                HadSubtreeGeometry = PartGate.SubtreeHasGeometry(p),
                MtrOverride = SceneDb.PartMtrOverride[p],
                MtrName = SceneDb.PartMtrOverride[p] ? PartMtrName(p) : null,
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

    private static bool RestorePartOverrides(int newFirst, int newCount, PartOverrideSnapshot[] snaps)
    {
        if (snaps.Length == 0 || newCount <= 0) return false;
        bool restoredDisable = false;
        for (int p = newFirst; p < newFirst + newCount; p++)
        {
            string name = NodeNameOfPart(p);
            if (string.IsNullOrEmpty(name)) continue;
            byte lod = SceneDb.PartLodTree[p];
            int idx = -1;
            if (snaps.Length > 0)
            {
                Span<byte> lods = snaps.Length <= 64 ? stackalloc byte[snaps.Length] : new byte[snaps.Length];
                Span<byte> cons = snaps.Length <= 64 ? stackalloc byte[snaps.Length] : new byte[snaps.Length];
                Span<byte> matches = snaps.Length <= 64 ? stackalloc byte[snaps.Length] : new byte[snaps.Length];
                for (int k = 0; k < snaps.Length; k++)
                {
                    lods[k] = snaps[k].LodTree;
                    cons[k] = snaps[k].Consumed ? (byte)1 : (byte)0;
                    matches[k] = string.Equals(snaps[k].NodeName, name, StringComparison.OrdinalIgnoreCase) ? (byte)1 : (byte)0;
                }
                if (RustHost.P18SaHotReloadMatchPartSnap(lod, lods, cons, matches, out RustSaHotReloadPartMatch m) && m.Matched != 0)
                    idx = m.SnapIdx;
            }
            if (idx < 0) continue;

            ref PartOverrideSnapshot snap = ref snaps[idx];
            snap.Consumed = true;
            snap.TargetPart = p;

            int tBase = p * PartSlots.Slots;
            SceneDb.PartTexId[tBase] = (int)snap.Tex0;
            SceneDb.PartTexId[tBase + 1] = (int)snap.Tex1;
            SceneDb.PartTexId[tBase + 2] = (int)snap.Tex2;
            SceneDb.PartTexId[tBase + 3] = (int)snap.Tex3;

            if (snap.PltRows != null)
                PltColors.SetPartRows(p, snap.PltRows);
            if (snap.MtrOverride)
            {
                MtrDef? ovr = !string.IsNullOrEmpty(snap.MtrName) ? MtrDef.ResolveImmediate(snap.MtrName) : null;
                if (SceneDb.PartMeshDef[p] is { } mesh)
                    ObjectTex.ApplyPartMaterial(p, mesh, wantOverride: true, ovr);
                else
                {
                    SceneDb.PartMtrOverride[p] = true;
                    SceneDb.PartMtr[p] = ovr;
                }
            }
            if (!snap.Enabled && snap.HadSubtreeGeometry)
                restoredDisable = true;
        }
        return restoredDisable;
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
