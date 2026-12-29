use super::*;

const MIB: i64 = 1 << 20;
/// As many readers of the store as there are workers.
const ANY: usize = usize::MAX;

fn ticket(lane: Lane, job: i32, mib: i64) -> Ticket {
    Ticket { bytes: mib * MIB, queue_bytes: mib * MIB, id: job as u32, revision: 0, job, device: 0, lane, store: 0 }
}

fn stored(lane: Lane, job: i32) -> Ticket {
    Ticket { store: 1, ..ticket(lane, job, 1) }
}

/// Offers, decodes and hands back.
fn decoded(w: &mut TexWork, t: Ticket) {
    w.offer(t);
    let got = w.start(true, ANY).unwrap();
    w.hand_back(got);
}

fn drained(w: &mut TexWork, now: i64) -> Vec<i32> {
    let mut jobs = Vec::new();
    for lane in LANES {
        while w.ready(lane, now).is_some() {
            let Some(t) = w.take(lane, now) else { break };
            jobs.push(t.job);
        }
    }
    jobs
}

#[test]
fn workers_take_panels_then_previews_then_whole_images() {
    let mut w = TexWork::new();
    for t in [ticket(Lane::Full, 1, 1), ticket(Lane::Fast, 2, 1), ticket(Lane::Urgent, 3, 1), ticket(Lane::Full, 4, 1)] {
        w.offer(t);
    }
    assert_eq!((w.in_flight(), w.fast_in_flight()), (4, 2));
    assert_eq!(core::iter::from_fn(|| w.start(false, ANY)).map(|t| t.job).collect::<Vec<_>>(), [3, 2, 1, 4]);
}

#[test]
fn a_world_lane_with_enough_decoded_waits_for_the_drain_and_a_panel_does_not() {
    let mut w = TexWork::new();
    decoded(&mut w, ticket(Lane::Full, 1, 32));
    decoded(&mut w, ticket(Lane::Urgent, 2, 500));
    w.offer(ticket(Lane::Full, 3, 1));
    assert_eq!(w.start(false, ANY), None);
    w.offer(ticket(Lane::Urgent, 4, 1));
    assert_eq!(w.start(false, ANY).unwrap().job, 4);
    assert_eq!(w.start(true, ANY).unwrap().job, 3, "while the loading screen holds there is room for four times as much");
}

#[test]
fn a_slot_waits_for_a_place_among_the_whole_images() {
    let mut w = TexWork::new();
    for k in 0..MAX_PENDING {
        assert!(w.room());
        w.offer(ticket(Lane::Full, k, 0));
    }
    w.wait(7, 2);
    assert_eq!((w.room(), w.next_waiting(), w.in_flight()), (false, None, MAX_PENDING + 1));
    let t = w.start(false, ANY).unwrap();
    w.hand_back(t);
    assert_eq!(w.next_waiting(), None, "decoded is not uploaded");
    w.begin_drain(false, false, 0, 10);
    assert!(w.ready(Lane::Full, 0).is_some() && w.take(Lane::Full, 0).is_some());
    assert_eq!((w.next_waiting(), w.next_waiting()), (Some(7), None));
}

#[test]
fn a_preferred_image_goes_ahead_and_the_rest_keep_their_order() {
    let mut w = TexWork::new();
    for k in 0..MAX_PENDING {
        w.offer(ticket(Lane::Full, k, 0));
    }
    for id in [5000, 5001, 5002, 5003] {
        w.wait(id, 0);
    }
    w.prefer(&[5002, 9, 4, 7777, 5000]);
    assert_eq!((0..4).map(|_| w.start(false, ANY).unwrap().job).collect::<Vec<_>>(), [4, 9, 0, 1]);
    let places: Vec<u32> = core::iter::from_fn(|| {
        w.begin_drain(true, false, 0, 1);
        let t = w.start(true, ANY)?;
        w.hand_back(t);
        w.take(Lane::Full, 0)?;
        w.next_waiting()
    })
    .take(4)
    .collect();
    assert_eq!(places, [5000, 5002, 5001, 5003]);
}

#[test]
fn a_preference_is_kept_for_what_comes_later_until_the_next_area() {
    let mut w = TexWork::new();
    w.prefer(&[8, 7]);
    for k in [1, 7, 2, 8] {
        w.offer(ticket(Lane::Full, k, 1));
        w.wait(k as u32, 0);
    }
    w.offer(ticket(Lane::Fast, 3, 1));
    w.offer(ticket(Lane::Fast, 7, 1));
    let started = |w: &mut TexWork| core::iter::from_fn(|| w.start(false, ANY)).map(|t| t.job).collect::<Vec<_>>();
    assert_eq!(started(&mut w), [3, 7, 7, 8, 1, 2], "previews come as they were asked for");
    assert_eq!([(); 4].map(|()| w.next_waiting()), [7, 8, 1, 2].map(Some));
    w.area_loads(true);
    for k in [1, 7] {
        w.offer(ticket(Lane::Full, k, 1));
    }
    assert_eq!(started(&mut w), [1, 7]);
}

#[test]
fn a_file_of_its_own_and_a_panel_do_not_wait_for_a_turn_at_the_store() {
    let mut w = TexWork::new();
    for t in [stored(Lane::Full, 1), stored(Lane::Full, 2), ticket(Lane::Full, 3, 1), stored(Lane::Full, 4), stored(Lane::Fast, 5)] {
        w.offer(t);
    }
    let start = |w: &mut TexWork| w.start(false, 2).map(|t| t.job);
    assert_eq!([(); 4].map(|()| start(&mut w)), [Some(5), Some(1), Some(3), None]);
    w.offer(stored(Lane::Urgent, 6));
    assert_eq!((start(&mut w), start(&mut w)), (Some(6), None));
    w.has_read(5);
    assert_eq!((start(&mut w), start(&mut w)), (Some(2), None), "it is still decoded, and out of the way");
    // a read that failed, and was never said to be over
    w.hand_back(stored(Lane::Full, 1));
    assert_eq!((start(&mut w), start(&mut w)), (Some(4), None));
}

#[test]
fn an_area_goes_by_the_loading_screens_rules_until_none_of_its_textures_waits() {
    let mut w = TexWork::new();
    w.area_loads(true);
    decoded(&mut w, ticket(Lane::Full, 1, 100));
    w.begin_drain(false, false, 0, 10);
    assert_eq!(w.area(), Area::Loads, "nothing waits, but more will");
    for k in [2, 3] {
        w.offer(ticket(Lane::Full, k, 1));
    }
    assert_eq!(w.start(false, ANY).unwrap().job, 2, "100 MiB wait, and play allows 32");
    w.area_loads(false);
    w.begin_drain(false, false, 0, 10);
    assert_eq!((w.area(), w.start(false, ANY).unwrap().job), (Area::Backlog, 3));
    w.offer(ticket(Lane::Full, 4, 1));
    w.begin_drain(false, false, 0, 10);
    assert!(w.loading());
    assert!(w.start(false, ANY).is_some());
    w.begin_drain(false, false, 0, 10);
    assert_eq!(w.area(), Area::Settled);
    w.area_loads(true);
    w.area_loads(false);
    assert!(!w.loading(), "an area with nothing to load");
}

/// Ticks of 100 ms from `from` on until there is something to say, and when that is.
fn said(w: &mut TexWork, from: i64) -> (i64, Stall) {
    (1..100).map(|k| from + k * 100).find_map(|now| Some((now, w.stalled(now)?))).expect("nothing in ten seconds")
}

#[test]
fn a_stall_is_told_of_once_and_so_is_its_end() {
    let mut w = TexWork::new();
    assert_eq!(w.stalled(1_000_000), None);
    for k in 1..=4 {
        w.offer(ticket(Lane::Full, k, 1));
    }
    decoded(&mut w, ticket(Lane::Urgent, 9, 1));
    let in_hand = w.start(false, ANY).unwrap();
    w.wait(5, 0);
    let (at, stall) = said(&mut w, 1_000_000);
    assert_eq!((at, stall), (1_003_000, Stall { ms: 3000, over: 0, waiting: 4, in_hand: 1, decoded: 1, moving: 0 }));
    assert!((0..50).all(|k| w.stalled(at + k * 100).is_none()), "once");
    w.hand_back(in_hand);
    w.publish(Landed { id: 1, note: -1, ..Landed::default() });
    assert!(w.next_landed().is_some());
    let over = w.stalled(1_008_000).unwrap();
    assert_eq!((over.over, over.ms), (1, 8000));
    // The next one is told of too, and a frame that took a minute is no part of it.
    assert_eq!(w.stalled(1_070_000), None);
    assert_eq!(said(&mut w, 1_070_000).0, 1_072_800);
}

#[test]
fn nothing_on_its_way_is_no_stall() {
    let mut w = TexWork::new();
    assert!((0..100).all(|k| w.stalled(k * 100).is_none()));
    decoded(&mut w, ticket(Lane::Full, 1, 1));
    assert!((100..125).all(|k| w.stalled(k * 100).is_none()), "none has come for 12 s, but none was asked for");
    w.begin_drain(false, false, 0, 10);
    assert_eq!(drained(&mut w, 0), [1]);
    assert!((125..200).all(|k| w.stalled(k * 100).is_none()));
}

#[test]
fn what_is_filed_is_counted_and_what_a_lost_device_drops_is_not() {
    let mut w = TexWork::new();
    w.publish(Landed { id: 1, note: -1, ..Landed::default() });
    w.publish(Landed { id: 2, failed: 1, note: -1, ..Landed::default() });
    assert_eq!(w.filed(), 0, "published is not filed");
    assert!(w.next_landed().is_some() && w.next_landed().is_some() && w.next_landed().is_none());
    assert_eq!(w.filed(), 2);
    w.publish(Landed { id: 3, note: -1, ..Landed::default() });
    decoded(&mut w, ticket(Lane::Full, 4, 1));
    w.offer(ticket(Lane::Full, 5, 1));
    let in_hand = w.start(true, ANY).unwrap();
    w.device_lost();
    w.hand_back(in_hand);
    assert_eq!((w.next_landed(), w.filed(), w.handed_back()), (None, 2, 1));
}

#[test]
fn a_drain_stops_at_its_bytes_and_its_time_but_takes_one() {
    let mut w = TexWork::new();
    for k in 0..4 {
        decoded(&mut w, ticket(Lane::Full, k, 5));
    }
    w.begin_drain(false, false, 0, 10);
    assert_eq!(drained(&mut w, 0), [0, 1, 2], "three make 15 of its 12 MiB");
    w.begin_drain(false, false, 100, 10);
    assert_eq!(drained(&mut w, 200), [3], "late, but alone");
    let f = w.flow();
    assert_eq!((f.pending, f.out_bytes), ([0; 3], [0; 3]));
}

#[test]
fn a_spent_drain_passes_a_world_lane_once_in_a_row() {
    let mut w = TexWork::new();
    decoded(&mut w, ticket(Lane::Full, 9, 1));
    for k in 0..3 {
        decoded(&mut w, ticket(Lane::Urgent, k, 1));
        w.begin_drain(false, false, 0, 10);
        assert_eq!(drained(&mut w, 10), if k == 1 { [k, 9].to_vec() } else { [k].to_vec() });
        assert_eq!(w.flow().yielded, [0, 0, i32::from(k == 0)]);
    }
}

#[test]
fn a_world_upload_asks_the_transfer_lane_for_room_once_it_holds_something() {
    let mut w = TexWork::new();
    for k in 0..2 {
        decoded(&mut w, ticket(Lane::Fast, k, 1));
    }
    decoded(&mut w, ticket(Lane::Urgent, 5, 1));
    w.begin_drain(false, true, 0, 10);
    assert_eq!(w.ready(Lane::Urgent, 0).unwrap().ask_room, 0);
    assert_eq!(w.ready(Lane::Fast, 0), Some(Ready { bytes: MIB, ask_room: 0 }));
    w.take(Lane::Fast, 0);
    assert_eq!(w.ready(Lane::Fast, 0).unwrap().ask_room, 1);
    let tag = w.next_tag();
    w.moves(tag, Moving::default());
    w.begin_drain(false, true, 0, 10);
    assert_eq!(w.ready(Lane::Fast, 0).unwrap().ask_room, 1);
}

#[test]
fn a_lost_device_takes_all_that_was_queued_with_it() {
    let mut w = TexWork::new();
    for (k, lane) in LANES.into_iter().enumerate() {
        decoded(&mut w, ticket(lane, k as i32, 1));
    }
    w.offer(ticket(Lane::Fast, 4, 1));
    let in_hand = w.start(true, ANY).unwrap();
    w.offer(ticket(Lane::Full, 5, 1));
    w.wait(9, 0);
    w.device_lost();
    assert_eq!((w.in_flight(), w.flow()), (0, Flow::default()));
    assert_eq!(core::iter::from_fn(|| w.next_dropped_job()).collect::<Vec<_>>(), [2, 5, 1, 0]);
    assert!(!w.hand_back(in_hand), "read for the lost device");
    assert_eq!(w.flow(), Flow::default());
    decoded(&mut w, ticket(Lane::Fast, 6, 1));
    assert_eq!(w.flow().pending, [0, 1, 0]);
}

#[test]
fn a_lost_device_takes_its_uploads_and_results_with_it() {
    let mut w = TexWork::new();
    w.last_tag = u32::MAX;
    assert_eq!(w.next_tag(), 1);
    let result = |note| Landed { note, ..Landed::default() };
    w.moves(1, Moving { result: result(4), ..Moving::default() });
    w.moves(2, Moving { result: result(5), ..Moving::default() });
    assert_eq!((w.moved(2).map(|m| m.result.note), w.moved(2)), (Some(5), None));
    assert_eq!(w.in_flight(), 1);
    w.publish(result(6));
    w.publish(result(-1));
    w.remint(3);
    w.device_lost();
    assert_eq!((w.next_landed(), w.moved(1), w.fast_in_flight()), (None, None, 0));
    assert_eq!([w.next_dropped(), w.next_dropped(), w.next_dropped()], [Some(6), Some(4), None]);
    assert_eq!(w.next_reminted(), None);
    w.remint(3);
    assert_eq!((w.next_reminted(), w.next_reminted()), (Some(3), None));
}

#[test]
fn a_lane_counts_what_its_results_hold_and_not_what_they_upload() {
    let mut w = TexWork::new();
    // a cut grid holds its whole sheet, and uploads one cell of it
    let grid = |lane, job| Ticket { bytes: MIB / 4, ..ticket(lane, job, 20) };
    for round in 0..8 {
        for lane in [Lane::Full, Lane::Fast] {
            (0..2).for_each(|k| w.offer(grid(lane, k)));
            let two = [w.start(false, ANY).unwrap(), w.start(false, ANY).unwrap()];
            assert!(two.into_iter().all(|t| w.hand_back(t)), "round {round}");
        }
        assert_eq!(w.flow().out_bytes, [0, 40 * MIB, 40 * MIB]);
        w.offer(ticket(Lane::Full, 9, 1));
        assert_eq!(w.start(false, ANY), None, "40 MiB wait in a lane that may hold 32");
        w.begin_drain(false, false, 0, 10);
        assert_eq!(drained(&mut w, 0).len(), 4);
        assert_eq!(w.flow().out_bytes, [0; 3], "an empty lane holds nothing");
        let last = w.start(false, ANY).unwrap();
        w.hand_back(last);
        w.begin_drain(false, false, 0, 10);
        assert_eq!(drained(&mut w, 0), [9]);
    }
}

#[test]
fn the_loading_screen_lets_each_world_lane_hold_more() {
    for (lane, still, held) in [(Lane::Fast, 64, 256), (Lane::Full, 32, 128)] {
        for (hold, cap) in [(false, still), (true, held)] {
            let mut w = TexWork::new();
            decoded(&mut w, ticket(lane, 1, cap - 1));
            w.offer(ticket(lane, 2, 1));
            let last = w.start(hold, ANY).expect("a MiB is left");
            w.hand_back(last);
            w.offer(ticket(lane, 3, 1));
            assert_eq!(w.start(hold, ANY), None, "{lane:?} holds {cap} MiB, hold {hold}");
        }
    }
}
