use super::*;

fn queue(j: &mut ModelJobs, name: &[u8], urgent: bool) -> i32 {
    let seat = j.rent();
    j.queue(seat, name, urgent);
    seat
}

#[test]
fn the_urgent_go_first_and_one_that_becomes_urgent_is_read_once() {
    let mut j = ModelJobs::new();
    let (a, b, c) = (queue(&mut j, b"a", false), queue(&mut j, b"b", false), queue(&mut j, b"c", true));
    for _ in 0..100 {
        assert_eq!(j.join(b"b", true), Some(b));
    }
    assert_eq!(j.entries(), 4, "a job asked for on every frame is queued once in each lane");
    assert_eq!([j.take(), j.take(), j.take(), j.take()], [Some(c), Some(b), Some(a), None]);
    assert!(!j.waits());
}

#[test]
fn an_old_entry_does_not_take_the_seats_next_job() {
    let mut j = ModelJobs::new();
    let a = queue(&mut j, b"a", false);
    queue(&mut j, b"z", false);
    j.join(b"a", true);
    assert_eq!(j.take(), Some(a));
    j.finish(a);
    assert_eq!(j.next_done(), Some(Done { seat: a, verdict: Verdict::File, urgent: 1 }));
    // The lane that waits still names the seat, ahead of z
    assert_eq!(queue(&mut j, b"b", false), a);
    assert_ne!(j.take(), Some(a), "z waited longer");
    assert_eq!(j.take(), Some(a));
}

#[test]
fn a_worker_keeps_its_job_over_a_module_edge_and_brings_it_back_stale() {
    let mut j = ModelJobs::new();
    let (taken, read, waits) = (queue(&mut j, b"a", false), queue(&mut j, b"b", true), queue(&mut j, b"c", false));
    assert_eq!((j.take(), j.take()), (Some(read), Some(taken)));
    j.finish(read);
    j.abandon();
    assert_eq!((j.used(taken), j.used(read), j.used(waits)), (true, false, false));
    assert_eq!((j.finished(), j.waits(), j.join(b"a", true)), (0, false, None));
    // Asked for again, it is read again, and a reload takes the new read back but not the old one
    let again = queue(&mut j, b"a", true);
    assert_ne!(again, taken);
    assert!(j.cancel(b"a"));
    j.finish(taken);
    assert_eq!(j.next_done().map(|d| d.verdict), Some(Verdict::Stale));
    assert_eq!((j.next_done(), j.seats()), (None, 0));
}

#[test]
fn a_reload_drops_what_waits_or_was_read_and_cancels_what_is_being_read() {
    let mut j = ModelJobs::new();
    assert!(!j.cancel(b"a"));
    let waits = queue(&mut j, b"a", false);
    assert!(j.cancel(b"a") && !j.used(waits));
    let read = queue(&mut j, b"a", false);
    assert_eq!(j.take(), Some(read));
    j.finish(read);
    assert!(j.cancel(b"a") && j.finished() == 0 && !j.used(read));
    let taken = queue(&mut j, b"a", false);
    j.take();
    assert!(j.cancel(b"a"));
    let next = queue(&mut j, b"a", false);
    j.finish(taken);
    assert_eq!(j.next_done(), Some(Done { seat: taken, verdict: Verdict::Cancelled, urgent: 0 }));
    assert_eq!(j.join(b"a", false), Some(next), "the old job took the new one's name with it");
}

#[test]
fn a_seat_that_is_nobodys_changes_nothing() {
    let mut j = ModelJobs::new();
    let a = queue(&mut j, b"a", true);
    for seat in [-1, 1, i32::MIN, i32::MAX] {
        j.finish(seat);
        assert!(!j.unread(seat) && !j.used(seat));
    }
    j.queue(-1, b"x", false);
    j.queue(9, b"x", false);
    j.finish(a);
    assert_eq!((j.finished(), j.read(), j.take()), (0, 0, Some(a)), "a job nobody took cannot come back");
    j.finish(a);
    j.finish(a);
    assert_eq!((j.finished(), j.read()), (1, 1));
}
