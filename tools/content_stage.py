"""CX-303 content pairs, offline: the translation CX makes of a content stage and the engine's own assembly.

check-shaders.py compiles every content stage it can find twice -- once the way GLRender builds it (the engine
prologue, its includes resolved from the content tree and the game's own keys), and once translated
into an Alloy lit program pair -- and fails when a stage the engine can build is one Alloy cannot. The engine
build is the independent oracle: it never passes through this file's translation.

`translate` mirrors rust/cx_core/src/alloy/shader/content.rs and the scanners it calls in alloy/core/content_stage.rs; a "Mirrors
ContentStage.X" below names the part of that translation. The two are kept in step by the shared fixture in ContentStage.SelfCheck
(C#, over the Rust one) and `selfcheck()` here: the same hand-written stage, the same expected facts.
"""
import os
import re
import struct

# --- the game's own stock shaders, out of its two keys -----------------------------------------------------
RES_SHD = 2069   # ShaderResource.ResTypeShd: CResHelper<CResSHD, 2069>
# CExoResMan registers data/nwn_retail.key (ovr.bif, the newer split-include generation) at priority 2000000 over
# data/nwn_base.key (base_shaders.bif, the monolithic one) at 1000000, and the higher priority answers: what the
# client compiles is ovr.bif's 33 files over the base's 76.
KEYS = ("nwn_base.key", "nwn_retail.key")


def stock_shaders(nwn_dir):
    """{resref: text} for every .shd the install's keys index, the retail key's over the base's, as the resman
    answers. Empty when the install is not found."""
    out = {}
    for name in KEYS:
        out.update(key_shaders(nwn_dir, name))
    return out


def key_shaders(nwn_dir, name):
    """{resref: text} for every .shd one KEY indexes; empty when the key is not there."""
    key = os.path.join(nwn_dir or "", "data", name)
    if not os.path.isfile(key):
        return {}
    b = open(key, "rb").read()
    _, _, nbif, nkey, off_files, off_keys = struct.unpack_from("<4s4sIIII", b, 0)
    bifs = []
    for i in range(nbif):
        _, name_off, name_len = struct.unpack_from("<IIH", b, off_files + i * 12)
        bifs.append(b[name_off:name_off + name_len].split(b"\0")[0].decode().replace("\\", "/"))
    wanted = {}
    for i in range(nkey):
        o = off_keys + i * 22
        resref = b[o:o + 16].split(b"\0")[0].decode("latin1").lower()
        restype, resid = struct.unpack_from("<HI", b, o + 16)
        if restype == RES_SHD:
            wanted.setdefault(bifs[resid >> 20], []).append((resref, resid & 0xFFFFF))   # not-an-offset: BIF resource-id bit split
    out = {}
    for bif, items in wanted.items():
        data = open(os.path.join(nwn_dir, bif), "rb").read()
        _, _, nvar, _, off_var = struct.unpack_from("<4s4sIII", data, 0)
        table = {}
        for i in range(nvar):
            rid, at, size, _ = struct.unpack_from("<IIII", data, off_var + i * 16)
            table[rid & 0xFFFFF] = (at, size)   # not-an-offset: BIF resource-id bit split
        for resref, idx in items:
            at, size = table[idx]
            out[resref] = data[at:at + size].decode("latin1")
    return out


class Chain:
    """The resource chain as check-shaders can see it: a content tree first (a hak beats the base game), then the
    game's own stock shaders, then `extra` -- headers neither key carries, which a content fork may include.
    Case-blind, like the engine's resman."""
    def __init__(self, dirs, stock, extra=None):
        self.files = {}
        for d in dirs:
            if not os.path.isdir(d):
                continue
            for root, _, names in os.walk(d):
                for n in names:
                    if n.lower().endswith(".shd"):
                        self.files.setdefault(n[:-4].lower(), os.path.join(root, n))
        self.stock = stock
        self.extra = extra

    def __call__(self, resref):
        p = self.files.get(resref.lower())
        if p:
            return open(p, encoding="latin1").read()
        hit = self.stock.get(resref.lower())
        return hit if hit is not None or self.extra is None else self.extra(resref)


# --- the engine's own build of a content stage (GLRender::LoadAndCompileSingleShader @0x4d34b0) --------------
def engine_prologue(fragment, frag_color, build=(8193, 37)):
    """The engine's prologue text, with the values a gamma-correcting, fragment-lit, high-quality client sets."""
    return ("#version 330 core\n#define mediump\n#define lowp\n#define highp\n#define MAX_NUM_LIGHTS 32\n"
            "#define MAX_NUM_BONES 64\n#define GAMMA_CORRECTION 1\n#define FRAGMENT_LIGHTING 1\n"
            "#define SHADER_QUALITY_MODE 2\n#define KEYHOLING_ENABLED 1\n#define SHADER_DEBUG_MODE 0\n"
            f"#define BUILD_VERSION {build[0]}\n#define BUILD_REVISION {build[1]}\n#define NO_DISCARD 0\n"
            f"#define POSTPROCESSING_TYPES_ENABLED 0\n#define varying {'in' if fragment else 'out'}\n"
            "#define attribute in\n#define texture2D texture\n#define textureCube texture\n"
            + ("#define gl_FragColor compat_glFragColor\nout vec4 compat_glFragColor;" if frag_color else "") + "\n")


INCLUDE = re.compile(r'^\s*#\s*include\s+"([^"]+)"')


def engine_text(resref, chain, depth=0):
    """The stage with every include followed and nothing deduped (the files' guards do that), as the engine's
    loader resolves it; None when an include does not resolve, which fails the stage there too."""
    text = chain(resref)
    if text is None or depth > 8:
        return None
    out = []
    for line in text.split("\n"):
        m = INCLUDE.match(line)
        if not m:
            out.append(line)
            continue
        inner = engine_text(m.group(1)[:16], chain, depth + 1)
        if inner is None:
            return None
        out.append(inner)
    return "\n".join(out)


# --- the translation (mirrors cx_core::alloy::shader::content) ----------------------------------------------
DROPPED = {"inc_common", "inc_uniforms", "inc_target", "inc_lighting", "inc_material", "inc_keyhole", "inc_fog",
           "inc_transform", "inc_envmap", "inc_random", "inc_tonemap", "inc_debug", "inc_displacement",
           "inc_framebuffer"}
MAX_LANES = 1024
SKY_MAX_LANES = 64
PRE_FN, POST_FN, SKY_MAIN_FN, SKY_BODY_FN, VERTEX_FN = "CxContentMain", "CxContentPost", "CxVanMain", "CxSkyBody", "CxContentVertexMain"
RUN_FN = "CxContentRun"
MAIN_OUT = "CxVanOut"
DECLARES_MAIN_OUT = re.compile(r"^[ \t]*vec4[ \t]+" + MAIN_OUT + r"[ \t]*;", re.M)
MAIN_FN = re.compile(r"\bvoid\s+main\s*\(\s*(?:void)?\s*\)")
DIRECTIVE = re.compile(r"^[ \t]*#[ \t]*(?:version|extension)\b[^\n]*", re.M)
COMMENTS = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)
OWN_DEFINE = re.compile(r"^[ \t]*#[ \t]*define[ \t]+(\w+)", re.M)
PLT_DECL = re.compile(r"^[ \t]*uniform\b[^;\n]*\bPLTscheme\b[^;\n]*;[^\n]*\n?", re.M)
PLT_OPEN = re.compile(r"\bPLTscheme\s*\[")
BONES_OPEN = re.compile(r"\bm_bones\s*\[")
BONES_DECL = re.compile(r"^[ \t]*uniform\b[^;\n]*\bm_bones\b[^;\n]*;[^\n]*\n?", re.M)
PREC = r"(?:(?:lowp|mediump|highp)\s+)?"
LAYOUT = r"(?:layout\s*\([^)]*\)\s*)?"
INTERP_Q = r"(?:(?:flat|smooth|noperspective|centroid|invariant)\s+)*"
INTERP = re.compile(r"^\s*" + LAYOUT + INTERP_Q)
UNIFORM_DECL = re.compile(r"^\s*" + LAYOUT + r"uniform\s+" + PREC + r"(\w+)\s+(.+?)\s*;\s*$")
INPUT_DECL = re.compile(r"^\s*" + LAYOUT + INTERP_Q + r"(in|varying|attribute)\s+" + PREC + r"(\w+)\s+(.+?)\s*;\s*$")
OUTPUT_DECL = re.compile(r"^\s*" + LAYOUT + INTERP_Q + r"(out)\s+" + PREC + r"(\w+)\s+(.+?)\s*;\s*$")
DECLARATOR = re.compile(r"^\s*(\w+)\s*(\[[^\]]*\])?\s*(?:=\s*(.+))?$", re.S)
GLSL_TYPE = r"(?:void|float|double|int|uint|bool|[iubd]?vec[234]|d?mat[234](?:x[234])?)"
DECL_TAIL = r"\s+(\w+\s*(?:\[[^\]]*\])?\s*(?:(?:=|,)[^;\n]*)?);"
GLOBAL_DECL = re.compile(r"^[ \t]*()(?:(?:const|uniform|lowp|mediump|highp)\s+)*(" + GLSL_TYPE + r"|sampler\w*)" + DECL_TAIL, re.M)
ENV_DECL = re.compile(r"^(?:(?:const|uniform|lowp|mediump|highp)\s+)*(" + GLSL_TYPE + r"|sampler\w*)" + DECL_TAIL, re.M)
FN_DEF = re.compile(r"^[ \t]*(?:(?:lowp|mediump|highp|const)\s+)*" + GLSL_TYPE + r"\s+(\w+)\s*\(", re.M)
GUARD = re.compile(r"^[ \t]*#[ \t]*ifndef[ \t]+(\w+)[ \t]*\r?\n[ \t]*#[ \t]*define[ \t]+\1\b", re.M)
OWN_COVERAGE = re.compile(r"^[ \t]*#[ \t]*define[ \t]+(?:ENVIRONMENT_MAP|NO_TEXTURE)[ \t]+1\b", re.M)
ENV_STAGE = re.compile(r"^[ \t]*#[ \t]*define[ \t]+ENVIRONMENT_MAP[ \t]+1\b", re.M)
MAP_DEFINES = (
    (1, re.compile(r"^[ \t]*#[ \t]*define[ \t]+NORMAL_MAP[ \t]+(\d+)\b", re.M)),
    (2, re.compile(r"^[ \t]*#[ \t]*define[ \t]+SPECULAR_MAP[ \t]+(\d+)\b", re.M)),
    (4, re.compile(r"^[ \t]*#[ \t]*define[ \t]+ROUGHNESS_MAP[ \t]+(\d+)\b", re.M)),
    (8, re.compile(r"^[ \t]*#[ \t]*define[ \t]+HEIGHT_MAP[ \t]+(\d+)\b", re.M)),
    (16, re.compile(r"^[ \t]*#[ \t]*define[ \t]+SELF_ILLUMINATION_MAP[ \t]+(\d+)\b", re.M)),
)
TEX_UNIT0_READ = re.compile(r"\b(?:texture2D|texture)\s*\(\s*texUnit0\s*,\s*")
TEX_FBCOLOR_READ = re.compile(r"\b(?:texture2D|texture)\s*\(\s*texFBColor\s*,\s*")
TEX_FBCOLOR_LOD_READ = re.compile(r"\btextureLod\s*\(\s*texFBColor\s*,\s*")
TEX_FBCOLOR_FETCH_READ = re.compile(r"\btexelFetch\s*\(\s*texFBColor\s*,\s*")
FB_DEPTH_READ = re.compile(r"\b(texture2D|texture|textureLod|texelFetch)\s*\(\s*texFBDepth\s*,")
FRAG_DEPTH_USE = re.compile(r"\bgl_FragDepth\b")
STAGE_TYPE_COND = re.compile(r"^\s*\(?\s*SHADER_TYPE\s*(==|!=)\s*([12])\s*\)?\s*(?://.*|/\*.*)?$")
KEYHOLE_DEFINE = re.compile(r"^[ \t]*#[ \t]*define[ \t]+KEYHOLING[ \t]+(\d+)", re.M)
ALPHA_WRITE = re.compile(r"\b(?:FragmentColor|gl_FragColor)\s*=\s*vec4\s*\(")
OPENER_RHS = re.compile(r"\s*1(?:\.0*)?\s*\)")
SWIZZLE_ALPHA = re.compile(r"\b(?:FragmentColor|gl_FragColor)\s*\.\s*[rgbaxyzw]*[aw][rgbaxyzw]*\s*[-+*/]?=(?!=)")
LIGHT_ARRAYS = re.compile(r"\b(?:numLights|lightPosition|lightColor|lightDiffuse|lightAmbient|lightQuadraticAtten)\b")
FED_BY_NAME = re.compile(r"^scriptable(?:Float|Int|Vec)\d+$")
OWN_ALPHA = re.compile(r"^\s*(?:(?:FragmentColor|gl_FragColor)\s*\.\s*[aw]|1(?:\.0*)?)\s*$")
APPLY_CALL = re.compile(r"\bApplyStandardShader\s*\(\s*\)\s*;")
APPLY_ANY = re.compile(r"\bApplyStandardShader\s*\(\s*\)")
LOCAL_DECL = re.compile(r"((?:(?:const|lowp|mediump|highp)\s+)*)([A-Za-z_]\w*)\s+([A-Za-z_]\w*\s*(?:\[[^\]]*\])?\s*(?:=[^;]*|,[^;]*)?)\s*;", re.S)
KEYWORD = re.compile(r"^(?:return|else|if|for|while|do|switch|case|discard|break|continue)$")


class Result:
    def __init__(self):
        self.host, self.params, self.notes, self.refused = "", [], [], None
        self.cuts = self.reads_plt = self.reads_lights = self.post = self.alpha_post = self.unlit_post = self.sets_alpha = self.no_keyhole = False
        self.writes_depth = False
        self.caps = set()      # the CX_CAPS it uses, by what its host is told
        self.outputs = set()

    @property
    def self_illum(self):
        return "SELFILLUM" in self.caps

    @property
    def ao(self):
        return "AO" in self.caps

    def forward_only(self):
        """Mirrors ContentStage.Result.ForwardOnly."""
        return self.post and not self.alpha_post and not self.unlit_post or self.reads_lights or self.writes_depth


def resolve(text, chain, std_text, stack, depth, count, optional=False):
    if "#include" not in text:
        return text, None
    out = []
    for line in text.split("\n"):
        m = INCLUDE.match(line)
        if not m:
            out.append(line)
            continue
        name = m.group(1)[:16]
        key = name.lower()
        if key in DROPPED:
            continue
        body = std_text if key == "inc_standard" else chain(name)
        if body is None and optional:
            continue
        if body is None:
            return None, f'includes "{name}", which nothing in the resource chain supplies'
        count[0] += 1
        if depth + 1 >= 8 or key in stack or count[0] > 64:
            return None, f'its includes nest past 8 deep, repeat, or number over 64 ("{name}")'
        stack.append(key)
        inner, missing = resolve(body, chain, std_text, stack, depth + 1, count, optional or key == "inc_standard")
        stack.pop()
        if inner is None:
            return None, missing
        out.append(inner)
    return "\n".join(out) + "\n", None


# Mirrors ContentStage.AlloyBranch: a conditional on one CX_NAMES name alone settled the way the fragment environment defines it.
COND_LINE = re.compile(r"^\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)$")
# Mirrors cx_core's CX_CAPS, row for row: the macro an environment defines where it has the capability, the globals behind it,
# the CX_CONTENT_* its host is told of a half that uses it, and what sets those globals ahead of the half's body, unless the host does.
CX_CAPS = (("CX_ALLOY", (), "", ""),
           ("CX_SELFILLUM", ("cxSelfIllum",), "SELFILLUM", "cxSelfIllum = vec3(0.0);"),
           ("CX_AO", ("cxAo",), "AO", "cxAo = CxHostAo;"),
           ("CX_LAYERS", ("cxSheenColor", "cxSheenRoughness"), "SHEEN", ""),
           ("CX_LAYERS", ("cxClearcoat", "cxClearcoatRoughness"), "COAT", ""),
           ("CX_STRANDS", ("cxStrandStrength", "cxStrandRoughness", "cxStrandAngle", "cxStrandSecond"), "STRAND", ""),
           ("CX_SKIN", ("cxSkin", "cxSkinSoftness", "cxThinness"), "SKIN", ""))
CX_NAMES = tuple(dict.fromkeys(c[0] for c in CX_CAPS))
CX_NAME_ALT = "(" + "|".join(CX_NAMES) + ")"
ALLOY_NAME = re.compile(r"^\s+" + CX_NAME_ALT + r"\s*(?://.*|/\*.*)?$")
ALLOY_IF = re.compile(r"^\s+(!\s*)?defined\s*(?:\(\s*" + CX_NAME_ALT + r"\s*\)|\s+" + CX_NAME_ALT + r")\s*(?://.*|/\*.*)?$")


def defined_cx(defs):
    """Mirrors ContentStage.DefinedCx: the CX_NAMES an environment's text #defines."""
    return tuple(n for n in CX_NAMES if re.search(r"(?m)^[ \t]*#[ \t]*define[ \t]+" + n + r"\b", defs))


def used_cx(flat, env, cx):
    """Mirrors ac_used_cx_mask: the CX_CAPS of those macros a fragment half names a global of that its environment declares."""
    def names(text, g):
        return re.search(r"\b" + g + r"\b", text)
    return {define for name, globs, define, _ in CX_CAPS if name in cx and any(names(flat, g) and names(env, g) for g in globs)}


ELIF_WORD = re.compile(r"#(\s*)elif\b")


def _eval_stage_type(rest, fragment):
    m = STAGE_TYPE_COND.match(rest)
    if not m:
        return None
    want = int(m.group(2))
    cur = 2 if fragment else 1
    return (cur == want) if m.group(1) == "==" else (cur != want)


def stage_branch(text, fragment):
    """Settle conditionals on SHADER_TYPE alone for this stage (1 vertex, 2 fragment), keeping line count."""
    if "SHADER_TYPE" not in text:
        return text
    lines = text.split("\n")
    stack = []   # [ours, parent, on, taken]
    for i, line in enumerate(lines):
        active = not stack or stack[-1][2]
        d = COND_LINE.match(line)
        if not d:
            if not active:
                lines[i] = ""
            continue
        word, rest = d.group(1), d.group(2)
        if word in ("if", "ifdef", "ifndef"):
            on = _eval_stage_type(rest, fragment) if word == "if" else None
            stack.append([True, active, active and on, on] if on is not None else [False, active, active, False])
            if on is not None or not active:
                lines[i] = ""
            continue
        if not stack:
            return text
        c = stack[-1]
        ours, parent = c[0], c[1]
        if word == "endif":
            stack.pop()
        elif ours and word == "else":
            c[2], c[3] = parent and not c[3], True
        elif ours and c[3]:
            c[2] = False
        elif ours:
            on = _eval_stage_type(rest, fragment)
            if on is not None:
                c[2], c[3] = parent and on, on
            else:
                stack[-1] = [False, parent, parent, False]
                if parent:
                    lines[i] = ELIF_WORD.sub(r"#\1if", line, count=1)
                    continue
        if ours or not parent:
            lines[i] = ""
    return "\n".join(lines) if not stack else text


def map_slot_bits(flat):
    bits = 0
    for bit, rx in MAP_DEFINES:
        ms = rx.findall(flat)
        if ms and ms[-1] == "1":
            bits |= bit
    return bits


def alloy_branch(text, defined=CX_NAMES):
    """The CX branch of every conditional on one CX_NAMES name alone kept, the rest and the directives blanked, line count kept;
    any other conditional stays, and an unbalanced text stays whole."""
    if not any(n in text for n in defined):
        return text
    lines = text.split("\n")
    stack = []   # [ours, parent, on, taken]
    for i, line in enumerate(lines):
        active = not stack or stack[-1][2]
        d = COND_LINE.match(line)
        if not d:
            if not active:
                lines[i] = ""
            continue
        word, rest = d.group(1), d.group(2)
        if word in ("if", "ifdef", "ifndef"):
            if word == "if":
                m = ALLOY_IF.match(rest)
                on = (not m.group(1)) if m and (m.group(2) or m.group(3)) in defined else None
            else:
                nm = ALLOY_NAME.match(rest)
                on = (word == "ifdef") if nm and nm.group(1) in defined else None
            stack.append([True, active, active and on, on] if on is not None else [False, active, active, False])
            if on is not None or not active:
                lines[i] = ""
            continue
        if not stack:
            return text
        c = stack[-1]
        ours, parent = c[0], c[1]
        if word == "endif":
            stack.pop()
        elif ours and word == "else":
            c[2], c[3] = parent and not c[3], True
        elif ours and c[3]:
            c[2] = False
        elif ours:
            stack[-1] = [False, parent, parent, False]
            if parent:
                lines[i] = ELIF_WORD.sub(r"#\1if", line, count=1)
                continue
        if ours or not parent:
            lines[i] = ""
    return "\n".join(lines) if not stack else text


def items(lst):
    depth, start, parts = 0, 0, []
    for i, c in enumerate(lst):
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif c == "," and depth == 0:
            parts.append(lst[start:i]); start = i + 1
    parts.append(lst[start:])
    for p in parts:
        m = DECLARATOR.match(p)
        if m:
            yield m.group(1), m.group(2), (m.group(3).strip() if m.group(3) else None)


def supplied_names(env, vanilla_defs, vanilla_env_fs, ahead):
    s = set()
    for t in (env, vanilla_defs, vanilla_env_fs if vanilla_defs else "", ahead):
        s.update(OWN_DEFINE.findall(t))
        for m in ENV_DECL.finditer(COMMENTS.sub(" ", t)):
            s.update(n for n, _, _ in items(m.group(2)))
    return {n for n in s if not n.startswith("CX_CON_HAS_")}


def strip_line(line, block):
    out, i = [], 0
    while i < len(line):
        if block[0]:
            if line[i] == "*" and i + 1 < len(line) and line[i + 1] == "/":
                block[0] = False; i += 1
        elif line[i] == "/" and i + 1 < len(line) and line[i + 1] == "/":
            break
        elif line[i] == "/" and i + 1 < len(line) and line[i + 1] == "*":
            block[0] = True; i += 1
        else:
            out.append(line[i])
        i += 1
    return "".join(out)


def uniform(typ, name, arr, init, fragment, supplied, ps, param_vars, seen_param_vars, macros, r, sky=False, sky_lanes=None):
    if name in supplied:
        return ""
    if FED_BY_NAME.match(name):
        return f"uniform {typ} {name}{arr or ''}" + (f" = {init}" if init is not None else "") + ";\n"
    if arr is not None:
        r.notes.append(f"declares the uniform array {name}, which no .mtr can feed -- held at zero")
        return f"{typ} {name}{arr};\n"
    if typ.startswith("sampler"):
        to = ("uTex" if fragment else "CxConUnit(0)") if typ == "sampler2D" else ("uProbe" if typ == "samplerCube" and fragment else "")
        if not to:
            r.refused = f"declares a {typ} ({name}), which no material unit carries"
            return ""
        macros.append(name)
        return f"#define {name} {to}\n"
    kind = {"float": "Float", "int": "Int", "bool": "Bool", "vec4": "Vec4"}.get(typ)
    fallback = f"({init})" if init is not None else f"{typ}(0)"
    if kind is None:
        r.notes.append(f"declares the {typ} {name}, which the engine's .mtr upload (1 or 4 components) never fits -- held at its default")
        if name not in seen_param_vars:
            seen_param_vars.add(name)
            param_vars.append((typ, name, fallback))
        return ""
    max_lanes = SKY_MAX_LANES if sky else MAX_LANES
    have = [p for p in ps if p[0] == name]
    if have:
        lane = have[0][2]
    elif len(ps) >= max_lanes:
        r.notes.append(f"declares more than {max_lanes} parameters -- {name} is held at its default")
        if name not in seen_param_vars:
            seen_param_vars.add(name)
            param_vars.append((typ, name, fallback))
        return ""
    else:
        lane = len(ps)
        ps.append((name, kind, lane))
    if sky_lanes is not None:
        sky_lanes.add(lane)
    p_expr = f"cxSkyP{lane}" if sky else f"CxCp({lane})"
    on_expr = f"(cxSkyOn{lane} != 0)" if sky else f"CxCpOn({lane})"
    value = {"Float": f"{p_expr}.x", "Int": f"int({p_expr}.x)",
             "Bool": f"({p_expr}.x != 0.0)", "Vec4": p_expr}[kind]
    if name not in seen_param_vars:
        seen_param_vars.add(name)
        param_vars.append((typ, name, f"({on_expr} ? {value} : {fallback})"))
    return ""


def rewrite(code, line, fragment, supplied, vs_out, ps, param_vars, seen_param_vars, macros, zeroed, r, sky=False, main_out=False, sky_lanes=None):
    m = UNIFORM_DECL.match(code)
    if m:
        return "".join(uniform(m.group(1), n, a, i, fragment, supplied, ps, param_vars, seen_param_vars, macros, r, sky, sky_lanes) for n, a, i in items(m.group(2)))
    m = INPUT_DECL.match(code)
    inp = bool(m) and (fragment or m.group(1) != "varying")
    if not inp and not m:
        m = OUTPUT_DECL.match(code)
    out = not inp and bool(m)
    if not inp and not out:
        g = GLOBAL_DECL.match(code)
        return "" if g and any(n in supplied for n, _, _ in items(g.group(3))) else None
    typ = m.group(2)
    decls = list(items(m.group(3)))
    if out and fragment:
        if typ != "vec4" or len(decls) != 1:
            r.refused = f"declares a {typ} fragment output ({m.group(3).strip()})"
            return None
        macros.append(decls[0][0])
        return f"#define {decls[0][0]} {MAIN_OUT if (sky and main_out) else 'FragmentColor'}"
    if out:
        keep = [d for d in decls if d[0] not in supplied]
        r.outputs.update(d[0] for d in keep)
        if len(keep) == len(decls):
            return re.sub(r"\bvarying\b", "out", line)
        return "".join(f"{INTERP.match(code).group(0)}out {typ} {n}{a or ''};\n" for n, a, _ in keep)
    res = []
    for n, a, _ in decls:
        if vs_out is not None and n in vs_out:
            res.append(f"{INTERP.match(code).group(0)}in {typ} {n}{a or ''};\n")
            continue
        if n in supplied:
            continue
        zeroed.append(n)
        res.append(f"{typ} {n}{a};\n" if a else f"{typ} {n} = {typ}(0);\n")
    return "".join(res)


# Mirrors ContentStage.OwnNames/Kept: the uniforms a stage keeps as written because Alloy sets them by name -- the cx
# frame uniforms anywhere, and in a native (cx_) stage the images its own #pragma cx_image lines declare.
FRAME_NAMES = {"cxFrame", "cxMain", "cxFresh", "cxInvVp", "cxPrevVp", "cxEye", "cxView", "cxOverlay"}
IMAGE_PRAGMA = re.compile(r"^[ \t]*#[ \t]*pragma[ \t]+cx_image[ \t]+(\w+)", re.M)
UNIFORM_WORD = re.compile(r"^\s*(?:layout\s*\([^)]*\)\s*)?uniform\b")


def own_names(resref, stage, partner="", chain=None):
    own = set(FRAME_NAMES)
    for name, text in ((resref, stage), (partner, (chain(partner) or "") if partner and chain else "")):
        if name and name.lower().startswith("cx_"):
            for n in IMAGE_PRAGMA.findall(text):
                own |= {n, n + "_prev"}
    return own


def kept(code, own):
    return bool(UNIFORM_WORD.match(code)) and any(w in own for w in re.findall(r"\w+", code))


def line_statements(code):
    """Mirrors ContentStage.Statements: a line of several declarations, one statement each; None for one, or a brace."""
    if "{" in code or "}" in code or not code.rstrip().endswith(";"):
        return None
    parts = [p.strip() for p in code.split(";") if p.strip()]
    return [p + ";" for p in parts] if len(parts) >= 2 else None


def declarations(text, fragment, supplied, vs_out, ps, param_vars, macros, r, own=frozenset(), sky=False, main_out=False, sky_lanes=None):
    out, zeroed, seen_param_vars, pp_depth, depth, block = [], [], set(), [], 0, [False]
    lines = text.split("\n")
    i = 0
    while i < len(lines):
        line = lines[i]
        code = strip_line(line, block)
        trimmed = code.lstrip()
        if trimmed.startswith("#"):
            d = COND_LINE.match(trimmed)
            if d:
                word = d.group(1)
                if word in ("if", "ifdef", "ifndef"):
                    pp_depth.append(depth)
                elif word in ("elif", "else") and pp_depth:
                    depth = pp_depth[-1]
                elif word == "endif" and pp_depth:
                    pp_depth.pop()
            out.append(line)
            i += 1
            continue
        if UNIFORM_WORD.match(code) and not any(ch in code for ch in ";{}"):
            acc = [code]
            raw_acc = [line]
            while i + 1 < len(lines):
                i += 1
                next_line = lines[i]
                next_code = strip_line(next_line, block)
                acc.append(next_code)
                raw_acc.append(next_line)
                if ";" in next_code:
                    break
            code = " ".join(acc)
            line = "\n".join(raw_acc)
        braces = code.count("{") - code.count("}")
        is_uniform = bool(UNIFORM_WORD.match(code))
        if depth == 0 or is_uniform:
            parts = line_statements(code)
            if parts:
                def _rw_part(st):
                    st_allow = depth == 0 or bool(UNIFORM_WORD.match(st))
                    if not st_allow or kept(st, own):
                        return st
                    rep = rewrite(st, st, fragment, supplied, vs_out, ps, param_vars, seen_param_vars, macros, zeroed, r, sky, main_out, sky_lanes)
                    return st if rep is None else rep
                new = "\n".join(_rw_part(st) for st in parts)
            else:
                new = None if kept(code, own) else rewrite(code, line, fragment, supplied, vs_out, ps, param_vars, seen_param_vars, macros, zeroed, r, sky, main_out, sky_lanes)
            if r.refused:
                return text
            if new is not None:
                out.append(new)
                depth = max(depth + braces, 0)
                i += 1
                continue
        out.append(line)
        depth = max(depth + braces, 0)
        i += 1
    if zeroed:
        r.notes.append(f"reads {', '.join(zeroed)}, which its vertex half does not write -- held at zero" if fragment
                       else f"reads the attribute(s) {', '.join(zeroed)}, which no arena stream carries -- held at zero")
    return "\n".join(out) + "\n"


def indexed(text, use, call):
    out, pos = [], 0
    while True:
        m = use.search(text, pos)
        if not m:
            break
        depth, i = 1, m.end()
        while i < len(text) and depth > 0:
            depth += 1 if text[i] == "[" else -1 if text[i] == "]" else 0
            i += 1
        if depth != 0:
            break
        out.append(text[pos:m.start()] + call + text[m.end():i - 1] + ")")
        pos = i
    out.append(text[pos:])
    return "".join(out)


def keeps_alpha(flat, at):
    depth, last, i = 1, -1, at
    while i < len(flat) and depth > 0:
        c = flat[i]
        if c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
        elif c == "," and depth == 1:
            last = i
        i += 1
    return last >= 0 and bool(OWN_ALPHA.match(flat[last + 1:i - 1]))


def writes_alpha(flat):
    for m in ALPHA_WRITE.finditer(flat):
        if not OPENER_RHS.match(flat, m.end()) and not keeps_alpha(flat, m.end()):
            return True
    return bool(SWIZZLE_ALPHA.search(flat))


def blank(text):
    """Comments blanked to spaces, newlines kept: same length, same offsets (ContentStage.Blank)."""
    return COMMENTS.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)


def matching(b, open_at):
    depth = 0
    for i in range(open_at, len(b)):
        if b[i] == "{":
            depth += 1
        elif b[i] == "}":
            depth -= 1
            if depth == 0:
                return i
    return -1


SHADOW_NAME = "cxOwnFragmentColor"
SHADOWED = "FragmentColor"
# Mirrors VanillaShader.FragOut: the fragment outputs the engine's GLSL writes.
FRAG_OUT = re.compile(r"\bgl_FragColor\b|\bgl_FragData\s*\[\s*0\s*\]")
SHADOW_TYPES = r"(?:[biu]?vec[234]|float|int|uint|bool|mat[234])"
SHADOW_DECL = re.compile(r"(?:\b" + SHADOW_TYPES + r"\s+|,\s*)" + SHADOWED + r"\b(?=\s*[=;,)\[])")
DECL_STATEMENT = re.compile(r"^\s*(?:(?:const|highp|mediump|lowp)\s+)*" + SHADOW_TYPES + r"\s+\w")


def to_working_colour(text, target=None):
    """Mirrors ContentStage.ToWorkingColour: the fragment output written to target (or global FragmentColor),
    the stage's own local or parameter of that name renamed first."""
    return FRAG_OUT.sub(target or SHADOWED, unshadow(text))


def unshadow(text):
    """Mirrors ContentStage.Unshadow: a local or parameter named FragmentColor renamed through its scope, so the
    gl_FragColor rename cannot land on it; text whose braces do not balance comes back unchanged."""
    b = blank(text)
    if b.count("{") != b.count("}"):
        return text
    scopes = []
    for m in SHADOW_DECL.finditer(b):
        if b[m.start()] == "," and not in_declaration(b, m.start()):
            continue
        found = shadow_scope(b, m.start())
        if found is None:
            continue
        end, param = found
        name = m.end() - len(SHADOWED)
        scopes += [(name, name), (name if param else declarator_end(b, name), end)]
    if not scopes:
        return text
    out, cursor = [], 0
    for u in re.finditer(r"(?<!\.)\b" + SHADOWED + r"\b", b):
        if any(f <= u.start() <= t for f, t in scopes):
            out.append(text[cursor:u.start()] + SHADOW_NAME)
            cursor = u.end()
    return "".join(out) + text[cursor:]


def in_declaration(b, comma):
    """Mirrors ContentStage.InDeclaration: the comma separates two names of one declaration, not two arguments."""
    start = max(b.rfind(";", 0, comma), b.rfind("{", 0, comma), b.rfind("}", 0, comma)) + 1
    head = b[start:comma]
    return bool(DECL_STATEMENT.match(head)) and head.count("(") == head.count(")")


def struct_body(b, open_at):
    """Mirrors ContentStage.StructBody: the brace opens a struct's members, not a block."""
    return bool(re.search(r"\bstruct\s+\w+\s*$", b[:open_at]))


def declarator_end(b, name):
    """Mirrors ContentStage.DeclaratorEnd: the comma or semicolon ending the declarator, where the local comes into scope."""
    depth = 0
    for i in range(name, len(b)):
        c = b[i]
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif depth == 0 and c in ",;":
            return i
    return len(b)


def shadow_scope(b, at):
    """Mirrors ContentStage.ShadowScope: the brace closing the declaration's block, or its function's body for a
    parameter; None for a global or a prototype's parameter."""
    opens, paren = [], 0
    for i, c in enumerate(b[:at]):
        if c == "{":
            opens.append(i)
        elif c == "}" and opens:
            opens.pop()
        elif not opens and c == "(":
            paren += 1
        elif not opens and c == ")":
            paren -= 1
    if opens:
        return None if struct_body(b, opens[-1]) else (matching(b, opens[-1]), False)
    if paren <= 0:
        return None
    close, depth = at, paren
    while close < len(b) and depth > 0:
        depth += 1 if b[close] == "(" else -1 if b[close] == ")" else 0
        close += 1
    body = close
    while body < len(b) and b[body].isspace():
        body += 1
    return (matching(b, body), True) if body < len(b) and b[body] == "{" else None


def skip(b, s, e):
    while s < e:
        while s < e and b[s].isspace():
            s += 1
        if s >= e or b[s] != "#":
            return s
        while s < e and b[s] != "\n":
            s += 1
    return s


def statements(b, frm, to):
    out, depth, paren, start = [], 0, 0, frm
    for i in range(frm, to):
        c = b[i]
        if c == "(":
            paren += 1
        elif c == ")":
            paren -= 1
        elif c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0 and paren == 0:
                out.append((skip(b, start, i + 1), i + 1)); start = i + 1
        elif c == ";" and depth == 0 and paren == 0:
            out.append((skip(b, start, i + 1), i + 1)); start = i + 1
    return out


def edits_after(b, frm, to):
    tail = HAND_OFF.sub("", b[frm:to])
    tail = re.sub(r"^[ \t]*#[^\n]*", "", tail, flags=re.M)
    return len(tail.strip(" \t\r\n;{}")) > 0


PURE_CALLS = {"if", "float", "int", "bool", "vec2", "vec3", "vec4", "mat3", "mat4", "texture", "texture2D", "clamp", "min", "max",
              "dot", "mix", "step", "smoothstep", "abs", "pow", "sqrt", "exp", "length", "normalize", "floor", "fract", "sin", "cos"}


# Mirrors ContentStage.HandOff: the hand-off to gl_FragColor, which the rename makes the colour assigned to itself.
HAND_OFF = re.compile(r"\bFragmentColor\s*=\s*FragmentColor\s*;")


def alpha_only(post):
    """Mirrors ContentStage.AlphaOnly."""
    held = HAND_OFF.sub("", post)
    held = re.sub(r"\bFragmentColor\s*=\s*vec4\s*\(\s*FragmentColor\s*\.\s*rgb\s*,", "cxHeld = vec4(", held)
    held = re.sub(r"\bFragmentColor\s*\.\s*a\b", "cxHeld", held)
    if re.search(r"\bFragmentColor\b", held):
        return False
    local = set(re.findall(r"\b(?:float|int|uint|bool|vec[234]|mat[234])\s+([A-Za-z_]\w*)", held)) | {"cxHeld"}
    return all(n in local for n in re.findall(r"([A-Za-z_]\w*)(?:\s*\.\s*\w+|\s*\[[^\]]*\])?\s*[-+*/]?=(?!=)", held)) \
        and all(n in PURE_CALLS for n in re.findall(r"([A-Za-z_]\w*)\s*\(", held))


FRAG_COLOR_USE = re.compile(r"(?<!\.)\b" + SHADOWED + r"\b")
FN_DEF_HEADER = re.compile(r"^[ \t]*(?:(?:lowp|mediump|highp)\s+)?[A-Za-z_]\w*\s+([A-Za-z_]\w*)\s*\(([^)]*)\)\s*\{", re.M)
COND_DIRECTIVE = re.compile(r"^[ \t]*#[ \t]*(?:if|ifdef|ifndef|elif|else|endif)\b", re.M)
TOP_CALL_OPEN = re.compile(r"^([A-Za-z_]\w*)\s*\(")
OUT_VEC4_PARAM = re.compile(r"^\s*(?:in)?out\s+(?:(?:lowp|mediump|highp)\s+)?vec4\s+([A-Za-z_]\w*)\s*$")
VEC4_OPEN = re.compile(r"^vec4\s*\(")
RETURN_WORD = re.compile(r"\breturn\b")
CALL_NAME = re.compile(r"([A-Za-z_]\w*)\s*\(")


def split_top_commas(text):
    out, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif c == "," and depth == 0:
            out.append(text[start:i].strip())
            start = i + 1
    out.append(text[start:].strip())
    return out


def top_level_functions(b):
    depths, depth = [0] * len(b), 0
    for i, c in enumerate(b):
        depths[i] = depth
        if c == "{":
            depth += 1
        elif c == "}" and depth > 0:
            depth -= 1
    fns = {}
    for m in FN_DEF_HEADER.finditer(b):
        if depths[m.start()] != 0:
            continue
        name = m.group(1)
        if name == PRE_FN or KEYWORD.match(name):
            continue
        op = m.end() - 1
        close = matching(b, op)
        if close < 0:
            continue
        ps = split_top_commas(m.group(2))
        if len(ps) == 1 and (not ps[0] or ps[0] == "void"):
            ps = []
        fns.setdefault(name, []).append((ps, b[op + 1:close]))
    return fns


def reads_global_fc(fn_name, fns, seen):
    if fn_name in ("ApplyStandardShader", "SetupStandardShaderInputs"):
        return True
    if fn_name in seen:
        return False
    seen.add(fn_name)
    for _, body in fns.get(fn_name, ()):
        if FRAG_COLOR_USE.search(body):
            return True
        for m in CALL_NAME.finditer(body):
            callee = m.group(1)
            if not KEYWORD.match(callee) and reads_global_fc(callee, fns, seen):
                return True
    return False


def calls_fragment_reader(span, fns):
    seen = set()
    for m in CALL_NAME.finditer(span):
        name = m.group(1)
        if not KEYWORD.match(name) and reads_global_fc(name, fns, seen):
            return True
    return False


def top_call(st):
    m = TOP_CALL_OPEN.match(st)
    if not m:
        return None
    fn_name = m.group(1)
    if KEYWORD.match(fn_name):
        return None
    op = m.end() - 1
    depth, i = 1, op + 1
    while i < len(st) and depth > 0:
        depth += 1 if st[i] == "(" else -1 if st[i] == ")" else 0
        i += 1
    if depth != 0 or st[i:].strip() != ";":
        return None
    inside = st[op + 1:i - 1].strip()
    return fn_name, ([] if not inside else split_top_commas(inside))


def is_opaque_vec4_rhs(rhs):
    m = VEC4_OPEN.match(rhs)
    if not m:
        return False
    op = m.end() - 1
    depth, i = 1, op + 1
    while i < len(rhs) and depth > 0:
        depth += 1 if rhs[i] == "(" else -1 if rhs[i] == ")" else 0
        i += 1
    if depth != 0 or i != len(rhs):
        return False
    return bool(OPENER_RHS.match(rhs, op + 1) or keeps_alpha(rhs, op + 1))


def alters_target_alpha(st, target):
    esc = re.escape(target)
    if re.search(rf"(?<!\.)\b{esc}\s*\.\s*[rgbaxyzw]*[aw][rgbaxyzw]*\s*[-+*/]?=(?!=)", st):
        return True
    am = re.search(rf"(?<!\.)\b{esc}\s*=(?!=)\s*(.+);\s*$", st, re.S)
    return bool(am and not is_opaque_vec4_rhs(am.group(1).strip()))


def overwrites_target(body, target, fns, is_global_fc):
    if COND_DIRECTIVE.search(body):
        return False, False
    code = HAND_OFF.sub("", body) if is_global_fc else body
    stmts = statements(code, 0, len(code))
    target_use = FRAG_COLOR_USE if is_global_fc else re.compile(r"(?<!\.)\b" + re.escape(target) + r"\b")
    target_assign = re.compile(r"^" + re.escape(target) + r"\s*=(?!=)\s*(.+);\s*$", re.S)
    written = cuts_alpha = False
    for s, e in stmts:
        st = code[s:e].strip()
        if not st or st == ";":
            continue
        if not written:
            am = target_assign.match(st)
            if am:
                rhs = am.group(1).strip()
                if target_use.search(rhs) or (not is_global_fc and FRAG_COLOR_USE.search(rhs)) or calls_fragment_reader(rhs, fns):
                    return False, False
                cuts_alpha = not is_opaque_vec4_rhs(rhs)
                written = True
                continue
            if is_global_fc:
                tc = top_call(st)
                if tc is not None:
                    fn_name, args = tc
                    fc_idx, arg_bad = -1, False
                    for idx, a in enumerate(args):
                        at = a.strip()
                        if at == SHADOWED:
                            if fc_idx >= 0:
                                arg_bad = True
                                break
                            fc_idx = idx
                        elif FRAG_COLOR_USE.search(at) or calls_fragment_reader(at, fns):
                            arg_bad = True
                            break
                    if fc_idx >= 0:
                        if arg_bad or fn_name not in fns:
                            return False, False
                        matched, any_cuts = 0, False
                        for ps, ov_body in fns[fn_name]:
                            if len(ps) != len(args):
                                continue
                            matched += 1
                            pm = OUT_VEC4_PARAM.match(ps[fc_idx])
                            if not pm or FRAG_COLOR_USE.search(ov_body) or calls_fragment_reader(ov_body, fns):
                                return False, False
                            ov_ok, ov_cuts = overwrites_target(ov_body, pm.group(1), fns, False)
                            if not ov_ok:
                                return False, False
                            any_cuts = any_cuts or ov_cuts
                        if matched == 0:
                            return False, False
                        cuts_alpha = any_cuts
                        written = True
                        continue
            if (RETURN_WORD.search(st) or target_use.search(st)
                    or (not is_global_fc and FRAG_COLOR_USE.search(st))
                    or calls_fragment_reader(st, fns)):
                return False, False
        elif alters_target_alpha(st, target):
            cuts_alpha = True
    return written, cuts_alpha


def overwrites_colour(post, whole_blank):
    """Mirrors ContentStage.OverwritesColour."""
    return overwrites_target(post, SHADOWED, top_level_functions(whole_blank), True)


def lights_inline(text, b):
    """Mirrors cx_core's lights_inline: the stage calls the engine's ComputeLighting itself and defines none."""
    return bool(re.search(r"\bComputeLighting\s*\(", b)) and "ComputeLighting" not in FN_DEF.findall(COMMENTS.sub(" ", text))


# Mirrors cx_core's inline_lighting: the macros the environment decides ahead of a stage's own text (None = undefined).
LIT_HOST = {"FRAGMENT_LIGHTING": 1, "GAMMA_CORRECTION": 1, "SHADER_TYPE": 2, "SHADER_DEBUG_MODE": 0, "LIGHTING": 0,
            "COLOR_CORRECTION_TYPE": None}
LIT_NO_OPS = ("ApplyKeyhole", "ApplyFog", "ApplyDebugModeOutput")
LIT_OPS = (("||", 1), ("&&", 2), ("==", 3), ("!=", 3), ("<=", 4), (">=", 4), ("<", 4), (">", 4), ("+", 5), ("-", 5))
NO, MAYBE, YES = 0, 1, 2


def lit_tri(v):
    return MAYBE if v is None else YES if v else NO


def lit_eval(text, macros):
    """An #if expression's value, None where the text does not settle it. macros: name -> int, None (undefined) or
    "opaque"/"unknown"."""
    at = 0

    def skip():
        nonlocal at
        while at < len(text) and text[at].isspace():
            at += 1

    def eat(s):
        nonlocal at
        skip()
        if not text.startswith(s, at):
            return False
        at += len(s)
        return True

    def word():
        nonlocal at
        skip()
        m = re.compile(r"[A-Za-z0-9_]*").match(text, at)
        at = m.end()
        return m.group(0)

    def binary(least, depth):
        nonlocal at
        if depth > 32:
            raise ValueError
        a = unary(depth)
        while True:
            skip()
            hit = next(((o, lv) for o, lv in LIT_OPS if text.startswith(o, at)), None)
            if hit is None or hit[1] < least:
                return a
            at += len(hit[0])
            b = binary(hit[1] + 1, depth + 1)
            if hit[0] in ("||", "&&"):
                t = (max if hit[0] == "||" else min)(lit_tri(a), lit_tri(b))
                a = None if t == MAYBE else int(t == YES)
            elif a is None or b is None:
                a = None
            else:
                a = int({"==": a == b, "!=": a != b, "<=": a <= b, ">=": a >= b, "<": a < b, ">": a > b,
                         "+": a + b, "-": a - b}[hit[0]])

    def unary(depth):
        if eat("("):
            v = binary(1, depth + 1)
            if not eat(")"):
                raise ValueError
            return v
        if eat("!"):
            v = binary(6, depth + 1)
            return None if v is None else int(v == 0)
        if eat("-"):
            v = binary(6, depth + 1)
            return None if v is None else -v
        w = word()
        if not w:
            raise ValueError
        if w[0].isdigit():
            return int(w)
        if w == "defined":
            paren = eat("(")
            m = macros.get(word(), "unknown")
            if paren and not eat(")"):
                raise ValueError
            return None if m == "unknown" else int(m is not None)
        m = macros.get(w, "unknown")
        return 0 if m is None else m if isinstance(m, int) else None

    try:
        v = binary(1, 1)
        skip()
        return v if at == len(text) else None
    except ValueError:
        return None


def lit_compile(b):
    """The text that may be compiled, the text that surely is, and its live #define lines; None on unbalanced conditionals."""
    macros, frames, cur, may, sure, defines, cont = dict(LIT_HOST), [], YES, [], [], [], False
    for line in b.splitlines(keepends=True):
        body = line.rstrip()
        d = body.lstrip()
        part = cont or d.startswith("#")
        gap = re.sub(r"[^\n]", " ", line)
        may.append(line if cur != NO and not part else gap)
        sure.append(line if cur == YES and not part else gap)
        if not part:
            continue
        was, cont = cont, body.endswith("\\")
        if was:
            defines.append(line)
            continue
        w, rest = re.match(r"#\s*(\w*)(.*)$", d, re.S).groups()
        rest = rest.strip()
        name = re.match(r"\w*", rest).group(0)
        value = rest[len(name):]
        if w in ("if", "elif"):
            on = MAYBE if cont else lit_tri(lit_eval(rest, macros))
        elif w in ("ifdef", "ifndef"):
            m = macros.get(name, "unknown")
            has = MAYBE if m == "unknown" else NO if m is None else YES
            on = has if w == "ifdef" else YES - has
        if w in ("if", "ifdef", "ifndef"):
            frames.append([cur, on])
            cur = min(cur, on)
        elif w in ("elif", "else", "endif"):
            if not frames:
                return None
            around, taken = frames[-1]
            if w == "endif":
                frames.pop()
                cur = around
            else:
                on = on if w == "elif" else YES
                cur = min(around, YES - taken, on)
                frames[-1][1] = max(taken, on)
        elif w in ("define", "undef") and cur != NO:
            if cur == MAYBE:
                macros[name] = "unknown"
            elif w == "undef":
                macros[name] = None
            elif cont or not value.strip() or value.startswith("("):
                macros[name] = "opaque"
            else:
                v = lit_eval(value, macros)
                macros[name] = "opaque" if v is None else v
            defines.append(line)
    return None if frames else ("".join(may), "".join(sure), "".join(defines))


def lit_statements(body):
    st = statements(body, 0, len(body))
    return None if body[st[-1][1] if st else 0:].strip() else [body[s:e].strip() for s, e in st]


def lit_unlit_expr(e):
    depth = 0
    for c in e:
        depth += (c == "(") - (c == ")")
        if depth < 0:
            return False
    return all(re.match(r"\.a(?!\w)", after) for after in e.split(SHADOWED)[1:])


def only_adds_after_lighting(b):
    """Mirrors cx_core's only_adds_after_lighting."""
    c = lit_compile(b)
    if c is None:
        return False
    may, sure, defines = c
    host = ("RevertColorSpace", "ApplyColorSpace") + LIT_NO_OPS
    if set(re.findall(r"\w+", defines)) & {SHADOWED, "ComputeLighting", "return", *host} or set(FN_DEF.findall(may)) & set(host):
        return False
    named = lambda text, name: sum(m.group(1) == name for m in CALL_NAME.finditer(text))
    if named(may, "ComputeLighting") != 1 or named(sure, "ComputeLighting") != 1:
        return False
    head = re.search(r"\bvoid\s+" + PRE_FN + r"\s*\(\s*\)", may)
    op = may.find("{", head.end()) if head else -1
    close = matching(may, op) if op >= 0 else -1
    if close < 0:
        return False
    main, fns = may[op + 1:close], top_level_functions(may)
    stmts = lit_statements(main)
    if stmts is None:
        return False

    def lights(st):
        t = top_call(st)
        return t is not None and t[0] == "ComputeLighting" and len(t[1]) == 2 and t[1][0] == SHADOWED

    at = next((i for i, st in enumerate(stmts) if lights(st)), -1)
    bodies = [main]
    if at >= 0:
        after = stmts[at + 1:]
    else:
        for at, st in enumerate(stmts):
            t = top_call(st)
            if t and len(fns.get(t[0], ())) == 1 and named(fns[t[0]][0][1], "ComputeLighting") == 1:
                break
        else:
            return False
        if named(may, t[0]) != 2 or named(sure, t[0]) != 2 or any(FRAG_COLOR_USE.search(a) for a in t[1]):
            return False
        inner = lit_statements(fns[t[0]][0][1])
        call = next((i for i, st in enumerate(inner or ()) if lights(st)), -1)
        if call < 0:
            return False
        after = inner[call + 1:] + stmts[at + 1:]
        bodies.append(fns[t[0]][0][1])
    if any(RETURN_WORD.search(x) for x in bodies):
        return False
    display = False
    for st in after:
        if calls_fragment_reader(st, fns):
            return False
        if not FRAG_COLOR_USE.search(st):
            continue
        s = re.sub(r"\s+", "", st)
        if not s.endswith(";"):
            return False
        s = s[:-1]
        if s == "FragmentColor=FragmentColor" or s in {f"{n}({a})" for n in LIT_NO_OPS for a in (SHADOWED, SHADOWED + ".rgb")}:
            continue
        if s in ("FragmentColor.rgb=RevertColorSpace(FragmentColor.rgb)", "FragmentColor=RevertColorSpace(FragmentColor)"):
            if display:
                return False
            display = True
            continue
        vec = "FragmentColor=vec4(FragmentColor.rgb,"
        if s.startswith("FragmentColor.rgb+="):
            ok = not display and lit_unlit_expr(s[len("FragmentColor.rgb+="):])
        elif s.startswith(vec) and s.endswith(")"):
            ok = lit_unlit_expr(s[len(vec):-1])
        else:
            ok = s.startswith("FragmentColor.a=") and lit_unlit_expr(s[len("FragmentColor.a="):])
        if not ok:
            return False
    return display


def lit_at_own_call(text, head, adds):
    """Mirrors cx_core's lit_at_own_call."""
    run = "CX_LIT_ADDS" if adds else "CX_LIT_SURFACE"
    post = "    FragmentColor.a = cxConLit.a;\n" if adds else f"    CxConLitReplay();\n    {RUN_FN}();\n"
    return (text[:head.start()] + f"void {RUN_FN}()" + text[head.end():]
            + f"\nvoid {PRE_FN}()\n{{\n    CxConLitBegin({run});\n    {RUN_FN}();\n    CxConLitEnd();\n}}\n"
            + f"void {POST_FN}()\n{{\n{post}}}\n")


def split_main(text, r):
    """Mirrors ac_split_main (cx_core, alloy::core::content_stage)."""
    head = re.search(r"\bvoid\s+" + PRE_FN + r"\s*\(\s*\)", text)
    if not head:
        return text
    b = blank(text)
    op = b.find("{", head.end())
    close = matching(b, op) if op >= 0 else -1
    if close < 0:
        r.refused = "its main() has no closing brace"
        return text
    b0 = op + 1
    stmts = statements(b, b0, close)
    apply = apply_end = -1
    for s, e in stmts:
        m = APPLY_CALL.match(b, s, e)
        if m and len(b[s:e].rstrip()) == m.end() - m.start():
            apply, apply_end = s, e
            break
    calls = bool(APPLY_ANY.search(b, b0, close))
    if apply < 0 and calls:
        if edits_after(b, APPLY_ANY.search(b, b0, close).end(), close):
            r.notes.append("edits its colour after an ApplyStandardShader() it makes inside a block, which under Alloy "
                           "lands on the surface colour before the lighting")
        return text
    if apply >= 0 and not edits_after(b, apply_end, close):
        return text
    post_from = apply_end if apply >= 0 else b0
    pre_to = apply if apply >= 0 else b0
    r.post = True
    if apply < 0 and lights_inline(text, b):
        adds = only_adds_after_lighting(b)
        r.alpha_post = adds
        if adds:
            r.caps.add("SELFILLUM")
        r.sets_alpha = adds or writes_alpha(b[b0:close])
        r.notes.append("calls ComputeLighting() itself: Alloy lights it at that call, and "
                       + ("what it adds after it is its self-illumination" if adds
                          else "its main() runs twice to edit the lit colour"))
        return lit_at_own_call(text, head, adds)
    r.alpha_post = apply >= 0 and alpha_only(b[post_from:close])
    unlit_cuts = False
    if apply >= 0 and not r.alpha_post and not r.reads_lights and not r.writes_depth:
        r.unlit_post, unlit_cuts = overwrites_colour(b[post_from:close], b)
    r.sets_alpha = r.alpha_post or r.unlit_post or writes_alpha(b[post_from:close])
    if unlit_cuts:
        r.cuts = True
    if apply < 0:
        r.notes.append("never calls ApplyStandardShader(), so it lights itself: its colour is drawn as it leaves it")
    hoist, used = [], set(re.findall(r"(?<![.\w])[A-Za-z_]\w*", b[post_from:close]))
    pre, at = [], b0
    for s, e in stmts:
        if e > pre_to:
            break
        d = LOCAL_DECL.match(b, s, e)
        if not d or KEYWORD.match(d.group(2)) or len(b[s:e].rstrip()) != d.end() - d.start():
            continue
        decls = list(items(d.group(3)))
        if not any(n in used for n, _, _ in decls):
            continue
        pre.append(text[at:d.start()])
        keep = []
        for n, a, init in decls:
            if n not in used:
                keep.append(n + (a or "") + (" = " + init if init is not None else ""))
                continue
            hoist.append((d.group(2), n, a))
            if init is not None:
                pre.append(f"cxHoist_{n} = {init}; ")
        if keep:
            pre.append(d.group(1) + d.group(2) + " " + ", ".join(keep) + ";")
        at = d.end()
    pre.append(text[at:pre_to])
    pre_text, post = "".join(pre), text[post_from:close]
    for _, n, _ in hoist:
        word = re.compile(r"(?<![.\w])" + re.escape(n) + r"\b")
        pre_text = word.sub("cxHoist_" + n, pre_text)
        post = word.sub("cxHoist_" + n, post)
    return (text[:head.start()] + "".join(f"{ty} cxHoist_{n}{a or ''};\n" for ty, n, a in hoist)
            + f"void {PRE_FN}()\n{{" + pre_text + "\n}\n" + f"void {POST_FN}()\n{{" + post + "\n}" + text[close + 1:])


def stock_shaped(text, fragment):
    """Mirrors ContentStage.StockShaped."""
    code = COMMENTS.sub(" ", text)
    for n in re.findall(r'^[ \t]*#[ \t]*include[ \t]+"([^"]+)"', code, re.M):
        n = n.lower()
        if n not in ("inc_standard", "inc_scriptable") and n not in DROPPED:
            return False
    code = re.sub(r"^[ \t]*#[^\n]*", " ", code, flags=re.M)
    m = re.match(r"^\s*void\s+main\s*\(\s*(?:void)?\s*\)\s*\{(.*)\}\s*$", code, re.S)
    if not m:
        return False
    for s in m.group(1).split(";"):
        st = re.sub(r"\s+", "", s)
        if not st or st == "ApplyStandardShader()":
            continue
        if not fragment:
            return False
        if st in ("SetupStandardShaderInputs()", "FragmentColor=vec4(1.0)", "FragmentColor=vec4(1)",
                  "FragmentColor=COLOR_WHITE", "gl_FragColor=FragmentColor"):
            continue
        return False
    return True


def sky_wrapper(has_params):
    return (f"void {SKY_MAIN_FN}()\n{{\n"
            + ("    CxConInitParams();\n" if has_params else "")
            + f"    {SKY_BODY_FN}();\n}}\n")


def fragment_wrapper(r, has_params):
    w = ("void CxContentBody()\n{\n    cxConUV = CxHostUV;\n    cxConRow = CxContentRow(vDraw);\n"
         + ("    CxConInitParams();\n" if has_params else "")
         + ("    cxContentFragDepth = -1.0;\n" if r.writes_depth else "")
         + ("    CxConFillLights();\n" if r.reads_lights else "")
         + "".join(f"    {seed}\n" for _, _, define, seed in CX_CAPS if seed and define in r.caps)
         + "    fEnvMapLevel = CxHostMat.z;\n    fOcclusion = 1.0;\n"
         + "    mat3 cxConViewR = mat3(m_view);\n"
         + "    vFragmentNormal = cxConViewR * vFragmentNormal;\n"
         + "    vSurfaceNormal = cxConViewR * vSurfaceNormal;\n"
         + "    vViewToSurface_n = cxConViewR * vViewToSurface_n;\n"
         + f"    {PRE_FN}();\n"
         + "    mat3 cxConViewInvR = mat3(m_view_inv);\n"
         + "    vFragmentNormal = cxConViewInvR * vFragmentNormal;\n"
         + "    vSurfaceNormal = cxConViewInvR * vSurfaceNormal;\n"
         + "    vViewToSurface_n = cxConViewInvR * vViewToSurface_n;\n"
         + "    fSpecularity = MATERIAL_SPECULARITY_VALUE;\n"
         + "    fRoughness = MATERIAL_ROUGHNESS_VALUE;\n    fMetallicness = MATERIAL_METALLICNESS_VALUE;\n"
         + "    SpecularColor = MATERIAL_SPECULAR_COLOR_VALUE;\n}\n")
    if r.post:
        w += ("vec4 CxHostPost(vec4 c)\n{\n    FragmentColor = vec4(RevertColorSpace(c.rgb), c.a);\n"
              + "    mat3 cxConViewR = mat3(m_view);\n"
              + "    vFragmentNormal = cxConViewR * vFragmentNormal;\n"
              + "    vSurfaceNormal = cxConViewR * vSurfaceNormal;\n"
              + "    vViewToSurface_n = cxConViewR * vViewToSurface_n;\n"
              + f"    {POST_FN}();\n"
              + "    mat3 cxConViewInvR = mat3(m_view_inv);\n"
              + "    vFragmentNormal = cxConViewInvR * vFragmentNormal;\n"
              + "    vSurfaceNormal = cxConViewInvR * vSurfaceNormal;\n"
              + "    vViewToSurface_n = cxConViewInvR * vViewToSurface_n;\n"
              + "    return vec4(ApplyColorSpace(FragmentColor.rgb), FragmentColor.a);\n}\n")
    return w


def vertex_wrapper(sky=False, has_params=False):
    view_setup = ("    cxConV = CxConView(-uEyePos);\n    cxConVInv = CxConView(uEyePos);\n" if sky else
                  "#if defined(CX_CAST) || defined(CX_CAST_LAYER)\n"
                  "    cxConV = CxConView(-uEyePos);\n    cxConVInv = CxConView(uEyePos);\n"
                  "#else\n"
                  "    cxConV = uCapture == 0 ? uEngView : CxConView(-uEyePos);\n"
                  "    cxConVInv = uCapture == 0 ? uEngViewInv : CxConView(uEyePos);\n"
                  "#endif\n")
    return ("bool CxHostVertex(CxDraw d, int id, int bb)\n{\n"
            "    cxConD = d;\n    cxConDraw = id;\n    cxConBone = bb;\n    cxConRow = CxContentRow(id);\n"
            + ("    CxConInitParams();\n" if has_params else "")
            + view_setup
            + "    cxConVpGl = CxConUnfoldVp(cxVP);\n"
            "    cxConMv = cxConV * d.model;\n"
            "    cxConMvp = cxConVpGl * d.model;\n"
            "    cxConProj = cxConVpGl * cxConVInv;\n"
            "    vPosView = (cxConV * vec4(vWorld, 1.0)).xyz;\n    vPosWorld = vWorld;\n"
            "    vVertexNormal = mat3(cxConV) * vNrm;\n    vVertexTangent = mat3(cxConV) * cxTanW;\n    fTextureHandedness = aTangent.w;\n"
            "    vVertexTexCoords = vUV;\n"
            "#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)\n"
            "    float cxZBefore = gl_Position.z, cxWBefore = gl_Position.w;\n"
            "    float cxGlZ = cxWBefore - 2.0 * cxZBefore;\n"
            "    gl_Position.z = cxGlZ;\n"
            "#endif\n"
            f"    {VERTEX_FN}();\n"
            "#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)\n"
            "    if (gl_Position.z != cxGlZ || gl_Position.w != cxWBefore)\n"
            "        gl_Position.z = 0.5 * (gl_Position.w - gl_Position.z);\n"
            "    else\n"
            "        gl_Position.z = cxZBefore;\n"
            "#endif\n"
            "    vWorld = (cxConVInv * vec4(vPosView, 1.0)).xyz;\n"
            "    vNrm = mat3(cxConVInv) * vVertexNormal;\n"
            "    vec3 tanW = mat3(cxConVInv) * vVertexTangent;\n"
            "    vec3 b = cross(vNrm, tanW) * fTextureHandedness;\n"
            "    vTan = vec4(d.rot.x * tanW - d.rot.y * b, fTextureHandedness);\n"
            "    vUV = vVertexTexCoords;\n"
            "    vDepth = gl_Position.w;\n"
            "    return true;\n}\n")


# Mirrors ContentStage.OwnPrefix: a function the stage defines that the program already defines ahead of the region.
OWN_PREFIX = "CxConOwn_"


def translate(resref, fragment, chain, env, vanilla_defs, vanilla_env_fs, std_text, ahead="", build=(8193, 37), vertex=None,
              partner="", sky=False):
    r = Result()
    stage = chain(resref)
    if stage is None:
        r.refused = f"{resref}.shd is not in the resource chain"
        return r
    text, missing = resolve(stage, chain, std_text, [resref.lower()], 0, [0])
    if text is None:
        r.refused = missing
        return r
    text = FB_DEPTH_READ.sub(lambda m: "CxGlDepthLod(texFBDepth," if m.group(1) == "textureLod"
                             else "CxGlDepthFetch(texFBDepth," if m.group(1) == "texelFetch"
                             else "CxGlDepth(texFBDepth,", DIRECTIVE.sub("", text))
    text = stage_branch(text, fragment)
    cx = defined_cx(env + "\n" + (vanilla_defs if vanilla_defs else ahead))
    if fragment:
        text = alloy_branch(text, cx)
    if not MAIN_FN.search(text):
        r.refused = f"{resref}.shd has no void main() to run"
        return r
    own_text, _ = resolve(stage, chain, "", [resref.lower()], 0, [0])
    flat = stage_branch(COMMENTS.sub(" ", own_text or text), fragment)
    if fragment:
        flat = alloy_branch(flat, cx)
    r.reads_plt = bool(re.search(r"\bPLTscheme\b", flat))
    r.reads_lights = fragment and bool(LIGHT_ARRAYS.search(flat))
    if fragment:
        r.cuts = bool(re.search(r"\bdiscard\b|\bAlphaDiscard\s*\(", flat)) or writes_alpha(flat) or bool(OWN_COVERAGE.search(flat))
        kh = KEYHOLE_DEFINE.findall(flat)
        r.no_keyhole = bool(kh) and int(kh[-1]) == 0
        r.caps = used_cx(flat, env, cx)
        r.writes_depth = not sky and bool(FRAG_DEPTH_USE.search(flat))
    supplied = supplied_names(env, vanilla_defs, vanilla_env_fs, ahead)
    undef = []
    if vertex is not None:
        for o in sorted(vertex.outputs):
            if o in supplied:
                supplied.discard(o)
                undef.append(o)
    main_out = fragment and sky and bool(DECLARES_MAIN_OUT.search(ahead))
    text = MAIN_FN.sub(f"void {(SKY_BODY_FN if sky else PRE_FN) if fragment else VERTEX_FN}()", text)
    if fragment:
        text = to_working_colour(text, MAIN_OUT if main_out else None)
    if fragment and not sky:
        text = TEX_UNIT0_READ.sub("CxTexUnit0(", text)
        text = TEX_FBCOLOR_READ.sub("CxTexFBColor(", text)
        text = TEX_FBCOLOR_LOD_READ.sub("CxTexFBColorLod(", text)
        text = TEX_FBCOLOR_FETCH_READ.sub("CxTexFBColorFetch(", text)
        if r.writes_depth:
            text = FRAG_DEPTH_USE.sub("cxContentFragDepth", text)
    text = PLT_DECL.sub("", text)
    text = indexed(text, PLT_OPEN, "CxPltScheme(vDraw, " if fragment else "CxPltScheme(cxConDraw, ")
    text = BONES_DECL.sub("", text)
    text = indexed(text, BONES_OPEN, "CxConBoneAt(")
    ps = list(vertex.params) if vertex is not None else []
    param_vars = []
    macros = []
    sky_lanes = set() if sky else None
    text = declarations(text, fragment, supplied, vertex.outputs if vertex is not None else None, ps, param_vars, macros, r,
                        own_names(resref, stage, partner, chain), sky, main_out, sky_lanes)
    if r.refused:
        return r
    r.params = ps
    if fragment and not sky:
        text = split_main(text, r)
        if r.refused:
            return r
    ahead_fns = set(FN_DEF.findall(COMMENTS.sub(" ", ahead)))
    for f in [f for f in dict.fromkeys(FN_DEF.findall(COMMENTS.sub(" ", text))) if f in ahead_fns]:
        text = re.sub(rf"\b{f}\b", OWN_PREFIX + f, text)
    guards = set(GUARD.findall(text))
    own = [n for n in dict.fromkeys(OWN_DEFINE.findall(text)) if n not in guards]
    own_set = set(own)
    if own_set:
        text = OWN_DEFINE.sub(lambda m: f"#undef {m.group(1)}\n{m.group(0)}" if m.group(1) in own_set else m.group(0), text)
    fns = list(dict.fromkeys(FN_DEF.findall(COMMENTS.sub(" ", text))))
    env_defs = list(dict.fromkeys(OWN_DEFINE.findall(env)))
    und = lambda names: "".join(f"#undef {n}\n" for n in names)
    sky_uniforms = "".join(f"uniform vec4 cxSkyP{l};\nuniform int cxSkyOn{l};\n" for l in sorted(sky_lanes)) if sky_lanes else ""
    frag_depth_decl = "float cxContentFragDepth = -1.0;\n" if (fragment and not sky and r.writes_depth) else ""
    slot_mask = f"#define CX_CONTENT_SLOT_MASK (~31 | {map_slot_bits(flat)})\n" if (fragment and not sky) else ""
    has_params = bool(param_vars)
    param_decls = "".join(f"{ty} {nm};\n" for ty, nm, _ in param_vars)
    param_init = ("void CxConInitParams()\n{\n" + "".join(f"    {nm} = {ex};\n" for _, nm, ex in param_vars) + "}\n") if has_params else ""
    host = ((f"// ---- content stage {resref}\n" if fragment else f"// ---- content vertex stage {resref}\n")
            + f"#define BUILD_VERSION {build[0]}\n#define BUILD_REVISION {build[1]}\n"
            + slot_mask
            + "".join(f"#define CX_CON_HAS_{f}\n" for f in fns)
            + env + ("" if env.endswith("\n") else "\n") + sky_uniforms + frag_depth_decl
            + und(undef) + param_decls + text + "\n" + param_init
            + (sky_wrapper(has_params) if (fragment and sky) else fragment_wrapper(r, has_params) if fragment else vertex_wrapper(sky, has_params))
            + und(own) + und(env_defs + macros + [f"CX_CON_HAS_{f}" for f in fns])
            + "#undef BUILD_VERSION\n#undef BUILD_REVISION\n")
    if fragment and not sky:
        host += (vanilla_defs + ("" if vanilla_defs.endswith("\n") else "\n")
                 + "#define CX_CONTENT_PROGRAM 1\n"
                 + ("#define CX_CONTENT_OWN_ALPHA 1\n" if (r.cuts or r.sets_alpha) else "")
                 + ("#define CX_CONTENT_POST 1\n" if r.post else "")
                 + ("#define CX_CONTENT_ALPHA_POST 1\n" if r.alpha_post else "")
                 + ("#define CX_CONTENT_UNLIT_POST 1\n" if r.unlit_post else "")
                 + ("#define CX_CONTENT_ENVMAP 1\n" if ENV_STAGE.search(flat) else "")
                 + "".join(f"#define CX_CONTENT_{define} 1\n" for _, _, define, _ in CX_CAPS if define in r.caps)
                 + ("#define CX_CONTENT_FRAGDEPTH 1\n" if r.writes_depth else "")
                 + "bool CxHostSurface(int feat)\n{\n    if (feat < CX_FEAT_CONTENT0) return false;\n"
                 + "    CxContentBody();\n    return true;\n}\n")
    r.host = host
    return r


# --- the shared fixture (ContentStage.SelfCheck holds the same facts) ---------------------------------------
FIXTURE = {
    "cx_fixture": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\n#include "cx_fixinc"\n'
                   "uniform float fScale = 2.0;\nuniform int iMode;\nuniform vec4 vTint;\nuniform vec3 vNever;\n"
                   "uniform sampler2D texUnit3;\nuniform sampler2D texMask;\nvarying float fVertexHeight;\n"
                   "in vec3 vOwnVarying;\nin vec2 vNobody;\nfloat FixHelper(float x) { return x * fScale; }\n"
                   "void main ()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                   "    FragmentColor.rgb *= vTint.rgb * FixHelper(fVertexHeight) + vOwnVarying + vNobody.x;\n"
                   "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, texture2D(texUnit3, vTexCoords).r);\n}\n"),
    "cx_fixinc": "#ifndef FIX_INC\n#define FIX_INC\nfloat FixShared() { return 1.0; }\n#endif\n",
    "cx_fixvs": ('#define SHADER_TYPE 1\n#include "inc_standard"\nuniform float fSway;\nuniform float fScale = 2.0;\n'
                 "uniform highp mat4 m_bones[MAX_NUM_BONES];\n"
                 "out float fVertexHeight;\nvarying vec3 vOwnVarying;\nvarying vec3 vPosView;\n"
                 "void main()\n{\n    ApplyStandardShader();\n    fVertexHeight = (m_m * vPos).z;\n"
                 "    vOwnVarying = (m_bones[int(vIndex.x)] * vPos).xyz * fSway;\n}\n"),
    "cx_fixpost": ('#define KEYHOLING 0\n#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                   "    SetupStandardShaderInputs();\n    float glow = 0.5, other = 1.0;\n    FragmentColor.rgb *= other;\n"
                   "    ApplyStandardShader();\n    FragmentColor.rgb += vec3(glow) * float(numLights);\n"
                   "    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixenv": "#define ENVIRONMENT_MAP 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                 "    SetupStandardShaderInputs();\n    ApplyStandardShader();\n}\n",
    "cx_fixalpha": ('#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n'
                    "    float a = texture2D(texUnit1, vTexCoords.xy).a;\n    ApplyStandardShader();\n"
                    "    gl_FragColor = vec4(FragmentColor.rgb, a);\n}\n"),
    "cx_fixalphacut": ('#include "inc_standard"\nuniform float fCut;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                       "    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                       "    gl_FragColor = vec4(FragmentColor.rgb, texture2D(texUnit3, vTexCoords.xy).r);\n"
                       "    if (gl_FragColor.a < fCut)\n    {\n        discard;\n    }\n}\n"),
    # a skinned part's coverage: the normal map's alpha, cut at the stage's own literal BEFORE the lighting call
    "cx_fixcutpre": ('#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                     "    SetupStandardShaderInputs();\n    float fAlphaFromTexture = texture2D(texUnit1, vTexCoords.xy).a;\n"
                     "    if (fAlphaFromTexture < 0.6)\n    {\n        discard;\n    }\n    ApplyStandardShader();\n"
                     "    gl_FragColor = vec4(FragmentColor.rgb, fAlphaFromTexture);\n}\n"),
    "cx_fixsetsglobal": ('#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n'
                         "    ApplyStandardShader();\n    fRoughness = 0.5;\n    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n"),
    "cx_fixcallshelper": ('#include "inc_standard"\nfloat FixAlpha() { FragmentColor.r = 0.0; return 0.5; }\nvoid main()\n{\n'
                          "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                          "    gl_FragColor = vec4(FragmentColor.rgb, FixAlpha());\n}\n"),
    "cx_fixalphaoflit": ('#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n'
                         "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, FragmentColor.g);\n}\n"),
    "cx_fixnocall": ('#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n'
                     "    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n"),
    "cx_fixpostalpha": ('#include "inc_standard"\nvoid ApplyAreaFlagShader() { FragmentColor.rgb *= 0.9; }\nvoid main()\n{\n'
                        "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                        "    float fAlphaFromTexture = texture2D(texUnit1, vTexCoords.xy).a;\n"
                        "    if (fAlphaFromTexture < 0.2) { discard; }\n    ApplyStandardShader();\n"
                        "    ApplyAreaFlagShader();\n    gl_FragColor = vec4(FragmentColor.rgb, fAlphaFromTexture);\n}\n"),
    "cx_fixinline": ('#define LIGHTING 1\n#define KEYHOLING 1\n#define FOG 1\n#include "inc_standard"\nuniform vec4 slotM;\n'
                     "void ApplyOwnShader(vec3 emission)\n{\n#if LIGHTING == 1\n#if FRAGMENT_LIGHTING == 1\n"
                     "    ComputeLighting(FragmentColor, vFragmentNormal);\n#else\n    FragmentColor *= VertexColor;\n#endif\n#endif\n"
                     "    FragmentColor.rgb += ApplyColorSpace(emission);\n#if KEYHOLING == 1\n    ApplyKeyhole(FragmentColor);\n#endif\n"
                     "    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n#if FOG == 1\n    ApplyFog(FragmentColor);\n#endif\n"
                     "    ApplyDebugModeOutput(FragmentColor);\n}\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                     "    SetupStandardShaderInputs();\n    FragmentColor = vec4(slotM.rgb, 1.0);\n    ApplyOwnShader(vec3(slotM.a));\n"
                     "    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n"),
    "cx_fixinlinegrade": ('#define LIGHTING 1\n#include "inc_standard"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                          "    SetupStandardShaderInputs();\n    FragmentColor = vec4(slotM.rgb, 1.0);\n"
                          "    ComputeLighting(FragmentColor, vFragmentNormal);\n    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n"
                          "    FragmentColor.rgb *= 0.5;\n    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n"),
    "cx_fixwhole": "void main()\n{\n    gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n",
    "cx_fixshadowlocal": "#include \"inc_standard\"\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    vec4 FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n    gl_FragColor = FragmentColor;\n}\n",
    "cx_fixshadowparam": "#include \"inc_standard\"\nvoid Hand(vec4 FragmentColor)\n{\n    gl_FragColor = FragmentColor;\n}\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    Hand(vec4(0.25, 0.5, 0.75, 1.0));\n}\n",
    "cx_fixshadowblock": "#include \"inc_standard\"\nuniform int iTint;\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    if (iTint == 1)\n    {\n        vec4 FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n        gl_FragColor = FragmentColor;\n        return;\n    }\n    gl_FragColor = FragmentColor;\n}\n",
    "cx_fixshadowstruct": "#include \"inc_standard\"\nstruct Layer { vec4 FragmentColor; float w; };\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    Layer l;\n    l.FragmentColor = FragmentColor;\n    l.w = 1.0;\n    gl_FragColor = l.FragmentColor * l.w;\n}\n",
    "cx_fixshadowmulti": "#include \"inc_standard\"\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    vec4 tint = vec4(1.0), FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n    gl_FragColor = FragmentColor * tint;\n}\n",
    "cx_fixshadowinit": "#include \"inc_standard\"\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    vec4 FragmentColor = FragmentColor * vec4(1.1, 1.0, 0.9, 1.0);\n    gl_FragColor = FragmentColor;\n}\n",
    "cx_fixshadowcall": "#include \"inc_standard\"\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    vec4 c = mix(vec4(0.0), FragmentColor, 0.5);\n    gl_FragColor = c;\n}\n",
    "cx_fixshadowmember": "#include \"inc_standard\"\nstruct Layer { vec4 FragmentColor; };\nvoid main()\n{\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    Layer l;\n    l.FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n    vec4 FragmentColor = l.FragmentColor;\n    gl_FragColor = FragmentColor;\n}\n",
    # The engine-named set declared the way stock content declares it: inc_uniforms' whole block, inc_sunm's lone
    # scalar, fswater's wind loop, vs_beamvol's inline m_proj.
    "cx_fixeng": ('#define SHADER_TYPE 2\n#include "inc_standard"\nconst int MAX_WINDS = 128;\n'
                  "uniform int moduleYear;\nuniform float moduleTimeIntoTransition;\nuniform int windPointSourcesCount;\n"
                  "uniform vec3 windPointSourcesPosition[MAX_WINDS];\nuniform float windPointSourcesRadius[MAX_WINDS];\n"
                  "uniform mat4 m_proj;\nvoid main ()\n{\n    FragmentColor = vec4(1.0);\n"
                  "    SetupStandardShaderInputs();\n"
                  "    float g = float(moduleYear) + moduleTimeIntoTransition + m_proj[3][3];\n"
                  "    for (int i = 0; i < windPointSourcesCount; i++)\n"
                  "        g += windPointSourcesRadius[i] * length(windPointSourcesPosition[i] - vPosView);\n"
                  "    FragmentColor.rgb *= g;\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixengv": ('#define SHADER_TYPE 1\n#include "inc_standard"\nuniform mat4 m_proj;\nuniform float fWave;\n'
                   "void main()\n{\n    ApplyStandardShader();\n    vPosView += vec3(0.0, 0.0, fWave);\n"
                   "    gl_Position = m_proj * vec4(vPosView, 1.0);\n}\n"),
    "cx_fixown": "vec3 ApplyColorSpace(vec3 c) { return c * c; }\nvoid main()\n{\n    gl_FragColor = vec4(ApplyColorSpace(vec3(0.5)), 1.0);\n}\n",
    "cx_fixwide": ('#include "inc_standard"\n' + "".join(f"uniform float p{i};\n" for i in range(1025)) + "void main()\n{\n"
                   "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                   "    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixmulti": ('#include "inc_standard"\nuniform float rgbP0; uniform float rgbP1;\nvoid main()\n{\n'
                    "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                    "    gl_FragColor = vec4(FragmentColor.rgb * (rgbP0 + rgbP1), 1.0);\n}\n"),
    "cx_fixtint": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#define ENVIRONMENT_MAP 1\n#include "inc_standard"\n'
                   "uniform vec4 vDye;\nuniform vec4 vSlot;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                   "    SetupStandardShaderInputs();\n    fEnvMapLevel = 1.0 - vDye.a;\n    vec3 c = ApplyColorSpace(vDye.rgb);\n"
                   "#if ENVIRONMENT_MAP == 1 && SPECULAR_LIGHT != 1\n"
                   "    c = mix(c, SampleEnvironmentMapCube(vFragmentNormal, 0.0), fEnvMapLevel);\n#endif\n"
                   "    FragmentColor = vec4(c, 1.0);\n"
                   "#if LIGHTING == 1 && (FRAGMENT_LIGHTING == 1 || NORMAL_MAP == 1) && SPECULAR_LIGHT == 1\n"
                   "    SetupSpecularity(FragmentColor.rgb * materialFrontDiffuse.rgb);\n"
                   "    if (vSlot.x > 0.0) MATERIAL_SPECULARITY_VALUE = vSlot.x;\n"
                   "    if (vSlot.y > 0.0) MATERIAL_ROUGHNESS_VALUE = vSlot.y;\n#endif\n"
                   "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, materialFrontDiffuse.a);\n}\n"),
    "cx_fixplain": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#define NO_TEXTURE 1\n#include "inc_standard"\n'
                    "uniform vec4 vDye;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                    "    FragmentColor.rgb *= vDye.rgb;\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixcasttex2b": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\n'
                        "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                        "    float a = texture2D(texUnit2, vTexCoords.xy).b;\n    ApplyStandardShader();\n"
                        "    gl_FragColor = vec4(FragmentColor.rgb, a);\n}\n"),
    "cx_fixcastpre": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\n'
                      "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                      "    FragmentColor.a = texture2D(texUnit2, vTexCoords.xy).b;\n    ApplyStandardShader();\n"
                      "    gl_FragColor = FragmentColor;\n}\n"),
    # an RGB-slot part's glow: its own self-illumination under CX_SELFILLUM ahead of the call, the stock add after it
    "cx_fixselfillum": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\nuniform vec4 slotM;\nvoid main()\n{\n'
                        "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                        "    vec3 display = RevertColorSpace(FragmentColor.rgb);\n    FragmentColor.rgb = ApplyColorSpace(display);\n"
                        "#ifdef CX_SELFILLUM\n    if (slotM.w > 0.0)\n        cxSelfIllum = ApplyColorSpace(display * slotM.w);\n#endif\n"
                        "    ApplyStandardShader();\n    FragmentColor.a = 1.0;\n    if (slotM.z > 0.0)\n        FragmentColor.a = 1.0 - slotM.z;\n"
                        "#ifndef CX_SELFILLUM\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                        "    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixao": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\nuniform float aoBlend;\nvoid main()\n{\n'
                 "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                 "#ifdef CX_AO\n    cxAo = mix(cxAo, 0.25, aoBlend);\n#endif\n"
                 "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    # a sheen and a clear coat on one half of the surface, and the colour stock has where a build has neither
    "cx_fixlayers": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                     "    SetupStandardShaderInputs();\n#ifdef CX_LAYERS\n    if (vTexCoords.x < 0.5)\n    {\n"
                     "        cxSheenColor = vec3(1.0, 0.25, 0.0);\n        cxSheenRoughness = 0.5;\n"
                     "        cxClearcoat = 0.8;\n        cxClearcoatRoughness = 0.2;\n    }\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                     "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    # hair on one half of the surface, and the colour stock has where a build has no strands
    "cx_fixstrands": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                      "    SetupStandardShaderInputs();\n#ifdef CX_STRANDS\n    if (vTexCoords.x < 0.5)\n    {\n"
                      "        cxStrandStrength = 1.0;\n        cxStrandRoughness = 0.4;\n"
                      "        cxStrandAngle = 90.0;\n        cxStrandSecond = 0.5;\n    }\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                      "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    # skin where the texture says so, thinnest at one edge, and the colour stock has where a build knows no skin
    "cx_fixskin": ('#define SHADER_TYPE 2\n#define LIGHTING 1\n#include "inc_standard"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                   "    SetupStandardShaderInputs();\n#ifdef CX_SKIN\n    cxSkin = FragmentColor.a;\n    cxSkinSoftness = 0.6;\n"
                   "    cxThinness = 1.0 - vTexCoords.x;\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                   "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixglowpost": ('#include "inc_standard"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                       "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n    ApplyStandardShader();\n"
                       "    FragmentColor.a = 1.0;\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n    gl_FragColor = FragmentColor;\n}\n"),
    # a glow guarded on a capability this build does not define: both branches count, as an older build counts CX_SELFILLUM
    "cx_fixglowunknown": ('#include "inc_standard"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                          "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n"
                          "#ifdef CX_FUTURECAP\n    cxFutureTerm = display;\n#endif\n    ApplyStandardShader();\n"
                          "#ifndef CX_FUTURECAP\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                          "    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixglowelse": ('#define LIGHTING 1\n#include "inc_standard"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n'
                       "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n"
                       "#if LIGHTING == 1\n#if defined(CX_ALLOY)\n    cxSelfIllum = ApplyColorSpace(display * max(slotM.w, 0.0));\n#else\n"
                       "    display *= 0.5;\n#endif\n#endif\n    ApplyStandardShader();\n"
                       "#if !defined(CX_ALLOY)\n#if LIGHTING == 1\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                       "#elif LIGHTING == 1\n    FragmentColor.a = 1.0;\n#endif\n"
                       "#ifdef CX_ALLOY\n    FragmentColor.a = clamp(FragmentColor.a, 0.0, 1.0);\n#else\n    FragmentColor.rgb *= 2.0;\n#endif\n"
                       "    gl_FragColor = FragmentColor;\n}\n"),
    "cx_fixskyinc": ('#ifndef FIX_SKY_INC\n#define FIX_SKY_INC\n'
                     'vec3 FixSkySun() { return max(dot(lightAreaDiffuseDirection, vec3(0.0, 0.0, 1.0)), 0.0) * lightAreaDiffuse + lightAreaAmbient; }\n'
                     '#endif\n'),
    "cx_fixskyv": ('#define SHADER_TYPE 1\n#include "inc_standard"\nuniform float fSkyScale = 1.5;\n'
                   'varying mediump vec3 vSkyDir;\nvoid main()\n{\n'
                   '    TransformMainCoordinates();\n    vSkyDir = normalize(vPos.xyz) * fSkyScale;\n}\n'),
    "cx_fixskyf": ('#define SHADER_TYPE 2\n#define NO_TEXTURE 1\n#include "inc_standard"\n#include "inc_fog"\n'
                   '#include "cx_fixskyinc"\nuniform float fSkyScale = 1.5;\nuniform vec4 vSkyTint = vec4(0.2, 0.4, 0.8, 1.0);\n'
                   'uniform sampler2D texUnit10;\nuniform sampler2D texUnitNoise;\nvarying mediump vec3 vSkyDir;\n'
                   'out vec4 outSkyCol;\nvoid main()\n{\n    FragmentColor = COLOR_WHITE;\n    SetupStandardShaderInputs();\n'
                   '    vec3 dir = normalize(vSkyDir);\n    vec3 col = FixSkySun() * vSkyTint.rgb * fSkyScale;\n'
                   '    if (texture0Bound == 1) col *= texture2D(texUnit0, vTexCoords.xy).rgb;\n'
                   '    if (texture10Bound == 1) col += texture2D(texUnit10, dir.xy).rgb;\n'
                   '    if (texNoiseBound == 1) col *= 0.9 + 0.1 * texture2D(texUnitNoise, dir.xy).r;\n'
                   '    FragmentColor = vec4(col, 1.0);\n    ApplyStandardShader();\n    outSkyCol = FragmentColor;\n}\n'),
    "cx_fixdualinc": ("#if SHADER_TYPE == 1\nvarying vec3 vDualCol;\nvoid main()\n{\n    ApplyStandardShader();\n    vDualCol = vec3(1.0);\n}\n"
                      "#else\nvarying vec3 vDualCol;\nuniform float fDualDark;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                      "    SetupStandardShaderInputs();\n    vec4 t = texture2D(texUnit0, vTexCoords);\n    FragmentColor.rgb = t.rgb * vDualCol;\n"
                      "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n    if (fDualDark > 0.0) gl_FragColor.a = 0.9;\n}\n#endif\n"),
    "cx_fixdualv": '#define SHADER_TYPE 1\n#include "inc_standard"\n#include "cx_fixdualinc"\n',
    "cx_fixdualf": '#define SHADER_TYPE 2\n#define NORMAL_MAP 0\n#define SPECULAR_MAP 0\n#include "inc_standard"\n#include "cx_fixdualinc"\n',
    "cx_fixredef": ('#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#define SPECULAR_MAP 1\n'
                    'vec2 HelperUV() { return vVertexTexCoords; }\n#define vVertexTexCoords HelperUV()\n#include "inc_standard"\n'
                    'void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixfbv": ('#define SHADER_TYPE 1\n#include "inc_standard"\nvarying vec3 vRayOrigin;\nvoid main()\n{\n'
                  '    ApplyStandardShader();\n    vRayOrigin = (m_view_inv * vec4(0.0, 0.0, 0.0, 1.0)).xyz;\n'
                  '    gl_Position.z = -0.9999 * gl_Position.w;\n}\n'),
    "cx_fixfbf": ('#define SHADER_TYPE 2\n#include "inc_standard"\nvarying vec3 vRayOrigin;\nvoid main()\n{\n'
                  '    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n'
                  '    vec2 uv = gl_FragCoord.xy / vec2(1024.0, 768.0);\n'
                  '    vec3 bg = texture2D(texFBColor, uv).rgb + textureLod(texFBColor, uv, 0.0).rgb'
                  ' + texelFetch(texFBColor, ivec2(gl_FragCoord.xy), 0).rgb;\n'
                  '    float d = texture2D(texFBDepth, uv).x;\n'
                  '    vec3 nW = mat3(m_view_inv) * vFragmentNormal;\n'
                  '    FragmentColor = vec4(bg * max(nW.z, 0.0) + vRayOrigin * 0.0, 1.0);\n'
                  '    gl_FragDepth = d;\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixunlitinc": ('void mainImage(inout vec4 fragColor)\n{\n'
                       '    float t = float(worldtimerTimeOfDay) / 1000.0;\n'
                       '    vec2 uv = 20.0 * vPosWorld.xy / (vPosWorld.z + 100.0);\n'
                       '    vec3 c = cos(vec3(t * 0.1) + vec3(uv, 0.0)) * 0.5 + 0.5;\n'
                       '    fragColor = vec4(c, 1.0);\n}\n'),
    "cx_fixunlit": ('#define SHADER_TYPE 2\n#define POSITION_WORLD 1\n#include "inc_standard"\n'
                    '#include "cx_fixunlitinc"\nuniform lowp vec4 globalColor;\nvoid main()\n{\n'
                    '    FragmentColor = globalColor;\n    SetupStandardShaderInputs();\n'
                    '    ApplyStandardShader();\n    mainImage(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixunlitdir": ('#define SHADER_TYPE 2\n#define LIGHTING 0\n#include "inc_standard"\n'
                       'vec3 ProcCol(vec2 p) { return vec3(sin(p.x), cos(p.y), 0.5) * 0.5 + 0.5; }\nvoid main()\n{\n'
                       '    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n'
                       '    vec3 col = ProcCol(vPosWorld.xy);\n    gl_FragColor = vec4(col, 1.0);\n}\n'),
    "cx_fixunlitread": ('#define SHADER_TYPE 2\n#include "inc_standard"\n'
                        'void Tint(inout vec4 fragColor) { fragColor = vec4(fragColor.rgb * 0.5, 1.0); }\nvoid main()\n{\n'
                        '    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n'
                        '    Tint(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixunlitcond": ('#define SHADER_TYPE 2\n#include "inc_standard"\nuniform float fGlow;\nvoid main()\n{\n'
                        '    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n'
                        '    if (fGlow > 0.5) { FragmentColor = vec4(1.0, 0.8, 0.2, 1.0); }\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixunlitcut": ('#define SHADER_TYPE 2\n#include "inc_standard"\nuniform float fFade;\n'
                       'void Paint(out vec4 fragColor) { fragColor = vec4(1.0, 0.2, 0.8, fFade); }\nvoid main()\n{\n'
                       '    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n'
                       '    Paint(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixshadow": ('#define SHADER_TYPE 2\n#include "inc_standard"\nuniform float rowSkin = 0.25;\n'
                     'vec3 SampleTint(float rowSkin) { return vec3(rowSkin); }\n'
                     'void main()\n{\n    FragmentColor = vec4(SampleTint(rowSkin), 1.0);\n'
                     '    SetupStandardShaderInputs();\n    ApplyStandardShader();\n'
                     '    ApplyTargetGroundHighlighting(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n'),
    "cx_fixppbrace": ('#define SHADER_TYPE 1\n#include "inc_standard"\n'
                      'float Helper(float x) {\n#ifdef ALT\n    if (x > 0.0) {\n#else\n    if (x < 0.0) {\n#endif\n'
                      '        return x;\n    }\n    return 0.0;\n}\n'
                      'uniform sampler2D texUnit0;\nuniform sampler2D texFBColor;\nuniform sampler2D texExtra;\n'
                      'void main()\n{\n    TransformMainCoordinates();\n'
                      '    gl_Position.x += Helper(texture2D(texExtra, vTcIn).r + texture2D(texFBColor, vTcIn).r);\n}\n'),
}
# Content inc_target copies, each with the inc_standard it runs under and the entry points Alloy's adapter must call, in
# order: the engine's own on the working colour (a comment naming the split must not pick it), and the split pair, with
# precision qualifiers, on display colour.
TARGET_HEAD = ('#ifndef INC_TARGET\n#define INC_TARGET\n#include "inc_uniforms"\nuniform int targetShape;\nuniform int targetObjectType;\n'
               "uniform vec3 targetWorldCoords;\nuniform vec4 targetShapeColour;\n#if POSITION_WORLD == 1 || POSITION_VIEW == 1\n"
               "float FixTargetWeight()\n{\n    if (targetObjectType == 0 || targetShape == 0) return 0.0;\n"
               "    return distance(vPosWorld, targetWorldCoords) < 2.0 ? targetShapeColour.a : 0.0;\n}\n")
TARGET_FIXTURE = {
    "stock entry point": ({
        "inc_target": (TARGET_HEAD + "// a split would be GetTargetGroundHighlightStrength() and ApplyTargetGroundHighlight(c, s)\n"
                       "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor)\n{\n"
                       "    FragmentColor.rgb = mix(FragmentColor.rgb, COLOR_WHITE.rgb, targetShapeColour.rgb * FixTargetWeight());\n"
                       "}\n#endif\n#endif\n"),
        "inc_standard": ("void ApplyStandardShader()\n{\n    // not GetTargetGroundHighlightStrength() here\n"
                         "    ApplyTargetGroundHighlighting(FragmentColor);\n    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n}\n"),
    }, ("ApplyColorSpace", "ApplyTargetGroundHighlighting", "RevertColorSpace")),
    "split pair": ({
        "inc_target": (TARGET_HEAD + "float GetTargetGroundHighlightStrength()\n{\n    return FixTargetWeight();\n}\n"
                       "void ApplyTargetGroundHighlight(inout highp vec4 FragmentColor, in mediump float fStrength)\n{\n"
                       "    FragmentColor.rgb = mix(FragmentColor.rgb, COLOR_WHITE.rgb, targetShapeColour.rgb * fStrength);\n"
                       "}\n#endif\n#endif\n"),
        "inc_standard": ("void ApplyStandardShader()\n{\n    float fTargetHighlight = GetTargetGroundHighlightStrength();\n"
                         "    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n"
                         "    ApplyTargetGroundHighlight(FragmentColor, fTargetHighlight);\n}\n"),
    }, ("ApplyTargetGroundHighlight",)),
    # a server's area markers: the copy draws them out of a file of its own, which includes the engine's framebuffer reads
    "area markers over inc_framebuffer": ({
        "inc_target": ('#include "inc_fixmarkers"\n' + TARGET_HEAD
                       + "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor)\n{\n    FixMarkers(FragmentColor);\n"
                       "    FragmentColor.rgb = mix(FragmentColor.rgb, COLOR_WHITE.rgb, targetShapeColour.rgb * FixTargetWeight());\n"
                       "}\n#endif\n#endif\n"),
        "inc_fixmarkers": ('#ifndef INC_FRAMEBUFFER\n#include "inc_framebuffer"\n#endif\n'
                           "void FixMarkers(inout vec4 c)\n{\n"
                           "    if (length(vPosWorld.xy) < 5.0) c.rgb = mix(c.rgb, vec3(1.0, 0.0, 0.0), 0.6);\n}\n"),
        "inc_framebuffer": ("#ifndef INC_FRAMEBUFFER\n#define INC_FRAMEBUFFER\nuniform sampler2D texFBDepth;\n"
                            "float GetDepth(vec2 uv) { return nearClip / (1.0 - texture2D(texFBDepth, uv).x * fDepthToLinearModifier); }\n"
                            "#endif\n"),
        "inc_standard": "void ApplyStandardShader()\n{\n    ApplyTargetGroundHighlighting(FragmentColor);\n}\n",
    }, ("ApplyColorSpace", "ApplyTargetGroundHighlighting", "RevertColorSpace")),
}
# A server's fsfbpostpr that reads every name inc_common and inc_uniforms give a post program. The bridge follows neither
# file, so cx_fbpost_f has to supply each one: a single name it lacks fails the compile, and the server's whole post chain
# (its spell telegraphs, its weather) is off for the session.
POST_FIXTURE = {"fsfbpostpr": '#define SHADER_TYPE 2\n#include "inc_common"\n#include "inc_uniforms"\nvoid main()\n{\n    float f = 0.0;\n'
                + "".join(f"    f += {e};\n" for e in (
                    "screenParams.x + screenWidth + screenHeight", "pixelParams.x + vPixelSize.x + invScreenWidth + invScreenHeight + fAspectRatio",
                    "clipParams.x + nearClip + farClip + fDepthToLinearModifier", "PI + vVertexTexCoords.x + float(userinputMousePosition.x)",
                    "m_proj[0].x + m_proj_inv[0].x + m_vp_inv[0].x + m_view_inv[0].x + m_view[0].x", "float(subvariant) + fAlphaDiscardValue",
                    "float(sceneCurrentFrame + worldtimerTimeOfDay)",
                    "float(moduleYear + moduleMonth + moduleDay + moduleHour + moduleDawnHour + moduleDuskHour + moduleMinutesPerHour)",
                    "playerPosition.x + playerCameraDist + float(playerInCutscene)",
                    "cameraPosition.x + cameraPitch + cameraYaw + cameraFocus.x + cameraViewAngle + float(cameraDialogState)",
                    "float(MAX_WINDS + windPointSourcesCount) + windPointSourcesPosition[0].x + windPointSourcesRadius[0]",
                    "windPointSourcesDuration[0] + windPointSourcesIntensity[0] + windPointSourcesTimeRemaining[0]",
                    "areaGlobalWind.x + areaWeatherDensity + float(areaFlags + areaWeatherType) + bboxMin.x + bboxMax.x",
                    "float(NWAREA_FLAG_INTERIOR + NWAREA_FLAG_UNDERGROUND + NWAREA_FLAG_NATURAL)",
                    "float(NWAREA_WEATHER_CLEAR + NWAREA_WEATHER_RAIN + NWAREA_WEATHER_SNOW)",
                    "(COLOR_BLACK + COLOR_WHITE + COLOR_GREY + COLOR_RED + COLOR_GREEN + COLOR_BLUE + COLOR_MAGENTA + COLOR_YELLOW + COLOR_CYAN).r",
                    "sqr(f) + GetFragmentViewZ() + ColorToBrightness(vec3(f)) + ColorToBrightness(vec4(f)) + ColorToLuma(vec3(f)) + ColorToLuma(vec4(f))",
                    "ApplyColorSpace(f) + ApplyColorSpace(vec3(f)).x + ApplyColorSpace(vec4(f)).x",
                    "RevertColorSpace(f) + RevertColorSpace(vec3(f)).x + RevertColorSpace(vec4(f)).x"))
                + "    AlphaDiscard(f);\n    FragmentColor = vec4(f);\n    gl_FragColor = FragmentColor;\n}\n"}
# Mirrors ContentStage.SelfCheck's AlloyBranch case: CX_ALLOY conditionals nested in a dead branch, an #else, an #elif
# that opens a plain conditional, and the lines that survive.
ALLOY_NEST = ("a\n#ifndef CX_ALLOY\n#ifdef CX_ALLOY\nb\n#else\nc\n#endif\n#if X\nd\n#endif\n#else\ne\n"
              "#ifndef CX_ALLOY\nf\n#elif Y\ng\n#else\nh\n#endif\n#endif\ni")
ALLOY_NEST_KEPT = "a\n\n\n\n\n\n\n\n\n\n\ne\n\n\n#if Y\ng\n#else\nh\n#endif\n\ni"
ALLOY_LEFT = ("#if defined(CX_ALLOY) && FOO\nx\n#endif\n", "#ifdef CX_ALLOY\nx\n")
STOCK_VS = ('// header\n#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n#include "inc_standard"\n'
            "void main ()\n{\n    ApplyStandardShader();\n}\n")
STOCK_FS = ('#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#include "inc_standard"\nvoid main ()\n{\n'
            "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
            "    gl_FragColor = FragmentColor;\n}\n")


def selfcheck(env_fs, env_vs, defs, vanfs, std_fs, std_vs, lit_vs, env_sky_fs=None, std_sky_fs=None, sky_fs=None):
    """The fixture's facts, hand-written: the oracle is this text, not the translation."""
    bad = []
    vs = translate("cx_fixvs", False, FIXTURE.get, env_vs, "", "", std_vs, lit_vs)
    r = translate("cx_fixture", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "", vertex=vs)
    if vs.refused or r.refused:
        return [f"a fixture was refused: {vs.refused or r.refused}"]
    if vs.params != [("fSway", "Float", 0), ("fScale", "Float", 1)]:
        bad.append(f"vertex lanes {vs.params}")
    if r.params != [("fSway", "Float", 0), ("fScale", "Float", 1), ("iMode", "Int", 2), ("vTint", "Vec4", 3)]:
        bad.append(f"pair lanes {r.params}")
    if "float fScale;" not in r.host or "fScale = (CxCpOn(1) ? CxCp(1).x : (2.0));" not in r.host or "CxConInitParams();" not in r.host:
        bad.append("fScale does not read its vertex half's lane")
    if vs.outputs != {"fVertexHeight", "vOwnVarying"}:
        bad.append(f"vertex outputs {vs.outputs}")
    if "out float fVertexHeight;" not in vs.host or "out vec3 vOwnVarying;" not in vs.host or "out vec3 vPosView" in vs.host:
        bad.append("a vertex half's own varying is not an output, or a stock one kept its declaration")
    if "CxConBoneAt(int(vIndex.x))" not in vs.host or "mat4 m_bones" in vs.host \
       or "CxConBoneAt(MAX_NUM_BONES)" in vs.host or "void CxContentVertexMain()" not in vs.host:
        bad.append("m_bones is not rewritten, or main is not renamed")
    if "#undef fVertexHeight" not in r.host or "in float fVertexHeight;" not in r.host \
       or "in vec3 vOwnVarying;" not in r.host or "vec2 vNobody = vec2(0);" not in r.host:
        bad.append("varyings do not cross the pair as themselves")
    if "vec3 vNever;" not in r.host or "vNever = vec3(0);" not in r.host or "#define texMask uTex" not in r.host or "uniform sampler2D texUnit3" in r.host:
        bad.append("a vec3 or sampler declaration is not mapped")
    if not r.cuts or not r.post or "void CxContentPost()" not in r.host or "#define CX_CONTENT_POST 1" not in r.host \
       or "gl_FragColor" in r.host:
        bad.append("the fixture does not cut, or does not post")
    if "#define CX_CON_HAS_FixHelper" not in r.host or "float FixShared()" not in r.host:
        bad.append("a defined function is not guarded, or the include did not resolve")
    miss = translate("cx_fixture", True, lambda n: None if n == "cx_fixinc" else FIXTURE.get(n),
                     env_fs, defs, vanfs, std_fs, "")
    if not miss.refused or "cx_fixinc" not in miss.refused:
        bad.append("a missing include does not refuse the stage")
    post = translate("cx_fixpost", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if post.refused or not post.post or post.cuts or post.sets_alpha or not post.no_keyhole or not post.reads_lights:
        bad.append("the post fixture's facts")
    for s in ("float cxHoist_glow;", "cxHoist_glow = 0.5;", "float other = 1.0;",
              "FragmentColor.rgb += vec3(cxHoist_glow)", "CxConFillLights();"):
        if s not in post.host:
            bad.append(f"the post fixture lacks {s!r}")
    envs = translate("cx_fixenv", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if envs.refused or "#define CX_CONTENT_ENVMAP 1" not in envs.host or "CX_CONTENT_ENVMAP" in r.host:
        bad.append("a stage's own ENVIRONMENT_MAP 1 does not make its diffuse alpha an env level, or one without it does")
    alpha = translate("cx_fixalpha", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if alpha.refused or not alpha.post or not alpha.alpha_post or post.alpha_post:
        bad.append("an alpha-only post body is not told from a colour edit")
    for name in ("cx_fixsetsglobal", "cx_fixcallshelper", "cx_fixalphaoflit", "cx_fixnocall"):
        if translate(name, True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "").alpha_post:
            bad.append(f"{name} counts as alpha only")
    cut = translate("cx_fixalphacut", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if cut.refused or not cut.alpha_post or not cut.cuts:
        bad.append("a post body that cuts on its alpha is not alpha only")
    pre = translate("cx_fixcutpre", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if pre.refused or not pre.cuts or not pre.alpha_post or not pre.sets_alpha or "0.6" not in pre.host:
        bad.append("a cut at the stage's own literal, ahead of the lighting call, does not translate with its threshold")
    else:
        # from the body's own opening: the environment spliced ahead of it discards too
        at = pre.host.find("void CxContentMain()")
        cut_at = pre.host.find("discard;", at) if at >= 0 else -1
        post_at = pre.host.find("void CxContentPost()", at) if at >= 0 else -1
        if not at < cut_at < post_at:
            bad.append("a pre-apply cut does not land in the body the depth and caster twins run")
    post_alpha = translate("cx_fixpostalpha", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if post_alpha.refused or not post_alpha.post or post_alpha.alpha_post or not post_alpha.forward_only() \
       or not post_alpha.sets_alpha or not post_alpha.cuts:
        bad.append("a forward-only post stage that writes alpha does not report sets_alpha and cuts")
    whole = translate("cx_fixwhole", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if whole.refused or not whole.post or whole.cuts or whole.sets_alpha or "void CxContentMain()\n{\n}" not in whole.host:
        bad.append("a whole stage is not all post body")
    inline = translate("cx_fixinline", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if inline.refused or inline.forward_only() or not inline.alpha_post or not inline.self_illum \
       or "    CxConLitBegin(CX_LIT_ADDS);\n    CxContentRun();" not in inline.host or "CxConLitReplay();\n    CxContentRun();" in inline.host:
        bad.append("a stage that only adds light after its own ComputeLighting call is not deferred")
    grade = translate("cx_fixinlinegrade", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if grade.refused or not grade.forward_only() or grade.self_illum or not grade.sets_alpha \
       or "    CxConLitReplay();\n    CxContentRun();" not in grade.host:
        bad.append("a stage that edits the colour after its own ComputeLighting call does not run again on the lit colour")
    for n, v in LIT_HOST.items():
        said = re.findall(r"^[ \t]*#[ \t]*define[ \t]+" + n + r"\b[ \t]*(\S*)", defs + "\n" + env_fs, re.M)
        if (said[-1] if said else None) != (None if v is None else str(v)):
            bad.append(f"LIT_HOST has {n} as {v}, the environment as {said[-1] if said else None}")
    if "#define CX_CONTENT_OWN_ALPHA 1" not in r.host \
       or "#define CX_CONTENT_OWN_ALPHA 1" not in cut.host \
       or "#define CX_CONTENT_OWN_ALPHA 1" not in alpha.host \
       or "#define CX_CONTENT_OWN_ALPHA 1" not in post_alpha.host \
       or "CX_CONTENT_OWN_ALPHA" in post.host \
       or "CX_CONTENT_OWN_ALPHA" in whole.host:
        bad.append("CX_CONTENT_OWN_ALPHA define does not match cuts || sets_alpha")
    mine = translate("cx_fixown", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "vec3 ApplyColorSpace(vec3 c) { return c; }\n")
    if mine.refused or "vec3 CxConOwn_ApplyColorSpace(vec3 c) { return c * c; }" not in mine.host \
       or "vec4(CxConOwn_ApplyColorSpace(vec3(0.5)), 1.0)" not in mine.host or "{ return c * c; }" in mine.host.replace("CxConOwn_ApplyColorSpace(vec3 c) { return c * c; }", ""):
        bad.append("a function the stage defines over one the program already has is not renamed, with its calls")
    multi = translate("cx_fixmulti", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if multi.refused or multi.params != [("rgbP0", "Float", 0), ("rgbP1", "Float", 1)]:
        bad.append(f"two uniforms on one line do not both take a lane: {multi.refused or multi.params}")
    tint = translate("cx_fixtint", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if tint.refused or not tint.alpha_post or tint.params != [("vDye", "Vec4", 0), ("vSlot", "Vec4", 1)]:
        bad.append(f"a stage that rebuilds its shine and sets its alpha after the lighting call: {tint.refused or tint.params}")
    plain = translate("cx_fixplain", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if plain.refused or plain.post:
        bad.append(f"the plain fixture: {plain.refused or 'has a post body'}")
    wide = translate("cx_fixwide", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if wide.refused or len(wide.params) != 1024 or wide.params[79] != ("p79", "Float", 79) \
       or not any("declares more than 1024" in n and "p1024" in n for n in wide.notes):
        bad.append(f"a pair past the first lanes does not keep 1024 of them: {wide.refused or len(wide.params)}")
    engv = translate("cx_fixengv", False, FIXTURE.get, env_vs, "", "", std_vs, lit_vs)
    eng = translate("cx_fixeng", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "",
                    vertex=engv if not engv.refused else None)
    if engv.refused or eng.refused:
        bad.append(f"an engine-named fixture was refused: {engv.refused or eng.refused}")
    else:
        for s in ("uniform int moduleYear", "uniform float moduleTimeIntoTransition", "uniform int windPointSourcesCount",
                  "[MAX_WINDS]", "uniform mat4 m_proj"):
            if s in eng.host:
                bad.append(f"the engine-named fixture kept {s!r}, which the environment supplies")
        # the environment's own copy, and only it
        if eng.host.count("const int MAX_WINDS") != 1:
            bad.append("the engine-named fixture kept its own const int MAX_WINDS beside the environment's")
        if "uniform mat4 m_proj" in engv.host:
            bad.append("the engine-named vertex fixture kept its own m_proj declaration")
        for s in ("windPointSourcesRadius[i]", "m_proj[3][3]"):
            if s not in eng.host:
                bad.append(f"the engine-named fixture lost its read of {s!r}")
        if "m_proj * vec4(vPosView, 1.0)" not in engv.host:
            bad.append("the engine-named vertex fixture lost its read of m_proj")
    glow = translate("cx_fixselfillum", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if glow.refused or not glow.post or not glow.alpha_post or glow.forward_only() or not glow.self_illum \
       or "#define CX_CONTENT_SELFILLUM 1" not in glow.host or "    cxSelfIllum = vec3(0.0);\n    fEnvMapLevel" not in glow.host \
       or "cxSelfIllum = ApplyColorSpace(display * slotM.w);" not in glow.host or "+= display" in glow.host \
       or "cxHoist_display" in glow.host:
        bad.append(f"a glow under CX_ALLOY ahead of the call, its stock add guarded out after it: {glow.refused or 'not deferred with its term'}")
    for name, macro, first, tells in (("cx_fixlayers", "CX_LAYERS", "vec3 cxSheenColor", {"SHEEN", "COAT"}),
                                      ("cx_fixstrands", "CX_STRANDS", "float cxStrandStrength", {"STRAND"}),
                                      ("cx_fixskin", "CX_SKIN", "float cxSkin", {"SKIN"})):
        own = translate(name, True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
        if own.refused or own.forward_only() or own.caps != tells or "FragmentColor.rgb *= 0.5;" in own.host \
           or any(f"#define CX_CONTENT_{t} 1" not in own.host for t in tells):
            bad.append(f"what {name} sets under {macro}: {own.refused or 'the wrong branch, or a program that is not told'}")
        old_env = re.sub(first + r".*?#define " + macro + r" 1\n", "", env_fs, flags=re.S)
        old = translate(name, True, FIXTURE.get, old_env, defs, vanfs, std_fs, "")
        if len(old_env) >= len(env_fs) or old.refused or old.caps or "FragmentColor.rgb *= 0.5;" not in old.host:
            bad.append(f"under an environment override with no {macro}, {name} loses its stock branch or is asked for a layer")
    unguarded = translate("cx_fixglowpost", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if unguarded.refused or not unguarded.forward_only() or unguarded.self_illum or "CX_CONTENT_SELFILLUM" in unguarded.host \
       or "    cxSelfIllum = vec3(0.0);\n    fEnvMapLevel" in unguarded.host:
        bad.append("an unguarded glow after the call is not forward only, or a stage that never names the term gets it")
    stale_env = env_fs.replace("#define CX_SELFILLUM 1\n", "")
    stale = translate("cx_fixselfillum", True, FIXTURE.get, stale_env, defs, vanfs, std_fs, "")
    if len(stale_env) >= len(env_fs) or stale.refused or not stale.forward_only() or "#ifndef CX_SELFILLUM" not in stale.host:
        bad.append("under an environment override with no CX_SELFILLUM, a stage guarded on it loses its stock branch or gets a twin")
    ao = translate("cx_fixao", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if ao.refused or ao.forward_only() or not ao.ao or "#define CX_CONTENT_AO 1" not in ao.host \
       or "    cxAo = CxHostAo;\n    fEnvMapLevel" not in ao.host or "cxAo = mix(cxAo, 0.25, aoBlend);" not in ao.host:
        bad.append(f"a stage writing cxAo under CX_AO must stay deferred and seed cxAo from CxHostAo: {ao.refused or 'wrong output'}")
    if unguarded.ao or "CX_CONTENT_AO" in unguarded.host or "cxAo = CxHostAo;" in unguarded.host:
        bad.append("a stage that never names cxAo gets CX_CONTENT_AO wiring")
    stale_ao_env = env_fs.replace("#define CX_AO 1\n", "")
    stale_ao = translate("cx_fixao", True, FIXTURE.get, stale_ao_env, defs, vanfs, std_fs, "")
    if len(stale_ao_env) >= len(env_fs) or stale_ao.refused or stale_ao.ao or "CX_CONTENT_AO" in stale_ao.host \
       or "cxAo = CxHostAo;" in stale_ao.host or "#ifdef CX_AO" not in stale_ao.host:
        bad.append("under an environment override with no CX_AO, a stage guarded on it must not emit cxAo wiring or strip the guard")
    unknown = translate("cx_fixglowunknown", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if unknown.refused or not unknown.forward_only() or unknown.self_illum or "#ifndef CX_FUTURECAP" not in unknown.host \
       or "#ifdef CX_FUTURECAP" not in unknown.host:
        bad.append("a glow guarded on a capability this build does not define loses a branch or gets a twin")
    other = translate("cx_fixglowelse", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if other.refused or not other.alpha_post or other.forward_only() or not other.self_illum \
       or "display *= 0.5;" in other.host or "FragmentColor.rgb *= 2.0;" in other.host or "+= display" in other.host \
       or "#if LIGHTING == 1\n    FragmentColor.a = 1.0;" not in other.host \
       or "FragmentColor.a = clamp(FragmentColor.a, 0.0, 1.0);" not in other.host:
        bad.append(f"#else, #elif and nested CX_ALLOY branches: {other.refused or 'the wrong branches survived'}")
    if alloy_branch(ALLOY_NEST) != ALLOY_NEST_KEPT or any(alloy_branch(t) != t for t in ALLOY_LEFT):
        bad.append("a nested CX_ALLOY conditional settles to the wrong lines, or one that is not CX_ALLOY's alone is touched")
    if not stock_shaped(STOCK_VS, False) or not stock_shaped(STOCK_FS, True) or stock_shaped(FIXTURE["cx_fixvs"], False) \
       or stock_shaped(STOCK_FS.replace('#include "inc_standard"', '#include "my_inc"'), True) \
       or stock_shaped(STOCK_FS.replace("ApplyStandardShader();", "ApplyStandardShader();\n    FragmentColor.r = 1.0;"), True):
        bad.append("stock shape is misread")
    local = translate("cx_fixshadowlocal", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if local.refused or f"vec4 {SHADOW_NAME} = vec4(0.25, 0.5, 0.75, 1.0);" not in local.host \
       or f"FragmentColor = {SHADOW_NAME};" not in local.host or "FragmentColor = FragmentColor;" in local.host:
        bad.append(f"a local FragmentColor's hand-off does not reach the part: {local.refused}")
    param = translate("cx_fixshadowparam", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if param.refused or f"void Hand(vec4 {SHADOW_NAME})" not in param.host or f"FragmentColor = {SHADOW_NAME};" not in param.host:
        bad.append(f"a parameter FragmentColor's hand-off does not reach the part: {param.refused}")
    block = translate("cx_fixshadowblock", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if block.refused or f"        FragmentColor = {SHADOW_NAME};" not in block.host \
       or "    }\n    FragmentColor = FragmentColor;" not in block.host:
        bad.append(f"a branch's own FragmentColor is not kept to its branch: {block.refused}")
    member = translate("cx_fixshadowstruct", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if member.refused or "struct Layer { vec4 FragmentColor; float w; };" not in member.host \
       or "FragmentColor = l.FragmentColor * l.w;" not in member.host:
        bad.append(f"a struct member named FragmentColor is renamed or its hand-off lost: {member.refused}")
    multi = translate("cx_fixshadowmulti", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if multi.refused or f"vec4 tint = vec4(1.0), {SHADOW_NAME} = vec4(0.25, 0.5, 0.75, 1.0);" not in multi.host \
       or f"FragmentColor = {SHADOW_NAME} * tint;" not in multi.host:
        bad.append(f"a FragmentColor declared second in a declaration does not reach the part: {multi.refused}")
    init = translate("cx_fixshadowinit", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if init.refused or f"vec4 {SHADOW_NAME} = FragmentColor * vec4(1.1, 1.0, 0.9, 1.0);" not in init.host \
       or f"FragmentColor = {SHADOW_NAME};" not in init.host:
        bad.append(f"a local FragmentColor's initialiser does not read the stock colour: {init.refused}")
    call = translate("cx_fixshadowcall", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if call.refused or "vec4 c = mix(vec4(0.0), FragmentColor, 0.5);" not in call.host or SHADOW_NAME in call.host:
        bad.append(f"a call's FragmentColor argument is taken for a declaration: {call.refused}")
    in_scope = translate("cx_fixshadowmember", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if in_scope.refused or f"vec4 {SHADOW_NAME} = l.FragmentColor;" not in in_scope.host \
       or f"FragmentColor = {SHADOW_NAME};" not in in_scope.host:
        bad.append(f"a member read beside a local FragmentColor is renamed: {in_scope.refused}")
    unbalanced = "void main()\n{\n    vec4 FragmentColor = vec4(1.0);\n    gl_FragColor = FragmentColor;\n}\n}\n"
    if unshadow(unbalanced) != unbalanced:
        bad.append("a stage whose braces do not balance is rewritten")
    if env_sky_fs is not None and std_sky_fs is not None and sky_fs is not None:
        sky_ahead = sky_fs.split("// $VANILLA-MAIN", 1)[0]
        sky_v = translate("cx_fixskyv", False, FIXTURE.get, env_vs, "", "", std_vs, lit_vs, partner="cx_fixskyf", sky=True)
        sky_f = translate("cx_fixskyf", True, FIXTURE.get, env_sky_fs, "", "", std_sky_fs, sky_ahead,
                          vertex=sky_v if not sky_v.refused else None, partner="cx_fixskyv", sky=True)
        if sky_v.refused or sky_f.refused:
            bad.append(f"the sky fixture pair was refused: {sky_v.refused or sky_f.refused}")
        else:
            if sky_v.params != [("fSkyScale", "Float", 0)] or sky_f.params != [("fSkyScale", "Float", 0), ("vSkyTint", "Vec4", 1)]:
                bad.append(f"sky lanes do not share fSkyScale / append vSkyTint ({sky_f.params})")
            if sky_v.outputs != {"vSkyDir"} or "out mediump vec3 vSkyDir;" not in sky_v.host or "in vec3 vSkyDir;" not in sky_f.host:
                bad.append("sky custom varying vSkyDir did not cross from VS to FS")
            if "cxConV = CxConView(-uEyePos);" not in sky_v.host or "uCapture == 0 ? uEngView" in sky_v.host:
                bad.append("sky VS half did not stay in camera-centred world space to match cx_skyenv_f")
            if ("void CxVanMain()" not in sky_f.host or "#define outSkyCol CxVanOut" not in sky_f.host
                    or "uniform vec4 cxSkyP0;" not in sky_f.host or "uniform int cxSkyOn1;" not in sky_f.host
                    or "CxContentBody" in sky_f.host or "CxHostSurface" in sky_f.host):
                bad.append("sky FS translation did not use CxVanMain/CxVanOut or cxSkyP/On loose uniforms, or emitted content wrappers")
    dual_v = translate("cx_fixdualv", False, FIXTURE.get, env_vs, "", "", std_vs, "", partner="cx_fixdualf")
    dual_f = translate("cx_fixdualf", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "",
                       vertex=dual_v if not dual_v.refused else None, partner="cx_fixdualv")
    if (dual_v.refused or dual_f.refused or dual_v.outputs != {"vDualCol"}
            or not dual_f.post or not dual_f.alpha_post or dual_f.forward_only()
            or "void CxContentMain()" not in dual_f.host or "void CxContentPost()" not in dual_f.host
            or "CxTexUnit0(vTexCoords)" not in dual_f.host
            or "#define CX_CONTENT_SLOT_MASK (~31 | 0)" not in dual_f.host):
        bad.append(f"dual-stage SHADER_TYPE include / texUnit0 / slot mask failed: {dual_v.refused or dual_f.refused}")
    redef = translate("cx_fixredef", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    helper_at = redef.host.find("vec2 HelperUV()")
    undef_at = redef.host.find("#undef vVertexTexCoords\n#define vVertexTexCoords HelperUV()")
    if (redef.refused or helper_at < 0 or undef_at <= helper_at
            or redef.host.find("#undef vVertexTexCoords\n") != undef_at
            or "#define CX_CONTENT_SLOT_MASK (~31 | 3)" not in redef.host):
        bad.append(f"mid-file #define vVertexTexCoords or map slot mask failed: {redef.refused}")
    fb_v = translate("cx_fixfbv", False, FIXTURE.get, env_vs, "", "", std_vs, lit_vs, partner="cx_fixfbf")
    fb_f = translate("cx_fixfbf", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "",
                     vertex=fb_v if not fb_v.refused else None, partner="cx_fixfbv")
    if fb_v.refused or fb_f.refused:
        bad.append(f"framebuffer / depth / near-plane fixture pair was refused: {fb_v.refused or fb_f.refused}")
    else:
        if ("CxConUnfoldVp(" not in fb_v.host or "0.5 * (gl_Position.w - gl_Position.z)" not in fb_v.host
                or "cxConV = " not in fb_v.host):
            bad.append("vertex wrapper did not unfold/refold gl_Position.z or establish camera view matrix")
        if not fb_f.writes_depth or not fb_f.forward_only() or r.writes_depth or "CX_CONTENT_FRAGDEPTH" in r.host:
            bad.append("gl_FragDepth write did not mark writes_depth/forward_only or leaked into non-depth stage")
        for needle in ("CxTexFBColor(uv)", "CxTexFBColorLod(uv, 0.0)", "CxTexFBColorFetch(ivec2(gl_FragCoord.xy), 0)",
                       "CxGlDepth(texFBDepth, uv)",
                       "float cxContentFragDepth = -1.0;", "cxContentFragDepth = d;", "#define CX_CONTENT_FRAGDEPTH 1",
                       "mat3 cxConViewR = mat3(m_view);", "vFragmentNormal = cxConViewR * vFragmentNormal;",
                       "mat3 cxConViewInvR = mat3(m_view_inv);", "vFragmentNormal = cxConViewInvR * vFragmentNormal;"):
            if needle not in fb_f.host:
                bad.append(f"framebuffer/depth fixture missing {needle!r}")
        if "gl_FragDepth" in fb_f.host:
            bad.append("framebuffer/depth fixture left raw gl_FragDepth")
    unlit = translate("cx_fixunlit", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if (unlit.refused or not unlit.post or not unlit.unlit_post or unlit.alpha_post or unlit.forward_only()
            or not unlit.sets_alpha or unlit.cuts
            or "#define CX_CONTENT_UNLIT_POST 1" not in unlit.host
            or "#define CX_CONTENT_OWN_ALPHA 1" not in unlit.host):
        bad.append(f"unlit inout post fixture failed: {unlit.refused}")
    unlit_dir = translate("cx_fixunlitdir", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if (unlit_dir.refused or not unlit_dir.post or not unlit_dir.unlit_post or unlit_dir.forward_only()
            or not unlit_dir.sets_alpha or unlit_dir.cuts):
        bad.append(f"unlit direct post fixture failed: {unlit_dir.refused}")
    unlit_read = translate("cx_fixunlitread", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if unlit_read.refused or not unlit_read.post or unlit_read.unlit_post or not unlit_read.forward_only():
        bad.append("inout helper reading fragColor was misclassified as unlit_post")
    unlit_cond = translate("cx_fixunlitcond", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if unlit_cond.refused or not unlit_cond.post or unlit_cond.unlit_post or not unlit_cond.forward_only():
        bad.append("conditional post overwrite was misclassified as unlit_post")
    unlit_cut = translate("cx_fixunlitcut", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if (unlit_cut.refused or not unlit_cut.post or not unlit_cut.unlit_post or unlit_cut.forward_only()
            or not unlit_cut.sets_alpha or not unlit_cut.cuts):
        bad.append("unlit post writing non-1.0 alpha did not mark cuts + sets_alpha")
    shadow = translate("cx_fixshadow", True, FIXTURE.get, env_fs, defs, vanfs, std_fs, "")
    if (shadow.refused or "float rowSkin;" not in shadow.host or "vec3 SampleTint(float rowSkin)" not in shadow.host
            or "#define rowSkin " in shadow.host or "void ApplyTargetGroundHighlighting(inout vec4 c)" not in shadow.host):
        bad.append(f"parameter-shadowing or target-highlight stub check failed: {shadow.refused}")
    ppv = translate("cx_fixppbrace", False, FIXTURE.get, env_vs, "", "", std_vs, "")
    if (ppv.refused or "uniform sampler2D texUnit0" in ppv.host or "uniform sampler2D texFBColor" in ppv.host
            or "#define texExtra CxConUnit(0)" not in ppv.host or "#define texExtra uTex" in ppv.host):
        bad.append(f"#ifdef/#else brace drift or vertex texFBColor/sampler2D rewrite failed: {ppv.refused}")
    return bad
