//! Exact float arithmetic for a compiled content stage.
//!
//! A server's shader is written against the engine's GL compile, where a float expression is evaluated as it is
//! written. A Vulkan driver may regroup one unless its instruction carries SPIR-V's `NoContraction`, and a lattice
//! hash (`fract(p.x * p.y)` over products in the thousands) turns that last-bit difference into a different value:
//! the corner two neighbouring noise cells share then hashes to two values, and the noise breaks into flat panes
//! with hard edges. [`spirv_exact_arithmetic`] decorates every float arithmetic result of a module, which is what
//! GLSL's `precise` on every variable would have compiled to; a stage asks for it with [`EXACT_PRAGMA`] in its text.
//!
//! The walk ends on any word stream: an instruction of zero words, or one that runs past the module, refuses it.

extern crate alloc;

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::glsl::GlslProgramOut;

/// The line a stage's GLSL carries to be compiled with exact arithmetic. glslang skips a pragma it does not know,
/// and the line is part of the source the SPIR-V cache keys on, so a marked stage never shares a cached module
/// with an unmarked one.
pub const EXACT_PRAGMA: &str = "#pragma cx_exact_arithmetic";

const HEADER_WORDS: usize = 5;
const OP_FUNCTION: u32 = 54;
const OP_DECORATE: u32 = 71;
const DEC_NO_CONTRACTION: u32 = 42;

/// Marks a translated fragment stage for exact arithmetic. A server's stage is written against the engine's GL compile,
/// which evaluates an expression as written; a Vulkan driver regroups one, and a lattice hash then gives the corner two
/// noise cells share two values: flat panes with hard edges where the noise was smooth. The vertex stage stays as it
/// was, since its position has to match the depth twin's.
pub fn mark(program: &mut GlslProgramOut) {
    if program.error.is_none() && !program.fs.is_empty() {
        program.fs.push('\n');
        program.fs.push_str(EXACT_PRAGMA);
        program.fs.push('\n');
    }
}

/// True when `source` asks for exact arithmetic ([`EXACT_PRAGMA`] anywhere in it).
pub fn source_wants_exact_arithmetic(source: &str) -> bool {
    source.contains(EXACT_PRAGMA)
}

/// The annotation instructions (SPIR-V 2.4's section 8): the decorations go after the last of them.
const fn is_annotation(op: u32) -> bool {
    // OpDecorate..OpGroupMemberDecorate, OpDecorateId, OpDecorateString, OpMemberDecorateString
    matches!(op, 71..=75 | 332 | 5632 | 5633)
}

/// A type declaration (OpTypeVoid..OpTypeForwardPointer): where the decorations go in a module with none of its own.
const fn is_type(op: u32) -> bool {
    matches!(op, 19..=39)
}

/// The float arithmetic a driver may fuse or regroup: OpFNegate, OpFAdd, OpFSub, OpFMul, OpFDiv, OpFRem, OpFMod,
/// and the vector and matrix products OpVectorTimesScalar..OpDot. Each has its result id in its third word.
const fn is_float_arithmetic(op: u32) -> bool {
    matches!(op, 127 | 129 | 131 | 133 | 136 | 140..=148)
}

/// `module` (little-endian SPIR-V) with `NoContraction` on every float arithmetic result that does not carry it
/// yet. `None` for a stream that is not whole instructions after a five-word header, or that has arithmetic and
/// nowhere to decorate it; a module with no float arithmetic comes back as it went in.
pub fn spirv_exact_arithmetic(module: &[u8]) -> Option<Vec<u8>> {
    if module.len() % 4 != 0 || module.len() < HEADER_WORDS * 4 {
        return None;
    }
    let word = |i: usize| -> Option<u32> {
        let b = module.get(i * 4..i * 4 + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let words = module.len() / 4;
    let mut decorated: BTreeSet<u32> = BTreeSet::new();
    let mut results: Vec<u32> = Vec::new();
    // the word the decorations are written before: past the last annotation, else at the first type
    let (mut after_annotations, mut first_type) = (None, None);
    let mut in_functions = false;
    let mut at = HEADER_WORDS;
    while at < words {
        let head = word(at)?;
        let (count, op) = ((head >> 16) as usize, head & 0xFFFF);
        if count == 0 || count > words - at {
            return None;
        }
        if op == OP_FUNCTION {
            in_functions = true;
        }
        if !in_functions {
            if is_annotation(op) {
                after_annotations = Some(at + count);
            } else if is_type(op) && first_type.is_none() {
                first_type = Some(at);
            }
            if op == OP_DECORATE && count >= 3 && word(at + 2)? == DEC_NO_CONTRACTION {
                decorated.insert(word(at + 1)?);
            }
        } else if is_float_arithmetic(op) && count >= 3 {
            results.push(word(at + 2)?);
        }
        at += count;
    }
    results.retain(|id| decorated.insert(*id));
    if results.is_empty() {
        return Some(module.to_vec());
    }
    let cut = after_annotations.or(first_type)? * 4;
    let mut out = Vec::with_capacity(module.len() + results.len() * 12);
    out.extend_from_slice(&module[..cut]);
    for id in results {
        out.extend_from_slice(&((3u32 << 16) | OP_DECORATE).to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&DEC_NO_CONTRACTION.to_le_bytes());
    }
    out.extend_from_slice(&module[cut..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OP_TYPE_FLOAT: u32 = 22;
    const OP_FADD: u32 = 129;
    const OP_FMUL: u32 = 133;
    const OP_IADD: u32 = 128;
    const OP_FUNCTION_END: u32 = 56;

    fn module(instructions: &[&[u32]]) -> Vec<u8> {
        let mut words = alloc::vec![0x0723_0203u32, 0x0001_0600, 0, 100, 0];
        for ins in instructions {
            words.push(((ins.len() as u32) << 16) | ins[0]);
            words.extend_from_slice(&ins[1..]);
        }
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    fn words_of(bytes: &[u8]) -> Vec<u32> {
        bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
    }

    /// The (opcode, operands) list of a module, header dropped.
    fn listing(bytes: &[u8]) -> Vec<Vec<u32>> {
        let w = words_of(bytes);
        let (mut at, mut out) = (HEADER_WORDS, Vec::new());
        while at < w.len() {
            let count = (w[at] >> 16) as usize;
            let mut ins = alloc::vec![w[at] & 0xFFFF];
            ins.extend_from_slice(&w[at + 1..at + count]);
            out.push(ins);
            at += count;
        }
        out
    }

    #[test]
    fn float_arithmetic_is_decorated_after_the_last_annotation() {
        // a Location decoration, a float type, and a function with a float add, an integer add and a float multiply
        let m = module(&[
            &[OP_DECORATE, 9, 30, 0],
            &[OP_TYPE_FLOAT, 2, 32],
            &[OP_FUNCTION, 3, 4, 0, 5],
            &[OP_FADD, 2, 10, 6, 7],
            &[OP_IADD, 8, 11, 6, 7],
            &[OP_FMUL, 2, 12, 10, 7],
            &[OP_FUNCTION_END],
        ]);
        let out = spirv_exact_arithmetic(&m).unwrap_or_default();
        assert_eq!(
            listing(&out),
            [
                alloc::vec![OP_DECORATE, 9, 30, 0],
                alloc::vec![OP_DECORATE, 10, DEC_NO_CONTRACTION],
                alloc::vec![OP_DECORATE, 12, DEC_NO_CONTRACTION],
                alloc::vec![OP_TYPE_FLOAT, 2, 32],
                alloc::vec![OP_FUNCTION, 3, 4, 0, 5],
                alloc::vec![OP_FADD, 2, 10, 6, 7],
                alloc::vec![OP_IADD, 8, 11, 6, 7],
                alloc::vec![OP_FMUL, 2, 12, 10, 7],
                alloc::vec![OP_FUNCTION_END],
            ]
        );
        // the header, id bound included, is the module's own: no id is minted
        assert_eq!(&out[..HEADER_WORDS * 4], &m[..HEADER_WORDS * 4]);
    }

    #[test]
    fn a_result_already_precise_is_not_decorated_twice() {
        let m = module(&[
            &[OP_DECORATE, 10, DEC_NO_CONTRACTION],
            &[OP_TYPE_FLOAT, 2, 32],
            &[OP_FUNCTION, 3, 4, 0, 5],
            &[OP_FADD, 2, 10, 6, 7],
            &[OP_FMUL, 2, 12, 10, 7],
            &[OP_FUNCTION_END],
        ]);
        let out = spirv_exact_arithmetic(&m).unwrap_or_default();
        let decorations: Vec<Vec<u32>> = listing(&out).into_iter().filter(|i| i[0] == OP_DECORATE).collect();
        assert_eq!(decorations, [alloc::vec![OP_DECORATE, 10, DEC_NO_CONTRACTION], alloc::vec![OP_DECORATE, 12, DEC_NO_CONTRACTION]]);
        // and a second pass over its own output adds nothing
        assert_eq!(spirv_exact_arithmetic(&out).unwrap_or_default(), out);
    }

    #[test]
    fn a_module_without_annotations_is_decorated_before_its_first_type() {
        let m = module(&[&[OP_TYPE_FLOAT, 2, 32], &[OP_FUNCTION, 3, 4, 0, 5], &[OP_FADD, 2, 10, 6, 7], &[OP_FUNCTION_END]]);
        let out = spirv_exact_arithmetic(&m).unwrap_or_default();
        assert_eq!(listing(&out)[0], [OP_DECORATE, 10, DEC_NO_CONTRACTION]);
        assert_eq!(listing(&out)[1], [OP_TYPE_FLOAT, 2, 32]);
    }

    #[test]
    fn a_module_with_no_float_arithmetic_is_unchanged() {
        let m = module(&[&[OP_TYPE_FLOAT, 2, 32], &[OP_FUNCTION, 3, 4, 0, 5], &[OP_IADD, 8, 11, 6, 7], &[OP_FUNCTION_END]]);
        assert_eq!(spirv_exact_arithmetic(&m).unwrap_or_default(), m);
    }

    #[test]
    fn a_broken_stream_is_refused() {
        let good = module(&[&[OP_TYPE_FLOAT, 2, 32], &[OP_FUNCTION, 3, 4, 0, 5], &[OP_FADD, 2, 10, 6, 7], &[OP_FUNCTION_END]]);
        assert_eq!(spirv_exact_arithmetic(&good[..good.len() - 1]), None, "not whole words");
        assert_eq!(spirv_exact_arithmetic(&good[..16]), None, "shorter than a header");
        // an instruction of zero words would never advance
        let mut zero = good.clone();
        zero[HEADER_WORDS * 4..HEADER_WORDS * 4 + 4].copy_from_slice(&OP_TYPE_FLOAT.to_le_bytes());
        assert_eq!(spirv_exact_arithmetic(&zero), None, "a zero-length instruction");
        // an instruction that claims more words than the module holds
        let mut long = good.clone();
        let last = long.len() - 4;
        long[last..].copy_from_slice(&((9u32 << 16) | OP_FUNCTION_END).to_le_bytes());
        assert_eq!(spirv_exact_arithmetic(&long), None, "an instruction past the end");
        // arithmetic with neither an annotation nor a type to stand before
        let bare = module(&[&[OP_FUNCTION, 3, 4, 0, 5], &[OP_FADD, 2, 10, 6, 7], &[OP_FUNCTION_END]]);
        assert_eq!(spirv_exact_arithmetic(&bare), None, "nowhere to decorate");
    }

    #[test]
    fn the_pragma_is_found_anywhere_in_a_source() {
        assert!(source_wants_exact_arithmetic("#version 460 core\nvoid main() {}\n#pragma cx_exact_arithmetic\n"));
        assert!(!source_wants_exact_arithmetic("#version 460 core\nvoid main() {}\n"));
    }
}
