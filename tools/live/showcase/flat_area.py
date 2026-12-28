"""A flat cobbled area for a showcase's module, its fields filled in from the installed game's module."""
import copy, json, subprocess

STOCK_AREA = "innofthelasthope"
FLOOR = [44, 159]       # tcn01's cobbles with nothing on them


def gff(path):
    return json.loads(subprocess.run(["nwn_gff", "-i", path, "-k", "json"], check=True, capture_output=True, text=True).stdout)


def put(doc, path):
    j = path.with_name(path.name + ".json")
    j.write_text(json.dumps(doc))
    subprocess.run(["nwn_gff", "-i", j, "-l", "json", "-o", path, "-k", "gff"], check=True)
    j.unlink()


def fill(d, **values):
    for k, v in values.items():
        d[k]["value"] = v


def area(work, name, label, w, h, things):
    """things: (placeables.2da row, tag, label, x, y, useable)"""
    are, git, gic = (gff(work / f"{STOCK_AREA}.{e}") for e in ("are", "git", "gic"))
    one, plc = are["Tile_List"]["value"][0], copy.deepcopy(git["Placeable List"]["value"][0])
    tiles = []
    for i in range(w * h):
        t = copy.deepcopy(one)
        fill(t, **{k: 0 for k in t if k != "__struct_id"})
        fill(t, Tile_ID=FLOOR[i * 7 % len(FLOOR)])
        tiles.append(t)
    fill(are, Tile_List=tiles, Width=w, Height=h, Tileset="tcn01", ResRef=name, Name={"0": label}, Tag=name, OnEnter="", OnExit="",
         OnHeartbeat="", OnUserDefined="", Flags=0, IsNight=0, DayNightCycle=1, ChanceRain=0, ChanceSnow=0, ChanceLightning=0, SkyBox=1,
         WindPower=0, SunFogAmount=0, MoonFogAmount=0, SunAmbientColor=0x646464, SunDiffuseColor=0xC8DCE6, MoonAmbientColor=0x302820,
         MoonDiffuseColor=0x604838, SunShadows=1, MoonShadows=1, FogClipDist=120.0)
    for d in (git, gic):
        for v in d.values():
            if isinstance(v, dict) and v.get("type") == "list":
                v["value"] = []
    for k in ("MusicDay", "MusicNight", "MusicBattle", "AmbientSndDay", "AmbientSndNight"):
        git["AreaProperties"]["value"][k]["value"] = 0
    for k, v in plc.items():
        if k.startswith("On"):
            v["value"] = ""
    for row, tag, says, x, y, useable in things:
        p = copy.deepcopy(plc)
        fill(p, Appearance=row, Tag=tag, TemplateResRef="", X=x, Y=y, Z=0.0, Bearing=0.0, Static=0, Plot=1, Useable=int(useable), HasInventory=0,
             LocName={"0": says}, Description={"0": says})
        git["Placeable List"]["value"].append(p)
    for doc, e in ((are, "are"), (git, "git"), (gic, "gic")):
        put(doc, work / f"{name}.{e}")
