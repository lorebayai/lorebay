use lorebay_types::Reference;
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
