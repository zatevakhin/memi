use candle_core::{D, DType, Device, Result, Tensor};
use candle_nn::{
    Embedding, LayerNorm, Linear, Module, VarBuilder, embedding, layer_norm, linear, ops,
};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub(super) struct Config {
    vocab_size: usize,
    hidden_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    intermediate_size: usize,
    pub max_position_embeddings: usize,
    type_vocab_size: usize,
    layer_norm_eps: f64,
    #[serde(default = "gelu")]
    hidden_act: String,
    position_embedding_type: Option<String>,
}

fn gelu() -> String {
    "gelu".into()
}

struct Layer {
    q: Linear,
    k: Linear,
    v: Linear,
    out: Linear,
    attention_norm: LayerNorm,
    up: Linear,
    down: Linear,
    output_norm: LayerNorm,
}

impl Layer {
    fn load(config: &Config, vb: VarBuilder<'_>) -> Result<Self> {
        let width = config.hidden_size;
        let norm = |name| layer_norm(width, config.layer_norm_eps, vb.pp(name));
        let proj = |name| linear(width, width, vb.pp(name));
        Ok(Self {
            q: proj("attention.self.query")?,
            k: proj("attention.self.key")?,
            v: proj("attention.self.value")?,
            out: proj("attention.output.dense")?,
            attention_norm: norm("attention.output.LayerNorm")?,
            up: linear(width, config.intermediate_size, vb.pp("intermediate.dense"))?,
            down: linear(config.intermediate_size, width, vb.pp("output.dense"))?,
            output_norm: norm("output.LayerNorm")?,
        })
    }

    fn forward(&self, x: Tensor, heads: usize, len: usize, head_dim: usize) -> Result<Tensor> {
        let split = |proj: &Linear| -> Result<Tensor> {
            proj.forward(&x)?
                .reshape((len, heads, head_dim))?
                .transpose(0, 1)?
                .contiguous()
        };
        let (q, k, v) = (split(&self.q)?, split(&self.k)?, split(&self.v)?);
        let score = (q.matmul(&k.transpose(1, 2)?)? / (head_dim as f64).sqrt())?;
        // Candle 0.11.0's generic CUDA reduction can return zero for a sub-warp
        // sequence length. The fused last-axis softmax does not use that kernel.
        let attention = if score.device().is_cuda() {
            ops::softmax_last_dim(&score)?
        } else {
            ops::softmax(&score, D::Minus1)?
        }
        .matmul(&v)?;
        let attention = attention
            .transpose(0, 1)?
            .contiguous()?
            .reshape((len, heads * head_dim))?;
        let x = self
            .attention_norm
            .forward(&(x + self.out.forward(&attention)?)?)?;
        let mlp = self.down.forward(&self.up.forward(&x)?.gelu_erf()?)?;
        self.output_norm.forward(&(x + mlp)?)
    }
}

pub(super) struct Model {
    config: Config,
    device: Device,
    words: Embedding,
    positions: Embedding,
    token_types: Embedding,
    norm: LayerNorm,
    layers: Vec<Layer>,
}

impl Model {
    pub fn load(config: Config, vb: VarBuilder<'_>) -> Result<Self> {
        let width = config.hidden_size;
        if config.num_attention_heads == 0
            || width == 0
            || !width.is_multiple_of(config.num_attention_heads)
            || config.hidden_act != "gelu"
            || !matches!(
                config.position_embedding_type.as_deref(),
                None | Some("absolute")
            )
        {
            candle_core::bail!("unsupported BERT configuration");
        }
        let device = vb.device().clone();
        let vb = if vb.contains_tensor("bert.embeddings.word_embeddings.weight") {
            vb.pp("bert")
        } else {
            vb
        };
        let e = vb.pp("embeddings");
        let words = embedding(config.vocab_size, width, e.pp("word_embeddings"))?;
        let positions = embedding(
            config.max_position_embeddings,
            width,
            e.pp("position_embeddings"),
        )?;
        let token_types = embedding(config.type_vocab_size, width, e.pp("token_type_embeddings"))?;
        let norm = layer_norm(width, config.layer_norm_eps, e.pp("LayerNorm"))?;
        let layers = (0..config.num_hidden_layers)
            .map(|i| Layer::load(&config, vb.pp(format!("encoder.layer.{i}"))))
            .collect::<Result<_>>()?;
        Ok(Self {
            config,
            device,
            words,
            positions,
            token_types,
            norm,
            layers,
        })
    }

    pub fn embed(&self, tokens: &[u32]) -> Result<Vec<f32>> {
        let len = tokens.len();
        let ids = Tensor::new(tokens, &self.device)?;
        let types = Tensor::zeros(len, DType::U32, &self.device)?;
        let positions = Tensor::arange(0u32, len as u32, &self.device)?;
        let mut x = self.norm.forward(
            &((self.words.forward(&ids)? + self.positions.forward(&positions)?)?
                + self.token_types.forward(&types)?)?,
        )?;
        for layer in &self.layers {
            x = layer.forward(
                x,
                self.config.num_attention_heads,
                len,
                self.config.hidden_size / self.config.num_attention_heads,
            )?;
        }
        x.get(0)?.to_vec1()
    }
}
