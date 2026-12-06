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

#[tokio::test]
async fn project_reads_keep_pagination_and_encode_nested_queries() {
    let client = Client::with_transport(
        "https://example.test/mopux/",
        "token",
        Stub(|request: Request<Vec<u8>>| {
            assert_eq!(request.method(), http::Method::GET);
            assert!(request.body().is_empty());
            assert!(!request.headers().contains_key(header::CONTENT_TYPE));
            let url = url::Url::parse(&request.uri().to_string()).unwrap();
            let query: Vec<_> = url.query_pairs().collect();
            let data = match url.path() {
                "/mopux/api/v1/projects" => {
                    assert_eq!(
                        query,
                        vec![
                            ("q".into(), "Café & té".into()),
                            ("page".into(), "2".into())
                        ]
                    );
                    json!({"data": [{"id": 12}], "meta": {"current_page": 2}})
                }
                "/mopux/api/v1/projects/12/board" => {
                    assert_eq!(
                        query,
                        vec![
                            ("params[status][]".into(), "1".into()),
                            ("params[status][]".into(), "delayed".into())
                        ]
                    );
                    json!({"task_groups": []})
                }
                unexpected => panic!("unexpected path {unexpected}"),
            };
            Ok(Response::new(serde_json::to_vec(
                &json!({"success": true, "data": data}),
            )?))
        }),
    )
    .unwrap();

    let page = client
        .projects()
        .list(&[("q", "Café & té"), ("page", "2")])
        .await
        .unwrap();
    assert_eq!(page.data["meta"]["current_page"], 2);
    let board = client
        .projects()
        .board(
            12,
            &[("params[status][]", "1"), ("params[status][]", "delayed")],
        )
        .await
        .unwrap();
    assert_eq!(board.data["task_groups"], json!([]));
}

#[tokio::test]
async fn login_sends_credentials_without_an_authorization_header() {
    let client = Client::with_transport(
        "https://example.test",
        "old-token",
        Stub(|request: Request<Vec<u8>>| {
            assert_eq!(request.method(), http::Method::POST);
            assert_eq!(request.uri().path(), "/api/v1/auth/login");
            assert!(!request.headers().contains_key(header::AUTHORIZATION));
            assert_eq!(
                serde_json::from_slice::<Value>(request.body())?,
                json!({"email": "sdk@example.test", "password": "test-password"})
            );
            Ok(Response::new(
                br#"{"data":{"token":"7|new-token"}}"#.to_vec(),
            ))
        }),
    )
    .unwrap();
    let result = client
        .auth()
        .login(&json!({"email":"sdk@example.test","password":"test-password"}))
        .await
        .unwrap();
    assert_eq!(result.data["token"], "7|new-token");

    let anonymous = Client::anonymous_with_transport(
        "https://example.test",
        Stub(|_| panic!("authenticated operations must fail before sending")),
    )
    .unwrap();
    assert!(matches!(
        anonymous.auth().user().await,
        Err(Error::InvalidToken)
    ));
}

#[tokio::test]
async fn notification_requests_encode_uuids_and_handle_failed_reads() {
    let id = mopux_rust::Uuid::from_u128(42);
    let client = Client::with_transport(
        "https://example.test",
        "token",
        Stub(|request: Request<Vec<u8>>| match *request.method() {
            http::Method::PATCH => {
                assert_eq!(
                    request.uri().path(),
                    format!("/api/v1/notifications/{id}/read")
                );
                assert!(request.body().is_empty());
                Ok(Response::new(br#"{"data":null}"#.to_vec()))
            }
            http::Method::GET => {
                assert_eq!(request.uri().path(), "/api/v1/notifications/badge");
                Err(io::Error::from(io::ErrorKind::ConnectionReset).into())
            }
            _ => panic!("unexpected request"),
        }),
    )
    .unwrap();
    assert!(
        client
            .notifications()
            .mark_read(id)
            .await
            .unwrap()
            .data
            .is_null()
    );
    assert!(matches!(
        client.notifications().unread_count().await,
        Err(Error::ReadTransport)
    ));
}

#[tokio::test]
async fn uploads_binary_files_and_repeated_comment_fields_with_a_multipart_boundary() {
    use mopux_rust::{Multipart, Upload};

    let pdf = b"%PDF-1.0\n\xff\0";
    let client = Client::with_transport(
        "https://example.test",
        "token",
        Stub(|request: Request<Vec<u8>>| {
            let path = request.uri().path();
            assert_eq!(request.method(), http::Method::POST);
            let boundary = request.headers()[header::CONTENT_TYPE]
                .to_str()?
                .strip_prefix("multipart/form-data; boundary=")
                .unwrap();
            let body = request.body();
            assert!(body.starts_with(format!("--{boundary}\r\n").as_bytes()));
            assert!(body.ends_with(format!("--{boundary}--\r\n").as_bytes()));
            let text = String::from_utf8_lossy(body);
            assert!(body.windows(pdf.len()).any(|window| window == pdf));
            assert!(text.contains("filename=\"diagram.pdf\"\r\nContent-Type: application/pdf\r\n"));
            match path {
                "/api/v1/tasks/12/files" => assert!(text.contains("name=\"file\"; filename=")),
                "/api/v1/tasks/12/comments" => {
                    assert!(text.contains("name=\"files[]\"; filename="));
                    assert_eq!(text.matches("name=\"mentions[]\"").count(), 2);
                    assert!(text.contains("name=\"comment\"\r\n\r\nSee attached"));
                }
                unexpected => panic!("unexpected path {unexpected}"),
            }
            Ok(Response::new(br#"{"data":{"id":42}}"#.to_vec()))
        }),
    )
    .unwrap();
    let file = || Upload {
        filename: "diagram.pdf",
        content_type: "application/pdf",
        bytes: pdf,
    };
    client.tasks().upload_file(12, file()).await.unwrap();
    let mut form = Multipart::default();
    form.field("comment", "See attached")
        .field("mentions[]", "3")
        .field("mentions[]", "4")
        .file("files[]", file());
    client.comments().create_multipart(12, &form).await.unwrap();

    let injected = Upload {
        filename: "x\r\nX-Injected: y",
        ..file()
    };
    assert!(matches!(
        client.tasks().upload_file(12, injected).await,
        Err(Error::InvalidMultipart)
    ));
}
