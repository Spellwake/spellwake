use super::*;

#[test]
fn late_waiters_do_not_repeat_a_failed_foreground_takeover() {
    let gates = ReplayPublications::default();
    let key = (5, 9);
    let mut expired = gates.claim(key).ok().unwrap();
    let readers: Vec<_> = (0..12).map(|_| gates.claim(key).err().unwrap()).collect();
    expired.abandoned_background = true;
    drop(expired);

    // Model a quick failure during access renewal, before any other
    // original reader is scheduled. Each has the original wait handle.
    let retry = gates.after_wait(key, &readers[0]).expect("one takeover");
    drop(retry);
    for reader in &readers[1..] {
        assert!(gates.after_wait(key, reader).is_none());
    }
    // A genuinely new request may retry with fresh access.
    assert!(gates.enter(key.0, key.1).is_some());
}

#[test]
fn competing_readers_share_one_replacement_when_an_archive_worker_expires() {
    let gates = ReplayPublications::default();
    let key = (5, 9);
    let mut owner = gates.claim(key).ok().unwrap();
    let signal = gates.claim(key).err().unwrap();
    owner.abandoned_background = true;
    thread::scope(|scope| {
        let readers: Vec<_> = (0..12)
            .map(|_| scope.spawn(|| gates.enter(key.0, key.1).is_some()))
            .collect();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&signal) != readers.len() + 2 {
            assert!(
                Instant::now() < deadline,
                "readers failed to join original job"
            );
            thread::sleep(Duration::from_millis(1));
        }
        drop(owner);
        let attempts = readers
            .into_iter()
            .map(|reader| usize::from(reader.join().unwrap()))
            .sum::<usize>();
        assert_eq!(attempts, 1);
    });
    assert!(gates.active.lock().unwrap().is_empty());
}
