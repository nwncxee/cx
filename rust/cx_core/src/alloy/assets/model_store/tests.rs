use super::*;

mod churn;

const NO_BUDGET: i64 = i64::MAX;

fn file(s: &mut ModelStore, name: &str) -> ModelId {
    let f = s.file(name.as_bytes(), b"", 100);
    assert_eq!(f.filing, Filing::Filed);
    f.id
}

/// Filed, and held by the caller alone.
fn hold(s: &mut ModelStore, name: &str) -> ModelId {
    file(s, name);
    s.take(name.as_bytes()).unwrap().id
}

#[test]
fn a_dead_id_never_names_the_next_model_of_its_place() {
    let mut s = ModelStore::with_last_gen(3);
    let mut dead = Vec::new();
    for turn in 0..10 {
        let id = hold(&mut s, "a");
        assert!(!dead.contains(&id), "turn {turn}: an id came twice");
        assert_eq!(s.release(id, 0), Released { victim: id, gave: Gave::Back });
        assert_eq!(s.evict(id), Some(ModelId::NONE));
        dead.push(id);
        for &d in &dead {
            assert!(!s.holds(d) && !s.add_ref(d) && s.refs(d) == -1 && s.evict(d).is_none() && !s.unchained(d));
            assert_eq!(s.release(d, 0), Released { victim: ModelId::NONE, gave: Gave::Nothing });
        }
    }
    assert_eq!((s.counts().worn, s.counts().evicted), (3, 10));
    // A clear kills ids as an eviction does
    let held = hold(&mut s, "b");
    s.clear();
    assert!(!s.holds(held) && s.resident() == 0);
    assert_ne!(hold(&mut s, "b"), held);
}

/// Every place gave out its last id: a model finds none, and what it had in the table by then goes again.
#[test]
fn a_store_out_of_ids_files_nothing_and_keeps_nothing_of_it() {
    let mut s = ModelStore::with_last_gen(1);
    for _ in 0..MAX_MODELS {
        let id = file(&mut s, "a");
        s.evict(id);
    }
    assert_eq!(s.counts().worn, MAX_MODELS as i64);
    for _ in 0..2 {
        let filed = s.file(b"a", b"", 100);
        assert_eq!((filed.filing, filed.id), (Filing::Full, ModelId::NONE));
        assert_eq!((s.resident(), s.find(b"a"), s.least_recent()), (0, ModelId::NONE, ModelId::NONE));
    }
}

#[test]
fn a_model_that_was_detached_goes_with_its_last_holder() {
    let mut s = ModelStore::new();
    let id = hold(&mut s, "a");
    assert_eq!(s.reload(b"a"), Some(ModelId::NONE));
    assert!(s.find(b"a").is_none() && s.holds(id));
    assert_eq!((s.ask(b"a"), s.counts().hits, s.counts().misses), (None, 0, 1));
    let next = hold(&mut s, "a");
    assert_eq!((s.ask(b"a").map(|h| h.id), s.counts().hits, s.counts().misses), (Some(next), 1, 1));
    assert_eq!(s.release(id, NO_BUDGET), Released { victim: id, gave: Gave::Back });
    s.evict(id);
    assert_eq!((s.holds(id), s.find(b"a")), (false, next));
    // One nobody holds is the caller's to evict at once, the read-ahead's own reference no holder
    file(&mut s, "b");
    let b = s.find(b"b");
    assert_eq!((s.reload(b"b"), s.reload(b"c"), s.counts().unasked), (Some(b), None, 1));
}

#[test]
fn a_supermodel_is_let_go_of_with_the_model_and_never_twice() {
    let mut s = ModelStore::new();
    let (a, b) = (hold(&mut s, "a"), hold(&mut s, "b"));
    assert_eq!(s.chain_begin(a, true), (Chain::Ask, 0));
    assert_eq!(s.chain_begin(a, true).0, Chain::Settled, "a chain that is being settled is not begun again");
    s.chain_end(0);
    assert_eq!((s.link(a, b), s.link(b, a)), (Link::Linked, Link::Cycle));
    assert_eq!(s.depth(a), 1);
    s.release(a, NO_BUDGET);
    assert_eq!(s.evict(a), Some(b));
    s.release(b, NO_BUDGET);
    assert_eq!(s.release(b, NO_BUDGET).gave, Gave::TooOften);

    // The supermodel was given back too often and left; the model in its slot is another
    let (c, d) = (hold(&mut s, "c"), hold(&mut s, "d"));
    assert_eq!(s.link(c, d), Link::Linked);
    s.release(d, NO_BUDGET);
    s.evict(d);
    let e = hold(&mut s, "e");
    assert_eq!(d.place(), e.place());
    assert_eq!((s.evict(c), s.refs(e)), (Some(ModelId::NONE), 1));
}

#[test]
fn a_supermodel_that_does_not_come_is_asked_for_three_times() {
    let mut s = ModelStore::new();
    let a = hold(&mut s, "a");
    for want in [Link::Missed, Link::Missed, Link::GaveUp] {
        assert!(s.unchained(a));
        assert_eq!(s.link(a, ModelId::NONE), want);
    }
    assert!(!s.unchained(a));
    assert_eq!((s.link(ModelId::NONE, a), s.counts().missing_supers), (Link::Gone, 3));
}

#[test]
fn a_chain_is_cut_at_its_most() {
    let mut s = ModelStore::new();
    let ids: Vec<ModelId> = (0..70).map(|i| hold(&mut s, &alloc::format!("m{i}"))).collect();
    let mut open = Vec::new();
    for &id in &ids {
        match s.chain_begin(id, true) {
            (Chain::Ask, slot) => open.push(slot),
            (what, _) => assert_eq!(what, Chain::TooDeep),
        }
    }
    assert_eq!((open.len(), s.counts().cycles), (64, 6));
    open.into_iter().for_each(|slot| s.chain_end(slot));
    s.chain_end(-1);
    s.chain_end(i32::MAX);
    assert_eq!(s.chain_begin(ids[0], false), (Chain::Settled, -1));
}

#[test]
fn a_read_ahead_nothing_asks_for_is_let_go_of_in_time() {
    let mut s = ModelStore::new();
    let (a, b) = (file(&mut s, "a"), file(&mut s, "b"));
    assert!(s.take(b"a").is_some());
    assert!(s.tick(NO_BUDGET));
    assert_eq!((s.retire(2), s.tick(NO_BUDGET), s.retire(2)), (None, true, Some(ModelId::NONE)));
    assert_eq!((s.refs(a), s.refs(b), s.counts().unasked, s.unasked()), (1, 0, 1, 0));
    assert!(!s.tick(NO_BUDGET) && s.tick(0));
    assert_eq!((s.over(100), s.over(99), s.least_recent()), (ModelId::NONE, b, b));
}

#[test]
fn the_module_edge_takes_the_last_name_first() {
    let mut s = ModelStore::new();
    let (a, b, c) = (hold(&mut s, "a"), hold(&mut s, "b"), hold(&mut s, "c"));
    s.release(a, NO_BUDGET);
    s.release(c, NO_BUDGET);
    let mut at = s.resident() as i32;
    assert_eq!(s.module_edge(&mut at), (Edge::Leaves, c));
    s.evict(c);
    assert_eq!(s.module_edge(&mut at), (Edge::Detached, ModelId::NONE));
    assert_eq!(s.module_edge(&mut at), (Edge::Leaves, a));
    s.evict(a);
    assert_eq!((s.module_edge(&mut at).0, s.resident(), s.holds(b)), (Edge::Done, 0, true));
    let mut wild = i32::MAX;
    assert_eq!(s.module_edge(&mut { wild.min(9) }).0, Edge::Done);
    wild = i32::MIN;
    assert_eq!(s.module_edge(&mut wild).0, Edge::Done);
}

#[test]
fn a_refusal_keeps_one_number_until_it_is_forgiven() {
    let mut s = ModelStore::new();
    let (a, b) = (s.refuse(b"a"), s.refuse(b"b"));
    assert_eq!((s.refuse(b"a"), s.refusal(b"b"), s.refusal(b"c"), s.refusals()), (a, b, -1, 2));
    assert_eq!((s.forgive(b"a"), s.forgive(b"a"), s.refuse(b"c")), (a, -1, a));
    s.forgive_all();
    assert_eq!((s.refusals(), s.refusal(b"b"), s.refuse(b"b")), (0, -1, 0));
}

#[test]
fn a_file_with_another_name_is_filed_under_the_one_asked_for() {
    let mut s = ModelStore::new();
    let f = s.file(b"a", b"B", -5);
    assert_eq!((f.filing, f.renamed, s.find(b"A"), s.bytes()), (Filing::Filed, 1, f.id, 0));
    assert_eq!(s.file(b"a", b"c", 1), Filed { id: ModelId::NONE, filing: Filing::Already, renamed: 0 });
    assert_eq!((s.file(b"d", b"D", 1).renamed, s.counts().renamed), (0, 1));
    // Whatever case it is filed or asked for in, it is one name
    let e = s.file(b"C_Wolf", b"", 1).id;
    s.file(b"c_a", b"", 1);
    s.file(b"ca", b"", 1);
    assert!([&b"c_wolf"[..], b"C_WOLF", b"c_Wolf"].iter().all(|n| s.find(n) == e));
    assert_eq!((s.find(b"c_wol"), s.find(b"c_wolf1"), s.find(b"")), (ModelId::NONE, ModelId::NONE, ModelId::NONE));
}
