//! What the parser refuses, bounds and hands on. That it reads as it always has is the C# table's to say
//! (`MdlOracle.SelfCheck`); here is what a table of answers does not see.

use super::tangents::{tangents, Source};
use super::*;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

/// Answers every question with one hint and keeps what was asked.
#[derive(Default)]
struct Asked {
    hint: i32,
    named: Vec<Vec<u8>>,
    asked: Vec<Vec<u8>>,
    stop_at_named: bool,
    stop_at_hint: bool,
}

impl Host for Asked {
    fn named(&mut self, model: &Model, b: &Budget) -> Result<(), Stop> {
        assert!(self.asked.is_empty(), "the materials are named before any is asked for");
        self.named.extend(model.materials(b)?.map(<[u8]>::to_vec));
        if self.stop_at_named { Err(Stop::Host) } else { Ok(()) }
    }

    fn hint(&mut self, material: &[u8]) -> Result<i32, Stop> {
        self.asked.push(material.to_vec());
        if self.stop_at_hint { Err(Stop::Host) } else { Ok(self.hint) }
    }
}

fn asked(file: &[u8], host: &mut Asked) -> (Result<Model, Stop>, Tally) {
    parse(file, host, &budget(file.len()))
}

fn play(file: &[u8]) -> (Result<Model, Stop>, Tally) {
    asked(file, &mut Asked::default())
}

fn text(nodes: &str) -> Vec<u8> {
    alloc::format!("newmodel M\nbeginmodelgeom M\nnode dummy Root\nparent NULL\nendnode\n{nodes}endmodelgeom M\ndonemodel M\n")
        .into_bytes()
}

const QUAD: &str = " bitmap Wall\n verts 4\n 0 0 0\n 1 0 0\n 1 1 0\n 0 1 0\n tverts 4\n 0 0 0\n 1 0 0\n 1 1 0\n 2 0 0\n \
                    faces 2\n 0 1 2 1 0 1 2 5\n 0 2 3 1 0 2 3 6\n";

fn quad(fields: &str) -> Vec<u8> {
    text(&alloc::format!("node trimesh Part\n parent Root\n{QUAD}{fields}endnode\n"))
}

/// A compiled file of one node, with `poke` at its node block.
fn compiled(kind: i32, poke: impl Fn(&mut Vec<u8>, usize)) -> Vec<u8> {
    let node = 0xe8;
    let mut m = vec![0u8; node + 0x2ac];
    put(&mut m, 0x48, node as i32);
    m[0x6c] = 2;
    put(&mut m, node + 0x6c, kind);
    for o in [0x21c, 0x22c, 0x234, 0x238, 0x23c, 0x240, 0x244, 0x248, 0x258, 0x260] {
        put(&mut m, node + o, -1);
    }
    poke(&mut m, node);
    let mut file = vec![0; 4];
    file.extend((m.len() as i32).to_le_bytes());
    file.extend(0i32.to_le_bytes());
    file.extend(m);
    file
}

fn put(m: &mut [u8], at: usize, v: i32) {
    m[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn a_text_mesh_is_welded_and_its_materials_asked_for() {
    let mut host = Asked { hint: 2, ..Asked::default() };
    let (model, tally) = asked(&quad(""), &mut host);
    let model = model.unwrap();
    let mesh = model.nodes[1].mesh.as_ref().unwrap();
    // the two corners the triangles share disagree on handedness and are split
    assert_eq!((mesh.positions.len(), mesh.tangents.len(), mesh.uv[0].len()), (6, 6, 6));
    assert_eq!(mesh.indices.len(), 6);
    assert_eq!((host.named, host.asked), (vec![b"wall".to_vec()], vec![b"wall".to_vec()]));
    assert_eq!(tally, Tally::default());
    assert_eq!(play(&quad("")).1.hint_misses, 1, "a hint of 0 is a miss");
}

#[test]
fn an_answer_that_fails_ends_the_parse() {
    for host in [&mut Asked { stop_at_named: true, ..Asked::default() }, &mut Asked { stop_at_hint: true, ..Asked::default() }] {
        assert_eq!(asked(&quad(""), host).0.unwrap_err(), Stop::Host);
    }
}

#[test]
fn what_is_no_model_is_refused_in_words() {
    assert_eq!(play(&[0; 11]).0.unwrap_err().to_string(), "shorter than a model header");
    let mut cut = compiled(1, |_, _| {});
    cut.truncate(200);
    assert!(play(&cut).0.unwrap_err().to_string().starts_with("wrapper claims "));
}

#[test]
fn an_index_no_array_has_ends_the_parse_and_a_wrong_one_is_counted() {
    let far = |v: &str| {
        let mesh = QUAD.replace("0 2 3 1 0", &alloc::format!("0 2 {v} 1 0"));
        play(&text(&alloc::format!("node trimesh Part\n parent Root\n{mesh}endnode\n")))
    };
    assert_eq!(far("2147483647").0.unwrap_err(), Stop::Index);
    let (model, tally) = far("77");
    assert!(model.is_ok() && tally.out_of_range > 0);
    assert!(far("-5").1.out_of_range > 0);
}

/// Every group of a mesh may be the same bytes: the file is small and what it decodes to is not.
#[test]
#[cfg_attr(miri, ignore = "a quarter of a gigabyte")]
fn a_small_file_that_decodes_to_too_much_is_refused() {
    const GROUPS: usize = 20_000;
    let mut file = compiled(0x21, |m, n| {
        m.extend(core::iter::repeat_n(60_000i32.to_le_bytes(), GROUPS).flatten());
        m.extend(core::iter::repeat_n([0; 4], GROUPS).flatten());
        let sizes = n as i32 + 0x2ac;
        for (at, v) in [(0x204, sizes), (0x208, GROUPS as i32), (0x210, sizes + 4 * GROUPS as i32), (0x214, GROUPS as i32)] {
            put(m, n + at, v);
        }
        m[n + 0x230] = 3;
        put(m, n + 0x22c, 0);
    });
    file.extend(vec![0; 120_000]);
    file[8..12].copy_from_slice(&120_000i32.to_le_bytes());
    assert_eq!(play(&file).0.unwrap_err(), Stop::Budget);
}

#[test]
fn a_long_chain_of_parents_needs_no_stack() {
    let links = if cfg!(miri) { 60 } else { 20_000 };
    let mut nodes = String::new();
    for i in 0..links {
        let parent = if i == 0 { "Root".to_string() } else { alloc::format!("n{}", i - 1) };
        nodes += &alloc::format!("node dummy n{i}\nparent {parent}\nendnode\n");
    }
    let model = play(&text(&nodes)).0.unwrap();
    assert!(model.nodes.len() > links.min(200) && model.nodes.len() <= links + 1);
    let ring = "node dummy a\nparent b\nendnode\nnode dummy b\nparent a\nendnode\n";
    assert!(play(&text(ring)).0.is_ok());
}

/// Any bytes get an answer: the damage of a generator, over text and compiled files, and nothing but noise.
#[test]
fn damaged_files_get_an_answer() {
    let skin = QUAD.replace("faces", "weights 4\n Root 1\n Root 0.5 Part 0.5\n Part 1\n Root 1\n faces");
    let anim = "newanim walk M\n length 1\n event 0.5 hit\nnode dummy Part\n positionkey 2\n 0 1 2 3\n 1 2 3 4\nendnode\ndoneanim walk M\n";
    let seeds = [
        quad(" renderhint NormalTangents\n"),
        text(&alloc::format!("node skin Part\n parent Root\n{skin}endnode\n{anim}")),
        text("node aabb Part\n parent Root\n aabb 0 0 0 1 1 1 -1\n 0 0 0 1 1 1 0\n 0 0 0 1 1 1 1\nendnode\n"),
        compiled(0x21, |_, _| {}),
        compiled(0x3e1, |m, n| (0x70..0x2ac).step_by(4).for_each(|o| put(m, n + o, 64 + o as i32))),
        compiled(0x3e1, |m, n| (0x70..0x2ac).step_by(4).for_each(|o| put(m, n + o, 2))),
    ];
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |below: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) % below as u64) as usize
    };
    let odd = [0, 1, 2, 3, 64, 255, 65_535, -1, -4, i32::MAX, i32::MIN, 0x4000_0000];
    for _ in 0..if cfg!(miri) { 12 } else { 60_000 } {
        let mut file = seeds[next(seeds.len())].clone();
        for _ in 0..=next(6) {
            let at = next(file.len() - 4);
            match next(4) {
                0 => file[at] = next(256) as u8,
                1 => put(&mut file, at & !3, odd[next(odd.len())]),
                2 => file[at] = b" \t\n\r0-.e9"[next(9)],
                _ => file.truncate(16 + next(file.len() - 15)),
            }
            if file.len() < 24 {
                break;
            }
        }
        let b = budget(file.len());
        let (answer, tally) = parse(&file, &mut Asked { hint: next(4) as i32, ..Asked::default() }, &b);
        let accepted = answer.is_ok();
        let block = pack::pack(answer, tally, &b);
        assert_eq!((block[0] != 0, block[1..5] == tally.out_of_range.to_le_bytes()), (accepted, true));
    }
}

#[test]
fn a_block_says_a_refusal_in_words() {
    let block = pack::pack(Err(Stop::Budget), Tally { out_of_range: 3, hint_misses: 4 }, &Budget::new(0, 0));
    let words = Stop::Budget.to_string();
    assert_eq!(block[..9], [0, 3, 0, 0, 0, 4, 0, 0, 0]);
    assert_eq!((&block[9..13], &block[13..]), (&(words.len() as u32).to_le_bytes()[..], words.as_bytes()));
}

#[test]
fn tangents_of_nothing_are_none_and_wrong_indices_are_counted() {
    let (mut tally, b) = (Tally::default(), Budget::endless());
    let empty = Source { positions: &[], normals: &[], uv: &[], indices: &[], one_side: false };
    assert!(tangents(empty, &mut tally, &b).unwrap().is_none());
    let wrong = Source { positions: &[[0.0; 3]], normals: &[[0.0; 3]], uv: &[[0.0; 2]], indices: &[0, u32::MAX, 9], one_side: false };
    assert_eq!(tangents(wrong, &mut tally, &b).unwrap().unwrap().tangents.len(), 1);
    assert!(tally.out_of_range > 0);
}

/// A `sscanf` takes the longest prefix that is a number and ends at the first field that is none, and a NUL ends the
/// line for every scan: the engine's buffers are C strings, and a scan that went on past one never came back.
#[test]
fn a_field_reads_as_sscanf_reads_it() {
    let floats = [("x", 42.0, 42.0), ("1.5abc", 9.0, 1.5), ("1.#INF", 9.0, 1.0), ("1e", 9.0, 1.0), ("2e2", 9.0, 200.0)];
    for (w, old, read) in floats {
        assert_eq!(lex::float(w.as_bytes(), old), read, "{w}");
    }
    for (w, read) in [("3.7", 3), ("tRuE", 1), ("maybe", 9)] {
        assert_eq!(lex::int(w.as_bytes(), 9), read, "{w}");
    }
    assert!(lex::yes(b"yes", true) && !lex::yes(b"yes", false), "no word for a flag leaves it as it was");
    assert_eq!(lex::vec3(b"1 x 3", [7.0, 8.0, 9.0]), [1.0, 8.0, 9.0], "nothing is read past what does not convert");
    assert_eq!((lex::word(b"a\0b", 0), lex::word(b"a\0b", 1)), (&b"a"[..], &b""[..]));
}

/// A compiled mesh of three vertices with these faces, and these index lists as (place, count) in `CORNERS`.
fn drawn(faces: &[[u16; 3]], lists: &[(i32, i32)]) -> Mesh {
    const CORNERS: [u16; 7] = [2, 0, 1, 0, 3, 2, 1];
    let mut file = compiled(0x21, |m, n| {
        let at = m.len() as i32;
        for f in faces {
            m.extend([0; 0x1a]);
            m.extend(f.iter().flat_map(|c| c.to_le_bytes()));
        }
        let sizes = m.len() as i32;
        m.extend(lists.iter().flat_map(|l| l.1.to_le_bytes()));
        m.extend(lists.iter().flat_map(|l| (36 + l.0).to_le_bytes()));
        let n_lists = lists.len() as i32;
        for (o, v) in [(0x78, at), (0x7c, faces.len() as i32), (0x204, sizes), (0x208, n_lists), (0x210, sizes + 4 * n_lists), (0x214, n_lists)] {
            put(m, n + o, v);
        }
        m[n + 0x230] = 3;
        put(m, n + 0x22c, 0);
    });
    file.extend([0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().flat_map(|v| v.to_le_bytes()));
    file.extend(CORNERS.iter().flat_map(|c| c.to_le_bytes()));
    let raw = 36 + 2 * CORNERS.len() as i32;
    file[8..12].copy_from_slice(&raw.to_le_bytes());
    *play(&file).0.unwrap().nodes.pop().unwrap().mesh.unwrap()
}

#[test]
fn a_face_or_an_index_past_the_vertices_is_dropped() {
    let faces = [[0, 1, 2], [0, 1, 99]];
    let m = drawn(&faces, &[]);
    assert_eq!(m.faces.iter().map(|f| f.v).collect::<Vec<_>>(), [[0, 1, 2]]);
    assert_eq!(drawn(&faces, &[(0, 3)]).indices[..], [2, 0, 1], "an order that is good stays, also where the faces have another");
    assert_eq!(drawn(&faces, &[(0, 6)]).indices[..], [0, 1, 2], "the one list a mesh draws with falls back to its faces");
    let two = drawn(&faces, &[(0, 7), (0, 6)]);
    assert_eq!((&two.indices[..], &two.groups[1][..]), (&[2, 0, 1][..], &[2, 0, 1][..]), "one of several keeps its whole triangles");
    assert_eq!(drawn(&[], &[(0, 6)]).indices[..], [2, 0, 1], "without faces only the broken triangle goes");
    assert!(drawn(&[], &[(6, 3)]).indices.is_empty(), "nothing good and no faces is nothing to draw");
}

/// Numbers at the edges of a float, held to the standard library's reading of them.
#[test]
fn a_number_reads_as_the_standard_library_reads_it() {
    let long = "123456789012345678901234567890";
    for w in ["0", "-0", "1.5", "-.25", "16777217", "0.1", "3.4028236e38", "1e-45", "7e-46", "8388608.5", "1e39", long] {
        assert_eq!(lex::float(w.as_bytes(), 7.0).to_bits(), w.parse::<f32>().unwrap().to_bits(), "{w}");
    }
}

/// The answer with `steps` to search with, and how many are left.
fn with_steps(file: &[u8], steps: u64) -> (Result<Model, Stop>, u64) {
    let b = Budget::new(DECODE_BYTES_FLOOR, steps);
    let (answer, _) = parse(file, &mut Asked::default(), &b);
    (answer, b.left().1)
}

/// The steps a file takes that is accepted: the last one allowed is allowed, and one less ends the parse.
fn steps_of(what: &str, file: &[u8]) -> i64 {
    let (answer, left) = with_steps(file, u64::MAX);
    assert!(answer.is_ok(), "{what}: {answer:?}");
    let took = u64::MAX - left;
    assert!(with_steps(file, took).0.is_ok(), "{what}");
    assert_eq!(with_steps(file, took - 1).0.err(), Some(Stop::Steps), "{what}");
    took as i64
}

fn part(kind: &str, body: &str) -> Vec<u8> {
    text(&alloc::format!("node {kind} Part\n parent Root\n{body}endnode\n"))
}

const FLAT: &str = "0 0 0\n1 0 0\n0 1 0\n";

/// Corners 0, 2i+1 and 2i+2: no two faces have an edge in common.
fn star(n: usize) -> String {
    fan(n, " normals 3\n0 0 1\n0 0 1\n0 0 1\n", 0, "")
}

/// The same with its faces in `group`, and `last` one more face.
fn fan(n: usize, normals: &str, group: i32, last: &str) -> String {
    let faces: String = (0..n).map(|i| alloc::format!("0 {} {} {group}\n", 2 * i + 1, 2 * i + 2)).collect();
    let corners: String = (0..=2 * n).map(|i| alloc::format!("{i} {} 0\n", i * i)).collect();
    alloc::format!(" verts {}\n{corners}{normals} faces {}\n{faces}{last}", 2 * n + 1, n + last.lines().count())
}

/// `n` faces of one group that all turn away from the one large face that makes their normals, so that each has a normal
/// of its own and all of these are one sum. It has `frames`.
fn one_sum(n: usize, frames: usize) -> Vec<u8> {
    let verts = alloc::format!("{FLAT}999 0 0\n0 999 0\n");
    let small = "0 1 2 1\n".repeat(n - 1);
    part("animmesh", &alloc::format!(" verts 5\n{verts} faces {n}\n{small}0 4 3 1\n animverts {}\n{}", 5 * frames, verts.repeat(frames)))
}

/// `n` faces that have an edge in common, behind `n` at either end of it that do not have it.
fn edge(n: usize) -> String {
    let faces = "0 2 3\n".repeat(n) + &"1 2 3\n".repeat(n) + &"0 1 2\n".repeat(n);
    alloc::format!(" verts 4\n{FLAT}0 0 1\n normals 4\n0 0 1\n0 0 1\n0 0 1\n0 0 1\n faces {}\n{faces}", 3 * n)
}

/// A mesh of `n` vertices that all want one seat of the weld's table, also when it has grown for them.
fn one_seat(n: usize) -> String {
    let hash = |x: u32| table::hash([0, (x as f32).to_bits(), 0, 0, 0, 0, 1f32.to_bits()].into_iter());
    let of = (1u32..).filter(|x| hash(*x).is_multiple_of(4 * n as u32)).take(n / 3 * 3);
    let verts: String = of.map(|x| alloc::format!("{x} 0 0\n")).collect();
    let faces: String = (0..n / 3).map(|i| alloc::format!("{} {} {}\n", i * 3, i * 3 + 1, i * 3 + 2)).collect();
    alloc::format!(" verts {n}\n{verts} normals {n}\n{} faces {}\n{faces}", "0 0 1\n".repeat(n), n / 3)
}

fn events(n: usize) -> Vec<u8> {
    [&text("")[..], b"newanim a M\n", " event 1 a\n".repeat(n).as_bytes(), b"doneanim a M\n"].concat()
}

/// A root with `n` children of one name, and `n` nodes more whose parent is the first of them.
fn first_of_many(n: usize) -> Vec<u8> {
    let kids = "node dummy a\n parent Root\nendnode\n".repeat(n);
    text(&(kids + &"node dummy b\n parent a\nendnode\n".repeat(n)))
}

/// `n` nodes of one name, and behind them `n` whose parent has another.
fn late_twins(n: usize) -> Vec<u8> {
    let twins = "node dummy Twin\n parent Root\nendnode\n".repeat(n);
    let late = "node dummy Late\n parent Twin2\nendnode\n".repeat(n);
    text(&(twins + "node dummy Twin2\n parent Root\nendnode\n" + &late))
}

/// Two chains of `n` nodes, whose links bear the same names in both.
fn chain_of_twins(n: usize) -> Vec<u8> {
    let mut nodes = String::new();
    for side in ["a", "b"] {
        nodes += &alloc::format!("node dummy {side}0\n parent Root\nendnode\n");
        for i in 1..n {
            nodes += &alloc::format!("node dummy {side}{i}\n parent {side}{}\nendnode\nnode dummy t{i}\n parent {side}{i}\nendnode\n", i - 1);
        }
    }
    text(&nodes)
}

/// What is found at once costs no look at all that lies beside it: twice the file is twice the steps, and a little more
/// where something is put in order.
#[test]
#[cfg_attr(miri, ignore = "counts the steps of safe code, which are the same there, and takes many to tell the shapes apart")]
fn a_large_model_costs_what_it_holds() {
    const N: usize = 96;
    type Make = fn(usize) -> Vec<u8>;
    let large: [(&str, Make); 8] = [
        ("a parent that is the first of many children", first_of_many),
        ("a parent looked for among nodes of one name", late_twins),
        ("nodes of one name that hang from each other", |n| chain_of_twins(n / 2)),
        ("the neighbours of faces that all meet at one corner", |n| part("trimesh", &star(n))),
        ("a neighbour looked for behind faces that have no such edge", |n| part("trimesh", &edge(n))),
        ("a walkmesh whose faces touch at one corner", |n| part("aabb", &star(n))),
        ("a walkmesh of faces with a corner twice", |n| {
            part("aabb", &alloc::format!(" verts 3\n{FLAT} faces {n}\n{}", "0 0 1\n".repeat(n)))
        }),
        ("the frames of a fan in one group, a face of which has a corner that is not there", |n| {
            let frames = "1 2 3\n".repeat(2 * (2 * n + 1));
            part("animmesh", &alloc::format!("{} animverts {}\n{frames}", fan(n, "", 1, "0 1 9999 1\n"), 2 * (2 * n + 1)))
        }),
    ];
    let hold = |what: &str, steps: &dyn Fn(usize) -> i64| {
        let more = steps(2 * N) - 2 * steps(N);
        assert!(more < (N * N) as i64, "{what}: {more} steps");
    };
    for (what, make) in large {
        hold(what, &|n| steps_of(what, &make(n)));
    }
    // to find these normals takes the square of the faces, but to work them out in one frame more does not
    let what = "the normals of a frame of a fan in one group";
    hold(what, &|n| steps_of(what, &one_sum(n, 2)) - steps_of(what, &one_sum(n, 1)));
}

/// A compiled file: a plain root with these children, and behind it what `build` makes of the block.
fn nodes_of(build: impl Fn(&mut Vec<u8>) -> Vec<i32>) -> Vec<u8> {
    compiled(1, |m, n| {
        let kids = build(m);
        let list = m.len() as i32;
        put(m, n + 0x48, list);
        put(m, n + 0x4c, kids.len() as i32);
        m.extend(kids.iter().flat_map(|k| k.to_le_bytes()));
    })
}

/// `n` animations, the roots of which all have one list of `n` children, each of them the model's own root.
fn one_list_of_children(n: usize) -> Vec<u8> {
    compiled(1, |m, root| {
        let kids = m.len();
        m.extend(core::iter::repeat_n((root as i32).to_le_bytes(), n).flatten());
        let first = m.len();
        for i in 0..n {
            let at = first + i * (0xc0 + 0x70);
            m.resize(at + 0xc0 + 0x70, 0);
            put(m, at + 0x48, at as i32 + 0xc0);
            put(m, at + 0xc0 + 0x48, kids as i32);
            put(m, at + 0xc0 + 0x4c, n as i32);
        }
        let list = m.len() as i32;
        m.extend((0..n).flat_map(|i| ((first + i * (0xc0 + 0x70)) as i32).to_le_bytes()));
        put(m, 0x78, list);
        put(m, 0x7c, n as i32);
    })
}

/// `n` walkmeshes that all have one tree of `n` nodes.
fn one_walkmesh_tree(n: usize) -> Vec<u8> {
    nodes_of(|m| {
        let tree = m.len();
        m.resize(tree + n * 0x28, 0);
        for i in 1..n {
            put(m, tree + (i - 1) / 2 * 0x28 + 0x18 + (i - 1) % 2 * 4, (tree + i * 0x28) as i32);
        }
        let first = m.len();
        for i in 0..n {
            let at = first + i * 0x2ac;
            m.resize(at + 0x2ac, 0);
            put(m, at + 0x6c, 0x221);
            put(m, at + 0x270, tree as i32);
        }
        (0..n).map(|i| (first + i * 0x2ac) as i32).collect()
    })
}

/// `n` nodes whose offsets want one seat of the table that knows them.
fn far_apart(n: usize) -> Vec<u8> {
    nodes_of(|m| {
        let first = m.len();
        m.resize(first + n * 1024, 0);
        (0..n).map(|i| (first + i * 1024) as i32).collect()
    })
}

/// Each search that looks through all of something the file repeats: twice as much of it is four times the steps, for
/// they are counted where they are taken. What only grows with the file falls out of the difference.
#[test]
#[cfg_attr(miri, ignore = "counts the steps of safe code, which are the same there, and takes many to tell the shapes apart")]
fn a_model_made_to_be_searched_is_refused() {
    const N: usize = 96;
    type Make = fn(usize) -> Vec<u8>;
    let searches: [(&str, Make, usize); 7] = [
        ("faces that all turn away from the one large face that makes their normals", |n| {
            let small = "0 1 2 1\n".repeat(n - 1);
            part("trimesh", &alloc::format!(" verts 5\n{FLAT}999 0 0\n0 999 0\n faces {n}\n{small}0 4 3 1\n"))
        }, 10),
        ("the same in two frames, where no two faces have the same groups", |n| {
            let small: String = (1..n).map(|i| alloc::format!("0 1 2 {}\n", 2 * i + 1)).collect();
            let verts = alloc::format!("{FLAT}999 0 0\n0 999 0\n");
            part("animmesh", &alloc::format!(" verts 5\n{verts} faces {n}\n{small}0 4 3 1\n animverts 10\n{verts}{verts}"))
        }, (1 + 2) * 10),
        ("vertices that want one seat of the weld's table", |n| part("trimesh", &one_seat(2 * n)), 2),
        ("events before one time", events, 1),
        ("animations whose nodes share a list of children", one_list_of_children, 16),
        ("walkmeshes that share a tree", one_walkmesh_tree, 80),
        ("nodes that want one seat of the table of those seen", far_apart, 1),
    ];
    for (what, make, each) in searches {
        let more = steps_of(what, &make(2 * N)) - 2 * steps_of(what, &make(N));
        // `each` a pair, and some off for lists that grow by doubling
        let least = (2 * each * N * N) as i64 * 3 / 4;
        assert!(more >= least, "{what}: {more} steps, expected {least}");
    }
}

/// A file can be made whose things all have one hash, too: each that turns out to be another one was looked up in vain.
#[test]
fn things_of_one_hash_are_paid_for() {
    const N: usize = if cfg!(miri) { 8 } else { 100 };
    let b = Budget::new(1 << 20, u64::MAX);
    let mut t = table::Table::default();
    for n in 0..N {
        let mut looked = 0;
        let seat = t.find(7, &b, |other| {
            looked += 1;
            assert!(other < n);
            Ok(false)
        });
        assert_eq!(looked, n);
        t.add(7, seat.unwrap().unwrap_err(), &b).unwrap();
    }
    assert_eq!(t.find(7, &b, |other| Ok(other == N / 2)).unwrap(), Ok(N / 2), "also after the table has grown");
    let took = u64::MAX - b.left().1;
    assert!(took >= 256 * (N * (N - 1) / 2) as u64, "{took} steps");
}

/// `w` times `w` vertices with the triangles between them, one digit a coordinate.
fn grid(w: usize) -> String {
    let verts: String = (0..w * w).map(|i| alloc::format!("{} {} 0\n", i % w % 10, i / w % 10)).collect();
    let cell = |i: usize| alloc::format!("{i} {} {} 1 0 0 0 3\n{i} {} {} 1 0 0 0 3\n", i + 1, i + w + 1, i + w + 1, i + w);
    let faces: String = (0..w * w).filter(|i| i % w + 1 < w && i / w + 1 < w).map(cell).collect();
    alloc::format!(" verts {}\n{verts} faces {}\n{faces}", w * w, 2 * (w - 1) * (w - 1))
}

/// What an exporter writes has half as much room again as it takes, and so has the same at any size: the shapes that take
/// the most for their bytes.
#[test]
#[cfg_attr(miri, ignore = "sizes, and nothing of the memory they lie in")]
fn what_an_exporter_writes_has_room() {
    let took = |what: &str, file: &[u8]| {
        let b = Budget::endless();
        let (m, t) = parse(file, &mut Asked { hint: 3, ..Asked::default() }, &b);
        assert!(m.is_ok(), "{what}");
        pack::pack(m, t, &b);
        (u64::MAX - b.left().0, u64::MAX - b.left().1)
    };
    let plain = grid(30);
    let frames = "1 2 3\n".repeat(900 * 20);
    let mut moving = text("");
    for i in 0..20 {
        moving.extend(alloc::format!("newanim a{i} M\n length 1\n").bytes());
        (0..50).for_each(|n| moving.extend(alloc::format!("node trimesh n{n}\n parent Root\nendnode\n").bytes()));
        moving.extend(b"doneanim a M\n");
    }
    let shapes = [
        ("a mesh", part("trimesh", &plain)),
        ("a walkmesh", part("aabb", &plain)),
        ("a morphing mesh", part("animmesh", &alloc::format!("{plain} animverts 18000\n{frames}"))),
        ("animations that repeat every mesh", moving),
    ];
    for (what, file) in shapes {
        let ((bytes, steps), size) = (took(what, &file), file.len() as u64);
        assert!(bytes * 3 / 2 <= size * DECODE_BYTES_PER_INPUT_BYTE, "{what}: {} bytes a byte", bytes / size);
        assert!(steps * 3 / 2 <= size * STEPS_PER_INPUT_BYTE, "{what}: {} steps a byte", steps / size);
    }
    // as many nodes as a file may have, each a small mesh, are short of the floor
    const NODES: u64 = 512;
    let small: String = (0..NODES).map(|i| alloc::format!("node trimesh p{i}\n parent Root\n{QUAD}endnode\n")).collect();
    let (bytes, steps) = took("small meshes", &text(&small));
    let all = (1 << 16) / NODES * 3 / 2;
    assert!(bytes * all <= DECODE_BYTES_FLOOR && steps * all <= STEPS_FLOOR, "{} MB, {steps} steps", bytes * all >> 20);
}

/// The normals of all frames are refused for their size before the first is worked out.
#[test]
#[cfg_attr(miri, ignore = "eleven thousand lines of text to read, and no unsafe code of its own")]
fn frames_that_will_not_fit_are_refused_before_the_work() {
    let faces = "0 0 0\n".repeat(5000);
    let frames = "1 2 3\n".repeat(6000);
    let file = part("animmesh", &alloc::format!(" verts 1\n0 0 0\n animverts 6000\n{frames} faces 5000\n{faces}"));
    let b = budget(file.len());
    assert_eq!(parse(&file, &mut Asked::default(), &b).0.err(), Some(Stop::Budget));
    // a normal for each corner of each face: there was room for those of a frame, and of many more
    let frame = (3 * 5000 * size_of::<Vec3>()) as u64;
    assert!(b.left().0 > 1000 * frame, "{} bytes left", b.left().0);
}

/// The host looks a material up by its name in tables of its own, which no list of the model pays for.
#[test]
fn a_question_to_the_host_is_paid_for() {
    const N: usize = if cfg!(miri) { 2 } else { 32 };
    let meshes = |bitmap: &str| {
        let one = alloc::format!("node trimesh part\n parent Root\n{bitmap} verts 3\n{FLAT} tverts 1\n0 0 0\n faces 1\n0 1 2 1\nendnode\n");
        text(&one.repeat(N))
    };
    let more = steps_of("meshes with a material", &meshes(" bitmap skin\n")) - steps_of("meshes with none", &meshes(""));
    assert!(more >= 500 * N as i64, "{more} steps for {N} questions");
}

/// A sheet of eight by eight in the plane `z`, tilted by `tilt` along x, one unit on a side.
fn sheet(name: &str, bitmap: &str, fields: &str, z: f32, tilt: f32) -> String {
    let verts: String = (0..81).map(|i| {
        let (x, y) = ((i % 9) as f32 / 8.0, (i / 9) as f32 / 8.0);
        alloc::format!("{x} {y} {}\n", z + tilt * x)
    }).collect();
    let faces: String = (0..64).map(|i| {
        let a = i / 8 * 9 + i % 8;
        alloc::format!("{a} {} {} 1 0 0 0 0\n{} {} {} 1 0 0 0 0\n", a + 1, a + 9, a + 1, a + 10, a + 9)
    }).collect();
    alloc::format!("node trimesh {name}\n parent Root\n bitmap {bitmap}\n{fields} verts 81\n{verts} faces 128\n{faces}endnode\n")
}

/// The least room of the vertices of each mesh, infinite for one that has none.
fn rooms(nodes: &str) -> Vec<f32> {
    let model = play(&text(nodes)).0.unwrap();
    let least = |m: &Mesh| m.room.as_ref().map_or(f32::INFINITY, |r| {
        assert_eq!(r.len(), m.positions.len());
        r.iter().copied().fold(f32::INFINITY, f32::min)
    });
    model.nodes.iter().filter_map(|n| n.mesh.as_deref()).map(least).collect()
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a == b || (a - b).abs() < 1e-5)
}

#[test]
fn a_surface_has_half_the_way_to_the_one_it_lies_on() {
    let wood = sheet("Wood", "wood", "", 0.0, 0.0);
    let found = rooms(&(wood.clone() + &sheet("Bark", "bark", "", 0.006, 0.0)));
    assert!(near(&found, &[0.003, 0.003]), "{found:?}");
    let found = rooms(&(wood.clone() + &sheet("Bark", "bark", "", 0.0005, 0.0)));
    assert!(near(&found, &[0.001, 0.001]), "nearer than what a vertex may always move: {found:?}");
    // the bark's own units are half the model's: 0.003 up and 0.003 there
    let found = rooms(&(wood.clone() + &sheet("Bark", "bark", " scale 2\n", 0.003, 0.0)));
    assert!(near(&found, &[0.003, 0.0015]), "{found:?}");
    let found = rooms(&(wood + &sheet("Bark", "bark", " position 0 0 0.006\n", 0.0, 0.0)));
    assert!(near(&found, &[0.003, 0.003]), "it is moved there by its node: {found:?}");
}

#[test]
fn a_surface_has_room_where_nothing_shows_through() {
    const FREE: [f32; 2] = [f32::INFINITY; 2];
    let wood = sheet("Wood", "wood", "", 0.0, 0.0);
    let beside = |other: String| rooms(&(wood.clone() + &other));
    assert_eq!(beside(sheet("Same", "WOOD", "", 0.006, 0.0)), FREE, "one material shows through itself unseen");
    assert_eq!(beside(sheet("Far", "bark", "", 0.5, 0.0)), FREE, "no level moves a surface that far");
    assert_eq!(beside(sheet("Back", "bark", " orientation 1 0 0 3.1415927\n position 0 1 0.006\n", 0.0, 0.0)), FREE, "back to back");
    assert_eq!(beside(sheet("Steep", "bark", "", -0.5, 3.0)), FREE, "one that crosses it");
    assert_eq!(beside(sheet("Hidden", "bark", " render 0\n", 0.006, 0.0)), FREE, "one that is not drawn");
}

/// Ten thousand sheets in one place: each look meets them all.
#[test]
#[cfg_attr(miri, ignore = "minutes of arithmetic, and no unsafe code of its own")]
fn a_model_made_to_be_looked_through_goes_without_room() {
    let one = |i: usize| alloc::format!(
        "node trimesh n{i}\n parent Root\n bitmap m{}\n verts 3\n{FLAT} faces 1\n0 1 2 1 0 0 0 0\nendnode\n", i % 2,
    );
    let found = rooms(&(0..10_000).map(one).collect::<String>());
    assert!(found.len() == 10_000 && found.iter().all(|r| r.is_infinite()));
    assert!(rooms(&(0..100).map(one).collect::<String>()).iter().all(|r| *r == 0.001), "a hundred are no trouble");
}
