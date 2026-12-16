#![allow(clippy::unwrap_used)]
use hearth_core::*;

fn instance() -> Instance {
    Instance {
        id: "b".repeat(32),
        uid: 501,
        root_device: 11,
        root_inode: 7,
        stage_inode: 8,
        witness_inode: 9,
        location_sha256: "c".repeat(64),
    }
}
fn proposal() -> Proposal {
    Proposal::new(
        instance(),
        "a".repeat(32),
        "note.txt".into(),
        b"hello",
        100,
        10,
    )
    .unwrap()
}
fn initial() -> Receipt {
    Receipt::start(proposal()).unwrap()
}
fn intent() -> Receipt {
    let mut r = initial();
    r.append(
        100,
        Fact::Approved {
            digest: r.proposal_digest.clone(),
        },
    )
    .unwrap();
    r.append(
        109,
        Fact::Intent {
            grant_tip: r.tip().to_owned(),
        },
    )
    .unwrap();
    r
}

#[test]
fn v1_commitment_vectors_pin_domain_field_order_and_encoding() {
    let r = initial();
    assert_eq!(
        r.proposal_digest,
        "70d6dace98f7f1aa3c7178a97b6fdf4eae87eda757f25aa7ea2f096e213a3472"
    );
    assert_eq!(
        r.tip(),
        "2a40a30a63b3cc113a08cbac82e0e01e638b2c67c40332b9df80ffdbb68d9d0f"
    );
}

#[test]
fn content_is_exact_bounded_utf8_not_a_shell_language() {
    assert!(note(&vec![b'x'; MAX_TEXT_BYTES]).is_ok());
    assert!(note(&vec![b'x'; MAX_TEXT_BYTES + 1]).is_err());
    for s in [
        "",
        " \t\n",
        "a\0b",
        "a\r\n",
        "a\x1b[2J",
        "a\u{202e}b",
        "a\u{2066}b",
        "a\u{85}b",
        "\u{feff}a",
    ] {
        assert!(note(s.as_bytes()).is_err());
    }
    assert!(note(&[0xff]).is_err());
    assert_eq!(note("한글\t검토\n".as_bytes()).unwrap(), "한글\t검토\n");
    assert!(proposal().verify_content(b"Hello").is_err());
}

#[test]
fn only_one_lowercase_leaf_and_note_extension_allowed() {
    for target in [
        "../a.txt",
        "a/b.txt",
        "a\\b.txt",
        ".txt",
        ".a.txt",
        "A.txt",
        "a.TXT",
        "a.md",
        "a.txt.txt",
        "/a.txt",
        "-a.txt",
        "abc.txt\0",
        "é.txt",
        "a.txt\n",
    ] {
        let mut p = proposal();
        p.target = target.to_owned();
        assert!(matches!(p.validate(), Err(Invalid::Target)));
    }
    let mut p = proposal();
    p.target = format!("{}.txt", "x".repeat(48));
    p.validate().unwrap();
    p.target = format!("{}.txt", "x".repeat(49));
    assert!(p.validate().is_err());
}

#[test]
fn lifetime_fails_closed_on_overflow_and_the_exact_boundary() {
    for (now, ttl) in [(0, 0), (1, MAX_TTL_SECONDS + 1), (u64::MAX, 1)] {
        assert!(matches!(
            Proposal::new(instance(), "a".repeat(32), "n.txt".into(), b"x", now, ttl),
            Err(Invalid::Ttl)
        ));
    }
    let mut r = initial();
    let approved = Fact::Approved {
        digest: r.proposal_digest.clone(),
    };
    assert!(r.append(110, approved.clone()).is_err());
    assert!(r.append(109, Fact::Expired).is_err());
    r.append(109, approved).unwrap();
    assert!(
        r.append(
            110,
            Fact::Intent {
                grant_tip: r.tip().to_string()
            }
        )
        .is_err()
    );
    r.append(110, Fact::Expired).unwrap();
    assert_eq!(r.state().unwrap(), State::Expired);
    assert!(r.append(111, Fact::Conflict).is_err());
}

#[test]
fn host_metadata_binds_the_review_to_one_run_and_one_place() {
    let p = proposal();
    for i in 0..7 {
        let mut edited = p.clone();
        match i {
            0 => edited.target = "q.txt".into(),
            1 => edited.instance.root_inode += 1,
            2 => edited.instance.uid += 1,
            3 => edited.content_sha256 = sha256(b"HELLO"),
            4 => edited.expires_at += 1,
            5 => edited.instance.location_sha256 = sha256(b"other place"),
            _ => edited.run_id = "d".repeat(32),
        }
        let mut r = Receipt::start(edited).unwrap();
        assert!(
            r.append(
                100,
                Fact::Approved {
                    digest: p.digest().unwrap()
                }
            )
            .is_err()
        );
        assert_eq!(r.entries.len(), 1);
    }
}

#[test]
fn one_approval_consumption_and_no_unearned_success() {
    let mut r = initial();
    assert!(
        r.append(
            101,
            Fact::Intent {
                grant_tip: r.tip().to_string()
            }
        )
        .is_err()
    );
    r.append(
        102,
        Fact::Approved {
            digest: r.proposal_digest.clone(),
        },
    )
    .unwrap();
    assert!(
        r.append(
            101,
            Fact::Intent {
                grant_tip: r.tip().to_string()
            }
        )
        .is_err()
    );
    assert!(
        r.append(
            102,
            Fact::Intent {
                grant_tip: r.proposal_digest.clone()
            }
        )
        .is_err()
    );
    r.append(
        102,
        Fact::Intent {
            grant_tip: r.tip().to_string(),
        },
    )
    .unwrap();
    assert!(
        r.append(
            103,
            Fact::Intent {
                grant_tip: r.tip().to_string()
            }
        )
        .is_err()
    );
    let mut o = Observation {
        device: 11,
        inode: 42,
        uid: 501,
        links: 2,
        mode: 0o600,
        bytes: 5,
        sha256: sha256(b"HELLO"),
    };
    assert!(r.append(103, Fact::Verified(o.clone())).is_err());
    o.sha256 = sha256(b"hello");
    o.links = 1;
    assert!(r.append(103, Fact::ObservedMatch(o.clone())).is_err());
    o.links = 2;
    // A later observation can be recorded after expiry. It is not another execution.
    r.append(120, Fact::ObservedMatch(o)).unwrap();
    assert_eq!(r.state().unwrap(), State::ObservedMatch);
    assert!(r.append(121, Fact::Conflict).is_err());
}

#[test]
fn a_valid_prefix_is_not_the_retained_tip() {
    let mut full = intent();
    let prefix = full.clone();
    full.append(111, Fact::Unknown(Reason::Missing)).unwrap();
    let encoded = serde_json::to_vec(&full).unwrap();
    assert_eq!(Receipt::check(&encoded, full.tip()).unwrap(), full);
    assert!(matches!(
        Receipt::check(&serde_json::to_vec(&prefix).unwrap(), full.tip()),
        Err(Invalid::Pin)
    ));
    let mut altered = full.clone();
    altered.entries[1].fact = Fact::Conflict;
    assert!(altered.audit().is_err());
    altered = full.clone();
    altered.entries.swap(1, 2);
    assert!(altered.audit().is_err());
    altered = full.clone();
    altered.proposal.schema = 2;
    assert!(altered.audit().is_err());
    let mut extra = serde_json::to_value(&full).unwrap();
    extra["proposal"]["outside"] = true.into();
    assert!(Receipt::check(&serde_json::to_vec(&extra).unwrap(), full.tip()).is_err());
    assert!(Receipt::check(&vec![0; MAX_RECEIPT_BYTES + 1], full.tip()).is_err());
}
