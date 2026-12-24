//! The Color tab's owner against a real folder.

#[cfg(test)]
mod cases {
    use cx_core::alloy::pass::grade::{P_CONTRAST, P_SATURATION, SIDE};
    use cx_core::alloy::pass::lut::TEXEL_BYTES;

    use super::super::*;

    /// The owner is one global: its tests take turns, each on a folder of its own.
    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            reset_for_test();
            let d = std::env::temp_dir().join(format!("cx-color-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            open_files(&d.to_string_lossy());
            Self(d)
        }
        fn put(&self, file: &str, text: impl AsRef<[u8]>) {
            std::fs::create_dir_all(&self.0).unwrap();
            std::fs::write(self.0.join(file), text).unwrap();
            self.again();
        }
        fn again(&self) -> usize {
            open_files(&self.0.to_string_lossy())
        }
        fn text(&self, file: &str) -> String {
            std::fs::read_to_string(self.0.join(file)).unwrap()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            reset_for_test();
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn number(i: usize) -> f32 {
        let mut v = [0.0; grade::COUNT];
        view(&mut v);
        v[i]
    }

    fn ask(name: &str) -> Load<'_> {
        Load { name, raw: None, looked: false, start: None, strength: 1.0, sure: false, follow: false }
    }

    /// The first texel the look bakes to that is not black's: how the game would draw (1/32, 0, 0).
    fn baked() -> Vec<u8> {
        let mut out = Vec::new();
        with(|s| s.stale = true);
        assert!(bake(|d, t| {
            assert_eq!((d.size as usize, t.len()), (SIDE, SIDE.pow(3) * TEXEL_BYTES));
            out = t.clone();
        }));
        out
    }

    /// The timeline shows `look`.
    fn give(look: &Look, keyed: bool, moving: bool) {
        show(&LookDue { look, made: true, keyed, moving });
    }

    const SWAP: &str = "LUT_3D_SIZE 2\n0 0 0\n0 1 0\n0 0 1\n0 1 1\n1 0 0\n1 1 0\n1 0 1\n1 1 1\n";

    #[test]
    fn a_look_is_saved_opened_and_deleted_and_each_loss_is_asked_about() {
        let _t = TEST_LOCK.lock();
        let d = Dir::new("round");
        assert_eq!(save("Dusk over", false), DONE, "{}: the folder is made", said());
        assert!(set(P_CONTRAST, 40.0) && owned() && unfiled() && open_name().is_empty());
        assert_eq!((save("Dusk over", false), save("dusk_over", true)), (ASKS, DONE));
        assert_eq!((unfiled(), open_name().as_str()), (false, "dusk_over"));
        assert_eq!(found(0), Some(Found { name: "dusk_over".into(), file: "dusk_over.txt".into(), ours: true }));
        let kept = baked();

        set(P_CONTRAST, -40.0);
        assert!(open_name().is_empty() && baked() != kept);
        assert_eq!(load(&ask("dusk_over")), ASKS);
        assert_eq!(load(&Load { sure: true, ..ask("dusk_over") }), DONE, "{}", said());
        assert!(number(P_CONTRAST) == 40.0 && baked() == kept && !unfiled());

        // starting over and taking that back (the timeline hands in the look from before) leaves the saved look saved
        let (was, ..) = take_edit().unwrap();
        start_over();
        assert!(open_name().is_empty() && !unfiled());
        give(&was, false, false);
        assert!(!unfiled());
        assert_eq!(open_name(), "dusk_over");
        // on the timeline a look that opens takes one key's place, which an undo gives back: nothing to ask
        set(P_CONTRAST, 1.0);
        give(&take_edit().unwrap().0, true, false);
        assert!(keyed() && unfiled() && load(&ask("dusk_over")) == DONE);
        give(&was, false, false);

        assert_eq!((delete("dusk_over", false), delete("dusk_over", true), delete("dusk_over", true)), (ASKS, DONE, REFUSED));
        assert_eq!((d.again(), load(&Load { sure: true, ..ask("dusk_over") })), (0, NOT_HERE));
        for bad in ["", "../x", "none", "a_name_with_too_many"] {
            assert!(save(bad, true) == REFUSED && !said().is_empty(), "{bad}");
        }
    }

    #[test]
    fn files_made_elsewhere_open_as_a_start_and_are_left_alone() {
        let _t = TEST_LOCK.lock();
        let d = Dir::new("foreign");
        d.put("Swap.TXT", SWAP);
        d.put("notes.txt", "LUT notes");
        d.put("has.dots.txt", SWAP);
        std::fs::create_dir(d.0.join("folder.txt")).unwrap();
        assert_eq!(d.again(), 1);
        assert_eq!(found(0).map(|f| (f.name, f.ours)), Some(("swap".into(), false)));
        assert_eq!((delete("swap", true), save("swap", true), save("notes", true)), (REFUSED, REFUSED, REFUSED));
        assert_eq!((d.text("Swap.TXT").as_str(), d.text("notes.txt").as_str()), (SWAP, "LUT notes"));

        assert_eq!(load(&Load { strength: 0.5, ..ask("swap") }), DONE);
        assert!(start_name() == "swap" && number(P_BASE) == 50.0 && !unfiled() && open_name().is_empty());
        assert_eq!(save("swap", true), REFUSED, "a look cannot replace what it is made from: {}", said());
        set(P_SATURATION, -30.0);
        let kept = baked();
        assert_eq!(save("mine", false), DONE);
        start_over();
        assert!(start_name().is_empty() && !unfiled());
        assert_eq!(load(&ask("mine")), DONE, "{}", said());
        assert!(baked() == kept && start_name() == "swap" && number(P_SATURATION) == -30.0);

        // drawn at half strength by the game, a look opens as what is on screen: itself, half mixed in
        let held = d.text("mine.txt");
        let half = Load { raw: Some((held.as_bytes(), KIND_CUBE)), strength: 0.5, follow: true, ..ask("mine") };
        assert_eq!(load(&half), DONE);
        assert!(!owned() && start_name() == "mine" && number(P_BASE) == 50.0 && number(P_SATURATION) == 0.0);
        assert_eq!(load(&Load { strength: 1.0, ..half }), DONE);
        assert!(!owned() && start_name() == "swap" && number(P_SATURATION) == -30.0);

        // a file put in a look's place since the list was read is not deleted
        std::fs::write(d.0.join("mine.txt"), SWAP).unwrap();
        assert_eq!((delete("mine", true), d.text("mine.txt").as_str()), (REFUSED, SWAP));
        std::fs::write(d.0.join("mine.txt"), &held).unwrap();

        // the LUT it was made from changes: the look opens as it was saved, and says so
        let whole = d.text("mine.txt");
        d.put("Swap.TXT", SWAP.replace("0 1 0\n0 0 1", "0 0.5 0\n0 0 1"));
        assert_eq!(load(&ask("mine")), WANTS_START);
        assert_eq!(wanted(), "swap");
        assert_eq!(load(&Load { looked: true, ..ask("mine") }), DONE);
        assert!(start_name() == "mine" && number(P_SATURATION) == 0.0 && said().contains("made from swap"), "{}", said());
        // the shim finds the right one among the server's content
        let given = Load { looked: true, start: Some((SWAP.as_bytes(), KIND_CUBE)), ..ask("mine") };
        assert_eq!(load(&given), DONE);
        assert!(start_name() == "swap" && baked() == kept);

        // edited outside the game: what it holds now is what opens
        d.put("mine.txt", whole.replacen("TITLE", "TITLE \"x\"\nTITLE", 1));
        assert_eq!(load(&ask("mine")), DONE);
        assert!(start_name() == "mine" && said().contains("changed outside"), "{}", said());
        drop_start();
        assert!(start_name().is_empty());
        assert_eq!(load(&Load { sure: true, ..ask("mine") }), DONE);
        d.put("mine.txt", "LUT_3D_SIZE 2\n0 0 0\n");
        assert_eq!(load(&Load { sure: true, ..ask("mine") }), REFUSED);
        assert_eq!(start_name(), "mine", "a file that does not load changes nothing");
    }

    #[test]
    fn following_the_game_is_not_yet_the_players_look() {
        let _t = TEST_LOCK.lock();
        let _d = Dir::new("follow");
        let follow = Load { raw: Some((SWAP.as_bytes(), KIND_CUBE)), follow: true, strength: 0.75, ..ask("lut_area") };
        assert_eq!(load(&follow), DONE);
        assert!(!owned() && start_name() == "lut_area" && number(P_BASE) == 75.0);
        assert!(take_edit().is_some_and(|(_, made, _)| !made), "the timeline knows it, as no change of the player's");
        set(P_CONTRAST, 10.0);
        assert!(owned() && unfiled() && take_edit().is_some_and(|(_, made, _)| made));
        assert_eq!(load(&Load { raw: Some((b"junk", KIND_CUBE)), ..follow }), REFUSED);
        assert_eq!(save("kept", false), DONE);
        follow_none();
        assert!(!owned() && !unfiled() && start_name().is_empty() && found(0).is_some() && bake(|_, _| {}));
    }

    #[test]
    fn a_drag_is_one_change_and_what_changes_nothing_is_none() {
        let _t = TEST_LOCK.lock();
        let _d = Dir::new("undo");
        let change = || take_edit().map(|(_, _, n)| n);
        let _ = change();
        let drag = |v: f32| {
            set(P_CONTRAST, v);
            change().unwrap()
        };
        let first = drag(1.0);
        assert!((2..=20).all(|v| drag(v as f32) == first));
        set(P_SATURATION, 5.0);
        assert_eq!(change(), Some(first + 1));
        settle();
        set(P_SATURATION, 9.0);
        assert_eq!(change(), Some(first + 2));
        set(P_SATURATION, 9.0);
        assert_eq!(change(), None);
        reset(P_SATURATION);
        assert_eq!((change(), number(P_SATURATION)), (Some(first + 3), 0.0));

        let at = curve_add(2, 0.5, 0.7).unwrap();
        let placed = change();
        for i in 0..5 {
            assert!(curve_move(2, at, 0.4, 0.15 * i as f32));
        }
        assert!(curve_moved(2) && !curve_moved(0) && !curve_moved(9));
        let (mut p, mut line) = ([0.0; 16], [0.0; 5]);
        assert_eq!((curve_view(2, &mut p, &mut line), p[2], p[3], line[4]), (3, 0.4, 0.6, 1.0));
        assert_eq!(change(), placed, "placing a point and dragging it is one change");
        assert!(curve_add(9, 0.5, 0.5).is_none() && !curve_remove(2, 0) && curve_view(9, &mut p, &mut line) == 0);
        assert!(!preset(99) && change().is_none());
        curve_reset(2);
        assert!(!curve_moved(2) && change().is_some());
        curve_reset(2);
        assert_eq!(change(), None, "a straight curve made straight is no change");
    }

    #[test]
    fn the_timelines_look_is_shown_and_is_no_change() {
        let _t = TEST_LOCK.lock();
        let _d = Dir::new("shown");
        set(P_CONTRAST, 3.0);
        let (mut look, ..) = take_edit().unwrap();
        let side = || {
            let mut n = 0;
            bake(|d, _| n = d.size as usize).then_some(n)
        };
        assert_eq!(side(), Some(SIDE));
        look.recipe.set(P_CONTRAST, 30.0);
        give(&look, true, true);
        assert_eq!((side(), number(P_CONTRAST), take_edit().is_none()), (Some(SIDE_MOVING), 30.0, true));
        give(&look, true, true);
        assert_eq!(side(), None, "a look that stands is not baked again");
        give(&look, true, false);
        assert_eq!(side(), Some(SIDE), "but once more, whole, when the timeline stops");
        // part of two LUTs is no file's recipe
        let start = Start { name: "b".into(), sum: 2 };
        look.recipe.start = Some(Start { name: "a".into(), sum: 1 });
        look.others = vec![cx_core::alloy::pass::grade::mix::Other { start, base: None, amount: 50.0 }];
        give(&look, true, false);
        assert_eq!((start_name().as_str(), save("mixed", true)), ("a and b", REFUSED));
        drop_start();
        assert_eq!((start_name().as_str(), save("mixed", true)), ("", DONE));
    }

    #[test]
    fn a_bake_is_handed_out_once_a_change() {
        let _t = TEST_LOCK.lock();
        let _d = Dir::new("bake");
        let mut n = 0;
        let mut go = || {
            bake(|_, t| {
                n += 1;
                t.clear();
            })
        };
        assert!(go() && !go());
        set(P_CONTRAST, 5.0);
        assert!(go() && !go());
        set(P_CONTRAST, 5.0);
        assert!(!go());
        start_over();
        assert!(go());
        assert_eq!(n, 3);
    }

    #[test]
    fn a_file_is_read_by_name_as_it_is_now() {
        let _t = TEST_LOCK.lock();
        let d = Dir::new("read");
        let dir = d.0.to_string_lossy().into_owned();
        d.put("swap.txt", SWAP);
        d.put("notes.txt", "LUT notes");
        d.put("Upper.Txt", SWAP);
        assert_eq!(read_file(&dir, "swap").as_deref(), Some(SWAP.as_bytes()));
        assert_eq!(read_file(&dir, "upper").as_deref(), Some(SWAP.as_bytes()), "in whatever case it is written");
        for no in ["notes", "gone", "../read/swap", ""] {
            assert!(read_file(&dir, no).is_none(), "{no}");
        }
        assert!(read_file("", "swap").is_none());
    }
}
