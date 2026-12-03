use lorebay_database::{Backend, DatabaseError, DatabaseOptions};

#[tokio::test]
async fn connect_refuses_url_of_other_database() {
    for (url, expected) in [
        ("mysql://user:s3cret@h/db", "mysql"),
        ("user:s3cret@h/db", "user"),
        ("user@s3cret:other@h/db", "an unknown scheme"),
        ("thisschemeistoolong:s3cret@h/db", "an unknown scheme"),
    ] {
        let error = DatabaseOptions::from_url(url.to_owned().into())
            .expect_err("connection options accept only supported backends");
        assert!(
            matches!(&error, DatabaseError::UnknownScheme { scheme } if scheme == expected),
            "operators need a safe label for the unsupported prefix"
        );
        assert!(
            !error.to_string().contains("s3cret"),
            "connection errors protect credentials"
        );
    }

    let options = DatabaseOptions::from_url("postgresql://h/db".to_owned().into())
        .expect("Postgres accepts the long scheme spelling");
    assert_eq!(
        options.backend(),
        Backend::Postgres,
        "both Postgres spellings select the same backend"
    );
}
