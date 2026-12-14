//! Verus-verified SPIR-V uniform/push-constant block reflection and `LooseBlock` std140
//! bounds checking (`managed/Graphics/Vulkan/VkSpirv.cs`, `LooseBlock.cs`).
//!
//! Guarantees termination on arbitrary SPIR-V word streams (including zero-length
//! instructions and cyclic `OpTypeArray`/`OpTypeVector`/`OpTypeMatrix` graphs), zero OOB
//! indexing, and overflow-free std140 member span bounds.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_BOOL: u32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_INT: u32 = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_FLOAT: u32 = 22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_VECTOR: u32 = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_MATRIX: u32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_ARRAY: u32 = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_STRUCT: u32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_TYPE_POINTER: u32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_CONSTANT: u32 = 43;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_VARIABLE: u32 = 59;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_DECORATE: u32 = 71;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_MEMBER_DECORATE: u32 = 72;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEC_ARRAY_STRIDE: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEC_MATRIX_STRIDE: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEC_BINDING: u32 = 33;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEC_DESCRIPTOR_SET: u32 = 34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEC_OFFSET: u32 = 35;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORAGE_UNIFORM: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORAGE_PUSH_CONSTANT: u32 = 9;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_WORDS: usize = 5;

/// Explicit depth cap for recursive SPIR-V type sizing so cyclic type graphs always terminate.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TYPE_DEPTH: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberLayout {
    pub offset: i32,
    pub size: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockReflectResult {
    pub found: u8,
    pub member_count: u32,
    pub block_bytes: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LooseMemberDesc {
    pub offset: i32,
    pub bytes: i32,
    pub stride: i32,
    pub ints: u8,
}

#[derive(Clone, Copy, Debug)]
struct KvU32 {
    key: u32,
    val: u32,
}

#[derive(Clone, Copy, Debug)]
struct KvPairU32 {
    k0: u32,
    k1: u32,
    val: u32,
}

#[derive(Clone, Copy, Debug)]
struct CompoundType {
    id: u32,
    elem: u32,
    aux: u32,
}

#[derive(Clone, Copy, Debug)]
struct StructDef {
    id: u32,
    start: usize,
    len: usize,
}

#[derive(Clone, Copy, Debug)]
struct VarDef {
    ptr_ty: u32,
    id: u32,
    storage: u32,
}

struct SpirvTables {
    offsets: Vec<KvPairU32>,
    array_stride: Vec<KvU32>,
    mat_stride: Vec<KvPairU32>,
    bindings: Vec<KvU32>,
    sets: Vec<KvU32>,
    scalar: Vec<KvU32>,
    vector: Vec<CompoundType>,
    matrix: Vec<CompoundType>,
    array: Vec<CompoundType>,
    structs: Vec<StructDef>,
    struct_members: Vec<u32>,
    pointers: Vec<KvU32>,
    consts: Vec<KvU32>,
    vars: Vec<VarDef>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExMemberLayout(MemberLayout);

    #[verifier::external_type_specification]
    pub struct ExBlockReflectResult(BlockReflectResult);

    #[verifier::external_type_specification]
    pub struct ExLooseMemberDesc(LooseMemberDesc);

    #[verifier::external_type_specification]
    pub struct ExKvU32(KvU32);

    #[verifier::external_type_specification]
    pub struct ExKvPairU32(KvPairU32);

    #[verifier::external_type_specification]
    pub struct ExCompoundType(CompoundType);

    #[verifier::external_type_specification]
    pub struct ExStructDef(StructDef);

    #[verifier::external_type_specification]
    pub struct ExVarDef(VarDef);

    #[verifier::external_type_specification]
    pub struct ExSpirvTables(SpirvTables);
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn find_kv(list: &Vec<KvU32>, key: u32) -> Option<u32> {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i].key == key {
            return Some(list[i].val);
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn find_kv_pair(list: &Vec<KvPairU32>, k0: u32, k1: u32) -> Option<u32> {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i].k0 == k0 && list[i].k1 == k1 {
            return Some(list[i].val);
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn find_compound(list: &Vec<CompoundType>, id: u32) -> Option<(u32, u32)> {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i].id == id {
            return Some((list[i].elem, list[i].aux));
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|k: int| 0 <= k < t.structs.len() as int ==>
            t.structs[k].start + t.structs[k].len <= t.struct_members.len(),
    ensures
        r.is_some() ==> (r.unwrap().0 + r.unwrap().1 <= t.struct_members.len()),
))]
fn find_struct(t: &SpirvTables, id: u32) -> Option<(usize, usize)> {
    let mut i = t.structs.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                forall|k: int| 0 <= k < t.structs.len() as int ==>
                    t.structs[k].start + t.structs[k].len <= t.struct_members.len(),
                i <= t.structs.len(),
            ]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if t.structs[i].id == id {
            return Some((t.structs[i].start, t.structs[i].len));
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
))]
fn mul_nonneg_i32(a: i32, b: i32) -> i32 {
    if a <= 0 || b <= 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((a as i64) * (b as i64) <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
            requires
                0 < a <= i32::MAX,
                0 < b <= i32::MAX;
    }
    let prod = (a as i64) * (b as i64);
    if prod > (i32::MAX as i64) {
        i32::MAX
    } else {
        prod as i32
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
    decreases depth,
))]
fn resolve_type_size(t: &SpirvTables, ty: u32, mat_stride: i32, depth: u32) -> i32 {
    if depth == 0 {
        return 0;
    }
    if let Some(s) = find_kv(&t.scalar, ty) {
        return if s > (i32::MAX as u32) { i32::MAX } else { s as i32 };
    }
    if let Some((elem, n_u32)) = find_compound(&t.vector, ty) {
        let n = if n_u32 > (i32::MAX as u32) { i32::MAX } else { n_u32 as i32 };
        let elem_sz = resolve_type_size(t, elem, 0, depth - 1);
        return mul_nonneg_i32(n, elem_sz);
    }
    if let Some((col, n_u32)) = find_compound(&t.matrix, ty) {
        let n = if n_u32 > (i32::MAX as u32) { i32::MAX } else { n_u32 as i32 };
        let stride = if mat_stride > 0 {
            mat_stride
        } else {
            resolve_type_size(t, col, 0, depth - 1)
        };
        return mul_nonneg_i32(n, stride);
    }
    if let Some((elem, len_id)) = find_compound(&t.array, ty) {
        let len_u32 = match find_kv(&t.consts, len_id) {
            Some(v) => v,
            None => 0,
        };
        let len = if len_u32 > (i32::MAX as u32) { i32::MAX } else { len_u32 as i32 };
        let stride = match find_kv(&t.array_stride, ty) {
            Some(st) => if st > (i32::MAX as u32) { i32::MAX } else { st as i32 },
            None => resolve_type_size(t, elem, mat_stride, depth - 1),
        };
        return mul_nonneg_i32(len, stride);
    }
    0
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r.structs.len() as int ==>
            r.structs[k].start + r.structs[k].len <= r.struct_members.len(),
))]
fn parse_spirv_tables(words: &[u32]) -> SpirvTables {
    let mut t = SpirvTables {
        offsets: Vec::new(),
        array_stride: Vec::new(),
        mat_stride: Vec::new(),
        bindings: Vec::new(),
        sets: Vec::new(),
        scalar: Vec::new(),
        vector: Vec::new(),
        matrix: Vec::new(),
        array: Vec::new(),
        structs: Vec::new(),
        struct_members: Vec::new(),
        pointers: Vec::new(),
        consts: Vec::new(),
        vars: Vec::new(),
    };
    if words.len() <= HEADER_WORDS {
        return t;
    }
    let mut i: usize = HEADER_WORDS;
    while i < words.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                forall|si: int| 0 <= si < t.structs.len() as int ==>
                    t.structs[si].start + t.structs[si].len <= t.struct_members.len(),
                HEADER_WORDS <= i <= words.len(),
            ]);
            verus_builtin::decreases(words.len() - i);
        });
        let header = words[i];
        let op = header & 0xFFFF;
        let n = (header >> 16) as usize;
        if n == 0 || n > words.len() - i {
            break;
        }
        let argc = n - 1;
        let base = i + 1;
        if op == OP_TYPE_BOOL {
            if argc >= 1 {
                t.scalar.push(KvU32 { key: words[base], val: 4 });
            }
        } else if op == OP_TYPE_INT || op == OP_TYPE_FLOAT {
            if argc >= 2 {
                t.scalar.push(KvU32 { key: words[base], val: words[base + 1] / 8 });
            }
        } else if op == OP_TYPE_VECTOR {
            if argc >= 3 {
                t.vector.push(CompoundType {
                    id: words[base],
                    elem: words[base + 1],
                    aux: words[base + 2],
                });
            }
        } else if op == OP_TYPE_MATRIX {
            if argc >= 3 {
                t.matrix.push(CompoundType {
                    id: words[base],
                    elem: words[base + 1],
                    aux: words[base + 2],
                });
            }
        } else if op == OP_TYPE_ARRAY {
            if argc >= 3 {
                t.array.push(CompoundType {
                    id: words[base],
                    elem: words[base + 1],
                    aux: words[base + 2],
                });
            }
        } else if op == OP_TYPE_STRUCT {
            if argc >= 1 {
                let start = t.struct_members.len();
                let mcount = argc - 1;
                let mut k: usize = 0;
                while k < mcount {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            forall|si: int| 0 <= si < t.structs.len() as int ==>
                                t.structs[si].start + t.structs[si].len <= t.struct_members.len(),
                            base + argc <= words.len(),
                            k <= mcount,
                            mcount == argc - 1,
                            t.struct_members.len() == start + k,
                        ]);
                        verus_builtin::decreases(mcount - k);
                    });
                    t.struct_members.push(words[base + 1 + k]);
                    k += 1;
                }
                t.structs.push(StructDef {
                    id: words[base],
                    start,
                    len: mcount,
                });
            }
        } else if op == OP_TYPE_POINTER {
            if argc >= 3 {
                t.pointers.push(KvU32 { key: words[base], val: words[base + 2] });
            }
        } else if op == OP_CONSTANT {
            if argc >= 3 {
                t.consts.push(KvU32 { key: words[base + 1], val: words[base + 2] });
            }
        } else if op == OP_VARIABLE {
            if argc >= 3 {
                t.vars.push(VarDef {
                    ptr_ty: words[base],
                    id: words[base + 1],
                    storage: words[base + 2],
                });
            }
        } else if op == OP_DECORATE {
            if argc >= 3 {
                let dec = words[base + 1];
                if dec == DEC_ARRAY_STRIDE {
                    t.array_stride.push(KvU32 { key: words[base], val: words[base + 2] });
                } else if dec == DEC_BINDING {
                    t.bindings.push(KvU32 { key: words[base], val: words[base + 2] });
                } else if dec == DEC_DESCRIPTOR_SET {
                    t.sets.push(KvU32 { key: words[base], val: words[base + 2] });
                }
            }
        } else if op == OP_MEMBER_DECORATE {
            if argc >= 4 {
                let dec = words[base + 2];
                if dec == DEC_OFFSET {
                    t.offsets.push(KvPairU32 {
                        k0: words[base],
                        k1: words[base + 1],
                        val: words[base + 3],
                    });
                } else if dec == DEC_MATRIX_STRIDE {
                    t.mat_stride.push(KvPairU32 {
                        k0: words[base],
                        k1: words[base + 1],
                        val: words[base + 3],
                    });
                }
            }
        }
        i += n;
    }
    t
}

/// Reflect a uniform or push-constant struct block from a SPIR-V word slice.
///
/// Writes each member's `(offset, size)` into `out_members[0..expected_count]` and returns
/// `found == 1` with the 16-byte-rounded block size, or `found == 0` if not found or malformed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        expected_count <= old(out_members).len(),
    ensures
        r.found == 0 || r.found == 1,
        r.found == 1 ==> (
            r.member_count as usize == expected_count
                && r.block_bytes >= 0
                && (r.block_bytes % 16) == 0
                && (forall|k: int| 0 <= k < expected_count as int ==>
                    final(out_members)[k].offset >= 0 && final(out_members)[k].size >= 0)
        ),
))]
pub fn reflect_block(
    words: &[u32],
    storage: u32,
    set: u32,
    binding: u32,
    expected_count: usize,
    out_members: &mut [MemberLayout],
) -> BlockReflectResult {
    let none = BlockReflectResult {
        found: 0,
        member_count: 0,
        block_bytes: 0,
    };
    if expected_count > (u32::MAX as usize) {
        return none;
    }
    let t = parse_spirv_tables(words);

    let mut vi: usize = 0;
    while vi < t.vars.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                forall|si: int| 0 <= si < t.structs.len() as int ==>
                    t.structs[si].start + t.structs[si].len <= t.struct_members.len(),
                vi <= t.vars.len(),
                expected_count <= out_members.len(),
                expected_count <= u32::MAX as usize,
                none.found == 0,
            ]);
            verus_builtin::decreases(t.vars.len() - vi);
        });
        let v = t.vars[vi];
        vi += 1;
        if v.storage != storage {
            continue;
        }
        let struct_id = match find_kv(&t.pointers, v.ptr_ty) {
            Some(id) => id,
            None => continue,
        };
        let (start, len) = match find_struct(&t, struct_id) {
            Some(span) => span,
            None => continue,
        };
        if storage == STORAGE_UNIFORM {
            let b = match find_kv(&t.bindings, v.id) {
                Some(b) => b,
                None => continue,
            };
            if b != binding {
                continue;
            }
            let s = match find_kv(&t.sets, v.id) {
                Some(s) => s,
                None => 0,
            };
            if s != set {
                continue;
            }
        }
        if len != expected_count {
            return none;
        }
        let mut end: i64 = 0;
        let mut m: usize = 0;
        while m < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    forall|si: int| 0 <= si < t.structs.len() as int ==>
                        t.structs[si].start + t.structs[si].len <= t.struct_members.len(),
                    start + len <= t.struct_members.len(),
                    len == expected_count,
                    expected_count <= out_members.len(),
                    expected_count <= u32::MAX as usize,
                    none.found == 0,
                    m <= len,
                    end >= 0,
                    forall|k: int| 0 <= k < m as int ==>
                        out_members[k].offset >= 0 && out_members[k].size >= 0,
                ]);
                verus_builtin::decreases(len - m);
            });
            let m_u32 = m as u32;
            let off_u32 = match find_kv_pair(&t.offsets, struct_id, m_u32) {
                Some(o) => o,
                None => return none,
            };
            if off_u32 > (i32::MAX as u32) {
                return none;
            }
            let off = off_u32 as i32;
            let ms = match find_kv_pair(&t.mat_stride, struct_id, m_u32) {
                Some(ms_u32) => if ms_u32 > (i32::MAX as u32) { i32::MAX } else { ms_u32 as i32 },
                None => 0,
            };
            let size = resolve_type_size(&t, t.struct_members[start + m], ms, MAX_TYPE_DEPTH);
            out_members[m] = MemberLayout { offset: off, size };
            let member_end = (off as i64) + (size as i64);
            if member_end > end {
                end = member_end;
            }
            m += 1;
        }
        if end > (i32::MAX as i64) - 15 {
            return none;
        }
        let aligned = (((end + 15) / 16) * 16) as i32;
        return BlockReflectResult {
            found: 1,
            member_count: expected_count as u32,
            block_bytes: aligned,
        };
    }
    none
}

/// Round a non-negative loose uniform block size up to 16-byte alignment, or `-1` on overflow/negative.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (r >= bytes && r % 16 == 0 && r - bytes < 16),
        bytes < 0 ==> r == -1,
))]
pub fn loose_block_align(bytes: i32) -> i32 {
    if bytes < 0 || bytes > i32::MAX - 15 {
        return -1;
    }
    ((bytes + 15) / 16) * 16
}

/// Compute the byte offset for writing `write_bytes` into element `elem` of a loose uniform member,
/// returning `-1` when out of bounds, strideless on `elem > 0`, or overflowing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (
            elem >= 0
                && write_bytes > 0
                && m.offset >= 0
                && r >= m.offset
                && (r as int) + (write_bytes as int) <= (block_len as int)
                && (elem == 0 || m.stride > 0)
        ),
))]
pub fn loose_member_span(
    m: LooseMemberDesc,
    elem: i32,
    write_bytes: i32,
    block_len: i32,
) -> i32 {
    if elem < 0 || write_bytes <= 0 || block_len < 0 || m.offset < 0 || m.bytes < 0 || m.stride < 0 {
        return -1;
    }
    if elem > 0 && m.stride == 0 {
        return -1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (elem as i64) * (m.stride as i64) <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
            requires
                0 <= elem <= i32::MAX,
                0 <= m.stride <= i32::MAX;
    }
    let delta: i64 = (elem as i64) * (m.stride as i64);
    let off: i64 = (m.offset as i64) + delta;
    let limit: i64 = if m.bytes > write_bytes { m.bytes as i64 } else { write_bytes as i64 };
    if delta + (write_bytes as i64) > limit {
        return -1;
    }
    if off + (write_bytes as i64) > (block_len as i64) {
        return -1;
    }
    if off > (i32::MAX as i64) {
        return -1;
    }
    off as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(op: u32, args: &[u32]) -> Vec<u32> {
        let mut v = Vec::with_capacity(args.len() + 1);
        v.push((((args.len() + 1) as u32) << 16) | op);
        v.extend_from_slice(args);
        v
    }

    #[test]
    fn reflects_uniform_block_with_array_and_matrix() {
        let mut w = alloc::vec![0x0723_0203u32, 0x0001_0000, 0, 100, 0];
        w.extend(inst(OP_DECORATE, &[20, DEC_DESCRIPTOR_SET, 0]));
        w.extend(inst(OP_DECORATE, &[20, DEC_BINDING, 4]));
        w.extend(inst(OP_DECORATE, &[7, DEC_ARRAY_STRIDE, 16]));
        w.extend(inst(OP_MEMBER_DECORATE, &[10, 0, DEC_OFFSET, 0]));
        w.extend(inst(OP_MEMBER_DECORATE, &[10, 1, DEC_OFFSET, 16]));
        w.extend(inst(OP_TYPE_INT, &[1, 32, 1]));
        w.extend(inst(OP_TYPE_FLOAT, &[2, 32]));
        w.extend(inst(OP_TYPE_VECTOR, &[3, 2, 4]));
        w.extend(inst(OP_TYPE_INT, &[4, 32, 0]));
        w.extend(inst(OP_CONSTANT, &[4, 5, 2]));
        w.extend(inst(OP_TYPE_ARRAY, &[7, 3, 5]));
        w.extend(inst(OP_TYPE_STRUCT, &[10, 1, 7]));
        w.extend(inst(OP_TYPE_POINTER, &[11, STORAGE_UNIFORM, 10]));
        w.extend(inst(OP_VARIABLE, &[11, 20, STORAGE_UNIFORM]));

        let mut out = [MemberLayout { offset: -1, size: -1 }; 2];
        let res = reflect_block(&w, STORAGE_UNIFORM, 0, 4, 2, &mut out);
        assert_eq!(res.found, 1);
        assert_eq!(res.member_count, 2);
        assert_eq!(res.block_bytes, 48);
        assert_eq!(out[0], MemberLayout { offset: 0, size: 4 });
        assert_eq!(out[1], MemberLayout { offset: 16, size: 32 });
    }

    #[test]
    fn cyclic_type_graph_terminates() {
        let mut w = alloc::vec![0x0723_0203u32, 0x0001_0000, 0, 100, 0];
        w.extend(inst(OP_DECORATE, &[20, DEC_BINDING, 4]));
        w.extend(inst(OP_MEMBER_DECORATE, &[10, 0, DEC_OFFSET, 0]));
        w.extend(inst(OP_TYPE_VECTOR, &[3, 3, 4]));
        w.extend(inst(OP_TYPE_STRUCT, &[10, 3]));
        w.extend(inst(OP_TYPE_POINTER, &[11, STORAGE_UNIFORM, 10]));
        w.extend(inst(OP_VARIABLE, &[11, 20, STORAGE_UNIFORM]));

        let mut out = [MemberLayout { offset: -1, size: -1 }; 1];
        let res = reflect_block(&w, STORAGE_UNIFORM, 0, 4, 1, &mut out);
        assert_eq!(res.found, 1);
        assert_eq!(out[0], MemberLayout { offset: 0, size: 0 });
    }

    #[test]
    fn loose_member_span_checks_bounds_and_stride() {
        let m = LooseMemberDesc { offset: 16, bytes: 32, stride: 16, ints: 0 };
        assert_eq!(loose_member_span(m, 0, 16, 48), 16);
        assert_eq!(loose_member_span(m, 1, 16, 48), 32);
        assert_eq!(loose_member_span(m, 2, 16, 48), -1);

        let scalar = LooseMemberDesc { offset: 0, bytes: 4, stride: 0, ints: 1 };
        assert_eq!(loose_member_span(scalar, 0, 4, 16), 0);
        assert_eq!(loose_member_span(scalar, 1, 4, 16), -1);
        assert_eq!(loose_member_span(scalar, 0, 20, 16), -1);
    }
}
