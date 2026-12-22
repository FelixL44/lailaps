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
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::{send_logs_to_tracing, LogOptions};

/// Max tokens per embedded text (chunks are ≤ ~800 est. tokens; longer inputs are truncated).
pub const EMBED_MAX_TOKENS: usize = 2048;
/// Search-time context: instruction + query fit easily. KV cache and compute buffers scale with
/// the context, so the warm daemon saves ~8× of both versus the indexing context.
pub const QUERY_MAX_TOKENS: usize = 256;

/// Document tokens the cross-encoder sees per candidate (latency scales linearly with this).
pub const RERANK_MAX_DOC_TOKENS: usize = 256;
/// Candidates per reranker decode call; each prompt is ≤ `RERANK_SEQ_TOKENS` (template + query + doc).
/// Measured on M5/Metal: 8-way batching was *slower* (unified-KV attention cost) and 8× the KV RAM.
const RERANK_SEQS: usize = 1;
const RERANK_SEQ_TOKENS: usize = 448;

/// Qwen3-Reranker instruction (the GGUF's default says "web search"; ours is personal files).
pub const RERANK_INSTRUCTION: &str =
    "Given a short search query, judge whether this personal file is the one the user is looking for";

/// Qwen3-Embedding query instruction (documents are embedded without instruction, per model card).
pub const QWEN3_QUERY_INSTRUCTION: &str =
    "Given a short search query, retrieve the personal file or document the user is looking for";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingModelKind {
    BgeM3,
    Qwen3Embedding06B,
    /// `S7` ceiling only (opt-in `setup --ceiling`), never loaded by the product.
    Qwen3Embedding4B,
    /// Cross-encoder (`S6`, FEL-202): RANK pooling over the yes/no classifier head.
    Qwen3Reranker06B,
}

impl EmbeddingModelKind {
    pub fn gguf_rel_path(self) -> &'static str {
        match self {
            Self::BgeM3 => "models/bge-m3/bge-m3-q8_0.gguf",
            Self::Qwen3Embedding06B => "models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf",
            Self::Qwen3Embedding4B => "models/qwen3-embedding/Qwen3-Embedding-4B-Q8_0.gguf",
            Self::Qwen3Reranker06B => "models/qwen3-reranker/qwen3-reranker-0.6b-q8_0.gguf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BgeM3 => "bge-m3-q8_0",
            Self::Qwen3Embedding06B => "qwen3-embedding-0.6b-q8_0",
            Self::Qwen3Embedding4B => "qwen3-embedding-4b-q8_0",
            Self::Qwen3Reranker06B => "qwen3-reranker-0.6b-q8_0",
        }
    }

    /// Decoder models keep a KV cache that must be cleared between independent sequences.
    fn is_causal(self) -> bool {
        matches!(self, Self::Qwen3Embedding06B | Self::Qwen3Embedding4B | Self::Qwen3Reranker06B)
    }

    /// Qwen3-Embedding family: last-token pooling over an appended EOS, instruction on queries.
    fn is_qwen_embedding(self) -> bool {
        matches!(self, Self::Qwen3Embedding06B | Self::Qwen3Embedding4B)
    }
}

static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();

fn backend() -> &'static LlamaBackend {
    BACKEND.get_or_init(|| {
        // llama.cpp load chatter is noise; real failures surface as `Result` errors.
        send_logs_to_tracing(LogOptions::default().with_logs_enabled(false));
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
    max_tokens: usize,
    gguf_path: PathBuf,
}

impl TextEmbedder {
    /// Indexing embedder (`EMBED_MAX_TOKENS` context for document chunks).
    pub fn load(workspace_root: &Path, kind: EmbeddingModelKind, dims: Option<usize>) -> Result<Self> {
        Self::load_with_context(workspace_root, kind, dims, EMBED_MAX_TOKENS)
    }

    /// Warm search embedder: same weights, `QUERY_MAX_TOKENS` context (far less RAM).
    pub fn load_for_queries(workspace_root: &Path, kind: EmbeddingModelKind, dims: Option<usize>) -> Result<Self> {
        Self::load_with_context(workspace_root, kind, dims, QUERY_MAX_TOKENS)
    }

    fn load_with_context(
        workspace_root: &Path,
        kind: EmbeddingModelKind,
        dims: Option<usize>,
        max_tokens: usize,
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
        let (n, seqs) = if kind == EmbeddingModelKind::Qwen3Reranker06B {
            ((RERANK_SEQS * RERANK_SEQ_TOKENS) as u32, RERANK_SEQS as u32)
        } else {
            (max_tokens as u32, 1)
        };
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) as i32;
        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n))
            .with_n_batch(n)
            .with_n_ubatch(n)
            .with_n_seq_max(seqs)
            .with_kv_unified(true)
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
            max_tokens,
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
            EmbeddingModelKind::BgeM3 | EmbeddingModelKind::Qwen3Reranker06B => self.embed_raw(query),
            EmbeddingModelKind::Qwen3Embedding06B | EmbeddingModelKind::Qwen3Embedding4B => {
                self.embed_raw(&format!("Instruct: {QWEN3_QUERY_INSTRUCTION}\nQuery:{query}"))
            }
        }
    }

    fn embed_raw(&self, text: &str) -> Result<Vec<f32>> {
        anyhow::ensure!(self.kind != EmbeddingModelKind::Qwen3Reranker06B, "use rerank_logit() for the reranker");
        let vocab = self.model.vocab();
        let mut tokens = vocab.tokenize(text.as_bytes(), true, false);
        tokens.truncate(self.max_tokens);
        // Qwen3-Embedding pools the final <|endoftext|>; add it if the GGUF tokenizer did not.
        if self.kind.is_qwen_embedding() && tokens.last() != Some(&vocab.eos()) {
            if tokens.len() == self.max_tokens {
                tokens.pop();
            }
            tokens.push(vocab.eos());
        }
        let full = self.pooled(&tokens)?;
        let mut v = full[..self.dims()].to_vec();
        l2_normalize(&mut v);
        Ok(v)
    }

    /// Cross-encoder relevance of each document as yes-vs-no log-odds (`S6`). Template text is
    /// tokenized with special tokens; query/documents are not, so file contents cannot inject chat
    /// markup.
    pub fn rerank_logits(&self, query: &str, documents: &[&str]) -> Result<Vec<f32>> {
        anyhow::ensure!(self.kind == EmbeddingModelKind::Qwen3Reranker06B, "{} is not a reranker", self.kind.label());
        let vocab = self.model.vocab();
        let special = |s: &str| vocab.tokenize(s.as_bytes(), false, true);
        let plain = |s: &str, cap: usize| {
            let mut t = vocab.tokenize(s.as_bytes(), false, false);
            t.truncate(cap);
            t
        };
        let mut head = special(&format!(
            "<|im_start|>system\nJudge whether the Document meets the requirements based on the Query and the Instruct provided. Note that the answer can only be \"yes\" or \"no\".<|im_end|>\n<|im_start|>user\n<Instruct>: {RERANK_INSTRUCTION}\n<Query>: "
        ));
        head.extend(plain(query, 64));
        head.extend(special("\n<Document>: "));
        let tail = special("<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n");
        let prompts: Vec<Vec<LlamaToken>> = documents
            .iter()
            .map(|d| [head.as_slice(), &plain(d, RERANK_MAX_DOC_TOKENS), &tail].concat())
            .collect();

        let mut out = Vec::with_capacity(prompts.len());
        let mut ctx = self.ctx.borrow_mut();
        for group in prompts.chunks(RERANK_SEQS) {
            ctx.clear_kv_cache();
            let mut batch = LlamaBatch::new(group.iter().map(Vec::len).sum(), group.len() as i32);
            for (seq, t) in group.iter().enumerate() {
                batch.add_sequence(t, seq as i32, false)?;
            }
            ctx.decode(&mut batch).map_err(|e| anyhow!("llama decode: {e}"))?;
            for seq in 0..group.len() {
                // RANK pooling with 2 labels yields softmax([yes, no]) (GGUF `classifier.output_labels`).
                let p = ctx
                    .embeddings_seq_ith(seq as i32)
                    .map_err(|_| anyhow!("reranker returned no RANK output"))?;
                anyhow::ensure!(p.len() >= 2, "reranker returned {} outputs", p.len());
                out.push(p[0].max(1e-7).ln() - p[1].max(1e-7).ln());
            }
        }
        Ok(out)
    }

    fn pooled(&self, tokens: &[LlamaToken]) -> Result<Vec<f32>> {
        anyhow::ensure!(!tokens.is_empty(), "empty token sequence");
        let mut ctx = self.ctx.borrow_mut();
        if self.kind.is_causal() {
            ctx.clear_kv_cache();
        }
        let mut batch = LlamaBatch::new(tokens.len(), 1);
        batch.add_sequence(tokens, 0, false)?;
        ctx.decode(&mut batch).map_err(|e| anyhow!("llama decode: {e}"))?;
        Ok(ctx
            .embeddings_seq_ith(0)
            .map_err(|_| anyhow!("no pooled embedding (pooling type NONE?)"))?
            .to_vec())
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

    /// Real-model reranker check + latency probe (skipped if `setup` has not run).
    #[test]
    fn qwen3_reranker_prefers_matching_document() {
        let root = repo_root();
        if !root.join(EmbeddingModelKind::Qwen3Reranker06B.gguf_rel_path()).is_file() {
            eprintln!("skipping: Qwen3 reranker GGUF not downloaded");
            return;
        }
        let r = TextEmbedder::load(&root, EmbeddingModelKind::Qwen3Reranker06B, None).unwrap();
        let q = "Notenauszug Auslandssemester Mexiko";
        let rel = "[es | transcript_UDEM.pdf | Studium/Mexiko]\nUNIVERSIDAD DE MONTERREY Kardex / Transcript of records: Finanzas 9.5, Marketing 8.7, Semestre otoño 2019";
        let unrel = "[de | rezept.txt | Kochen]\nApfelkuchen mit Zimt, 200 g Mehl, 3 Eier, 45 Minuten backen.";
        let t = std::time::Instant::now();
        let l = r.rerank_logits(q, &[rel, unrel]).unwrap();
        let (a, b) = (l[0], l[1]);
        // Batched scoring must match one-at-a-time scoring.
        let solo = r.rerank_logits(q, &[rel]).unwrap()[0];
        assert!((solo - a).abs() < 0.05, "batched {a} vs solo {solo}");
        eprintln!("rerank logits rel {a:.2} unrel {b:.2} in {:?} for 2 docs (cold)", t.elapsed());
        let long = format!("{rel} {}", "Finanzas Marketing Semestre ".repeat(80));
        let t = std::time::Instant::now();
        let docs = vec![long.as_str(); 20];
        r.rerank_logits(q, &docs).unwrap();
        eprintln!("warm: 20 docs x {RERANK_MAX_DOC_TOKENS} tokens in {:?}", t.elapsed());
        assert!(a > b + 1.0, "rel {a} vs unrel {b}");
    }
}
