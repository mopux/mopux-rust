#![cfg(feature = "reqwest")]

use mopux_rust::{Client, Error};

#[test]
#[allow(
    deprecated,
    reason = "Exercise the ring provider used by the Hailo application"
)]
fn reqwest_uses_the_process_wide_tls_provider() {
    assert!(matches!(
        Client::new("https://example.test", "token"),
        Err(Error::MissingTlsProvider)
    ));

    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("install ring for this test process");

    assert!(Client::new("https://example.test", "token").is_ok());
    assert!(Client::anonymous("https://example.test").is_ok());
}
