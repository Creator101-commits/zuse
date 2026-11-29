//! Connection requests reach the host with the asking peer's address.
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::{net::IpAddr, sync::Arc};
use zuse_serve::{BrowserServer, pair_requests::PairRequests};

struct Nothing;
#[async_trait::async_trait]
impl zuse_rpc::RpcService for Nothing {
    async fn handle(&self, _: &str, _: Value) -> Result<zuse_rpc::RpcReply, zuse_rpc::RpcError> {
        Err(zuse_rpc::RpcError::Failed("unused".into()))
    }
}

struct Recorder;
#[async_trait::async_trait]
impl PairRequests for Recorder {
    fn host(&self) -> Value {
        json!({"service": "zuse", "name": "box"})
    }
    async fn request(&self, peer: IpAddr, body: Value) -> (StatusCode, Value) {
        (
            StatusCode::ACCEPTED,
            json!({"peer": peer.to_string(), "name": body["name"]}),
        )
    }
    async fn status(&self, peer: IpAddr, id: &str, secret: &str) -> (StatusCode, Value) {
        (
            StatusCode::OK,
            json!({"peer": peer.to_string(), "id": id, "secret": secret}),
        )
    }
    async fn withdraw(&self, _: IpAddr, id: &str, _: &str) -> (StatusCode, Value) {
        (StatusCode::OK, json!({"withdrawn": id}))
    }
}

#[tokio::test]
async fn requests_carry_the_peer_address_and_the_bearer_secret() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = BrowserServer::new(Arc::new(Nothing), BrowserServer::random_token(), None)
        .unwrap()
        .with_pair_requests(Arc::new(Recorder));
    let stop = tokio_util::sync::CancellationToken::new();
    let task = tokio::spawn(server.serve_paired_only_from(
        listener,
        Arc::new(|_| true),
        stop.clone().cancelled_owned(),
    ));
    let client = reqwest::Client::new();

    let host: Value = client
        .get(format!("{base}/.well-known/zuse/host"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(host["name"], "box");

    let asked = client
        .post(format!("{base}/api/pair-requests"))
        .json(&json!({"name": "Pixel"}))
        .send()
        .await
        .unwrap();
    assert_eq!(asked.status(), reqwest::StatusCode::ACCEPTED);
    let asked: Value = asked.json().await.unwrap();
    assert_eq!(asked["peer"], "127.0.0.1");
    assert_eq!(asked["name"], "Pixel");

    let status: Value = client
        .get(format!("{base}/api/pair-requests/abc"))
        .bearer_auth("s3cret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["id"], "abc");
    assert_eq!(status["secret"], "s3cret");

    let unauthenticated = client
        .get(format!("{base}/api/pair-requests/abc"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), reqwest::StatusCode::NOT_FOUND);

    let withdrawn: Value = client
        .delete(format!("{base}/api/pair-requests/abc"))
        .bearer_auth("s3cret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(withdrawn["withdrawn"], "abc");

    let oversized = client
        .post(format!("{base}/api/pair-requests"))
        .body("x".repeat(5000))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);

    stop.cancel();
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn hosts_without_requests_do_not_expose_the_endpoints() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server =
        BrowserServer::new(Arc::new(Nothing), BrowserServer::random_token(), None).unwrap();
    let stop = tokio_util::sync::CancellationToken::new();
    let task = tokio::spawn(server.serve_paired_only(listener, stop.clone().cancelled_owned()));
    let response = reqwest::get(format!("{base}/.well-known/zuse/host"))
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
    stop.cancel();
    task.await.unwrap().unwrap();
}
