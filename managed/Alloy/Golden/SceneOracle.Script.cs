using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal sealed unsafe partial class SceneFeedScript
{
    private DbId _world, _panel, _other;

    private void Play()
    {
        Tables();
        Scenes();
        ComingAndMoving();
        Looks();
        Content();
        Riders();
        Composition();
        DrawOrder();
        Panels();
        TextsAndCameras();
        TileGrid();
        OneIndexTwice();
        WhatATenantLeaves();
        SizeClasses();
        StaleHandles();
        BadRange();
        Edges();
        FullTables();
        Wrap();
        Leave();
        Frame("everything gone");
    }

    /// <summary>The tables' allocator by itself, over one of 64 slots: the order slots and runs come back in, what a full table
    /// answers, what a handle reads once its slot moved on.</summary>
    private void Tables()
    {
        using var t = new DbTable(64);
        string Mint() => Id(t.Alloc());
        string Run(int n) => t.AllocRange(n, out int first) ? $"{n} at {first}" : $"{n} refused";
        var ids = new List<DbId>();
        for (int k = 0; k < 5; k++) ids.Add(t.Alloc());
        Say("singles " + string.Join(' ', ids.Select(Id)));
        t.Free(ids[1]); t.Free(ids[3]); t.Free(ids[3]);
        Say($"after freeing the second and the fourth, twice the last: {Mint()} {Mint()} {Mint()}, live {t.Live}, the old handle {(t.Valid(ids[3]) ? "holds" : "is dead")}");
        Say("runs " + string.Join(", ", new[] { 3, 4, 5, 1, 0, -1 }.Select(Run)) + $", held {t.RangeHeld} high {t.High}");
        t.FreeRange(8);
        Say($"a freed run is dead to {Enumerable.Range(8, 4).Count(t.LiveAt)} of its slots, {Run(4)}, {Run(4)}");
        t.FreeRange(9);
        Say($"a run freed from its middle leaves live {t.Live} held {t.RangeHeld}");
        Step("table: slots and runs");
        t.Mark(2, Dirty.Xform); t.Mark(2, Dirty.Anim); t.Mark(5, Dirty.Tree); t.Mark(63, Dirty.Text); t.Mark(64, Dirty.Text); t.Mark(-1, Dirty.Text);
        Say($"dirty {string.Join(' ', Enumerable.Range(0, t.DirtyCount).Select(k => $"{t.DirtyIndex(k)}={(int)t.DirtyAt(t.DirtyIndex(k))}"))}, marked again {t.ReMarkClock}");
        t.TakeDirty();
        Say($"taken {t.DirtyTakes}: {t.DirtyCount} left, slot 2 {(int)t.DirtyAt(2)}");
        DbId last = t.Alloc();
        t.Free(last);
        DbId next = t.Alloc();
        Say($"freed and made again before the fold: {Id(last)} then {Id(next)}, dirty {(int)t.DirtyAt(next.Index)}");
        Step("table: marks");
        int singles = 0;
        while (!t.Alloc().IsNull) singles++;
        Say($"{singles} more fill it: live {t.Live} high {t.High}, {Run(1)}");
        for (int i = 1; i < 64; i++) t.Free(t.IdAt(i));
        Say($"emptied: live {t.Live} held {t.RangeHeld} high {t.High}, {Mint()}, {Run(16)}, {Run(32)}");
        t.TrimRanges();
        Say($"trimmed: high {t.High}, {Run(16)}, {Run(64)}");
        Step("table: full, emptied, trimmed");
    }

    private void Scenes()
    {
        TileBuild.SetTileset(5f);
        _world = Scene("sceneArea");
        _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
        _panel = Scene("sceneGUI_sheet");
        _other = Scene("SceneGui_Sheet");
        Scene("");
        Scene(new string('s', 80));
        DbId twin = Scene(new string('s', 80));
        Say($"the session's world is {Id(DbScene.World())}");
        Both("scenes made, two under one name");
        _call.DestroyScene(SceneDb.SceneFacade[twin.Index]);
        Scene("sceneGUI_again");
        Both("a scene destroyed, its row used again in the same frame");
    }

    private DbId _crate, _lamp, _body, _tree;

    private void ComingAndMoving()
    {
        _crate = Make("sco_crate");
        Step("an object made, in no scene");
        Join(_crate, _world);
        Move(_crate, new Vector3(12f, 14f, 0f));
        Both("it joins the world and is placed");
        Frame("nothing happens");
        _lamp = Put("sco_lamp", _world, new Vector3(20f, 20f, 0f));
        Say($"its flame is {Id(SceneDb.PartRefObj[SceneDb.ObjPartFirst[_lamp.Index] + 4])}");
        Both("a lamp with a light, an emitter and a model of its own");
        _tree = Put("sco_tree", _world, new Vector3(30f, 20f, 0f));
        Both("a tree with two coarser levels");
        _body = Put("sco_body", _world, new Vector3(16f, 16f, 0f));
        _call.Gob(67, Shell(_body));
        Both("a creature");
        Say($"absent {(_call.NewObject("sco_absent").IsNull ? "is no object" : "IS AN OBJECT")}");
        DbId torn = Put(Unreadable, _world, new Vector3(18f, 18f, 0f));
        Both("a model nobody has, and one that cannot be read");
        Destroy(torn);
        Move(_crate, new Vector3(13f, 14f, 0f));
        Move(_crate, new Vector3(14f, 14f, 0.5f));
        _call.SetOrientation(Shell(_body), new Quaternion(0f, 0f, 0.6f, 0.8f));
        _call.Scale(Shell(_crate), 2f, 0);
        _call.Scale(Shell(_tree), 0.5f, 1);
        Both("moved twice, turned, scaled on both channels");
    }

    private static nint Shell(DbId id) => Facade.ObjectShell(id);

    private void Looks()
    {
        _call.SetAlpha(Shell(_crate), 0.5f);
        _call.Tint(Shell(_body), new Vector3(0.25f, 0.5f, 0.75f), 0.5f);
        _call.Illuminate(Shell(_body), new Vector3(0.5f, 0.25f, 0f));
        Both("faded, tinted, lit from within");
        _call.Gob(51, Shell(_crate));
        _call.Gob(61, Shell(_crate));
        _call.GobInt(53, Shell(_lamp), 3);
        _call.Wind(Shell(_tree), true, 0.75f);
        _call.GobByte(50, Shell(_body), 0);
        _call.GobByte(73, Shell(_body), 1);
        _call.GobByte(16, Shell(_crate), 1);
        _call.Gob(86, Shell(_crate));
        Both("shadow, fog, light priority, wind and the flags beside them");
        Say($"rhand gated {_call.Gate(Shell(_body), "rhand", false)}, a node it has not {_call.Gate(Shell(_body), "tail", false)}");
        Both("a subtree switched off");
        Say($"back {_call.Gate(Shell(_body), "rhand", true)}");
        _call.SetAlpha(Shell(_crate), 1f);
        _call.Gob(52, Shell(_crate));
        _call.Gob(62, Shell(_crate));
        _call.Wind(Shell(_tree), false, 0f);
        Both("and all of it put back");
        SceneDb.TouchPart(SceneDb.ObjPartFirst[_crate.Index] + 1, Dirty.Deform);
        Both("one part deformed only");
    }

    private void Content()
    {
        Say($"wood to iron {ObjectTex.Replace(_crate, "sco_wood", "sco_iron")}, again {ObjectTex.Replace(_crate, "sco_wood", "sco_iron")}, a name it does not wear {ObjectTex.Replace(_crate, "sco_none", "sco_iron")}");
        Both("a texture replaced, twice");
        Say($"skin to a palette {ObjectTex.Replace(_body, "sco_skin", "sco_plt", rows: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], kind: TexKind.Plt)}");
        PltColors.SetRows(_body, [9, 8, 7]);
        Both("a palette and its rows");
        ObjectTex.SetEnvMap(_crate, "sco_shine");
        Both("an environment map");
        Say($"restored {ObjectTex.Restore(_crate)} and {ObjectTex.Restore(_body)}");
        ObjectTex.SetEnvMap(_crate, null);
        Both("textures restored");
        _files.Lock(LateMaterial, StandInFiles.Mtr, true);
        DbId late = Put("sco_late_box", _world, new Vector3(22f, 12f, 0f));
        Both("a box whose material cannot be read yet");
        _files.Lock(LateMaterial, StandInFiles.Mtr, false);
        _files.Put(LateMaterial, StandInFiles.Mtr, "texture0 sco_late_d\ntexture1 sco_late_n\n");
        OverrideReset.Apply([LateMaterial], reloaded: false);
        MtrFeed.Pump(16);
        OverrideReset.Tick();
        Both("its material is there");
        _files.Put("sco_iron", StandInFiles.Mtr, "texture0 sco_rust_d\nrenderhint NormalAndSpecMapped\n");
        OverrideReset.Apply(["sco_iron"], reloaded: false);
        Both("a material everybody wears replaced by an override");
        Destroy(late);
        Both("the box gone");
    }

    private void Riders()
    {
        DbId torch = Put("sco_flame", _panel, default);
        Say($"on the hand {_call.Attach(torch, _body, "rhand", 0)}, on a node it has not {_call.Attach(Make("sco_flame"), _body, "tail", 0)}");
        Both("a torch in a hand, carried into the world from a panel");
        DbId spark = Make("sco_flame");
        Say($"on the torch {_call.Attach(spark, torch, "tongue", 3)}, the torch on the spark {_call.Attach(torch, spark, "tongue", 3)}");
        Both("a rider on a rider, then a ring of the two");
        Say($"back on the hand {_call.Attach(torch, _body, "rhand", 3)}, every mode {string.Join(' ', new[] { 1, 2, 4, 9 }.Select(m => _call.Attach(spark, torch, "root", m)))}");
        Move(_body, new Vector3(17f, 16f, 0f));
        Both("the ring undone, the carrier moves");
        Destroy(torch);
        Say($"its rider hangs on {Id(SceneDb.ObjAttachTo[spark.Index])}");
        DbId heir = Put("sco_crate", _world, new Vector3(11f, 11f, 0f));
        int filed = SceneDb.FirstRider(heir.Index) - 1;
        Say($"the new tenant's list starts at {filed}, {(filed >= 0 && SceneDb.RiderParent(filed).Value == heir.Value ? "HIS OWN" : "whose parent is the old one")}");
        Both("the carried carrier destroyed, its index taken by a crate");
        Destroy(spark);
        Destroy(heir);
        Both("both gone");
    }

    private void Composition()
    {
        Say($"head {_call.Append(_body, "sco_head", "neck")}, helm {_call.Append(_body, "sco_helm", "neck")}, no such node {_call.Append(_body, "sco_head", "tail")}, no such model {_call.Append(_body, "sco_absent", "neck")}");
        Say("pieces " + Pieces(_body));
        Both("two pieces on one neck");
        DbId head = First(_body);
        Say($"itself {SceneDb.PieceLink(_body, _body)}, owned already {SceneDb.PieceLink(_crate, head)}, its owner {SceneDb.PieceLink(head, _body)}, "
          + $"a dead one {SceneDb.PieceLink(_body, DbId.Make(head.Index, head.Gen + 1))}, off another's list {SceneDb.PieceUnlink(_crate, head)}{SceneDb.PieceStats()}");
        Say($"helm cut {_call.Amputate(_body, "sco_helm")}, again {_call.Amputate(_body, "sco_helm")}, a node of its own {_call.Amputate(_body, "torso")}");
        Say("pieces " + Pieces(_body));
        Both("links refused, a piece cut off");
        Say($"helm {_call.Append(_body, "sco_helm", "neck")}, torso {_call.Gate(Shell(_body), "torso", true)}");
        Say("pieces " + Pieces(_body));
        Move(_body, new Vector3(18f, 16f, 0f));
        Both("a new helm on a used index, the creature moves");
        DbId whole = _body;
        Destroy(_body);
        Say($"its head {(SceneDb.Objects.Valid(head) ? "LIVES" : "is dead")}, live {SceneDb.Objects.Live}");
        _body = Put("sco_body", _world, new Vector3(16f, 16f, 0f));
        Say($"the old handle {(SceneDb.Objects.Valid(whole) ? "HOLDS" : "is dead")}, pieces of the new one {Pieces(_body)}");
        Both("the creature destroyed with its pieces, another made at once");
    }

    private static string Pieces(DbId of)
    {
        var all = new List<string>();
        foreach (DbId p in SceneDb.Pieces(of)) all.Add(Id(p));
        return all.Count == 0 ? "none" : string.Join(' ', all);
    }

    private static DbId First(DbId of) { foreach (DbId p in SceneDb.Pieces(of)) return p; return default; }

    private void DrawOrder()
    {
        nint s = SceneDb.SceneFacade[_world.Index];
        string Order() => string.Join(' ', Enumerable.Range(0, DbScene.MemberCount(_world)).Select(k => Id(DbScene.Members(_world)[k])));
        _call.SceneOf(32, s, Shell(_body)); Say(Order());
        _call.SceneOf(33, s, Shell(_crate)); Say(Order());
        _call.SceneAt(34, s, Shell(_lamp), Shell(_body)); Say(Order());
        _call.SceneAt(35, s, Shell(_tree), Shell(_body)); Say(Order());
        SceneShell.Flush(_world);
        Both("first, last, after, before");
        _call.Highlight(s, Shell(_body), new Vector3(1f, 0.5f, 0f));
        _call.Highlight(s, Shell(_lamp), new Vector3(0f, 0.5f, 1f));
        _call.Highlight(s, Shell(_body), new Vector3(0f, 1f, 0f));
        _call.SceneOf(29, s, Shell(_body));
        _call.SceneOf(28, s, Shell(_lamp));
        DbId sky = Put("sco_crate", _world, default), fade = Put("sco_crate", _world, default);
        _call.Sky(s, Shell(sky), Shell(_body));
        _call.SkyAlpha(s, 0.25f, 1); _call.SkyAlpha(s, 0.5f, 1); _call.SceneOf(45, s, Shell(fade));
        Both("highlights, the shadow caster, the blind light, a sky");
        _call.SkyAlpha(s, 1f, 1);
        _call.Scene(46, s);
        _call.Fog(s, 5f, 45f, new Vector3(0.5f, 0.25f, 0.125f));
        _call.Scene(27, s);
        Both("the sky turned over and off, fog, animations stopped");
        Destroy(_body);
        Destroy(fade);
        Say($"highlights {SceneDb.SceneHighlights[_world.Index]?.Count}, shadow caster {Id(SceneDb.SceneShadowGob[_world.Index])}, sky {Id(SceneDb.SceneSky(_world, 1))}, fade {Id(SceneDb.SceneSkyFade[_world.Index])}, blind light {Id(SceneDb.BlindLights)}");
        _body = Put("sco_body", _world, new Vector3(16f, 16f, 0f));
        Both("what they all named destroyed");
        _call.SceneOf(37, s, Shell(_lamp));
        _call.SceneOf(28, s, 0);
        _call.Scene(26, s);
        Destroy(sky);
        Both("the rest let go");
    }

    private void Panels()
    {
        DbId knob = Put("sco_crate", _panel, default), label = Make("sco_flame");
        _call.Attach(label, knob, "lid", 1);
        Both("a button and its label in a panel");
        Join(knob, _world);
        Move(knob, new Vector3(9f, 9f, 0f));
        Say($"label in {Id(SceneDb.ObjScene[label.Index])}");
        Both("carried into the world");
        Join(knob, _other);
        Say($"label in {Id(SceneDb.ObjScene[label.Index])}");
        Both("and into another panel");
        _call.SceneOf(65, SceneDb.SceneFacade[_panel.Index], Shell(knob));
        Say($"members {DbScene.MemberCount(_panel)} and {DbScene.MemberCount(_other)}");
        Both("a third scene takes it without telling the second");
        _call.DestroyScene(SceneDb.SceneFacade[_panel.Index]);
        Say($"button {(SceneDb.Objects.Valid(knob) ? "lives" : "IS DEAD")} in {Id(SceneDb.ObjScene[knob.Index])}, label in {Id(SceneDb.ObjScene[label.Index])}");
        Both("its panel destroyed under it");
        _panel = Scene("sceneGUI_sheet");
        Join(knob, _panel);
        Both("a new panel on the same row takes it");
        Destroy(label);
        Destroy(knob);
        Both("button and label gone");
    }

    private void TextsAndCameras()
    {
        DbId text = _call.NewText(3);
        Say($"text {Id(text)}");
        Join(text, _panel);
        Both("a text in a panel");
        _call.Destroy(Shell(text));
        DbId crate = Put("sco_crate", _panel, default);
        Both("a crate on the text's index");
        Destroy(crate);
        text = _call.NewText(1);
        Say($"text {Id(text)}, offset {SceneDb.TextPosOffset[text.Index]}");
        Both("and a text again");
        TextObjects.Destroy(text);

        DbId a = _call.NewCamera("camera"), b = _call.NewCamera("Camera");
        Say($"cameras {Id(a)} \"{SceneDb.CamName[a.Index]}\" and {Id(b)} \"{SceneDb.CamName[b.Index]}\"");
        DbCamera.AttachToScene(a, _world);
        DbCamera.AttachToScene(b, _panel);
        DbCamera.SetPosition(a, new Vector3(16f, 6f, 10f));
        DbCamera.SetOrientation(a, new Quaternion(0.6f, 0f, 0f, 0.8f));
        DbCamera.SetViewPort(b, 10f, 20f, 0f, 300f);
        DbCamera.SetClipDist(a, 0.5f, 90f);
        DbCamera.SetViewAngle(a, 60f);
        Both("two cameras under one name");
        DbCamera.NewFrame();
        DbCamera.SetPosition(a, new Vector3(17f, 6f, 10f));
        DbCamera.Destroy(b);
        DbId c = _call.NewCamera("camera");
        Say($"the next is {Id(c)} \"{SceneDb.CamName[c.Index]}\" over object {Id(SceneDb.CamObj[c.Index])}");
        Both("one destroyed, another on its row");
        DbCamera.Destroy(a);
        DbCamera.Destroy(a);
        DbCamera.Destroy(c);
        Both("no cameras");
    }

    private void TileGrid()
    {
        nint s = SceneDb.SceneFacade[_world.Index];
        const string Tile = "cxtest_tile", Flat = "cxtest_flat";
        Vector3 a = TileBuild.CellPos(1, 1, 0), b = TileBuild.CellPos(2, 1, 1), c = TileBuild.CellPos(3, 1, 0);
        Say($"tiles {Tiled(Tile, a, 0)}, {Tiled(Tile, b, 1)}, {Tiled(Flat, c, 2)}, no such model {Tiled("sco_absent", TileBuild.CellPos(4, 1, 0), 0)}, off the grid {Tiled(Flat, new Vector3(-500f, 0f, 0f), 0)}");
        _call.Scene(25, s);
        Both("tiles placed");
        DbId prop = _call.SpawnStatic(s, "sco_crate", a + new Vector3(1f, 1f, 0f), new Quaternion(0f, 0f, 0.6f, 0.8f));
        Say($"placeable {Id(prop)}");
        Both("a static placeable");
        _call.TileColours(s, a, new Vector3(0.25f, 0.5f, 0.75f), new Vector3(1f, 0f, 0f));
        DbId f1 = Make("sco_flame"), f2 = Make("sco_flame");
        _call.TileFlames(s, a, Shell(f1), Shell(f2));
        Say($"lights {TileBuild.NumTileLights(_world, a)} flames {TileBuild.NumTileFlames(_world, a)}");
        _call.TileTexture(s, b, "sco_new", "tcn01_floor01");
        Both("colours, flames, a texture swapped on one tile");
        TileBuild.SetFoggedByWar(_world, a, true);
        TileBuild.SetFoggedByWar(_world, b, true);
        Both("two tiles in the fog of war");
        TileBuild.SetFoggedByWar(_world, a, false);
        for (int k = 0; k < 2; k++) TileBuild.TickFade(_world, a, a + new Vector3(0f, -30f, 12f), 0.125f, geomFadeMode: 1);
        Both("one explored, two ticks of its ramp");
        for (int k = 0; k < 40; k++) TileBuild.TickFade(_world, a, a + new Vector3(0f, -30f, 12f), 0.125f, geomFadeMode: 1);
        Both("the ramp run out");
        _call.Scene(16, s);
        Both("the fades reset");
        Say($"over the first tile {Tiled(Flat, a, 3)}, at {TileBuild.At(_world, a)}");
        Both("a cell taken by another tile");
        _call.At(11, s, b);
        Say($"deleted: tile {TileBuild.At(_world, b)}, tiles {SceneDb.Tiles.Live} lights {SceneDb.Lights.Live}; next {Tiled(Tile, TileBuild.CellPos(5, 5, 0), 0)}");
        Both("a tile deleted, another on its row");
        _call.At(11, s, b);
        Both("deleted once more");

        string Tiled(string model, Vector3 at, int turn)
        {
            long had = SceneDb.Tiles.MarkClock;
            nint shell = _call.SpawnTile(s, model, at, turn);
            int t = TileBuild.At(_world, at);
            return SceneDb.Tiles.MarkClock == had ? "refused" : $"{(t < 0 ? "in no cell" : Id(SceneDb.Tiles.IdAt(t)))}{(shell != 0 ? " with a shell" : "")}";
        }
    }

    private void OneIndexTwice()
    {
        DbId was = _crate;
        Destroy(_crate);
        _crate = Put("sco_lamp", _world, new Vector3(12f, 14f, 0f));
        Say($"{Id(was)} then {Id(_crate)}");
        Both("a crate's index and parts taken by a lamp before the fold");
        DbId[] row = [.. Enumerable.Range(0, 4).Select(k => Put("sco_flame", _world, new Vector3(10f + k, 10f, 0f)))];
        Destroy(row[1]); Destroy(row[0]); Destroy(row[3]);
        row[0] = Put("sco_crate", _world, new Vector3(10f, 12f, 0f));
        row[1] = Put("sco_head", _world, new Vector3(11f, 12f, 0f));
        Both("three of four gone, two come");
        for (int k = 0; k < 3; k++) { Destroy(row[0]); row[0] = Put(k == 1 ? "sco_lamp" : "sco_crate", _world, new Vector3(10f, 12f + k, 0f)); }
        Both("one index through four tenants in a frame");
        foreach (int k in new[] { 0, 1, 2 }) Destroy(row[k]);
        DbId blown = Put("sco_tree", _world, new Vector3(10f, 15f, 0f));
        _call.Wind(Shell(blown), true, 0.75f);
        _call.Scale(Shell(blown), 1.5f, 1);
        _call.GobInt(53, Shell(blown), 3);
        string Kept(DbId id) => $"{Id(id)} wind {SceneDb.ObjSeamWind[id.Index]} scale mode {SceneDb.ObjSeamScaleMode[id.Index]} light priority {SceneDb.ObjSeamLightPri[id.Index]}";
        Say(Kept(blown));
        Destroy(blown);
        blown = Put("sco_crate", _world, new Vector3(10f, 15f, 0f));
        Say(Kept(blown));
        Both("a crate on the index of a tree with wind, a scale mode and a light priority");
        Destroy(blown);
        Destroy(_crate);
        _crate = Put("sco_crate", _world, new Vector3(12f, 14f, 0f));
        Both("the crate back");
    }

    /// <summary>A row of every table, dirtied in each of its plain columns, given up and taken again: what the next tenant
    /// finds in a column is what nobody put back.</summary>
    private void WhatATenantLeaves()
    {
        void Used(DbId obj)
        {
            for (int k = 0; k < SceneDb.ObjPartCount[obj.Index]; k++) _db.Dirty(SceneDb.Parts, SceneDb.ObjPartFirst[obj.Index] + k);
            _db.Dirty(SceneDb.Objects, obj.Index);
        }

        DbId was = Put("sco_crate", _world, new Vector3(8f, 8f, 0f));
        Frame("a crate to use up");
        Used(was);
        Destroy(was);
        DbId now = Put("sco_crate", _world, new Vector3(8f, 8f, 0f));
        Say($"{Id(was)} at {SceneDb.ObjPartFirst[was.Index]} then {Id(now)} at {SceneDb.ObjPartFirst[now.Index]}");
        Both("a crate on the rows of a used one");
        Used(now);
        Destroy(now);
        DbId text = _call.NewText(2);
        Join(text, _panel);
        Say($"text {Id(text)}");
        Both("a text on the row of a used crate");
        _db.Dirty(SceneDb.Objects, text.Index);
        _call.Destroy(Shell(text));
        now = Put("sco_crate", _world, new Vector3(8f, 8f, 0f));
        Both("a crate on the row of a used text");
        Destroy(now);

        nint s = SceneDb.SceneFacade[_world.Index];
        Vector3 at = TileBuild.CellPos(6, 2, 0);
        _call.SpawnTile(s, "cxtest_tile", at, 0);
        Frame("a tile to use up");
        int tile = TileBuild.At(_world, at);
        DbId first = SceneDb.Tiles.IdAt(tile);
        for (int k = 0; TileBuild.LightAt(tile, k) >= 0; k++) _db.Dirty(SceneDb.Lights, TileBuild.LightAt(tile, k));
        Used(SceneDb.TileObj[tile]);
        _db.Dirty(SceneDb.Tiles, tile);
        _call.At(11, s, at);
        _call.SpawnTile(s, "cxtest_tile", at, 0);
        Say($"tile {Id(first)} then {Id(SceneDb.Tiles.IdAt(TileBuild.At(_world, at)))}");
        Both("a tile on the rows of a used one, its lights with it");

        DbId scene = Scene("sceneGUI_used");
        _db.Dirty(SceneDb.Scenes, scene.Index);
        _call.DestroyScene(SceneDb.SceneFacade[scene.Index]);
        scene = Scene("sceneGUI_used");
        Both("a scene on the row of a used one");
        _call.DestroyScene(SceneDb.SceneFacade[scene.Index]);
        DbId cam = _call.NewCamera("used");
        _db.Dirty(SceneDb.Cameras, cam.Index);
        _db.Dirty(SceneDb.Objects, SceneDb.CamObj[cam.Index].Index);
        DbCamera.Destroy(cam);
        cam = _call.NewCamera("used");
        Say($"camera {Id(cam)}");
        Both("a camera on the row of a used one");
        DbCamera.Destroy(cam);
        Frame("the used rows given up");
    }

    private void SizeClasses()
    {
        DbId[] ids = [.. Sizes.Select((n, k) => Put($"sco_row{n}", _world, new Vector3(5f + k, 5f, 0f)))];
        string Firsts() => string.Join(' ', ids.Select(i => SceneDb.Objects.Valid(i) ? $"{SceneDb.ObjPartFirst[i.Index]}+{SceneDb.ObjPartCount[i.Index]}" : "-"));
        Say(Firsts());
        Both("a tree of every size class");
        for (int k = 0; k < ids.Length; k += 2) Destroy(ids[k]);
        for (int k = 0; k < ids.Length; k += 2) ids[k] = Put($"sco_row{Sizes[ids.Length - 1 - k]}", _world, new Vector3(5f + k, 6f, 0f));
        Say(Firsts());
        Both("every other one gone, their runs handed out again");
        PartTree.Build(ids[1], SceneDb.ObjModel[ids[2].Index]!);
        PartTree.Build(ids[1], SceneDb.ObjModel[ids[1].Index]!);
        Say(Firsts());
        Both("a tree rebuilt twice in a frame");
        foreach (DbId id in ids) Destroy(id);
        SceneDb.Parts.TrimRanges();
        Both("all gone, the runs at the top handed back");
    }

    private void StaleHandles()
    {
        DbId gone = Put("sco_crate", _world, new Vector3(3f, 3f, 0f));
        Destroy(gone);
        DbId heir = Put("sco_head", _world, new Vector3(4f, 4f, 0f));
        Frame("a crate gone, a head on its index");
        SceneDb.Touch(gone, Dirty.Xform | Dirty.Tree);
        DbScene.Join(_world, gone);
        DbScene.Leave(_world, gone);
        DbScene.RenderFirst(_world, gone);
        DbScene.AddHighlight(_world, gone, Vector3.One);
        DbScene.ObjectDied(gone);
        ObjectTex.SetEnvMap(gone, "sco_shine");
        PltColors.SetRows(gone, [1, 2, 3]);
        PartTree.Free(gone);
        TextObjects.Destroy(gone);
        ObjectSlots.ApplyScale(gone, 0, 3f, 0);
        SceneDb.Objects.Free(gone);
        Say($"pieces {SceneDb.PieceLink(_tree, gone)}, by name {ObjectSlots.PartByName(gone, "root")}");
        Say($"the heir {(SceneDb.Objects.Valid(heir) ? "holds" : "IS DEAD")}");
        DbScene.Destroy(default);
        DbCamera.Destroy(DbId.Make(1, 77));
        SceneDb.TouchPart(-1, Dirty.Xform);
        SceneDb.TouchPart(SceneDb.MaxParts, Dirty.Xform);
        SceneDb.TouchPart(SceneDb.Parts.High, Dirty.Xform);
        Both("everything asked of the dead handle");
        Destroy(heir);
        Frame("the head gone");
    }

    private void BadRange()
    {
        int o = _crate.Index, first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
        SceneDb.ObjPartFirst[o] = SceneDb.MaxParts - 1;
        SceneDb.ObjPartCount[o] = 8;
        SceneDb.Touch(_crate, Dirty.Tree);
        Frame("a part run past the end of the table");
        (SceneDb.ObjPartFirst[o], SceneDb.ObjPartCount[o]) = (first, n);
        SceneDb.Touch(_crate, Dirty.Tree);
        Both("the run put right");
    }

    private void Edges()
    {
        DbFeed.ContextLost();
        Both("the device lost: every part staged again");
        nint s = SceneDb.SceneFacade[_world.Index];
        _call.SpawnTile(s, "cxtest_tile", TileBuild.CellPos(6, 6, 0), 0);
        DbId rider = Make("sco_flame");
        _call.Attach(rider, _body, "rhand", 0);
        Frame("the last of the first area");
        DbId old = _world;
        _call.DestroyScene(s);
        Say($"objects {SceneDb.Objects.Live} parts {SceneDb.Parts.Live} tiles {SceneDb.Tiles.Live} lights {SceneDb.Lights.Live}, crate in {Id(SceneDb.ObjScene[_crate.Index])}, world {Id(DbScene.World())}");
        Step("the area destroyed");
        foreach (DbId id in new[] { rider, _crate, _lamp, _tree, _body }) Destroy(id);
        Both("and what stood in it");
        TileBuild.SetTileset(2.5f);
        _world = Scene("sceneArea");
        Say($"the old area's handle {(SceneDb.Scenes.Valid(old) ? "HOLDS" : "is dead")}");
        s = SceneDb.SceneFacade[_world.Index];
        _call.InitGrid(s, 4, 4, 0);
        for (int k = 0; k < 4; k++) _call.SpawnTile(s, k == 2 ? "cxtest_flat" : "cxtest_tile", TileBuild.CellPos(k, 0, k & 1), k);
        _lamp = Put("sco_lamp", _world, new Vector3(12f, 14f, 0f));
        _body = Put("sco_body", _world, new Vector3(16f, 16f, 0f));
        Both("the next area on the same rows");
        DbFeed.ModuleEdge(null);
        _crate = Put("sco_crate", _world, new Vector3(12f, 14f, 0f));
        _tree = Put("sco_tree", _world, new Vector3(30f, 20f, 0f));
        Both("the module changed under it: models and materials read again");
    }

    /// <summary>Each table filled to its last slot, and what the game's own call answers then.</summary>
    private void FullTables()
    {
        List<DbId> Fill(DbTable t) { var all = new List<DbId>(); for (DbId id = t.Alloc(); !id.IsNull; id = t.Alloc()) all.Add(id); return all; }
        void Empty(DbTable t, List<DbId> all) { for (int k = all.Count - 1; k >= 0; k--) t.Free(all[k]); t.TakeDirty(); }

        List<DbId> held = Fill(SceneDb.Scenes);
        Say($"scenes {held.Count} more; one more is {Id(_call.NewScene("sceneFull"))}");
        Empty(SceneDb.Scenes, held);
        held = Fill(SceneDb.Cameras);
        Say($"cameras {held.Count}; one more is {Id(_call.NewCamera("full"))}");
        Empty(SceneDb.Cameras, held);
        Both("no room for a scene or a camera");

        held = Fill(SceneDb.Objects);
        nint s = SceneDb.SceneFacade[_world.Index];
        int tiles = SceneDb.Tiles.Live;
        Say($"objects {held.Count} more; one more is {Id(_call.NewObject("sco_crate"))}, a text {Id(_call.NewText(1))}");
        _call.SpawnTile(s, "cxtest_flat", TileBuild.CellPos(3, 3, 0), 0);
        Say($"a tile {(SceneDb.Tiles.Live == tiles ? "refused" : "PLACED")}, a placeable {Id(_call.SpawnStatic(s, "sco_crate", default, Quaternion.Identity))}");
        Empty(SceneDb.Objects, held);
        Both("no room for an object");

        var runs = new List<(int First, int Count)>();
        for (int n = 1 << 16; n > 0; n >>= 1) while (SceneDb.Parts.AllocRange(n, out int first)) runs.Add((first, n));
        DbId bare = Put("sco_crate", _world, new Vector3(6f, 6f, 0f));
        Say($"parts held {SceneDb.Parts.RangeHeld} in {runs.Count} runs; the crate has {SceneDb.ObjPartCount[bare.Index]} parts");
        foreach ((int first, int n) in runs) SceneDb.Parts.FreeRange(first);
        SceneDb.Parts.TrimRanges();
        Both("no room for a part tree");
        Destroy(bare);

        held = Fill(SceneDb.Lights);
        _call.SpawnTile(s, "cxtest_tile", TileBuild.CellPos(3, 3, 0), 0);
        Say($"lights {held.Count} more; the tile has {TileBuild.NumTileLights(_world, TileBuild.CellPos(3, 3, 0))}");
        Empty(SceneDb.Lights, held);
        held = Fill(SceneDb.Tiles);
        tiles = SceneDb.Tiles.Live;
        _call.SpawnTile(s, "cxtest_flat", TileBuild.CellPos(2, 3, 0), 0);
        Say($"tiles {held.Count} more; one more is {(SceneDb.Tiles.Live == tiles ? "refused" : "PLACED")}");
        Empty(SceneDb.Tiles, held);
        Both("no room for a tile's light or a tile");
    }

    /// <summary>One index through every generation there is: the slot is given up after the last, so the handle its first
    /// tenant had never names another.</summary>
    private void Wrap()
    {
        DbId first = Put("sco_flame", _world, new Vector3(7f, 7f, 0f));
        Frame("a flame");
        Destroy(first);
        DbId now = default;
        int uses = 0;
        do { now = SceneDb.Objects.Alloc(); uses++; if (now.Index == first.Index) SceneDb.Objects.Free(now); }
        while (now.Index == first.Index && uses < 5000);
        Say($"{uses} tenants later the slot reads {Id(now)}, and the first one's handle {(SceneDb.Objects.Valid(first) ? "holds" : "is dead")}, retired {SceneDb.Objects.Retired}");
        SceneDb.Objects.Free(now);
        Both("an index used until its generation came round");
    }
}
