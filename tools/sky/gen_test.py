"""gen.py's photo mode table: every field a look sets is a row exactly once, a field added to the schema becomes a row
with no change anywhere else, and a field the panel would show with no range is refused. Run by tools/gates/sky-schema.sh."""
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen  # noqa: E402

fail = 0


def check(ok, why):
    global fail
    fail |= not ok
    print(("ok   " if ok else "FAIL ") + why)


def with_rows(extra):
    """The real schema with `extra` lines appended, read as gen.py reads it."""
    text = open(gen.SCHEMA, encoding="utf-8").read().rstrip("\n") + "\n" + "".join(e + "\n" for e in extra)
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "schema.tsv")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return gen.read_schema(path)


rows = gen.read_schema(gen.SCHEMA)
shown = [i for i, _ in gen.ui_rows(rows)]
want = [i for i, r in enumerate(rows) if r["group"] != "state"]
check(sorted(shown) == want, "every field but the engine's own state is a row of the Sky tab, once")

new = "PHOTO_TEST_GLOW\tvec3\tveins\t0.5,0.25,1\t0..2\tcolour\ta field the panel has never seen"
rows2 = with_rows([new])
text = gen.photo_ui(rows2)
hits = [ln for ln in text.splitlines() if 'name: "PHOTO_TEST_GLOW"' in ln]
check(len(hits) == 1, "a field added to the schema is a row, once")
check(len(hits) == 1 and "group: Group::Veins" in hits[0] and "kind: UiKind::Colour" in hits[0]
      and "a field the panel has never seen" in hits[0], "with its group, its kind and its description as tooltip")
check(f"[UiField; {len(gen.ui_rows(rows))+1}]" in text, "and the table grows by that one row")
veins = [r["name"] for _, r in gen.ui_rows(rows2) if r["group"] == "veins"]
check(veins[0] == "VEINS", "a feature's amount still leads its section")

planets = [r for _, r in gen.ui_rows(rows) if r["group"] == "planets"]
at = [i for i, r in enumerate(planets) if r["name"] == "KARPRI"][0]
check(all(r["name"].startswith("KARPRI_") for r in planets[at + 1:at + 7]) and gen.ui_kind(planets[at], rows) == "Amount",
      "in a group of several each feature's amount leads its own rows")

rows3 = with_rows(["PHOTO_TEST_EVEN\tfloat\tclouds\t1\t0..20\tlerp\teven", "PHOTO_TEST_FINE\tfloat\tclouds\t1\t0..20^2\tlerp\tfine"])
listed = gen.photo_ui(rows3).split("TAPERED: ")[1].split("= [")[1].split("]")[0].split(", ")
check(str(len(rows3) - 1) in listed and str(len(rows3) - 2) not in listed, "only a lo..hi^2 range makes a tapered slider")
check((rows3[-1]["lo"], rows3[-1]["hi"]) == (0.0, 20.0), "and its ends are the range's own")

try:
    with_rows(["PHOTO_TEST_BARE\tfloat\tclouds\t1\t-\tlerp\tno range"])
    check(False, "a field the panel shows with no range is refused")
except gen.SchemaError as e:
    check("has no range" in str(e), "a field the panel shows with no range is refused")
try:
    with_rows(["PHOTO_TEST_STATE\tfloat\tstate\t1\t-\tpick\tengine-written"])
    check(True, "a state field needs no range: the panel never shows it")
except gen.SchemaError as e:
    check(False, f"a state field needs no range: {e}")

sys.exit(1 if fail else 0)
