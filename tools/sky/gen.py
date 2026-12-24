#!/usr/bin/env python3
"""The sky engine's schema generator: tools/sky/schema.tsv -> the CxSky uniform block's GLSL accessors and
the Rust field table, so the block's layout has one source and cannot drift between the shaders and the engine; and
the check of CX's looks, tools/sky/cx_skylooks.2da (named profiles every client holds without a server sending them),
read by the same rules the client reads it by.

    python3 tools/sky/gen.py           # write managed/Alloy/Shaders/cx_se_block.glsl,
                                       #   rust/cx_core/src/alloy/sky/schema_gen.rs,
                                       #   wiki/docs/server/sky-engine-fields.md (the server owners' field reference),
                                       #   tools/sky/cx_skylooks.outcome (what the looks' file reads as) and
                                       #   wiki/docs/server/sky-engine-looks.md (CX's looks' page) and
                                       #   rust/cx_core/src/alloy/sky/photo_ui_gen.rs (photo mode's Sky tab rows)
    python3 tools/sky/gen.py --check   # write nothing; exit 1 when any file differs from what this would write,
                                       #   a row or column of tools/sky/cx_skylooks.2da is refused, or
                                       #   tools/sky/looks_cases.2da reads otherwise than looks_cases.outcome says

The block is one std140 array, vec4 cxSkyV[N]. A float, vec2, vec3 or vec4 takes the first run of free lanes inside
one vec4 that fits it (so it never straddles one); a float[K] array starts on a fresh vec4 and packs 4 to a vec4.
Each field keeps its shader name: a scalar or vector is a macro over its lanes, an array a function NAME(i).
"""
import math
import os
import re
import difflib
import struct
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
SCHEMA = os.path.join(ROOT, "tools", "sky", "schema.tsv")
GLSL = os.path.join(ROOT, "managed", "Alloy", "Shaders", "cx_se_block.glsl")
RUST = os.path.join(ROOT, "rust", "cx_core", "src", "alloy", "sky", "schema_gen.rs")
DOC = os.path.join(ROOT, "wiki", "docs", "server", "sky-engine-fields.md")
LOOKS = os.path.join(ROOT, "tools", "sky", "cx_skylooks.2da")
LOOKS_OUTCOME = os.path.join(ROOT, "tools", "sky", "cx_skylooks.outcome")
LOOK_CASES = os.path.join(ROOT, "tools", "sky", "looks_cases.2da")
LOOK_CASES_OUTCOME = os.path.join(ROOT, "tools", "sky", "looks_cases.outcome")
LOOKS_DOC = os.path.join(ROOT, "wiki", "docs", "server", "sky-engine-looks.md")
PHOTO_UI = os.path.join(ROOT, "rust", "cx_core", "src", "alloy", "sky", "photo_ui_gen.rs")
# Hand-written places that size the block: C# allocates and uploads BlockFloats, and the shader-overrides doc
# names the block's length. Nothing generates them, so --check holds them to the schema instead.
HOST_CS = os.path.join(ROOT, "managed", "Alloy", "Pass", "SkyEngine.cs")
HOST_DOC = os.path.join(ROOT, "docs", "shader-overrides.md")

COLUMNS = ["name", "type", "group", "default", "range", "blend", "description"]
GROUPS = ["state", "global", "atmosphere", "clouds", "veins", "sun", "moon", "tears", "stars", "horizon", "motes", "nebula",
          "nebulae", "aurora", "suns", "moons", "planets", "eclipse", "optics", "fogbank", "shafts", "lightning", "strays"]
# Groups of several features, each with an amount of its own: the field the others are named after (SUN2, SUN2_SIZE).
SEVERAL = ("nebulae", "suns", "moons", "planets", "strays")
BLENDS = ["lerp", "colour", "pick", "bearing"]
NAME = re.compile(r"^[A-Z][A-Z0-9_]*$")
TYPE = re.compile(r"^(float|vec[234])$|^float\[([1-9][0-9]*)\]$")
LANES = "xyzw"
BT = chr(96)
# A look's id: a profile id (the engine's valid_id, MAX_PROFILE_ID).
LOOK_ID = re.compile(r"[a-z0-9_]{1,32}")
# The most looks a set holds (default included), and the longest description: /sky looks prints them all in chat.
MAX_LOOKS = 24
MAX_LOOK_DESC = 200


class SchemaError(Exception):
    pass


def number(text, where):
    try:
        v = float(text)
    except ValueError:
        raise SchemaError(f"{where}: '{text}' is not a number")
    if v != v or v in (float("inf"), float("-inf")):
        raise SchemaError(f"{where}: '{text}' is not finite")
    return v


def read_schema(path):
    """The schema's rows, validated, in file order."""
    rows, seen, header = [], set(), None
    with open(path, encoding="utf-8") as f:
        for ln, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if header is None:
                if cols != COLUMNS:
                    raise SchemaError(f"{path}:{ln}: header must be {' '.join(COLUMNS)}")
                header = cols
                continue
            where = f"{path}:{ln}"
            if len(cols) != len(COLUMNS):
                raise SchemaError(f"{where}: {len(cols)} columns, want {len(COLUMNS)}")
            name, typ, group, default, rng, blend, desc = cols
            if not NAME.match(name):
                raise SchemaError(f"{where}: name '{name}' is not UPPER_SNAKE")
            if name in seen:
                raise SchemaError(f"{where}: {name} twice")
            seen.add(name)
            m = TYPE.match(typ)
            if not m:
                raise SchemaError(f"{where}: type '{typ}' is not float, vec2..4 or float[N]")
            array = m.group(2) is not None
            width = int(m.group(2)) if array else (1 if typ == "float" else int(typ[3]))
            if group not in GROUPS:
                raise SchemaError(f"{where}: group '{group}' is not one of {', '.join(GROUPS)}")
            if blend not in BLENDS:
                raise SchemaError(f"{where}: blend '{blend}' is not one of {', '.join(BLENDS)}")
            if array and blend != "pick":
                raise SchemaError(f"{where}: an array switches whole, so its blend is pick")
            vals = [number(t.strip(), where) for t in default.split(",")]
            if len(vals) == 1:
                vals = vals * width
            if len(vals) != width:
                raise SchemaError(f"{where}: {len(vals)} default numbers for a {typ}")
            if rng == "-":
                lo = hi = None
                tapered = False
            else:
                r = re.match(r"^(-?[0-9.]+)\.\.(-?[0-9.]+)(\^2)?$", rng)
                if not r:
                    raise SchemaError(f"{where}: range '{rng}' is not lo..hi, lo..hi^2 or -")
                lo, hi = number(r.group(1), where), number(r.group(2), where)
                tapered = r.group(3) is not None
                if lo > hi:
                    raise SchemaError(f"{where}: range {rng} is empty")
                if any(v < lo or v > hi for v in vals):
                    raise SchemaError(f"{where}: default {default} is outside {rng}")
            if not desc.strip():
                raise SchemaError(f"{where}: {name} has no description")
            if group != "state" and lo is None:
                raise SchemaError(f"{where}: {name} has no range: photo mode's Sky tab draws every field a look sets "
                                  "as a slider, and a slider needs its two ends")
            rows.append({"name": name, "type": typ, "array": array, "width": width, "defaults": vals,
                         "lo": lo, "hi": hi, "tapered": tapered, "blend": blend, "group": group, "desc": desc.strip()})
    if header is None or not rows:
        raise SchemaError(f"{path}: no rows")
    return rows


def pack(rows):
    """Gives each row its first float (offset), in row order; returns the vec4 count."""
    used = []  # per vec4, which of its 4 lanes are taken
    for r in rows:
        if r["array"]:
            base = len(used)
            used.extend([[False] * 4 for _ in range((r["width"] + 3) // 4)])
            for i in range(r["width"]):
                used[base + i // 4][i % 4] = True
            r["offset"] = base * 4
            continue
        w, placed = r["width"], False
        for v, lanes in enumerate(used):
            for lane in range(0, 5 - w):
                if not any(lanes[lane:lane + w]):
                    for k in range(lane, lane + w):
                        lanes[k] = True
                    r["offset"], placed = v * 4 + lane, True
                    break
            if placed:
                break
        if not placed:
            used.append([k < w for k in range(4)])
            r["offset"] = (len(used) - 1) * 4
    return len(used)


def fnum(v):
    """An f32 literal Rust reads: the shortest text that rounds to the same f32, always with a point or exponent."""
    want = struct.unpack("<f", struct.pack("<f", v))[0]
    for p in range(1, 10):
        s = f"{want:.{p}g}"
        if struct.unpack("<f", struct.pack("<f", float(s)))[0] == want:
            break
    if "e" in s:
        m, e = s.split("e")
        s = (m if "." in m else m + ".0") + "e" + str(int(e))
    elif "." not in s:
        s += ".0"
    return s


# Photo mode's Sky tab: a section per group, the engine's own group never shown and the global group last (the panel
# folds it behind Advanced). A feature's amount (the field named after its group) leads its section.
UI_ORDER = [g for g in GROUPS if g not in ("state", "global")] + ["global"]
UI_COLOUR = re.compile(r"(_COL[0-9]*|_TINT)$")


def amount_of(r, rows):
    """In a group of several features, the row whose amount fades `r`: the one `r` is named after, or itself. None for a
    row the whole group shares, and in every other group."""
    if r["group"] not in SEVERAL:
        return None
    mine = [a for a in rows if a["group"] == r["group"] and a["width"] == 1]
    if any(b["name"].startswith(r["name"] + "_") for b in rows if b["group"] == r["group"]):
        return r
    return next((a for a in mine if r["name"].startswith(a["name"] + "_")), None)


def ui_kind(r, rows):
    if r["array"]:
        return "Array"
    if r["width"] == 1:
        return "Amount" if r["name"] == r["group"].upper() or amount_of(r, rows) is r else "Number"
    if r["width"] == 3 and (r["blend"] == "colour" or UI_COLOUR.search(r["name"])):
        return "Colour"
    return "Vector"


def ui_rows(rows):
    """(index into the schema, row) for every field the panel shows, in the panel's order."""
    out = []
    for g in UI_ORDER:
        mine = [(i, r) for i, r in enumerate(rows) if r["group"] == g]
        out += mine if g in SEVERAL else sorted(mine, key=lambda ir: 0 if ui_kind(ir[1], rows) == "Amount" else 1)
    return out


def rust_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def photo_ui(rows):
    shown = ui_rows(rows)
    out = [
        "//! Generated by tools/sky/gen.py from tools/sky/schema.tsv: edit those, never this file.",
        "//! Photo mode's Sky tab: one row per field a look sets (the engine's own state is never shown), a section per",
        "//! group with the global group last, each feature's amount before the rest of it. The range, defaults and width are the",
        f"//! field's own: {BT}FIELDS[field]{BT}.",
        "",
        "use super::Group;",
        "use super::photo::{UiField, UiKind};",
        "",
        "/// Every row of the Sky tab, in the order it draws them.",
        f"pub static UI: [UiField; {len(shown)}] = [",
    ]
    for i, r in shown:
        out.append(f"    UiField {{ field: {i}, name: \"{r['name']}\", group: Group::{r['group'].capitalize()}, "
                   f"kind: UiKind::{ui_kind(r, rows)}, desc: {rust_str(r['desc'])} }},")
    tapered = [str(i) for i, r in shown if r["tapered"]]
    out += ["];", "", "/// The fields (indices into `FIELDS`) whose slider spreads the low end of its range: the schema's `lo..hi^2`.",
            f"pub static TAPERED: [usize; {len(tapered)}] = [{', '.join(tapered)}];", ""]
    return "\n".join(out)


def glsl(rows, vec4s):
    out = [
        "// Generated by tools/sky/gen.py from tools/sky/schema.tsv: edit those, never this file.",
        "// The sky engine's uniform block (CxSky): every value the sky engine's shaders read, the blended profile and the",
        "// state the engine resolves each frame, packed as one flat std140 vec4 array so the layout cannot drift. Each",
        "// field keeps its shader name: a scalar or vector reads as a macro, a float[N] array as NAME(i). The stage",
        "// defines CX_SKY_BINDING, the block's binding point, before including this file; fragment and compute alike.",
        "",
        "#ifndef CX_SKY_BLOCK",
        "#define CX_SKY_BLOCK",
        "",
        "#ifndef CX_SKY_BINDING",
        '#error "cx_se_block: define CX_SKY_BINDING (the CxSky binding point) before including it"',
        "#endif",
        "",
        f"#define CX_SKY_VEC4S {vec4s}",
        "// Declared through a macro: the dome is hosted as a native sky stage, and the content translator that hosting",
        "// runs rewrites every uniform declaration in a stage's own text into a material lane (a block it cannot map",
        "// is dropped, leaving its closing brace). A preprocessor line passes through it as written.",
        "#define CX_SKY_DECL layout(std140, binding = CX_SKY_BINDING) uniform CxSky { vec4 cxSkyV[CX_SKY_VEC4S]; }",
        "CX_SKY_DECL;",
    ]
    group = None
    for r in rows:
        if r["group"] != group:
            group = r["group"]
            out += ["", f"// {group}"]
        v, lane = divmod(r["offset"], 4)
        if r["array"]:
            out.append(f"float {r['name']}(int i) {{ return cxSkyV[{v} + (i >> 2)][i & 3]; }}")
        elif r["width"] == 4:
            out.append(f"#define {r['name']} (cxSkyV[{v}])")
        else:
            out.append(f"#define {r['name']} (cxSkyV[{v}].{LANES[lane:lane + r['width']]})")
    out += ["", "#endif", ""]
    return "\n".join(out)


def rust(rows, vec4s):
    out = [
        "//! Generated by tools/sky/gen.py from tools/sky/schema.tsv: edit those, never this file.",
        "//! The CxSky block's field table: each field's first float, width, defaults, range, blend and group, in",
        "//! schema order, and each field's offset by name.",
        "",
        "use super::{Blend, Field, Group};",
        "",
        f"/// The block's vec4 count (GLSL {BT}CX_SKY_VEC4S{BT}).",
        f"pub const SKY_VEC4S: usize = {vec4s};",
        "/// The block's float count: what one pack writes.",
        "pub const SKY_FLOATS: usize = SKY_VEC4S * 4;",
        "",
        "/// Every field of the block, in schema order.",
        f"pub static FIELDS: [Field; {len(rows)}] = [",
    ]
    for r in rows:
        amt = amount_of(r, rows)
        amt = "None" if amt is None else f"Some({amt['offset']})"
        rng = "None" if r["lo"] is None else f"Some(({fnum(r['lo'])}, {fnum(r['hi'])}))"
        d = ", ".join(fnum(x) for x in r["defaults"])
        out.append(f"    Field {{ name: \"{r['name']}\", offset: {r['offset']}, width: {r['width']}, "
                   f"array: {'true' if r['array'] else 'false'}, defaults: &[{d}], range: {rng}, "
                   f"blend: Blend::{r['blend'].capitalize()}, group: Group::{r['group'].capitalize()}, amount: {amt} }},")
    out += ["];", "", "/// Each field's first float in the block.", "pub mod off {"]
    for r in rows:
        out.append(f"    pub const {r['name']}: usize = {r['offset']};")
    out += ["}", ""]
    return "\n".join(out)


GROUP_DOC = {
    "global": "Blended by the blend weight between the two drawn profiles.",
    "atmosphere": "Blended by the blend weight between the two drawn profiles.",
    "clouds": "Blended by the clouds layer's weight.",
    "sun": "Blended by the sun layer's weight.",
    "moon": "Blended by the moon layer's weight.",
    "stars": "Blended by the stars layer's weight.",
    "horizon": "Blended by the horizon layer's weight.",
    "veins": ("Veins of light inside the clouds (magma, lightning, necrotic fire), a feature of their own: VEINS is 0 and "
              "they cost nothing until a profile sets it. They show only where there is cloud, and their light reaches "
              "the air and the fog under the deck. Blended by the blend weight between the two drawn profiles."),
    "tears": ("The Tears of Selune, the shards that trail the moon, a feature of their own: TEARS is 1, so they show "
              "wherever Selune shows (a phase, MOONDISC) by night, and a look that wants none sets it to 0. sky.tears "
              "turns them off for a scene or picks another scatter. Blended by the blend weight between the two drawn "
              "profiles."),
    "motes": ("Motes drifting in the air in front of the sky (embers, ash, sand, spores), a feature of their own: MOTES "
              "is 0 and they cost nothing until a profile sets it. Blended by the blend weight between the two drawn "
              "profiles."),
    "nebula": ("Luminous gas behind the stars (a nebula, the Milky Way), a feature of its own: NEBULA is 0 and it costs "
               "nothing until a profile sets it. It is fixed among the stars and turns with them, and the clouds, the "
               "sun and Selune hide it. Blended by the blend weight between the two drawn profiles."),
    "nebulae": ("The two great nebulae of Realmspace and the hairstar, a comet with its tail, each a feature of its own: "
                "GALLEON, COLORSPRAY and HAIRSTAR are 0 and cost nothing until a profile sets one. They stand among the stars, behind the planets, the clouds, the sun "
                "and Selune. Blended by the blend weight between the two drawn profiles."),
    "suns": ("More suns, each a feature of its own: SUN2, SUN3 and SUN4 are 0 and cost nothing until a profile sets one. "
             "Each lights the air and the clouds. Blended by the blend weight between the two drawn profiles."),
    "moons": ("More Selunes, each a feature of its own: MOON2, MOON3 and MOON4 are 0 and cost nothing until a profile sets "
              "one. Blended by the blend weight between the two drawn profiles."),
    "planets": ("The planets of Realmspace, each a feature of its own: every one is 0 and costs nothing until a profile "
                "sets it. They stand in front of the stars and the nebulae and behind Selune and the clouds. Blended by "
                "the blend weight between the two drawn profiles."),
    "strays": ("Stars that keep no fixed place, a feature of their own: STRAYS is 0 and they cost nothing until a profile "
               "sets it. Each creeps about the place it belongs, by the sky's clock and so alike for everyone, and may "
               "gather a dark round itself that takes the light of the stars behind it. Blended by the blend weight "
               "between the two drawn profiles."),
    "aurora": ("Curtains of light in the upper air (an aurora), a feature of their own: AURORA is 0 and they cost "
               "nothing until a profile sets it. They stand in the world, in front of the stars and behind the clouds, "
               "and their light reaches the air and the fog low in the sky. Blended by the blend weight between the two "
               "drawn profiles."),
    "lightning": ("Lightning inside the clouds, the CX storm's strikes drawn in the sky: LIGHTNING is 1, so a strike "
                  "lights whatever cloud it is in, and the rate, the share of bolts, the colours and the thunder are the "
                  "look's. The storm system decides when and where it strikes; a server's weather.stormcolor or an "
                  "area's lightning colour wins over LIGHTNING_COL. Blended by the blend weight between the two drawn "
                  "profiles."),
    "shafts": ("Shafts of light in the air under the clouds, a feature of their own: SHAFTS is 1, so they show wherever "
               "broken cloud stands under the sun or Selune, and 0 turns them off and costs nothing. Blended by the "
               "blend weight between the two drawn profiles."),
    "optics": ("What light does in the air: rainbows, halos, sun dogs, light pillars and the rings round a hazy moon, each "
               "0 and costing nothing until a profile sets it. Blended by the blend weight between the two drawn "
               "profiles."),
    "fogbank": ("A bank of fog, smoke or blown dust the player stands in, a feature of its own: FOGBANK is 0 and it costs "
                "nothing until a profile sets it. It covers the sky from the horizon up, and the world's fog closes in "
                "with it. Blended by the blend weight between the two drawn profiles."),
    "eclipse": ("A dark disc over the sun with its corona, a feature of its own: ECLIPSE is 0 and it costs nothing until "
                "a profile sets it. The sky's light dims and greys with it, the clouds' and the fog's too, and the "
                "flare dies with the sun. Blended by the blend weight between the two drawn profiles."),
}


def doc_num(v):
    return f"{v:.7g}"


def doc_note(r):
    """The description as the reference shows it: what is already a column (the group, the default) left out."""
    keep = []
    for part in r["desc"].split("; "):
        m = re.match(r"^look(?: \((.+)\))?$", part)
        if m:
            if m.group(1) and m.group(1) != r["group"]:
                keep.append(m.group(1))
            continue
        if part.startswith("default: ") or part.startswith("default from "):
            continue
        keep.append(part[len("engine-written: "):] if part.startswith("engine-written: ") else part)
    return "; ".join(keep).replace("|", "/")


def doc_json(r):
    if r["array"]:
        return f"array of 1..{r['width']} numbers"
    return "number" if r["width"] == 1 else f"array of {r['width']} numbers"


def doc(rows, vec4s):
    """The field reference a server owner reads: every field a sky.profile.<id> line may set, by group."""
    out = [
        "<!-- Generated by tools/sky/gen.py from tools/sky/schema.tsv: edit those, never this file. -->",
        "# Sky Engine Field Reference",
        "",
        "Every field a `sky.profile.<id>` line can set, with its JSON form, default and range. The",
        "[Sky Engine](sky-engine.md) page explains the keys, how profiles blend and how to check that a",
        "client draws them; this page is the list it points to.",
        "",
        "A profile is a JSON object of field names (case does not matter) to values. A field the object leaves out",
        "keeps its default. A number outside a field's range, a wrong count of numbers or an unknown name refuses",
        "the whole line, and the refusal shows in the player's `/policy` report.",
        "",
        "**Blend** says how a field moves between the two drawn profiles (`sky.blend`): `lerp` mixes the numbers;",
        "`colour` mixes them as colours, in gamma-decoded space; `pick` switches whole at weight 0.5 (the first",
        "profile below it, the second from it on), as arrays always do; `bearing` turns the first number, an angle in",
        "degrees, the short way round and mixes the rest.",
        "",
        "!!! note",
        "    The defaults are the sky CX's sky stages were first built against, so a client with no profile draws",
        "    that sky. The notes are short on purpose: most fields are artistic tuning, best found by changing one",
        "    with `/sky` and looking.",
        "",
    ]
    for g in GROUPS:
        part = [r for r in rows if r["group"] == g]
        if g == "state" or not part:
            continue
        out += [f"## {g.capitalize()}", "", GROUP_DOC[g], "",
                "| Field | JSON | Default | Range | Blend | Notes |", "| --- | --- | --- | --- | --- | --- |"]
        for r in part:
            d = r["defaults"]
            dv = doc_num(d[0]) if r["width"] == 1 and not r["array"] else "[" + ", ".join(doc_num(x) for x in d) + "]"
            rng = "any" if r["lo"] is None else f"{doc_num(r['lo'])}..{doc_num(r['hi'])}"
            out.append(f"| {BT}{r['name']}{BT} | {doc_json(r)} | {BT}{dv}{BT} | {rng} | {r['blend']} | "
                       f"{doc_note(r)} |")
        out.append("")
    out += ["## Engine-written state", "",
            "The engine writes these each frame from the live keys (`sky.sun`, `sky.weather` and the rest). A",
            "profile that names one is refused.", "",
            "| Field | Width | Notes |", "| --- | --- | --- |"]
    for r in rows:
        if r["group"] == "state":
            out.append(f"| {BT}{r['name']}{BT} | {r['width']} | {doc_note(r)} |")
    out += ["", f"The block holds {len(rows)} fields in {vec4s} vec4s ({vec4s * 16} bytes).", ""]
    return "\n".join(out)


def f32(v):
    return struct.unpack("<f", struct.pack("<f", v))[0]


def f32_bits(v):
    return struct.unpack("<I", struct.pack("<f", v))[0]


# The looks' file and the rules it is read by. The client's reader is rust/cx_core/src/alloy/sky/looks.rs; this one
# is the same rules again for the check and the docs, and both must read tools/sky/looks_cases.2da as
# tools/sky/looks_cases.outcome says and the shipped file as cx_skylooks.outcome (which this writes) says.
LOOK_NUMBER = re.compile(r"[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?")
LOOK_FILES = {"cx": "CX's cx_skylooks.2da", "content": "the module's cx_skylooks.2da"}
DEFAULT_LOOK_DESC = "The schema defaults: a temperate blue day, a red dusk and a starry night. Any weather."


def tokens_2da(line):
    """A 2DA line's tokens, as the client splits them: runs between spaces, tabs and CRs, or a quoted run up to the
    next quote (no escapes)."""
    out, i, n = [], 0, len(line)
    while True:
        while i < n and line[i] in b" \t\r":
            i += 1
        if i >= n:
            return out
        if line[i] == 0x22:
            end = line.find(b'"', i + 1)
            end = n if end < 0 else end
            out.append(line[i + 1:end])
            i = min(end + 1, n)
        else:
            start = i
            while i < n and line[i] not in b" \t\r":
                i += 1
            out.append(line[start:i])


def text_2da(b):
    return b.decode("utf-8", "replace")


def takes(r):
    if r["array"]:
        return f"takes an array of 1..{r['width']} numbers"
    return "takes a number" if r["width"] == 1 else f"takes an array of {r['width']} numbers"


def count_fits(r, n):
    return 1 <= n <= r["width"] if r["array"] else n == r["width"]


def read_looks(data, rows, origin="cx"):
    """A cx_skylooks.2da's looks and refusals, by the client's rules: {"looks": [{id, desc, cells: [(row, f32s)]}]
    (default first, with no cells), "refusals": [(fault, row or None, column or None, reason)]}."""
    file = LOOK_FILES[origin]
    by_name = {r["name"].lower(): r for r in rows}
    looks = [{"id": "default", "desc": DEFAULT_LOOK_DESC, "cells": []}]
    refusals = []
    got = {"looks": looks, "refusals": refusals}
    if data.startswith(b"\xef\xbb\xbf"):
        data = data[3:]
    lines = [l.strip(b" \t\r") for l in data.split(b"\n")]
    lines = [l for l in lines if l]
    head_ok = bool(lines) and tokens_2da(lines[0]) == [b"2DA", b"V2.0"]
    rest = lines[1:]
    if rest and rest[0][:8].lower() == b"default:":
        rest = rest[1:]
    if not head_ok or not rest:
        why = "has no column line" if head_ok else "does not start with 2DA V2.0"
        refusals.append(("header", None, None, f"{file} {why}; only the look default is held"))
        return got
    header = tokens_2da(rest[0])
    cols = []
    for tok in header:
        name = text_2da(tok)
        low = tok.lower()
        r = by_name.get(tok.lower().decode("utf-8", "replace"))
        role = "label" if low == b"label" else "description" if low == b"description" else r
        if role is not None and any(c is role for c in cols):
            refusals.append(("twice", None, name, f"{file} column {name}: a second {name} column; it is ignored"))
            cols.append(None)
        elif isinstance(role, str):
            cols.append(role)
        elif r is None:
            refusals.append(("unknown", None, name, f"{file} column {name}: no such field (the names are the field "
                                                     "reference's); the column is ignored"))
            cols.append(None)
        elif r["group"] == "state":
            refusals.append(("state", None, name, f"{file} column {name}: the engine writes {r['name']} each frame, "
                                                   "so a look cannot set it; the column is ignored"))
            cols.append(None)
        else:
            cols.append(r)
    if "label" not in cols or "description" not in cols:
        missing = "Label" if "label" not in cols else "Description"
        refusals.append(("columns", None, None, f"{file} has no {missing} column; only the look default is held"))
        return got
    label_col, desc_col = cols.index("label"), cols.index("description")
    names = []

    def row(cells):
        if len(cells) != len(cols):
            return "cells", None, f"{len(cells)} cells where the header has {len(cols)} columns; the row is refused"
        lid = text_2da(cells[label_col])
        if not LOOK_ID.fullmatch(lid):
            return "id", None, "the label is not 1..32 of a-z, 0-9 and _; the row is refused"
        if lid == "default":
            return "default", None, ("the look default is the schema defaults and cannot be restyled; name the row "
                                     "something else")
        if lid in names:
            return "twice", None, f"an earlier row is labelled {lid}; the row is refused"
        names.append(lid)
        desc = text_2da(cells[desc_col])
        if not desc or desc == "****" or len(desc) > MAX_LOOK_DESC:
            return "description", desc_col, (f"a description is quoted text of 1..{MAX_LOOK_DESC} characters; "
                                              "the row is refused")
        set_cells = []
        for c, (r, cell) in enumerate(zip(cols, cells)):
            if not isinstance(r, dict) or cell == b"****":
                continue
            cell = text_2da(cell)
            parts = cell.split(",")
            if not count_fits(r, len(parts)):
                return "count", c, f"{r['name']} {takes(r)}, comma-joined; '{cell}' has {len(parts)}; the row is refused"
            vals = []
            for part in parts:
                if not LOOK_NUMBER.fullmatch(part):
                    return "number", c, f"'{part}' is not a number; the row is refused"
                v = float(part)
                try:
                    x = f32(v)
                except OverflowError:
                    x = math.inf
                if not math.isfinite(v) or not math.isfinite(x):
                    return "finite", c, f"{part} is not a finite f32; the row is refused"
                vals.append(x)
            if r["lo"] is not None:
                lo, hi = f32(r["lo"]), f32(r["hi"])
                bad = [x for x in vals if x < lo or x > hi]
                if bad:
                    return "range", c, f"{r['name']} {doc_num(bad[0])} is outside {doc_num(lo)}..{doc_num(hi)}; the row is refused"
            set_cells.append((r, vals))
        if len(looks) >= MAX_LOOKS:
            return "cap", None, f"the looks hold at most {MAX_LOOKS}, default included; the row is refused"
        looks.append({"id": lid, "desc": desc, "cells": set_cells})
        return None

    for n, line in enumerate(rest[1:]):
        cells = tokens_2da(line)[1:]
        fault = row(cells)
        if fault:
            kind, c, reason = fault
            column = text_2da(header[c]) if c is not None else None
            label = text_2da(cells[label_col]) if label_col < len(cells) else ""
            at = f"row {n} ({label}) column {column}" if column else f"row {n} ({label})" if label else f"row {n}"
            refusals.append((kind, n, column, f"{file} {at}: {reason}"))
    return got


def look_outcome(got):
    """What a reader made of a looks file, line for line as the client's LookSet::outcome writes it."""
    out = []
    for kind, n, column, _ in got["refusals"]:
        if n is None:
            out.append(f"column {column} {kind}" if column else f"file {kind}")
        else:
            out.append(f"row {n} {kind}" + (f" {column}" if column else ""))
    for lk in got["looks"][1:]:
        out.append(f"look {lk['id']}")
        for r, vals in lk["cells"]:
            out.append(f"cell {lk['id']} {r['name']} " + ",".join(f"{f32_bits(v):08x}" for v in vals))
    return "".join(l + "\n" for l in out)


def outcome_lines(text):
    return "".join(l + "\n" for l in text.splitlines() if l.strip() and not l.startswith("#"))


def shipped_outcome(got):
    return ("# Generated by tools/sky/gen.py from tools/sky/cx_skylooks.2da: what its reader made of CX's looks. The\n"
            "# client's reader must read the file the same way (a cx_core test holds it to this).\n" + look_outcome(got))


def look_value(r, vals, sep):
    if r["width"] == 1 and not r["array"]:
        return doc_num(vals[0])
    return "[" + sep.join(doc_num(x) for x in vals) + "]"


def doc_looks(got):
    """CX's looks' page: every look, what it is for, and the fields it sets."""
    c = BT
    looks = got["looks"]
    out = [
        "<!-- Generated by tools/sky/gen.py from tools/sky/cx_skylooks.2da: edit that, never this file. -->",
        "# Sky Engine Looks",
        "",
        f"The looks CX carries with it, from its own {c}cx_skylooks.2da{c}: named profiles every client holds without",
        f"your server sending them. Draw one with {c}sky.look=<id>{c}, or name it in {c}sky.blend{c} like a profile you",
        f"sent. A player tries one with {c}/sky look <id>{c}. A {c}sky.profile.<id>{c} line you send under the same id",
        f"wins over the look. A {c}cx_skylooks.2da{c} in your module or hak replaces this whole set: copy the rows you",
        "want to keep. [Sky Engine](sky-engine.md#looks) has the rules and the file's format, and the",
        "[field reference](sky-engine-fields.md) says what each field does.",
        "",
        f"A look sets no weather: cloud cover and storm stay what your {c}sky.weather{c} or {c}sky.scene{c} says.",
        "Each description ends with the weather the look was made for.",
        "",
        "| Look | Description |",
        "| --- | --- |",
    ]
    for lk in looks:
        out.append(f"| [{c}{lk['id']}{c}](#{lk['id'].replace('_', '-')}) | {lk['desc'].replace('|', chr(92) + '|')} |")
    out.append("")
    for lk in looks:
        out += [f"## {lk['id']}", "", lk["desc"], ""]
        if not lk["cells"]:
            out += ["Every field at its default. The file has no row for it: a row labelled default is refused.", ""]
            continue
        out += ["| Field | Value |", "| --- | --- |"]
        for r, vals in lk["cells"]:
            out.append(f"| {c}{r['name']}{c} | {c}{look_value(r, vals, ', ')}{c} |")
        line = ",".join(f'"{r["name"]}":{look_value(r, vals, ",")}' for r, vals in lk["cells"])
        out += ["", "The same look as a profile line, to start one of your own from:", "", c * 3,
                f"sky.profile.my_{lk['id']}={{{line}}}", c * 3, ""]
    return "\n".join(out)


def check_looks(rows):
    """CX's looks, read as the client reads them: a refusal in the shipped file, or the case file read otherwise
    than its outcome says, is an error."""
    with open(LOOKS, "rb") as f:
        got = read_looks(f.read(), rows, "cx")
    if got["refusals"]:
        raise SchemaError(f"{LOOKS}: " + "; ".join(r[3] for r in got["refusals"]))
    with open(LOOK_CASES, "rb") as f:
        cases = look_outcome(read_looks(f.read(), rows, "content"))
    with open(LOOK_CASES_OUTCOME, encoding="utf-8") as f:
        want = outcome_lines(f.read())
    if cases != want:
        diff = [l for l in difflib.unified_diff(want.splitlines(), cases.splitlines(), "expected", "read", lineterm="")]
        raise SchemaError(f"{LOOK_CASES} is not read as {LOOK_CASES_OUTCOME} says:\n" + "\n".join(diff))
    return got


def block_sizers(vec4s):
    """Where a hand-written size disagrees with the block's: C#'s BlockFloats (a short buffer makes the pack refuse
    every frame, so the engine draws from an empty block) and the doc's vec4 and byte counts."""
    wrong = []
    with open(HOST_CS, encoding="utf-8") as f:
        m = re.search(r"\bBlockFloats = (\d+)\b", f.read())
    if not m or int(m.group(1)) != vec4s * 4:
        wrong.append(f"{os.path.relpath(HOST_CS, ROOT)} has BlockFloats = {m.group(1) if m else '(none)'}, "
                     f"the block is {vec4s * 4} floats -- edit it")
    with open(HOST_DOC, encoding="utf-8") as f:
        m = re.search(r"`vec4 cxSkyV\[(\d+)\]`, (\d+) bytes", f.read())
    if not m or (int(m.group(1)), int(m.group(2))) != (vec4s, vec4s * 16):
        wrong.append(f"{os.path.relpath(HOST_DOC, ROOT)} names the block as "
                     f"{'cxSkyV[' + m.group(1) + '], ' + m.group(2) + ' bytes' if m else '(not found)'}, "
                     f"it is cxSkyV[{vec4s}], {vec4s * 16} bytes -- edit it")
    return wrong


def main(argv):
    check = "--check" in argv[1:]
    if [a for a in argv[1:] if a != "--check"]:
        print(f"usage: {argv[0]} [--check]", file=sys.stderr)
        return 2
    try:
        rows = read_schema(SCHEMA)
        vec4s = pack(rows)
        looks = check_looks(rows)
    except SchemaError as e:
        print(f"!! sky schema: {e}", file=sys.stderr)
        return 1
    stale = []
    outputs = ((GLSL, glsl(rows, vec4s)), (RUST, rust(rows, vec4s)), (DOC, doc(rows, vec4s)),
               (LOOKS_OUTCOME, shipped_outcome(looks)), (LOOKS_DOC, doc_looks(looks)), (PHOTO_UI, photo_ui(rows)))
    for path, text in outputs:
        have = open(path, encoding="utf-8").read() if os.path.exists(path) else None
        if have == text:
            continue
        if check:
            stale.append(os.path.relpath(path, ROOT))
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    sized = block_sizers(vec4s)
    if sized:
        print("!! sky schema: " + "; ".join(sized), file=sys.stderr)
        return 1
    if stale:
        print("!! sky schema: stale generated file(s): " + ", ".join(stale)
              + " -- run python3 tools/sky/gen.py", file=sys.stderr)
        return 1
    counts = {}
    for r in rows:
        counts[r["group"]] = counts.get(r["group"], 0) + 1
    print(f"sky schema: {len(rows)} fields in {vec4s} vec4s ("
          + ", ".join(f"{g} {counts[g]}" for g in GROUPS if g in counts) + f"); {len(looks['looks'])} looks from tools/sky/cx_skylooks.2da, 0 refused"
          + (", up to date" if check else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
