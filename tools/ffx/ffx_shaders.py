#!/usr/bin/env python3
"""FSR 3.1's, its frame generation's and FidelityFX DoF's Vulkan shader permutation headers, as AMD's FidelityFX_SC writes them for the GLSL path.

    tools/ffx/ffx_shaders.py <glslang> <sdk dir> <out dir>

FidelityFX_SC is a Windows program; this writes the same headers from glslangValidator and a reflection of the
SPIR-V it emits, so both build hosts share one generator. Both fp32 (`-DFFX_HALF=0`) and 16-bit (`-DFFX_HALF=1`)
wave32 sets are compiled for the permutation keys native/ffx/cxfsr.cpp reaches; `_wave64` aliases wave32 and
`_wave64_16bit` aliases `_16bit`.
"""
import hashlib, os, pathlib, struct, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

BASE = ['-V', '--target-env', 'vulkan1.2', '-S', 'comp', '-Os', '-DFFX_GLSL=1', '-DFFX_GPU=1']


class Effect:
    """One SDK component: its options in key-bit order, the ones its context flags fix, and its own compile defines."""

    def __init__(self, folder, options, fixed, defines=()):
        self.folder, self.options, self.fixed, self.defines = folder, options, fixed, list(defines)
        self.keys = [k for k in range(1 << len(options)) if all((k >> options.index(o)) & 1 == v for o, v in fixed.items())]


# FSR: HDR colour, render-size and unjittered motion, inverted depth, as CXFSR_FLAGS fixes them at context creation. Only
# Lanczos and sharpening vary per pass, so 4 of the 64 keys are reachable. The rest index an empty entry: a flag change
# there fails the context's creation, which CX refuses loudly, instead of running a wrong shader.
# DoF: reverse depth, rings merged and a separate output, as CXDOF_FLAGS fixes them: one key of the 8.
# Frame generation: optical flow takes 8-bit colour, and its search with packed dot products goes by the device, so two keys;
# frame interpolation takes render-size and unjittered motion and inverted depth, as CXFG_FLAGS fixes them: one key.
EFFECTS = [
    Effect('fsr3upscaler',
           ['FFX_FSR3UPSCALER_OPTION_REPROJECT_USE_LANCZOS_TYPE', 'FFX_FSR3UPSCALER_OPTION_HDR_COLOR_INPUT',
            'FFX_FSR3UPSCALER_OPTION_LOW_RESOLUTION_MOTION_VECTORS', 'FFX_FSR3UPSCALER_OPTION_JITTERED_MOTION_VECTORS',
            'FFX_FSR3UPSCALER_OPTION_INVERTED_DEPTH', 'FFX_FSR3UPSCALER_OPTION_APPLY_SHARPENING'],
           {'FFX_FSR3UPSCALER_OPTION_HDR_COLOR_INPUT': 1, 'FFX_FSR3UPSCALER_OPTION_LOW_RESOLUTION_MOTION_VECTORS': 1,
            'FFX_FSR3UPSCALER_OPTION_JITTERED_MOTION_VECTORS': 0, 'FFX_FSR3UPSCALER_OPTION_INVERTED_DEPTH': 1},
           ['-DFFX_FSR3UPSCALER_OPTION_UPSAMPLE_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FSR3UPSCALER_OPTION_ACCUMULATE_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FSR3UPSCALER_OPTION_REPROJECT_SAMPLERS_USE_DATA_HALF=1',
            '-DFFX_FSR3UPSCALER_OPTION_POSTPROCESSLOCKSTATUS_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FSR3UPSCALER_OPTION_UPSAMPLE_USE_LANCZOS_TYPE=2']),
    Effect('dof',
           ['FFX_DOF_OPTION_MAX_RING_MERGE_LOG', 'FFX_DOF_OPTION_COMBINE_IN_PLACE', 'FFX_DOF_OPTION_REVERSE_DEPTH'],
           {'FFX_DOF_OPTION_MAX_RING_MERGE_LOG': 1, 'FFX_DOF_OPTION_COMBINE_IN_PLACE': 0, 'FFX_DOF_OPTION_REVERSE_DEPTH': 1}),
    Effect('opticalflow', ['FFX_OPTICALFLOW_OPTION_HDR_COLOR_INPUT', 'FFX_OPTICALFLOW_OPTION_PACKED_DOT_PRODUCT'],
           {'FFX_OPTICALFLOW_OPTION_HDR_COLOR_INPUT': 0}),
    Effect('frameinterpolation',
           ['FFX_FRAMEINTERPOLATION_OPTION_LOW_RES_MOTION_VECTORS', 'FFX_FRAMEINTERPOLATION_OPTION_JITTER_MOTION_VECTORS',
            'FFX_FRAMEINTERPOLATION_OPTION_INVERTED_DEPTH'],
           {'FFX_FRAMEINTERPOLATION_OPTION_LOW_RES_MOTION_VECTORS': 1, 'FFX_FRAMEINTERPOLATION_OPTION_JITTER_MOTION_VECTORS': 0,
            'FFX_FRAMEINTERPOLATION_OPTION_INVERTED_DEPTH': 1},
           ['-DFFX_FRAMEINTERPOLATION_OPTION_UPSAMPLE_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FRAMEINTERPOLATION_OPTION_ACCUMULATE_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FRAMEINTERPOLATION_OPTION_REPROJECT_SAMPLERS_USE_DATA_HALF=1',
            '-DFFX_FRAMEINTERPOLATION_OPTION_POSTPROCESSLOCKSTATUS_SAMPLERS_USE_DATA_HALF=0',
            '-DFFX_FRAMEINTERPOLATION_OPTION_UPSAMPLE_USE_LANCZOS_TYPE=2']),
]
KINDS = ['CBV', 'TextureSRV', 'TextureUAV', 'BufferSRV', 'BufferUAV', 'Sampler', 'RTAccelerationStructure']


def reflect(spv):
    """Each descriptor binding as (kind, name, binding, count, set), sorted by set then binding."""
    w = struct.unpack(f'<{len(spv) // 4}I', spv)
    names, deco, types, consts, members_nw, vars_ = {}, {}, {}, {}, {}, []
    i = 5
    while i < len(w):
        op, n = w[i] & 0xffff, w[i] >> 16
        a = w[i + 1:i + n]
        if op == 5:  # OpName
            names[a[0]] = bytes(struct.pack(f'<{n - 2}I', *a[1:])).split(b'\0')[0].decode()
        elif op == 71:  # OpDecorate
            deco.setdefault(a[0], {})[a[1]] = a[2] if len(a) > 2 else True
        elif op == 72 and a[2] == 24:  # OpMemberDecorate NonWritable
            members_nw.setdefault(a[0], set()).add(a[1])
        elif op in (25, 26, 27, 28, 29, 30, 32):  # image, sampler, sampled image, array, runtime array, struct, pointer
            types[a[0]] = (op, a[1:])
        elif op == 43:  # OpConstant
            consts[a[1]] = a[2]
        elif op == 59:  # OpVariable
            vars_.append((a[1], a[0], a[2]))
        i += n
    out = []
    for vid, ptr, storage in vars_:
        if 33 not in deco.get(vid, {}):
            continue
        t = types[ptr][1][1]
        count = 1
        while types[t][0] in (28, 29):
            count = consts[types[t][1][1]] if types[t][0] == 28 else 0
            t = types[t][1][0]
        op, rest = types[t]
        if op == 25:
            kind = 'TextureUAV' if rest[5] == 2 else 'TextureSRV'
        elif op == 26:
            kind = 'Sampler'
        elif op == 30 and storage == 2 and 2 in deco.get(t, {}):  # Uniform + Block
            kind = 'CBV'
        elif op == 30 and (storage == 12 or 3 in deco.get(t, {})):  # StorageBuffer, or Uniform + BufferBlock
            kind = 'BufferUAV' if len(members_nw.get(t, ())) < len(rest) else 'BufferSRV'
        else:
            sys.exit(f'!! unsupported descriptor type (op {op}) for {names.get(vid)}')
        out.append((kind, names.get(vid) or names.get(t, ''), deco[vid][33], count, deco[vid].get(34, 0)))
    return sorted(out, key=lambda r: (r[4], r[2]))


def compile_pass(glslang, sdk, effect, src, out, key, half):
    gpu = sdk / 'include/FidelityFX/gpu'
    suffix = '_16bit' if half else ''
    tmp = out / f'{src.stem}{suffix}_{key}.spv'
    defs = [f'-DFFX_HALF={1 if half else 0}'] + [f'-D{o}={(key >> b) & 1}' for b, o in enumerate(effect.options)]
    r = subprocess.run([glslang, *BASE, *effect.defines, *defs, f'-I{gpu}', f'-I{gpu / effect.folder}', '-o', str(tmp), str(src)],
                       capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f'!! {src.name}{suffix} permutation {key}:\n{r.stdout}{r.stderr}')
    spv = tmp.read_bytes()
    tmp.unlink()
    return spv


def write_pass(name, wave64_name, effect, perms, out):
    unique, index = {}, [0] * (1 << len(effect.options))
    for key, spv in perms.items():
        digest = hashlib.md5(spv).hexdigest()
        unique.setdefault(digest, spv)
        index[key] = list(unique).index(digest) + 1
    for digest, spv in unique.items():
        pn = f'{name}_{digest}'
        lines = [f'// {pn}.h, generated by tools/ffx/ffx_shaders.py.\n#pragma once\n']
        for kind in KINDS:
            rows = [r for r in reflect(spv) if r[0] == kind]
            if rows:
                lines.append(f'static const char* g_{pn}_{kind}ResourceNames[] = {{ ' + ', '.join(f'"{r[1]}"' for r in rows) + ' };')
                for field, col in (('Bindings', 2), ('Counts', 3), ('Sets', 4)):
                    lines.append(f'static const uint32_t g_{pn}_{kind}Resource{field}[] = {{ ' + ', '.join(str(r[col]) for r in rows) + ' };')
        lines.append(f'\nstatic const uint32_t g_{pn}_size = {len(spv)};\n')
        body = ','.join(f'0x{b:02x}' for b in spv)
        lines.append(f'static const unsigned char g_{pn}_data[] = {{\n{body}\n}};\n')
        (out / f'{pn}.h').write_text('\n'.join(lines))
    hdr = ['#pragma once'] + [f'#include "{name}_{d}.h"' for d in unique] + ['', f'typedef union {name}_PermutationKey {{', '    struct {']
    hdr += [f'        uint32_t {o} : 1;' for o in effect.options] + ['    };', '    uint32_t index;', f'}} {name}_PermutationKey;', '']
    hdr += [f'typedef struct {name}_PermutationInfo {{', '    const uint32_t       blobSize;', '    const unsigned char* blobData;', '']
    for field, cap in (('constantBuffer', 'ConstantBuffers'), ('srvTexture', 'SRVTextures'), ('uavTexture', 'UAVTextures'),
                       ('srvBuffer', 'SRVBuffers'), ('uavBuffer', 'UAVBuffers'), ('sampler', 'Samplers'),
                       ('rtAccelerationStructure', 'RTAccelerationStructures')):
        hdr += [f'    const uint32_t  num{cap};', f'    const char**    {field}Names;', f'    const uint32_t* {field}Bindings;',
                f'    const uint32_t* {field}Counts;', f'    const uint32_t* {field}Spaces;', '']
    hdr += [f'}} {name}_PermutationInfo;', '', f'static const uint32_t g_{name}_IndirectionTable[] = {{']
    hdr += [f'    {i},' for i in index] + ['};', '', f'static const {name}_PermutationInfo g_{name}_PermutationInfo[] = {{']
    hdr.append('    { 0, 0, ' + ', '.join(['0, 0, 0, 0, 0'] * len(KINDS)) + ' },')
    for digest, spv in unique.items():
        pn = f'{name}_{digest}'
        refl = reflect(spv)
        cells = []
        for kind in KINDS:
            n = sum(1 for r in refl if r[0] == kind)
            cells.append('0, 0, 0, 0, 0' if n == 0 else
                         f'{n}, g_{pn}_{kind}ResourceNames, g_{pn}_{kind}ResourceBindings, g_{pn}_{kind}ResourceCounts, g_{pn}_{kind}ResourceSets')
        hdr.append(f'    {{ g_{pn}_size, g_{pn}_data, ' + ', '.join(cells) + ' },')
    hdr += ['};', '']
    (out / f'{name}_permutations.h').write_text('\n'.join(hdr))
    (out / f'{wave64_name}_permutations.h').write_text(
        f'#include "{name}_permutations.h"\n'
        f'#define g_{wave64_name}_IndirectionTable g_{name}_IndirectionTable\n'
        f'#define g_{wave64_name}_PermutationInfo g_{name}_PermutationInfo\n')


def main():
    glslang, sdk, out = sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for effect in EFFECTS:
            srcs = sorted((sdk / f'src/backends/vk/shaders/{effect.folder}').glob('*.glsl'))
            jobs = {(s, half): {k: pool.submit(compile_pass, glslang, sdk, effect, s, out, k, half) for k in effect.keys}
                    for s in srcs for half in (False, True)}
            for (s, half), fs in jobs.items():
                name = f'{s.stem}_16bit' if half else s.stem
                wave64 = f'{s.stem}_wave64_16bit' if half else f'{s.stem}_wave64'
                write_pass(name, wave64, effect, {k: f.result() for k, f in fs.items()}, out)


if __name__ == '__main__':
    main()
