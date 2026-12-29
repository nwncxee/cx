use super::*;

const MIB: i64 = 1 << 20;

fn ticket(lane: Lane, job: i32, mib: i64) -> Ticket {
    Ticket { bytes: mib * MIB, queue_bytes: mib * MIB, id: job as u32, revision: 0, job, device: 0, lane }
}

/// Offers, decodes and hands back.
fn decoded(w: &mut TexWork, t: Ticket) {
    w.offer(t);
    let got = w.start(true).unwrap();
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
    assert_eq!(core::iter::from_fn(|| w.start(false)).map(|t| t.job).collect::<Vec<_>>(), [3, 2, 1, 4]);
}

#[test]
fn a_world_lane_with_enough_decoded_waits_for_the_drain_and_a_panel_does_not() {
    let mut w = TexWork::new();
    decoded(&mut w, ticket(Lane::Full, 1, 32));
    decoded(&mut w, ticket(Lane::Urgent, 2, 500));
    w.offer(ticket(Lane::Full, 3, 1));
    assert_eq!(w.start(false), None);
    w.offer(ticket(Lane::Urgent, 4, 1));
    assert_eq!(w.start(false).unwrap().job, 4);
    assert_eq!(w.start(true).unwrap().job, 3, "while the loading screen holds there is room for four times as much");
}

#[test]
fn a_slot_waits_for_a_place_among_the_whole_images() {
    let mut w = TexWork::new();
    for k in 0..MAX_PENDING {
        assert!(w.room());
        w.offer(ticket(Lane::Full, k, 0));
    }
    w.wait(7, 2);
    assert_eq!((w.room(), w.next_waiting(), w.in_flight()), (false, None, 129));
    let t = w.start(false).unwrap();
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
    for id in [500, 501, 502, 503] {
        w.wait(id, 0);
    }
    w.prefer(&[502, 9, 4, 777, 500]);
    assert_eq!((0..4).map(|_| w.start(false).unwrap().job).collect::<Vec<_>>(), [4, 9, 0, 1]);
    let places: Vec<u32> = core::iter::from_fn(|| {
        w.begin_drain(true, false, 0, 1);
        let t = w.start(true)?;
        w.hand_back(t);
        w.take(Lane::Full, 0)?;
        w.next_waiting()
    })
    .take(4)
    .collect();
    assert_eq!(places, [500, 502, 501, 503]);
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
    w.device_lost();
    assert_eq!((w.next_landed(), w.filed()), (None, 2));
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
    let in_hand = w.start(true).unwrap();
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
            let two = [w.start(false).unwrap(), w.start(false).unwrap()];
            assert!(two.into_iter().all(|t| w.hand_back(t)), "round {round}");
        }
        assert_eq!(w.flow().out_bytes, [0, 40 * MIB, 40 * MIB]);
        w.offer(ticket(Lane::Full, 9, 1));
        assert_eq!(w.start(false), None, "40 MiB wait in a lane that may hold 32");
        w.begin_drain(false, false, 0, 10);
        assert_eq!(drained(&mut w, 0).len(), 4);
        assert_eq!(w.flow().out_bytes, [0; 3], "an empty lane holds nothing");
        let last = w.start(false).unwrap();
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
            let last = w.start(hold).expect("a MiB is left");
            w.hand_back(last);
            w.offer(ticket(lane, 3, 1));
            assert_eq!(w.start(hold), None, "{lane:?} holds {cap} MiB, hold {hold}");
        }
    }
}
