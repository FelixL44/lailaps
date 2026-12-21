//! Local GGUF text embedder via `llama.cpp` (FEL-200: `S1` `bge-m3`, `S2`/`S3` `Qwen3-Embedding-0.6B`).
//!
//! 100 % offline: loads a SHA-256-pinned GGUF from `models/` and never touches the network.
//! Pooling comes from the GGUF metadata (`bge-m3` = CLS, `Qwen3-Embedding` = last token);
//! every vector is L2-normalised, optionally after Matryoshka truncation.

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{anyhow, Context, Result};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::{send_logs_to_tracing, LogOptions};

/// Max tokens per embedded text (chunks are ≤ ~800 est. tokens; longer inputs are truncated).
pub const EMBED_MAX_TOKENS: usize = 2048;

/// Qwen3-Embedding query instruction (documents are embedded without instruction, per model card).
pub const QWEN3_QUERY_INSTRUCTION: &str =
    "Given a short search query, retrieve the personal file or document the user is looking for";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingModelKind {
    BgeM3,
    Qwen3Embedding06B,
}

impl EmbeddingModelKind {
    pub fn gguf_rel_path(self) -> &'static str {
        match self {
            Self::BgeM3 => "models/bge-m3/bge-m3-q8_0.gguf",
            Self::Qwen3Embedding06B => "models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BgeM3 => "bge-m3-q8_0",
            Self::Qwen3Embedding06B => "qwen3-embedding-0.6b-q8_0",
        }
    }

    /// Decoder models keep a KV cache that must be cleared between independent sequences.
    fn is_causal(self) -> bool {
        matches!(self, Self::Qwen3Embedding06B)
    }
}

static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();

fn backend() -> &'static LlamaBackend {
    BACKEND.get_or_init(|| {
        send_logs_to_tracing(LogOptions::default());
        // Only this OnceLock ever calls init(), so "already initialised" cannot happen.
        LlamaBackend::init().expect("llama.cpp backend init")
    })
}

pub struct TextEmbedder {
    kind: EmbeddingModelKind,
    // Field order + manual Drop: the context borrows the boxed model, so it must be freed first.
    // Freeing both before process exit also keeps ggml-metal's residency-set assert happy.
    ctx: ManuallyDrop<RefCell<LlamaContext<'static>>>,
    model: ManuallyDrop<Box<LlamaModel>>,
    /// Matryoshka output dims (`None` = full native width).
    dims: Option<usize>,
    gguf_path: PathBuf,
}

impl TextEmbedder {
    pub fn load(
        workspace_root: &Path,
        kind: EmbeddingModelKind,
        dims: Option<usize>,
    ) -> Result<Self> {
        let gguf_path = workspace_root.join(kind.gguf_rel_path());
        anyhow::ensure!(
            gguf_path.is_file(),
            "Missing {} – run `indexer-pur setup` first",
            gguf_path.display()
        );
        let params = LlamaModelParams::default().with_n_gpu_layers(999);
        let model = Box::new(
            LlamaModel::load_from_file(backend(), &gguf_path, &params)
                .with_context(|| format!("Failed to load GGUF {}", gguf_path.display()))?,
        );
        // SAFETY: the Box's heap address is stable and `Drop` frees `ctx` before `model`.
        let model_ref: &'static LlamaModel = unsafe { &*std::ptr::from_ref::<LlamaModel>(&model) };
        let n = EMBED_MAX_TOKENS as u32;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) as i32;
        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n))
            .with_n_batch(n)
            .with_n_ubatch(n)
            .with_n_threads(threads)
            .with_n_threads_batch(threads)
            .with_embeddings(true);
        let ctx = model_ref
            .new_context(backend(), ctx_params)
            .map_err(|e| anyhow!("llama context: {e}"))?;
        let native = model.n_embd() as usize;
        if let Some(d) = dims {
            anyhow::ensure!(d > 0 && d <= native, "Matryoshka dims {d} > native {native}");
        }
        Ok(Self {
            kind,
            ctx: ManuallyDrop::new(RefCell::new(ctx)),
            model: ManuallyDrop::new(model),
            dims,
            gguf_path,
        })
    }

    pub fn kind(&self) -> EmbeddingModelKind {
        self.kind
    }

    pub fn dims(&self) -> usize {
        self.dims.unwrap_or(self.model.n_embd() as usize)
    }

    pub fn gguf_path(&self) -> &Path {
        &self.gguf_path
    }

    /// Embeds a document passage (no instruction).
    pub fn embed_document(&self, text: &str) -> Result<Vec<f32>> {
        self.embed_raw(text)
    }

    /// Embeds a search query (Qwen3 gets its instruction prefix; bge-m3 is symmetric).
    pub fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        match self.kind {
            EmbeddingModelKind::BgeM3 => self.embed_raw(query),
            EmbeddingModelKind::Qwen3Embedding06B => {
                self.embed_raw(&format!("Instruct: {QWEN3_QUERY_INSTRUCTION}\nQuery:{query}"))
            }
        }
    }

    fn embed_raw(&self, text: &str) -> Result<Vec<f32>> {
        let vocab = self.model.vocab();
        let mut tokens = vocab.tokenize(text.as_bytes(), true, false);
        tokens.truncate(EMBED_MAX_TOKENS);
        // Qwen3-Embedding pools the final <|endoftext|>; add it if the GGUF tokenizer did not.
        if self.kind.is_causal() && tokens.last() != Some(&vocab.eos()) {
            if tokens.len() == EMBED_MAX_TOKENS {
                tokens.pop();
            }
            tokens.push(vocab.eos());
        }
        anyhow::ensure!(!tokens.is_empty(), "empty token sequence");

        let mut ctx = self.ctx.borrow_mut();
        if self.kind.is_causal() {
            ctx.clear_kv_cache();
        }
        let mut batch = LlamaBatch::new(tokens.len(), 1);
        batch.add_sequence(&tokens, 0, false)?;
        ctx.decode(&mut batch).map_err(|e| anyhow!("llama decode: {e}"))?;
        let full = ctx
            .embeddings_seq_ith(0)
            .map_err(|_| anyhow!("no pooled embedding (pooling type NONE?)"))?;
        let mut v = full[..self.dims()].to_vec();
        l2_normalize(&mut v);
        Ok(v)
    }
}

impl Drop for TextEmbedder {
    fn drop(&mut self) {
        // SAFETY: each field is dropped exactly once, context before the model it borrows.
        unsafe {
            ManuallyDrop::drop(&mut self.ctx);
            ManuallyDrop::drop(&mut self.model);
        }
    }
}

pub fn l2_normalize(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// Cross-lingual sanity check on the real pinned GGUF (skipped if `setup` has not run).
    #[test]
    fn qwen3_ranks_cross_lingual_paraphrase_above_unrelated_text() {
        let root = repo_root();
        if !root
            .join(EmbeddingModelKind::Qwen3Embedding06B.gguf_rel_path())
            .is_file()
        {
            eprintln!("skipping: Qwen3 GGUF not downloaded");
            return;
        }
        let e = TextEmbedder::load(&root, EmbeddingModelKind::Qwen3Embedding06B, Some(512)).unwrap();
        let q = e.embed_query("Studienbescheinigung Universität Mexiko").unwrap();
        let rel = e
            .embed_document("UNIVERSIDAD DE GUADALAJARA. Constancia de estudios: el alumno está inscrito en el semestre 2024B.")
            .unwrap();
        let unrel = e
            .embed_document("Rezept: Apfelkuchen mit Zimt, 200 g Mehl, 3 Eier, 45 Minuten backen.")
            .unwrap();
        assert_eq!(q.len(), 512);
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        assert!(dot(&q, &rel) > dot(&q, &unrel) + 0.05);
    }
}
