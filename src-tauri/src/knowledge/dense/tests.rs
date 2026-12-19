use super::*;
use std::{net::TcpListener, thread, time::Duration};

struct Project(PathBuf, String);

impl Project {
    fn new() -> Self {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let dir =
            std::env::temp_dir().join(format!("pumice-vectors-{}", u64::from_le_bytes(nonce)));
        fs::create_dir(&dir).unwrap();
        let id = kb_create_in(&dir, "Test", "").unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        Self(dir, id)
    }
    fn configure(&self, url: &str, model: &str) {
        let cfg = json!({"enabled":true,"url":url,"model":model});
        write_atomic(&kb_root(&self.0).join("embeddings.json"), &cfg).unwrap();
    }
    fn search(&self) -> Value {
        kb_search_in(&self.0, &self.1, "orchard", 5, 0.24).unwrap()
    }
    fn add(&self, name: &str, text: &str) -> Value {
        kb_ingest_upload_in(&self.0, &self.1, name, text.as_bytes().to_vec()).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Each expected request supplies its batch size and response dimension. Zero simulates HTTP 503.
fn mock(plan: Vec<(usize, usize)>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let worker = thread::spawn(move || {
        for (len, dim) in plan {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    _ => panic!("Missing embedding request"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0)
            }
            assert!(headers.starts_with("POST /v1/embeddings HTTP/1.1"));
            let size = headers
                .to_ascii_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            let items = body["input"].as_array().unwrap();
            assert_eq!(items.len(), len);
            assert!(matches!(body["model"].as_str(), Some("a" | "b")));
            let (code, data) = if dim == 0 {
                ("503 Unavailable", json!({}))
            } else {
                let rows: Vec<_> = items
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, text)| {
                        let mut v = vec![0; dim];
                        v[usize::from(!text.as_str().unwrap().starts_with("orchard"))] = 3;
                        json!({"index":i,"embedding":v})
                    })
                    .collect();
                ("200 OK", json!({"data":rows,"model":body["model"]}))
            };
            let reply = data.to_string();
            write!(
                socket,
                "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
    });
    (url, worker)
}

#[test]
fn batches_reorder_normalize_and_failed_reindex_preserves_index() {
    let p = Project::new();
    let (url, server) = mock(vec![(16, 2), (1, 2), (1, 2), (16, 3), (1, 0)]);
    p.configure(&url, "a");
    let text = (0..17)
        .map(|i| {
            format!(
                "{} {}",
                if i == 0 { "orchard" } else { "tree" },
                "z".repeat(540)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let result = p.add("rows.txt", &text);
    assert_eq!(result["project"]["dense"]["dim"], 2);
    let hit = p.search();
    assert_eq!(hit["hybrid"], true);
    assert_eq!(hit["hits"][0]["location"], "L1-L1");
    assert_eq!(hit["hits"][0]["score"], 1.0);
    let path = index_path(&p.0, &p.1);
    let original = fs::read(&path).unwrap();
    assert!(reindex(&p.0, &p.1).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
    server.join().unwrap();
}

#[test]
fn disabled_offline_and_http_errors_preserve_cpu_results() {
    let p = Project::new();
    assert_eq!(config(&p.0)["enabled"], false);
    p.add("fruit.txt", "orchard");
    let original = p.search()["hits"].clone();
    assert_eq!(original.as_array().unwrap().len(), 1);
    let (url, server) = mock(vec![(1, 0), (1, 0)]);
    p.configure(&url, "a");
    assert_eq!(p.search()["hits"], original);
    assert!(p.add("other.txt", "pond")["warning"].is_string());
    server.join().unwrap();
    let result = p.search();
    assert_eq!(result["hybrid"], false);
    assert!(result["warning"].is_string());
    assert_eq!(result["hits"][0]["docName"], "fruit.txt");
}

#[test]
fn model_and_dimension_changes_require_reindex() {
    let p = Project::new();
    let (url, server) = mock(vec![(1, 2), (1, 2), (1, 2), (1, 2), (1, 3)]);
    p.configure(&url, "a");
    p.add("apple.txt", "orchard");
    p.configure(&url, "b");
    let result = p.search();
    assert_eq!(result["hybrid"], false);
    assert!(result["warning"].as_str().unwrap().contains("Re-index"));
    assert_eq!(reindex(&p.0, &p.1).unwrap()["dense"]["model"], "b");
    assert_eq!(p.search()["hybrid"], true);
    assert_eq!(p.search()["hybrid"], false);
    server.join().unwrap();
}

#[test]
fn rrf_rewards_agreement_without_reordering_cpu_fallback() {
    let entry = |i| (0.75, i, json!({"score":0.75}));
    let ranked = fuse(vec![entry(1), entry(2)], vec![entry(3), entry(2)]);
    assert_eq!(ranked.iter().map(|v| v.1).collect::<Vec<_>>(), [2, 1, 3]);
    assert!((ranked[0].0 - 2.0 / 62.0).abs() < 1e-6);
    assert_eq!(fuse(vec![entry(3), entry(1)], vec![])[0].1, 3);
}

#[test]
fn credentials_are_scoped_and_never_serialized() {
    let old = json!({"url":"http://127.0.0.1:1234/v1","auth":true,"model":"a"});
    let mut input =
        json!({"url":"http://localhost:11434","model":"b","enabled":true,"secret":"unused"});
    let next = validated(&input, &old, "", false).unwrap();
    assert_eq!(next["auth"], false);
    assert_eq!(next["url"], "http://localhost:11434/v1");
    assert_ne!(scope(&next), next["url"].as_str().unwrap());
    assert!(!validated(&input, &old, "fixture-token", false)
        .unwrap()
        .to_string()
        .contains("fixture-token"));
    assert!(next.get("secret").is_none());
    input["url"] = json!("http://example.invalid/v1");
    assert!(validated(&input, &old, "", false).is_err());
}

#[test]
fn mock_dense_rank_promotes_shared_hit_over_cpu_leader() {
    let p = Project::new();
    let query = embed_cpu("orchard");
    let zeros = vec![0.0; DIM];
    // A leads the CPU list alone, B qualifies for both lists, C only for dense.
    let chunks = vec![
        json!({"id":"A","text":"plain orchard","vec":query}),
        json!({"id":"B","text":"orchard","vec":zeros}),
        json!({"id":"C","text":"orchardist","vec":zeros}),
    ];
    let mut chunks = chunks;
    chunks[2]["vec"] = json!(query.iter().map(|x| -x).collect::<Vec<_>>());
    rewrite_index_filtered(&p.0, &p.1, &HashSet::new(), &chunks).unwrap();
    assert_eq!(p.search()["hits"][0]["id"], "A");
    let (url, server) = mock(vec![(3, 2), (1, 2)]);
    p.configure(&url, "a");
    reindex(&p.0, &p.1).unwrap();
    let result = p.search();
    assert_eq!(result["hits"][0]["id"], "B");
    assert_eq!(result["hits"].as_array().unwrap().len(), 3);
    server.join().unwrap();
}
