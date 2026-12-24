//! What a small hostile model costs: a counting allocator round the parse of the files that once took gigabytes or
//! never came back.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use cx_core::formats::budget::Budget;
use cx_core::formats::mdl::{Host, Model, Stop, budget, pack::pack, parse};

struct Counting;

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
    /// The blocks a file could have sized until there is no memory for one; every later one is refused as well.
    static UNTIL_NONE: Cell<usize> = const { Cell::new(usize::MAX) };
}

/// Blocks smaller than this are a refusal's words and the like.
const SIZED: usize = 256;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        // what an allocator keeps beside a small block is most of it
        BYTES.with(|c| c.set(c.get() + (l.size() + 16).max(32)));
        if l.size() >= SIZED {
            let left = UNTIL_NONE.with(Cell::get);
            if left == 0 {
                return std::ptr::null_mut();
            }
            UNTIL_NONE.with(|c| c.set(left - 1));
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// All one of these may reserve, taken together and not at once.
const MOST: usize = 192 << 20;

struct Nobody;

impl Host for Nobody {
    fn named(&mut self, _: &Model, _: &Budget) -> Result<(), Stop> {
        Ok(())
    }
    fn hint(&mut self, _: &[u8]) -> Result<i32, Stop> {
        Ok(0)
    }
}

fn text(nodes: &str) -> Vec<u8> {
    format!("newmodel f\nbeginmodelgeom f\n{nodes}endmodelgeom\n").into_bytes()
}

fn put(m: &mut [u8], at: usize, v: i32) {
    m[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// A compiled model of a root and room for a second node and a list of children, with `fields` set in it.
fn compiled(fields: &[(usize, i32)]) -> Vec<u8> {
    let mut m = vec![0; KIDS + 64];
    put(&mut m, 0x48, ROOT as i32);
    put(&mut m, 0x4c, 2);
    m[0x6c] = 2;
    put(&mut m, ROOT + 0x6c, 1);
    fields.iter().for_each(|&(at, v)| put(&mut m, at, v));
    let mut file = vec![0; 12];
    put(&mut file, 4, m.len() as i32);
    file.extend(m);
    file
}

const ROOT: usize = 0xe8;
const CHILD: usize = ROOT + 0x70;
const KIDS: usize = CHILD + 0x70;

#[test]
fn a_hostile_file_costs_little() {
    let (root, child, kids) = (ROOT as i32, CHILD as i32, KIDS as i32);
    let mut chain = String::from("node dummy n0\nparent NULL\nendnode\n");
    (1..6000).for_each(|i| chain += &format!("node dummy n{i}\nparent n{}\nendnode\n", i - 1));
    let mesh = |kind: &str, line: &str| text(&format!("node {kind} m\nparent NULL\n{line}\nendnode\n"));
    let cases = [
        ("a NUL in an aabb line", mesh("aabb", "aabb 0 0 0 0 0 0 \0")),
        ("a node that is its own child", compiled(&[(ROOT + 0x48, kids), (ROOT + 0x4c, 1), (KIDS, root)])),
        (
            "a node its parent and itself name twice",
            compiled(&[
                (ROOT + 0x48, kids), (ROOT + 0x4c, 2), (KIDS, child), (KIDS + 4, child),
                (CHILD + 0x6c, 1), (CHILD + 0x48, kids), (CHILD + 0x4c, 2),
            ]),
        ),
        ("a deep aabb tree", mesh("aabb", &format!("aabb {}", "0 0 0 0 0 0 -1\n".repeat(4000)))),
        ("a deep chain of parents", text(&chain)),
        ("two thousand million tverts", mesh("trimesh", "tverts 2000000000")),
        ("a thousand million faces", mesh("trimesh", "faces 1000000000")),
        ("two thousand million weights", mesh("skin", "weights 2000000000")),
        (
            "counts whose bytes pass 32 bits",
            compiled(&[
                (ROOT + 0x6c, 0x21), (ROOT + 0x78, 0x40), (ROOT + 0x7c, 0x2000_0000), (ROOT + 0x54, 0x40),
                (ROOT + 0x58, 0x3000_0000), (ROOT + 0x60, 0x40), (ROOT + 0x64, 0x4000_0000), (0x78, 0x40), (0x7c, 0x4000_0000),
            ]),
        ),
    ];
    for (what, file) in cases {
        let before = BYTES.with(Cell::get);
        let b = budget(file.len());
        let (answer, tally) = parse(&file, &mut Nobody, &b);
        pack(answer, tally, &b);
        let took = BYTES.with(Cell::get) - before;
        assert!(took <= MOST, "{what}: {took} bytes for a file of {}", file.len());
    }
}

/// A compiled mesh node at `at`: no stream is there, and it has `verts` vertices.
fn mesh_node(m: &mut [u8], at: usize, kind: i32, verts: u8) {
    put(m, at + 0x6c, kind);
    for o in [0x21c, 0x22c, 0x234, 0x238, 0x23c, 0x240, 0x244, 0x248, 0x258, 0x260] {
        put(m, at + o, -1);
    }
    m[at + 0x230] = verts;
}

/// A compiled model of one node at [`ROOT`] and `more` behind it, `fields` set, and `raw` bytes of the other block.
fn one_node(node: impl Fn(&mut [u8]), more: &[i32], fields: &[(usize, i32)], raw: usize) -> Vec<u8> {
    let mut m = vec![0; MORE];
    put(&mut m, 0x48, ROOT as i32);
    m[0x6c] = 2;
    node(&mut m);
    fields.iter().for_each(|&(at, v)| put(&mut m, ROOT + at, v));
    m.extend(more.iter().flat_map(|v| v.to_le_bytes()));
    let mut file = vec![0; 12];
    put(&mut file, 4, m.len() as i32);
    put(&mut file, 8, raw as i32);
    file.extend(m);
    file.resize(file.len() + raw, 0);
    file
}

const MORE: usize = ROOT + 0x2ac;

/// Files that have more to them once they are read than their bytes, or that take room of their own while they are read.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let part = |kind: &str, lines: &str| text(&format!("node dummy r\nparent NULL\nendnode\nnode {kind} m\nparent r\n{lines}\nendnode\n"));
    let more = MORE as i32;
    let faces = "0 1 2 1 0 1 2 1\n".repeat(300);
    let verts = "verts 3\n0 0 0\n1 0 0\n0 1 0\ntverts 3\n0 0 0\n1 0 0\n0 1 0\n";
    let twins: String = (0..300).map(|i| format!("node dummy n{}\nparent n{}\nendnode\n", i % 100, i / 2)).collect();
    vec![
        ("groups that are one list of shorts", {
            let mut lists = vec![3000; 40];
            lists.extend([36; 40]);
            let at = [(0x22c, 0), (0x204, more), (0x208, 40), (0x210, more + 160), (0x214, 40)];
            one_node(|m| mesh_node(m, ROOT, 0x21, 3), &lists, &at, 6036)
        }),
        ("flares of one letter", {
            let mut names = vec![more; 3000];
            names[0] = i32::from_le_bytes(*b"a\0\0\0");
            one_node(|m| put(m, ROOT + 0x6c, 3), &names, &[(0xa4, more + 4), (0xa8, 2999)], 0)
        }),
        ("morph frames of one vertex", {
            one_node(|m| mesh_node(m, ROOT, 0xa1, 1), &[0; 9000], &[(0x298, more), (0x2a0, 3000), (0x29c, more), (0x2a4, 3000)], 0)
        }),
        ("names of no letters", part("light", "texturenames 3000\n")),
        ("lists of nothing", part("trimesh", &format!("vertexindices 3000\n{}", "0\n".repeat(3000)))),
        ("a list that ends where it says", part("trimesh", &format!("tverts\n{}endlist", " \n".repeat(3000)))),
        ("keys", part("dummy", &format!("positionkey\n0 0 0 0\n{}endlist", " \n".repeat(3000)))),
        ("controllers", one_node(|m| put(m, ROOT + 0x6c, 1), &[0; 9000], &[(0x54, more), (0x58, 3000)], 0)),
        ("a skin to repair", part("skin", &format!("{verts}weights 3\nr 1\nr 9\nr 9\nfaces 300\n{faces}"))),
        ("a mesh", part("trimesh", &format!("{verts}faces 300\n{faces}"))),
        ("a morphing mesh", part("animmesh", &format!("{verts}faces 30\n{}animverts 300\n{}", "0 1 2 1\n".repeat(30), "0 0 0\n".repeat(300)))),
        ("nodes", text(&format!("{twins}{}", "node skin\nendnode\n".repeat(300)))),
        ("an animation", {
            let anim = format!("newanim a m\n{}animroot n7\n{twins}doneanim\n", "event 0 a\n".repeat(300));
            [text("node dummy r\nparent NULL\nendnode\n"), anim.into_bytes()].concat()
        }),
    ]
}

/// The budget is what bounds a parse, so nothing may be taken beside it.
#[test]
fn whatever_a_parse_takes_is_charged() {
    for (what, file) in files() {
        let b = budget(file.len());
        let (all, before) = (b.left().0, BYTES.with(Cell::get));
        let (answer, tally) = parse(&file, &mut Nobody, &b);
        assert!(answer.is_ok(), "{what}: {answer:?}");
        pack(answer, tally, &b);
        let (took, charged) = (BYTES.with(Cell::get) - before, (all - b.left().0) as usize);
        assert!(took <= charged + BESIDE, "{what}: {took} bytes, and {charged} charged");
    }
}

/// Two or three small things no file sizes.
const BESIDE: usize = 1 << 10;

/// A list that finds no memory refuses the file. One that did not ask first would end the process, and this test with it.
#[test]
fn a_file_there_is_no_memory_for_is_refused() {
    for (what, file) in files() {
        let parse_with = |blocks: usize| {
            UNTIL_NONE.with(|c| c.set(blocks));
            let b = budget(file.len());
            let (answer, tally) = parse(&file, &mut Nobody, &b);
            let block = pack(answer, tally, &b);
            let left = UNTIL_NONE.with(|c| c.replace(usize::MAX));
            (block, blocks - left)
        };
        let (_, all) = parse_with(1 << 30);
        for blocks in (0..all).step_by((all / 40).max(1)) {
            let (block, _) = parse_with(blocks);
            let words = String::from_utf8_lossy(block.get(13..).unwrap_or_default());
            assert!(block.first() == Some(&0) && words.starts_with("OutOfMemory"), "{what}, {blocks} of {all}: {words}");
        }
    }
}

#[test]
fn a_thousand_flares_of_one_long_name_are_refused() {
    let (count, long) = (1000, 512 << 10);
    let (list, name) = (KIDS + 64, KIDS + 64 + count * 4);
    let mut file = compiled(&[(ROOT + 0x6c, 3), (ROOT + 0xa4, list as i32), (ROOT + 0xa8, count as i32)]);
    file.extend(std::iter::repeat_n((name as i32).to_le_bytes(), count).flatten());
    file.extend(std::iter::repeat_n(b'a', long));
    file.push(0);
    let size = file.len() as i32 - 12;
    put(&mut file, 4, size);
    let before = BYTES.with(Cell::get);
    let (answer, _) = parse(&file, &mut Nobody, &budget(file.len()));
    let took = BYTES.with(Cell::get) - before;
    assert_eq!(answer.err(), Some(Stop::Budget));
    assert!(took <= 300 << 20, "{took} bytes");
}
