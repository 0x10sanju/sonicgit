use sonicgit::core::objects::oid::Oid;
use std::str::FromStr;

// Verifies that object hashing produces the same IDs as Git.
#[test]
fn matches_git_blob_ids() {
    assert_eq!(
        Oid::hash_object("blob", b"").to_hex(),
        "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
    );

    assert_eq!(
        Oid::hash_object("blob", b"hello\n").to_hex(),
        "ce013625030ba8dba906f756967f9e9ca394464a"
    );
}

// Verifies that a valid 40-character hexadecimal ID can be parsed.
#[test]
fn parses_valid_object_id() {
    let hex = "ce013625030ba8dba906f756967f9e9ca394464a";
    let oid = Oid::from_str(hex).unwrap();

    assert_eq!(oid.to_hex(), hex);
}

// Verifies that malformed IDs and IDs containing whitespace are rejected.
#[test]
fn rejects_invalid_object_ids() {
    assert!(Oid::from_str("invalid").is_err());
    assert!(Oid::from_str(" ce013625030ba8dba906f756967f9e9ca394464a").is_err());
    assert!(Oid::from_str("ce013625030ba8dba906f756967f9e9ca394464").is_err());
}

// Verifies that object IDs support precision-based abbreviated formatting.
#[test]
fn supports_abbreviated_display() {
    let oid = Oid::from_str(
        "ce013625030ba8dba906f756967f9e9ca394464a"
    ).unwrap();

    assert_eq!(format!("{oid:.7}"), "ce01362");
}
