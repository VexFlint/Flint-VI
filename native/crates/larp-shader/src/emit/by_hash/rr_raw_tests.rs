use super::*;

fn key(hash: u64) -> Option<blake3::Hash> {
    let mut f = Feed(blake3::Hasher::new());
    raw_sites::feed_rr_raw(hash, &mut f).then(|| f.0.finalize())
}

#[test]
fn rr_raw_keys_change_only_in_scope_and_keep_only_affects_culling() {
    for hash in RR_RAW {
        assert_eq!(key(hash), None);
        with_rr_raw(RrRaw::default(), || {
            let plain = key(hash).unwrap();
            assert_eq!(key(hash ^ 1), None);
            let other = with_rr_raw(RrRaw { keep: 0x744 }, || key(hash).unwrap());
            assert_eq!(plain != other, hash == raw_sites::CULL);
            assert_eq!(key(hash), Some(plain));
        });
        assert_eq!(key(hash), None);
    }
}

#[test]
fn rr_raw_failed_translation_does_not_leak_into_the_next_program() {
    let hash = raw_sites::CULL;
    with_rr_raw(RrRaw::default(), || {
        assert!(key(hash).is_some());
        assert_eq!(std::thread::spawn(move || key(hash)).join().unwrap(), None);
    });
    let failed = std::panic::catch_unwind(|| with_rr_raw(RrRaw::default(), || panic!("translator refused")));
    assert!(failed.is_err());
    assert_eq!(key(hash), None);
}
