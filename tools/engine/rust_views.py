#!/usr/bin/env python3
"""Emit rust/cx_host/src/engine/engine_gen.rs from EngineLayout*.cs, SymbolMap.cs, and Builds/*.tsv.

Single-source codegen invoked by tools/engine/views.py so the Rust host foundation stays
in lockstep with C# layout offsets, Windows symbol policies, embedded build TSVs, and [Fn]
typed signatures across Linux SysV and Windows Win64 ABIs.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
DECL = re.compile(
    r'public static readonly int (\w+) =\s*Field(?:<([^>]+)>)?\(\s*"([^"]+)",\s*"([^"]+)"([^;]*)\);'
)
FN = re.compile(r'\[Fn\("([^"]*)"\)\]\s*public const string (\w+)')
SIG = re.compile(r'^\s*(\w[\w.]*\**)\s*\((.*)\)\s*$')
VIEW = 'CX.Engine.'
VALUES = {'Quat', 'Vec3', 'NkColor', 'ExoArrayRec'}
TRANSIENT = {
    'Part', 'PartTriMesh', 'Gob', 'Material', 'SharedMaterial', 'VertexPrimitive',
    'MdlNode', 'MdlNodeTriMesh', 'MdlNodeSkin', 'MdlNodeDanglyMesh', 'Model',
    'PartDanglyMesh', 'VertexPrimitiveDangly', 'PartTrigger', 'VertexDataObject',
    'CAurTexture', 'PartEmitter', 'Particle', 'CNWCVisualEffectOnObject',
    'CExoLinkedListNode',
}

KW_NON_RAW = {'self', 'Self', 'super', 'crate'}
KW_RAW = {
    'as', 'async', 'await', 'break', 'const', 'continue', 'dyn', 'else', 'enum',
    'extern', 'false', 'fn', 'for', 'gen', 'if', 'impl', 'in', 'let', 'loop',
    'match', 'mod', 'move', 'mut', 'pub', 'ref', 'return', 'static', 'struct',
    'trait', 'true', 'type', 'unsafe', 'use', 'where', 'while', 'abstract',
    'become', 'box', 'do', 'final', 'macro', 'override', 'priv', 'try', 'typeof',
    'unsized', 'virtual', 'yield',
}

PRIM_MAP = {
    'void': '()',
    'bool': 'bool',
    'byte': 'u8',
    'sbyte': 'i8',
    'short': 'i16',
    'ushort': 'u16',
    'int': 'i32',
    'uint': 'u32',
    'long': 'i64',
    'ulong': 'u64',
    'float': 'f32',
    'double': 'f64',
    'nint': 'isize',
    'nuint': 'usize',
    'IntPtr': 'isize',
}

VALUE_MAP = {
    'Vec3': 'crate::engine::abi::Vec3',
    'System.Numerics.Vector3': 'crate::engine::abi::Vec3',
    'Quat': 'crate::engine::abi::Quat',
    'System.Numerics.Matrix4x4': 'crate::engine::abi::Matrix4x4',
    'NkColor': 'crate::engine::abi::NkColor',
    'NkRect': 'crate::engine::abi::NkRect',
    'ExoArrayRec': 'crate::engine::abi::ExoArrayRec',
    'VectorArg': 'crate::engine::abi::VectorArg',
    'ResRef': 'crate::engine::abi::ResRef',
    'ResRefArg': 'crate::engine::abi::ResRefArg',
}

PTR_MAP = {
    'void*': '*mut core::ffi::c_void',
    'IntPtr*': '*mut isize',
    'nint*': '*mut isize',
    'byte*': '*mut u8',
    'byte**': '*mut *mut u8',
    'int*': '*mut i32',
    'uint*': '*mut u32',
    'ushort*': '*mut u16',
    'float*': '*mut f32',
    'Vec3*': '*mut crate::engine::abi::Vec3',
    'System.Numerics.Vector3*': '*mut crate::engine::abi::Vec3',
    'Quat*': '*mut crate::engine::abi::Quat',
    'ResRef*': '*mut crate::engine::abi::ResRef',
}


def c_ident(s: str) -> str:
    return re.sub(r'\W', '_', s)


def rs_ident(s: str) -> str:
    s = re.sub(r'\W', '_', s)
    if not s or s[0].isdigit():
        s = '_' + s
    if s in KW_NON_RAW:
        return s + '_'
    if s in KW_RAW:
        return 'r#' + s
    return s


def snake_case(s: str) -> str:
    s = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', s)
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', s)
    s = re.sub(r'_+', '_', s).strip('_').lower()
    return s or 'value'


def rs_str(s: str) -> str:
    return (
        '"'
        + s.replace('\\', '\\\\')
        .replace('"', '\\"')
        .replace('\n', '\\n')
        .replace('\r', '\\r')
        .replace('\t', '\\t')
        + '"'
    )


def parse_sig(text: str, where: str):
    m = SIG.match(text)
    if not m:
        sys.exit(f'!! rust_views: {where}: signature "{text}" is not R(T name, ...)')
    params = []
    for p in filter(None, (s.strip() for s in m[2].split(','))):
        t, _, n = p.rpartition(' ')
        if not t or not n:
            sys.exit(f'!! rust_views: {where}: parameter "{p}" needs a type and a name')
        params.append((t.removeprefix(VIEW), n))
    return m[1].removeprefix(VIEW), params


def _extract_cs_string(src: str, i: int):
    """Parse a C# string literal `"..."` starting at index `i`, returning (value, next_index)."""
    assert src[i] == '"'
    i += 1
    out = []
    n = len(src)
    while i < n:
        c = src[i]
        if c == '\\':
            i += 1
            if i >= n:
                break
            esc = src[i]
            out.append({'n': '\n', 'r': '\r', 't': '\t', '\\': '\\', '"': '"'}.get(esc, esc))
            i += 1
        elif c == '"':
            return ''.join(out), i + 1
        else:
            out.append(c)
            i += 1
    sys.exit('!! rust_views: unterminated C# string in _win dictionary')


def parse_symbol_map(sm_text: str):
    const_order = []
    consts = {}
    for stmt in re.findall(r'public const string\s+([^;]*);', sm_text):
        for k, v in re.findall(r'(\w+)\s*=\s*"([^"]+)"', stmt):
            if k not in consts:
                const_order.append(k)
            consts[k] = v

    anchor_m = re.search(r'LinuxAnchored\s*=\s*new\(\)\s*\{([^}]*)\}', sm_text, re.S)
    if not anchor_m:
        sys.exit('!! rust_views: could not find LinuxAnchored in SymbolMap.cs')
    linux_anchored = set(re.findall(r'\b([A-Za-z_]\w*)\b', anchor_m[1]))
    missing_anchors = linux_anchored - set(consts)
    if missing_anchors:
        sys.exit(f'!! rust_views: LinuxAnchored names not in consts: {sorted(missing_anchors)}')

    marker = 'private static readonly Dictionary<string, Win> _win'
    w_start = sm_text.index(marker)
    brace = sm_text.index('{', w_start)
    depth = 0
    i = brace
    n = len(sm_text)
    in_str = False
    while i < n:
        c = sm_text[i]
        if in_str:
            if c == '\\':
                i += 2
                continue
            if c == '"':
                in_str = False
        else:
            if c == '"':
                in_str = True
            elif c == '/' and i + 1 < n and sm_text[i + 1] == '/':
                nl = sm_text.find('\n', i)
                i = n if nl < 0 else nl
                continue
            elif c == '{':
                depth += 1
            elif c == '}':
                depth -= 1
                if depth == 0:
                    w_end = i + 1
                    break
        i += 1
    else:
        sys.exit('!! rust_views: unterminated _win dictionary in SymbolMap.cs')

    block = sm_text[brace:w_end]
    win_map = {}
    entry_re = re.compile(r'\[(\w+)\]\s*=\s*(Nm|At|LinuxOnly|Hole)\(')
    pos = 0
    while True:
        m = entry_re.search(block, pos)
        if not m:
            break
        key, kind = m[1], m[2]
        j = m.end()
        while j < len(block) and block[j].isspace():
            j += 1
        if kind == 'At':
            arg = ''
            if j >= len(block) or block[j] != ')':
                sys.exit(f'!! rust_views: expected ) after At( for {key}')
            pos = j + 1
        else:
            if j >= len(block) or block[j] != '"':
                sys.exit(f'!! rust_views: expected string literal in {kind}(...) for {key}')
            arg, j = _extract_cs_string(block, j)
            while j < len(block) and block[j].isspace():
                j += 1
            if j >= len(block) or block[j] != ')':
                sys.exit(f'!! rust_views: expected ) after {kind} string for {key}')
            pos = j + 1
        win_map[key] = (kind, arg)

    if set(win_map) != set(consts):
        miss = sorted(set(consts) - set(win_map))
        extra = sorted(set(win_map) - set(consts))
        sys.exit(f'!! rust_views: _win mismatch: missing={miss}, extra={extra}')

    fns = [(name, parse_sig(text, name)) for text, name in FN.findall(sm_text)]
    fn_names = {name for name, _ in fns}
    if not fn_names.issubset(set(consts)):
        sys.exit(f'!! rust_views: [Fn] on unknown symbol: {sorted(fn_names - set(consts))}')

    return const_order, consts, win_map, linux_anchored, fns


def generate(root: pathlib.Path = ROOT) -> None:
    layout_files = sorted((root / 'managed/Framework').glob('EngineLayout*.cs'))
    sm_file = root / 'managed/Framework/SymbolMap.cs'
    build_files = sorted((root / 'managed/Framework/Builds').glob('*.tsv'))
    out_path = root / 'rust/cx_host/src/engine/engine_gen.rs'

    rows = DECL.findall(''.join(f.read_text(encoding='utf-8') for f in layout_files))
    const_order, consts, win_map, linux_anchored, fns = parse_symbol_map(
        sm_file.read_text(encoding='utf-8')
    )

    # Discover view classes matching tools/engine/views.py exactly.
    classes = {}
    slots = []
    layouts = []
    for row, typ, cls_raw, field, rest in rows:
        pm = re.search(r'(?:Expect|Probe)\.(Byte01|Bool8|VtblSlot)', rest)
        probe = pm[1] if pm else 'None'
        if probe == 'Byte01' and typ == 'byte':
            probe = 'Bool8'
        embedded = bool(re.search(r'embedded:\s*true', rest))
        cm = re.search(r'count:\s*([^,)\s]+)', rest)
        count = 0
        if cm:
            try:
                count = int(cm[1], 0)
            except ValueError:
                sys.exit(f'!! rust_views: {cls_raw}.{field}: count {cm[1]!r} is not an int')
        layouts.append((row, typ, cls_raw, field, probe, embedded, count))

        if cls_raw.startswith('('):
            continue
        cls = c_ident(cls_raw)
        classes.setdefault(cls, {})
        if field.startswith('vtbl.'):
            m = re.search(r'sig:\s*"([^"]*)"', rest)
            if m:
                slots.append((cls, field[5:], row, parse_sig(m[1], f'{cls}.{field}')))
            continue
        if field == 'stride' or not typ:
            continue
        t = typ.removeprefix(VIEW)
        if typ.startswith(VIEW) and t not in VALUES:
            classes.setdefault(t, {})

    for _, (_, params) in fns:
        if params and params[0][1] == 'this':
            classes.setdefault(c_ident(params[0][0]), {})

    views = set(classes)

    def abi_ty(t: str) -> str:
        if t in views:
            return 'isize'
        if t in PTR_MAP:
            return PTR_MAP[t]
        if t in PRIM_MAP:
            return PRIM_MAP[t]
        if t in VALUE_MAP:
            return VALUE_MAP[t]
        sys.exit(f'!! rust_views: unmapped ABI type {t!r}')

    def alloc_name(used: set[str], raw: str) -> str:
        cand = raw
        idx = 2
        while cand in used:
            cand = f'{raw}_{idx}'
            idx += 1
        used.add(cand)
        return cand

    # Build per-class methods and associated consts.
    class_used = {c: {'new', 'ptr', 'is_null', 'at'} for c in classes}
    class_items = {c: [] for c in classes}

    for row, typ, cls_raw, field, probe, embedded, count in layouts:
        if cls_raw.startswith('('):
            continue
        cls = c_ident(cls_raw)
        row_id = rs_ident(row)
        used = class_used[cls]

        if field.startswith('vtbl.'):
            s_name = snake_case(field[5:]) + '_fn'
            mname = rs_ident(alloc_name(used, s_name))
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub unsafe fn {mname}(&self) -> isize {{\n'
                f'        let off = crate::engine::builds::offset(super::LayoutId::{row_id});\n'
                f'        let vtbl = unsafe {{ *(self.ptr as *const isize) }};\n'
                f'        unsafe {{ *((vtbl + off) as *const isize) }}\n'
                f'    }}'
            )
            continue

        if field == 'stride':
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub fn at(&self, i: isize) -> Self {{\n'
                f'        let stride = crate::engine::builds::offset(super::LayoutId::{row_id});\n'
                f'        Self::new(self.ptr + i * stride)\n'
                f'    }}'
            )
            continue

        if not typ:
            continue
        t = typ.removeprefix(VIEW)
        f_snake = snake_case(field)
        off_expr = f'crate::engine::builds::offset(super::LayoutId::{row_id})'

        if embedded:
            if t not in views:
                sys.exit(f'!! rust_views: {cls}.{field}: embedded needs a view type, got {t!r}')
            mname = rs_ident(alloc_name(used, f_snake))
            ret_t = f"{rs_ident(t)}<'_>" if t in TRANSIENT else rs_ident(t)
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub fn {mname}(&self) -> {ret_t} {{\n'
                f'        {rs_ident(t)}::new(self.ptr + {off_expr})\n'
                f'    }}'
            )
        elif count > 0:
            c_name = rs_ident(alloc_name(used, f_snake.upper() + '_COUNT'))
            elem_t = 'isize' if t in views else abi_ty(t)
            ptr_name = rs_ident(alloc_name(used, f_snake + '_ptr'))
            class_items[cls].append(f'    pub const {c_name}: usize = {count};')
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub fn {ptr_name}(&self) -> *mut {elem_t} {{\n'
                f'        (self.ptr + {off_expr}) as *mut {elem_t}\n'
                f'    }}'
            )
        elif t in views:
            mname = rs_ident(alloc_name(used, f_snake))
            sname = rs_ident(alloc_name(used, 'set_' + f_snake))
            ret_t = f"{rs_ident(t)}<'_>" if t in TRANSIENT else rs_ident(t)
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub unsafe fn {mname}(&self) -> {ret_t} {{\n'
                f'        let p = unsafe {{ core::ptr::read_unaligned((self.ptr + {off_expr}) as *const isize) }};\n'
                f'        {rs_ident(t)}::new(p)\n'
                f'    }}\n'
                f'    #[inline]\n'
                f'    pub unsafe fn {sname}(&self, val_ptr: isize) {{\n'
                f'        unsafe {{ core::ptr::write_unaligned((self.ptr + {off_expr}) as *mut isize, val_ptr) }};\n'
                f'    }}'
            )
        else:
            rty = abi_ty(t)
            mname = rs_ident(alloc_name(used, f_snake))
            ptr_name = rs_ident(alloc_name(used, f_snake + '_ptr'))
            sname = rs_ident(alloc_name(used, 'set_' + f_snake))
            class_items[cls].append(
                f'    #[inline]\n'
                f'    pub unsafe fn {mname}(&self) -> {rty} {{\n'
                f'        unsafe {{ core::ptr::read_unaligned((self.ptr + {off_expr}) as *const {rty}) }}\n'
                f'    }}\n'
                f'    #[inline]\n'
                f'    pub fn {ptr_name}(&self) -> *mut {rty} {{\n'
                f'        (self.ptr + {off_expr}) as *mut {rty}\n'
                f'    }}\n'
                f'    #[inline]\n'
                f'    pub unsafe fn {sname}(&self, val: {rty}) {{\n'
                f'        unsafe {{ core::ptr::write_unaligned((self.ptr + {off_expr}) as *mut {rty}, val) }};\n'
                f'    }}'
            )

    # Add vtbl call helpers.
    for cls, vname, row, (r, params) in slots:
        used = class_used[cls]
        mname = rs_ident(alloc_name(used, snake_case(vname)))
        fn_getter = rs_ident(snake_case(vname) + '_fn')
        # Note: if fn_getter was already allocated above, reuse it directly by row name!
        row_id = rs_ident(row)
        p_used = {'self'}
        p_decls = []
        p_args = []
        p_tys = []
        for t, pname in params:
            pn = rs_ident(alloc_name(p_used, snake_case(pname)))
            pt = abi_ty(t)
            p_decls.append(f'{pn}: {pt}')
            p_args.append(pn)
            p_tys.append(pt)
        if r == 'sret':
            decl_str = ', '.join(['ret: *mut core::ffi::c_void'] + p_decls)
            win_tys = ', '.join(['isize', '*mut core::ffi::c_void'] + p_tys)
            lin_tys = ', '.join(['*mut core::ffi::c_void', 'isize'] + p_tys)
            tail_args = ''.join(f', {a}' for a in p_args)
            class_items[cls].append(
                f'    pub unsafe fn {mname}(&self, {decl_str}) {{\n'
                f'        let off = crate::engine::builds::offset(super::LayoutId::{row_id});\n'
                f'        let vtbl = unsafe {{ *(self.ptr as *const isize) }};\n'
                f'        let fp = unsafe {{ *((vtbl + off) as *const isize) }};\n'
                f'        #[cfg(target_os = "windows")]\n'
                f'        unsafe {{ core::mem::transmute::<*const (), unsafe extern "C" fn({win_tys})>(core::ptr::with_exposed_provenance::<()>(fp as usize))(self.ptr, ret{tail_args}) }};\n'
                f'        #[cfg(not(target_os = "windows"))]\n'
                f'        unsafe {{ core::mem::transmute::<*const (), unsafe extern "C" fn({lin_tys})>(core::ptr::with_exposed_provenance::<()>(fp as usize))(ret, self.ptr{tail_args}) }};\n'
                f'    }}'
            )
        else:
            r_raw = abi_ty(r)
            all_tys = ', '.join(['isize'] + p_tys)
            all_args = ', '.join(['self.ptr'] + p_args)
            decl_str = ', '.join(['&self'] + p_decls)
            ret_wrap_pre, ret_wrap_post, ret_sig = (
                (f'{rs_ident(r)}::new(', ')', f"{rs_ident(r)}<'_>" if r in TRANSIENT else rs_ident(r))
                if r in views
                else ('', '', r_raw)
            )
            class_items[cls].append(
                f'    pub unsafe fn {mname}({decl_str}) -> {ret_sig} {{\n'
                f'        let off = crate::engine::builds::offset(super::LayoutId::{row_id});\n'
                f'        let vtbl = unsafe {{ *(self.ptr as *const isize) }};\n'
                f'        let fp = unsafe {{ *((vtbl + off) as *const isize) }};\n'
                f'        let f: unsafe extern "C" fn({all_tys}) -> {r_raw} = unsafe {{ core::mem::transmute(core::ptr::with_exposed_provenance::<()>(fp as usize)) }};\n'
                f'        {ret_wrap_pre}unsafe {{ f({all_args}) }}{ret_wrap_post}\n'
                f'    }}'
            )

    # Add [Fn] entries for fns mod + view member methods.
    fn_lines = []
    hook_impl_lines = []
    fn_mod_used = set()
    for sym_name, (r, params) in fns:
        sym_variant = rs_ident(sym_name)
        f_snake = alloc_name(fn_mod_used, snake_case(sym_name))
        fn_type = rs_ident(sym_name + 'Fn')
        member_of = c_ident(params[0][0]) if params and params[0][1] == 'this' else None

        if r == 'sret':
            rest = params[1:]
            p_used = {'ret', 'self_ptr'}
            rest_decls, rest_args, rest_tys = [], [], []
            for t, pname in rest:
                pn = rs_ident(alloc_name(p_used, snake_case(pname)))
                pt = abi_ty(t)
                rest_decls.append(f'{pn}: {pt}')
                rest_args.append(pn)
                rest_tys.append(pt)
            decl_str = ', '.join(['ret: *mut core::ffi::c_void', 'self_ptr: isize'] + rest_decls)
            win_tys = ', '.join(['isize', '*mut core::ffi::c_void'] + rest_tys)
            lin_tys = ', '.join(['*mut core::ffi::c_void', 'isize'] + rest_tys)
            tail_args = ''.join(f', {a}' for a in rest_args)
            fn_lines.append(
                f'    pub unsafe fn {rs_ident(f_snake)}({decl_str}) {{\n'
                f'        let p = crate::engine::symbols::resolve_sym(super::SymId::{sym_variant});\n'
                f'        if p == 0 {{ return; }}\n'
                f'        #[cfg(target_os = "windows")]\n'
                f'        unsafe {{ core::mem::transmute::<*const (), unsafe extern "C" fn({win_tys})>(core::ptr::with_exposed_provenance::<()>(p as usize))(self_ptr, ret{tail_args}) }};\n'
                f'        #[cfg(not(target_os = "windows"))]\n'
                f'        unsafe {{ core::mem::transmute::<*const (), unsafe extern "C" fn({lin_tys})>(core::ptr::with_exposed_provenance::<()>(p as usize))(ret, self_ptr{tail_args}) }};\n'
                f'    }}'
            )
            if member_of:
                mname = rs_ident(alloc_name(class_used[member_of], f_snake))
                mdecl = ', '.join(['&self', 'ret: *mut core::ffi::c_void'] + rest_decls)
                class_items[member_of].append(
                    f'    #[inline]\n'
                    f'    pub unsafe fn {mname}({mdecl}) {{\n'
                    f'        unsafe {{ super::fns::{rs_ident(f_snake)}(ret, self.ptr{tail_args}) }}\n'
                    f'    }}'
                )
            continue

        p_tys = [abi_ty(t) for t, _ in params]
        r_raw = abi_ty(r)
        fn_sig = f'unsafe extern "C" fn({", ".join(p_tys)}) -> {r_raw}'
        fn_lines.append(
            f'    pub type {fn_type} = {fn_sig};\n'
            f'    #[inline]\n'
            f'    pub fn {rs_ident(f_snake)}() -> Option<{fn_type}> {{\n'
            f'        let p = crate::engine::symbols::resolve_sym(super::SymId::{sym_variant});\n'
            f'        if p == 0 {{ None }} else {{ Some(unsafe {{ core::mem::transmute::<*const (), {fn_type}>(core::ptr::with_exposed_provenance::<()>(p as usize)) }}) }}\n'
            f'    }}'
        )
        inst_name = rs_ident('install_' + f_snake)
        chain_name = rs_ident('chain_' + f_snake)
        hook_impl_lines.append(
            f'    pub unsafe fn {inst_name}(&mut self, handler: fns::{fn_type}) -> Option<fns::{fn_type}> {{\n'
            f'        let t = self.install_sym(SymId::{sym_variant}, handler as *const () as usize as isize);\n'
            f'        if t <= 0 {{ None }} else {{ Some(unsafe {{ core::mem::transmute::<*const (), fns::{fn_type}>(core::ptr::with_exposed_provenance::<()>(t as usize)) }}) }}\n'
            f'    }}\n'
            f'    pub unsafe fn {chain_name}(&mut self, handler: fns::{fn_type}, priority: i32) -> *mut fns::{fn_type} {{\n'
            f'        self.chain_sym(SymId::{sym_variant}, handler as *const () as usize as isize, priority) as *mut fns::{fn_type}\n'
            f'    }}'
        )
        if member_of:
            rest = params[1:]
            p_used = {'self'}
            m_decls, m_args = [], []
            for t, pname in rest:
                pn = rs_ident(alloc_name(p_used, snake_case(pname)))
                m_decls.append(f'{pn}: {abi_ty(t)}')
                m_args.append(pn)
            mname = rs_ident(alloc_name(class_used[member_of], f_snake))
            mdecl = ', '.join(['&self'] + m_decls)
            all_args = ', '.join(['self.ptr'] + m_args)
            if r == 'void':
                call_stmt = f'if let Some(f) = super::fns::{rs_ident(f_snake)}() {{ unsafe {{ f({all_args}) }} }}'
                class_items[member_of].append(
                    f'    #[inline]\n'
                    f'    pub unsafe fn {mname}({mdecl}) {{\n'
                    f'        {call_stmt}\n'
                    f'    }}'
                )
            else:
                ret_wrap = (
                    (f'{rs_ident(r)}::new(unsafe {{ f({all_args}) }})', f"{rs_ident(r)}<'_>" if r in TRANSIENT else rs_ident(r))
                    if r in views
                    else (f'unsafe {{ f({all_args}) }}', r_raw)
                )
                class_items[member_of].append(
                    f'    #[inline]\n'
                    f'    pub unsafe fn {mname}({mdecl}) -> Option<{ret_wrap[1]}> {{\n'
                    f'        super::fns::{rs_ident(f_snake)}().map(|f| {ret_wrap[0]})\n'
                    f'    }}'
                )

    # Assemble file lines.
    out = [
        '// <auto-generated> by tools/engine/rust_views.py from EngineLayout*.cs, SymbolMap.cs, and Builds/*.tsv -- do not edit. </auto-generated>',
        '#![allow(dead_code, non_camel_case_types, non_snake_case, unused_unsafe, clippy::all)]',
        '',
        'pub const EMBEDDED_BUILDS: &[(&str, &str)] = &[',
    ]
    for p in build_files:
        key = f'builds/{p.name}'
        rel = f'../../../../managed/Framework/Builds/{p.name}'
        out.append(f'    ({rs_str(key)}, include_str!({rs_str(rel)})),')
    out += [
        '];',
        '',
        '#[derive(Copy, Clone, Debug, Eq, PartialEq)]',
        'pub enum ProbeKind {',
        '    None,',
        '    Byte01,',
        '    Bool8,',
        '    VtblSlot,',
        '}',
        '',
        '#[derive(Copy, Clone, Debug)]',
        'pub struct LayoutMeta {',
        '    pub row: &\'static str,',
        '    pub class_name: &\'static str,',
        '    pub field_name: &\'static str,',
        '    pub probe: ProbeKind,',
        '    pub embedded: bool,',
        '    pub count: usize,',
        '}',
        '',
        '#[repr(u16)]',
        '#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]',
        'pub enum LayoutId {',
    ]
    for row, *_ in layouts:
        out.append(f'    {rs_ident(row)},')
    out += [
        '}',
        '',
        f'pub const LAYOUT_META: [LayoutMeta; {len(layouts)}] = [',
    ]
    for row, _, cls_raw, field, probe, embedded, count in layouts:
        emb_s = 'true' if embedded else 'false'
        out.append(
            f'    LayoutMeta {{ row: {rs_str(row)}, class_name: {rs_str(cls_raw)}, '
            f'field_name: {rs_str(field)}, probe: ProbeKind::{probe}, '
            f'embedded: {emb_s}, count: {count} }},'
        )
    out += [
        '];',
        '',
        'impl LayoutId {',
        f'    pub const COUNT: usize = {len(layouts)};',
        '    #[inline]',
        '    pub const fn meta(self) -> &\'static LayoutMeta {',
        '        &LAYOUT_META[self as usize]',
        '    }',
        '    pub fn from_row_name(row: &str) -> Option<Self> {',
        '        match row {',
    ]
    for row, *_ in layouts:
        out.append(f'            {rs_str(row)} => Some(Self::{rs_ident(row)}),')
    out += [
        '            _ => None,',
        '        }',
        '    }',
        '}',
        '',
        '#[derive(Copy, Clone, Debug, Eq, PartialEq)]',
        'pub enum WinSpec {',
        '    Nm(&\'static str),',
        '    At,',
        '    LinuxOnly(&\'static str),',
        '    Hole(&\'static str),',
        '}',
        '',
        '#[derive(Copy, Clone, Debug)]',
        'pub struct SymMeta {',
        '    pub const_name: &\'static str,',
        '    pub linux_name: &\'static str,',
        '    pub win: WinSpec,',
        '    pub linux_anchored: bool,',
        '    pub unique_key: bool,',
        '}',
        '',
        '#[repr(u16)]',
        '#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]',
        'pub enum SymId {',
    ]
    for cname in const_order:
        out.append(f'    {rs_ident(cname)},')
    out += [
        '}',
        '',
        f'pub const SYM_META: [SymMeta; {len(const_order)}] = [',
    ]
    val_counts = {}
    for cname in const_order:
        val_counts[consts[cname]] = val_counts.get(consts[cname], 0) + 1
    seen_linux = {}
    for cname in const_order:
        lname = consts[cname]
        kind, arg = win_map[cname]
        win_expr = 'WinSpec::At' if kind == 'At' else f'WinSpec::{kind}({rs_str(arg)})'
        anc = 'true' if cname in linux_anchored else 'false'
        # Keep unique_key false on duplicate aliases (second+ occurrence) as well as non-unique entries?
        # All callers distinguish unique vs aliased linux keys; mark only strictly unique 1:1 keys as true.
        is_unique = val_counts[lname] == 1
        out.append(
            f'    SymMeta {{ const_name: {rs_str(cname)}, linux_name: {rs_str(lname)}, '
            f'win: {win_expr}, linux_anchored: {anc}, unique_key: {"true" if is_unique else "false"} }},'
        )
    out += [
        '];',
        '',
        'impl SymId {',
        f'    pub const COUNT: usize = {len(const_order)};',
        '    #[inline]',
        '    pub const fn meta(self) -> &\'static SymMeta {',
        '        &SYM_META[self as usize]',
        '    }',
        '    pub fn from_linux_name(name: &str) -> Option<Self> {',
        '        match name {',
    ]
    for cname in const_order:
        lname = consts[cname]
        if lname in seen_linux:
            continue
        seen_linux[lname] = cname
        out.append(f'            {rs_str(lname)} => Some(Self::{rs_ident(cname)}),')
    out += [
        '            _ => None,',
        '        }',
        '    }',
        '    pub fn from_const_name(name: &str) -> Option<Self> {',
        '        match name {',
    ]
    for cname in const_order:
        out.append(f'            {rs_str(cname)} => Some(Self::{rs_ident(cname)}),')
    out += [
        '            _ => None,',
        '        }',
        '    }',
        '}',
        '',
        'pub mod views {',
        '    use core::marker::PhantomData;',
    ]
    for cls in sorted(classes):
        rcls = rs_ident(cls)
        if cls in TRANSIENT:
            out += [
                '    #[repr(transparent)]',
                '    #[derive(Copy, Clone)]',
                f"    pub struct {rcls}<'a> {{",
                '        pub ptr: isize,',
                "        _marker: PhantomData<&'a ()>,",
                '    }',
                f"    impl<'a> {rcls}<'a> {{",
                '        #[inline]',
                '        pub const fn new(ptr: isize) -> Self { Self { ptr, _marker: PhantomData } }',
                '        #[inline]',
                '        pub const fn is_null(self) -> bool { self.ptr == 0 }',
            ]
        else:
            out += [
                '    #[repr(transparent)]',
                '    #[derive(Copy, Clone)]',
                f'    pub struct {rcls} {{',
                '        pub ptr: isize,',
                '    }',
                f'    impl {rcls} {{',
                '        #[inline]',
                '        pub const fn new(ptr: isize) -> Self { Self { ptr } }',
                '        #[inline]',
                '        pub const fn is_null(self) -> bool { self.ptr == 0 }',
            ]
        out += ['    ' + line for item in class_items[cls] for line in item.splitlines()]
        out += ['    }', '']

    out += [
        '}',
        '',
        'pub mod fns {',
        *fn_lines,
        '}',
        '',
        'impl crate::runtime::hooks::HookManager {',
        *hook_impl_lines,
        '}',
        '',
    ]

    text = '\n'.join(out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if not out_path.exists() or out_path.read_text(encoding='utf-8') != text:
        out_path.write_text(text, encoding='utf-8')
        print(
            f'>> wrote {out_path.relative_to(root)} '
            f'({len(layouts)} layouts, {len(const_order)} symbols, {len(classes)} views, {len(fns)} fns)'
        )


if __name__ == '__main__':
    generate(ROOT)
