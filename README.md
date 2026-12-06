# Mopux Rust

Async Rust SDK for the Mopux REST API (`/api/v1`). Requires Rust 1.99.

The client covers all 70 REST operations in the OpenAPI contract shared by the PHP, JavaScript and Python SDKs. Resources include auth, tasks, projects, task groups, comments, touches, notifications, team members and invitations. Task files and comments with attachments use multipart uploads.

## Quick start

The default reqwest transport uses rustls and relies on the application's
process-wide crypto provider. Install the provider once at application startup,
before calling `Client::new` or `Client::anonymous`. An application that already
installs a provider, such as a Laravel Rust app configured to use ring, can use
that provider directly.

For a standalone application using ring, add
`rustls = { version = "0.23", default-features = false, features = ["ring"] }`
to the application's dependencies and run this at startup:

```rust
rustls::crypto::ring::default_provider()
    .install_default()
    .expect("install the TLS provider once at startup");
```

```rust
use mopux_rust::{Client, TaskCreate, TaskPriority};

async fn send_annotation(host: &str, token: &str) -> Result<i64, mopux_rust::Error> {
    let mopux = Client::new(host, token)?;
    let mut task = TaskCreate::new(12, 7, "Fix the heading");
    task.priority = Some(TaskPriority::High);
    task.tags = Some(vec!["anotación".into()]);
    Ok(mopux.tasks().create(&task).await?.id)
}
```

Pass the installation URL and bearer token from the application's configuration. In Laravel Rust, call the same async API from a job or handler. Hailo can use its existing `MOPUX_HOST`, `MOPUX_TOKEN`, `MOPUX_PROJECT_ID`, and `MOPUX_TASK_GROUP_ID`. Reuse the client between requests to share the default transport's connection pool.

To obtain a bearer token, build a `Client::anonymous(host)` and call `auth().login(&credentials)` with a serializable value containing `email`, `password` and optionally `token_name`. The response contains the token in `data["token"]`.

## Requests and responses

- Methods with query parameters accept `&[(&str, &str)]`. Pass `&[]` for the server defaults. For example, `projects().list(&[("page", "2")])` reads a page, and `projects().board(12, &[("params[status][]", "delayed")])` reads the filtered board. Repeated keys and special characters are URL-encoded.
- JSON request bodies accept any Serde `Serialize` value using the OpenAPI field names. Responses expose an `ApiResponse` with JSON in `data`. Paginated responses keep the API's records, links and metadata inside `data`. Task creation has a typed input and a typed task ID response.
- Use `tasks().upload_file(task_id, file)` with an `Upload` containing a filename, MIME type and bytes. Use `comments().create_multipart(task_id, &form)` to mix comment fields and attachments. Use a separate part for each `files[]`, `mentions[]` or `media_ids[]` entry.

The default transport uses reqwest and Tokio. Use `default-features = false` and `Client::with_transport` to supply a different HTTP client. A custom transport must send a single request with redirects and retries disabled, preserve the status and headers, and read the body of successful responses.

- `RateLimited` exposes the optional `Retry-After` header for the application's retry policy.
- `Rejected` exposes the HTTP status when Mopux rejects the request.
- `UncertainWrite` means Mopux may already have applied the write. Reconcile it before resending. This includes transport failures, HTTP 408 and 5xx responses, and unreadable success responses.

## Development

Run `cargo test` and `cargo test --no-default-features` to check both configurations. Given a copy of the Mopux OpenAPI YAML, `python scripts/generate_resources.py path/to/openapi.yaml --check` verifies that the generated REST methods match the contract. Run the same command without `--check` to regenerate the methods. The generator requires PyYAML and rustfmt.
