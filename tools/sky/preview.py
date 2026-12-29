#!/usr/bin/env python3
"""Render a content sky offline, the way Alloy composes it, into PNGs.

    tools/sky/preview.py --scene 'month=3 day=20 hour=17.9 cover=0.3 yaw=268 pitch=6' -o dusk.png
    tools/sky/preview.py --sheet tools/sky/sheet.txt -o out/              # one PNG per line + a contact sheet
    tools/sky/preview.py --compare --sheet tools/sky/sheet.txt -o out/    # the stage beside its native cx_ stage
    tools/sky/preview.py --bench 30 --size 2560x1440 --sheet ... -o out/  # median GPU time per pass
    tools/sky/preview.py --coverage skyPano --scene 'hour=12'              # cloud share overhead per cover
    tools/sky/preview.py --engine --sheet tools/sky/sheet.txt -o out/     # CX's own sky engine (cx_skyengine)
    tools/sky/preview.py --engine --motion 4 --sheet turn.txt -o out/     # frames mid-turn, against the settled view
    tools/sky/preview.py --engine --look avernus --sheet tools/sky/sheet.txt -o out/  # one of CX's looks
    tools/sky/preview.py --engine --looks my_module/cx_skylooks.2da --look storm ...  # a look from your own file

The sky is drawn from the real pieces: the dome mesh out of the material's ASCII .mdl, its textures, the embedded
cx_sky_fs wrapper with the content stage spliced into its region (check-shaders.py's own splice), and -- for a
native stage (cx_<stage>) -- the images and compute passes its `#pragma cx_image`/`cx_pass` lines declare, run through
cx_pass_cs. Frame passes run --frames times per scene with the camera held still, so temporal accumulation has
converged the way it would in a held view. The frame is then presented the way the resolve presents a sky pixel:
its own value plus the bloom bleed, encoded, no exposure and no tonemap.

--engine draws CX's own sky engine instead: the embedded cx_skyengine dome and its cx_se_* passes (a content file of
the same name still wins, as in the client), with the CxSky block filled the way the engine fills it each frame --
the schema's defaults (tools/sky/schema.tsv), --look's look over them (from tools/sky/cx_skylooks.2da, or --looks's
file, read by the client's rules: a refused row or column is reported and left out), --profile's fields over that,
and the engine-written state taken from
the scene (the sun from the calendar, as a server's sky.sun line would place it; Selune on the engine's built-in path
at the scene's hour with the scene's phase, lit from that phase, and her Tears, as the engine draws them with nothing
sent -- moon=0 is the engine's "no moon", tears=0 its "sky.tears off", tearseed= the seed; cover, storm, tint, flash,
comet, t). It reads the scene; it does not run the engine's easing or a server's sky.* lines, so a fade or a rotation
rate shows as its end state.

Needs the NVIDIA EGL device (headless), numpy and Pillow. Content resolves from --content (default: the
CONTENT_SHADERS path, tools/paths.py) and then from the game's own shaders.
"""
import json
import argparse
import ctypes as C
import importlib.util
import math
import os
import re
import sys

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import content_stage  # noqa: E402
import paths  # noqa: E402


def load_check_shaders(content):
    os.environ["CX_CONTENT_SHD"] = content
    spec = importlib.util.spec_from_file_location("check_shaders", os.path.join(ROOT, "check-shaders.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# --- the declaration grammar (docs/shader-overrides.md, "Native stages, images and passes") -----------------------
# One grammar, one parser: check-shaders.py's, which is itself pinned to CX.Alloy.StageResources'. This only turns
# what it returns into the shape this tool indexes by.
KINDS = {"tex2d": "2d", "tex3d": "3d", "view": "view"}


def sky_decls(cs, text):
    """({name: {kind, size, fmt, flags}}, [(once|frame, resref, image)], overlay image or None) for a native
    stage's declarations. A probe pass runs with the frame's here: --coverage reads the panorama one fills."""
    images, passes, _, overlay = cs.native_decls(text)
    out = {}
    for i in images:
        kind = KINDS[i["shape"]]
        size = [i["div"]] if kind == "view" else ([i["w"], i["h"], i["d"]] if kind == "3d" else [i["w"], i["h"]])
        out[i["name"]] = dict(kind=kind, size=size, fmt=i["format"],
                              flags={f for f in ("history", "mips", "clamp") if i[f]})
    return out, [("frame" if p["when"] == "probe" else p["when"], p["ref"], p["image"]) for p in passes], overlay


# --- GL through a headless EGL context ------------------------------------------------------------------------------
# check-shaders.py made this context while it linked every program on the GL driver. Alloy is Vulkan-only now and
# the checker compiles to SPIR-V, so the context lives here, with the one tool that still draws through GL.
NV_EGL = ("/usr/share/glvnd/egl_vendor.d/10_nvidia.json", "/run/opengl-driver/share/glvnd/egl_vendor.d/10_nvidia.json")

def gl_context():
    """(fn, None) for a current GL 4.6 context on the NVIDIA driver through a headless EGL device, where fn is its
    proc lookup `fn(name, restype, *argtypes)`; (None, why) when there is none."""
    vendor = os.environ.get("__EGL_VENDOR_LIBRARY_FILENAMES") or next((f for f in NV_EGL if os.path.exists(f)), None)
    if not vendor:
        return None, "no NVIDIA EGL vendor file (looked for " + ", ".join(NV_EGL) + ")"
    os.environ["__EGL_VENDOR_LIBRARY_FILENAMES"] = vendor
    lib = paths.get("LIBEGL") or "libEGL.so.1"
    try:
        egl = C.CDLL(lib)
    except OSError as e:
        return None, f"{lib} did not load ({e}); name libglvnd's with LIBEGL (local.env.example)"
    egl.eglGetProcAddress.restype = C.c_void_p
    egl.eglGetProcAddress.argtypes = [C.c_char_p]

    def fn(name, res, *args):
        p = egl.eglGetProcAddress(name.encode())
        return C.CFUNCTYPE(res, *args)(p) if p else None
    qd = fn("eglQueryDevicesEXT", C.c_uint, C.c_int, C.POINTER(C.c_void_p), C.POINTER(C.c_int))
    gpd = fn("eglGetPlatformDisplayEXT", C.c_void_p, C.c_uint, C.c_void_p, C.c_void_p)
    devs = (C.c_void_p * 8)()
    n = C.c_int(0)
    if not qd or not gpd or not qd(8, devs, C.byref(n)) or n.value == 0:
        return None, "no EGL device"
    egl.eglInitialize.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p]
    egl.eglCreateContext.restype = C.c_void_p
    egl.eglCreateContext.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.POINTER(C.c_int)]
    egl.eglMakeCurrent.argtypes = [C.c_void_p] * 4
    dpy = gpd(0x313F, devs[0], None)   # not-an-offset: EGL_PLATFORM_DEVICE_EXT
    if not dpy or not egl.eglInitialize(dpy, None, None):
        return None, "the EGL device did not initialise"
    egl.eglBindAPI(0x30A2)   # not-an-offset: EGL_OPENGL_API
    attrs = (C.c_int * 5)(0x3098, 4, 0x30FB, 6, 0x3038)   # not-an-offset: MAJOR 4, MINOR 6, EGL_NONE
    ctx = egl.eglCreateContext(dpy, None, None, attrs)
    if not ctx or not egl.eglMakeCurrent(dpy, None, None, ctx):
        return None, "no 4.6 context on the EGL device"
    return fn, None


class Member:
    """A uniform inside a uniform block: the block's buffer, the member's byte offset and its matrix stride."""
    def __init__(self, buffer, offset, stride):
        self.buffer, self.offset, self.stride = buffer, offset, stride


class GL:
    def __init__(self, fn):
        u, i, f, p, vp = C.c_uint, C.c_int, C.c_float, C.c_char_p, C.c_void_p
        sig = {
            "glCreateShader": (u, u), "glShaderSource": (None, u, i, C.POINTER(p), vp), "glCompileShader": (None, u),
            "glGetShaderiv": (None, u, u, C.POINTER(i)), "glGetShaderInfoLog": (None, u, i, vp, p),
            "glCreateProgram": (u,), "glAttachShader": (None, u, u), "glLinkProgram": (None, u),
            "glGetProgramiv": (None, u, u, C.POINTER(i)), "glGetProgramInfoLog": (None, u, i, vp, p),
            "glUseProgram": (None, u), "glGetUniformLocation": (i, u, p),
            "glUniform1i": (None, i, i), "glUniform1f": (None, i, f), "glUniform2i": (None, i, i, i),
            "glUniform2f": (None, i, f, f), "glUniform3f": (None, i, f, f, f), "glUniform4f": (None, i, f, f, f, f),
            "glUniformMatrix4fv": (None, i, i, C.c_ubyte, C.POINTER(f)), "glUniformMatrix3fv": (None, i, i, C.c_ubyte, C.POINTER(f)),
            "glUniform3i": (None, i, i, i, i), "glUniform4i": (None, i, i, i, i, i),
            "glGetProgramResourceIndex": (u, u, u, p),
            "glGetProgramResourceiv": (None, u, u, u, i, C.POINTER(u), i, C.POINTER(i), C.POINTER(i)),
            "glCreateTextures": (None, u, i, C.POINTER(u)), "glTextureStorage2D": (None, u, i, u, i, i),
            "glTextureStorage3D": (None, u, i, u, i, i, i), "glTextureSubImage2D": (None, u, i, i, i, i, i, u, u, vp),
            "glTextureParameteri": (None, u, u, i), "glGenerateTextureMipmap": (None, u),
            "glBindTextureUnit": (None, u, u), "glBindImageTexture": (None, u, u, i, C.c_ubyte, i, u, u),
            "glGetTextureImage": (None, u, i, u, u, i, vp), "glDeleteTextures": (None, i, C.POINTER(u)),
            "glCreateFramebuffers": (None, i, C.POINTER(u)), "glNamedFramebufferTexture": (None, u, u, u, i),
            "glBindFramebuffer": (None, u, u), "glViewport": (None, i, i, i, i),
            "glClearColor": (None, f, f, f, f), "glClear": (None, u), "glEnable": (None, u), "glDisable": (None, u),
            "glClearDepth": (None, C.c_double), "glDepthRange": (None, C.c_double, C.c_double),
            "glDepthFunc": (None, u), "glDepthMask": (None, C.c_ubyte), "glScissor": (None, i, i, i, i),
            "glCreateVertexArrays": (None, i, C.POINTER(u)), "glCreateBuffers": (None, i, C.POINTER(u)),
            "glNamedBufferData": (None, u, C.c_ssize_t, vp, u),
            "glVertexArrayVertexBuffer": (None, u, u, u, C.c_ssize_t, i),
            "glVertexArrayAttribFormat": (None, u, u, i, u, C.c_ubyte, u),
            "glVertexArrayAttribBinding": (None, u, u, u), "glEnableVertexArrayAttrib": (None, u, u),
            "glBindVertexArray": (None, u), "glDrawArrays": (None, u, i, i),
            "glDispatchCompute": (None, u, u, u), "glMemoryBarrier": (None, u), "glFinish": (None,),
            "glGetActiveUniformBlockiv": (None, u, u, u, C.POINTER(i)), "glUniformBlockBinding": (None, u, u, u),
            "glBindBufferBase": (None, u, u, u), "glNamedBufferSubData": (None, u, C.c_ssize_t, C.c_ssize_t, vp),
            "glGetError": (u,), "glGenQueries": (None, i, C.POINTER(u)), "glBeginQuery": (None, u, u),
            "glEndQuery": (None, u), "glGetQueryObjectui64v": (None, u, u, C.POINTER(C.c_uint64)),
        }
        for name, (res, *args) in sig.items():
            h = fn(name, res, *args)
            if h is None:
                sys.exit(f"no {name} on this context")
            setattr(self, name[2:], h)
        # A stage reads the engine's and the pass's terms out of uniform blocks (CxEngine, CxPass) and the rest as
        # loose uniforms; loc() answers for either, and these setters write whichever it names.
        self.block_points = 0
        self.members = {}
        for n in ("1i", "2i", "3i", "4i", "1f", "2f", "3f", "4f"):
            setattr(self, "Uniform" + n, self.routed(getattr(self, "Uniform" + n), "i" if n[1] == "i" else "f"))
        for n in ("Matrix3fv", "Matrix4fv"):
            setattr(self, "Uniform" + n, self.routed_matrix(getattr(self, "Uniform" + n), int(n[6])))

    def routed(self, loose, kind):
        def put(at, *vals):
            if not isinstance(at, Member):
                return loose(at, *vals)
            data = ((C.c_int if kind == "i" else C.c_float) * len(vals))(*vals)
            self.NamedBufferSubData(at.buffer, at.offset, C.sizeof(data), data)
        return put

    def routed_matrix(self, loose, n):
        def put(at, count, transpose, values):
            if not isinstance(at, Member):
                return loose(at, count, transpose, values)
            # std140: each column starts on the member's matrix stride
            for col in range(n):
                data = (C.c_float * n)(*values[col * n:col * n + n])
                self.NamedBufferSubData(at.buffer, at.offset + col * at.stride, C.sizeof(data), data)
        return put

    def gen(self, call, *a):
        x = C.c_uint(0)
        call(*a, 1, C.byref(x))
        return x.value

    def program(self, stages, what):
        prog = self.CreateProgram()
        for kind, src in stages:
            s = self.CreateShader(kind)
            buf = C.c_char_p(src.encode("latin1"))
            self.ShaderSource(s, 1, C.byref(buf), None)
            self.CompileShader(s)
            ok = C.c_int(0)
            self.GetShaderiv(s, 0x8B81, C.byref(ok))   # not-an-offset: GL_COMPILE_STATUS
            if not ok.value:
                log = C.create_string_buffer(16384)
                self.GetShaderInfoLog(s, 16384, None, log)
                dump = os.path.join(os.environ.get("TMPDIR", "/tmp"), re.sub(r"\W", "_", what) + ".glsl")
                open(dump, "w", encoding="latin1").write(src)
                sys.exit(f"{what}: compile failed (source in {dump})\n" + log.value.decode(errors="replace")[:4000])
            self.AttachShader(prog, s)
        self.LinkProgram(prog)
        ok = C.c_int(0)
        self.GetProgramiv(prog, 0x8B82, C.byref(ok))   # not-an-offset: GL_LINK_STATUS
        if not ok.value:
            log = C.create_string_buffer(16384)
            self.GetProgramInfoLog(prog, 16384, None, log)
            sys.exit(f"{what}: link failed\n" + log.value.decode(errors="replace")[:4000])
        # one zeroed buffer per uniform block, on a binding point of its own
        n = C.c_int(0)
        self.GetProgramiv(prog, 0x8A36, C.byref(n))   # not-an-offset: GL_ACTIVE_UNIFORM_BLOCKS
        buffers = []
        for b in range(n.value):
            size = C.c_int(0)
            self.GetActiveUniformBlockiv(prog, b, 0x8A40, C.byref(size))   # not-an-offset: GL_UNIFORM_BLOCK_DATA_SIZE
            buf = self.gen(self.CreateBuffers)
            self.NamedBufferData(buf, size.value, C.create_string_buffer(size.value), 0x88E8)   # not-an-offset: GL_DYNAMIC_DRAW
            self.UniformBlockBinding(prog, b, self.block_points)
            self.BindBufferBase(0x8A11, self.block_points, buf)   # not-an-offset: GL_UNIFORM_BUFFER
            self.block_points += 1
            buffers.append(buf)
        self.members[prog] = (buffers, {})
        return prog

    def loc(self, prog, name):
        """Where a uniform is set: its location, a Member when a uniform block holds it, -1 when the program has none."""
        at = self.GetUniformLocation(prog, name.encode())
        if at >= 0:
            return at
        buffers, known = self.members[prog]
        if name not in known:
            known[name] = -1
            idx = self.GetProgramResourceIndex(prog, 0x92E1, name.encode())   # not-an-offset: GL_UNIFORM
            if idx != 0xFFFFFFFF:
                props = (C.c_uint * 3)(0x92FD, 0x92FC, 0x92FF)   # not-an-offset: GL_BLOCK_INDEX, GL_OFFSET, GL_MATRIX_STRIDE
                out = (C.c_int * 3)()
                self.GetProgramResourceiv(prog, 0x92E1, idx, 3, props, 3, None, out)   # not-an-offset: GL_UNIFORM
                if out[0] >= 0:
                    known[name] = Member(buffers[out[0]], out[1], out[2])
        return known[name]

    def utype(self, prog, name):
        """The GL type of a uniform, or None when the program does not use it."""
        idx = self.GetProgramResourceIndex(prog, 0x92E1, name.encode())   # not-an-offset: GL_UNIFORM
        if idx == 0xFFFFFFFF:
            return None
        prop, out = C.c_uint(0x92FA), C.c_int(0)   # not-an-offset: GL_TYPE
        self.GetProgramResourceiv(prog, 0x92E1, idx, 1, C.byref(prop), 1, None, C.byref(out))   # not-an-offset: GL_UNIFORM
        return out.value


TEX2D, TEX3D = 0x0DE1, 0x806F   # not-an-offset: GL enums
LINEAR, LMIPL, REPEAT, CLAMP = 0x2601, 0x2703, 0x2901, 0x812F   # not-an-offset: GL enums
MIN, MAG, WS, WT, WR = 0x2801, 0x2800, 0x2802, 0x2803, 0x8072   # not-an-offset: GL enums


def is_image_type(t):
    return 0x904C <= t <= 0x906B   # not-an-offset: the GL_IMAGE_* / GL_INT_IMAGE_* / GL_UNSIGNED_INT_IMAGE_* type range


# --- scene inputs ---------------------------------------------------------------------------------------------------
# The scene vocabulary. year..hour, yaw/pitch/fov, eyez (the eye's height over the dome's centre, metres), t (the
# client clock, seconds) and main (0 = a probe face) are the engine's and the camera's. cover, storm, tint, phase,
# moon, armed, flash, flashaz, comet, cometseed, noir and flare are the scriptable slots the REFERENCE content's sky
# reads (Shadows over Westgate: slots 4, 9, 10, 11, 12, 13, 16 -- see uniforms() below), and aim=sun|moon points
# the camera along its inc_skymath model. occlude=x0,y0,x1,y1[,...] stands scene geometry in front of the dome:
# rectangles in screen fractions from the top left, at a depth the dome fails, as an area's opaque set does. spin= turns the
# camera that many degrees of yaw per frame and dt= runs the clock that many seconds per frame, both ending on the scene's
# own yaw and t, so temporal accumulation is seen under motion; orbit= puts the eye that many metres behind the point it
# turns about, as the game's camera circles the player. tears= (0 or 1) and tearseed= are the engine's sky.tears; with
# --engine, aim=moon points at the engine's built-in moon rather than the calendar's. With --engine, flash= is the
# strike's power and flashaz= its bearing (degrees clockwise from north); strike=dist,height,kind,spread places it
# (km out and up, kind 0 a sheet, 1 a bolt, 2 heat lightning; the engine's SKY_STRIKE, default its schema row) and
# strikeseed= sets where a sheet has wandered; its colour is the look's LIGHTNING_COL. precip=rain[,snow[,dust[,slant]]] is
# what falls under the engine's clouds (SKY_PRECIP). Another sky sets its own uniforms raw: u.<name>=x[,y[,z[,w]]] for a float/vec,
# i.<name>=n for an int (e.g. u.scriptableVec3=0,0,1,0).
DEFAULTS = dict(year=1372, month=6, day=15, hour=12.0, cover=0.0, storm=0.0, phase=0.5, tint=(0, 0, 0),
                flash=0.0, flashaz=0.0, comet=-1.0, cometseed=0.37, noir=0, yaw=180.0, pitch=15.0, fov=70.0,
                t=3600.0, moon=1, armed=1, aim="", main=1, eyez=8.0, flare=1, occlude=(), spin=0.0, dt=0.0, orbit=0.0,
                tears=1, tearseed=0.0, strike=(), strikeseed=0.0, clouds=1, precip=())


def parse_scene(text):
    s = dict(DEFAULTS, raw=[])
    for tok in text.split():
        k, _, v = tok.partition("=")
        if k.startswith(("u.", "i.")):
            s["raw"].append((k[0], k[2:], [float(x) for x in v.split(",")]))
            continue
        if k not in s:
            sys.exit(f"unknown scene key {k} (have: {', '.join(s)})")
        s[k] = (tuple(float(x) for x in v.split(",")) if k in ("tint", "occlude", "strike", "precip") else v if k == "aim"
                else int(v) if isinstance(s[k], int) else float(v))
    return s


LAT, TILT = 0.6109, 0.4091   # inc_skymath's SUN_LATITUDE / SUN_TILT


def body_dir(s, which):
    """inc_skymath's SunDir / MoonDir, for aiming the preview camera at a body."""
    doy = (s["month"] - 1) * 30 + (s["day"] - 1)
    hour, phase = s["hour"], (s["phase"] % 1.0 if which == "moon" else 0.0)
    decl = -TILT * math.cos(6.28319 * (doy + phase * 360.0 + 10.0) / 360.0)
    if which == "moon":
        days = (s["year"] - 1358) * 360.0 + doy - 329.0
        decl += 0.35 * math.sin(6.28319 * (((days * 24.0 + hour) / 658.596) % 1.0))
    H = (hour - 12.0) / 12.0 * math.pi - phase * 6.2831853
    se = math.sin(LAT) * math.sin(decl) + math.cos(LAT) * math.cos(decl) * math.cos(H)
    d = np.array([-math.sin(H) * math.cos(decl), (math.sin(decl) - se * math.sin(LAT)) / math.cos(LAT), se])
    return d / np.linalg.norm(d)


# The engine's built-in sky (rust/cx_core/src/alloy/sky/engine.rs): the moon at noon 5 degrees nearer the pole than
# the point opposite the noon sun, turned a full turn per 24 game hours about the south pole.
ENGINE_NOON_MOON = np.array([0.0, 0.5735764, -0.819152])
ENGINE_SOUTH_POLE = np.array([0.0, -0.8660254, -0.5])


def rotate(v, k, angle):
    """`v` turned `angle` radians about unit `k`, right-handed (Rodrigues), as the engine's rotate."""
    c, s = math.cos(angle), math.sin(angle)
    return v * c + np.cross(k, v) * s + k * np.dot(k, v) * (1.0 - c)


def engine_moon_dir(s):
    """The engine's built-in moon at the scene's hour: where she stands with no sky.moon line."""
    return rotate(ENGINE_NOON_MOON, ENGINE_SOUTH_POLE, 2.0 * math.pi / 24.0 * (s["hour"] - 12.0))


def lit_by_phase(m, phase):
    """The engine's lit_by_phase: the light on a moon at unit `m` that makes her face show `phase` (0 new, 0.5 full)."""
    e = math.pi if phase < 0.0 else 2.0 * math.pi * phase
    ref = np.array([1.0, 0.0, 0.0]) if abs(m[2]) > 0.97 else np.array([0.0, 0.0, 1.0])
    r = np.cross(ref, m)
    return math.cos(e) * m - math.sin(e) * r / np.linalg.norm(r)


def look(yaw, pitch):
    """World direction for a compass yaw (0 = north, 90 = east) and a pitch above the horizon, degrees."""
    y, p = math.radians(yaw), math.radians(pitch)
    return np.array([math.sin(y) * math.cos(p), math.cos(y) * math.cos(p), math.sin(p)])


def view_proj(eye, fwd, fov, aspect):
    f = fwd / np.linalg.norm(fwd)
    up = np.array([0.0, 0.0, 1.0]) if abs(f[2]) < 0.99 else np.array([0.0, 1.0, 0.0])
    r = np.cross(f, up); r /= np.linalg.norm(r)
    u = np.cross(r, f)
    view = np.identity(4)
    view[0, :3], view[1, :3], view[2, :3] = r, u, -f
    view[:3, 3] = -view[:3, :3] @ eye
    n, fa = 0.5, 5000.0
    t = 1.0 / math.tan(math.radians(fov) / 2)
    proj = np.zeros((4, 4))
    proj[0, 0], proj[1, 1] = t / aspect, t
    proj[2, 2], proj[2, 3], proj[3, 2] = (fa + n) / (n - fa), 2 * fa * n / (n - fa), -1.0
    return proj, proj @ view


def mat(m):
    """A numpy 4x4 (math convention, M @ v) as the column-major floats glUniformMatrix4fv reads untransposed."""
    return (C.c_float * 16)(*np.asarray(m, dtype=np.float64).T.flatten())


# --- the dome --------------------------------------------------------------------------------------------------------
def load_mdl(path):
    """The first trimesh of an ASCII .mdl: (triangle positions incl. the node's position, triangle uvs)."""
    lines = open(path, encoding="latin1").read().split("\n")
    pos, verts, tverts, faces = np.zeros(3), [], [], []
    i = 0
    while i < len(lines):
        t = lines[i].split()
        if t[:1] == ["position"]:
            pos = np.array([float(x) for x in t[1:4]])
        elif t[:1] in (["verts"], ["tverts"], ["faces"]):
            n, which = int(t[1]), t[0]
            for line in lines[i + 1:i + 1 + n]:
                v = line.split()
                if which == "verts":
                    verts.append([float(x) for x in v[:3]])
                elif which == "tverts":
                    tverts.append([float(x) for x in v[:2]])
                else:
                    faces.append([int(x) for x in v[:8]])
            i += n
        elif t[:1] == ["endnode"] and verts:
            break
        i += 1
    verts, tverts = np.array(verts) + pos, np.array(tverts)
    p = np.array([[verts[f[k]] for k in range(3)] for f in faces]).reshape(-1, 3)
    uv = np.array([[tverts[f[4 + k]] for k in range(3)] for f in faces]).reshape(-1, 2)
    return p.astype(np.float32), uv.astype(np.float32)


def read_mtr(path):
    out = {}
    for line in open(path, encoding="latin1"):
        t = line.split("//")[0].split()
        if len(t) >= 2:
            out[t[0].lower()] = t[1].lower()
    return out


VS = """#version 460 core
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec2 aUV;
uniform mat4 uVP;
uniform mat4 uModel;
out vec2 vUV;
flat out float vAlpha;
out vec3 vWorld;
void main()
{
    vec4 w = uModel * vec4(aPos, 1.0);
    gl_Position = uVP * w;
    vUV = aUV;
    vAlpha = 1.0;
    vWorld = w.xyz;
}
"""


class Sky:
    def __init__(self, gl, cs, content, stage, native, size, assets):
        self.gl, self.cs, self.content, self.size = gl, cs, content, size
        self.g = cs.shaders()
        # the resource chain the game reads the stage from: the content folder over the game's own shaders, and for
        # the sky engine's own names the embedded files after both (VanillaShader.Owned / OwnedText)
        embedded = cs.EmbeddedChain(self.g)
        self.read = content_stage.Chain([content], content_stage.stock_shaders(paths.get("NWN_DIR") or ""),
                                        extra=lambda r: embedded(r) if engine_owned(r) else None)
        self.block = None   # the CxSky floats (--engine): set by main, uploaded with each program's uniforms
        self.block_at = {}
        self.stage = stage
        self.native = native
        self.images_decl, self.passes_decl, self.overlay = sky_decls(cs, self.read(stage) or "") if native else ({}, [], None)
        self.last_overlay = None
        fs = self.dome(stage, native)
        self.prog = gl.program([(0x8B31, VS), (0x8B30, fs)], stage)   # not-an-offset: GL_VERTEX_SHADER, GL_FRAGMENT_SHADER
        self.images = {}
        self.passes = []
        for when, ref, img in self.passes_decl:
            src = self.sized(cs.splice(self.g["cx_pass_cs"].replace("$PASSCS$", ref), {}, self.g, read=self.read))
            p = gl.program([(0x91B9, src)], ref)   # not-an-offset: GL_COMPUTE_SHADER
            grp = (C.c_int * 3)()
            gl.GetProgramiv(p, 0x8267, grp)   # not-an-offset: GL_COMPUTE_WORK_GROUP_SIZE
            self.passes.append((when, ref, img, p, tuple(grp)))
        self.prog_ref = {p: ref for _, ref, _, p, _ in self.passes}
        self.prog_ref[self.prog] = "dome"
        self.game = {}
        self.assets = assets
        self.fresh = True
        self.once_done = False
        self.frame = 0
        self.prev_vp = None

    def dome(self, stage, native):
        """The dome's fragment stage as Alloy hosts it (check-shaders' sky_pair, which mirrors SkyStage): the content
        stage translated whole into cx_sky_fs, under CX_NATIVE for a native one."""
        if self.read(stage) is None:
            sys.exit(f"{stage}.shd not found under {self.content} or the game's shaders")
        _, fs, _, res = self.cs.sky_pair(self.g, None, stage, self.read, native_fs=native)
        if res is not None and res.refused:
            sys.exit(f"{stage}.shd is refused as a sky stage: {res.refused}")
        return self.sized(fs)

    def sized(self, src):
        for tok, val in self.cs.TOKENS.items():
            src = src.replace(tok, val)
        return src

    def fmt(self, im):
        """The declared format's GL sized internal format, out of check-shaders' own table."""
        return self.cs.NATIVE_FORMAT_ENUM[im["fmt"]][0]

    def make_images(self):
        gl = self.gl
        for name, d in self.images_decl.items():
            if d["kind"] == "view":
                n = d["size"][0]
                dims = [-(-self.size[0] // n), -(-self.size[1] // n)]
            else:
                dims = d["size"]
            three = d["kind"] == "3d"
            levels = (int(math.log2(max(dims))) + 1) if "mips" in d["flags"] else 1
            names = []
            for _ in range(2 if "history" in d["flags"] else 1):
                t = gl.gen(gl.CreateTextures, TEX3D if three else TEX2D)
                if three:
                    gl.TextureStorage3D(t, levels, self.fmt(d), *dims)
                else:
                    gl.TextureStorage2D(t, levels, self.fmt(d), *dims)
                wrap = CLAMP if (d["kind"] == "view" or "clamp" in d["flags"]) else REPEAT
                for w in (WS, WT, WR):
                    gl.TextureParameteri(t, w, wrap)
                gl.TextureParameteri(t, MIN, LMIPL if levels > 1 else LINEAR)
                gl.TextureParameteri(t, MAG, LINEAR)
                names.append(t)
            self.images[name] = dict(d, dims=dims, tex=names, levels=levels)
        self.fresh = True

    def bind(self, prog):
        """Every declared image the program reads or writes, by name and by the uniform's own type."""
        gl = self.gl
        unit, iunit = 4, 0
        for name, im in self.images.items():
            for uname, tex in ((name, im["tex"][0]), (name + "_prev", im["tex"][-1])):
                if uname.endswith("_prev") and len(im["tex"]) < 2:
                    continue
                t = gl.utype(prog, uname)
                if t is None:
                    continue
                if is_image_type(t):
                    gl.BindImageTexture(iunit, tex, 0, 1 if im["kind"] == "3d" else 0, 0, 0x88BA, self.fmt(im))   # not-an-offset: GL_READ_WRITE
                    gl.Uniform1i(gl.loc(prog, uname), iunit)
                    iunit += 1
                else:
                    gl.BindTextureUnit(unit, tex)
                    gl.Uniform1i(gl.loc(prog, uname), unit)
                    unit += 1

    def engine_block(self, prog, s):
        """The CxSky block for this scene, into the program's own copy of it (each program has its block buffer)."""
        if self.block is None:
            return
        if prog not in self.block_at:
            m = self.gl.loc(prog, "cxSkyV[0]")
            self.block_at[prog] = m if isinstance(m, Member) else None
        m = self.block_at[prog]
        if m is None:
            return
        data = self.block.scene(s)
        self.gl.NamedBufferSubData(m.buffer, m.offset, data.nbytes, data.ctypes.data)

    def uniforms(self, prog, s, eye, vp, inv_clean, proj, main):
        gl = self.gl
        self.engine_block(prog, s)
        L = lambda n: gl.loc(prog, n)
        hour = s["hour"]
        ihour = int(hour)
        def i1(n, v): gl.Uniform1i(L(n), int(v))
        def f1(n, v): gl.Uniform1f(L(n), float(v))
        def v4(n, *v): gl.Uniform4f(L(n), *[float(x) for x in v])
        def v3(n, *v): gl.Uniform3f(L(n), *[float(x) for x in v])
        i1("uModYear", s["year"]); i1("uModMonth", s["month"]); i1("uModDay", s["day"]); i1("uModHour", ihour)
        i1("uModDawn", 6); i1("uModDusk", 19); i1("uModMinutes", 2); i1("uSceneFrame", self.frame)
        # the server's glide clock: pushed hour + rate * stopwatch, with the stopwatch at 0
        f1("uModTransition", 0.0); f1("uWeatherDensity", 0.0)
        i1("uTimeOfDay", int(s["t"] * 1000.0) % 86400000)
        v4("scriptableVec10", (s["phase"] if s["moon"] else -1.0), hour, 1.0, 1.0 if s["armed"] else 0.0)
        if not s["armed"]:
            v4("scriptableVec10", 0, 0, 0, 0)
        v4("scriptableVec11", 0, 0, 0, s["cover"] + 1.0)
        v4("scriptableVec12", *s["tint"], s["storm"])
        v4("scriptableVec15", 0.0, 0.0, 0, 0)
        v4("scriptableVec16", s["flash"], s["flashaz"], 0, 0)
        i1("scriptableInt9", 1 if s["comet"] >= 0 else 0)
        v4("scriptableVec9", max(s["comet"], 0.0), s["cometseed"], 0, 1.0)
        i1("scriptableInt4", s["noir"]); i1("scriptableInt13", s["flare"])
        gl.UniformMatrix4fv(L("uVP"), 1, 0, mat(vp))
        gl.UniformMatrix4fv(L("m_proj"), 1, 0, mat(proj))
        vi = np.identity(4); vi[:3, 3] = eye
        gl.UniformMatrix4fv(L("uViewInv"), 1, 0, mat(vi))
        v3("uEyePos", *eye); v3("uCamPos", *eye); v3("uPlayerPos", *(eye - [0, 0, 8])); v3("uCamFocus", *(eye - [0, 0, 8]))
        i1("uTex", 0); i1("texUnit1", 1); v3("uTint", 1, 1, 1); f1("uSkyFog", 0.0); v4("globalColor", 1, 1, 1, 1)
        i1("uOit", 0); f1("uLodBias", 0.0); v4("uFogParams", 0, 0, 0, 0)
        i1("cxFrame", self.frame); i1("cxMain", 1 if main else 0); i1("cxFresh", 1 if self.fresh else 0)
        gl.UniformMatrix4fv(L("cxInvVp"), 1, 0, mat(inv_clean))
        gl.UniformMatrix4fv(L("cxPrevVp"), 1, 0, mat(self.prev_vp if self.prev_vp is not None else np.linalg.inv(inv_clean)))
        v3("cxEye", *eye); gl.Uniform2i(L("cxView"), *self.size)
        i1("cxOverlay", 1 if self.overlay else 0)
        for name, (kind, vals) in self.game.get(self.prog_ref.get(prog, ""), {}).items():
            if name in ("cxFrame", "cxFresh", "uSceneFrame"):
                continue
            if kind == "i":
                getattr(gl, f"Uniform{len(vals)}i")(L(name), *[int(x) for x in vals])
            elif len(vals) in (9, 16):
                getattr(gl, "UniformMatrix3fv" if len(vals) == 9 else "UniformMatrix4fv")(L(name), 1, 0, (C.c_float * len(vals))(*vals))
            elif len(vals) == 1:
                f1(name, vals[0])
            else:
                getattr(gl, f"Uniform{len(vals)}f")(L(name), *vals)
        for kind, name, vals in s["raw"]:
            if kind == "i":
                i1(name, vals[0])
            elif len(vals) == 1:
                f1(name, vals[0])
            else:
                getattr(gl, f"Uniform{len(vals)}f")(L(name), *vals)

    def run(self, when, s, eye, vp, proj, timings=None):
        gl = self.gl
        inv = np.linalg.inv(vp)
        gl.MemoryBarrier(0xFFFFFFFF)   # not-an-offset: GL_ALL_BARRIER_BITS -- the dome's image stores, as the extender's
        for w, ref, img, p, grp in self.passes:
            if w != when:
                continue
            if timings is not None:
                q = gl.gen(gl.GenQueries)
                gl.BeginQuery(0x88BF, q)   # not-an-offset: GL_TIME_ELAPSED
            gl.UseProgram(p)
            self.uniforms(p, s, eye, vp, inv, proj, True)
            self.bind(p)
            dims = list(self.images[img]["dims"]) + [1, 1]
            gl.DispatchCompute(*[-(-dims[k] // grp[k]) for k in range(3)])
            gl.MemoryBarrier(0xFFFFFFFF)   # not-an-offset: GL_ALL_BARRIER_BITS
            for name, im in self.images.items():
                if im["levels"] > 1 and gl.utype(p, name) is not None and is_image_type(gl.utype(p, name)):
                    gl.GenerateTextureMipmap(im["tex"][0])
            if timings is not None:
                gl.EndQuery(0x88BF)   # not-an-offset: GL_TIME_ELAPSED
                timings.append((ref, q))

    def load_game(self, prefix):
        """A snap's per-program uniforms (<prefix>_native_<pass>.uni, the dome's <prefix>_native_<stage>_<prog>.uni),
        replayed over this tool's own on every frame -- all but the frame counter and the history flag."""
        d, seq = os.path.dirname(prefix), os.path.basename(prefix)
        for fn in sorted(os.listdir(d)):
            if not (fn.startswith(seq + "_native_") and fn.endswith(".uni")):
                continue
            key = fn[len(seq) + 8:-4]
            key = "dome" if key.startswith("cx_") else key
            vals = {}
            for line in open(os.path.join(d, fn)):
                name, kind, *v = line.split()
                vals[name] = (kind, [float(x) for x in v])
            self.game[key] = vals
        print(f"uniforms: {len(self.game)} program(s) from {prefix}: {', '.join(sorted(self.game))}")

    def swap_history(self):
        for im in self.images.values():
            if len(im["tex"]) == 2:
                im["tex"].reverse()


def load_texture(gl, path):
    im = Image.open(path).convert("RGBA")
    w, h = im.size
    t = gl.gen(gl.CreateTextures, TEX2D)
    levels = int(math.log2(max(w, h))) + 1
    gl.TextureStorage2D(t, levels, 0x8058, w, h)   # not-an-offset: GL_RGBA8
    data = im.tobytes()
    gl.TextureSubImage2D(t, 0, 0, 0, w, h, 0x1908, 0x1401, data)   # not-an-offset: GL_RGBA, GL_UNSIGNED_BYTE
    gl.GenerateTextureMipmap(t)
    gl.TextureParameteri(t, MIN, LMIPL); gl.TextureParameteri(t, MAG, LINEAR)
    gl.TextureParameteri(t, WS, REPEAT); gl.TextureParameteri(t, WT, CLAMP)
    gl.TextureParameteri(t, 0x84FE, 8)   # not-an-offset: GL_TEXTURE_MAX_ANISOTROPY
    return t


def find_asset(name, roots):
    for base in roots:
        for root, _, files in os.walk(base):
            for f in files:
                if f.lower().startswith(name + ".") and f.lower().rsplit(".", 1)[1] in ("dds", "tga", "png"):
                    return os.path.join(root, f)
    return None


# --- the resolve, for a sky pixel --------------------------------------------------------------------------------------
def present(hdr, overlay=None, bloom=0.06, thresh=1.0, knee=0.5, gamma=2.2):
    """CX's sky-pixel resolve: own value + bloom bleed + the native stage's overlay, encoded, no exposure/tonemap
    (cx_resolve_f's uSkyRaw arm). The bloom is the usual soft-knee bright pass over a Gaussian pyramid, close
    enough to judge a glow by."""
    c = np.nan_to_num(hdr[..., :3].astype(np.float32))
    br = c.max(axis=2, keepdims=True)
    soft = np.clip(br - thresh + knee, 0, 2 * knee) ** 2 / (4 * knee)
    src = c * (np.maximum(soft, br - thresh) / np.maximum(br, 1e-6))
    h, w = c.shape[:2]
    acc = np.zeros_like(c)
    lvl = src
    for k in range(6):
        lh, lw = lvl.shape[:2]
        if lh < 8 or lw < 8:
            break
        lvl = np.stack([np.asarray(Image.fromarray(lvl[..., i], "F").resize((lw // 2, lh // 2), Image.BILINEAR))
                        for i in range(3)], axis=2)
        up = np.stack([np.asarray(Image.fromarray(lvl[..., i], "F").resize((w, h), Image.BICUBIC)) for i in range(3)], axis=2)
        acc += up
    out = c + acc / 6.0 * bloom * 6.0
    if overlay is not None:
        out += np.maximum(overlay, 0)
    out = np.clip(out, 0, 1) ** (1.0 / gamma)
    return (out * 255 + 0.5).astype(np.uint8)


def read_color(gl, color, size):
    """The scene colour, linear, top row first."""
    buf = (C.c_float * (size[0] * size[1] * 4))()
    gl.GetTextureImage(color, 0, 0x1908, 0x1406, C.sizeof(buf), buf)   # not-an-offset: GL_RGBA, GL_FLOAT
    return np.frombuffer(buf, dtype=np.float32).reshape(size[1], size[0], 4)[::-1]


def relief(img):
    """How much fine detail a picture (display bytes) holds: the mean step between neighbouring pixels."""
    g = img.astype(np.float32).mean(axis=2)
    return float(np.abs(np.diff(g, axis=0)).mean() + np.abs(np.diff(g, axis=1)).mean())


def motion(gl, sky, name, s, size, fbo, color, vao, count, model, frames, last, out):
    """--motion: the scene's last frames as they are drawn while its camera turns (spin=, orbit=) and its clock runs
    (dt=), each saved, and measured against the same view held still until it has settled: how far off it is (rms, of
    255), how much of the settled view's fine detail it shows, and how much two frames in a row differ beyond that."""
    seen = []
    sky.fresh = True
    render(gl, sky, s, size, fbo, color, vao, count, model, frames, seen=seen)
    seen = [present(f) for f in seen[-last:]]
    for i, f in enumerate(seen):
        Image.fromarray(f).save(os.path.join(out, f"{re.sub(r'\W+', '_', name)}_m{i:02d}.png"))
    still = []
    for i in range(last):
        at = dict(s, yaw=s["yaw"] - s["spin"] * (last - 1 - i), t=s["t"] - s["dt"] * (last - 1 - i), spin=0.0, dt=0.0)
        sky.fresh = True
        still.append(present(render(gl, sky, at, size, fbo, color, vao, count, model, 96)))
    Image.fromarray(still[-1]).save(os.path.join(out, f"{re.sub(r'\W+', '_', name)}_still.png"))
    sky.fresh = True
    off = [a.astype(np.float32) - b.astype(np.float32) for a, b in zip(seen, still)]
    rms = lambda d: float(np.sqrt((d ** 2).mean()))
    print(f"MOTION {name:18s} off the settled view {np.mean([rms(d) for d in off]):.2f}  "
          f"detail kept {np.mean([relief(a) / relief(b) for a, b in zip(seen, still)]):.3f}  "
          f"flicker {np.mean([rms(b - a) for a, b in zip(off, off[1:])]) if last > 1 else 0.0:.2f}")


def render(gl, sky, s, size, fbo, color, vao, count, model, frames, ms_out=None, seen=None):
    end = s

    def camera(k):
        s = dict(end, yaw=end["yaw"] - end["spin"] * (frames - 1 - k), t=end["t"] - end["dt"] * (frames - 1 - k))
        if s["aim"] == "moon" and sky.block is not None:
            fwd = engine_moon_dir(s)
        else:
            fwd = body_dir(s, s["aim"]) if s["aim"] in ("sun", "moon") else look(s["yaw"], s["pitch"])
        y = math.radians(s["yaw"])
        eye = np.array([500.0 - s["orbit"] * math.sin(y), 500.0 - s["orbit"] * math.cos(y), s["eyez"]])
        return (s, eye, *view_proj(eye, fwd, s["fov"], size[0] / size[1]))

    s, eye, proj, vp = camera(0)
    if not sky.images and sky.images_decl:
        sky.make_images()
    if not sky.once_done:
        once = []
        sky.run("once", s, eye, vp, proj, once)
        gl.Finish()
        for ref, tq in once:
            v = C.c_uint64(0)
            gl.GetQueryObjectui64v(tq, 0x8866, C.byref(v))   # not-an-offset: GL_QUERY_RESULT
            print(f"once: {ref} {v.value / 1e6:.1f} ms")
        sky.once_done = True
    q = sky.gl.gen(gl.GenQueries)
    timings = []
    for k in range(frames):
        s, eye, proj, vp = camera(k)
        sky.swap_history()
        sky.run("frame", s, eye, vp, proj, timings if k == frames - 1 else None)
        if k == frames - 1:
            gl.BeginQuery(0x88BF, q)   # not-an-offset: GL_TIME_ELAPSED
        sky.prev_vp = vp
        sky.fresh = False
        gl.BindFramebuffer(0x8D40, fbo)   # not-an-offset: GL_FRAMEBUFFER
        gl.Viewport(0, 0, *size)
        gl.ClearColor(0.035, 0.04, 0.03, 1.0)   # where the world would be
        gl.ClearDepth(1.0)
        gl.Clear(0x4100)   # not-an-offset: GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT
        occ = s["occlude"]
        if occ:
            gl.Enable(0x0C11)   # not-an-offset: GL_SCISSOR_TEST
            gl.ClearDepth(0.5)
            for r in range(0, len(occ) - 3, 4):
                x0, y0, x1, y1 = occ[r:r + 4]
                gl.Scissor(int(x0 * size[0]), int((1 - y1) * size[1]), int((x1 - x0) * size[0]), int((y1 - y0) * size[1]))
                gl.Clear(0x0100)   # not-an-offset: GL_DEPTH_BUFFER_BIT
            gl.Disable(0x0C11)   # not-an-offset: GL_SCISSOR_TEST
        # the extender's dome state: at the far plane, after the opaque set, tested LEQUAL and writing no depth
        gl.Enable(0x0B71); gl.DepthFunc(0x0203); gl.DepthMask(0)   # not-an-offset: GL_DEPTH_TEST, GL_LEQUAL
        gl.DepthRange(1.0, 1.0); gl.Enable(0x864F)   # not-an-offset: GL_DEPTH_CLAMP
        gl.UseProgram(sky.prog)
        sky.uniforms(sky.prog, s, eye, vp, np.linalg.inv(vp), proj, s["main"] == 1)
        gl.UniformMatrix4fv(gl.loc(sky.prog, "uModel"), 1, 0, mat(model))
        gl.BindTextureUnit(0, sky.assets[0]); gl.BindTextureUnit(1, sky.assets[1])
        sky.bind(sky.prog)
        gl.BindVertexArray(vao)
        gl.DrawArrays(0x0004, 0, count)   # not-an-offset: GL_TRIANGLES
        gl.DepthRange(0.0, 1.0); gl.Disable(0x864F); gl.Disable(0x0B71)   # not-an-offset: GL_DEPTH_CLAMP, GL_DEPTH_TEST
        if seen is not None:
            seen.append(read_color(gl, color, size).copy())
        # one cxFrame for a frame's passes and its dome, as in the extender
        sky.frame += 1
        if k == frames - 1:
            gl.EndQuery(0x88BF)   # not-an-offset: GL_TIME_ELAPSED
    gl.Finish()
    ns = C.c_uint64(0)
    gl.GetQueryObjectui64v(q, 0x8866, C.byref(ns))   # not-an-offset: GL_QUERY_RESULT
    if ms_out is not None:
        ms_out.append(ns.value / 1e6)
        for ref, tq in timings:
            v = C.c_uint64(0)
            gl.GetQueryObjectui64v(tq, 0x8866, C.byref(v))   # not-an-offset: GL_QUERY_RESULT
            ms_out.append((ref, v.value / 1e6))
    img = read_color(gl, color, size)
    sky.last_overlay = None
    if sky.overlay:
        im = sky.images[sky.overlay]
        w, h = im["dims"][:2]
        lb = (C.c_float * (w * h * 4))()
        gl.GetTextureImage(im["tex"][0], 0, 0x1908, 0x1406, C.sizeof(lb), lb)   # not-an-offset: GL_RGBA, GL_FLOAT
        arr = np.frombuffer(lb, dtype=np.float32).reshape(h, w, 4)[::-1, :, :3]
        sky.last_overlay = np.stack([np.asarray(Image.fromarray(np.ascontiguousarray(arr[..., i]), "F")
                                             .resize(tuple(size), Image.BILINEAR)) for i in range(3)], axis=2)
    return img


# --- the sky engine's block (--engine) ---------------------------------------------------------------------------------
def engine_owned(resref):
    """VanillaShader.Owned: the engine's dome and every cx_se_ library resolve embedded when no content file has them."""
    r = resref.lower()
    return r == "cx_skyengine" or r.startswith("cx_se_")


class EngineBlock:
    """The CxSky block as the engine packs it: schema defaults, a profile over them, the state from the scene."""
    def __init__(self, profile, look_id="", looks_file=""):
        spec = importlib.util.spec_from_file_location("sky_gen", os.path.join(ROOT, "tools", "sky", "gen.py"))
        gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gen)
        rows = gen.read_schema(gen.SCHEMA)
        self.vals = np.zeros(gen.pack(rows) * 4, dtype=np.float32)
        self.at = {}
        for r in rows:
            self.vals[r["offset"]:r["offset"] + r["width"]] = r["defaults"]
            self.at[r["name"]] = r
        if look_id:
            path = looks_file or gen.LOOKS
            with open(path, "rb") as f:
                got = gen.read_looks(f.read(), rows, "content" if looks_file else "cx")
            for refusal in got["refusals"]:
                print(f"--looks: {refusal[3]}", file=sys.stderr)
            looks = {lk["id"]: lk for lk in got["looks"]}
            look = looks.get(look_id.lower())
            if look is None:
                sys.exit(f"--look: unknown look '{look_id}'; the looks are {', '.join(looks)}")
            for r, v in look["cells"]:
                self.vals[r["offset"]:r["offset"] + len(v)] = v
        for name, v in (profile or {}).items():
            r = self.at.get(name.upper())
            if r is None or r["group"] == "state":
                sys.exit(f"--profile: {name} is not a profile field (tools/sky/schema.tsv)")
            v = v if isinstance(v, list) else [v]
            if len(v) != r["width"] and not (r["array"] and 0 < len(v) <= r["width"]):
                sys.exit(f"--profile: {name} takes {r['width']} number(s)")
            self.vals[r["offset"]:r["offset"] + len(v)] = v

    def set(self, out, name, *v):
        r = self.at[name]
        out[r["offset"]:r["offset"] + len(v)] = v

    def scene(self, s):
        out = self.vals.copy()
        self.set(out, "SKY_SUN_DIR", *body_dir(s, "sun"))
        moon = engine_moon_dir(s)
        phase = s["phase"] % 1.0 if s["moon"] else -1.0
        self.set(out, "SKY_MOON_DIR", *moon)
        self.set(out, "SKY_MOON_PHASE", phase)
        self.set(out, "SKY_MOON_LIT", *lit_by_phase(moon, phase))
        self.set(out, "SKY_TEARS", 1.0 if s["tears"] else 0.0, s["tearseed"])
        self.set(out, "SKY_COVER", min(max(s["cover"], 0.0), 1.0))
        self.set(out, "SKY_STORM", min(max(s["storm"], 0.0), 1.0))
        tint = s["tint"] if any(s["tint"]) else (1.0, 1.0, 1.0)
        self.set(out, "SKY_CLOUD_TINT", *tint)
        self.set(out, "SKY_PRECIP", *s["precip"])
        self.set(out, "SKY_FLASH_POWER", s["flash"])
        self.set(out, "SKY_FLASH_AZIMUTH", s["flashaz"])
        if s["strike"]:
            self.set(out, "SKY_STRIKE", *(list(s["strike"]) + [0.0, 1.5, 0.0, 3.0][len(s["strike"]):4]))
        lc = self.at["LIGHTNING_COL"]["offset"]
        self.set(out, "SKY_STRIKE_COL", *[max(float(c), 0.0) ** 2.2 for c in out[lc:lc + 3]], s["strikeseed"])
        if s["comet"] >= 0.0:
            self.set(out, "SKY_COMET", 1.0, min(s["comet"], 1.0), s["cometseed"], 1.0)
        self.set(out, "SKY_TIME", s["t"] % 86400.0)
        self.set(out, "SKY_LENS", 1.0 if s["flare"] else 0.0)
        # as photo mode's animation reports a sped-up clock (rust/cx_core/src/alloy/sky/photo/animate.rs, lapse)
        lapse = s["dt"] if s["dt"] > 0.02 else 0.0
        self.set(out, "SKY_LAPSE", lapse, min(lapse / 1.5, 1.0))
        self.set(out, "SKY_CLOUD_QUALITY", s["clouds"])
        return out


def label(img, text):
    from PIL import ImageDraw
    im = Image.fromarray(img)
    d = ImageDraw.Draw(im)
    d.rectangle([0, 0, 8 + 6 * len(text), 14], fill=(0, 0, 0))
    d.text((4, 2), text, fill=(255, 255, 255))
    return np.asarray(im)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--stage", default="fst_sky", help="the material's customShaderFS (default: the reference content's)")
    ap.add_argument("--mtr", default="ccs_01b", help="the sky material whose .mdl and textures to draw (default: likewise)")
    ap.add_argument("--content", default=paths.get("CONTENT_SHADERS") or "")
    ap.add_argument("--assets", default="", help="where the .mdl/.mtr/.dds live (default: <content>/../skyboxes)")
    ap.add_argument("--scene", default="", help="space-separated key=value overrides of " + ", ".join(DEFAULTS))
    ap.add_argument("--sheet", help="a file of scenes, one per line ('label: key=value ...', or "
                    "'key=value ...' alone, labelled by itself)")
    ap.add_argument("--compare", action="store_true", help="the stage itself beside its native cx_ stage")
    ap.add_argument("--vanilla", action="store_true", help="render the stage itself, not its native stage")
    ap.add_argument("--engine", action="store_true", help="render CX's sky engine (cx_skyengine) with its CxSky block")
    ap.add_argument("--profile", default="", help="with --engine: a JSON object of profile fields, as a "
                    "sky.profile.<id> line carries it, or @file holding one")
    ap.add_argument("--look", default="", help="with --engine: a look's id (tools/sky/cx_skylooks.2da, or --looks), "
                    "drawn as sky.look=<id> draws it; --profile's fields go over it")
    ap.add_argument("--looks", default="", help="with --look: a cx_skylooks.2da to read the look from instead of CX's "
                    "own, as a module's file replaces CX's in the client")
    ap.add_argument("--size", default="960x540")
    ap.add_argument("--frames", type=int, default=24, help="frames of temporal accumulation per scene")
    ap.add_argument("--bench", type=int, default=0, help="time this many frames per scene and report medians")
    ap.add_argument("--coverage", metavar="IMAGE", help="measure the share of the sky overhead (20..90 degrees) a "
                    "cloud panorama IMAGE (u azimuth, v = sqrt of elevation from -6 degrees) holds as cloud, per cover")
    ap.add_argument("--motion", type=int, default=0, metavar="N", help="save each sheet line's last N frames as they "
                    "are drawn in motion (spin=, orbit=, dt=) and measure them against the same views held still")
    ap.add_argument("--raw", action="store_true", help="also save each frame's linear HDR as .npy")
    ap.add_argument("--nolabel", action="store_true", help="leave the scene/stage/time label off the PNGs")
    ap.add_argument("--uniforms", metavar="SNAP", help="replay a /alloy snap's uniforms: the set's path prefix, "
                    "e.g. <user dir>/logs/cx_snap/190545 (pair it with that view's --size)")
    ap.add_argument("--dump", action="append", default=[], help="also save this declared image (npy + png slices)")
    ap.add_argument("-o", "--out", default="sky.png")
    a = ap.parse_args()
    size = tuple(int(x) for x in a.size.split("x"))
    cs = load_check_shaders(a.content)
    fn, why = gl_context()
    if fn is None:
        sys.exit(f"no GL context to draw with: {why}")
    gl = GL(fn)
    assets_dir = a.assets or os.path.join(os.path.dirname(a.content.rstrip("/")), "skyboxes")
    mtr = read_mtr(os.path.join(assets_dir, a.mtr + ".mtr"))
    pos, uv = load_mdl(os.path.join(assets_dir, a.mtr + ".mdl"))
    roots = [assets_dir]
    tex = [load_texture(gl, find_asset(mtr.get(k, "ds_alpha0"), roots)) for k in ("texture0", "texture1")]
    data = np.hstack([pos, uv]).astype(np.float32)
    vbo = gl.gen(gl.CreateBuffers)
    gl.NamedBufferData(vbo, data.nbytes, data.ctypes.data, 0x88E4)   # not-an-offset: GL_STATIC_DRAW
    vao = gl.gen(gl.CreateVertexArrays)
    gl.VertexArrayVertexBuffer(vao, 0, vbo, 0, 20)
    for at, n, off in ((0, 3, 0), (1, 2, 12)):
        gl.EnableVertexArrayAttrib(vao, at)
        gl.VertexArrayAttribFormat(vao, at, n, 0x1406, 0, off)   # not-an-offset: GL_FLOAT
        gl.VertexArrayAttribBinding(vao, at, 0)
    color = gl.gen(gl.CreateTextures, TEX2D)
    gl.TextureStorage2D(color, 1, 0x881A, *size)   # not-an-offset: GL_RGBA16F
    fbo = gl.gen(gl.CreateFramebuffers)
    gl.NamedFramebufferTexture(fbo, 0x8CE0, color, 0)   # not-an-offset: GL_COLOR_ATTACHMENT0
    depth = gl.gen(gl.CreateTextures, TEX2D)
    gl.TextureStorage2D(depth, 1, 0x8CAC, *size)   # not-an-offset: GL_DEPTH_COMPONENT32F
    gl.NamedFramebufferTexture(fbo, 0x8D00, depth, 0)   # not-an-offset: GL_DEPTH_ATTACHMENT
    focus = np.array([500.0, 500.0, 0.0])
    model = np.identity(4); model[:3, 3] = focus
    if a.look and not a.engine:
        sys.exit("--look is a look of the sky engine: it needs --engine")
    if a.looks and not a.look:
        sys.exit("--looks is the file --look reads its look from: it needs --look")
    if a.engine:
        if a.compare or a.vanilla:
            sys.exit("--engine draws the engine's own stage: it has no content stage to compare or draw vanilla")
        a.stage = "skyengine"
    native = "cx_" + a.stage
    variants = [(a.stage, False), (native, True)] if a.compare else [((a.stage, False) if a.vanilla else (native, True))]
    skies = [Sky(gl, cs, a.content, st, tw, size, tex) for st, tw in variants]
    if a.engine:
        text = open(a.profile[1:]).read() if a.profile.startswith("@") else (a.profile or "{}")
        profile = json.loads(text)
        if not isinstance(profile, dict):
            sys.exit("--profile: not a JSON object")
        for sky in skies:
            sky.block = EngineBlock(profile, a.look, a.looks)
    for sky in skies if a.uniforms else ():
        sky.load_game(a.uniforms)
    scenes = []
    if a.sheet:
        for line in open(a.sheet):
            line = line.split("#")[0].strip()
            if line:
                # 'label: scene', or a bare scene that labels itself: a line with no colon read as a label alone
                # would draw the defaults (noon, no cloud) whatever its keys said
                name, colon, rest = line.partition(":")
                if not colon:
                    name, rest = line, line
                scenes.append((name.strip(), parse_scene(a.scene + " " + rest)))
    else:
        scenes.append(("scene", parse_scene(a.scene)))
    if a.coverage:
        sky = skies[-1]
        # the share at the scene's clock, and the mean and range over twelve skies an hour's drift apart: one sky is a
        # few clouds' worth of the map, and may hold more or less than the forecast's share of them
        for cover in (0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0):
            shares = []
            for hours in range(12):
                s = parse_scene(a.scene + f" cover={cover}")
                s["t"] = (s["t"] + hours * 3600.0) % 86400.0
                sky.fresh = True
                render(gl, sky, s, size, fbo, color, vao, len(pos), model, 1)
                im = sky.images[a.coverage]
                w, h = im["dims"][:2]
                buf = (C.c_float * (w * h * 4))()
                gl.GetTextureImage(im["tex"][0], 0, 0x1908, 0x1406, C.sizeof(buf), buf)   # not-an-offset: GL_RGBA, GL_FLOAT
                T = np.frombuffer(buf, dtype=np.float32).reshape(h, w, 4)[..., 3]
                v = (np.arange(h) + 0.5) / h
                low = -0.105
                el = low + v * v * (math.pi / 2 - low)
                wgt = np.cos(el) * 2.0 * v * (math.pi / 2 - low)
                sel = el > math.radians(20.0)
                cloud = (T < 0.5).astype(np.float64)
                shares.append(float((cloud[sel] * wgt[sel, None]).sum() / (wgt[sel].sum() * w)))
            print(f"cover {cover:.1f}: cloud share overhead {shares[0]:.3f}  mean {np.mean(shares):.3f}  "
                  f"range {min(shares):.3f}..{max(shares):.3f}")
        return
    tiles = []
    if a.sheet:
        os.makedirs(a.out, exist_ok=True)
    for name, s in scenes:
        row = []
        if a.motion:
            if not a.sheet:
                sys.exit("--motion saves a set of frames: it needs --sheet and a folder for -o")
            for sky in skies:
                motion(gl, sky, name, s, size, fbo, color, vao, len(pos), model, a.frames, a.motion, a.out)
            continue
        for sky in skies:
            ms = []
            sky.fresh = True
            img = render(gl, sky, s, size, fbo, color, vao, len(pos), model, a.frames if sky.native else 1, ms)
            if a.bench:
                runs = []
                for _ in range(a.bench):
                    m2 = []
                    render(gl, sky, s, size, fbo, color, vao, len(pos), model, 1, m2)
                    runs.append(m2)
                # the median, and the tenth percentile in brackets: a pass that outlasts the driver's time slice is
                # charged for whatever else draws on this GPU, so the low end is what the pass itself takes
                med = lambda xs: (float(np.median(xs)), float(np.percentile(xs, 10)))
                parts = [("dome", med([r[0] for r in runs]))] + [
                    (ref, med([r[1 + j][1] for r in runs])) for j, (ref, _) in enumerate(runs[0][1:])]
                print(f"BENCH {name:18s} {sky.stage:11s} total {sum(t for _, (t, _) in parts):.3f} "
                      f"({sum(t for _, (_, t) in parts):.3f}) ms  "
                      + "  ".join(f"{r.replace('sowsky_', '')} {t:.3f} ({lo:.3f})" for r, (t, lo) in parts))
            if a.raw:
                np.save(os.path.join(a.out if a.sheet else os.path.dirname(a.out) or ".",
                                     re.sub(r"\W+", "_", name) + "_" + sky.stage + "_hdr.npy"), img)
            passes = ms[1:]
            total = ms[0] + sum(t for _, t in passes)
            shown = present(img, sky.last_overlay)
            png = shown if a.nolabel else label(shown, f"{name} [{sky.stage}] {total:.2f} ms")
            row.append(png)
            detail = "  ".join(f"{r.replace('sowsky_', '')} {t:.2f}" for r, t in passes)
            print(f"{name:20s} {sky.stage:11s} total {total:.2f} ms (dome {ms[0]:.2f}; {detail})  max {np.nanmax(img[..., :3]):.2f}")
            for dname in a.dump:
                im = sky.images.get(dname)
                if im is None:
                    continue
                d3 = im["dims"] + [1] if len(im["dims"]) == 2 else im["dims"]
                n = d3[0] * d3[1] * d3[2] * 4
                buf = (C.c_float * n)()
                gl.GetTextureImage(im["tex"][0], 0, 0x1908, 0x1406, C.sizeof(buf), buf)   # not-an-offset: GL_RGBA, GL_FLOAT
                arr = np.frombuffer(buf, dtype=np.float32).reshape(d3[2], d3[1], d3[0], 4)
                base = os.path.join(a.out if a.sheet else os.path.dirname(a.out) or ".", re.sub(r"\W+", "_", name) + "_" + dname)
                np.save(base + ".npy", arr)
                sl = arr[0][::-1]
                rgb = sl[..., :3] / max(float(np.percentile(sl[..., :3], 99.5)), 1e-6)
                Image.fromarray((np.clip(rgb, 0, 1) * 255).astype(np.uint8)).save(base + "_rgb.png")
                Image.fromarray((np.clip(sl[..., 3], 0, 1) * 255).astype(np.uint8)).save(base + "_a.png")
        tiles.append(np.hstack(row))
        if a.sheet:
            os.makedirs(a.out, exist_ok=True)
            Image.fromarray(tiles[-1]).save(os.path.join(a.out, re.sub(r"\W+", "_", name) + ".png"))
    if a.motion:
        return
    if a.sheet:
        Image.fromarray(np.vstack(tiles)).save(os.path.join(a.out, "sheet.png"))
    else:
        Image.fromarray(tiles[0]).save(a.out)


if __name__ == "__main__":
    main()
