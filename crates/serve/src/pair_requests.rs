//! Asking a host to connect, for devices that can reach it over a tailnet but
//! have no code yet. The host decides; this module only carries the request.
use crate::PeerAddress;
use axum::{
    Json,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use std::net::IpAddr;

/// The host side of connection requests. Replies are `(status, body)`.
#[async_trait::async_trait]
pub trait PairRequests: Send + Sync {
    /// Public facts that let a device recognise this host before asking.
    fn host(&self) -> Value;
    async fn request(&self, peer: IpAddr, body: Value) -> (StatusCode, Value);
    async fn status(&self, peer: IpAddr, id: &str, secret: &str) -> (StatusCode, Value);
    /// The device stopped waiting.
    async fn withdraw(&self, peer: IpAddr, id: &str, secret: &str) -> (StatusCode, Value);
}

fn reply((status, body): (StatusCode, Value)) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

pub(crate) async fn host(State(server): State<crate::BrowserServer>) -> Response {
    match &server.pair_requests {
        Some(requests) => reply((StatusCode::OK, requests.host())),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) async fn request(
    State(server): State<crate::BrowserServer>,
    ConnectInfo(PeerAddress(peer)): ConnectInfo<PeerAddress>,
    body: axum::body::Bytes,
) -> Response {
    let Some(requests) = &server.pair_requests else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if body.len() > 4096 {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    reply(requests.request(peer.ip().to_canonical(), body).await)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

pub(crate) async fn status(
    State(server): State<crate::BrowserServer>,
    ConnectInfo(PeerAddress(peer)): ConnectInfo<PeerAddress>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (Some(requests), Some(secret)) = (&server.pair_requests, bearer(&headers)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    reply(requests.status(peer.ip().to_canonical(), &id, secret).await)
}

pub(crate) async fn withdraw(
    State(server): State<crate::BrowserServer>,
    ConnectInfo(PeerAddress(peer)): ConnectInfo<PeerAddress>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (Some(requests), Some(secret)) = (&server.pair_requests, bearer(&headers)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    reply(
        requests
            .withdraw(peer.ip().to_canonical(), &id, secret)
            .await,
    )
}
