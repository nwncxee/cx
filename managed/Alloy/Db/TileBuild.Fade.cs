using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Fog of war and the two ramps: the per-tile reveal the BSP visitor stepped, the roof fade the camera's
/// follow target drives, and the one product each tile publishes so a walk only touches tiles that moved.</summary>
public static partial class TileBuild
{
    // ---- fog of war and the two ramps ----

    /// <summary>The free function <c>AuroraSetTileFoggedByWar</c> @0x453320, which
    /// <c>CNWCTile::SetTileExplored</c> @0x90de40 calls with <c>explored == 0</c> whenever the module's
    /// fog-of-war bits are set. While a tile is fogged its reveal ramp is held at 0, exactly as the
    /// @0x481000 BSP visitor holds the engine's.</summary>
    private sealed class TileFadeListState
    {
        /// <summary>A tile's reveal moved since the spanning statics were last brought to their cells'.</summary>
        public bool RevealMoved;
        public int[] Active = new int[256];
        public int[] Valid = new int[256];
        public int Count;
        public long TilesMarkClock = -1;
        public int TilesHigh = -1, TilesLive = -1;
        public uint SceneVal;
        public bool Dirty = true;
    }

    private static readonly TileFadeListState _fadeList = new();

    private static void SyncActiveTiles(DbId scene)
    {
        TileFadeListState fl = _fadeList;
        long clk = SceneDb.Tiles.MarkClock;
        int high = SceneDb.Tiles.High, live = SceneDb.Tiles.Live;
        if (!fl.Dirty && fl.SceneVal == scene.Value && fl.TilesMarkClock == clk && fl.TilesHigh == high && fl.TilesLive == live)
            return;
        int n = 0;
        for (int t = 1; t < high; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileScene[t] != scene) continue;
            if (SceneDb.TileFadeBoxN[t] > 0 || SceneDb.TileFogged[t]
                || SceneDb.TileReveal[t] < 1f || SceneDb.TileFade[t] < 1f
                || _published[t] != SceneDb.TileFade[t] || _publishedReveal[t] != SceneDb.TileReveal[t])
            {
                if (n == fl.Active.Length)
                {
                    int nextCap = RustHost.P19TailsStageRingGrowCap(fl.Active.Length, n + 1, SceneDb.MaxTiles);
                    if (nextCap <= n) break;
                    Array.Resize(ref fl.Active, nextCap);
                    Array.Resize(ref fl.Valid, nextCap);
                }
                fl.Active[n++] = t;
            }
        }
        fl.Count = n;
        fl.SceneVal = scene.Value;
        fl.TilesMarkClock = clk;
        fl.TilesHigh = high;
        fl.TilesLive = live;
        fl.Dirty = false;
    }

    public static void SetFoggedByWar(DbId scene, Vector3 pos, bool fogged)
    {
        int t = At(scene, pos);
        if (t < 0) return;
        if (SceneDb.TileFogged[t] == fogged) return;
        SceneDb.TileFogged[t] = fogged;
        if (fogged) SceneDb.TileReveal[t] = 0f;
        if (fogged || SceneDb.TileReveal[t] < 1f) _veiled = Math.Max(_veiled, 1);
        _fadeList.Dirty = true;
        SceneDb.Tiles.Mark(t, Dirty.Visible);
        Publish(t);
        RefreshSpanning();
    }

    /// <summary>Linux <c>Scene</c> +0x80 / Windows +0x78, <c>CAurScene::ResetAreaTileFading()</c>: every tile
    /// back to fully drawn and fully revealed.</summary>
    public static void ResetFading(DbId scene)
    {
        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileScene[t] != scene) continue;
            SceneDb.TileFade[t] = 1f;
            SceneDb.TileFadeAcc[t] = 0f;
            float reveal = SceneDb.TileFogged[t] ? 0f : 1f;
            SceneDb.TileReveal[t] = reveal;
            if (reveal < 1f) _veiled = Math.Max(_veiled, 1);
            Publish(t);
        }
        RefreshSpanning();
        _fadeList.Dirty = true;
    }

    /// <summary>The fade plane's TARGET: the camera's FOLLOW target's position, which
    /// <c>TileFadeRamp.OcclusionPlane</c> reaches through <c>Camera::BehaviorHost</c> -&gt;
    /// <c>AsBehaviorCameraFollow()</c> -&gt; <c>Gob::Position</c> -- the followed character, NOT the scene's
    /// focus, which is only the fallback (a plane through the origin ramps the wrong roofs).</summary>
    public static bool FadeTarget(DbId scene, DbId cam, out Vector3 target)
    {
        target = default;
        if (SceneDb.Cameras.Valid(cam))
        {
            DbId follow = SceneDb.CamFollow[cam.Index];
            if (SceneDb.Objects.Valid(follow)) { target = SceneDb.ObjPos[follow.Index]; return true; }
        }
        if (!SceneDb.Scenes.Valid(scene)) return false;
        target = SceneDb.SceneFocus[scene.Index];
        return target != Vector3.Zero;
    }

    /// <summary>The per-frame half, and the only hot method here: both per-tile ramps, over the dense table.
    /// The occlusion decision and the ramp arithmetic are <see cref="TileFadeRamp"/>'s
    /// (<see cref="TileFadeRamp.Plane"/>, <see cref="TileFadeRamp.TwoDBoxAbovePlane"/>,
    /// <see cref="TileFadeRamp.Step"/>) -- only the per-tile boxes differ. Allocation-free.</summary>
    public static void TickFade(DbId scene, Vector3 target, Vector3 camPos, float dt, int geomFadeMode,
                                DbId cam = default)
    {
        _fadeTicks++;
        bool planeOk = TileFadeRamp.Plane(target, camPos, out float nx, out float ny, out float d);
        // ProcessTriMeshParts @0x480d40 takes the fade path for (mode == 1 && the plane stands) || mode == 4:
        // mode 4 ("always") fades the roof whatever the camera is doing, so it must not be gated on the
        // plane -- and with mode 4 there is no plane to test against, so every tilefade-1 tile fades out.
        bool live = TileFadeRamp.FadeLive(geomFadeMode, planeOk);
        if (!live && _fading == 0 && _veiled == 0)
        {
            _classified = 0;
            _fadingOut = 0;
            _culling = false;
            _fadeMode = geomFadeMode;
            _planeOk = planeOk;
            _fadeTarget = target;
            return;
        }
        int fading = 0, veiled = 0, classified = 0, out_ = 0;
        bool always = live && !planeOk;
        // Only tiles IN FRONT of the camera are classified. TileFadeRamp.Tick's own cull takes all six
        // frustum planes (BoxVisible), as the engine's BSP visitor does; this culls against the
        // camera's near plane alone, which is the one that matters for the fault it prevents -- a roof
        // BEHIND the camera on the far side of the fade plane fading out unseen, and being transparent
        // already when the camera turns to it. SceneDb.CamVolume cannot serve here: a camera move CLEARS
        // CamVolumeSet (DbCamera.SetPosition/SetRotation) and the chase camera moves every frame, so at
        // animate time it is never set -- measured, "NO VIEW VOLUME YET" on every tick.
        bool cull = SceneDb.Cameras.Valid(cam);
        // DbCamera.Forward, not the raw column: the game turns the chase camera through its sub-object, so
        // CamRot stays identity and this near-plane test faced permanently straight down.
        Vector3 fwd = cull ? DbCamera.Forward(cam) : Vector3.Zero;
        if (cull && fwd.LengthSquared() < 1e-6f) cull = false;
        _culling = cull;
        SyncActiveTiles(scene);
        int[] active = _fadeList.Active;
        int[] valid = _fadeList.Valid;
        int activeCount = _fadeList.Count;
        int validCount = 0;
        for (int k = 0; k < activeCount; k++)
        {
            int t = active[k];
            if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileScene[t] == scene)
                valid[validCount++] = t;
        }
        if (validCount > 0)
        {
            var fp = new RustTailsTileFadeBatchParams
            {
                Dt = dt,
                Nx = nx,
                Ny = ny,
                D = d,
                CamX = camPos.X,
                CamY = camPos.Y,
                CamZ = camPos.Z,
                FwdX = fwd.X,
                FwdY = fwd.Y,
                FwdZ = fwd.Z,
                BoxStride = SceneDb.TileFadeBoxStride,
                Live = live ? (byte)1 : (byte)0,
                Always = always ? (byte)1 : (byte)0,
                Cull = cull ? (byte)1 : (byte)0,
            };
            RustTailsTileFadeBatchStats stats = RustHost.P19TailsTileFadeTickBatch(
                in fp, valid.AsSpan(0, validCount),
                SceneDb.TileBmin.AsSpan(), SceneDb.TileBmax.AsSpan(), SceneDb.TileFadeBoxN.AsSpan(), SceneDb.TileFogged.AsSpan(),
                SceneDb.TileFade.AsSpan(), SceneDb.TileFadeAcc.AsSpan(), SceneDb.TileReveal.AsSpan(),
                SceneDb.TileFadeBoxLo.AsSpan(), SceneDb.TileFadeBoxHi.AsSpan());
            for (int k = 0; k < validCount; k++)
                Publish(valid[k]);
            RefreshSpanning();
            fading = stats.Fading;
            veiled = stats.Veiled;
            classified = stats.Classified;
            out_ = stats.FadingOut;
        }
        _fading = fading;
        _veiled = veiled;
        _classified = classified;
        _fadingOut = out_;
        _fadeMode = geomFadeMode;
        _planeOk = planeOk;
        _fadeTarget = target;
        if (fading > _fadingPeak) _fadingPeak = fading;
    }

    private static int _fadeTicks, _fading, _fadingPeak, _veiled, _fadeMode, _classified, _fadingOut, _fadeBoxSpill;
    /// <summary><see cref="SetTileLights"/> calls whose cell held no tile: a palette the area never applied.</summary>
    private static int _tileLightMiss;
    /// <summary><see cref="SetTileLights"/> calls, and how many handed main light 1 / 2 black (lightcolor.2da
    /// row 0): a black main light is the area's choice, not a lost palette. Since boot, these four: the area
    /// edge that resets the other tallies fires AFTER <c>LoadArea</c>'s tile loop, which is when they count.</summary>
    private static int _palCalls, _palBlack1, _palBlack2;
    private static int _modelsWithAabb, _modelsNoAabb, _aabbParts, _partsMade, _droppedReal, _realPlaced;
    /// <summary>Walkmesh objects made from a <c>.wok</c>, placements whose tile model already carried an
    /// <c>aabb</c> node (so no <c>.wok</c> is loaded), and the three outcomes that make no object: no readable
    /// resource (a named refusal), an EMPTY walkmesh (what a tileset's filler tiles ship), and one that parsed
    /// with nodes but no <c>aabb</c>.</summary>
    private static int _wokMade, _wokInModel, _wokMissing, _wokNoNode, _wokEmpty;
    private static int _wokSaidN;
    private static readonly System.Collections.Generic.HashSet<string> _wokSaidNames = new(StringComparer.OrdinalIgnoreCase);
    private static readonly System.Collections.Generic.HashSet<string> _wokSeen = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The tile's WALKMESH, as its own invisible static object -- vanilla's floor and nothing else
    /// (<c>SceneBSPAddPart</c> @0x47ca10 files every <c>AsPartAABB</c> part at the BSP cell's <c>+0x90</c>, and
    /// <c>HitPartOnBSPNode</c> @0x47b790 casts against that). The geometry is NOT in the tile's <c>.mdl</c> but
    /// a separate <c>.wok</c> (restype 2016); a model with an <c>aabb</c> node loads none, so there is one.</summary>
    private static void Walkmesh(DbId scene, ModelDef tileDef, Vector3 pos, Quaternion rot, in Matrix4x4 place, bool border)
    {
        if (_wokSeen.Add(tileDef.Name) && _wokSeen.Count <= 12)
            _log?.Info($"TileBuild: walkmesh census: tile '{tileDef.Name}' modelAabb={Plan(tileDef).AabbNodes} "
                     + "(0 means its floor must come from the .wok)");
        // The self-check fixtures place tiles of their own, which have no .wok by design -- 1120 of them in a
        // run. They are not this session's world, so they are not on its census either: counted, they read as
        // the area's own missing floors (and the tally is session-long, because an area edge fires AFTER the
        // tile loop and would wipe the area's real numbers).
        bool fixture = tileDef.Name.StartsWith("cxtest", StringComparison.OrdinalIgnoreCase);
        if (Plan(tileDef).AabbNodes > 0) { if (!fixture) _wokInModel++; return; }
        ModelDef? wok = ModelCache.Acquire(tileDef.Name + ModelFeed.WokSuffix, out string? why);
        if (wok == null)
        {
            if (!fixture) { _wokMissing++; Said(tileDef.Name, why ?? "the cache would not hand one back"); }
            return;
        }
        // An empty walkmesh is a tileset's filler tile saying "no floor here", not a failure: the engine's own
        // loader ends with a surface mesh of no faces for exactly these. Counted apart from a refusal, and
        // never said out loud -- it was what made every area read as thousands of MISSING walkmeshes.
        if (wok.Nodes.Length == 0) { if (!fixture) _wokEmpty++; ModelCache.Release(wok); return; }
        bool any = false;
        foreach (NodeDef nd in wok.Nodes) if (nd.Kind == NodeKind.Aabb && nd.Aabb != null && nd.Aabb.Tree.Length > 0) { any = true; break; }
        if (!any) { _wokNoNode++; ModelCache.Release(wok); Said(tileDef.Name, "it parsed with no aabb node"); return; }
        DbId obj = NewObject(scene, wok, pos, rot, place, tile: false, walkmesh: true, border: border);
        if (obj.IsNull) { ModelCache.Release(wok); return; }
        // Filed with the cell's statics, so the tile's Drop (DeleteTile, SceneRevoke) frees it and releases the
        // .wok reference: a walkmesh lives exactly as long as its tile.
        Cell(pos, out int gx, out int gy);
        var key = CellKey(scene, gx, gy);
        if (!_statics.TryGetValue(key, out List<DbId>? list)) _statics[key] = list = new List<DbId>(2);
        list.Add(obj);
        _wokMade++;
    }

    /// <summary>Say the first walkmesh refusal out loud: a tileset whose <c>.wok</c>s CX cannot read has no
    /// floor anywhere, and the symptom (a creature nine metres up, a fogged frame) names nothing.</summary>
    private static void Said(string model, string why)
    {
        // The self-check fixtures run first and have no .wok by design; letting them spend the budget means
        // the real tileset's first failure is never named, which is the one that matters.
        if (model.StartsWith("cxtest", StringComparison.OrdinalIgnoreCase)) return;
        // DISTINCT names: a tileset's filler tiles repeat hundreds of times and would otherwise spend the
        // whole budget saying the same thing, which is exactly what hid the real failures once.
        if (_wokSaidNames.Contains(model)) return;
        _wokSaidNames.Add(model);
        if (_wokSaidN >= 8) return;
        _wokSaidN++;
        _log?.Always($"TileBuild: no walkmesh for tile '{model}' -- {why}.");
        if (_wokSaidN < 8) return;
        _log?.Always($"TileBuild: a tile walkmesh could not be loaded ({_wokMissing} with no .wok resource, "
                   + $"{_wokNoNode} parsed with no aabb node). Those tiles have NO FLOOR: a creature's "
                   + "ComputeZValue cast misses and the engine keeps its Z=9 sentinel.");
    }

    private static bool _planeOk, _culling;
    private static Vector3 _fadeTarget;

    /// <summary>Live NON-border tile placements: the area's own tiles, the ones a floor cast needs.</summary>
    private static int LiveReal()
    {
        int n = 0;
        for (int t = 1; t < SceneDb.Tiles.High; t++) if (SceneDb.Tiles.LiveAt(t) && !SceneDb.TileIsBorder[t]) n++;
        return n;
    }

    /// <summary>Live <c>aabb</c> parts in the whole database, counted on demand rather than tallied (a tally
    /// cannot be read against the area edge that resets it): whether the walkmeshes EXIST, independently of
    /// whether the hit set files them.</summary>
    private static int AabbLive(out int boxed)
    {
        int n = 0;
        boxed = 0;
        for (int p = 1; p < SceneDb.Parts.High; p++)
        {
            if (!SceneDb.Parts.LiveAt(p) || SceneDb.PartKindOf[p] != PartKind.Aabb) continue;
            n++;
            if (SceneDb.HitPartBMin[p].X <= SceneDb.HitPartBMax[p].X) boxed++;
        }
        return n;
    }

    /// <summary>Tiles whose model has <c>tilefade 1</c> geometry at all -- the population that CAN fade. Zero
    /// here with a zero peak says the tileset, not the ramp.</summary>
    private static int FadeCapable()
    {
        int n = 0;
        for (int t = 1; t < SceneDb.Tiles.High; t++) if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileFadeBoxN[t] > 0) n++;
        return n;
    }

    /// <summary>Hand the tile's two ramps to the draw, apart. The camera-occlusion fade is an ALPHA on the
    /// <c>tilefade 1</c> parts alone (<c>RenderDrawBucket</c> fades only its fade bucket); floors and walls stay
    /// solid. The fog-of-war reveal is FOG (<c>reveal^2</c> on the fog colour) and reaches every part of the tile,
    /// its cell's static placeables (<c>ProcessStaticParts</c> attaches them to the cell's <c>TileData</c>), and
    /// its source-light flames (<c>SetTileFlames</c> sets their <c>Gob+0x1a8</c> to the same <c>TileData</c>).
    /// A static's <c>&lt;model&gt;a</c> subtree goes by its own cells: see <see cref="RevealOf"/>.</summary>
    private static void Publish(int t)
    {
        float fade = SceneDb.TileFade[t], reveal = SceneDb.TileReveal[t];
        // the common case: a still tile costs two compares, not a part walk
        if (_published[t] == fade && _publishedReveal[t] == reveal) return;
        if (_publishedReveal[t] != reveal && _spanning.Count > 0) _fadeList.RevealMoved = true;
        _published[t] = fade;
        _publishedReveal[t] = reveal;
        PublishObject(SceneDb.TileObj[t], fade, reveal, placed: true);
        var cell = CellKey(SceneDb.TileScene[t], SceneDb.TileGridX[t], SceneDb.TileGridY[t]);
        if (_statics.TryGetValue(cell, out List<DbId>? statics))
        {
            for (int i = 0; i < statics.Count; i++)
                PublishObject(statics[i], fade, reveal, placed: true);
        }
        PublishObject(SceneDb.TileFlame1[t], fade, reveal);
        PublishObject(SceneDb.TileFlame2[t], fade, reveal);
    }

    /// <summary>The fog-of-war reveal part <paramref name="p"/> of a static takes. The engine fogs a part
    /// through the tile link <c>ProcessStaticParts</c> @0x470970 gives it, and on a non-border spawn
    /// <c>CollapsePartTree</c> @0x462ff0 leaves the <c>&lt;model&gt;a</c> subtree with the animated object, whose
    /// parts reach the draw buckets with no tile link: vanilla never fogs them, which shows what stands in
    /// unexplored cells. CX fogs them on purpose. The collapsed parts take the origin cell's reveal as the
    /// engine's do; a part of the kept subtree takes the reveal of the cell ITS OWN centre stands over, so a
    /// multi-tile water sheet is black exactly over its unexplored tiles instead of whole with one unexplored
    /// origin cell. After <c>PartTree</c>'s collapse the kept subtree is exactly the parts that still have a
    /// parent. A tile's own kept subtree lies inside the tile and takes the tile's reveal whole.</summary>
    private static float RevealOf(int o, int p, float reveal)
    {
        if (SceneDb.PartParent[p] < 0 || (SceneDb.ObjFlags[o] & ObjFlag.Tile) != 0) return reveal;
        Cell(SceneDb.ObjPos[o], out int ox, out int oy);
        KeptCell(o, p, out int gx, out int gy);
        if (gx == ox && gy == oy) return reveal;
        int t = At(SceneDb.ObjScene[o], gx, gy);
        return t >= 0 ? SceneDb.TileReveal[t] : 1f;
    }

    /// <summary>The cell under a kept-subtree part's centre: its mesh box centre carried up the part chain
    /// (the kept subtree keeps its local poses) and through the object's placement.</summary>
    private static void KeptCell(int o, int p, out int gx, out int gy)
    {
        Vector3 at = SceneDb.PartMeshDef[p] is MeshDef m ? (m.BMin + m.BMax) * 0.5f : Vector3.Zero;
        int hop = 0;
        for (int q = p; q >= 0 && hop < 64; q = SceneDb.PartParent[q], hop++)
            at = SceneDb.PartPos[q] + Vector3.Transform(at, SceneDb.PartRot[q]);
        Cell(Vector3.Transform(at, SceneDb.ObjWorld[o]), out gx, out gy);
    }

    /// <summary>Statics with a kept-subtree part over a cell other than their origin's: the only ones a
    /// reveal change in SOMEONE ELSE's cell has to reach. Pruned lazily; a dead handle is skipped.</summary>
    private static readonly List<DbId> _spanning = new();

    /// <summary>File <paramref name="obj"/> as spanning when it is one. Cold: a spawn or a hot reload.</summary>
    private static void NoteSpanning(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj) || _spanning.Contains(obj)) return;
        int o = obj.Index, first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
        Cell(SceneDb.ObjPos[o], out int ox, out int oy);
        for (int p = first; p < first + n; p++)
        {
            if (SceneDb.PartParent[p] < 0) continue;
            KeptCell(o, p, out int gx, out int gy);
            if (gx != ox || gy != oy) { _spanning.Add(obj); _fadeList.RevealMoved = true; return; }
        }
    }

    /// <summary>After any tile's reveal moved: bring every spanning static's kept parts to their own cells'.</summary>
    private static void RefreshSpanning()
    {
        if (!_fadeList.RevealMoved) return;
        _fadeList.RevealMoved = false;
        for (int i = _spanning.Count - 1; i >= 0; i--)
        {
            DbId obj = _spanning[i];
            if (!SceneDb.Objects.Valid(obj)) { _spanning.RemoveAt(i); continue; }
            int o = obj.Index, first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
            Cell(SceneDb.ObjPos[o], out int ox, out int oy);
            int origin = At(SceneDb.ObjScene[o], ox, oy);
            float originReveal = origin >= 0 ? SceneDb.TileReveal[origin] : 1f;
            for (int p = first; p < first + n; p++)
            {
                if (SceneDb.PartParent[p] < 0) continue;
                float r = RevealOf(o, p, originReveal);
                if (SceneDb.PartReveal[p] != r) { SceneDb.PartReveal[p] = r; SceneDb.TouchPart(p, Dirty.Material); }
            }
        }
    }

    /// <summary><paramref name="placed"/>: the object came through the tile spawn (a tile or a static), so its
    /// kept subtree goes through <see cref="RevealOf"/>; a flame is a plain object tree and takes the reveal whole.</summary>
    private static void PublishObject(DbId obj, float fade, float reveal, bool placed = false)
    {
        if (obj.IsNull || !SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index, first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
        for (int k = 0; k < n; k++)
        {
            int p = first + k;
            bool moved = false;
            float partFade = SceneDb.PartMtl[p].TileFade == TileFadeFades ? fade : 1f;
            if (SceneDb.PartFade[p] != partFade) { SceneDb.PartFade[p] = partFade; moved = true; }
            float partReveal = placed ? RevealOf(o, p, reveal) : reveal;
            if (SceneDb.PartReveal[p] != partReveal) { SceneDb.PartReveal[p] = partReveal; moved = true; }
            if (moved) SceneDb.TouchPart(p, Dirty.Material);
        }
    }

    /// <summary>The fade product each tile last published, so <see cref="TickFade"/> walks a tile's parts only
    /// when it moved. Seeded at -1 so the first publish always lands.</summary>
    private static readonly float[] _published = NewPublished(), _publishedReveal = NewPublished();
    private static float[] NewPublished() { var a = new float[SceneDb.MaxTiles]; Array.Fill(a, -1f); return a; }
}
