use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ort::{session::Session, value::Tensor};
use sha2::{Digest, Sha256};
use tokenizers::{Tokenizer, TruncationParams};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

pub const DIMS: usize = 384;
const MAX_TOKENS: usize = 512;
const LOAD_WAIT: Duration = Duration::from_secs(10);

// The int8 export is 118 MB on disk, cosine 0.997 against fp32.
pub const MODEL_URL: &str = "https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78/";
const MODEL_FILE: &str = "model_quantized.onnx";
const FILES: [(&str, &str); 5] = [
    (
        MODEL_FILE,
        "f80102d3f2a1229f387d3c81909990d8945513e347b0eab049f7de3c6f98c193",
    ),
    (
        "tokenizer.json",
        "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
    ),
    (
        "config.json",
        "cb99455288675345e1a4f411438d5d0adbba5fbd3a67ea4fb03c015433b996c1",
    ),
    (
        "tokenizer_config.json",
        "a1d6bc8734a6f635dc158508bef000f8e2e5a759c7d92f984b2c86e5ff53425b",
    ),
    (
        "special_tokens_map.json",
        "d05497f1da52c5e09554c0cd874037a083e1dc1b9cfd48034d1c717f1afc07a7",
    ),
];
static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
const MAX_MODEL_BYTES: u64 = 130 << 20;
const MAX_SMALL_BYTES: u64 = 20 << 20;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotReady,
    Failed(String),
}

type Hook = Box<dyn Fn(Arc<Embedder>) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

struct Loaded {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
}

#[derive(Default)]
struct State {
    started: bool,
    loaded: Option<Arc<Loaded>>,
    loading: Option<watch::Receiver<bool>>,
    failed: Option<(Instant, String)>,
    last_use: Option<Instant>,
}

pub struct Embedder {
    dir: PathBuf,
    url: String,
    sums: Vec<(String, String)>,
    pub idle_after: Duration,
    retry_after: Duration,
    state: Mutex<State>,
    on_ready: OnceLock<Hook>,
}

impl Embedder {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        let sums = FILES
            .iter()
            .map(|(f, s)| (f.to_string(), s.to_string()))
            .collect();
        Self::with(dir, MODEL_URL.into(), sums, Duration::from_secs(600))
    }

    pub fn with(
        dir: PathBuf,
        url: String,
        sums: Vec<(String, String)>,
        idle_after: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            dir,
            url,
            sums,
            idle_after,
            retry_after: Duration::from_secs(60),
            state: Default::default(),
            on_ready: OnceLock::new(),
        })
    }

    pub fn on_ready(&self, hook: Hook) {
        let _ = self.on_ready.set(hook);
    }

    pub fn installed(&self) -> bool {
        self.sums
            .iter()
            .all(|(file, _)| self.dir.join(file).exists())
    }

    pub fn loaded(&self) -> bool {
        self.lock().loaded.is_some()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // A missing model downloads and loads now; an installed one loads on the first embed.
    pub fn start(self: &Arc<Self>) {
        let first = !std::mem::replace(&mut self.lock().started, true);
        if !first {
            return;
        }
        if !self.installed() {
            self.begin_load();
        }
        if self.idle_after.is_zero() {
            return;
        }
        let weak = Arc::downgrade(self);
        let tick = (self.idle_after / 4).clamp(Duration::from_millis(50), Duration::from_secs(30));
        laravel::task::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                let Some(embedder) = weak.upgrade() else {
                    return;
                };
                embedder.unload_idle();
            }
        });
    }

    pub fn unload_idle(&self) -> bool {
        let mut state = self.lock();
        let idle = state
            .last_use
            .is_none_or(|at| at.elapsed() >= self.idle_after);
        // An in-flight embed still holds the model; unloading now would let a reload briefly double the memory.
        let in_use = state
            .loaded
            .as_ref()
            .is_some_and(|l| Arc::strong_count(l) > 1);
        if state.loaded.is_none() || !idle || in_use {
            return false;
        }
        state.loaded = None;
        true
    }

    fn begin_load(self: &Arc<Self>) -> watch::Receiver<bool> {
        let mut state = self.lock();
        if let Some(rx) = &state.loading {
            return rx.clone();
        }
        let (tx, rx) = watch::channel(false);
        state.loading = Some(rx.clone());
        drop(state);
        let this = self.clone();
        laravel::task::spawn(async move {
            let result = this.load().await;
            let ok = result.is_ok();
            {
                let mut state = this.lock();
                state.loading = None;
                match result {
                    Ok(loaded) => {
                        state.failed = None;
                        state.loaded = Some(Arc::new(loaded));
                        state.last_use = Some(Instant::now());
                    }
                    Err(error) => {
                        eprintln!("memory embedder failed to load: {error}");
                        state.failed = Some((Instant::now(), error));
                    }
                }
            }
            // Runs before waiters are released so the first lookup sees notes saved while unloaded.
            if ok && let Some(hook) = this.on_ready.get() {
                hook(this.clone()).await;
            }
            let _ = tx.send(true);
        });
        rx
    }

    async fn load(&self) -> Result<Loaded, String> {
        self.download()
            .await
            .map_err(|e| format!("download: {e}"))?;
        let (dir, sums) = (self.dir.clone(), self.sums.clone());
        laravel::task::spawn_blocking(move || {
            let result = (|| {
                let env = ENV.get_or_init(|| {
                    ort::init()
                        .with_name("legos")
                        .with_telemetry(false)
                        .build()
                        .map_err(|e| e.to_string())
                });
                let env = env.as_ref().map_err(Clone::clone)?;
                let session = Session::builder(env)
                    .and_then(|mut b| b.commit_from_file(dir.join(MODEL_FILE)))
                    .map_err(|e| e.to_string())?;
                let mut tokenizer =
                    Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| e.to_string())?;
                tokenizer
                    .with_truncation(Some(TruncationParams {
                        max_length: MAX_TOKENS,
                        ..Default::default()
                    }))
                    .map_err(|e| e.to_string())?;
                Ok(Loaded {
                    session: Mutex::new(session),
                    tokenizer,
                })
            })();
            // A corrupt file on disk would fail every retry; drop it so the next load downloads it again.
            if result.is_err() {
                purge_corrupt(&dir, &sums);
            }
            result
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn download(&self) -> Result<(), String> {
        tokio::fs::create_dir_all(&self.dir)
            .await
            .map_err(|e| e.to_string())?;
        for (file, sum) in &self.sums {
            let path = self.dir.join(file);
            if path.exists() {
                continue;
            }
            let max = if file == MODEL_FILE {
                MAX_MODEL_BYTES
            } else {
                MAX_SMALL_BYTES
            };
            let remote = if file == MODEL_FILE {
                format!("onnx/{file}")
            } else {
                file.clone()
            };
            fetch(&format!("{}{remote}", self.url), &path, sum, max)
                .await
                .map_err(|e| format!("{file}: {e}"))?;
        }
        Ok(())
    }

    // A model still downloading, or a failed load that is not due for a retry, is NotReady at once.
    async fn ready(self: &Arc<Self>) -> Result<Arc<Loaded>, Error> {
        let mut rx = {
            let mut state = self.lock();
            state.last_use = Some(Instant::now());
            if let Some(loaded) = &state.loaded {
                return Ok(loaded.clone());
            }
            if !state.started {
                return Err(Error::NotReady);
            }
            if let Some((at, _)) = &state.failed
                && (at.elapsed() < self.retry_after || !self.installed())
            {
                return Err(Error::NotReady);
            }
            drop(state);
            self.begin_load()
        };
        if !self.installed() {
            return Err(Error::NotReady);
        }
        let _ = tokio::time::timeout(LOAD_WAIT, rx.wait_for(|done| *done)).await;
        self.lock().loaded.clone().ok_or(Error::NotReady)
    }

    async fn embed(self: &Arc<Self>, prefix: &str, text: &str) -> Result<Vec<f32>, Error> {
        let loaded = self.ready().await?;
        let input = format!("{prefix}{text}");
        let vector = laravel::task::spawn_blocking(move || encode(&loaded, &input))
            .await
            .map_err(|e| Error::Failed(e.to_string()))?
            .map_err(Error::Failed)?;
        self.lock().last_use = Some(Instant::now());
        Ok(vector)
    }

    pub async fn embed_passage(self: &Arc<Self>, text: &str) -> Result<Vec<f32>, Error> {
        self.embed("passage: ", text).await
    }

    pub async fn embed_query(self: &Arc<Self>, text: &str) -> Result<Vec<f32>, Error> {
        self.embed("query: ", text).await
    }
}

// Mean pooling over the attention mask, then L2 normalisation.
fn encode(loaded: &Loaded, text: &str) -> Result<Vec<f32>, String> {
    let encoding = loaded
        .tokenizer
        .encode(text, true)
        .map_err(|e| e.to_string())?;
    let len = encoding.get_ids().len();
    let ids: Vec<i64> = encoding.get_ids().iter().map(|&v| i64::from(v)).collect();
    let mask: Vec<i64> = encoding
        .get_attention_mask()
        .iter()
        .map(|&v| i64::from(v))
        .collect();
    let shape = vec![1_i64, len as i64];
    let inputs = ort::inputs![
        "input_ids" => Tensor::from_array((shape.clone(), ids)).map_err(|e| e.to_string())?,
        "attention_mask" => Tensor::from_array((shape.clone(), mask.clone())).map_err(|e| e.to_string())?,
        "token_type_ids" => Tensor::from_array((shape, vec![0_i64; len])).map_err(|e| e.to_string())?,
    ];
    let mut session = loaded
        .session
        .lock()
        .map_err(|_| "embedder poisoned".to_string())?;
    let outputs = session.run(inputs).map_err(|e| e.to_string())?;
    let (shape, data) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    if shape.len() != 3 || shape[2] as usize != DIMS || shape[1] as usize != len {
        return Err(format!("unexpected embedder output shape {shape:?}"));
    }
    let mut pooled = vec![0_f32; DIMS];
    let kept = mask.iter().sum::<i64>().max(1) as f32;
    for (token, row) in data.as_chunks::<DIMS>().0.iter().enumerate() {
        if mask[token] == 1 {
            pooled.iter_mut().zip(row).for_each(|(sum, v)| *sum += v);
        }
    }
    pooled.iter_mut().for_each(|v| *v /= kept);
    let norm = pooled.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    pooled.iter_mut().for_each(|v| *v /= norm);
    Ok(pooled)
}

fn purge_corrupt(dir: &Path, sums: &[(String, String)]) {
    for (file, want) in sums {
        let path = dir.join(file);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let got: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != *want {
            eprintln!("memory model file {file} failed its checksum; removing it");
            let _ = std::fs::remove_file(&path);
        }
    }
}

async fn fetch(url: &str, path: &Path, want_sum: &str, max: u64) -> Result<(), String> {
    let part = path.with_extension("part");
    let result = fetch_part(url, &part, want_sum, max).await;
    match result {
        Ok(()) => tokio::fs::rename(&part, path)
            .await
            .map_err(|e| e.to_string()),
        Err(error) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(error)
        }
    }
}

async fn fetch_part(url: &str, part: &Path, want_sum: &str, max: u64) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("status {}", response.status().as_u16()));
    }
    let expected = response.content_length();
    let mut out = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part)
        .await
        .map_err(|e| e.to_string())?;
    let (mut sum, mut total) = (Sha256::new(), 0_u64);
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        total += chunk.len() as u64;
        if total > max {
            return Err(format!("body exceeds {max} bytes"));
        }
        sum.update(&chunk);
        out.write_all(&chunk).await.map_err(|e| e.to_string())?;
    }
    out.flush().await.map_err(|e| e.to_string())?;
    out.sync_all().await.map_err(|e| e.to_string())?;
    if expected.is_some_and(|n| n != total) {
        return Err("unexpected EOF".into());
    }
    let got: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != want_sum {
        return Err("sha256 mismatch".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn in_app<F: Future<Output = ()>>(body: impl FnOnce() -> F) {
        let app = laravel::prelude::Application::configure()
            .try_create()
            .unwrap();
        app.boot().await.unwrap();
        app.scope(async || body().await).await;
    }
    use tokio::io::AsyncReadExt;

    async fn serve(body: &'static [u8], claimed: usize) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        laravel::task::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = [0; 1024];
                let _ = socket.read(&mut buf).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-length: {claimed}\r\nconnection: close\r\n\r\n"
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(body).await;
            }
        });
        url
    }

    fn sums(sum: &str) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(file, _)| (file.to_string(), sum.to_string()))
            .collect()
    }

    #[test]
    fn corrupt_model_files_are_removed_so_they_download_again() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("good"), "x").unwrap();
        std::fs::write(dir.path().join("bad"), "tampered").unwrap();
        purge_corrupt(
            dir.path(),
            &[("good".into(), X_SUM.into()), ("bad".into(), X_SUM.into())],
        );
        assert!(dir.path().join("good").exists() && !dir.path().join("bad").exists());
    }

    const X_SUM: &str = "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881";

    #[tokio::test]
    async fn download_fetches_missing_files_and_rejects_truncation() {
        in_app(|| async {
            let dir = tempfile::tempdir().unwrap();
            let short = Embedder::with(
                dir.path().into(),
                serve(b"short", 10).await,
                sums(X_SUM),
                Duration::ZERO,
            );
            assert!(short.download().await.is_err());
            assert_eq!(
                std::fs::read_dir(dir.path()).unwrap().count(),
                0,
                "partial files left behind"
            );

            let ok = Embedder::with(
                dir.path().into(),
                serve(b"x", 1).await,
                sums(X_SUM),
                Duration::ZERO,
            );
            ok.download().await.unwrap();
            assert!(ok.installed());
        })
        .await;
    }

    #[tokio::test]
    async fn download_rejects_checksum_mismatch_and_oversize() {
        in_app(|| async {
            let dir = tempfile::tempdir().unwrap();
            let tampered = Embedder::with(
                dir.path().into(),
                serve(b"tampered", 8).await,
                sums(X_SUM),
                Duration::ZERO,
            );
            assert!(tampered.download().await.unwrap_err().contains("sha256"));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
            let url = serve(b"toolong", 7).await;
            let path = dir.path().join("f");
            assert!(
                fetch(&url, &path, "", 4)
                    .await
                    .unwrap_err()
                    .contains("exceeds")
            );
            assert!(!path.with_extension("part").exists());
        })
        .await;
    }

    #[tokio::test]
    async fn embed_before_start_is_not_ready() {
        in_app(|| async {
            let embedder = Embedder::new(tempfile::tempdir().unwrap().path().into());
            assert_eq!(embedder.embed_query("x").await, Err(Error::NotReady));
        })
        .await;
    }

    fn model_dir() -> Option<PathBuf> {
        std::env::var_os("LEGOS_E2E_MODEL_DIR").map(PathBuf::from)
    }

    #[tokio::test]
    async fn local_model_ranks_indonesian_and_english_and_unloads_when_idle() {
        let Some(dir) = model_dir() else { return };
        in_app(|| async move {
            let embedder = Embedder::with(
                dir,
                MODEL_URL.into(),
                FILES
                    .iter()
                    .map(|(f, s)| (f.to_string(), s.to_string()))
                    .collect(),
                Duration::from_millis(400),
            );
            embedder.start();
            assert!(
                !embedder.loaded(),
                "an installed model loads on first embed, not on start"
            );
            let q = embedder
                .embed_query("kapan boleh deploy ke production?")
                .await
                .unwrap();
            assert_eq!(q.len(), DIMS);
            let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
            let id = dot(
                &q,
                &embedder
                    .embed_passage("Deploy ke production hanya hari Selasa")
                    .await
                    .unwrap(),
            );
            let en = dot(
                &q,
                &embedder
                    .embed_passage("Production deploys happen on Tuesdays only")
                    .await
                    .unwrap(),
            );
            let food = dot(
                &q,
                &embedder
                    .embed_passage("Resep nasi goreng pakai kecap manis")
                    .await
                    .unwrap(),
            );
            assert!(
                id > food && en > food,
                "ranking id={id} en={en} food={food}"
            );
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!embedder.loaded(), "model should unload when idle");
            embedder.embed_query("again").await.unwrap();
            assert!(embedder.loaded(), "model reloads on the next embed");
        })
        .await;
    }

    // ort_top5 comes from onnxruntime 1.31 (Python) on the same files; go_top5 is what the Go hugot embedder returned and differs from it (see the PR).
    #[tokio::test]
    async fn top5_agrees_with_the_onnxruntime_reference() {
        let Some(dir) = model_dir() else { return };
        in_app(|| async move {
            let corpus: serde_json::Value =
                serde_json::from_str(include_str!("../../../../testdata/memory-corpus.json"))
                    .unwrap();
            let embedder = Embedder::with(
                dir,
                MODEL_URL.into(),
                FILES
                    .iter()
                    .map(|(f, s)| (f.to_string(), s.to_string()))
                    .collect(),
                Duration::ZERO,
            );
            embedder.start();
            let mut notes = vec![];
            for note in corpus["notes"].as_array().unwrap() {
                notes.push((
                    note["id"].as_str().unwrap(),
                    embedder
                        .embed_passage(note["text"].as_str().unwrap())
                        .await
                        .unwrap(),
                ));
            }
            let mut overlap = 0;
            for query in corpus["queries"].as_array().unwrap() {
                let q = embedder.embed_query(query.as_str().unwrap()).await.unwrap();
                let mut ranked: Vec<(f32, &str)> = notes
                    .iter()
                    .map(|(id, v)| (q.iter().zip(v).map(|(a, b)| (a - b) * (a - b)).sum(), *id))
                    .collect();
                ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
                let got: Vec<&str> = ranked.iter().take(5).map(|r| r.1).collect();
                let want: Vec<&str> = corpus["ort_top5"][query.as_str().unwrap()]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect();
                assert!(
                    want.contains(&got[0]),
                    "top-1 of {query}: {got:?} vs {want:?}"
                );
                overlap += got.iter().filter(|id| want.contains(id)).count();
            }
            // Dynamic int8 kernels differ slightly between ONNX Runtime builds, so near-ties at rank 4–5 may swap.
            assert!(
                overlap >= 45,
                "top-5 overlap {overlap}/50 with the reference"
            );
        })
        .await;
    }
}
