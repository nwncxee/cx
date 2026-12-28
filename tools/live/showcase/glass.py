#!/usr/bin/env python3
"""Make the area of the glass showcase: every configuration of CxTransmission side by side, in rows.

  glass.py WORK      write its models, materials, textures and area into the unpacked module WORK (build-ladder.sh)

ROWS is the table to edit. A row runs east to west in front of a wall of colour bars and is looked at from the north, where
the noon sun lights the wall. The exhibits are placeables whose models stand in for those of stock appearance rows, so the
area needs no 2da of its own; the area's fields are filled in from the installed game's module.
"""
import copy, json, math, struct, subprocess, sys
from pathlib import Path

STOCK_AREA = "innofthelasthope"
AREA = "cxglass"
W, H, FLOOR = 4, 10, [44, 159]       # tcn01's cobbles with nothing on them
# the placeables.2da rows whose models our own stand in for: plain ones, and one the game gives its environment map
SEATS = [(row + i, f"{name}{i + 1:02d}") for row, name, n in
         ((436, "px2_c", 8), (452, "px2_e", 9), (461, "px2_f", 9), (402, "plc_shell", 3), (406, "plc_rock", 5), (411, "plc_fish", 3),
          (427, "px2_b", 1))
         for i in range(n)]
MIRRORED = (444, "px2_d01")


# ---- textures ----------------------------------------------------------------------------------------------------
def tga(path, w, h, pixel):
    """32-bit TGA, bottom row first; pixel(x, y) answers 0..255 r, g, b, a."""
    out = bytearray(struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, w, h, 32, 8))
    for y in range(h):
        for x in range(w):
            r, g, b, a = pixel(x, y)
            out += bytes((b, g, r, a))
    path.write_bytes(out)


CELLS = [(200, 40, 40), (240, 190, 50), (40, 150, 70), (50, 90, 210), (170, 60, 180), (240, 240, 230)]


def lead(x, y):
    """The came between the panes of the leaded window: a grid of 32 texels, every other row shifted."""
    return y % 32 < 4 or (x + (y // 32 % 2) * 16) % 32 < 4


def stained(x, y):
    if lead(x, y):
        return (70, 70, 74, 255)
    row, col = y // 32, (x + (y // 32 % 2) * 16) // 32
    return (*CELLS[(row * 7 + col * 3) % len(CELLS)], 170)


def bars(x, y):
    """The wall behind a row: eight bars over a fine checker, so bending, blur and tint each show."""
    dark = (x // 8 + y // 8) % 2
    if y < 64:
        return (40, 40, 40, 255) if dark else (225, 225, 225, 255)
    c = [(230, 230, 230), (220, 200, 40), (40, 190, 200), (40, 170, 60), (200, 50, 180), (200, 40, 40), (40, 60, 200), (30, 30, 30)][x // 16]
    return (*(tuple(v * 3 // 4 for v in c) if dark else c), 255)


def ripple(x, y):
    nx = 0.35 * math.cos(2 * math.pi * (x / 32 + 0.4 * math.sin(2 * math.pi * y / 64)))
    ny = 0.25 * math.cos(2 * math.pi * y / 32)
    return (int(127.5 + 127.5 * nx), int(127.5 + 127.5 * ny), 230, 255)


TEXTURES = {
    "cxg_clear": (8, 8, lambda x, y: (235, 240, 240, 64)),
    "cxg_blue": (8, 8, lambda x, y: (70, 120, 225, 150)),
    "cxg_red": (8, 8, lambda x, y: (225, 70, 60, 150)),
    "cxg_green": (8, 8, lambda x, y: (70, 200, 90, 150)),
    "cxg_white": (8, 8, lambda x, y: (250, 250, 250, 110)),
    "cxg_stain": (128, 128, stained),
    "cxg_orm": (128, 128, lambda x, y: (255, 110, 255, 255) if lead(x, y) else (255, 20 + 60 * (y // 32), 0, 255)),
    "cxg_ripple": (64, 64, ripple),
    "cxg_bars": (128, 128, bars),
}


# ---- the exhibits ------------------------------------------------------------------------------------------------
def mat(texture, transmission=None, orm=None, normal=None, picture=None, **params):
    return dict(texture=texture, orm=orm, normal=normal, picture=picture,
                params=({} if transmission is None else {"CxTransmission": transmission}) | params)


PANE, SLAB, BALL, STONE = ("box", 1.6, 0.03, 2.4), ("box", 1.4, 0.5, 2.0), ("ball", 0.8), ("stone", 0.8)
GREEN = dict(CxAttenuationColor=(0.15, 0.75, 0.35), CxAttenuationDistance=0.5)

ROWS = [
    ("panes", [
        ("Stock glass, no CxTransmission", PANE, mat("cxg_blue")),
        ("CxTransmission 1, clear", PANE, mat("cxg_clear", 1.0)),
        ("CxTransmission 1, blue", PANE, mat("cxg_blue", 1.0)),
        ("CxTransmission 0.5, blue", PANE, mat("cxg_blue", 0.5)),
        ("Stained, lead from CxOrm", PANE, mat("cxg_stain", 1.0, orm="cxg_orm")),
        ("Stained, stock", PANE, mat("cxg_stain")),
    ]),
    ("frost", [(f"CxRoughness {r}", PANE, mat("cxg_white", 1.0, CxRoughness=r)) for r in (0.0, 0.15, 0.3, 0.5, 0.75, 1.0)]),
    ("index", [(f"CxIor {n}, CxThickness 1", BALL, mat("cxg_clear", 1.0, CxRoughness=0.0, CxIor=n, CxThickness=1.0))
               for n in (1.0, 1.33, 1.5, 1.8, 2.4)]),
    ("depth", [(f"CxThickness {t}, green", SLAB, mat("cxg_white", 1.0, CxRoughness=0.0, CxThickness=t, **GREEN)) for t in (0.1, 0.4, 1.0, 2.0)]
              + [("CxThickness 0.4, frosted green", SLAB, mat("cxg_white", 1.0, CxRoughness=0.4, CxThickness=0.4, **GREEN))]),
    ("mixed", [
        ("Rippled, bends", PANE, mat("cxg_clear", 1.0, normal="cxg_ripple", CxRoughness=0.0, CxThickness=0.2)),
        ("Rippled, flat", PANE, mat("cxg_clear", 1.0, normal="cxg_ripple", CxRoughness=0.0)),
        ("Half faded part", PANE, mat("cxg_red", 1.0) | dict(alpha=0.5)),
        ("CxIor 2.4, flat", PANE, mat("cxg_clear", 1.0, CxRoughness=0.0, CxIor=2.4)),
        ("On a row with an environment map", PANE, mat("cxg_clear", 1.0) | dict(mirrored=True)),
    ]),
    # one behind another, down the line of sight
    ("stack", [(f"Behind {k}", PANE, mat(t, 1.0, CxRoughness=0.0)) for k, t in enumerate(("cxg_red", "cxg_green", "cxg_blue", "cxg_clear"))]),
    ("kinds", [
        ("CxPaneMask, lead by its alpha", PANE, mat("cxg_stain", 1.0, CxPaneMask=(1, 0.95, 0.75))),
        ("CxDiffuseTransmission 0.8", PANE, mat("cxg_stain", 0.2, CxPaneMask=(1, 0.95, 0.75), CxDiffuseTransmission=0.8)),
        ("CxBacking 3, a glowing room", PANE, mat("cxg_stain", 1.0, CxPaneMask=(1, 0.95, 0.75), CxBacking=3, CxBackingGlow=(3, 1.6, 0.6))),
        ("CxSolid 1", BALL, mat("cxg_white", 1.0, CxRoughness=0.0, CxSolid=1)),
        ("CxSolid 2, CxDispersion 0.36", STONE, mat("cxg_white", 1.0, CxRoughness=0.0, CxIor=2.4, CxSolid=2, CxDispersion=0.36)),
        ("A row of cx_materials.2da", PANE, mat("cxg_blue", 1.0) | dict(by_table=True)),
        ("texture13, blue here and red in stock", PANE, mat("cxg_red", 1.0, picture="cxg_blue")),
    ]),
]
WALL = "Wall"
STEP, FIRST_Y, MID_X, BEHIND = 13.0, 9.0, W * 5.0, 3.0


# ---- models ------------------------------------------------------------------------------------------------------
def box(w, d, h):
    x, y = w / 2, d / 2
    v, t, f = [], [], []
    for a, b, c, e in [((-x, -y), (x, -y), 0, h), ((x, -y), (x, y), 0, h), ((x, y), (-x, y), 0, h), ((-x, y), (-x, -y), 0, h)]:
        i = len(v)
        v += [(*a, c), (*b, c), (*b, e), (*a, e)]
        t += [(0, 0), (1, 0), (1, 1), (0, 1)]
        f += [(i, i + 1, i + 2), (i, i + 2, i + 3)]
    for z, wind in ((h, 1), (0, -1)):
        i = len(v)
        v += [(-x, -y, z), (x, -y, z), (x, y, z), (-x, y, z)][::wind]
        t += [(0, 0), (1, 0), (1, 1), (0, 1)]
        f += [(i, i + 1, i + 2), (i, i + 2, i + 3)]
    return v, t, [(*q, k // 2 + 1) for k, q in enumerate(f)]


def ball(r, n=24, m=16):
    v = [(r * math.sin(math.pi * j / m) * math.cos(2 * math.pi * i / n), r * math.sin(math.pi * j / m) * math.sin(2 * math.pi * i / n),
          r + 0.4 - r * math.cos(math.pi * j / m)) for j in range(m + 1) for i in range(n + 1)]
    t = [(i / n, j / m) for j in range(m + 1) for i in range(n + 1)]
    f = []
    for j in range(m):
        for i in range(n):
            a, b = j * (n + 1) + i, (j + 1) * (n + 1) + i
            f += ([(a, a + 1, b + 1, 1)] if j else []) + ([(a, b + 1, b, 1)] if j < m - 1 else [])
    return v, t, f


def stone(r):
    """A ball of few faces, each flat."""
    v, t, f = ball(r, 8, 5)
    corners = [i for q in f for i in q[:3]]
    return [v[i] for i in corners], [t[i] for i in corners], [(3 * k, 3 * k + 1, 3 * k + 2, k + 1) for k in range(len(f))]


def mdl(name, shape, material, texture, alpha=1.0):
    v, t, f = {"box": box, "ball": ball, "stone": stone}[shape[0]](*shape[1:])
    lines = [f"newmodel {name}", f"setsupermodel {name} NULL", "classification character", "setanimationscale 1",
             f"beginmodelgeom {name}", f"node dummy {name}", "  parent NULL", "endnode", "node trimesh glass", f"  parent {name}",
             "  ambient 1 1 1", "  diffuse 1 1 1", "  specular 0 0 0", "  shininess 1", f"  alpha {alpha}", "  render 1", "  shadow 1",
             f"  bitmap {texture}"] + ([f"  materialname {material}"] if material else [])
    lines += [f"  verts {len(v)}"] + ["    %.4f %.4f %.4f" % p for p in v]
    lines += [f"  tverts {len(t)}"] + ["    %.4f %.4f 0" % p for p in t]
    lines += [f"  faces {len(f)}"] + [f"    {a} {b} {c} {s} {a} {b} {c} 1" for a, b, c, s in f]
    return "\n".join(lines + ["endnode", f"endmodelgeom {name}", f"donemodel {name}", ""])


def mtr(m):
    say = lambda v: " ".join(str(x) for x in v) if isinstance(v, tuple) else str(v)
    lines = (["renderhint NormalAndSpecMapped", f"texture1 {m['normal']}"] if m["normal"] else []) + [f"texture0 {m['texture']}", "transparency 1"]
    lines += [f"texture11 {m['orm']}", "parameter int CxOrm 1"] if m["orm"] else []
    lines += [f"texture13 {m['picture']}"] if m["picture"] else []
    return "\n".join(lines + [f"parameter float {k} {say(v)}" for k, v in m["params"].items()] + [""])


# ---- the area ----------------------------------------------------------------------------------------------------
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


def area(work, things):
    are, git, gic = (gff(work / f"{STOCK_AREA}.{e}") for e in ("are", "git", "gic"))
    one, plc = are["Tile_List"]["value"][0], copy.deepcopy(git["Placeable List"]["value"][0])
    tiles = []
    for i in range(W * H):
        t = copy.deepcopy(one)
        fill(t, **{k: 0 for k in t if k != "__struct_id"})
        fill(t, Tile_ID=FLOOR[i * 7 % len(FLOOR)])
        tiles.append(t)
    fill(are, Tile_List=tiles, Width=W, Height=H, Tileset="tcn01", ResRef=AREA, Name={"0": "Glass"}, Tag=AREA, OnEnter="", OnExit="",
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
    for row, tag, label, x, y in things:
        p = copy.deepcopy(plc)
        fill(p, Appearance=row, Tag=tag, TemplateResRef="", X=x, Y=y, Z=0.0, Bearing=0.0, Static=0, Plot=1, Useable=int(label != WALL), HasInventory=0,
             LocName={"0": label}, Description={"0": label})
        git["Placeable List"]["value"].append(p)
    for doc, e in ((are, "are"), (git, "git"), (gic, "gic")):
        put(doc, work / f"{AREA}.{e}")


def main(work):
    for name, (w, h, pixel) in TEXTURES.items():
        tga(work / f"{name}.tga", w, h, pixel)
    seats, things, table = iter(SEATS), [], []

    def seat(shape, material, texture, tag, label, x, y, alpha=1.0, mirrored=False):
        row, resref = MIRRORED if mirrored else next(seats)
        (work / f"{resref}.mdl").write_text(mdl(resref, shape, material, texture, alpha))
        things.append((row, tag, label, x, y))
        return row, resref

    wall = None
    for r, (name, exhibits) in enumerate(ROWS):
        y, n = FIRST_Y + r * STEP, len(exhibits)
        for k, (label, shape, m) in enumerate(exhibits):
            material = f"cxg_{name}{k}"
            (work / f"{material}.mtr").write_text(mtr(m))
            x, dy = (MID_X, (n - 1 - k) * 0.9) if name == "stack" else (MID_X - (k - (n - 1) / 2) * 2.2, 0.0)
            by_table = "by_table" in m
            _, model = seat(shape, None if by_table else material, m["texture"], f"{name}{k}", label, x, y + dy, m.get("alpha", 1.0), "mirrored" in m)
            if by_table:
                table.append((model, "****", "****", material))
        if wall is None:
            wall, _ = seat(("box", 16.0, 0.2, 4.0), None, "cxg_bars", f"wall{r}", WALL, MID_X, y - BEHIND)
        else:
            things.append((wall, f"wall{r}", WALL, MID_X, y - BEHIND))
    rows = "".join(f"{i} {' '.join(r)}\n" for i, r in enumerate(table))
    (work / "cx_materials.2da").write_text("2DA V2.0\n\nModel Part Texture Material\n" + rows)
    area(work, things)


main(Path(sys.argv[1]))
