#!/usr/bin/env python3
"""A C# struct whose size is written down must be that size -- the FFI mirror census.

    python3 tools/gates/mirror-sizes.py              # every mismatch, file:line
    python3 tools/gates/mirror-sizes.py -v           # ...and each struct read, with the size worked out
    python3 tools/gates/mirror-sizes.py --self-test  # the reader against layouts whose size is known

A struct Rust and C# share is written twice, and its size is written down again where a self-check pins it
(Unsafe.SizeOf<T>() == N, sizeof(T) == N) and in its doc comment ("(N bytes)"). A field added to the struct
leaves those numbers behind, and nothing says so until the self-check suites boot. This works the size out from
the fields the way the runtime lays a sequential struct out, and refuses a written number that disagrees.

A struct this cannot lay out (explicit layout, a pack, a generic, an auto-property, an inline array sized by a
constant, a field type declared nowhere or twice under managed/) is not guessed at: its written numbers are only compared with each other.
"""
import re
import subprocess
import sys

PRIM = {"byte": 1, "sbyte": 1, "bool": 1, "short": 2, "ushort": 2, "char": 2, "Half": 2, "int": 4, "uint": 4,
        "float": 4, "long": 8, "ulong": 8, "double": 8, "nint": 8, "nuint": 8, "IntPtr": 8, "UIntPtr": 8}
KNOWN = {"Vector2": (8, 4), "Vector3": (12, 4), "Vector4": (16, 4), "Quaternion": (16, 4), "Plane": (16, 4),
         "Matrix4x4": (64, 4), "Matrix3x2": (24, 4), "Guid": (16, 4)}
MODS = {"public", "private", "internal", "protected", "readonly", "unsafe", "volatile", "new", "required"}

STRUCT = re.compile(r"\b(?:(record)\s+)?struct\s+(\w+)\s*(<[^>{]*>)?\s*(\([^)]*\))?[^{;]*\{")
RECORD = re.compile(r"\brecord\s+struct\s+(\w+)\s*\(([^)]*)\)\s*;")      # positional, with no body
ENUM = re.compile(r"\benum\s+(\w+)\s*(?::\s*(\w+))?\s*\{")
# A size held to a bare number; "== 11 * sizeof(uint)" and "/ 4 == 8" are arithmetic, not a written size.
ASSERT = re.compile(r"(?<![*/+\-%]\s)(?<![*/+\-%])(?:Unsafe\.SizeOf<\s*([\w.]+)\s*>\(\)|sizeof\(\s*([\w.]+)\s*\))"
                    r"\s*==\s*(\d+)\b(?!\s*[*/+\-%.<>])")
DOC_BYTES = re.compile(r"\((\d+) bytes\b")


LEXEME = re.compile(r"""//[^\n]*|/\*.*?\*/|'(?:\\.|[^'\\\n])'|"(?:\\.|[^"\\\n])*\"?""", re.S)


def strip_comments(text):
    """Comments and string bodies blanked, every newline and offset kept."""
    def blank(m):
        s = m.group(0)
        if s[0] == "'":
            return s
        if s[0] == '"':
            return '"' + " " * (len(s) - 2) + '"' if len(s) > 1 and s[-1] == '"' else " " * len(s)
        return re.sub(r"[^\n]", " ", s)
    return LEXEME.sub(blank, text)


def close_of(text, at):
    """The index of the brace closing the one at 'at', or -1."""
    depth = 0
    for i in range(at, len(text)):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return i
    return -1


class Struct:
    def __init__(self, name, file, line, head, body, doc, opaque, params=None):
        self.name, self.file, self.line = name, file, line
        self.head, self.body, self.doc, self.opaque, self.params = head, body, doc, opaque, params


def read(file, raw, structs, enums, asserts):
    text = strip_comments(raw)
    lines = raw.split("\n")
    for m in ENUM.finditer(text):
        enums.setdefault(m.group(1), []).append(m.group(2) or "int")
    for m in ASSERT.finditer(text):
        name = (m.group(1) or m.group(2)).split(".")[-1]
        asserts.setdefault(name, []).append((int(m.group(3)), file, text.count("\n", 0, m.start()) + 1))
    found = [(m, close_of(text, m.end() - 1)) for m in STRUCT.finditer(text)]
    found += [(m, None) for m in RECORD.finditer(text)]
    for m, end in found:
        if end is not None and end < 0:
            continue
        ln = text.count("\n", 0, m.start()) + 1
        # The attributes and the doc comment sit on the lines above the declaration.
        k, head, doc = ln - 2, [], []
        while k >= 0 and lines[k].strip().startswith("[") and lines[k].strip().endswith("]"):
            head.append(lines[k])
            k -= 1
        while k >= 0 and lines[k].strip().startswith("///"):
            doc.append(lines[k])
            k -= 1
        head.append(text[text.rfind("\n", 0, m.start()) + 1:m.start()])
        if end is None:                                # record struct Name(Type A, Type B);
            name, params, body, why = m.group(1), m.group(2), "", None
        else:
            name, params, body = m.group(2), (m.group(4) or "")[1:-1] if m.group(1) else None, text[m.end():end]
            why = "generic" if m.group(3) else "a primary constructor" if m.group(4) and not m.group(1) else None
        structs.setdefault(name, []).append(Struct(name, file, ln, " ".join(head), body, " ".join(doc), why, params))


def fields_of(body):
    """(type, count) per instance field in declaration order, or a string saying why the body cannot be read."""
    flat, i = [], 0
    while i < len(body):                               # nested bodies out: a method, a property, a nested type
        if body[i] == "{":
            j = close_of(body, i)
            if j < 0:
                return "unbalanced braces"
            inner = body[i + 1:j]
            if re.fullmatch(r"\s*(?:(?:\w+\s+)*(?:get|set|init)\s*;\s*)+", inner):
                return "an auto-property"
            flat.append(" @BODY@;")
            i = j + 1
        else:
            flat.append(body[i])
            i += 1
    out = []
    for stmt in "".join(flat).split(";"):
        s = stmt.strip()
        while s.startswith("["):                       # attributes on the member
            close = s.find("]")
            if close < 0:
                break
            s = s[close + 1:].strip()
        if not s or "@BODY@" in s or "=>" in s:
            continue
        s = s.split("=")[0].strip()                    # a field initialiser
        if "(" in s:
            continue                                   # a method or constructor declared with no body here
        words = s.split()
        while words and words[0] in MODS:
            words.pop(0)
        if not words or words[0] in ("static", "const", "event", "delegate", "extern", "partial", "class", "enum"):
            continue
        if words[0] == "fixed":
            fm = re.fullmatch(r"fixed\s+(\w+)\s+\w+\s*\[\s*(\d+)\s*\]", " ".join(words))
            if not fm:
                return f"a fixed buffer it cannot size: {s}"
            out.append((fm.group(1), int(fm.group(2))))
            continue
        fm = re.fullmatch(r"([\w.]+(?:\s*<.*>)?(?:\s*\*+)?(?:\s*\?)?)\s+(\w+(?:\s*,\s*\w+)*)", " ".join(words))
        if not fm:
            return f"a member it cannot read: {s[:60]}"
        for _ in fm.group(2).split(","):
            out.append((fm.group(1).replace(" ", ""), 1))
    return out


def layout(name, structs, enums, seen=()):
    """(size, align) of type 'name' laid out sequentially, or a string saying why not."""
    if name.endswith("*") or name.startswith("delegate*"):
        return 8, 8
    name = name.split(".")[-1]
    if name in PRIM:
        return PRIM[name], PRIM[name]
    if name in KNOWN:
        return KNOWN[name]
    if name in enums and name not in structs:
        under = set(enums[name])
        if len(under) != 1 or next(iter(under)) not in PRIM:
            return f"enum {name} declared more than one way"
        return layout(next(iter(under)), structs, enums)
    decls = structs.get(name)
    if not decls:
        return f"type {name} is declared nowhere under managed/"
    if len(decls) > 1:
        return f"struct {name} is declared {len(decls)} times"
    s = decls[0]
    if name in seen:
        return f"struct {name} holds itself"
    if s.opaque:
        return f"struct {name} is {s.opaque}"
    if re.search(r"LayoutKind\.(Explicit|Auto)|\bPack\s*=|\bSize\s*=", s.head):
        return f"struct {name} sets its own layout"
    fields = fields_of(s.body)
    if isinstance(fields, str):
        return f"struct {name} has {fields}"
    if s.params is not None:                           # a positional record: one field per parameter, in order
        if fields or "<" in s.params:
            return f"record struct {name} has more than its parameters"
        for p in s.params.split(","):
            words = p.split("=")[0].split()
            if len(words) != 2:
                return f"record struct {name} has a parameter it cannot read: {p.strip()[:40]}"
            fields.append((words[0], 1))
    if "InlineArray(" in s.head and not re.search(r"InlineArray\(\s*\d+\s*\)", s.head):
        return f"inline array {name} takes its length from a constant"
    inline = re.search(r"InlineArray\(\s*(\d+)\s*\)", s.head)
    if inline:
        if len(fields) != 1:
            return f"inline array {name} has {len(fields)} fields"
        fields = [(fields[0][0], fields[0][1] * int(inline.group(1)))]
    if not fields:
        return 1, 1
    size, align = 0, 1
    for ftype, count in fields:
        got = layout(ftype, structs, enums, seen + (name,))
        if isinstance(got, str):
            return got
        fsize, falign = got
        size = (size + falign - 1) // falign * falign + fsize * count
        align = max(align, falign)
    return (size + align - 1) // align * align, align


def check(sources):
    """Every mismatch in {file: text}, and one line per struct read."""
    structs, enums, asserts = {}, {}, {}
    for f, raw in sorted(sources.items()):
        read(f, raw, structs, enums, asserts)
    errs, notes = [], []
    for name in sorted(structs):
        decls = structs[name]
        docs = {int(n) for s in decls for n in DOC_BYTES.findall(s.doc)}
        pinned = asserts.get(name, [])
        if len(decls) != 1 or (not pinned and len(docs) != 1):
            continue                                   # nothing written down, or no one struct to hold it to
        s = decls[0]
        doc = next(iter(docs)) if len(docs) == 1 else None
        got = layout(name, structs, enums)
        if isinstance(got, str):
            notes.append(f"  {s.file}:{s.line}: {name} not laid out ({got})")
            want = doc
        else:
            want = got[0]
            notes.append(f"  {s.file}:{s.line}: {name} is {want} B")
            if doc is not None and doc != want:
                errs.append(f"{s.file}:{s.line}: {name}'s fields make {want} bytes, its comment says ({doc} bytes)")
        if want is None:
            continue
        for n, f, ln in pinned:
            if n != want:
                how = "fields make" if not isinstance(got, str) else "comment says"
                errs.append(f"{f}:{ln}: pins {name} at {n} bytes, its {how} {want} ({s.file}:{s.line})")
    return errs, notes


def self_test():
    row = """
/// <summary>A row (%d bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Row
{
    public Name16 Area;      // 16
    public byte Len;         // 17, then 3 of padding
    private byte _p0, _p1, _p2;
    public uint Flags;
    public Kind Mode;        // a byte enum, then padding to the float
    public float X;
    public Vector3 At;
    public unsafe fixed ushort Tail[3];
    public long Stamp;
    %s
    public static int Count;
    public const int Max = 4;
    public readonly bool Any => Flags != 0;
    public int Twice() { return (int)Flags * 2; }
}
[InlineArray(16)] public struct Name16 { private byte _e0; }
public readonly record struct Id(uint Value) { public bool IsNull => Value == 0; }
public readonly record struct Bind(uint Slot, Id Buffer, long Offset = 0,
                                   long Bytes = 0);
static class V { static bool Ok() => sizeof(Id) == 4 && Unsafe.SizeOf<Bind>() == 24; }
[InlineArray(Row.Max)] public struct Named { private Matrix4x4 _e; }
static class U { static bool Ok() => sizeof(Named) == 256 && sizeof(Row) == 8 * sizeof(long) && sizeof(Name16) / 4 == 4; }
public enum Kind : byte { A, B }
static class T { static bool Ok() => Unsafe.SizeOf<Row>() == %d && sizeof(Row) == %d; }
"""
    cases = [
        ("the true size passes", row % (64, "", 64, 64), 0),
        ("a field added, nothing else", row % (64, "public float Texture;", 64, 64), 3),
        ("a field added, the comment updated", row % (72, "public float Texture;", 64, 72), 1),
        ("a stale comment alone", row % (60, "", 64, 64), 1),
        ("an auto-property is not guessed at", row % (64, "public int P { get; set; }", 64, 64), 0),
        ("unlaid out, comment and pin still compared", row % (64, "public int P { get; set; }", 60, 64), 1),
        ("an unknown field type is not guessed at", row % (64, "public Mystery M;", 64, 64), 0),
    ]
    for what, text, want in cases:
        errs, _ = check({"t.cs": text})
        if len(errs) != want or check({"t.cs": text})[0] != errs:
            print(f"SELF-TEST FAIL: {what}: {len(errs)} finding(s), want {want}: {errs}", file=sys.stderr)
            return 1
    print("mirror-sizes self-test: ok")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    files = subprocess.run(["git", "ls-files", "--cached", "--others", "--exclude-standard", "managed"],
                           capture_output=True, text=True)
    if files.returncode != 0:
        print("mirror-sizes: git ls-files failed, so nothing was checked", file=sys.stderr)
        return 2
    sources = {}
    for f in files.stdout.split("\n"):
        if f.endswith(".cs"):
            try:
                sources[f] = open(f, encoding="utf-8", errors="replace").read()
            except FileNotFoundError:
                pass                                   # deleted in the working tree, still in the index
    errs, notes = check(sources)
    if "-v" in argv:
        print("\n".join(notes), file=sys.stderr)
    for e in errs:
        print(e)
    if errs:
        print("mirror-sizes: a struct's written size disagrees with its fields; update the number where the "
              "struct changed, on the Rust side too", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
