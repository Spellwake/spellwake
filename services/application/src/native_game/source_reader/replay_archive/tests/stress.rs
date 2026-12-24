//! Archive codec, index and private-store limits. These fixtures do not grant
//! participant access or stand in for publication against the live repository.
use super::*;
use crate::{
    native_game::artifacts::NativeArtifactFailure,
    test_http::{Mock, Step},
};
use std::io::Write;

#[test]
fn bounded_page_encoding_preserves_exact_split_and_early_storage_failure() {
    let (projections, _) = projection_fixture::six_decks();
    let page = EncodedPage {
        version: REPLAY_SCHEMA.into(),
        game_id: id(1),
        context_id: id(2),
        perspective_seat_id: id(3),
        disclosure: "completed".into(),
        cuts: projections
            .into_iter()
            .map(|projection| EncodedCut {
                sequence: projection.snapshot().through_event_sequence.clone(),
                view_receipt_id: id(4),
                view_ref: artifact("view").try_into().unwrap(),
                event_id: id(5),
                event_ref: artifact("event").try_into().unwrap(),
                state_ref: artifact("state").try_into().unwrap(),
                checkpoint_id: id(6),
                creator_receipt_id: id(7),
                terminal: None,
                projection,
                forward_movements: None,
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&page).unwrap();
    let size = u64::try_from(bytes.len()).unwrap();
    let mut buffer = PageBuffer {
        bytes: Vec::new(),
        limit: 1024,
    };
    buffer.write_all(&bytes[..1024]).unwrap();
    assert!(buffer.write_all(&bytes[1024..]).is_err());
    assert_eq!(buffer.bytes, bytes[..1024]);
    let mut attempts = 0;
    let result = write_page(page, size - 1, &mut |first, last, _| {
        attempts += 1;
        assert_eq!(first, &Amount::from(0));
        assert_eq!(first, last);
        Err(fault("storage interrupted"))
    });
    assert!(result.is_err());
    assert_eq!(attempts, 1);
    // Restart from the original input. At the exact limit retention must
    // neither split the page nor change its previously published bytes.
    let mut recovered = 0;
    write_page(
        crate::decode_wire_object(&bytes).unwrap(),
        size,
        &mut |first, last, stored| {
            recovered += 1;
            assert_eq!(first, &Amount::from(0));
            assert_eq!(last, &Amount::from(1));
            assert_eq!(stored, pack_page(&bytes)?.as_ref());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(recovered, 1);
}

#[test]
fn maximum_page_fanout_rejects_bad_tail_before_a_prefix_read() {
    let mut index = archive().index;
    let live = NativeDisclosure::LiveParticipant;
    let page = |n: usize| {
        let first = u64::try_from(n * MAX_CUTS_PER_PAGE).unwrap();
        EncodedPageRef {
            first: Amount::from(first),
            last: Amount::from(first + u64::try_from(MAX_CUTS_PER_PAGE - 1).unwrap()),
            page_ref: NativeArtifactRef::for_bytes(
                id(1),
                id(2),
                NativeArtifactRole::Replay,
                &first.to_le_bytes(),
            )
            .unwrap(),
        }
    };
    let tail = MAX_PAGES - 1;
    index.perspectives[0].pages = (0..MAX_PAGES).map(page).collect();
    index.through_event_sequence = page(tail).last;
    let select = |index: &EncodedIndex| {
        select_perspective(index, id(9), live, true)
            .map(|entry| entry.map(|entry| entry.pages.len()))
    };
    assert_eq!(select(&index).unwrap(), Some(MAX_PAGES));
    assert!(
        select_perspective(&index, id(10), live, true)
            .unwrap()
            .is_none()
    );
    for (game, context, role) in [
        (id(8), id(2), NativeArtifactRole::Replay),
        (id(1), id(8), NativeArtifactRole::Replay),
        (id(1), id(2), NativeArtifactRole::View),
    ] {
        index.perspectives[0].pages[tail].page_ref =
            NativeArtifactRef::for_bytes(game, context, role, b"other").unwrap();
        assert!(select(&index).is_err());
        assert_eq!(take_test_fault(), Some("page scope"));
    }
    index.perspectives[0].pages[tail] = page(tail);
    index.perspectives[0].pages[tail].last = page(MAX_PAGES).first;
    index.through_event_sequence = page(MAX_PAGES).first;
    assert!(select(&index).is_err());
    assert_eq!(take_test_fault(), Some("page ranges"));
    index.perspectives[0].pages[tail] = page(tail);
    index.perspectives[0].pages.push(page(MAX_PAGES));
    index.through_event_sequence = page(MAX_PAGES).last;
    assert!(select(&index).is_err());
    assert_eq!(take_test_fault(), Some("perspective pages"));
}

#[test]
fn compressed_reads_share_one_expansion_budget_across_many_pages() {
    let mut pages = Vec::new();
    let mut total = 0_u64;
    for n in 0..130 {
        let bytes = serde_json::to_vec(&json!({"page":n, "data":"x".repeat(16_384+n)})).unwrap();
        total += u64::try_from(bytes.len()).unwrap();
        let packed = pack_page(&bytes).unwrap().into_owned();
        assert!(packed.len() < bytes.len());
        pages.push(packed);
    }
    for limit in [total - 1, total] {
        let mut budget = NativeRecoveryBudget::new(pages.len(), limit).unwrap();
        for (index, page) in pages.iter().enumerate() {
            budget
                .charge_work(1, u64::try_from(page.len()).unwrap())
                .unwrap();
            let restored = unpack_page(page, &mut budget);
            if limit < total && index + 1 == pages.len() {
                assert!(matches!(
                    restored,
                    Err(NativeSourceError(Failure::Checkpoint(_)))
                ));
            } else {
                let decoded: Value = serde_json::from_slice(&restored.unwrap()).unwrap();
                assert_eq!(decoded["page"], json!(index));
                assert_eq!(decoded["data"].as_str().unwrap().len(), 16_384 + index);
            }
        }
        if limit == total {
            assert_eq!(budget.remaining(), (0, 0));
        }
    }
}

#[test]
fn interrupted_and_unavailable_private_reads_do_not_poison_recovery() {
    let bytes = serde_json::to_vec(&json!({"data":"private".repeat(100_000)})).unwrap();
    let packed = pack_page(&bytes).unwrap();
    let reference =
        NativeArtifactRef::for_bytes(id(1), id(2), NativeArtifactRole::Replay, &packed).unwrap();
    let path = format!(
        "/storage/v1/object/authenticated/native-evidence/{}",
        reference.as_str()
    );
    let mut interrupted = Step::get(path.clone(), 200, vec![]);
    let mut raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        packed.len()
    )
    .into_bytes();
    raw.extend_from_slice(&packed[..packed.len() / 2]);
    interrupted.raw_response = Some(raw);
    let mock = Mock::new(vec![
        // The same origin and private bucket share their verified metadata.
        // Only object bytes need another fetch after each read failure.
        retention::bucket(),
        interrupted,
        Step::get(path.clone(), 503, vec![]),
        Step::get(path, 200, packed.to_vec()),
    ]);
    let store = retention::store(&mock);
    let read = |game| store.read(&reference, game, id(2), NativeArtifactRole::Replay);
    for _ in 0..2 {
        let Err(failure) = read(id(1)) else {
            panic!("partial or unavailable page accepted")
        };
        assert_eq!(failure.failure(), NativeArtifactFailure::Storage);
    }
    let artifact = read(id(1)).unwrap();
    let mut budget = NativeRecoveryBudget::new(1, u64::try_from(bytes.len()).unwrap()).unwrap();
    charge(&mut budget, &reference).unwrap();
    assert_eq!(
        unpack_page(artifact.bytes(), &mut budget).unwrap().as_ref(),
        bytes
    );
    assert_eq!(budget.remaining(), (0, 0));
    // A successful read may populate the immutable byte cache. Scope is
    // checked independently on every subsequent request.
    let Err(failure) = read(id(8)) else {
        panic!("cross-game read")
    };
    assert_eq!(failure.failure(), NativeArtifactFailure::WrongScope);
    assert_eq!(mock.finish().len(), 4);
}
