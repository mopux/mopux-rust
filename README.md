# Mopux Rust

Async Rust SDK for the Mopux REST API (`/api/v1`). The first operation is task creation. The SDK requires Rust 1.99.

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

The default transport uses reqwest and Tokio. Use `default-features = false` and `Client::with_transport` to supply a different HTTP client. A custom transport must send a single request with redirects and retries disabled, preserve the status and headers, and read the body of successful responses.

- `RateLimited` exposes the optional `Retry-After` header for the application's retry policy.
- `Rejected` exposes the HTTP status when Mopux rejects the request.
- `UncertainWrite` means Mopux may already have created the task. Reconcile it before resending. This includes transport failures, HTTP 408 and 5xx responses, and unreadable success responses.

Run `cargo test` and `cargo test --no-default-features` to check both configurations.
