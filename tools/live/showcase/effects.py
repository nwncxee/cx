#!/usr/bin/env python3
"""Make the effects showcase: emitters whose materials say CxEffect, in a row on flat cobbles, and stock ones beside them.

  effects.py WORK      write its models, materials and area into the unpacked module WORK (build-ladder.sh)

EXHIBITS is the row, from left to right: what to edit to see another look. Its models stand in for those of stock placeables, so
the area needs no 2da of its own.
"""
import sys
from pathlib import Path

from flat_area import area

CRATE = 3       # rows of the game's placeables.2da
SEATS = [(436 + i, f"px2_c{i + 1:02d}") for i in range(8)]

FIRE = dict(texture="fxpa_flame00", blend="Lighten", xgrid=4, ygrid=4, frameEnd=15, fps=16, sizeStart=1.1, sizeEnd=0.5, birthrate=14, lifeExp=1.1,
            spread=0.35, velocity=1.3, randvel=0.5)
GAS = dict(texture="fxpa_smoke01", xgrid=4, ygrid=4, frameEnd=15, fps=8, spread=0.3, velocity=1.0, randvel=0.4)

# the label, the emitter over what EMITTER gives it, and the lines its material adds to its texture, None for a stock emitter
EXHIBITS = [
    ("A ball of gas that bursts", GAS | dict(blend="Lighten", sizeStart=2.4, sizeEnd=3.2, birthrate=1, lifeExp=1.3, spread=0, velocity=0, randvel=0),
     dict(Volume=(14, 2.6, 0.25, 7), Glow=7, Heat=(3300, 2500), Soot=(0.13, 0.12, 0.1), Erode=1, Haze=0.2)),
    ("Gas that burns", GAS | dict(blend="Lighten", sizeStart=0.8, sizeEnd=1.5, birthrate=5, lifeExp=1.4),
     dict(Volume=(9, 1.8, 0.2), Glow=5, Heat=(2900, 2000), Soot=(0.1, 0.09, 0.08), Erode=1)),
    ("Smoke", GAS | dict(sizeStart=0.6, sizeEnd=2, birthrate=3, lifeExp=3.2, alphaStart=0.9, alphaEnd=0), dict(Volume=(4, 2, 0.2), Soot=(0.3, 0.29, 0.28), Erode=1)),
    ("Flames, everything on", FIRE, dict(Glow=5, Heat=(2600, 1100), Cover=0.5, Erode=(0.8, 3, 0.8, 0.3), Churn=(0.05, 3, 1.2), Haze=0.12, Soft=1.5)),
    ("Flames, CxEffect alone", FIRE, {}),
    ("Flames, stock", FIRE, None),
]
STEP, ROW_Y = 3.0, 24.0

EMITTER = dict(update="Fountain", render="Normal", blend="Normal", spawntype=0, twosidedtex=1, xgrid=1, ygrid=1, p2p_sel=1, alphaStart=1, alphaEnd=1,
               colorStart="1 1 1", colorEnd="1 1 1", frameStart=0, frameEnd=0, fps=0, mass=0, particleRot=0.2, blurlength=10, xsize=0, ysize=0)


def model(name, emitter, texture):
    lines = [f"newmodel {name}", f"setsupermodel {name} NULL", "classification character", "setanimationscale 1", f"beginmodelgeom {name}",
             f"node dummy {name}", "  parent NULL", "endnode", "node emitter effect", f"  parent {name}", "  position 0 0 1.1"]
    lines += [f"  {k} {v}" for k, v in (EMITTER | emitter | dict(texture=texture)).items()]
    return "\n".join(lines + ["endnode", f"endmodelgeom {name}", f"donemodel {name}", ""])


def material(texture, params):
    say = lambda v: " ".join(str(x) for x in (v if isinstance(v, tuple) else (v,)))
    return "\n".join([f"texture0 {texture}", "parameter int CxEffect 1"] + [f"parameter float CxEffect{k} {say(v)}" for k, v in params.items()] + [""])


def main(work):
    things = []
    for i, ((label, emitter, params), (row, resref)) in enumerate(zip(EXHIBITS, SEATS)):
        texture = emitter["texture"]
        if params is not None:
            (work / f"cxe_show{i}.mtr").write_text(material(texture, params))
            texture = f"cxe_show{i}"
        (work / f"{resref}.mdl").write_text(model(resref, emitter, texture))
        x = 20.0 + (i - (len(EXHIBITS) - 1) / 2) * STEP
        things.append((row, f"effect{i}", label, x, ROW_Y, True))
        if label == "Smoke":
            # what is behind a ball of gas is hidden, a stock flame too, which adds itself to the picture
            things.append((SEATS[len(EXHIBITS) - 1][0], "behind", "Behind the smoke, stock", x, ROW_Y + 2.6, True))
        things.append((CRATE, f"crate{i}", "Crate", x + 0.5, ROW_Y + 0.5, False))
    area(work, "cxeffects", "Effects", 4, 4, things)


main(Path(sys.argv[1]))
