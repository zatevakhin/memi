//! EmbeddingGemma 2 text-only Candle path. FastEmbed 8.1.2 exposes its
//! configuration but only has a Hub-based constructor for its text encoder.

use candle_core::{D, DType, Device, Result, Tensor, bail};
use candle_nn::{Activation, Embedding, Linear, VarBuilder, embedding, linear_b, ops, rotary_emb};
use fastembed::EmbeddingGemma2Config;

struct Rms {
    scale: Tensor,
    epsilon: f64,
}

impl Rms {
    fn load(width: usize, epsilon: f64, vb: VarBuilder<'_>) -> Result<Self> {
        Ok(Self {
            scale: vb.get(width, "weight")?,
            epsilon,
        })
    }

    fn apply(&self, x: &Tensor) -> Result<Tensor> {
        rms(x, self.epsilon)?.broadcast_mul(&self.scale)
    }
}

fn rms(x: &Tensor, epsilon: f64) -> Result<Tensor> {
    let x32 = x.to_dtype(DType::F32)?;
    x32.broadcast_div(&(x32.sqr()?.mean_keepdim(D::Minus1)? + epsilon)?.sqrt()?)?
        .to_dtype(x.dtype())
}

struct Attention {
    q: Linear,
    k: Linear,
    v: Linear,
    out: Linear,
    q_norm: Rms,
    k_norm: Rms,
    heads: usize,
    kv_heads: usize,
    width: usize,
    theta: f64,
    window: Option<usize>,
}

impl Attention {
    fn forward(&self, x: &Tensor, len: usize) -> Result<Tensor> {
        let device = x.device();
        let seq = Tensor::arange(0u32, len as u32, device)?
            .to_dtype(DType::F32)?
            .reshape((len, 1))?;
        let freq = (0..self.width)
            .step_by(2)
            .map(|i| self.theta.powf(-(i as f64) / self.width as f64) as f32)
            .collect::<Vec<_>>();
        let angles = seq.matmul(&Tensor::from_vec(freq, (1, self.width / 2), device)?)?;
        let (cos, sin) = (
            angles.cos()?.to_dtype(x.dtype())?,
            angles.sin()?.to_dtype(x.dtype())?,
        );
        let project = |proj: &Linear, heads| -> Result<Tensor> {
            x.apply(proj)?
                .reshape((1, len, heads, self.width))?
                .transpose(1, 2)?
                .contiguous()
        };
        let q = rotary_emb::rope(
            &self
                .q_norm
                .apply(&project(&self.q, self.heads)?)?
                .contiguous()?,
            &cos,
            &sin,
        )?;
        let k = rotary_emb::rope(
            &self
                .k_norm
                .apply(&project(&self.k, self.kv_heads)?)?
                .contiguous()?,
            &cos,
            &sin,
        )?;
        let v = rms(&project(&self.v, self.kv_heads)?, self.k_norm.epsilon)?;
        let expand = |x: Tensor| -> Result<Tensor> {
            x.unsqueeze(2)?
                .broadcast_as((
                    1,
                    self.kv_heads,
                    self.heads / self.kv_heads,
                    len,
                    self.width,
                ))?
                .reshape((1, self.heads, len, self.width))?
                .contiguous()
        };
        let (k, v) = (expand(k)?.t()?, expand(v)?);
        // Bound the score matrix by a tile of queries rather than allocating len squared.
        let mut tiles = Vec::new();
        for start in (0..len).step_by(256) {
            let count = (len - start).min(256);
            let mut score = q.narrow(2, start, count)?.contiguous()?.matmul(&k)?;
            if let Some(window) = self.window.filter(|&window| window < len - 1) {
                let mask = (start..start + count)
                    .flat_map(|i| {
                        (0..len).map(move |j| {
                            if i.abs_diff(j) <= window {
                                0.0_f32
                            } else {
                                f32::NEG_INFINITY
                            }
                        })
                    })
                    .collect::<Vec<_>>();
                let mask = Tensor::from_vec(mask, (count, len), device)?.to_dtype(x.dtype())?;
                score = score.broadcast_add(&mask)?;
            }
            tiles.push(ops::softmax_last_dim(&score)?.matmul(&v)?);
        }
        Tensor::cat(&tiles, 2)?
            .transpose(1, 2)?
            .reshape((1, len, self.heads * self.width))?
            .apply(&self.out)
    }
}

struct Layer {
    attention: Attention,
    attention_in: Rms,
    attention_out: Rms,
    mlp_in: Rms,
    mlp_gate: Linear,
    mlp_up: Linear,
    mlp_down: Linear,
    mlp_out: Rms,
    ple_gate: Linear,
    ple_out: Linear,
    ple_norm: Rms,
    scale: Tensor,
}

impl Layer {
    fn forward(&self, x: Tensor, ple: &Tensor, len: usize, act: Activation) -> Result<Tensor> {
        let attn = self.attention.forward(&self.attention_in.apply(&x)?, len)?;
        let x = (x + self.attention_out.apply(&attn)?)?;
        let y = self.mlp_in.apply(&x)?;
        let y = (y.apply(&self.mlp_gate)?.apply(&act)? * y.apply(&self.mlp_up)?)?
            .apply(&self.mlp_down)?;
        let x = (x + self.mlp_out.apply(&y)?)?;
        let y = x
            .apply(&self.ple_gate)?
            .apply(&act)?
            .broadcast_mul(ple)?
            .apply(&self.ple_out)?;
        (x + self.ple_norm.apply(&y)?)?.broadcast_mul(&self.scale)
    }
}

pub(super) struct Model {
    weights: Embedding,
    layers: Vec<Layer>,
    ple_projection: Linear,
    ple_norm: Rms,
    norm: Rms,
    projection: Linear,
    device: Device,
    activation: Activation,
    width: usize,
    ple_width: usize,
}

impl Model {
    pub fn load(config: &EmbeddingGemma2Config, vb: VarBuilder<'_>) -> Result<Self> {
        let cfg = config.text();
        if cfg.layer_types.len() != cfg.num_hidden_layers || cfg.num_attention_heads == 0 {
            bail!("invalid Gemma encoder layer configuration");
        }
        let vb = vb.pp("language_model");
        let (width, inter, ple_width) = (
            cfg.hidden_size,
            cfg.intermediate_size,
            cfg.hidden_size_per_layer_input,
        );
        let norm = |n, vb| Rms::load(n, cfg.rms_norm_eps, vb);
        let layers = cfg
            .layer_types
            .iter()
            .enumerate()
            .map(|(i, kind)| -> Result<Layer> {
                let window = match kind.as_str() {
                    "sliding_attention" => Some(cfg.sliding_window),
                    "full_attention" => None,
                    _ => bail!("unsupported Gemma attention type"),
                };
                let theta = cfg
                    .rope_parameters
                    .get(kind)
                    .ok_or_else(|| {
                        candle_core::Error::Msg("missing Gemma RoPE configuration".into())
                    })?
                    .rope_theta;
                let (head_dim, kv_heads) = cfg
                    .per_layer_config
                    .get(&format!("{i:02}"))
                    .map_or((cfg.head_dim, cfg.num_key_value_heads), |c| {
                        (c.head_dim, c.num_key_value_heads)
                    });
                let heads = cfg.num_attention_heads;
                if head_dim == 0
                    || !head_dim.is_multiple_of(2)
                    || kv_heads == 0
                    || !heads.is_multiple_of(kv_heads)
                {
                    bail!("invalid Gemma attention dimensions");
                }
                let layer = vb.pp("layers").pp(i);
                let a = layer.pp("self_attn");
                let p = layer.pp("ple_block");
                let m = layer.pp("mlp");
                let project = |from, to, name| linear_b(from, to, cfg.attention_bias, a.pp(name));
                Ok(Layer {
                    attention: Attention {
                        q: project(width, heads * head_dim, "q_proj")?,
                        k: project(width, kv_heads * head_dim, "k_proj")?,
                        v: project(width, kv_heads * head_dim, "v_proj")?,
                        out: project(heads * head_dim, width, "o_proj")?,
                        q_norm: norm(head_dim, a.pp("q_norm"))?,
                        k_norm: norm(head_dim, a.pp("k_norm"))?,
                        heads,
                        kv_heads,
                        width: head_dim,
                        theta,
                        window,
                    },
                    attention_in: norm(width, layer.pp("input_layernorm"))?,
                    attention_out: norm(width, layer.pp("post_attention_layernorm"))?,
                    mlp_in: norm(width, layer.pp("pre_feedforward_layernorm"))?,
                    mlp_gate: linear_b(width, inter, false, m.pp("gate_proj"))?,
                    mlp_up: linear_b(width, inter, false, m.pp("up_proj"))?,
                    mlp_down: linear_b(inter, width, false, m.pp("down_proj"))?,
                    mlp_out: norm(width, layer.pp("post_feedforward_layernorm"))?,
                    ple_gate: linear_b(width, ple_width, false, p.pp("per_layer_input_gate"))?,
                    ple_out: linear_b(ple_width, width, false, p.pp("per_layer_projection"))?,
                    ple_norm: norm(width, p.pp("post_per_layer_input_norm"))?,
                    scale: layer.get(1, "layer_scalar")?,
                })
            })
            .collect::<Result<_>>()?;
        let ple = vb.pp("ple");
        Ok(Self {
            weights: embedding(cfg.vocab_size, width, vb.pp("embed_tokens"))?,
            layers,
            norm: norm(width, vb.pp("norm"))?,
            ple_projection: linear_b(
                width,
                ple_width * cfg.num_hidden_layers,
                false,
                ple.pp("per_layer_model_projection"),
            )?,
            ple_norm: norm(ple_width, ple.pp("per_layer_projection_norm"))?,
            projection: linear_b(
                width,
                cfg.embedding_dim,
                false,
                vb.pp("embedding_projection"),
            )?,
            device: vb.device().clone(),
            activation: cfg.hidden_activation,
            width,
            ple_width,
        })
    }

    pub fn embed(&self, tokens: &[u32]) -> Result<Vec<f32>> {
        let len = tokens.len();
        let tokens = Tensor::from_slice(tokens, (1, len), &self.device)?;
        let scale = (self.width as f64).sqrt();
        let start = (tokens.apply(&self.weights)? * scale)?;
        let mut x = start.clone();
        for (i, layer) in self.layers.iter().enumerate() {
            let proj =
                self.ple_projection
                    .weight()
                    .narrow(0, i * self.ple_width, self.ple_width)?;
            let input = (start.reshape((len, self.width))?.matmul(&proj.t()?)? / scale)?;
            let input = self
                .ple_norm
                .apply(&input.reshape((1, len, self.ple_width))?)?;
            x = layer.forward(x, &input, len, self.activation)?;
        }
        let projected = self
            .norm
            .apply(&x)?
            .apply(&self.projection)?
            .to_dtype(DType::F32)?;
        let pooled = if self.device.is_cuda() && len < 32 {
            // Avoid Candle 0.11.0's generic CUDA reduction on a partial warp.
            let average = Tensor::full(1.0_f32 / len as f32, (1, 1, len), &self.device)?;
            average.matmul(&projected)?.squeeze(1)?
        } else {
            projected.mean(1)?
        };
        pooled.get(0)?.to_vec1()
    }
}
