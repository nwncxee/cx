//! The model parser where the machine has no memory: every allocation of a parse is made to fail in turn, from the first
//! look at the file to the block handed out. Each has to end in a refusal; one that did not ask would end the process,
//! and this test with it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;

use cx_core::formats::mdl_binary_write::*;
use cx_rs::formats::mdl::{cxrs_mdl_block_free, cxrs_mdl_blocks_live, cxrs_mdl_parse};

struct Failing;

thread_local! {
    /// Allocations until one fails, and whether those after it fail as well.
    static UNTIL: Cell<usize> = const { Cell::new(usize::MAX) };
    static STAYS: Cell<bool> = const { Cell::new(false) };
}

// a block that grows is a new allocation here: `realloc` is the default one, which asks `alloc`
unsafe impl GlobalAlloc for Failing {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let left = UNTIL.get();
        if left == 0 {
            if !STAYS.get() {
                UNTIL.set(usize::MAX);
            }
            return std::ptr::null_mut();
        }
        if left != usize::MAX {
            UNTIL.set(left - 1);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Failing = Failing;

unsafe extern "C" fn named(_: *mut c_void, _: *const u8, _: usize) -> i32 {
    0
}

/// Every material asks for tangents.
unsafe extern "C" fn hint(_: *mut c_void, _: *const u8, _: usize, hint: *mut i32) -> i32 {
    unsafe { hint.write(2) };
    0
}

/// The block of a parse, with the allocation `fail` failing and, where it `stays` so, all after it.
fn parse(file: &[u8], fail: usize, stays: bool) -> (Vec<u8>, usize) {
    let mut len = 0;
    STAYS.set(stays);
    UNTIL.set(fail);
    let block = unsafe { cxrs_mdl_parse(file.as_ptr(), file.len(), Some(named), Some(hint), std::ptr::null_mut(), &mut len) };
    let left = UNTIL.replace(usize::MAX);
    let bytes = unsafe { std::slice::from_raw_parts(block, len) }.to_vec();
    unsafe { cxrs_mdl_block_free(block, len) };
    (bytes, fail.wrapping_sub(left))
}

const VERTS: &str = "verts 4\n0 0 0\n1 0 0\n1 1 0\n0 1 0\ntverts 4\n0 0 0\n1 0 0\n1 1 0\n2 0 0\n";
const FACES: &str = "faces 3\n0 1 2 1 0 1 2 5\n0 2 3 1 0 2 3 6\n1 1 2 2 1 1 2 6\n";

fn text_nodes(anim: bool) -> String {
    let root = "node dummy Root\nparent NULL\npositionkey 2\n0 1 2 3\n1 2 3 4\nendnode\n";
    let mesh = |more: &str| format!("bitmap Wall\n{VERTS}{more}{FACES}");
    let nodes = [
        ("trimesh", mesh("tverts1\n0 0 0\n1 0 0\n1 1 0\n0 1 0\nendlist\ncolors 4\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n")),
        ("trimesh", mesh("normals 4\n0 0 1\n0 0 1\n0 0 1\n0 0 1\ntangents 4\n1 0 0 1\n1 0 0 1\n1 0 0 1\n1 0 0 1\n")),
        ("trimesh", "vertexindicescount 1\n3\nvertexindices 2\n3\n0\n1\n2\n0\nleftoverfaces 1\n1\nmirrorlist 3\n0\n1\n1\n".into()),
        ("skin", mesh("weights 4\nRoot 1\nRoot 0.5 Gone 0.5\nGone 9\nRoot 1\nqbone_ref_inv 1\n0 0 0 1\ntbone_ref_inv 1\n0 0 0\n")),
        ("danglymesh", mesh("constraints 4\n1\n2\n3\n4\ndisplacement 1\n")),
        ("animmesh", mesh("sampleperiod 1\nanimverts 8\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n0 0 1\n1 0 1\n1 1 1\n0 1 1\nanimtverts 4\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n")),
        ("aabb", mesh("aabb 0 0 0 1 1 1 -1\n0 0 0 1 1 1 0\n0 0 0 1 1 1 1\n")),
        ("light", "color 1 1 1\ntexturenames 2\nflare\nother\nflaresizes 2\n1\n2\nflarepositions 1\n1\nflarecolorshifts 1\n1 1 1\n".into()),
        ("emitter", "update Fountain\nrender Normal\nblend Lighten\ntexture spark\nchunkname bits\nbirthratekey 1\n0 5\n".into()),
        ("reference", "refmodel torch\n".into()),
        ("camera", "orientation 0 0 1 1\nscalebezierkey\n0 1 1 1\n1 1 1 1\nendlist\n".into()),
    ];
    let mut s = String::from(root);
    for (i, (kind, body)) in nodes.iter().enumerate() {
        s += &format!("node {kind} Part{i}\nparent {}\n{body}endnode\n", if i % 3 == 2 { "Part0" } else { "Root" });
    }
    if anim { s } else { s + "node trimesh Part0\nparent Part1\ntransparencyhint 2\nendnode\nnode dummy Lost\nparent Nobody\nendnode\n" }
}

fn text() -> Vec<u8> {
    let (tree, moving) = (text_nodes(false), text_nodes(true));
    format!(
        "newmodel M\nsetsupermodel M Super\nbeginmodelgeom M\n{tree}endmodelgeom M\nnewanim walk M\nanimroot Part0\nevent 1 hit\n\
         event 0.5 step\n{moving}doneanim walk M\nnewanim whole M\n{moving}doneanim whole M\ndonemodel M\n"
    )
    .into_bytes()
}

fn compiled() -> Vec<u8> {
    let mesh = MdlWriteMesh {
        textures: [b"wall".to_vec(), b"light".to_vec(), Vec::new()],
        material_name: b"stone".to_vec(),
        faces: vec![MdlWriteFace { v: [0, 1, 2], ..Default::default() }, MdlWriteFace { v: [2, 1, 0], ..Default::default() }],
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: [vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], vec![[0.5, 0.5]; 3], Vec::new(), Vec::new()],
        colors: vec![1, 2, 3],
        index_groups: vec![vec![0, 1, 2], vec![2, 1, 0]],
        leftover_faces: vec![0],
        ..Default::default()
    };
    let part = |name: &str, content_flags: u32| MdlWriteNode {
        name: name.as_bytes().to_vec(),
        content_flags,
        controllers: vec![
            MdlWriteController { ctl_type: 8, columns: 3, bezier: false, times: vec![0.0, 1.0], values: vec![0.5; 6] },
            MdlWriteController { ctl_type: 20, columns: 4, bezier: true, times: vec![0.0], values: vec![0.5; 12] },
        ],
        mesh: (content_flags & 0x20 != 0 && content_flags != NODE_TRIGGER).then(|| mesh.clone()),
        ..Default::default()
    };
    let worn = MdlWriteMesh { tangents: vec![[1.0, 0.0, 0.0, -1.0]; 3], ..mesh.clone() };
    let tree = |parts: Vec<MdlWriteNode>| {
        let mut all = vec![MdlWriteNode { children: (1..=parts.len()).collect(), ..part("root", NODE_DUMMY) }];
        all.extend(parts);
        all
    };
    let parts = || {
        vec![
            part("plain", NODE_TRIMESH),
            MdlWriteNode { mesh: Some(worn.clone()), ..part("worn", NODE_TRIMESH) },
            MdlWriteNode {
                skin: Some(MdlWriteSkin {
                    weights: vec![[1.0, 0.0, 0.0, 0.0], [9.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
                    bone_indices: vec![[0, -1, -1, -1]; 3],
                    bone_map: vec![0, -1],
                    qbone_ref_inv: vec![[0.0, 0.0, 0.0, 1.0]],
                    tbone_ref_inv: vec![[0.0; 3]],
                    bone_constant_indices: vec![0, 1],
                    ..Default::default()
                }),
                ..part("skin", NODE_SKIN)
            },
            MdlWriteNode {
                dangly: Some(MdlWriteDangly { constraints: vec![1.0; 3], ..Default::default() }),
                ..part("dangly", NODE_DANGLY)
            },
            MdlWriteNode {
                anim_mesh: Some(MdlWriteAnimMesh {
                    vert_frames: 2,
                    uv_frames: 2,
                    flat_verts: vec![[1.0; 3]; 6],
                    flat_uvs: vec![[0.5; 2]; 6],
                    ..Default::default()
                }),
                ..part("morph", NODE_ANIMMESH)
            },
            MdlWriteNode {
                aabb: Some(MdlWriteAabb {
                    nodes: vec![
                        MdlWriteAabbNode { left: 1, right: -1, face: -1, ..Default::default() },
                        MdlWriteAabbNode { left: -1, right: -1, ..Default::default() },
                    ],
                }),
                ..part("walk", NODE_AABB)
            },
            MdlWriteNode {
                light: Some(MdlWriteLight {
                    flare_sizes: vec![1.0; 2],
                    flare_positions: vec![1.0; 2],
                    flare_colors: vec![[1.0; 3]; 2],
                    flare_textures: vec![b"one".to_vec(), b"two".to_vec()],
                    ..Default::default()
                }),
                ..part("light", NODE_LIGHT)
            },
            MdlWriteNode {
                emitter: Some(MdlWriteEmitter {
                    update: b"Fountain".to_vec(),
                    render: b"Normal".to_vec(),
                    blend: b"Lighten".to_vec(),
                    texture: b"spark".to_vec(),
                    chunk_name: b"bits".to_vec(),
                    ..Default::default()
                }),
                ..part("emitter", NODE_EMITTER)
            },
            MdlWriteNode {
                reference: Some(MdlWriteReference { model: b"torch".to_vec(), reattachable: true }),
                ..part("ref", NODE_REFERENCE)
            },
            part("camera", NODE_CAMERA),
            part("trigger", NODE_TRIGGER),
        ]
    };
    let model = MdlWriteModel {
        stated_name: b"m".to_vec(),
        super_name: b"super".to_vec(),
        nodes: tree(parts()),
        anims: vec![MdlWriteAnim {
            name: b"walk".to_vec(),
            anim_root: b"root".to_vec(),
            events: vec![MdlWriteEvent { time: 0.4, name: b"hit".to_vec() }],
            nodes: tree(parts()),
            ..Default::default()
        }],
        ..Default::default()
    };
    serialize_mdl(&model).unwrap()
}

/// The words of a refusal, and none where there was no memory for them either.
fn words(block: &[u8]) -> &str {
    assert_ne!(block.first(), Some(&1), "the parse went on without what it asked for");
    std::str::from_utf8(block.get(13..).unwrap_or_default()).unwrap()
}

#[test]
fn a_parse_that_finds_no_memory_is_a_refusal_wherever_it_happens() {
    let (text, compiled) = (text(), compiled());
    let cut = &compiled[..200];
    let empty = &b"newmodel m\nbeginmodelgeom m\n"[..];
    // no more than a client's own number of blocks is live while the parses run: this is the only test here
    for (what, file, accepted) in [("text", &text[..], true), ("compiled", &compiled, true), ("cut", cut, false), ("empty", empty, false)] {
        let (whole, all) = parse(file, 1 << 40, true);
        assert_eq!(whole[0] != 0, accepted, "{what}: {}", String::from_utf8_lossy(&whole[13..whole.len().min(100)]));
        assert!(!accepted || all > 300, "{what}: {all} allocations");
        for fail in 0..all {
            if accepted {
                let (block, _) = parse(file, fail, false);
                assert!(words(&block).starts_with("OutOfMemory"), "{what}, allocation {fail} of {all}: {}", words(&block));
            }
            let (block, _) = parse(file, fail, true);
            assert!(block.is_empty(), "{what}, all from {fail} of {all}: {}", words(&block));
        }
    }
    assert_eq!(cxrs_mdl_blocks_live(), 0);
}

/// A material file: what there is no room for is left out, or there is no material.
#[test]
fn a_material_without_memory_is_a_short_one_or_none() {
    use cx_rs::formats::mtr::{cxrs_mtr_free, cxrs_mtr_parse, MtrView};
    let file = format!("texture0 wall\ncustomshadervs vs\n{}", "parameter float Roughness 0.5 1 2\n".repeat(40)).into_bytes();
    let parse = |fail: usize, stays: bool| {
        let mut out = std::mem::MaybeUninit::<MtrView>::uninit();
        STAYS.set(stays);
        UNTIL.set(fail);
        let m = unsafe { cxrs_mtr_parse(file.as_ptr(), file.len(), out.as_mut_ptr()) };
        let left = UNTIL.replace(usize::MAX);
        let kept = (!m.is_null()).then(|| unsafe { ((*m).params.len(), (*m).cut_short) });
        unsafe { cxrs_mtr_free(m) };
        (kept, fail.wrapping_sub(left))
    };
    let (whole, asked) = parse(usize::MAX - 1, false);
    assert_eq!(whole, Some((40, false)));
    assert!(asked > 4, "{asked} allocations");
    for fail in 0..asked {
        for stays in [false, true] {
            match parse(fail, stays).0 {
                Some((params, short)) => assert!(short && params < 40, "allocation {fail}: {params} lines, short {short}"),
                None => assert!(stays || fail >= asked - 2, "allocation {fail}"),
            }
        }
    }
}

/// The content rows, at every place a larger table or pool finds no memory: the row or its lanes are refused, what was there
/// stays, and with memory again there is room.
#[test]
fn a_row_without_memory_is_refused_and_asked_for_again() {
    use cx_core::alloy::db::content_rows::{Override, Uniform};
    use cx_host::services::alloy::content_table::Table;
    let lanes = |n: i32| (0..n).map(|lane| Uniform { name: &[], kind: 0, lane });
    let refused = |fail: usize, f: &mut dyn FnMut() -> bool| {
        STAYS.set(false);
        UNTIL.set(fail);
        let took = f();
        let failed = UNTIL.replace(usize::MAX) == usize::MAX;
        (took, failed)
    };
    let mut failures = 0;
    for fail in 0.. {
        let t = Table::new();
        (0..256).for_each(|r| assert_eq!(t.with(|t| t.alloc(1, r + 1)), Ok(r as i32)));
        let (took, failed) = refused(fail, &mut || t.with(|t| t.alloc(1, 900)).is_ok());
        assert_eq!(took, !failed, "allocation {fail}");
        assert_eq!((t.with(|t| t.find(1, 7)), t.with(|t| t.used())), (Some(6), 256 + took as i32));
        if !failed {
            break;
        }
        failures += 1;
        assert_eq!(t.with(|t| t.alloc(1, 900)), Ok(256));
    }
    assert!(failures > 10, "{failures} places");
    let t = Table::new();
    t.with(|t| t.alloc(1, 0)).unwrap();
    let mut fill = || t.with(|t| t.fill(0, None, None, None, lanes(900), core::iter::empty::<Override>())) == cx_core::alloy::db::content_table::Fill::Filled;
    assert_eq!(refused(0, &mut fill), (false, true));
    assert_eq!((t.with(|t| t.row(0).unwrap().lanes), t.with(|t| t.spans().pool_top())), (0, 0));
    assert!(fill());
}
