use lorebay_types::{Reference, ReferenceError, is_id_shaped, same_record};
use uuid::Uuid;

const ID: &str = "0190a7c4-7e1a-7c3a-9b1e-3f2a5d6c8e90";

#[test]
fn parse_reads_only_canonical_form_as_id() {
    assert_eq!(
        Reference::parse(ID),
        Reference::Id(Uuid::from_u128(0x0190_a7c4_7e1a_7c3a_9b1e_3f2a_5d6c_8e90))
    );
    let names: [&str; 8] = [
        &ID.to_uppercase(),
        &ID.replace('-', ""),
        &format!("{{{ID}}}"),
        &format!("urn:uuid:{ID}"),
        &format!(" {ID}"),
        "research",
        "K-3",
        "",
    ];
    for value in names {
        assert_eq!(Reference::parse(value), Reference::Name(value), "{value}");
    }
}

#[test]
fn is_id_shaped_matches_every_written_form() {
    for value in [
        ID,
        &ID.to_uppercase(),
        &ID.replace('-', ""),
        &format!("{{{ID}}}"),
        &format!("urn:uuid:{ID}"),
        &format!("urn:uuid:{ID}").to_uppercase(),
    ] {
        assert!(is_id_shaped(value), "{value}");
    }
    for value in ["research", "K-3", &ID[1..], &format!("{ID}-2"), ""] {
        assert!(!is_id_shaped(value), "{value}");
    }
}

#[test]
fn same_record_returns_record_only_when_both_name_it() {
    assert_eq!(same_record(Some(1), Some(1)), Ok(1));
    assert_eq!(same_record(Some(1), Some(2)), Err(ReferenceError::Disagree));
    assert_eq!(same_record(None, Some(2)), Err(ReferenceError::NotFound));
    assert_eq!(same_record(Some(1), None), Err(ReferenceError::NotFound));
}
