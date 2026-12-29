#!/usr/bin/env python3
"""Make the skyopen showcase: a flat area under a sky dome that is a wall alone, open at the top and ended below the horizon.

  skyopen.py WORK      write its models and area into the unpacked module WORK (build-ladder.sh)

Servers replace the stock skyboxes with domes like this one. It stands in for all four hours of Grass_Clear, so the area needs no
2da of its own.
"""
import math
import sys
from pathlib import Path

from flat_area import area

MODELS = ["sky_001", "skyda_001", "skyd_001", "skyn_001"]
SIDES, RADIUS, FOOT, RIM = 16, 500.0, -75.0, 380.0     # metres; the rim stands 37 degrees up


def model(name):
    """The wall, its faces turned inward, with stock's own sky texture on it."""
    ring = [(RADIUS * math.cos(2 * math.pi * i / SIDES), RADIUS * math.sin(2 * math.pi * i / SIDES), i / 4) for i in range(SIDES + 1)]
    verts = [f"    {x:.3f} {y:.3f} {z}" for z in (FOOT, RIM) for x, y, _ in ring]
    tverts = [f"    {u} {v} 0" for v in (0, 1) for _, _, u in ring]
    up = SIDES + 1
    tris = [t for i in range(SIDES) for t in ((i + 1, i, i + up), (i + 1, i + up, i + 1 + up))]
    faces = [f"    {a} {b} {c} 1 {a} {b} {c} 1" for a, b, c in tris]
    return "\n".join([f"newmodel {name}", f"setsupermodel {name} NULL", "classification effect", "setanimationscale 1", f"beginmodelgeom {name}",
                      f"node dummy {name}", "  parent NULL", "endnode", "node trimesh wall", f"  parent {name}", "  ambient 1 1 1", "  diffuse 1 1 1",
                      "  specular 0 0 0", "  shininess 11", "  bitmap sky_001", f"  verts {len(verts)}", *verts, f"  tverts {len(tverts)}", *tverts,
                      f"  faces {len(faces)}", *faces, "endnode", f"endmodelgeom {name}", f"donemodel {name}", ""])


def main(work):
    for name in MODELS:
        (work / f"{name}.mdl").write_text(model(name))
    area(work, "cxskyopen", "Open sky", 4, 4, [])


main(Path(sys.argv[1]))
