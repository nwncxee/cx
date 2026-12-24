//! What a small hostile model costs: a counting allocator round the parse of the files that once took gigabytes or
//! never came back.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use cx_core::formats::mdl::{Host, Model, Stop, pack::pack, parse};

struct Counting;

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        BYTES.with(|c| c.set(c.get() + l.size()));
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
    fn named(&mut self, _: &Model) -> Result<(), Stop> {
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
        let (answer, tally) = parse(&file, &mut Nobody);
        pack(answer, tally, file.len());
        let took = BYTES.with(Cell::get) - before;
        assert!(took <= MOST, "{what}: {took} bytes for a file of {}", file.len());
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
    let (answer, _) = parse(&file, &mut Nobody);
    let took = BYTES.with(Cell::get) - before;
    assert_eq!(answer.err(), Some(Stop::Budget));
    assert!(took <= 300 << 20, "{took} bytes");
}
