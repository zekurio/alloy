use std::{
    fs,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use alloy_game_detection::{
    CatalogWatcher, GAME_DETECTION_CATALOG_SCHEMA_VERSION, ProcessCandidate,
};
use alloy_host::recording_host::{RecorderHost, RecorderHostOptions};
use alloy_protocol::types::RecordingSettings;
use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use url::Url;

fn gzip_bytes(input: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(input).unwrap();
    encoder.finish().unwrap()
}

#[derive(Clone)]
struct MockServerConfig {
    body: String,
    etag: String,
    no_store: bool,
    gzip: bool,
    requests: Arc<AtomicUsize>,
    saw_gzip_accept: Arc<AtomicBool>,
    saw_if_none_match: Arc<AtomicBool>,
}

async fn respond(mut stream: TcpStream, config: MockServerConfig) {
    let mut request = Vec::new();
    let header_end = loop {
        let mut chunk = [0; 1024];
        let count = stream.read(&mut chunk).await.unwrap();
        assert!(count > 0 && request.len() < 64 * 1024);
        request.extend_from_slice(&chunk[..count]);
        if let Some(end) = request.windows(4).position(|value| value == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let headers = String::from_utf8(request[..header_end].to_vec()).unwrap();
    let first = headers.lines().next().unwrap();
    assert!(first.starts_with("GET /api/desktop/game-detections "));
    config.requests.fetch_add(1, Ordering::AcqRel);

    let accept_encoding = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("accept-encoding"))
        .map(|(_, value)| value.trim());
    if accept_encoding.is_some_and(|value| value.to_ascii_lowercase().contains("gzip")) {
        config.saw_gzip_accept.store(true, Ordering::Release);
    }

    let if_none_match = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("if-none-match"))
        .map(|(_, value)| value.trim());
    if if_none_match.is_some() {
        config.saw_if_none_match.store(true, Ordering::Release);
    }

    if !config.no_store && if_none_match == Some(config.etag.as_str()) {
        let response = format!(
            "HTTP/1.1 304 Not Modified\r\nETag: {}\r\nCache-Control: public, max-age=3600\r\nConnection: close\r\n\r\n",
            config.etag
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        return;
    }

    let payload = if config.gzip {
        gzip_bytes(config.body.as_bytes())
    } else {
        config.body.as_bytes().to_vec()
    };
    let cache_control = if config.no_store {
        "private, no-store"
    } else {
        "public, max-age=3600"
    };
    let encoding_header = if config.gzip {
        "Content-Encoding: gzip\r\n"
    } else {
        ""
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{encoding_header}ETag: {}\r\nCache-Control: {cache_control}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        config.etag,
        payload.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(&payload).await.unwrap();
}

async fn start_mock_server(config: MockServerConfig) -> (Url, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let config = config.clone();
            tokio::spawn(async move {
                let _ = timeout(Duration::from_secs(5), respond(stream, config)).await;
            });
        }
    });
    (origin, task)
}

#[tokio::test]
async fn host_syncs_gzip_catalog_and_clears_orphaned_meta() {
    let payload = json!({
        "schemaVersion": GAME_DETECTION_CATALOG_SCHEMA_VERSION,
        "generatedAt": "2026-12-06T00:00:00Z",
        "games": [
            {
                "id": "1544195652903247973",
                "name": "Teamfight Tactics",
                "iconHash": "d3565d3ac6d570e99928b1a3f1c02d04",
                "rules": [
                    {
                        "os": "win32",
                        "path": "win64/tftclient-win64-shipping.exe"
                    }
                ]
            }
        ]
    })
    .to_string();

    let requests = Arc::new(AtomicUsize::new(0));
    let saw_gzip_accept = Arc::new(AtomicBool::new(false));
    let saw_if_none_match = Arc::new(AtomicBool::new(false));
    let (origin, server_task) = start_mock_server(MockServerConfig {
        body: payload,
        etag: "\"test-etag-v1\"".into(),
        no_store: false,
        gzip: true,
        requests: Arc::clone(&requests),
        saw_gzip_accept: Arc::clone(&saw_gzip_accept),
        saw_if_none_match: Arc::clone(&saw_if_none_match),
    })
    .await;

    let dir = tempdir().unwrap();
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).unwrap();
    // Simulate an orphaned meta file whose cache JSON was removed, plus a
    // legacy discord-detections.json file.
    fs::write(
        cache_dir.join("game-detections.meta.json"),
        json!({
            "origin": origin.as_str(),
            "etag": "\"test-etag-v1\"",
            "fetchedAtUnixSeconds": u64::MAX / 2
        })
        .to_string(),
    )
    .unwrap();
    fs::write(cache_dir.join("discord-detections.json"), "{}").unwrap();

    let host = RecorderHost::new(RecorderHostOptions {
        executable: dir.path().join("missing-agent"),
        state_dir: dir.path().join("state"),
        cache_dir: cache_dir.clone(),
        output_folder: dir.path().join("output"),
        replay_scratch_folder: dir.path().join("replay"),
        obs_runtime_dir: dir.path().join("obs"),
    })
    .unwrap();

    assert!(
        !cache_dir.join("discord-detections.json").exists(),
        "legacy Discord cache should be removed"
    );
    assert!(
        !cache_dir.join("game-detections.meta.json").exists(),
        "orphaned meta file should be cleared when cache is missing"
    );

    host.set_server_origin(Some(origin)).await;

    let cache_path = cache_dir.join("game-detections.json");
    let meta_path = cache_dir.join("game-detections.meta.json");
    let synced = timeout(Duration::from_secs(5), async {
        loop {
            if requests.load(Ordering::Acquire) > 0 && meta_path.is_file() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    assert!(synced.is_ok(), "timed out waiting for catalog sync");
    assert!(saw_gzip_accept.load(Ordering::Acquire));
    assert!(
        !saw_if_none_match.load(Ordering::Acquire),
        "empty cache must not send stale If-None-Match"
    );

    let mut watcher = CatalogWatcher::default();
    watcher.refresh_from_path(&cache_path).unwrap();
    let matched = watcher
        .matcher()
        .match_candidate(
            ProcessCandidate {
                path: Some(
                    r"C:\Riot Games\Teamfight Tactics\Live\TFT\Binaries\Win64\TFTClient-Win64-Shipping.exe",
                ),
                executable: Some("TFTClient-Win64-Shipping.exe"),
                windows_binary: true,
                ..Default::default()
            },
            &RecordingSettings::default(),
        )
        .expect("synced gzip catalog should detect standalone TFT");
    assert_eq!(matched.name, "Teamfight Tactics");

    let _ = host.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn host_keeps_populated_cache_when_server_returns_no_store_fallback() {
    let fallback_payload = json!({
        "schemaVersion": GAME_DETECTION_CATALOG_SCHEMA_VERSION,
        "generatedAt": "2026-12-06T00:00:00Z",
        "games": [
            {
                "id": "1544195652903247973",
                "name": "Teamfight Tactics",
                "rules": [
                    {
                        "os": "win32",
                        "path": "win64/tftclient-win64-shipping.exe"
                    }
                ]
            }
        ]
    })
    .to_string();

    let requests = Arc::new(AtomicUsize::new(0));
    let (origin, server_task) = start_mock_server(MockServerConfig {
        body: fallback_payload,
        etag: "\"fallback\"".into(),
        no_store: true,
        gzip: false,
        requests: Arc::clone(&requests),
        saw_gzip_accept: Arc::new(AtomicBool::new(false)),
        saw_if_none_match: Arc::new(AtomicBool::new(false)),
    })
    .await;

    let dir = tempdir().unwrap();
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).unwrap();
    let populated = json!({
        "schemaVersion": GAME_DETECTION_CATALOG_SCHEMA_VERSION,
        "generatedAt": "2026-12-05T00:00:00Z",
        "games": [
            {
                "id": "700136079562375258",
                "name": "VALORANT",
                "rules": [
                    {
                        "os": "win32",
                        "path": "win64/valorant-win64-shipping.exe"
                    }
                ]
            }
        ]
    })
    .to_string();
    let cache_path = cache_dir.join("game-detections.json");
    fs::write(&cache_path, &populated).unwrap();

    let host = RecorderHost::new(RecorderHostOptions {
        executable: dir.path().join("missing-agent"),
        state_dir: dir.path().join("state"),
        cache_dir: cache_dir.clone(),
        output_folder: dir.path().join("output"),
        replay_scratch_folder: dir.path().join("replay"),
        obs_runtime_dir: dir.path().join("obs"),
    })
    .unwrap();

    host.set_server_origin(Some(origin)).await;
    let polled = timeout(Duration::from_secs(5), async {
        while requests.load(Ordering::Acquire) == 0 {
            sleep(Duration::from_millis(25)).await;
        }
        // Let the host process the response.
        sleep(Duration::from_millis(100)).await;
    })
    .await;
    assert!(polled.is_ok(), "timed out waiting for fallback poll");

    let mut watcher = CatalogWatcher::default();
    watcher.refresh_from_path(&cache_path).unwrap();
    let valorant = watcher.matcher().match_candidate(
        ProcessCandidate {
            path: Some(r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe"),
            executable: Some("VALORANT-Win64-Shipping.exe"),
            windows_binary: true,
            ..Default::default()
        },
        &RecordingSettings::default(),
    );
    assert!(
        valorant.is_some(),
        "fallback no-store response must not overwrite existing cached catalog"
    );

    let _ = host.shutdown().await;
    server_task.abort();
}
