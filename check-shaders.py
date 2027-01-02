#!/usr/bin/env python3
"""Compile the owned pipeline's embedded GLSL to SPIR-V, offline.

    ./check-shaders.py      # exit 0 = every owned program compiles and every module validates

The runtime failure is quiet: a lit stage that does not compile only says "clustered lit program
unavailable -- lit parts revert to engine drawing" in the log and the world keeps rendering, vanilla.
This turns that into a build-time error.

The job here is text and SPIR-V: every stage parses as GLSL and compiles to a module the Vulkan
environment accepts. What only a device can answer is `./run-demo.sh`'s: a pipeline refused at
creation (`VkBackend.SelfCheck.Stage`), and the goldens that run a stage on the GPU and judge
what it answered -- the lightmap block encoder, the G-buffer's lanes, the parallax march (`GpuGolden`).

Composition is not written down here. Every stage is a `managed/Alloy/Shaders/*.glsl` file whose
`#include` lines name the libraries it is built from (#707), and this script compiles those same
files -- the ones the extender embeds -- so a stage checked here is the stage that ships, by
construction. Only program *linkage* -- which stages link together, including the depth-only ones
that have no resref -- lives below. The sizing tokens (`cx_core::alloy::shader::tokens`) are expanded with
stand-in values, since only the shapes matter here.

Why a second copy of a composition is never tolerable: a `CxDraw` record layout that lives in C#
was, until ADR 0012, also hand-copied into shipped `cx_*.shd`. When the record grew in #120 the
stale copies read every draw out of a neighbour's slot and the world went black. Nothing ships a copy
now, and nothing here restates one either.

The audit at the end is the other half of that: every `ShaderSource.Get("x.glsl")` in C# names a
file that exists, and every file is reached by something in C# or Rust. A typo'd name is otherwise a stage that
composes to nothing, on a machine that reaches that feature.

The programs as they ship are built by `rust/cx_shader_check`: the extender's own text path and the shaderc it loads.
What is compiled here with glslangValidator is what that command does not build yet: content, sky and native stages,
any program a content checkout changes, and the few in LEFT_HERE.

Needs cargo, shaderc, spirv-val and glslangValidator, which the dev shell has. The module validation here and the
material pass also need spirv-opt/spirv-dis (Arch: `spirv-tools`), and skip themselves with a notice where they are absent.
"""
import atexit
import collections
import concurrent.futures
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.abspath(__file__))
SHADERS = os.path.join(ROOT, "managed/Alloy/Shaders")
MANAGED = os.path.join(ROOT, "managed")
# The sizing tokens of cx_core::alloy::shader::tokens. Any legal value compiles the same shapes.
TOKENS = {"$CAP$": "128", "$SORT$": "32", "$DYNSPH$": "4", "$CUBES$": "64", "$GROUP$": "8", "$SRGB$": "2.2", "$BAND$": "45.0, 0.0667", "$AA$": "3",
          # #352: the hosted post chain built with sharpen + vibrance on (the two hosted option bits), high quality
          "$POSTMASK$": "9", "$SQM$": "2"}
# the cull's record cap, read out of the C# that defines it for the runtime build, so the two are one number
WX_REC_CAP = 1 << int(re.search(r"VkWxRecCap = 1 << (\d+);", open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                       "managed/Alloy/AlloyRenderer.VkWeather.cs")).read()).group(1))
INCLUDE = re.compile(r'^\s*#include\s+"([^"]+\.glsl)"\s*$')
GET = re.compile(r'ShaderSource\.Get\("([^"]+)"\)')
RESREF = re.compile(r'"(cx_\w+)"')
# A file is reached when C# or Rust names it, whether it hands the name straight to ShaderSource.Get or to a helper
# that does (GuiPassVk.Text, say), so reachability reads the quoted file name itself.
NAMED = re.compile(r'"(cx_\w+\.glsl)"')
AUDIT_PASS = re.compile(r"^\s*#pragma\s+cx_pass\s+(?:once|frame|probe)\s+(cx_\w+)\s")

# --- the SPIR-V compile -------------------------------------------------------------------------------------
# The runtime hands each stage to shaderc for one Vulkan environment, after the translator has rewritten the text; the
# numbers that say which environment and where the bindless array sits are read off that code so the two cannot
# drift: the environment off cx_vk's shaderc toolchain, which makes the compile, the rest off the C# beside it.
# Offline the same text goes through glslangValidator's Vulkan target: its relaxed rules gather a
# stage's loose uniforms into one block, as the translator's own CxLoose block does, and --amb/--aml stand in for the
# sampler units and varying locations the translator hands shaderc. A module the compiler accepts is then validated.
# What only a device can answer -- a pipeline refused at creation -- is VkBackend.SelfCheck.Stage's job, which
# ./run-demo.sh runs.
VK_TOOLCHAIN_CS = os.path.join(MANAGED, "Graphics/Vulkan/VulkanToolchain.cs")
_VK_SRC = open(VK_TOOLCHAIN_CS).read()
VK_TOOLCHAIN_RS = os.path.join(ROOT, "rust/cx_vk/src/toolchain/shaderc.rs")
_VK_ENV = re.search(r"\(options, TARGET_ENV_VULKAN, ENV_VERSION_VULKAN_(\d+)_(\d+)\)", open(VK_TOOLCHAIN_RS).read())
if _VK_ENV is None:
    sys.exit(f"{VK_TOOLCHAIN_RS}: no options_set_target_env(options, TARGET_ENV_VULKAN, ENV_VERSION_VULKAN_x_y) "
             "to read the compile's Vulkan environment from")
VK_ENV = "vulkan" + _VK_ENV.expand(r"\1.\2")
VK_UNIFORM_BASE, VK_STORAGE_BASE, VK_IMAGE_BASE = (
    re.search(r"UniformBase = (\d+), StorageBase = (\d+), ImageBase = (\d+)", _VK_SRC).groups())
VK_BINDLESS_SET = re.search(r"BindlessSet = (\d+)", _VK_SRC).group(1)
# The GLSL translator (cx_core::graphics::vk::glsl): its names and constants, read out of it so the offline text is the one
# the runtime compiles.
_VK_GLSL_SRC = "".join(open(os.path.join(ROOT, "rust/cx_core/src/graphics/vk/glsl", f)).read() for f in ("translator.rs", "types.rs"))


def _vk_glsl(pattern):
    m = re.search(pattern, _VK_GLSL_SRC)
    if m is None:
        sys.exit(f"rust/cx_core/src/graphics/vk/glsl: nothing matches {pattern}, which the offline compile takes a name from")
    return m.group(1)


VK_BINDLESS_ARRAY = _vk_glsl(r'"layout\(set = \{\}, binding = 0\) uniform sampler2D (\w+)\[\]')
VK_FLAGS = ["-V", "--target-env", VK_ENV, "-R", "--amb", "--aml",
            "--sub", VK_UNIFORM_BASE, "--sbb", VK_STORAGE_BASE, "--sib", VK_IMAGE_BASE]
VK_BINDLESS_EXT = re.compile(r"^[ \t]*#extension\s+GL_ARB_bindless_texture\b[^\n]*\n?", re.M)
VK_CONSTRUCT = re.compile(r"\bsampler2D\s*\(")
VK_BUILTINS = ((r"\bgl_DrawID\b", "gl_DrawIDARB"), (r"\bgl_BaseInstance\b", "gl_BaseInstanceARB"),
               (r"\bgl_BaseVertex\b", "gl_BaseVertexARB"), (r"\bgl_VertexID\b", "gl_VertexIndex"),
               (r"\bgl_InstanceID\b", "(gl_InstanceIndex - gl_BaseInstanceARB)"))


# The macro a block whose layout follows the device takes its qualifier from.
VK_LAYOUT_MACRO = _vk_glsl(r'const LAYOUT_MACRO: &str = "(\w+)"')

# The diagnostic-view selector: the block carries it under its own name and the name the stages use is a macro over a
# specialization constant.
VK_VIZ, VK_VIZ_MEMBER, VK_VIZ_ON = (_vk_glsl(rf'const VIZ_{n}: &str = "(\w+)"') for n in ("UNIFORM", "MEMBER", "ON"))
VK_VIZ_CONSTANT = _vk_glsl(r"GLSL_VIZ_ON_CONST: u32 = (\d+)")
VK_VIZ_DECL = re.compile(rf"\buniform\s+int\s+{VK_VIZ}\s*;")
VK_VIZ_REDEFINE = re.compile(rf"^[ \t]*#define[ \t]+{VK_VIZ}\b", re.M)


def vk_text(src, layout="scalar"):
    """Mirrors the translator: every `sampler2D(handle)` construction as an index into the bindless sampler array, the
    extension line that declared handles gone, the draw and vertex built-ins in Vulkan's spellings, and a block
    whose layout follows the device resolved to `layout` -- scalar, as a device offering scalarBlockLayout
    resolves it, or std140, where the translator injects nothing and the text's own #ifndef answers."""
    out, at, s = [], 0, VK_BINDLESS_EXT.sub("", src)
    for m in VK_CONSTRUCT.finditer(s):
        if m.start() < at:
            continue
        depth, i = 0, m.end() - 1
        while i < len(s):
            depth += (s[i] == "(") - (s[i] == ")")
            if depth == 0:
                break
            i += 1
        if i >= len(s):
            sys.exit(f"an unclosed sampler2D( construction at character {m.start()}")
        out.append(s[at:m.start()])
        out.append(f"{VK_BINDLESS_ARRAY}[nonuniformEXT(({s[m.end():i]}).x)]")
        at = i + 1
    out.append(s[at:])
    s = "".join(out)
    for pat, rep in VK_BUILTINS:
        s = re.sub(pat, rep, s)
    head = ("#extension GL_EXT_nonuniform_qualifier : require\n"
            "#extension GL_ARB_shader_draw_parameters : require\n")
    if VK_LAYOUT_MACRO in s and layout == "scalar":
        head += ("#extension GL_EXT_scalar_block_layout : require\n"
                 f"#define {VK_LAYOUT_MACRO} scalar\n")
    if f"{VK_BINDLESS_ARRAY}[" in s:
        head += f"layout(set = {VK_BINDLESS_SET}, binding = 0) uniform sampler2D {VK_BINDLESS_ARRAY}[];\n"
    if VK_VIZ_DECL.search(s):
        s = VK_VIZ_DECL.sub(f"uniform int {VK_VIZ_MEMBER};", s)
        s = VK_VIZ_REDEFINE.sub(lambda m: f"#undef {VK_VIZ}\n" + m.group(0), s)
        head += (f"layout(constant_id = {VK_VIZ_CONSTANT}) const bool {VK_VIZ_ON} = false;\n"
                 f"#define {VK_VIZ} ({VK_VIZ_ON} ? {VK_VIZ_MEMBER} : 0)\n")
    v = s.index("#version")
    e = s.index("\n", v) + 1
    return s[:e] + head + s[e:]




def expand_includes(name, depth=0, swap=None):
    """Mirrors ShaderSource.Get: an #include line naming an embedded .glsl is spliced, anything else --
    the engine's own `#include "inc_scriptable"`, a line inside a comment block -- stands. `swap` replaces a
    named library's text, as ContentPrograms replaces cx_host_f with a content stage's region."""
    out = []
    lines = open(os.path.join(SHADERS, name)).read().split("\n")
    for i, line in enumerate(lines):
        m = INCLUDE.match(line)
        if m and swap and m.group(1) in swap:
            out.append(swap[m.group(1)])
        elif m and depth < 8 and os.path.exists(os.path.join(SHADERS, m.group(1))):
            body = expand_includes(m.group(1), depth + 1, swap)
            out.append(body if body.endswith("\n") else body + "\n")
        else:
            out.append(line + ("\n" if i < len(lines) - 1 else ""))
    return "".join(out)


def shaders():
    """Every embedded stage and library, keyed by file name without the extension, includes spliced."""
    out = {}
    for f in sorted(os.listdir(SHADERS)):
        if f.endswith(".glsl"):
            out[f[:-5]] = expand_includes(f)
    if not out:
        sys.exit(f"{SHADERS}: no .glsl files -- did the shaders move?")
    return out


def cs_sources():
    for base, _, files in os.walk(MANAGED):
        for f in sorted(files):
            if f.endswith(".cs"):
                yield os.path.join(base, f)


def rust_sources():
    """The Rust that makes programs, its tests left out: a file only a test names is reached by nothing."""
    for crate in ("cx_core", "cx_alloy"):
        for base, _, files in os.walk(os.path.join(ROOT, "rust", crate, "src")):
            for f in sorted(files):
                if f.endswith(".rs") and "tests" not in f and "tests" not in base:
                    yield os.path.join(base, f)


def audit(g):
    """Every name C# asks ShaderSource for exists, and every file is reached by something."""
    named, resrefs, literals = set(), set(), set()
    for p in cs_sources():
        text = open(p).read()
        named.update(GET.findall(text))
        resrefs.update(RESREF.findall(text))
        literals.update(NAMED.findall(text))
    # a program of Rust's table names its stages with the extension or without
    for p in rust_sources():
        text = open(p, encoding="utf-8").read().split("#[cfg(test)]\nmod tests {")[0]
        resrefs.update(RESREF.findall(text))
        literals.update(NAMED.findall(text))
    included = {m.group(1) for f in g
                for m in (INCLUDE.match(l) for l in open(os.path.join(SHADERS, f + ".glsl")))
                if m}
    # an embedded native stage's passes are named by its own #pragma cx_pass lines, which the host follows
    included |= {m.group(1) + ".glsl" for f in g
                 for m in (AUDIT_PASS.match(l) for l in open(os.path.join(SHADERS, f + ".glsl")))
                 if m}
    files = {f + ".glsl" for f in g}
    bad = 0
    for n in sorted(named - files):
        print(f"audit: C# asks ShaderSource for {n}, which no file answers"); bad = 1
    # A stage file is named by resref, through ShaderStages.Source -- never by a literal.
    for f in sorted(files - named - literals - included):
        if f[:-5] in resrefs:
            continue
        print(f"audit: {f} is not included, named from C# or Rust or an overridable resref -- dead text"); bad = 1
    print(f"audit: {len(files)} embedded .glsl, {len(named)} named from C#, {len(included)} included"
          + (" -- ok" if not bad else ""))
    return bad


# #346, the vanilla bridge: a stage can carry `// $VANILLA <resref>` … `// $VANILLA-END`, and at runtime
# the engine's own copy of that file replaces the region. The fallback inside it is a STUB -- the feature
# off -- so compiling that proves only that the world still renders. What is worth checking offline is the
# real content file against Alloy's environment, which is why this splices from a content checkout when it
# can find one. Set CX_CONTENT_SHD to point elsewhere; missing is not an error, it is the stub's case.
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "tools"))
import paths  # noqa: E402
CONTENT_SHD = os.environ.get("CX_CONTENT_SHD") or paths.get("CONTENT_SHADERS") or ""
import content_stage  # noqa: E402


def stock_tree():
    """The game's own .shd as the client resolves them (content_stage.KEYS: ovr.bif's current set over the old
    base_shaders.bif), written to a temporary tree; empty when the install is not found."""
    d = tempfile.mkdtemp(prefix="cx-stock-")
    atexit.register(shutil.rmtree, d, True)
    for name, text in content_stage.stock_shaders(paths.get("NWN_DIR") or "").items():
        with open(os.path.join(d, name + ".shd"), "w", encoding="latin1") as f:
            f.write(text)
    return d


# #352: the ENGINE's own includes a content file reaches (inc_random, inc_framebuffer, inc_postpr_debug),
# which the runtime resolves off the resource chain and a content checkout never carries. Set CX_STOCK_SHD to
# resolve them from another tree; missing files drop those includes, as an absent chain file would.
STOCK_SHD = os.environ.get("CX_STOCK_SHD") or stock_tree()
# group 2 is the WHOLE-STAGE marker (VanillaShader.Main) or the OVERRIDE one (VanillaShader.Override); a resref spelled as
# a token ($SKYFS$) is not matched
VANILLA = re.compile(r"^([ \t]*)// \$VANILLA(-MAIN|-OVERRIDE)? (\w+)\n(.*?)^[ \t]*// \$VANILLA-END[ \t]*$",
                     re.S | re.M)
# Mirrors VanillaShader.Skip: includes the stage's own environment stands in for, never followed.
SKIP = re.compile(r"^[ \t]*// \$VANILLA-SKIP (.*)$", re.M)


# Mirrors VanillaShader.Supplied: the engine's uniform/varying interface, which the renderer's own
# environment block stands in for and which must never be pulled into an Alloy stage.
SUPPLIED = {"inc_common", "inc_uniforms"}
# ...and VanillaShader.Substituted: the one include a spliced file gets a stand-in for (#350) -- the lit stand-in, or a
# whole stage's. The text is the embedded stand-in itself, so the two cannot drift.
SUBSTITUTED, STANDARD, WHOLE_STANDARD = "inc_standard", "cx_vanstd_f", "cx_vanwhole_f"


def find_shd(name, bases=None):
    for base in bases or (CONTENT_SHD, STOCK_SHD):
        if not os.path.isdir(base):
            continue
        for root, _, files in os.walk(base):
            if name + ".shd" in files:
                return os.path.join(root, name + ".shd")
    return None


def read_shd(name):
    hit = find_shd(name)
    return open(hit).read() if hit else None


# Read off the runtime's include walk: an include that many files deep is dropped, not followed.
INCLUDE_DEPTH = int(re.search(r"const MAX_DEPTH: usize = (\d+);", open(os.path.join(ROOT, "rust/cx_core/src/alloy/shader/content.rs")).read()).group(1))


def expand(text, done, g, depth=0, read=read_shd, standard=STANDARD):
    """A content file's own #includes, resolved out of the checkout -- the C# side resolves them through
    the resource chain, and a cx_* hook file is composed OF them. One visit each PER STAGE (`done` is
    shared across a stage's regions, as VanillaShader.Splice shares its list): the files carry #ifndef
    guards, so a second inclusion is already a no-op in GLSL. An include the checkout does not answer for is
    dropped, which is how the ones the renderer's environment supplies (inc_uniforms) stay out."""
    out = []
    for line in text.split("\n"):
        t = line.lstrip()
        if not t.startswith("#include"):
            out.append(line)
            continue
        m = re.search(r'"([^"]+)"', t)
        if not m or m.group(1) in done or m.group(1) in SUPPLIED or depth >= INCLUDE_DEPTH:
            continue
        done.add(m.group(1))
        if m.group(1) == SUBSTITUTED:
            out += expand(g[standard], done, g, depth + 1, read, standard)
            continue
        hit = read(m.group(1))
        if hit is not None:
            out += expand(hit, done, g, depth + 1, read, standard)
    return out


def main_text(stock, done, g, env, read):
    """Mirrors VanillaShader.MainText: a stage run WHOLE -- includes resolved against the whole-stage stand-in, main()
    renamed CxVanMain, gl_FragColor redirected, every uniform the environment ahead supplies as a macro dropped, and the
    stage's own top-level defines undefined around it. None when it has no main()."""
    text = "\n".join(expand(stock, done, g, read=read, standard=WHOLE_STANDARD))
    if not MAIN_FN.search(text):
        return None
    text = MAIN_FN.sub("void CxVanMain()", text, 1)
    text = content_stage.FRAG_OUT.sub("CxVanOut", text) if DECLARES_MAIN_OUT.search(env) \
        else content_stage.to_working_colour(text)
    names = sorted(set(OWN_DEFINE.findall(env)))
    if names:
        text = re.sub(r"(?m)^[ \t]*uniform\b[^;=\n]*\b(?:" + "|".join(names) + r")[ \t]*(?:=[^;\n]*)?;[^\n]*\n?", "", text)
    env_fov = {n for n in names if n in FOV_MACROS}
    if env_fov:
        text = re.sub(r"(?m)^[ \t]*#[ \t]*define[ \t]+(?:" + "|".join(sorted(env_fov)) + r")\b[^\n]*\n?", "", text)
    undef = "".join(f"#undef {n}\n" for n in dict.fromkeys(OWN_DEFINE.findall(stock)) if n not in env_fov)
    return undef + text + "\n" + undef


FOV_MACROS = frozenset(("fNDCToView", "fPixelToDistanceCoeffModifier", "fFOV"))


MAIN_FN = re.compile(r"\bvoid\s+main\s*\(\s*(?:void)?\s*\)")
# Mirrors VanillaShader.DeclaresMainOut: a wrapper override that declares no CxVanOut gets the working colour.
DECLARES_MAIN_OUT = re.compile(r"(?m)^\s*vec4\s+CxVanOut\s*;")
# Mirrors VanillaShader.StubFn: a function DEFINITION in a stub, anchored on its opening brace.
STUB_FN = re.compile(r"^\s*(?:\w+\s+)+(\w+)\s*\([^)]*\)\s*\{", re.M)
OWN_DEFINE = re.compile(r"^[ \t]*#[ \t]*define[ \t]+(\w+)", re.M)


# Mirrors TargetOverride.Adapter: the two-line bridge from Alloy's entry points to a content inc_target's own, picked
# by what the winning inc_standard calls, as vanilla's stage does.
TGT_PREC = r"(?:(?:lowp|mediump|highp)\s+)?"
TGT_STOCK = re.compile(r"\bvoid\s+ApplyTargetGroundHighlighting\s*\(\s*inout\s+" + TGT_PREC + r"vec4\s+\w+\s*\)")
TGT_STRENGTH = re.compile(r"\bfloat\s+GetTargetGroundHighlightStrength\s*\(\s*(?:void)?\s*\)")
TGT_APPLY = re.compile(r"\bvoid\s+ApplyTargetGroundHighlight\s*\(\s*inout\s+" + TGT_PREC + r"vec4\s+\w+\s*,\s*(?:in\s+)?"
                       + TGT_PREC + r"float\s+\w+\s*\)")
TGT_CALLS_SPLIT = re.compile(r"\bGetTargetGroundHighlightStrength\s*\(")


def target_adapter(text, standard):
    code = COMMENTS_RE.sub(" ", text)
    if standard is not None and TGT_CALLS_SPLIT.search(COMMENTS_RE.sub(" ", standard)):
        if TGT_STRENGTH.search(code) and TGT_APPLY.search(code):
            return ("float CxTargetStrength() { return GetTargetGroundHighlightStrength(); }\n"
                    "void CxTargetApply(inout vec4 c, float s) { ApplyTargetGroundHighlight(c, s); }\n")
        return None
    if TGT_STOCK.search(code):
        # stock inc_standard runs it on the working colour; CxTargetApply is handed display colour
        return ("float CxTargetStrength() { return 1.0; }\n"
                "void CxTargetApply(inout vec4 c, float s) { c.rgb = ApplyColorSpace(c.rgb); ApplyTargetGroundHighlighting(c); "
                "c.rgb = RevertColorSpace(c.rgb); }\n")
    return None


def content_shd(name):
    """Mirrors VanillaShader.FromContent: the content checkout's own copy, never the game's (STOCK_SHD)."""
    hit = find_shd(name, (CONTENT_SHD,))
    return open(hit).read() if hit else None


# A spliced override region keeps an end line of its own, so a program that does not compile with the content copy can
# be rebuilt with the stub, as AlloyRenderer.VkBuild does; the plain end line would be spliced again.
OVERRIDE_SPLICED = re.compile(r"^([ \t]*)// \$VANILLA-OVERRIDE (\w+)\n.*?^[ \t]*// \$VANILLA-END \2[ \t]*$", re.S | re.M)
OVERRIDE_STUBS = {}


def with_override_stubs(stages):
    """Mirrors Programs.ProgramsState.OverrideStub: every spliced override region back at its stub."""
    return tuple(OVERRIDE_SPLICED.sub(lambda m: f"{m.group(1)}// $VANILLA-OVERRIDE {m.group(2)}\n"
                                      + OVERRIDE_STUBS[m.group(2)] + f"{m.group(1)}// $VANILLA-END", s) for s in stages)


def splice(src, seen, g, done=None, read=None, content=None):
    """Replace each marked region with the content repo's copy of that .shd, where one exists -- or, given `read`, with
    that resource chain's. `done` collects the files spliced, which a later content region of the same program treats
    as already included. Given `content` (a reader of content copies), only the override regions are spliced, from it."""
    done = set() if done is None else done
    for m in SKIP.finditer(src):
        done.update(m.group(1).split())
    def one(m):
        indent, hosted, resref, stub = m.group(1), m.group(2), m.group(3), m.group(4)
        if hosted == "-OVERRIDE":
            # Mirrors VanillaShader.Splice's override region: content's copy adapted, else the stub; included either way.
            OVERRIDE_STUBS[resref] = stub
            own = None if read is not None else (content or content_shd)(resref)
            seen.setdefault(resref, None)
            if resref in done:
                return indent + f"// $VANILLA{hosted} {resref}"
            done.add(resref)
            if own is None:
                return m.group(0)
            body = "\n".join(expand(own, done, g, read=read_shd if content is None else lambda n: content(n) or read_shd(n)))
            standard = (content or content_shd)(SUBSTITUTED) or read_shd(SUBSTITUTED)
            adapter = target_adapter(body, standard) if resref == "inc_target" else None
            if adapter is None:
                print(f"vanilla bridge: {resref}.shd does not define the entry point inc_standard.shd calls -- Alloy's stands")
                return m.group(0)
            seen[resref] = find_shd(resref, (CONTENT_SHD,)) if content is None else "a fixture"
            return indent + f"// $VANILLA{hosted} {resref}\n" + body + "\n" + adapter + f"{indent}// $VANILLA-END {resref}"
        if content is not None:
            return m.group(0)
        hit = find_shd(resref) if read is None else ("the chain" if read(resref) is not None else None)
        if hit is None:
            seen.setdefault(resref, None)
            return m.group(0)
        seen[resref] = hit
        if resref in done:      # an earlier region already included it: its functions exist
            return indent + f"// $VANILLA{hosted or ''} {resref}"
        done.add(resref)
        stock = open(hit).read() if read is None else read(resref)
        if hosted:
            body = main_text(stock, done, g, src[:m.start()], read or read_shd)
            if body is None:
                print(f"vanilla bridge: {resref}.shd has no main() to run -- the stub stands")
                return m.group(0)
            return indent + f"// $VANILLA{hosted} {resref}\n" + body
        body = "\n".join(expand(stock, done, g, read=read or read_shd))
        # Mirrors VanillaShader.Validate: every function the stub defines must appear in the spliced text,
        # or the runtime compiles the stub for this region -- so the check does the same rather than
        # accepting text the runtime would reject.
        missing = [n for n in STUB_FN.findall(stub) if not re.search(r"\b" + n + r"\s*\(", body or "")]
        if body is None or missing:
            print(f"vanilla bridge: {resref}.shd " + ("has no main() to host" if body is None
                  else f"does not define {', '.join(missing)}") + " -- the stub stands")
            return m.group(0)
        return (indent + f"// $VANILLA{hosted or ''} {resref}\n"
                + "\n".join(indent + l if l.strip() else "" for l in body.split("\n")))
    return VANILLA.sub(one, src) if read is not None or content is not None or os.path.isdir(CONTENT_SHD) else src


def spliced(g):
    """Every stage with its vanilla-bridge regions replaced from a content checkout, where one exists."""
    seen = {}
    out = {k: splice(v, seen, g) for k, v in g.items()}
    for resref, path in sorted(seen.items()):
        print(f"vanilla bridge: {resref}.shd "
              + (f"spliced from {os.path.relpath(path, os.path.expanduser('~'))}" if path
                 else f"NOT FOUND under {CONTENT_SHD} -- compiled the stub, which checks nothing"))
    return out


# --- #122 material synthesis -------------------------------------------------
# The stock generators, transcribed from the current inc_material.shd's SetupSpecularity (ovr.bif, the set the
# client runs over base_shaders.bif -- content_stage.KEYS), at SHADER_QUALITY_MODE 2. This is the REFERENCE side of the
# comparison: it is written from the engine's shader, not from ours, so a case where the two agree
# says the owned synthesis matches stock, and a case where they deliberately differ says so in place.
SPEC_MIN, ROUGH_MAX, ROUGH_MIN = 0.04, 0.55, 0.125         # fGeneratedSpecularityMin, fGeneratedRoughness{Max,Min}
ENV_SPEC_MOD, ENV_SPEC_MAX, ENV_ROUGH_MOD = 8.0, 0.98, 2.5  # fLegacyEnvMap{Specularity,Roughness}*
SLOT_SPEC, SLOT_ROUGH, SLOT_HEIGHT, SLOT_ENV = 2, 4, 8, 64   # env moved up past #123's flow-map bit


def stock_pbr(declared, slots, env_level, spec_texel, rough_texel):
    """inc_material.shd SetupSpecularity: (fSpecularity, fRoughness, fMetallicness)."""
    mix = lambda a, b, t: a * (1.0 - t) + b * t
    sm = bool(slots & SLOT_SPEC)
    spec = declared[0]
    if spec <= 0.0:
        if sm:
            spec = spec_texel
        elif env_level > 0.0:
            spec = mix(SPEC_MIN, ENV_SPEC_MAX, min(env_level * ENV_SPEC_MOD, 1.0))
        else:
            spec = SPEC_MIN
    rough = declared[1]
    if rough <= 0.0:
        if slots & SLOT_ROUGH:
            rough = rough_texel          # a bound roughness map is taken whole -- no env curve on top
        else:
            if sm:
                rough = mix(ROUGH_MIN, ROUGH_MAX, (1.0 - spec) ** 2)
                if env_level > 0.0:
                    rough = min(rough, mix(ROUGH_MAX, ROUGH_MIN, min(env_level * ENV_ROUGH_MOD, 1.0)))
            elif env_level > 0.0:
                rough = mix(ROUGH_MAX, ROUGH_MIN, min(env_level * ENV_ROUGH_MOD, 1.0))
            else:
                rough = ROUGH_MAX
    metal = declared[2]
    if metal <= 0.0:
        # with a specular map: m = fSpecularity^2, then 25m / (1 + 24m); without one, fMetallicnessModifier 10 *
        # fSpecularity - 10 * fGeneratedSpecularityMin
        m = spec * spec
        metal = min(max((25.0 * m / (1.0 + 24.0 * m)) if sm else (10.0 * spec - 0.4), 0.0), 1.0)
    return spec, rough, metal


def stock_spec_color(base, metal, slots):
    """The generated (not declared) branch of SetupSpecularity's specular colour, GAMMA_CORRECTION == 1."""
    mix = lambda a, b, t: a * (1.0 - t) + b * t
    if slots & SLOT_HEIGHT:
        return mix(1.0, base, metal)
    return mix(min(1.0, base / 0.2176), base, metal)     # ApplyColorSpace(0.5) at gamma 2.2


# (label, GLSL expression yielding one float, expected value). Every expression must fold to a
# constant -- no texture fetch, no uniform.
def material_cases():
    def pbr(declared, slots, env, st=0.0, rt=0.0):
        return f"CxSynthPbr(vec3({declared[0]}, {declared[1]}, {declared[2]}), {slots}, {env}, {st}, {rt})"

    cases = []
    for label, declared, slots, env, st, rt in [
        ("bare material (no maps, no env)", (0.0, 0.0, 0.0), 0, 0.0, 0.0, 0.0),
        ("declared beats the floor", (0.7, 0.3, 0.5), 0, 0.0, 0.0, 0.0),
        ("specular map, nothing declared", (0.0, 0.0, 0.0), SLOT_SPEC, 0.0, 0.25, 0.0),
        ("faint specular map: metal below the old curve's offset", (0.0, 0.0, 0.0), SLOT_SPEC, 0.0, 0.1, 0.0),
        ("declared beats a specular map", (0.7, 0.0, 0.0), SLOT_SPEC, 0.0, 0.25, 0.0),
        ("roughness map beats the env curve", (0.0, 0.0, 0.0), SLOT_ROUGH | SLOT_ENV, 0.5, 0.0, 0.9),
        ("declared beats a roughness map", (0.0, 0.42, 0.0), SLOT_ROUGH, 0.0, 0.0, 0.9),
        ("legacy env-mapped, no maps", (0.0, 0.0, 0.0), SLOT_ENV, 0.4, 0.0, 0.0),
        ("legacy env-mapped, faintly shiny", (0.0, 0.0, 0.0), SLOT_ENV, 0.05, 0.0, 0.0),
        ("env + specular map", (0.0, 0.0, 0.0), SLOT_ENV | SLOT_SPEC, 0.3, 0.6, 0.0),
        ("declared metallicness beats both curves", (0.0, 0.0, 0.8), SLOT_SPEC, 0.0, 0.9, 0.0),
    ]:
        want = stock_pbr(declared, slots, env, st, rt)
        for k, comp in enumerate("xyz"):
            cases.append((f"{label} [{'spec rough metal'.split()[k]}]",
                          f"{pbr(declared, slots, env, st, rt)}.{comp}", want[k]))
    for label, base, metal, slots in [
        ("generated specular colour, dark albedo", 0.1, 0.0, 0),
        ("generated specular colour, metal", 0.4, 0.75, 0),
        ("height-mapped takes white as its base", 0.1, 0.25, SLOT_HEIGHT),
    ]:
        cases.append((label,
                      f"CxSpecColor(vec4(0.0), vec3({base}), {metal}, {slots}).r",
                      stock_spec_color(base, metal, slots)))
    # ...and the declared colour wins outright: 3.0 only if all three channels come back as
    # CustomSpecularColor itself. Compared per channel because a vec3 `==` lowers to OpAll, which is the one
    # step spirv-opt will not fold.
    got = "CxSpecColor(vec4(0.3, 0.6, 0.9, 1.0), vec3(0.1), 0.0, 0)"
    want = "CxLinear(vec3(0.3, 0.6, 0.9))"
    cases.append(("declared CustomSpecularColor wins",
                  " + ".join(f"float({got}.{ch} == {want}.{ch})" for ch in "rgb"), 3.0))
    # inc_material.shd:312 and inc_lighting.shd:341: the per-light surface fade, fSurfaceFadeModifier from the height
    # occlusion and the factor clamp(dot(vSurfaceNormal, L) * fSurfaceFadeModifier, 0, 1); w 0 is a surface without one
    for ao in (1.0, 0.5, 0.0):
        cases.append((f"surface fade from height occlusion {ao}", f"CxSurfFadeOf({ao})", 1.0 / (1.0 + (0.1 - 1.0) * ao * ao)))
    for label, f, L, want in [
        ("surface fade: open surface, light near the horizon", (0.0, 0.0, 1.0, 10.0), (0.9950372, 0.0, 0.0995037), 0.995037),
        ("surface fade: open surface, light overhead", (0.0, 0.0, 1.0, 10.0), (0.0, 0.0, 1.0), 1.0),
        ("surface fade: crevice, light at 60 degrees", (0.0, 0.0, 1.0, 1.0), (0.8660254, 0.0, 0.5), 0.5),
        ("surface fade: light behind the geometry", (0.0, 0.0, 1.0, 10.0), (0.6, 0.0, -0.8), 0.0),
        ("surface fade: none declared", (0.0, 0.0, 0.0, 0.0), (0.6, 0.0, -0.8), 1.0),
    ]:
        cases.append((label, f"CxSurfFadeAt(vec4{f}, vec3{L})", want))
    return cases + physical_cases()


# --- ADR 0026 the glTF view ----------------------------------------------------
# glTF's metal/rough rules, transcribed independently of cx_material.glsl: the factor multiplies the map,
# a factor alone stands, a map alone is taken whole; no metal at all is a dielectric; no roughness at all
# keeps the legacy value; perceptual roughness squares into the engine's alpha, floored at 0.02.
def gltf_pbr(m0, orm_on, orm, legacy, base):
    metal = min(max((m0[0] if m0[0] >= 0 else (1.0 if orm_on else 0.0)) * (orm[2] if orm_on else 1.0), 0.0), 1.0)
    rough = legacy[1]
    if m0[1] >= 0 or orm_on:
        p = min(max((m0[1] if m0[1] >= 0 else 1.0) * (orm[1] if orm_on else 1.0), 0.0), 1.0)
        rough = max(p * p, 0.02)
    f0 = 0.04 + (base - 0.04) * metal
    return (f0, rough, metal)


def env_brdf(nov, perceptual):
    """Karis' published fit, (A, B)."""
    c0, c1 = (-1.0, -0.0275, -0.572, 0.022), (1.0, 0.0425, 1.04, -0.04)
    r = [perceptual * a + b for a, b in zip(c0, c1)]
    a004 = min(r[0] * r[0], 2 ** (-9.28 * nov)) * r[0] + r[1]
    return (-1.04 * a004 + r[2], 1.04 * a004 + r[3])


def physical_cases():
    cases = []
    legacy = (0.1, 0.6, 0.2)
    for label, m0, orm_on, orm, base in [
        ("gltf: declared metal + roughness", (1.0, 0.5, 0.0, 0.0), 0.0, (1.0, 1.0, 1.0), 0.8),
        ("gltf: roughness alone is a dielectric", (-1.0, 0.3, 0.0, 0.0), 0.0, (1.0, 1.0, 1.0), 0.8),
        ("gltf: metal alone keeps the legacy roughness", (0.7, -1.0, 0.0, 0.0), 0.0, (1.0, 1.0, 1.0), 0.5),
        ("gltf: ORM map taken whole", (-1.0, -1.0, 0.0, 0.0), 1.0, (1.0, 0.5, 1.0), 0.5),
        ("gltf: factors multiply the ORM map", (0.5, 0.8, 0.0, 0.0), 1.0, (1.0, 0.5, 0.6), 0.5),
        ("gltf: a mirror is floored", (0.0, 0.0, 0.0, 0.0), 0.0, (1.0, 1.0, 1.0), 0.5),
    ]:
        want = gltf_pbr(m0, orm_on, orm, legacy, base)
        call = (f"CxPhysicalPbr(vec4{m0}, {orm_on}, vec3{orm}, vec3{legacy}, vec3({base}), cxScratch)")
        for k, comp in enumerate("xyz"):
            cases.append((f"{label} [{'spec rough metal'.split()[k]}]", f"{call}.{comp}", want[k]))
    # F0's hue lives in the specular colour: a grey dielectric's is white
    cases.append(("gltf: dielectric specular colour is white",
                  "CxPhysicalColour(vec4(-1.0, 0.3, 0.0, 0.0), 0.0, vec3(1.0), vec3(0.1, 0.6, 0.2), vec3(0.8, 0.2, 0.1)).g", 1.0))
    cases.append(("gltf: nothing declared is not physical",
                  "float(CxPhysical(vec4(-1.0, -1.0, 0.0, -1.0), 0.0))", 0.0))
    cases.append(("gltf: an ORM map alone is physical",
                  "float(CxPhysical(vec4(-1.0, -1.0, 0.0, -1.0), 1.0))", 1.0))
    for nov, pr in [(1.0, 0.0), (0.5, 0.3), (0.1, 0.8)]:
        a, b = env_brdf(nov, pr)
        cases.append((f"env brdf fit A (NoV {nov}, rough {pr})", f"CxEnvBrdf({nov}, {pr}).x", a))
        cases.append((f"env brdf fit B (NoV {nov}, rough {pr})", f"CxEnvBrdf({nov}, {pr}).y", b))
        cases.append((f"multiscatter (F0 1, NoV {nov}, rough {pr})", f"CxMultiScatter(vec3(1.0), {nov}, {pr}).x",
                      1.0 + (1.0 / max(a + b, 0.05) - 1.0)))
    # a dielectric-free lobe gains nothing, and a fully open, head-on view is never specular-occluded
    cases.append(("multiscatter is 1 at F0 0", "CxMultiScatter(vec3(0.0), 0.5, 0.7).x", 1.0))
    # per channel: a coloured F0 gains in the channel it reflects and not in the one it does not
    a, b = env_brdf(0.5, 0.3)
    cases.append(("multiscatter is per channel (R of a red F0)", "CxMultiScatter(vec3(1.0, 0.0, 0.0), 0.5, 0.3).r",
                  1.0 + (1.0 / max(a + b, 0.05) - 1.0)))
    cases.append(("multiscatter is per channel (G of a red F0)", "CxMultiScatter(vec3(1.0, 0.0, 0.0), 0.5, 0.3).g", 1.0))
    cases.append(("specular occlusion is 1 unoccluded", "CxSpecOcclusion(1.0, 1.0, 0.3)", 1.0))
    return cases


# CxPhysicalPbr returns its colour through an out parameter; these give a fold an lvalue and a way to read it.
FOLD_HELPERS = ("vec3 cxScratch;\n"
                "vec3 CxPhysicalColour(vec4 m0, float o, vec3 orm, vec3 l, vec3 b)\n"
                "{ vec3 c; CxPhysicalPbr(m0, o, orm, l, b, c); return c; }\n"
                "float CxSurfFadeAt(vec4 f, vec3 L) { cxSurfFade = f; return CxSurfFade(L); }\n")


def fold(prelude, expr, tmp):
    """Compile a fragment stage whose only output is `expr` and read the constant it folds to."""
    src = (prelude + "\n" + FOLD_HELPERS + "layout(location = 0) out vec4 cxProbe;\n"
           "void main() { cxProbe = vec4(" + expr + "); }\n")
    frag, spv = os.path.join(tmp, "fold.frag"), os.path.join(tmp, "fold.spv")
    open(frag, "w").write(src)
    for cmd in (["glslangValidator"] + VK_FLAGS + ["-o", spv, frag], ["spirv-opt", "-O", spv, "-o", spv],
                ["spirv-dis", spv]):
        r = subprocess.run(cmd, capture_output=True, text=True)
        if r.returncode:
            return None, (r.stdout + r.stderr)
    dis = r.stdout
    consts = dict(re.findall(r"(%\S+) = OpConstant %float ([-\d.e+]+)", dis))
    comp = dict(re.findall(r"(%\S+) = OpConstantComposite %v4float (%\S+)", dis))
    m = re.search(r"OpStore %cxProbe (%\S+)", dis)
    if not m:
        return None, "no store to the probe output -- did the expression get optimised away?"
    v = m.group(1)
    if v in comp:
        v = comp[v]
    if v not in consts:
        return None, f"{v} did not fold to a constant (a uniform or texture fetch leaked into the expression)"
    return float(consts[v]), None


def check_material(g):
    """#122: the synthesis chain folded off-device and compared against the stock generators."""
    missing = [t for t in ("glslangValidator", "spirv-opt", "spirv-dis") if shutil.which(t) is None]
    if missing:
        print(f"material synthesis: SKIPPED -- no {', '.join(missing)} (Arch: spirv-tools)")
        return 0
    # The real lit stage minus its main, so the folds see whatever C# actually splices into the chain.
    # The cut is the stage's own `void main()` -- wherever in the #include chain it comes from -- because
    # every declaration the folds need is above it and the whole body below it belongs to that one function.
    def cut(lit):
        m = MAIN_FN.search(lit)
        if m is None:
            sys.exit("cx_ownlit_fs has no void main() -- the material prelude broke")
        prelude = lit[: m.start()]
        for tok, val in TOKENS.items():
            prelude = prelude.replace(tok, val)
        return re.sub(r"(layout\(location = 0\) )?out vec4 frag;", "", prelude)   # our own probe output replaces it
    prelude, stub = cut(g["cx_ownlit_fs"]), cut(with_override_stubs((g["cx_ownlit_fs"],))[0])
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        for label, expr, want in material_cases():
            got, err = fold(prelude, expr, tmp)
            if err is not None and stub != prelude:
                got, err = fold(stub, expr, tmp)
                if err is None:
                    print("material synthesis: fallback -- the content inc_target.shd does not compile here, "
                          "so the folds read Alloy's shape, as at runtime")
                    prelude = stub
            if err is not None:
                print(f"material: {label}: FAILED -- {err.strip().splitlines()[0]}")
                bad = 1
            elif abs(got - want) > 1e-5:
                print(f"material: {label}: FAILED -- got {got:.6f}, stock says {want:.6f}")
                bad = 1
    print(f"material synthesis: {'ok' if not bad else 'FAILED'} "
          f"({len(material_cases())} cases against inc_material.shd)")
    return bad


# Program linkage: which stages link together, by file name -- an overridable stage is named by its
# resref, the depth-only ones (no resref) by the class and constant they were reached by. #339 took the
# tessellation out with the custom water shader: water is a plain vertex/fragment pair again, like every
# other class here.
def define(src, text):
    """CX.Alloy.ShaderStages.WithDefine, character for character: the #define goes immediately after the
    #version line, whatever that line says. A stage with no version line is a stage this would splice
    nothing into and link as the shipped program, which would report a variant as checked when it was
    not -- so it raises instead."""
    v = src.index("#version")
    e = src.index("\n", v) + 1
    return src[:e] + f"#define {text}\n" + src[e:]


def nosun(src):
    """CX.Alloy.Programs.WithoutSunSoft: the one define that compiles the sun's blocker search and disc out.
    A device short of the two raw cascade views runs THIS text, so the no-soft-sun arm has to compile too --
    it is the fallback that keeps a lit program at all on such a device."""
    return src.replace("#define CX_SUN_SOFT 1", "// CX-49: the soft sun filter is OFF -- too few fragment texture units for its raw cascade views")


# The lit programs that fill the G-buffer, cut for what lies on a frame's surfaces (rust/cx_core/src/alloy/shader/surfaces.rs):
# the defines of each cut, and which cuts a program has (`Id::takes`).
def _rust_shader(file, pattern):
    found = re.findall(pattern, open(os.path.join(ROOT, "rust/cx_core/src/alloy/shader", file)).read())
    if not found:
        sys.exit(f"rust/cx_core/src/alloy/shader/{file}: nothing matches {pattern}, which the offline compile takes the cuts from")
    return found


CUTS = {on.lower(): re.findall(r"#define (\w+) 1", defines)
        for on, defines in _rust_shader("surfaces.rs", r'Self::(\w+) => "((?:#define \w+ 1\\n)+)"')}
CUT_TWINS = {"LitDeferred": "clustered lit (deferred twin)", "LitDeferredNoSun": "clustered lit (deferred twin, deferred sun)",
             "LitDeferredNoSoft": "clustered lit (no soft sun, deferred twin)"}
CUT_OF = [(CUT_TWINS[p], on.lower()) for ons, ps in _rust_shader("program.rs", r"((?:Surfaces::\w+[ |]*)+)=> matches!\(self, ([^)]*)\)")
          for p in re.findall(r"Self::(\w+)", ps) for on in re.findall(r"Surfaces::(\w+)", ons)]


def cut(src, on):
    """Surfaces::cut: the stage under the defines that say what frames of surfaces `on` have none of."""
    for d in reversed(CUTS[on]):
        src = define(src, f"{d} 1")
    return src


# The programs of the table below that rust/cx_shader_check does not build: the hosted post chain's stage, whose text the
# shim makes, the read-backs and the halo fade, which no table of the renderer's holds, the two wrappers at their stubs,
# and what ships in another form alone: the plain casters (layered) and the lit program without the soft sun (blended and
# deferred). A program added below needs its name here unless the renderer's own tables hold it.
LEFT_HERE = {"caster depth", "caster depth (alpha-tested)",
             "post stack fbpost (hosted content chain)", "read-back (float x1)", "read-back (float x2)", "read-back (uint x1)",
             "read-back (uint x4)", "halo occlusion fade", "sky (stub)", "pass wrapper (stub)", "clustered lit (no soft sun)"}


def programs(g):
    progs = {
        "fullbright": (g["cx_own_vs"], g["cx_own_fs"]),
        "fullbright (reflecting)": (define(g["cx_own_vs"], "CX_UNLIT_ENV 1"), define(g["cx_own_fs"], "CX_UNLIT_ENV 1\nuniform sampler2D uFlowTex;")),
        "depth prepass": (g["cx_depth_v"], g["cx_depth_f"]),
        "keyhole depth prepass": (g["cx_depthkey_v"], g["cx_depthkey_f"]),
        # Programs.EnsureDepthFeatProgram: the lit vertex text under the cutout/displaced depth stage
        "feature depth prepass": (g["cx_ownlit_vs"], g["cx_depthfeat_f"]),
        "caster depth": (g["cx_cast_vs"], g["cx_cast_fs"]),
        "caster depth (alpha-tested)": (g["cx_castmask_v"], g["cx_castmask_f"]),
        "clustered lit": (g["cx_ownlit_vs"], g["cx_ownlit_fs"]),
        # CX-49: the arm Programs.WithoutSunSoft builds where the device cannot seat the sun's raw cascade
        # views -- plain and deferred, because the twins are spliced from whichever text the lit build used
        "clustered lit (no soft sun)": (g["cx_ownlit_vs"], nosun(g["cx_ownlit_fs"])),
        "clustered lit (no soft sun, deferred twin)": (g["cx_ownlit_vs"], nosun(g["cx_ownlit_fs"]).replace("#version 460 core\n", "#version 460 core\n#define CX_DEFERRED 1\n#define CX_GBUF_OUT 1\n", 1)),
        # CX-188: the deferred twin -- the same two defines Programs.WithDeferred injects, in the same place
        "clustered lit (deferred twin)": (g["cx_ownlit_vs"], g["cx_ownlit_fs"].replace("#version 460 core\n", "#version 460 core\n#define CX_DEFERRED 1\n#define CX_GBUF_OUT 1\n", 1)),
        "clustered lit (deferred twin, deferred sun)": (g["cx_ownlit_vs"], define(define(define(nosun(g["cx_ownlit_fs"]), "CX_DEFERRED 1"), "CX_GBUF_OUT 1"), "CX_DEFERRED_SUN 1")),
        # the near surface's own vertices under the deferred twin, and under the depth prepass's stage
        "near snow surface": (g["cx_snowsheet_v"], define(define(define(g["cx_ownlit_fs"], "CX_GBUF_OUT 1"), "CX_DEFERRED 1"), "CX_SNOW_SHEET 1")),
        "near snow surface depth": (g["cx_snowsheet_v"], g["cx_depth_f"]),
        "near snow surface vertices": (g["cx_snowsheet_c"],),
        "clustered lit (decal layer writer)": (g["cx_ownlit_vs"], g["cx_ownlit_fs"].replace("#version 460 core\n", "#version 460 core\n#define CX_DECAL_WRITE 1\n", 1)),
        "clustered lit (blended)": (g["cx_ownlit_vs"], define(define(nosun(g["cx_ownlit_fs"]), "CX_NO_HOT 1"), "CX_BLENDED_LIT 1")),
        "clustered lit (glass)": (g["cx_ownlit_vs"], define(define(define(nosun(g["cx_ownlit_fs"]), "CX_NO_HOT 1"), "CX_BLENDED_LIT 1"), "CX_GLASS 1")),
        "clustered lit (oit foliage)": (g["cx_ownlit_vs"], define(nosun(g["cx_ownlit_fs"]), "CX_OIT_FOLIAGE 1")),
        "clustered lit (glow)": (g["cx_ownlit_vs"], define(define(define(nosun(g["cx_ownlit_fs"]), "CX_NO_HOT 1"), "CX_BLENDED_LIT 1"), "CX_GLOW_WRITE 1")),
        "coverage layer seed": (g["cx_fullscreen_v"], g["cx_a2cseed_f"]),
        "coverage layer resolve": (g["cx_fullscreen_v"], g["cx_a2cres_f"]),
        "post bloom downsample": (g["cx_post_vs"], g["cx_bloomdn_fs"]),
        "post bloom upsample": (g["cx_post_vs"], g["cx_bloomup_fs"]),
        "post bloom (compute)": (g["cx_bloom_cs"],),
        "post bloom (compute, packed levels)": (define(g["cx_bloom_cs"], "CX_BLOOM_PACKED 1"),),
        "hdr space bracket (compute)": (g["cx_hdrspace_cs"],),
        "post resolve": (g["cx_post_vs"], g["cx_resolve_fs"]),
        "post stack gamma": (g["cx_post_vs"], g["cx_postgam_fs"]),
        "post stack toon": (g["cx_post_vs"], g["cx_toon_fs"]),
        "post stack sharpen": (g["cx_post_vs"], g["cx_sharpen_fs"]),
        "post stack vibrance": (g["cx_post_vs"], g["cx_vibrance_fs"]),
        "post stack fbpost (hosted content chain)": (g["cx_post_vs"], g["cx_fbpost_fs"]),
        "post stack aa edges": (g["cx_post_vs"], g["cx_smaaedge_fs"]),
        "post stack aa weights": (g["cx_post_vs"], g["cx_smaawgt_fs"]),
        "post stack aa blend": (g["cx_post_vs"], g["cx_smaablend_fs"]),
        "ssao visibility": (g["cx_post_vs"], g["cx_ssao_fs"]),
        "ssao blur": (g["cx_post_vs"], g["cx_ssaoblur_fs"]),
        "ssao accumulate": (g["cx_fullscreen_v"], g["cx_aoaccum_f"]),
        "halos": (g["cx_halo_vs"], g["cx_halo_fs"]),
        "weather cull": (define(g["cx_wx_cull_cs"], f"CX_WX_REC_CAP {WX_REC_CAP}u"),),
        "weather cull (wave)": (define(define(g["cx_wx_cull_cs"], f"CX_WX_REC_CAP {WX_REC_CAP}u"), "CX_WX_WAVE 1"),),
        "weather rain": (g["cx_weather_vs"], g["cx_rain_fs"]),
        "weather snow": (g["cx_weather_vs"], g["cx_snow_fs"]),
        # AlloyRenderer.VkWxMeshEnsure: the same field through task and mesh stages where the device offers them
        "weather rain (mesh)": (g["cx_wx_task"], g["cx_wx_mesh"], g["cx_rain_fs"]),
        "weather snow (mesh)": (g["cx_wx_task"], g["cx_wx_mesh"], g["cx_snow_fs"]),
        "weather splash": (g["cx_splash_vs"], g["cx_splash_fs"]),
        "weather splash pre": (g["cx_splash_cs"],),
        "weather motion vectors": (define(g["cx_weather_vs"], "CX_MOTION 1"), g["cx_wx_mot_f"]),
        "weather storm bolts": (g["cx_storm_v"], g["cx_storm_f"]),
        "weather storm sky": (g["cx_post_vs"], g["cx_stormsky_f"]),
        "motion vectors": (g["cx_fullscreen_v"], g["cx_motioncam_f"]),
        "fsr sky coverage": (g["cx_fullscreen_v"], g["cx_skycov_f"]),
        "fsr bare-sky fog": (g["cx_fullscreen_v"], g["cx_skyfog_f"]),
        "dof sky coverage": (g["cx_fullscreen_v"], g["cx_dofsky_f"]),
        "world alpha": (g["cx_fullscreen_v"], g["cx_opaque_f"]),
        "steady depth": (g["cx_fullscreen_v"], g["cx_steadydepth_f"]),
        "mover motion": (g["cx_motion_v"], g["cx_motion_f"]),
        "taa resolve": (g["cx_fullscreen_v"], g["cx_taa_f"]),
        "mip chain (hi-Z)": (define(g["cx_spd_c"], "CX_SPD_HIZ 1"),),
        "mip chain (colour)": (g["cx_spd_c"],),
        "ssr trace": (g["cx_fullscreen_v"], g["cx_ssrtrace_f"]),
        "ssr resolve": (g["cx_fullscreen_v"], g["cx_ssrres_f"]),
        "ssr history": (g["cx_fullscreen_v"], g["cx_ssrhist_f"]),
        "post stack taa": (g["cx_post_vs"], g["cx_taa_fs"]),
        "highlight composite": (g["cx_fullscreen_v"], g["cx_hilitecomp_f"]),
        "highlight resolve": (g["cx_fullscreen_v"], g["cx_hiliteres_f"]),
        "owned water": (g["cx_water_vs"], g["cx_water_fs"]),
        "fluid water": (g["cx_flwater_vs"], g["cx_flwater_fs"]),
        "fluid fft init": (g["cx_flfft_init_cs"],),
        "fluid fft spec": (g["cx_flfft_spec_cs"],),
        "fluid fft h": (g["cx_flfft_h_cs"],),
        "fluid fft v": (g["cx_flfft_v_cs"],),
        "fluid fft pack": (g["cx_flfft_pack_cs"],),
        "fluid obstacle": (g["cx_flobs_cs"],),
        "fluid obstacle depth": (g["cx_flobs_v"], g["cx_flobs_f"]),
        "fluid obstacle diffuse": (g["cx_flobs_diff_cs"],),
        "fluid obstacle apply": (g["cx_flobs_up_cs"],),
        "fluid flow iter": (g["cx_flflow_it_cs"],),
        "fluid flow grad": (g["cx_flflow_gr_cs"],),
        "fluid ns advect": (g["cx_flns_adv_cs"],),
        "fluid ns div": (g["cx_flns_div_cs"],),
        "fluid ns sor": (g["cx_flns_sor_cs"],),
        "fluid ns project": (g["cx_flns_prj_cs"],),
        "fluid ripples": (g["cx_flrip_cs"],),
        "fluid buoyancy probes": (g["cx_flbob_cs"],),
        "fluid ground wet": (g["cx_flwet_cs"],),
        "spill floor": (g["cx_flobs_v"], g["cx_spfloor_f"]),
        "ground colour": (g["cx_flobs_v"], g["cx_ground_f"]),
        "spill": (g["cx_spill_cs"],),
        "fluid particles (compute)": (g["cx_flpart_cs"],),
        "fluid splash": (g["cx_flpart_vs"], g["cx_flpart_fs"]),
        "fluid underwater": (g["cx_post_vs"], g["cx_flunder_fs"]),
        "instanced grass": (g["cx_grass_vs"], g["cx_grass_fs"]),
        "grass depth prepass": (define(g["cx_grass_vs"], "CX_GRASS_UNLIT 1"), g["cx_grassdepth_f"]),
        "grass scatter": (g["cx_grass_c"],),
        "grass tufts": (g["cx_grasstuft_c"],),
        "hi-Z reduce (from depth)": (g["cx_hiz_c"].replace("#version 460 core\n", "#version 460 core\n#define CX_HIZ_FIRST 1\n", 1),),
        "hi-Z reduce (mip to mip)": (g["cx_hiz_c"],),
        **{f"read-back ({t} x{n})": (g["cx_readback_c"].replace("#version 460 core\n", f"#version 460 core\n{d}#define CX_READBACK_WORDS {n}\n", 1),)
           for t, d, n in (("float", "", 1), ("float", "", 2), ("uint", "#define CX_READBACK_UINT 1\n", 1), ("uint", "#define CX_READBACK_UINT 1\n", 4))},
        "grass blades": (g["cx_gblade_vs"], g["cx_gblade_fs"]),
        # the far blades' twin, lit by the tuft at the vertex (the table's GrassBladeFar)
        "grass blades (far)": (define(g["cx_gblade_vs"], "CX_GRASS_FAR 1"), define(g["cx_gblade_fs"], "CX_GRASS_FAR 1")),
        # the depth and velocity variants compile the vertex light rig out (GrassField.UnlitOn), and the velocity
        # arm in (GrassField.MotionOn), as the program table's grass depth entries make them
        "grass blade depth": (define(g["cx_gblade_vs"], "CX_GRASS_UNLIT 1"), g["cx_gblade_df"]),
        "grass motion vectors": (define(define(g["cx_grass_vs"], "CX_GRASS_UNLIT 1"), "CX_MOTION 1"), define(g["cx_grassdepth_f"], "CX_MOTION 1")),
        "grass blade motion vectors": (define(define(g["cx_gblade_vs"], "CX_GRASS_UNLIT 1"), "CX_MOTION 1"), define(g["cx_gblade_df"], "CX_MOTION 1")),
        "particles": (g["cx_part_v"], g["cx_part_f"]),
        "particle effects": (g["cx_partfx_v"], g["cx_partfx_f"]),
        "clustered light build": (g["cx_cluster_cs"],),
        "deferred lights": (g["cx_deferred_cs"],),
        "deferred sun": (g["cx_defsun_cs"],),
        "oit foliage light": (g["cx_oitfol_cs"],),
        "oit foliage light (wave lockstep)": (define(g["cx_oitfol_cs"], "CX_WALK_WAVE 1"),),
        # CX-188: the film's own dispatch (DeferredLights._progFilm), and the "every light" escapes' variant
        # (DeferredLights.SelectEscape): the walk's in-loop hardware tap
        "deferred lights (film pass)": (g["cx_deferred_cs"].replace("#version 460 core\n", "#version 460 core\n#define CX_FILM_PASS 1\n", 1),),
        "deferred lights (in-loop taps)": (g["cx_deferred_cs"].replace("#version 460 core\n", "#version 460 core\n#define CX_SH_INLOOP 1\n", 1),),
        "deferred lights (wave lockstep)": (g["cx_deferred_cs"].replace("#version 460 core\n", "#version 460 core\n#define CX_WALK_WAVE 1\n", 1),),
        "deferred lights (film pass, wave lockstep)": (g["cx_deferred_cs"].replace("#version 460 core\n", "#version 460 core\n#define CX_FILM_PASS 1\n#define CX_WALK_WAVE 1\n", 1),),
        "deferred shadow record": (g["cx_defshadow_cs"],),
        "deferred shadow record (wave lockstep)": (define(g["cx_defshadow_cs"], "CX_WALK_WAVE 1"),),
        "light volume fill": (g["cx_lightvol_c"],),
        "mover debt": (g["cx_moverdebt"],),
        "mover apply": (g["cx_moverapply"],),
        "volumetric fog light": (g["cx_vfog_cs"],),
        "volumetric fog integrate": (g["cx_vfogsum_cs"],),
        "halo occlusion fade": (g["cx_haloocc_c"],),
        "gui": (g["cx_gui_v"], g["cx_gui_f"]),
        "model coverage resolve": (g["cx_fullscreen_v"], g["cx_mvcover_f"]),
        "model oit resolve": (g["cx_fullscreen_v"], g["cx_mvoit_f"]),
        "trigger highlight": (g["cx_fullscreen_v"], g["cx_hilitetrig_f"]),
        "highlight glow": (g["cx_gobglow_v"], g["cx_gobglow_f"]),
        "highlight glow occluder": (g["cx_ownlit_vs"], g["cx_glowoccl_f"]),
        "oit resolve": (g["cx_fullscreen_v"], g["cx_oitresolve_f"]),
        "oit resolve (compute)": (g["cx_oitresolve_cs"],),
        "oit resolve (reactive)": (g["cx_fullscreen_v"], define(g["cx_oitresolve_f"], "CX_OIT_REACT_ONLY 1")),
        "light beams (scene database)": (g["cx_beamdb_v"], g["cx_beam_f"]),
        "lightmap bake": (g["cx_bake_v"], g["cx_bake_f"]),
        "lightmap encoder": (g["cx_bakeenc_c"],),
        "weather map scatter": (g["cx_wx_scat_c"],),
        "weather map integrate": (g["cx_wx_int_c"],),
        "weather shelter cache": (g["cx_wx_shel_c"],),
        "weather snow downsample": (g["cx_wx_snowdn_c"],),
        "weather snow blur": (g["cx_wx_snowblur_c"],),
        "sky visibility bake": (g["cx_skybake"],),
        # The two sky wrappers at their STUBS -- what the retry compiles when a stage or a declared pass is
        # not spliced. The real ones go through native_programs() with the fixture's native stages hosted.
        "sky (stub)": (g["cx_own_vs"], g["cx_sky_fs"]),
        "pass wrapper (stub)": (g["cx_pass_cs"],),
        "weather noise tile": (g["cx_wx_noise_c"],),
        "weather lump tile": (g["cx_wx_clump_c"],),
        "weather ripple tile": (g["cx_wx_ripl_c"],),
        "air dust": (g["cx_airdust_cs"],),
        "air dust up": (g["cx_fullscreen_v"], g["cx_airdustup"]),
        "air particles": (g["cx_airpart_v"], g["cx_airpart_f"]),
        "air ribbons": (g["cx_airribbon_v"], g["cx_airribbon_f"]),
        "theme transition": (g["cx_fullscreen_v"], g["cx_theme_f"]),
        "area change": (g["cx_fullscreen_v"], g["cx_areaswap_f"]),
    }
    progs.update({f"{twin}, {on}": (progs[twin][0], cut(progs[twin][1], on)) for twin, on in CUT_OF})
    return progs


# Stage count -> the file extensions glslangValidator infers each stage from.
EXTS = {1: ("comp",), 2: ("vert", "frag"), 3: ("task", "mesh", "frag"), 4: ("vert", "tesc", "tese", "frag")}


SIDE_EFFECTS = re.compile(r"\b(atomic\w*|imageStore|imageAtomic\w*|gl_FragDepth)\b|\blayout\([^)]*\)\s*(?!readonly)(?:coherent\s+|volatile\s+|restrict\s+)*buffer\b")


def check_early_z(progs):
    """A fragment-stage side effect (SSBO/image store or atomic, gl_FragDepth) costs the program its early-Z,
    so every stage an opaque draw uses must preprocess clean.
    CX-188's deferred twin is checked here too: it draws the OPAQUE and CUTOUT classes, so early-Z is the
    whole point of it, and its G-buffer outputs are plain fragment outputs, not side effects."""
    with tempfile.TemporaryDirectory() as tmp:
        def effects(name):
            src = progs[name][1]
            for tok, val in TOKENS.items():
                src = src.replace(tok, val)
            p = os.path.join(tmp, "ez.frag"); open(p, "w").write(src)
            r = subprocess.run(["glslangValidator", "-E", p], capture_output=True, text=True)
            return sorted({m.group(0).split("(")[0].strip() for m in SIDE_EFFECTS.finditer(r.stdout)})
        bad = 0
        for name, want in (("clustered lit", False), ("clustered lit (deferred twin)", False),
                           ("clustered lit (no soft sun, deferred twin)", False),
                           ("clustered lit (deferred twin, deferred sun)", False),
                           ("owned water", False), ("fluid water", False), ("grass blades", False)):
            got = effects(name)
            ok = bool(got) == want
            print(f"early-z: {name}: {'ok' if ok else 'FAILED'} ({'side effects: ' + ', '.join(got) if got else 'no side effects'})")
            bad |= not ok
        return bad


# What a cut's defines promise of a frame that draws with it (`Surfaces::on`, and `stained` for the draw's own word), as
# what the stage makes of it: the parts of uWeather that are 0, and what the gates of the stains come to.
CUT_WEATHER = {"CX_NO_RAIN": "xzw", "CX_NO_SNOW": "yw"}
CUT_GATES = {"CX_NO_STAINS": (("uDecal >= 5", "false"), ("d.ext2.y < 0.0", "false"), ("(int(d.ext2.y) >> 4) & 63", "0"))}
# What is read of the record's word beside its water and blood: the material's own bits.
CUT_WORD = ("int(d.ext2.y) & 1)", "(abs(int(d.ext2.y)) >> 1) & 7")
# What these libraries declare and a cut still reads. `dry` is what every frame there is pays for.
CUT_LIBS = ("cx_wx_lib.glsl", "cx_spill_relief.glsl", "cx_spill_sunk.glsl", "cx_spill_blade.glsl", "cx_fluidblk.glsl")
CUT_READS = {"dry": "uFlCounts uFlFallCtrl uFlOrigin uTrackBounds uWxRun uWxTrack"}
CUT_READS["rain"] = CUT_READS["dry"] + (" uCoverLayer uCoverVp uSnowLook uWeather uWeatherLook uWxCache uWxEdge uWxMap uWxMapP uWxMapXf"
                                        " uWxNoise uWxRipple uWxShelter")
CUT_READS["snow"] = CUT_READS["rain"] + (" uCoverEsm uCoverEsmP uSnowArea uSnowClump uSnowForm uSnowLight uSnowMap uSnowMapXf"
                                        " uSnowPom")


def optimised(src, tmp, name):
    """Fragment stage `src` with all that is dead in it gone: the names it reads, and how many it has of each instruction."""
    d = os.path.join(tmp, re.sub(r"[^A-Za-z0-9_.()-]", "_", name))
    os.makedirs(d, exist_ok=True)
    for tok, val in TOKENS.items():
        src = src.replace(tok, val)
    open(os.path.join(d, "stage.frag"), "w").write(vk_text(src))
    for cmd in (["glslangValidator"] + VK_FLAGS + ["stage.frag"], ["spirv-opt", "-O", "frag.spv", "-o", "frag.spv"],
                ["spirv-dis", "--no-header", "frag.spv"]):
        r = subprocess.run(cmd, cwd=d, capture_output=True, text=True)
        if r.returncode:
            return None, (r.stdout + r.stderr).strip()
    dis = r.stdout
    member = {(t, i): n for t, i, n in re.findall(r'OpMemberName %(\S+) (\d+) "([^"]+)"', dis)}
    number = dict(re.findall(r"%(\S+) = OpConstant %u?int (\d+)", dis))
    points = dict(re.findall(r"%(\S+) = OpTypePointer \w+ %(\S+)", dis))
    outside = {v: points[t] for v, t, where in re.findall(r"%(\S+) = OpVariable %(\S+) (\w+)", dis) if where not in ("Function", "Private")}
    body = dis[dis.index(" OpFunction "):]
    reads = {member.get((outside[v], number.get(at)), v)
             for v, at in re.findall(r"= Op(?:Load|AccessChain|ImageTexelPointer) %\S+ %(\S+)(?: %(\S+))?", body) if v in outside}
    return reads, collections.Counter(re.findall(r"\b(Op[A-Z]\w+)", body) + re.findall(r"= OpExtInst %\S+ %\S+ (\w+)", body))


def check_cuts(progs):
    """A cut (`Surfaces::cut`) has to be the whole stage for the frames that draw with it, and no more than they need.

    Its defines take code out; what makes that right is the decision in Rust, which names a cut only while the terms behind it are
    nothing. So the whole stage, without the defines and with those facts written into it instead, has to come to the same
    reads and the same instructions. Code put behind a define that no fact makes nothing is in the one and not in the other, and would
    be a surface that changes with the weather.

    And what a cut still reads of the weather, the spills and the fluid water is written down: one name more, or one more
    read of the word in the draw's record, is a term that frames without it pay for on every pixel. Cover it in surfaces.rs, or
    add it here."""
    missing = [t for t in ("glslangValidator", "spirv-opt", "spirv-dis") if shutil.which(t) is None]
    if missing:
        print(f"cuts: SKIPPED -- no {', '.join(missing)} (Arch: spirv-tools)")
        return 0
    libs = "".join(expand_includes(f) for f in CUT_LIBS)
    declared = set(re.findall(r"^\s*(?:layout\([^)]*\)\s*)?uniform\s+\w+\s+(\w+)", libs, re.M))
    declared |= {n for block in re.findall(r"^layout\([^)]*\)\s*uniform\s+\w+\s*\{(.*?)\};", libs, re.M | re.S)
                 for n in re.findall(r"^\s*\w+\s+(\w+)[^;]*;", block, re.M)}

    def one(at, tmp):
        twin, on = at
        whole, short, bad = progs[twin][1], progs[f"{twin}, {on}"][1], []
        gone = {c for d in CUTS[on] for c in CUT_WEATHER.get(d, "")}
        pins = ", ".join("0.0" if c in gone else f"uWeather.{c}" for c in "xyzw")
        facts = (("uniform vec4 uWeather;", f"uniform vec4 uWeather;\n#define uWeather vec4({pins})"), *(g for d in CUTS[on] for g in CUT_GATES.get(d, ())))
        known = whole
        for text, comes_to in facts:
            if text not in known:
                bad.append(f"the stage does not say `{text}` any more: write down here what gates that term, and what it comes to")
            known = known.replace(text, comes_to)
        name = re.sub(r"\W+", "_", f"{twin} {on}")
        (reads, ops), (want, want_ops), (_, all_ops) = (optimised(s, tmp, f"{name}_{k}") for k, s in enumerate((short, known, whole)))
        for r, why in ((reads, ops), (want, want_ops)):
            if r is None:
                return None, [f"it does not compile: {why}"]
        if want - reads:
            bad.append(f"it lacks {', '.join(sorted(want - reads))}, which a frame that draws with it may have")
        if ops != want_ops:
            lacks = ", ".join(f"{k} {want_ops[k]} -> {ops[k]}" for k in sorted(set(ops) | set(want_ops)) if ops[k] != want_ops[k])
            bad.append(f"it is not the whole stage with its terms at nothing: {lacks}")
        worn, allowed = reads & declared, set(CUT_READS[on].split())
        if worn != allowed:
            bad.append("of the weather and the fluids it " + " and ".join(
                f"{says} {', '.join(sorted(n))}" for says, n in (("reads", worn - allowed), ("no longer reads", allowed - worn)) if n))
        p = os.path.join(tmp, name + ".frag")
        open(p, "w").write(short)
        word = subprocess.run(["glslangValidator", "-E", p], capture_output=True, text=True).stdout
        for bits in CUT_WORD:
            word = word.replace(bits, "", 1)
        for line in (l.strip() for l in word.split("\n") if re.search(r"\bext2\s*\.\s*y\b", l)):
            bad.append(f"it still reads the wet and bloody word: {line}")
        return (sum(ops.values()), sum(all_ops.values())), bad

    failed = 0
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        for (twin, on), (size, bad) in zip(CUT_OF, pool.map(lambda at: one(at, tmp), CUT_OF)):
            print(f"cut: {twin}, {on}: " + (f"ok ({size[0]} of {size[1]} instructions)" if not bad else "FAILED"))
            for why in bad:
                print(f"  {why}")
            failed |= bool(bad)
    return failed


def check_program(name, stages, tmp, validate):
    """One program as Vulkan GLSL: its stages compiled to a SPIR-V module each, checked against one another as
    one program, and every module validated. A program that declares the device-following block is checked under
    BOTH layouts a device may hand it, since each is a different member arithmetic and only one runs on any one
    machine. Returns what was refused, or None."""
    both = any(VK_LAYOUT_MACRO in src for src in stages)
    for layout in ("scalar", "std140") if both else ("scalar",):
        bad = check_layout(name, stages, tmp, validate, layout)
        if bad:
            return f"under {layout} block layout:\n{bad}" if both else bad
    return None


def check_layout(name, stages, tmp, validate, layout):
    """One program under one block layout: its stages to SPIR-V together, then each module validated."""
    d = os.path.join(tmp, re.sub(r"[^A-Za-z0-9_.()-]", "_", name), layout)
    os.makedirs(d, exist_ok=True)
    exts = EXTS[len(stages)]
    for src, ext in zip(stages, exts):
        for tok, val in TOKENS.items():
            src = src.replace(tok, val)
        open(os.path.join(d, f"stage.{ext}"), "w").write(vk_text(src, layout))
    # glslang names each module after its stage, so `stage.frag` compiles to `frag.spv` beside it.
    r = subprocess.run(["glslangValidator"] + VK_FLAGS + [f"stage.{e}" for e in exts],
                       cwd=d, capture_output=True, text=True)
    if r.returncode:
        return (r.stdout + r.stderr).strip()
    if not validate:
        return None
    # a block resolved to scalar breaks std140's "extended layout" rules on purpose, and spirv-val checks those
    # unless told the device enables scalarBlockLayout -- which VkBackend enables wherever it resolves the macro
    scalar = ["--scalar-block-layout"] if layout == "scalar" and any(VK_LAYOUT_MACRO in src for src in stages) else []
    for ext in exts:
        v = subprocess.run(["spirv-val", "--target-env", VK_ENV] + scalar + [os.path.join(d, ext + ".spv")],
                           capture_output=True, text=True)
        if v.returncode:
            return f"{ext}'s module is not valid:\n" + (v.stdout + v.stderr).strip()
    return None


SSBO_BUDGET = int(re.search(r"const uint Budget = (\d+);", open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "managed/Alloy/Core/SsboSlots.cs")).read()).group(1))
SSBO_DECL = re.compile(r"layout\(std430,\s*binding\s*=\s*(\d+)\)\s*(?:\w+\s+)*?buffer\s+(\w+)")


def check_ssbo(progs):
    """Across a program's stages (SsboSlots.Check sees one stage at a time): every SSBO point under the budget,
    and no point claimed by two different blocks -- a vertex and a fragment stage that disagree link cleanly
    and read one buffer as the other."""
    bad = 0
    for name, stages in progs.items():
        claimed = {}
        for src in stages:
            for at, block in SSBO_DECL.findall(src):
                at = int(at)
                if at >= SSBO_BUDGET:
                    print(f"ssbo: {name}: {block} on point {at}, past the budget of {SSBO_BUDGET}")
                    bad = 1
                elif claimed.setdefault(at, block) != block:
                    print(f"ssbo: {name}: {block} and {claimed[at]} both claim point {at}")
                    bad = 1
    print(f"ssbo: {'ok' if not bad else 'FAILED'} ({len(progs)} programs under {SSBO_BUDGET} points, one block per point)")
    return bad


# --- CX-303: content pairs -----------------------------------------------------------------------------------

# Extra trees of content .shd (a hak or NWSync extraction, a test override folder), colon-separated.
CONTENT_STAGES = [d for d in os.environ.get("CX_CONTENT_STAGES", "").split(":") if d]
CONTENT_MARK, CONTENT_VS_MARK = "// $VANILLA-CONTENT ", "// $VANILLA-CONTENT-VS "
SKY_MARK, SKY_VS_MARK = "// $VANILLA-SKY ", "// $VANILLA-SKY-VS "
FS_STUB = "bool CxHostSurface(int feat) { return false; }\n"
VS_STUB = "bool CxHostVertex(CxDraw d, int id, int bb) { return false; }\n"
COMMENTS_RE = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)


def with_define(src, define):
    """Mirrors ShaderStages.WithDefine: one #define after the #version line."""
    return src.replace("#version 460 core\n", f"#version 460 core\n#define {define}\n", 1)


# Mirrors AlloyRenderer.BindlessPrologue: what a stage that samples by handle opens with.
BINDLESS_PROLOGUE = "#define CX_BINDLESS 1\n#extension GL_ARB_bindless_texture : require\n"

# Mirrors AlloyRenderer.TexHandleFn: a table entry as the handle a stage constructs a sampler from.
TEX_HANDLE_FN = "uvec2 CxTexHandle(uint i) { return uvec2(i, 0u); }\n"


def bindless(fs):
    names = (("uTex", 0), ("uFlowTex", 6), ("uNrmTex", 1), ("uSpecTex", 2), ("uRoughTex", 3),
             ("uHeightTex", 4), ("uIllumTex", 5), ("uAoTex", 7))
    for n, _ in names:
        fs = re.sub(rf"uniform sampler2D {n};[^\n]*\n", "", fs)
    head = ("#version 460 core\n" + BINDLESS_PROLOGUE +
            "layout(std430, binding = 3) readonly buffer CxTexH { uint uTexH[]; };\n" + TEX_HANDLE_FN
            + "".join(f"#define {n} sampler2D(CxTexHandle(uTexH[(vDraw << 3) + {k}]))\n" for n, k in names))
    return fs.replace("#version 460 core\n", head, 1)


def vs_bindless(vs):
    """Mirrors ContentPrograms.Splice: a content vertex half samples by the record's handles."""
    return vs.replace("#version 460 core\n", "#version 460 core\n" + BINDLESS_PROLOGUE, 1)


def content_pair(g, vs, fs, chain):
    """Mirrors ContentPrograms.Start: the lit stages with each non-stock half's host library replaced by a content
    region naming both halves, the hook region spliced first, then the halves translated -- the vertex half
    against the lit vertex stage's own text, the fragment half on top of the vertex half's lanes and varyings.
    A None half is stock: Alloy's own stage. Returns (vertex text, fragment text, vertex result, fragment result)."""
    vres = fres = None
    vtext = expand_includes("cx_ownlit_vs.glsl")
    if vs is not None:
        raw = expand_includes("cx_ownlit_vs.glsl", swap={"cx_host_v.glsl": f"{CONTENT_VS_MARK}{vs} {fs or ''}\n{VS_STUB}// $VANILLA-END\n"})
        at = raw.index(CONTENT_VS_MARK)
        end = raw.index("// $VANILLA-END", at)
        vres = content_stage.translate(vs, False, chain, g["cx_content_v"], "", "", g["cx_constd_v"], raw[:at], partner=fs or "")
        vtext = raw[:at] + (vres.host if vres.host else VS_STUB) + raw[end:]
    ftext = g["cx_ownlit_fs"]
    if fs is not None:
        raw = expand_includes("cx_ownlit_fs.glsl", swap={"cx_host_f.glsl": f"{CONTENT_MARK}{fs} {vs or ''}\n{FS_STUB}// $VANILLA-END\n"})
        done = set()
        src = splice(raw, {}, g, done)
        at = src.index(CONTENT_MARK)
        end = src.index("// $VANILLA-END", at)
        seen = {d.lower() for d in done}
        fres = content_stage.translate(fs, True, lambda n: "" if n.lower() in seen else chain(n), g["cx_content_f"],
                                       g["cx_vanenv_defs"], g["cx_vanenv_f"], g["cx_constd_f"], src[:at],
                                       vertex=vres if vres is not None and not vres.refused else None, partner=vs or "")
        ftext = src[:at] + (fres.host if fres.host else FS_STUB) + src[end:]
    return vtext, ftext, vres, fres


def sky_pair(g, vs, fs, chain, native_vs=False, native_fs=False, cover=False):
    """Mirrors SkyStage.Texts + ContentStage.SkyRegion: custom sky vertex half hosted in cx_ownlit_vs (else
    cx_own_vs, or cx_skycover_v for the sky engine, which covers the view), sky fragment half whole in cx_sky_fs under
    cx_skyenv_f / cx_vanwhole_f."""
    vres = fres = None
    if vs is None:
        vtext = g["cx_skycover_v" if cover else "cx_own_vs"]
    else:
        raw_vs = expand_includes("cx_ownlit_vs.glsl", swap={"cx_host_v.glsl": f"{SKY_VS_MARK}{vs} {fs or ''}\n{VS_STUB}// $VANILLA-END\n"})
        at = raw_vs.index(SKY_VS_MARK)
        end = raw_vs.index("// $VANILLA-END", at)
        vres = content_stage.translate(vs, False, chain, g["cx_content_v"], "", "", g["cx_constd_v"],
                                       raw_vs[:at], partner=fs or "", sky=True)
        vtext = vs_bindless(raw_vs[:at] + (vres.host if vres.host else VS_STUB) + raw_vs[end:])
        if native_vs:
            vtext = with_define(vtext, "CX_NATIVE 1")
    if fs is None:
        ftext = (g["cx_sky_fs"]
                 .replace("// $VANILLA-MAIN $SKYFS$", "// stock sky fragment")
                 .replace("void CxVanMain() { CxVanOut = vec4(0.0, 0.0, 0.0, 1.0); }",
                          "void CxVanMain() { CxVanOut = CxWholeTexel * vec4(uTint, 1.0); }"))
    else:
        sky_line = f"{SKY_MARK}{fs}" + (f" {vs}" if vs else "")
        raw_fs = g["cx_sky_fs"].replace("// $VANILLA-MAIN $SKYFS$", sky_line)
        at = raw_fs.index(SKY_MARK)
        end = raw_fs.index("// $VANILLA-END", at)
        fres = content_stage.translate(fs, True, chain, g["cx_skyenv_f"], "", "", g["cx_vanwhole_f"],
                                       raw_fs[:at], vertex=vres if vres is not None and not vres.refused else None,
                                       partner=vs or "", sky=True)
        ftext = raw_fs[:at] + (fres.host if fres.host else "") + raw_fs[end:]
        if native_fs:
            ftext = with_define(ftext, "CX_NATIVE 1")
    return vtext, ftext, vres, fres


def pair_programs(name, vtext, ftext, fres, vres):
    """The programs ContentPrograms.Twins builds for a pair, by the same facts."""
    vb = vs_bindless(vtext) if vres is not None else vtext
    fb = bindless(ftext)
    out = {name: (vb, fb)}
    if fres is None or not fres.forward_only():
        out[f"{name} (deferred twin)"] = (vb, with_define(with_define(fb, "CX_GBUF_OUT 1"), "CX_DEFERRED 1"))
        twin = with_define(with_define(with_define(nosun(fb), "CX_GBUF_OUT 1"), "CX_DEFERRED 1"), "CX_DEFERRED_SUN 1")
        out[f"{name} (deferred twin, deferred sun)"] = (vb, twin)
        out[f"{name} (deferred twin, deferred sun, dry)"] = (vb, cut(twin, "dry"))
        out[f"{name} (decal writer)"] = (vb, with_define(fb, "CX_DECAL_WRITE 1"))
    if (fres is not None and fres.cuts) or vres is not None:
        depth = with_define(fb, "CX_DEPTH_ONLY 1")
        cast = with_define(depth, "CX_CAST 1")
        out[f"{name} (depth twin)"] = (vb, depth)
        out[f"{name} (caster twin)"] = (with_define(vb, "CX_CAST 1"), cast)
        out[f"{name} (layered caster twin)"] = (with_define(vb, "CX_CAST_LAYER 1"), cast)
    return out


def is_vertex(text):
    code = COMMENTS_RE.sub(" ", text)
    return bool(re.search(r"^[ \t]*#[ \t]*define[ \t]+SHADER_TYPE[ \t]+1\b", code, re.M) or re.search(r"\bgl_Position\b", code))


def partner(resref, files, vertex):
    """The other half a content tree's naming pairs a stage with: x_vs/x_fs, vs_x/fs_x, a_vs_b/a_fs_b."""
    a, b = ("vs", "fs") if vertex else ("fs", "vs")
    for cand in (re.sub(rf"_{a}$", f"_{b}", resref), re.sub(rf"^{a}_", f"{b}_", resref), resref.replace(f"_{a}_", f"_{b}_")):
        if cand != resref and cand in files:
            return cand
    return None


def engine_builds(text, fragment):
    with tempfile.TemporaryDirectory() as tmp:
        p = os.path.join(tmp, "engine." + ("frag" if fragment else "vert"))
        open(p, "w").write(content_stage.engine_prologue(fragment, fragment) + text)
        return subprocess.run(["glslangValidator", p], capture_output=True).returncode == 0


def content_programs(g):
    """Every content stage found, built the engine's way (the oracle) and translated into its pair (the subject).
    Returns the programs to compile and whether the shared fixture held."""
    bad = 0
    for why in content_stage.selfcheck(g["cx_content_f"], g["cx_content_v"], g["cx_vanenv_defs"], g["cx_vanenv_f"],
                                       g["cx_constd_f"], g["cx_constd_v"], g["cx_ownlit_v"],
                                       g["cx_skyenv_f"], g["cx_vanwhole_f"], g["cx_sky_f"]):
        print(f"content pair: fixture FAILED: {why}")
        bad = 1
    progs = {}
    fix = content_stage.FIXTURE.get
    vt, ft, vr, fr = content_pair(g, "cx_fixvs", "cx_fixture", fix)
    progs.update(pair_programs("content pair cx_fixvs/cx_fixture", vt, ft, fr, vr))
    # CX-316: a pair that declares the engine-named set itself, so the stripped declarations and the CxEngine
    # block's reads are compiled -- the wind arrays no corpus stage happens to read.
    vt, ft, vr, fr = content_pair(g, "cx_fixengv", "cx_fixeng", fix)
    progs.update(pair_programs("content pair cx_fixengv/cx_fixeng", vt, ft, fr, vr))
    vt, ft, vr, fr = content_pair(g, "cx_fixppbrace", "cx_fixshadow", fix)
    progs.update(pair_programs("content pair cx_fixppbrace/cx_fixshadow", vt, ft, fr, vr))
    for f in ("cx_fixpost", "cx_fixwhole", "cx_fixinline", "cx_fixinlinegrade", "cx_fixcutpre", "cx_fixselfillum", "cx_fixglowelse",
              "cx_fixunlit", "cx_fixunlitdir", "cx_fixunlitcut"):
        vt, ft, vr, fr = content_pair(g, None, f, fix)
        progs.update(pair_programs(f"content pair stock/{f}", vt, ft, fr, vr))
    for svs, sfs, label in (("cx_fixskyv", "cx_fixskyf", "sky pair cx_fixskyv/cx_fixskyf"),
                            (None, "cx_fixskyf", "sky pair stock/cx_fixskyf")):
        svt, sft, svr, sfr = sky_pair(g, svs, sfs, fix)
        ref = (svr.refused if svr is not None else None) or (sfr.refused if sfr is not None else None)
        if ref:
            print(f"{label}: REFUSED -- {ref}")
            bad = 1
        else:
            progs[label] = (svt, sft)
    stock = content_stage.stock_shaders(paths.get("NWN_DIR") or "")
    if not stock:
        print("content pair: no game keys under NWN_DIR -- the engine-side oracle is off, fixtures only")
        return progs, bad
    checked = vanilla_only = 0
    for d in [CONTENT_SHD] + CONTENT_STAGES:
        chain = content_stage.Chain([d], stock)
        files = set(chain.files)
        for resref in sorted(files):
            if resref.startswith("inc_") or resref.startswith("cx_"):
                continue
            own = chain(resref) or ""
            whole = content_stage.engine_text(resref, chain)
            if whole is None or not content_stage.MAIN_FN.search(whole):
                continue
            vertex = is_vertex(own)
            if not vertex and "gl_FragColor" not in whole:
                continue
            # a MATERIAL stage: one that runs the stock material skeleton -- its entry points, or (a monolithic fork)
            # its own copy of them. The engine's own pipeline stages (particles, shadow volumes, the framebuffer
            # chain) are drawn by the engine's passes, and no .mtr in any corpus names one.
            body = COMMENTS_RE.sub(" ", whole.split("void main", 1)[-1] if not vertex else whole)
            if not re.search(r"\b(?:ApplyStandardShader|SetupStandardShaderInputs" + (r"|TransformMainCoordinates" if vertex else "")
                             + r")\s*\(", body):
                continue
            if content_stage.stock_shaped(own, not vertex):
                continue
            if not engine_builds(whole, not vertex):
                vanilla_only += 1
                print(f"content pair: {resref}: the engine's own build fails too -- not expected to run")
                continue
            other = partner(resref, files, vertex)
            if other is not None and content_stage.stock_shaped(chain(other) or "", vertex):
                other = None
            vs, fs = (resref, other) if vertex else (other, resref)
            if not vertex and other is not None:
                continue        # the vertex half's turn builds the pair
            vt, ft, vr, fr = content_pair(g, vs, fs, chain)
            refused = (vr.refused if vr is not None else None) or (fr.refused if fr is not None else None)
            if refused:
                print(f"content pair: {vs or 'stock'}/{fs or 'stock'}: REFUSED though the engine builds it -- {refused}")
                bad = 1
                continue
            checked += 1
            progs.update(pair_programs(f"content pair {vs or 'stock'}/{fs or 'stock'}", vt, ft, fr, vr))
            for n in (vr.notes if vr is not None else []) + (fr.notes if fr is not None else []):
                print(f"content pair: {vs or 'stock'}/{fs or 'stock'}: {n}")
    print(f"content pair: {checked} pair(s) the engine builds, translated; {vanilla_only} stage(s) the engine cannot build")
    return progs, bad


def post_programs(raw, g):
    """The hosted post stage once per corpus of CX_CONTENT_STAGES, over the game's own set: the fsfbpostpr that chain
    resolves -- a corpus's own, telegraphs and all, or stock's over the corpus's inc_postpr -- run whole. Ahead of them, on
    every machine, content_stage.POST_FIXTURE, which reads every name the engine's headers give such a stage."""
    stock = content_stage.stock_shaders(paths.get("NWN_DIR") or "")
    out, texts = {}, {g["cx_fbpost_fs"]}
    out["post stack fbpost (fixture: every engine name a post program has)"] = (
        g["cx_post_vs"], splice(raw["cx_fbpost_fs"], {}, raw, read=content_stage.POST_FIXTURE.get))
    for d in CONTENT_STAGES if stock else []:
        fs = splice(raw["cx_fbpost_fs"], {}, raw, read=content_stage.Chain([d], stock))
        if fs not in texts:
            texts.add(fs)
            where = os.path.join(*os.path.normpath(d).split(os.sep)[-2:])
            out[f"post stack fbpost ({where}'s chain, fsfbpostpr whole)"] = (g["cx_post_vs"], fs)
    return out


# --- native stages, images and passes (docs/shader-overrides.md, "Native stages, images and passes") ---------
# Wherever Alloy hosts a content stage X -- a sky's fragment stage, either half of a material pair -- the chain's
# cx_X runs in its place under CX_NATIVE, and may declare GPU images and compute passes on #pragma lines of its own.
# This mirrors CX.Alloy.StageResources' parser, so a declaration the extender would refuse fails here instead of at a
# player's first frame; every token is an identifier or a decimal integer, because a GLSL preprocessor tokenises the
# line and refuses `128x128` as an integer with a type suffix.
NATIVE_FIXTURE = os.path.join(ROOT, "tools/native/fixture")
NATIVE_CS = os.path.join(MANAGED, "Alloy/Pass/StageResources.cs")
_NATIVE_SRC = open(NATIVE_CS).read()
# The budgets, read off the C# declaration so the two can only agree.
NATIVE_MAX_IMAGES, NATIVE_MAX_PASSES, NATIVE_MAX_2D, NATIVE_MAX_3D, NATIVE_MAX_VIEWDIV = map(int, re.search(
    r"MaxImages = (\d+), MaxPasses = (\d+), Max2dSide = (\d+), Max3dSide = (\d+), MaxViewDiv = (\d+);", _NATIVE_SRC).groups())
NATIVE_MAX_BYTES = (lambda m: int(m.group(1)) << int(m.group(2)))(re.search(r"MaxImageBytes = (\d+)L << (\d+);", _NATIVE_SRC))
NATIVE_MAX_NAME = int(re.search(r"MaxNameChars = (\d+);", _NATIVE_SRC).group(1))
# name -> (the sized-format enum StageResources maps it to, bytes per texel). StageResources.SelfCheck.cs
# asserts the same enums and check_native_grammar() reads them out of it, so neither table can drift.
NATIVE_FORMAT_ENUM = {"rgba8": (0x8058, 4), "rgba16f": (0x881A, 8), "rgba32f": (0x8814, 16),   # not-an-offset: format enums
                      "rg16f": (0x822F, 4), "rg8": (0x822B, 2), "r16f": (0x822D, 2),   # not-an-offset: format enums
                      "r32f": (0x822E, 4), "r8": (0x8229, 1), "r11f_g11f_b10f": (0x8C3A, 4)}   # not-an-offset: format enums
NATIVE_FORMATS = set(NATIVE_FORMAT_ENUM)
NATIVE_FLAGS = {"history", "mips", "clamp"}
NATIVE_TOKEN = re.compile(r"^(?:[A-Za-z_][A-Za-z0-9_]*|[0-9]+)$")
NATIVE_NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]{0,%d}$" % (NATIVE_MAX_NAME - 1))
# An image or sampler uniform as a stage declares it: the format layout qualifier is what a declared image's
# own format has to agree with, and the 2D/3D-ness with its shape.
NATIVE_IMG = re.compile(r"(?:layout\s*\(([^)]*)\)\s*)?uniform\s+"
                        r"(?:(?:readonly|writeonly|coherent|volatile|restrict)\s+)*(image2D|image3D)\s+(\w+)\s*;")
NATIVE_SMP = re.compile(r"uniform\s+(sampler2D|sampler3D)\s+(\w+)\s*;")


def native_side(s, lo, hi, what):
    if not s.isdigit() or not lo <= int(s) <= hi:
        raise ValueError(f"{what} `{s}` is not a decimal {lo}..{hi}")
    return int(s)


def native_image(tok, images):
    if len(tok) < 5:
        raise ValueError(f"cx_image needs a name, a shape and a format: `{' '.join(tok)}`")
    name = tok[2]
    if not NATIVE_NAME.match(name) or name.startswith("gl_"):
        raise ValueError(f"`{name}` is not a GLSL identifier of at most {NATIVE_MAX_NAME} characters")
    if any(i["name"] == name for i in images):
        raise ValueError(f"two images are named `{name}`")
    im = {"name": name, "history": False, "mips": False, "clamp": False}
    if tok[3] == "tex2d":
        if len(tok) < 7:
            raise ValueError(f"`tex2d` takes <W> <H>: `{' '.join(tok)}`")
        im["shape"], im["w"], im["h"], im["d"] = "tex2d", native_side(tok[4], 1, NATIVE_MAX_2D, "a 2d width"), \
            native_side(tok[5], 1, NATIVE_MAX_2D, "a 2d height"), 1
        at = 6
    elif tok[3] == "tex3d":
        if len(tok) < 8:
            raise ValueError(f"`tex3d` takes <W> <H> <D>: `{' '.join(tok)}`")
        im["shape"] = "tex3d"
        im["w"], im["h"], im["d"] = (native_side(tok[4 + k], 1, NATIVE_MAX_3D, "a 3d side") for k in range(3))
        at = 7
    elif tok[3] == "view":
        im["shape"], im["div"], im["d"], im["clamp"] = "view", \
            native_side(tok[4], 1, NATIVE_MAX_VIEWDIV, "a view divisor"), 1, True
        at = 5
    else:
        raise ValueError(f"`{tok[3]}` is not tex2d, tex3d or view")
    if at >= len(tok) or tok[at] not in NATIVE_FORMATS:
        raise ValueError(f"`{tok[at] if at < len(tok) else ''}` is not one of {', '.join(sorted(NATIVE_FORMATS))}")
    im["format"] = tok[at]
    for f in tok[at + 1:]:
        if f not in NATIVE_FLAGS:
            raise ValueError(f"`{f}` is not one of {', '.join(sorted(NATIVE_FLAGS))}")
        im[f] = True
    return im


def native_pass(tok):
    if len(tok) != 5:
        raise ValueError(f"cx_pass needs once|frame|probe, a resref and an image: `{' '.join(tok)}`")
    if tok[2] not in ("once", "frame", "probe"):
        raise ValueError(f"`{tok[2]}` is not one of once, frame, probe")
    if not 0 < len(tok[3]) <= 16:
        raise ValueError(f"`{tok[3]}` is not a resref of at most 16 characters")
    return {"when": tok[2], "ref": tok[3], "image": tok[4]}


def native_fog(tok, images):
    """A `cx_fog <image> <x> <y>` line: a texel of a declared tex2d image, inside it."""
    line = " ".join(tok)
    if len(tok) != 5 or not NATIVE_NAME.match(tok[2]) or not tok[3].isdigit() or not tok[4].isdigit():
        raise ValueError(f"cx_fog takes an image name and a texel's <x> <y>: `{line}`")
    im = next((i for i in images if i["name"] == tok[2]), None)
    if im is None:
        raise ValueError(f"`{line}` names `{tok[2]}`, which no cx_image declares")
    if im["shape"] != "tex2d":
        raise ValueError(f"`{line}` names `{tok[2]}`, which is not a tex2d image")
    x, y = int(tok[3]), int(tok[4])
    if x >= im["w"] or y >= im["h"]:
        raise ValueError(f"`{line}` is outside `{tok[2]}`, which is {im['w']}x{im['h']}")
    return {"image": tok[2], "x": x, "y": y}


def native_overlay(tok, images):
    """A `cx_overlay <image>` line: a declared 2d image (tex2d or view), which the resolve adds over the frame."""
    line = " ".join(tok)
    if len(tok) != 3 or not NATIVE_NAME.match(tok[2]):
        raise ValueError(f"cx_overlay takes one image name: `{line}`")
    im = next((i for i in images if i["name"] == tok[2]), None)
    if im is None:
        raise ValueError(f"`{line}` names `{tok[2]}`, which no cx_image declares")
    if im["shape"] == "tex3d":
        raise ValueError(f"`{line}` names `{tok[2]}`, a volume: the frame takes a 2d image")
    return tok[2]


def native_shade(tok, images):
    """A `cx_shade <image>` line: the clouds' shadow grid, a tex2d of one size and format."""
    line = " ".join(tok)
    if len(tok) != 3 or not NATIVE_NAME.match(tok[2]):
        raise ValueError(f"cx_shade takes one image name: `{line}`")
    im = next((i for i in images if i["name"] == tok[2]), None)
    if im is None:
        raise ValueError(f"`{line}` names `{tok[2]}`, which no cx_image declares")
    if (im["shape"], im["w"], im["h"], im["format"]) != ("tex2d", 32, 33, "r32f"):
        raise ValueError(f"`{line}` names `{tok[2]}`, which is not `tex2d 32 33 r32f`")


def native_decls(text):
    """The images, passes, fog texel and overlay image (None if undeclared) a native stage's OWN top-level text
    declares -- its includes are libraries, not a place to declare resources. Raises ValueError on anything the
    extender would refuse."""
    images, passes, fogs, overlays, shades = [], [], [], [], []
    for raw in text.split("\n"):
        line = raw.strip()
        if not line.startswith("#pragma"):
            continue
        tok = line.split()
        if len(tok) < 2 or not tok[1].startswith("cx_"):
            continue
        for t in tok[2:]:
            if not NATIVE_TOKEN.match(t):
                raise ValueError(f"`{t}` on `{line}` is neither an identifier nor a decimal integer, and a "
                                 "GLSL preprocessor would refuse the line")
        if tok[1] == "cx_image":
            images.append(native_image(tok, images))
        elif tok[1] == "cx_pass":
            passes.append(native_pass(tok))
        elif tok[1] == "cx_fog":
            if fogs:
                raise ValueError(f"a second cx_fog, `{line}`: a stage names one fog colour")
            fogs.append(tok)
        elif tok[1] == "cx_overlay":
            if overlays:
                raise ValueError(f"a second cx_overlay, `{line}`: a frame has one overlay")
            overlays.append(tok)
        elif tok[1] == "cx_shade":
            if shades:
                raise ValueError(f"a second cx_shade, `{line}`: a module has one cloud shadow")
            shades.append(tok)
        else:
            raise ValueError(f"unknown declaration `{tok[1]}` on `{line}`")
    if len(images) > NATIVE_MAX_IMAGES:
        raise ValueError(f"{len(images)} images declared, past the budget of {NATIVE_MAX_IMAGES}")
    if len(passes) > NATIVE_MAX_PASSES:
        raise ValueError(f"{len(passes)} passes declared, past the budget of {NATIVE_MAX_PASSES}")
    names = {i["name"] for i in images}
    for p in passes:
        if p["image"] not in names:
            raise ValueError(f"pass {p['ref']} is dispatched over `{p['image']}`, which no cx_image declares")
    fog = native_fog(fogs[0], images) if fogs else None
    overlay = native_overlay(overlays[0], images) if overlays else None
    if shades:
        native_shade(shades[0], images)
    # The memory budget, as far as the declarations themselves say it: every FIXED-size image exactly, mips
    # and history included. A view-sized one is measured at runtime and only the extender can take it.
    fixed = sum(native_image_bytes(i) for i in images if i["shape"] != "view")
    if fixed > NATIVE_MAX_BYTES:
        raise ValueError(f"its fixed-size images come to {fixed / (1 << 20):.1f} MiB, past the budget of "
                         f"{NATIVE_MAX_BYTES >> 20} MiB")
    return images, passes, fog, overlay


def native_image_bytes(im):
    """One image's storage at its declared extent: the mip chain summed, doubled for a history pair."""
    w, h, d = im["w"], im["h"], im["d"]
    bpp = NATIVE_FORMAT_ENUM[im["format"]][1]
    levels = 1
    if im["mips"]:
        side = max(w, h, d if im["shape"] == "tex3d" else 1)
        while side > 1:
            side >>= 1
            levels += 1
    total = sum(max(w >> l, 1) * max(h >> l, 1) * (max(d >> l, 1) if im["shape"] == "tex3d" else 1) * bpp
                for l in range(levels))
    return total * (2 if im["history"] else 1)


def native_stages(g):
    """(tree, chain, native resref, stage resref) for the fixture and for every native stage a content tree ships. A
    `cx_*.shd` that overrides one of Alloy's OWN stages or libraries is not a native stage, and neither is one whose
    plain stage the tree does not ship and which declares nothing (a library, say)."""
    stock = content_stage.stock_shaders(paths.get("NWN_DIR") or "")
    out = []
    for d in [NATIVE_FIXTURE, CONTENT_SHD] + CONTENT_STAGES:
        if not os.path.isdir(d):
            continue
        chain = content_stage.Chain([d], stock)
        for resref in sorted(chain.files):
            if not resref.startswith("cx_") or resref in g or len(resref) > 16:
                continue
            text = chain(resref) or ""
            stage = resref[3:]
            if "#pragma cx_" not in text and stage not in chain.files:
                continue
            out.append((d, chain, resref, stage))
    return out


def native_bindings(text):
    """{uniform name: (GLSL type, format layout qualifier or None)} for every image and 2D/3D sampler a
    program declares -- what the backend will bind, as against what the #pragma lines declared."""
    out = {}
    for m in NATIVE_IMG.finditer(text):
        quals = [q.strip() for q in (m.group(1) or "").split(",")]
        out[m.group(3)] = (m.group(2), next((q for q in quals if q in NATIVE_FORMATS), None))
    for m in NATIVE_SMP.finditer(text):
        out.setdefault(m.group(2), (m.group(1), None))
    return out


def native_check_bindings(images, text):
    """Reconcile one program's own declarations with the stage's: the GLSL type against the image's shape, and
    an image uniform's format layout qualifier against the declared format. A format mismatch is undefined
    loads and stores -- it compiles, links and draws the wrong pixels -- so nothing else would catch it."""
    byname = {i["name"]: i for i in images}
    errs, written = [], set()
    for name, (kind, fmt) in sorted(native_bindings(text).items()):
        prev = name.endswith("_prev")
        im = byname.get(name[:-5] if prev else name)
        if im is None:
            continue
        if prev and not im["history"]:
            errs.append(f"`{name}` is read but `{im['name']}` is not declared `history`")
        if (kind in ("image3D", "sampler3D")) != (im["shape"] == "tex3d"):
            errs.append(f"`{name}` is declared {kind} but its cx_image is {im['shape']}")
        if not kind.startswith("image"):
            continue
        if not prev:
            written.add(im["name"])
        if fmt is None:
            errs.append(f"`{name}` is declared {kind} with no format layout qualifier")
        elif fmt != im["format"]:
            errs.append(f"`{name}` is declared layout({fmt}) but its cx_image says {im['format']}")
    return errs, written


def stage_sampler_room():
    """How many of its images one native stage may sample on Vulkan: the sampled slots past TextureSlots.ResourceBase,
    both read out of the C# that hands them out (StageResources.Vk.cs refuses the program past it, at run time)."""
    slots = re.search(r"\bSampledSlots = (\d+)", open(os.path.join(MANAGED, "Graphics/Vulkan/VkBackend.cs"), encoding="utf-8").read())
    base = re.search(r"\bTextureSlots\.ResourceBase == (\d+)",
                     open(os.path.join(MANAGED, "Alloy/Pass/StageResources.SelfCheck.cs"), encoding="utf-8").read())
    return int(slots.group(1)) - int(base.group(1))


def stage_units_claimed(src):
    """How many of those slots a program's own text already names, which its images are then placed past (slots.rs, stage_units)."""
    base = re.search(r"\bTextureSlots\.ResourceBase == (\d+)",
                     open(os.path.join(MANAGED, "Alloy/Pass/StageResources.SelfCheck.cs"), encoding="utf-8").read())
    return len({u for u in map(int, re.findall(r"layout\(binding\s*=\s*(\d+)\)\s*uniform\s+\w*sampler", COMMENTS_RE.sub(" ", src)))
                if u >= int(base.group(1))})


def stage_samplers(src, images):
    """The stage's own images one program samples, counted as the client counts them: every declaration in its text takes
    a slot, one the preprocessor would drop included, but for an image the program writes."""
    names = {i["name"] for i in images}
    return sorted(n for n, (kind, _) in native_bindings(COMMENTS_RE.sub(" ", src)).items()
                  if kind.startswith("sampler") and (n[:-5] if n.endswith("_prev") else n) in names)


# Mirrors FbPostStage: the engine's post program the wrapper's whole-stage region names.
POST_STAGE, POST_REGION = "fsfbpostpr", "// $VANILLA-MAIN "


def native_flat(native, chain):
    """A native stage's text with its includes in place, the engine's `inc_standard` left out: what its host and half
    are read off, since a SHIM (`#include "<stage>"` and one replaced function) runs the stage's skeleton from there."""
    text = chain(native) or ""
    return content_stage.resolve(text, chain, "", [native.lower()], 0, [0], optional=True)[0] or text


def native_host(native, text):
    """Which host runs a native stage: the post chain's, by name; a MATERIAL half, one that runs the stock material
    skeleton; else the sky, whose fragment stage runs whole. `text` is the stage with its includes in place."""
    if native[3:] == POST_STAGE:
        return "post"
    body = COMMENTS_RE.sub(" ", text)
    if re.search(r"\b(?:ApplyStandardShader|SetupStandardShaderInputs|TransformMainCoordinates)\s*\(", body):
        return "material"
    return "sky"


def native_programs(raw, g):
    """Every native stage, built the way its host builds it -- a sky stage in cx_sky_fs under CX_NATIVE with its
    fallback stage beside it, a material half as its content pair with the other half by name or stock, the post chain
    in cx_fbpost_fs's retargeted region -- and each pass it declares hosted in cx_pass_cs, by the same substitution and
    the same splice, refused on the same grounds."""
    out, bad = {}, 0
    found = native_stages(g)
    for d, chain, native, stage in found:
        where = os.path.basename(os.path.normpath(d))
        text = chain(native) or ""
        try:
            images, passes, _, overlay = native_decls(text)
        except ValueError as e:
            print(f"native stage: {native}.shd ({where}): FAILED -- {e}")
            bad = 1
            continue
        # A pass the chain cannot answer for is what the extender refuses the stage over; the wrapper's STUB
        # would otherwise compile here and report a pass that dispatches nothing as checked.
        gone = [p["ref"] for p in passes if chain(p["ref"]) is None]
        if gone:
            print(f"native stage: {native}.shd ({where}): FAILED -- pass stage(s) NOT FOUND in the chain: "
                  + ", ".join(sorted(gone)))
            bad = 1
            continue
        flat = native_flat(native, chain)
        host = native_host(native, flat)
        print(f"native stage: {native}.shd ({where}): {host}, {len(images)} image(s), {len(passes)} pass(es)")
        texts, written = {}, set()
        if host == "post":
            fs = raw["cx_fbpost_fs"].replace(f"{POST_REGION}{POST_STAGE}\n", f"{POST_REGION}{native}\n")
            texts[f"native post chain {native} ({where})"] = (g["cx_post_vs"], splice(define(fs, "CX_NATIVE 1"), {}, raw, read=chain))
        elif host == "material":
            vertex = is_vertex(flat)
            files = set(chain.files)
            other = partner(stage, files, vertex)
            if other is not None and "cx_" + other in files:
                other = "cx_" + other
            vs, fs = (native, other) if vertex else (other, native)
            vt, ft, vr, fr = content_pair(g, vs, fs, chain)
            refused = (vr.refused if vr is not None else None) or (fr.refused if fr is not None else None)
            if refused:
                print(f"native stage: {native}.shd ({where}): FAILED -- the content pair {vs or 'stock'}/{fs or 'stock'} "
                      f"is refused: {refused}")
                bad = 1
                continue
            # the two halves link into one program: an image either native half declares binds in both
            if other is not None and other.startswith("cx_"):
                try:
                    images = images + [i for i in native_decls(chain(other) or "")[0] if i["name"] not in {j["name"] for j in images}]
                except ValueError:
                    pass        # the other half's own entry reports it
            for half, name, out_text in ((vs, "vertex", vt), (fs, "fragment", ft)):
                own = native_bindings(chain(half) or "") if half else {}
                for im in images:
                    for n in (im["name"], im["name"] + "_prev"):
                        # the translator keeps an image's uniform as written; a macro in its place is the material's
                        # texture 0 read where the image should be -- a wrong picture with no log line
                        if n in own and re.search(rf"^\s*#\s*define\s+{n}\b", out_text, re.M):
                            print(f"native stage: {native}.shd ({where}): FAILED -- the {name} half's `{n}` was "
                                  "translated away from the image it names")
                            bad = 1
            if vs is not None and vs.startswith("cx_"):
                vt = define(vt, "CX_NATIVE 1")
            if fs is not None and fs.startswith("cx_"):
                ft = define(ft, "CX_NATIVE 1")
            texts.update(pair_programs(f"native content pair {vs or 'stock'}/{fs or 'stock'} ({where})", vt, ft, fr, vr))
        else:
            svt, sft, _, sfr = sky_pair(g, None, native, chain, native_fs=True)
            if sfr is not None and sfr.refused:
                print(f"native stage: {native}.shd ({where}): FAILED -- {sfr.refused}")
                bad = 1
                continue
            own = native_bindings(chain(native) or "")
            for im in images:
                for n in (im["name"], im["name"] + "_prev"):
                    if n in own and re.search(rf"^\s*#\s*define\s+{n}\b", sft, re.M):
                        print(f"native stage: {native}.shd ({where}): FAILED -- `{n}` was translated away from the image it names")
                        bad = 1
            texts[f"native sky {native} ({where})"] = (svt, sft)
            if stage in chain.files:
                fvt, fft, _, ffr = sky_pair(g, None, stage, chain)
                if ffr is not None and ffr.refused:
                    print(f"sky stage: {stage}.shd ({where}): FAILED -- {ffr.refused}")
                    bad = 1
                else:
                    texts[f"sky stage {stage} ({where}, the native stage's fallback)"] = (fvt, fft)
        for p in passes:
            cs = splice(raw["cx_pass_cs"].replace("$PASSCS$", p["ref"]), {}, raw, read=chain)
            texts[f"pass {p['ref']} ({native}, {where})"] = (cs,)
            errs, wrote = native_check_bindings(images, chain(p["ref"]) or "")
            if p["when"] == "frame":
                written |= wrote
            for e in errs:
                print(f"pass: {p['ref']}.shd ({where}): FAILED -- {e}")
                bad = 1
        for e in native_check_bindings(images, text)[0]:
            print(f"native stage: {native}.shd ({where}): FAILED -- {e}")
            bad = 1
        # A `history` image no FRAME pass rewrites has no history to keep: its two halves would alternate
        # between the baked texture and a zeroed one. The extender refuses the flag; so does this.
        for im in images:
            if im["history"] and im["name"] not in written:
                print(f"native stage: {native}.shd ({where}): FAILED -- `{im['name']}` is declared `history` but no "
                      "frame pass writes it as an image")
                bad = 1
        if overlay is not None and overlay not in written:
            print(f"native stage: {native}.shd ({where}): FAILED -- the overlay image `{overlay}` is not written as an "
                  "image by any frame pass")
            bad = 1
        out.update(texts)
    hosts = {native_host(n, native_flat(n, chain)) for d, chain, n, _ in found if d == NATIVE_FIXTURE}
    if hosts != {"sky", "material", "post"}:
        print(f"native stage: the fixture under {os.path.relpath(NATIVE_FIXTURE, ROOT)} was not found whole (a sky, a "
              "material half and a post chain) -- the grammar and the wrappers are UNCHECKED")
        bad = 1
    elif all(d == NATIVE_FIXTURE for d, _, _, _ in found):
        print("native stage: no content tree ships one -- the fixture is what is checked")
    return out, bad


# --- the sky engine ------------------------------------------------------------------------------------------
# The CX sky engine is a native sky stage like any content tree's, but its dome and every pass it names are
# EMBEDDED (cx_skyengine.glsl, cx_se_*.glsl): the host reads them through ShaderSource, not the resource chain, so
# they are checked here from the embedded files alone -- no content checkout, no CX_CONTENT_SHD -- and built the
# way native_programs builds a content tree's: the dome in cx_sky_fs under CX_NATIVE, each pass in cx_pass_cs.
ENGINE_DOME = re.search(r'ShdEngine = "(\w+)";', open(os.path.join(MANAGED, "Alloy/Pass/SkyStage.cs")).read()).group(1)
_UBO_SRC = open(os.path.join(MANAGED, "Alloy/Core/UboSlots.cs")).read()
UBO_BUDGET = int(re.search(r"const uint Budget = (\d+);", _UBO_SRC).group(1))
UBO_SKY = int(re.search(r"const uint Sky = (\d+);", _UBO_SRC).group(1))
# Mirrors UboSlots.Decl: a uniform block's layout and point, the point a literal or a macro.
UBO_DECL = re.compile(r"layout\((?:std140|scalar|" + VK_LAYOUT_MACRO + r"),\s*binding\s*=\s*(\w+)\)\s*uniform\s+(\w+)")
ENGINE_BLOCK = "cx_se_block"


class EmbeddedChain:
    """The resource chain a sky-engine stage reads from: the embedded files alone, by resref, each with its includes
    spliced as ShaderSource.Get splices them."""
    def __init__(self, raw):
        self.raw = raw
        self.files = {k: os.path.join(SHADERS, k + ".glsl") for k in raw}
        self.stock = {}

    def __call__(self, resref):
        r = resref.lower()
        return self.raw.get(r[:-5] if r.endswith(".glsl") else r)


def ubo_points(text):
    """{block: point} for every uniform block a program's text declares, a macro point resolved through the last
    #define of it ahead of the declaration (as UboSlots.Point does); None for a macro nothing defines."""
    body = COMMENTS_RE.sub(" ", text)
    out = {}
    for m in UBO_DECL.finditer(body):
        at = m.group(1)
        if not at.isdigit():
            defs = re.findall(rf"^[ \t]*#[ \t]*define[ \t]+{at}[ \t]+(\d+)[ \t]*$", body[:m.start()], re.M)
            at = defs[-1] if defs else None
        out[m.group(2)] = int(at) if at is not None else None
    return out


def engine_names(raw):
    """Every name the CxSky block puts in a program: its macros and its array accessors."""
    text = COMMENTS_RE.sub(" ", raw[ENGINE_BLOCK])
    return set(re.findall(r"^[ \t]*#[ \t]*define[ \t]+(\w+)", text, re.M)) | \
        set(re.findall(r"^[ \t]*(?:float|vec[234]|int)\s+(\w+)\s*\(\s*int\b", text, re.M))


def engine_programs(raw, g):
    """The sky engine's dome and passes, built from the embedded files the way native_programs builds a content
    tree's native stage, refused on the same grounds; plus what only an embedded stage must answer for -- every
    pass resolves to an embedded file, the CxSky block sits on UboSlots.Sky in every program within the per-stage
    block budget, and none of the block's names is a name the host environments already use."""
    out, bad = {}, 0
    tag = f"sky engine: {ENGINE_DOME}"

    def fail(msg):
        nonlocal bad
        print(f"{tag}: FAILED -- {msg}")
        bad = 1

    chain = EmbeddedChain(raw)
    text = chain(ENGINE_DOME)
    if text is None:
        fail("no embedded file answers for it")
        return out, bad
    try:
        images, passes, _, overlay = native_decls(text)
    except ValueError as e:
        fail(e)
        return out, bad
    gone = [p["ref"] for p in passes if chain(p["ref"]) is None]
    if gone:
        fail("pass stage(s) with no embedded file: " + ", ".join(sorted(gone)))
        return out, bad
    if native_host(ENGINE_DOME, text) != "sky":
        fail(f"its text reads as a {native_host(ENGINE_DOME, text)} stage, not a sky")
        return out, bad
    svt, sft, _, sfr = sky_pair(g, None, ENGINE_DOME, chain, native_fs=True, cover=True)
    if sfr is not None and sfr.refused:
        fail(sfr.refused)
        return out, bad
    own = native_bindings(text)
    for im in images:
        for n in (im["name"], im["name"] + "_prev"):
            if n in own and re.search(rf"^\s*#\s*define\s+{n}\b", sft, re.M):
                fail(f"`{n}` was translated away from the image it names")
    texts, written = {f"sky engine {ENGINE_DOME}": (svt, sft)}, set()
    for p in passes:
        cs = splice(raw["cx_pass_cs"].replace("$PASSCS$", p["ref"]), {}, raw, read=chain)
        if "void CxVanMain() { }" in cs:
            fail(f"pass {p['ref']} was not spliced into cx_pass_cs -- the stub would compile in its place")
        texts[f"sky engine pass {p['ref']}"] = (cs,)
        errs, wrote = native_check_bindings(images, chain(p["ref"]))
        if p["when"] == "frame":
            written |= wrote
        for e in errs:
            fail(f"pass {p['ref']}: {e}")
    for e in native_check_bindings(images, text)[0]:
        fail(e)
    for im in images:
        if im["history"] and im["name"] not in written:
            fail(f"`{im['name']}` is declared `history` but no frame pass writes it as an image")
    if overlay is not None and overlay not in written:
        fail(f"the overlay image `{overlay}` is not written as an image by any frame pass")
    sampled = 0
    for name, stages in texts.items():
        got = stage_samplers(stages[-1], images)
        sampled = max(sampled, len(got))
        room = stage_sampler_room() - stage_units_claimed(stages[-1])
        if len(got) > room:
            fail(f"{name}: samples {len(got)} of its images, past the {room} a stage has slots for: {', '.join(got)}")
    if not sampled:
        fail("no program samples an image: the sampler count reads nothing")
    most = 0
    for name, stages in texts.items():
        for k, s in enumerate(stages):
            points = ubo_points(s)
            most = max(most, len(points))
            # the dome's fragment stage and every pass read the block; the sky vertex stage is Alloy's own
            if ("CxSky" in points or k == len(stages) - 1) and points.get("CxSky") != UBO_SKY:
                fail(f"{name}: CxSky is on point {points.get('CxSky', 'none (undeclared)')}, UboSlots.Sky is {UBO_SKY}")
            if len(points) > UBO_BUDGET:
                fail(f"{name}: {len(points)} uniform blocks, past the per-stage budget of {UBO_BUDGET}")
            taken = {}
            for block, at in points.items():
                if at in taken and taken[at] != block:
                    fail(f"{name}: {block} and {taken[at]} both claim point {at}")
                taken[at] = block
    # The block's names are macros and functions in every program that includes it; a host environment using one
    # of them for its own would be rewritten under it. Renaming is the schema's job (tools/sky/gen.py), not the host's.
    names = engine_names(raw)
    for host in ("cx_sky_fs", "cx_skyenv_f", "cx_vanwhole_f", "cx_stageenv", "cx_pass_cs"):
        hit = sorted(names & set(re.findall(r"\b[A-Za-z_]\w*\b", COMMENTS_RE.sub(" ", g[host]))))
        if hit:
            fail(f"the CxSky block's {', '.join(hit)} collide with {host}.glsl's own -- rename the schema field")
    print(f"{tag}: sky, {len(images)} image(s), {len(passes)} pass(es), {len(names)} block names, at most {most} "
          f"uniform block(s) a stage of {UBO_BUDGET}, at most {sampled} sampled image(s) of {room}" + ("" if bad else " -- ok"))
    out.update(texts)
    return out, bad


# The C#<->Python pin. CX.Alloy.StageResources.SelfCheck asserts its grammar on literal declaration lines and the
# enum each format maps to; those literals are read back out of that file here and run through THIS parser,
# which has to reach the same verdicts. Two parsers for one grammar stay one grammar only if something says so.
NATIVE_SELFCHECK_CS = os.path.join(MANAGED, "Alloy/Pass/StageResources.SelfCheck.cs")
NATIVE_CS_GOOD = re.compile(r'const string good = """\n(.*?)\n[ \t]*""";', re.S)
NATIVE_CS_BAD = re.compile(r'Bad\(check,\s*"((?:[^"\\]|\\.)*)"')
NATIVE_CS_FMT = re.compile(r'Fmt\("(\w+)"\)\s*==\s*(0x[0-9A-Fa-f]+)')


def check_native_grammar():
    """The accept/refuse lines and the format enums StageResources.SelfCheck.cs asserts, run through this parser."""
    cs = open(NATIVE_SELFCHECK_CS).read()
    bad = 0
    good = NATIVE_CS_GOOD.search(cs)
    if good is None:
        print(f"native grammar: FAILED -- no `const string good` block in {os.path.basename(NATIVE_SELFCHECK_CS)}")
        return 1
    try:
        images, passes, fog, overlay = native_decls(good.group(1))
    except ValueError as e:
        print(f"native grammar: FAILED -- C# accepts its own good block, this parser does not: {e}")
        return 1
    # ...and that block is the FIXTURE's own declarations, so the hand-written literals are tied to the file
    # the gate compiles rather than to nothing.
    fix = os.path.join(NATIVE_FIXTURE, "cx_cxdemo_sky.shd")
    if os.path.exists(fix):
        if native_decls(open(fix, encoding="latin1").read()) != (images, passes, fog, overlay):
            print("native grammar: FAILED -- StageResources.SelfCheck.cs's good block is not the fixture's declarations")
            bad = 1
    refused = NATIVE_CS_BAD.findall(cs)
    if not refused:
        print(f"native grammar: FAILED -- no Bad(check, ...) lines in {os.path.basename(NATIVE_SELFCHECK_CS)}")
        return 1
    for esc in refused:
        line = esc.replace("\\n", "\n")
        try:
            native_decls(line)
        except ValueError:
            continue
        print(f"native grammar: FAILED -- C# refuses `{line}` and this parser accepts it")
        bad = 1
    enums = {n: int(v, 16) for n, v in NATIVE_CS_FMT.findall(cs)}
    mine = {n: e for n, (e, _) in NATIVE_FORMAT_ENUM.items()}
    if enums != mine:
        print(f"native grammar: FAILED -- the format enums differ: C# says {enums}, this says {mine}")
        bad = 1
    print(f"native grammar: {'ok' if not bad else 'FAILED'} ({len(images)} image(s) and {len(passes)} pass(es) "
          f"accepted, {len(refused)} line(s) refused, {len(enums)} format enum(s) pinned)")
    return bad


def target_fixtures(raw):
    """Every program Alloy's targeting shape reaches, with each content_stage.TARGET_FIXTURE inc_target spliced under
    its own inc_standard: it must compile with the copy (no stub fallback), and CxTargetApply must call the entry
    points the fixture names, in order, and nothing else. Returns the programs and whether every adapter held."""
    progs, bad, plain = {}, 0, programs(raw)
    for case, (files, calls) in content_stage.TARGET_FIXTURE.items():
        fix = programs({k: splice(v, {}, raw, content=files.get) for k, v in raw.items()})
        reached = {n: st for n, st in fix.items() if st != plain[n]}
        apply = re.search(r"void CxTargetApply\(inout vec4 c, float s\) \{([^\n]*)", "\n".join(next(iter(reached.values()), ())))
        if apply is None or tuple(re.findall(r"\b(\w+)\s*\(", apply.group(1))) != calls:
            print(f"inc_target fixture ({case}): FAILED -- the adapter does not call {', '.join(calls)}, in that order: "
                  + (apply.group(0) if apply else "no adapter, Alloy's stub stands"))
            bad = 1
        progs.update({f"{n} (inc_target fixture: {case})": st for n, st in reached.items()})
    print(f"inc_target fixture: {len(content_stage.TARGET_FIXTURE)} copies, {len(progs)} program(s)" + (" -- ok" if not bad else ""))
    return progs, bad


def main():
    raw = shaders()
    g = spliced(raw)
    try:
        progs = programs(g)
    except KeyError as e:
        sys.exit(f"could not find shader file {e} -- did a stage get renamed?")
    content, bad_content = content_programs(g)
    progs.update(content)
    progs.update(post_programs(raw, g))
    native, bad_native = native_programs(raw, g)
    progs.update(native)
    engine, bad_engine = engine_programs(raw, g)
    progs.update(engine)
    strict, bad_target = target_fixtures(raw)
    progs.update(strict)

    shipped = programs(raw)
    if LEFT_HERE - shipped.keys():
        sys.exit("LEFT_HERE names no program: " + ", ".join(sorted(LEFT_HERE - shipped.keys())))
    here = {n: st for n, st in progs.items() if n in LEFT_HERE or st != shipped.get(n)}

    sys.stdout.flush()
    bad = int(subprocess.run([os.path.join(ROOT, "tools/shader-check.sh")]).returncode != 0)
    validate = shutil.which("spirv-val") is not None
    if not validate:
        print("spirv-val: SKIPPED -- not installed (Arch: spirv-tools); modules are compiled, not validated")
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        # each check waits on a glslang process, so threads are enough; the report keeps the table's order
        errs = pool.map(lambda p: check_program(*p, tmp, validate), here.items())
        for (name, stages), err in zip(here.items(), errs):
            stub = with_override_stubs(stages) if err is not None and name not in strict else stages
            if stub != stages and check_program(name, stub, tmp, validate) is None:
                print(f"{name}: ok (fallback: the content inc_target.shd does not compile here, so Alloy's shape draws, "
                      f"as at runtime) -- {next((l for l in err.splitlines() if 'ERROR' in l), err.splitlines()[0]).strip()}")
                continue
            print(f"{name}: {'ok' if err is None else 'FAILED'}")
            if err is not None:
                bad = 1
                print(err)
    print(f"{len(here)} programs more from {len(g)} embedded .glsl: "
          + ("FAILED" if bad else f"every stage compiles to a {VK_ENV} module"
             + (" and validates" if validate else ", unvalidated")))
    bad |= bad_content
    bad |= bad_native
    bad |= bad_engine
    bad |= bad_target
    bad |= check_native_grammar()
    bad |= check_ssbo(progs)
    bad |= check_early_z(progs)
    bad |= check_cuts(progs)
    bad |= check_material(g)
    bad |= audit(g)
    return bad


if __name__ == "__main__":
    sys.exit(main())
