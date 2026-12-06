//! Async client for the Mopux REST API.

use std::future::Future;
#[cfg(feature = "reqwest")]
use std::time::Duration;

use http::{
    HeaderValue, Method, Request, Response, StatusCode,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use url::Url;
pub use uuid::Uuid;

mod multipart;
mod resources;
mod tasks;
pub use multipart::{Multipart, Upload};
pub use resources::*;
pub use tasks::{CreatedTask, TaskCreate, TaskPriority, TaskStatus};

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
    #[error("install a rustls crypto provider before constructing the Mopux client")]
    MissingTlsProvider,
    #[error("could not initialize the HTTP transport")]
    TransportSetup,
    #[error("could not encode the Mopux request")]
    Encode(#[source] serde_json::Error),
    #[error("could not encode the Mopux multipart request")]
    InvalidMultipart,
    #[error("Mopux did not respond to the read")]
    ReadTransport,
    #[error("Mopux returned an invalid read response (HTTP {status})")]
    InvalidReadResponse { status: StatusCode },
    #[error("Mopux rate limited the request")]
    RateLimited { retry_after: Option<HeaderValue> },
    #[error("Mopux rejected the request with HTTP {status}")]
    Rejected { status: StatusCode },
    #[error("the outcome of the Mopux write is unknown")]
    UncertainWrite { status: Option<StatusCode> },
}

/// Mopux's success envelope. Paginated operations include pagination inside `data`.
#[derive(Deserialize)]
pub struct ApiResponse<T = Value> {
    pub data: T,
    pub message: Option<String>,
    pub success: Option<bool>,
}

#[derive(Clone)]
pub struct Client<T> {
    base_url: Url,
    authorization: Option<HeaderValue>,
    transport: T,
}

impl<T: Transport> Client<T> {
    pub fn with_transport(base_url: &str, token: &str, transport: T) -> Result<Self, Error> {
        if token.is_empty() || token.bytes().any(|byte| !byte.is_ascii_graphic()) {
            return Err(Error::InvalidToken);
        }
        let mut authorization =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::InvalidToken)?;
        authorization.set_sensitive(true);

        let mut client = Self::anonymous_with_transport(base_url, transport)?;
        client.authorization = Some(authorization);
        Ok(client)
    }

    /// Builds a client for obtaining a bearer token through `auth().login()`.
    pub fn anonymous_with_transport(base_url: &str, transport: T) -> Result<Self, Error> {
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

        Ok(Self {
            base_url,
            authorization: None,
            transport,
        })
    }

    async fn request<R: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Body,
        authenticated: bool,
    ) -> Result<ApiResponse<R>, Error> {
        let read = method == Method::GET;
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| Error::InvalidUrl)?
            .pop_if_empty()
            .extend(["api", "v1"])
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }

        let mut request = Request::builder()
            .method(method)
            .uri(url.as_str())
            .header(ACCEPT, "application/json");
        if authenticated {
            let authorization = self.authorization.clone().ok_or(Error::InvalidToken)?;
            request = request.header(AUTHORIZATION, authorization);
        }
        let bytes = match body {
            Body::Empty => Vec::new(),
            Body::Encoded(content_type, bytes) => {
                request = request.header(CONTENT_TYPE, content_type);
                bytes
            }
        };
        let request = request.body(bytes).map_err(|_| Error::InvalidUrl)?;
        let response = self.transport.send(request).await.map_err(|_| {
            if read {
                Error::ReadTransport
            } else {
                Error::UncertainWrite { status: None }
            }
        })?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited {
                retry_after: response.headers().get(RETRY_AFTER).cloned(),
            });
        }
        if !read && (status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT) {
            return Err(Error::UncertainWrite {
                status: Some(status),
            });
        }
        if !status.is_success() {
            return Err(Error::Rejected { status });
        }

        let invalid_response = || {
            if read {
                Error::InvalidReadResponse { status }
            } else {
                Error::UncertainWrite {
                    status: Some(status),
                }
            }
        };
        let response: ApiResponse<R> =
            serde_json::from_slice(response.body()).map_err(|_| invalid_response())?;
        if response.success == Some(false) {
            return Err(invalid_response());
        }
        Ok(response)
    }
}

enum Body {
    Empty,
    Encoded(String, Vec<u8>),
}

impl Body {
    fn json(input: &(impl Serialize + ?Sized)) -> Result<Self, Error> {
        Ok(Self::Encoded(
            "application/json".into(),
            serde_json::to_vec(input).map_err(Error::Encode)?,
        ))
    }
}

/// Default HTTP transport for Tokio applications, including Laravel Rust.
#[cfg(feature = "reqwest")]
#[derive(Clone)]
pub struct ReqwestTransport(reqwest::Client);

#[cfg(feature = "reqwest")]
impl Client<ReqwestTransport> {
    pub fn new(base_url: &str, token: &str) -> Result<Self, Error> {
        Self::with_transport(base_url, token, Self::default_transport()?)
    }

    pub fn anonymous(base_url: &str) -> Result<Self, Error> {
        Self::anonymous_with_transport(base_url, Self::default_transport()?)
    }

    fn default_transport() -> Result<ReqwestTransport, Error> {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            return Err(Error::MissingTlsProvider);
        }

        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(30))
            .build()
            .map(ReqwestTransport)
            .map_err(|_| Error::TransportSetup)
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
