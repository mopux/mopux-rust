use std::io;

use http::{Request, Response, StatusCode, header};
use mopux_rust::{Client, Error, TaskCreate, TaskPriority, TaskStatus, Transport, TransportError};
use serde_json::{Value, json};

struct Stub<F>(F);

impl<F> Transport for Stub<F>
where
    F: Fn(Request<Vec<u8>>) -> Result<Response<Vec<u8>>, TransportError> + Send + Sync,
{
    async fn send(&self, request: Request<Vec<u8>>) -> Result<Response<Vec<u8>>, TransportError> {
        (self.0)(request)
    }
}

#[tokio::test]
async fn creates_a_task_using_the_openapi_wire_format() {
    let transport = Stub(|request: Request<Vec<u8>>| {
        assert_eq!(request.method(), http::Method::POST);
        assert_eq!(request.uri(), "https://example.test/mopux/api/v1/tasks");
        assert_eq!(request.headers()[header::AUTHORIZATION], "Bearer 1|token");
        assert!(request.headers()[header::AUTHORIZATION].is_sensitive());
        assert_eq!(request.headers()[header::CONTENT_TYPE], "application/json");
        let body: Value = serde_json::from_slice(request.body()).unwrap();
        assert_eq!(
            body,
            json!({"project_id": 12, "group_id": 7, "title": "Fix heading", "priority": 2,
                "status": 1, "tags": ["anotación"]})
        );
        Ok(Response::new(
            br#"{"data":{"id":42,"title":"Fix heading"}}"#.to_vec(),
        ))
    });
    let client =
        Client::with_transport("https://example.test/mopux/", "1|token", transport).unwrap();
    let mut task = TaskCreate::new(12, 7, "Fix heading");
    task.priority = Some(TaskPriority::High);
    task.status = Some(TaskStatus::InProgress);
    task.tags = Some(vec!["anotación".into()]);

    assert_eq!(client.tasks().create(&task).await.unwrap().id, 42);
}

#[tokio::test]
async fn distinguishes_rejections_rate_limits_and_uncertain_writes_without_retrying() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let task = TaskCreate::new(12, 7, "Fix heading");
    for status in [
        StatusCode::TOO_MANY_REQUESTS,
        StatusCode::UNPROCESSABLE_ENTITY,
        StatusCode::TEMPORARY_REDIRECT,
        StatusCode::INTERNAL_SERVER_ERROR,
        StatusCode::REQUEST_TIMEOUT,
        StatusCode::OK,
    ] {
        let calls = AtomicUsize::new(0);
        let client = Client::with_transport(
            "https://example.test",
            "token",
            Stub(|_| {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(Response::builder()
                    .status(status)
                    .header(header::RETRY_AFTER, "30")
                    .header(header::LOCATION, "https://other.example.test/api/v1/tasks")
                    .body(Vec::new())?)
            }),
        )
        .unwrap();

        let error = client.tasks().create(&task).await.unwrap_err();
        match status {
            StatusCode::TOO_MANY_REQUESTS => {
                assert!(
                    matches!(error, Error::RateLimited { retry_after: Some(delay) } if delay == "30")
                );
            }
            StatusCode::UNPROCESSABLE_ENTITY | StatusCode::TEMPORARY_REDIRECT => {
                assert!(matches!(error, Error::Rejected { status: actual } if actual == status));
            }
            _ => {
                assert!(
                    matches!(error, Error::UncertainWrite { status: Some(actual) } if actual == status)
                );
            }
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    let client = Client::with_transport(
        "https://example.test",
        "token",
        Stub(|_| Err(io::Error::from(io::ErrorKind::ConnectionReset).into())),
    )
    .unwrap();
    assert!(matches!(
        client.tasks().create(&task).await,
        Err(Error::UncertainWrite { status: None })
    ));
}
