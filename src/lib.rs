//! Async client for the Mopux REST API.

use std::future::Future;
#[cfg(feature = "reqwest")]
use std::time::Duration;

use http::{
    HeaderValue, Request, Response, StatusCode,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
};
use serde::Deserialize;
use url::Url;

mod tasks;
pub use tasks::{CreatedTask, TaskCreate, TaskPriority, TaskStatus, Tasks};

/// A single HTTP exchange. Implementations must disable redirects and retries.
pub trait Transport: Send + Sync {
    fn send(
        &self,
        request: Request<Vec<u8>>,
    ) -> impl Future<Output = Result<Response<Vec<u8>>, TransportError>> + Send;
}

pub type TransportError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("invalid Mopux installation URL")]
    InvalidUrl,
    #[error("invalid Mopux bearer token")]
    InvalidToken,
    #[error("could not initialize the HTTP transport")]
    TransportSetup,
    #[error("could not encode the Mopux request")]
    Encode(#[source] serde_json::Error),
    #[error("Mopux rate limited the request")]
    RateLimited { retry_after: Option<HeaderValue> },
    #[error("Mopux rejected the request with HTTP {status}")]
    Rejected { status: StatusCode },
    #[error("the outcome of the Mopux write is unknown")]
    UncertainWrite { status: Option<StatusCode> },
}

#[derive(Clone)]
pub struct Client<T> {
    base_url: Url,
    authorization: HeaderValue,
    transport: T,
}

impl<T: Transport> Client<T> {
    pub fn with_transport(base_url: &str, token: &str, transport: T) -> Result<Self, Error> {
        let base_url = Url::parse(base_url).map_err(|_| Error::InvalidUrl)?;
        if !matches!(base_url.scheme(), "http" | "https")
            || base_url.host().is_none()
            || !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.query().is_some()
            || base_url.fragment().is_some()
        {
            return Err(Error::InvalidUrl);
        }

        if token.is_empty() || token.bytes().any(|byte| !byte.is_ascii_graphic()) {
            return Err(Error::InvalidToken);
        }
        let mut authorization =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::InvalidToken)?;
        authorization.set_sensitive(true);

        Ok(Self {
            base_url,
            authorization,
            transport,
        })
    }

    pub fn tasks(&self) -> Tasks<'_, T> {
        Tasks(self)
    }

    async fn create_task(&self, input: &TaskCreate) -> Result<CreatedTask, Error> {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| Error::InvalidUrl)?
            .pop_if_empty()
            .extend(["api", "v1", "tasks"]);

        let request = Request::post(url.as_str())
            .header(AUTHORIZATION, self.authorization.clone())
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(input).map_err(Error::Encode)?)
            .map_err(|_| Error::InvalidUrl)?;

        let response = self
            .transport
            .send(request)
            .await
            .map_err(|_| Error::UncertainWrite { status: None })?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited {
                retry_after: response.headers().get(RETRY_AFTER).cloned(),
            });
        }
        if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT {
            return Err(Error::UncertainWrite {
                status: Some(status),
            });
        }
        if !status.is_success() {
            return Err(Error::Rejected { status });
        }

        #[derive(Deserialize)]
        struct Envelope {
            data: CreatedTask,
        }

        serde_json::from_slice::<Envelope>(response.body())
            .map(|envelope| envelope.data)
            .map_err(|_| Error::UncertainWrite {
                status: Some(status),
            })
    }
}

/// Default HTTP transport for Tokio applications, including Laravel Rust.
#[cfg(feature = "reqwest")]
#[derive(Clone)]
pub struct ReqwestTransport(reqwest::Client);

#[cfg(feature = "reqwest")]
impl Client<ReqwestTransport> {
    pub fn new(base_url: &str, token: &str) -> Result<Self, Error> {
        let transport = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| Error::TransportSetup)?;
        Self::with_transport(base_url, token, ReqwestTransport(transport))
    }
}

#[cfg(feature = "reqwest")]
impl Transport for ReqwestTransport {
    async fn send(&self, request: Request<Vec<u8>>) -> Result<Response<Vec<u8>>, TransportError> {
        let request = reqwest::Request::try_from(request)?;
        let response = self.0.execute(request).await?;
        let status = response.status();
        let mut result = Response::builder().status(status);
        if let Some(retry_after) = response.headers().get(RETRY_AFTER) {
            result = result.header(RETRY_AFTER, retry_after);
        }
        let body = if status.is_success() {
            response.bytes().await?.to_vec()
        } else {
            Vec::new()
        };
        Ok(result.body(body)?)
    }
}
