# Mopux Rust

Rust SDK for the Mopux REST API (`/api/v1`). This repository currently contains the crate scaffold.

The first integration will use a typed task creation method in Hailo's annotation job. It will use the existing `MOPUX_*` configuration and distinguish HTTP 429 responses from writes with an uncertain outcome.

Run the local checks with `cargo fmt --check` and `cargo test --offline`.
