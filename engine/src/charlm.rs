//! Tiny character-level transformer (int8 weights), trained by `train/`. Case-aware, so it can judge capitalization.

use std::{cell::RefCell, sync::Mutex};

/// Same order as the old lowercase-only vocabulary with capitals appended, so the shared indices (and `SPACE`) stay put.
const VOCAB: &str = "abcdefghijklmnopqrstuvwxyz0123456789 .,!?'-:;()\"\nABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Index of ' ', which stands in for characters the model doesn't know.
const SPACE: usize = 36;
const MAGIC: &[u8] = b"TACL1";
/// The context fed to the model is the last 64..96 characters: its start only moves in steps of `WINDOW_STEP`,
/// so consecutive keystrokes extend the same text and reuse the cached attention state.
const WINDOW: usize = 64;
const WINDOW_STEP: usize = 32;
const EPS: f32 = 1e-5;
static WEIGHTS: &[u8] = include_bytes!("../assets/charlm.bin");

struct Linear {
    w: Vec<i8>,
    scale: Vec<f32>,
    bias: Vec<f32>,
    inp: usize,
}

impl Linear {
    fn apply(&self, x: &[f32], out: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: the CPU features were just checked.
            return unsafe { self.apply_avx2(x, out) };
        }
        self.apply_generic(x, out);
    }

    /// Same code, compiled with AVX2 so the dot product vectorizes 8-wide instead of 4-wide.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn apply_avx2(&self, x: &[f32], out: &mut [f32]) {
        self.apply_generic(x, out);
    }

    #[inline(always)]
    fn apply_generic(&self, x: &[f32], out: &mut [f32]) {
        for (o, y) in out.iter_mut().enumerate() {
            let row = &self.w[o * self.inp..(o + 1) * self.inp];
            *y = dot(row, x) * self.scale[o] + self.bias[o];
        }
    }
}

/// Eight independent accumulators let the compiler vectorize the sum. Lengths are multiples of 8.
#[inline(always)]
fn dot(w: &[i8], x: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    for (wc, xc) in w.as_chunks::<8>().0.iter().zip(x.as_chunks::<8>().0) {
        for i in 0..8 {
            acc[i] += f32::from(wc[i]) * xc[i];
        }
    }
    acc.iter().sum()
}

struct Norm {
    w: Vec<f32>,
    b: Vec<f32>,
}

impl Norm {
    fn apply(&self, x: &[f32]) -> Vec<f32> {
        let n = x.len() as f32;
        let mean = x.iter().sum::<f32>() / n;
        let var = x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv = 1.0 / (var + EPS).sqrt();
        x.iter()
            .enumerate()
            .map(|(i, v)| (v - mean) * inv * self.w[i] + self.b[i])
            .collect()
    }
}

struct Block {
    ln1: Norm,
    qkv: Linear,
    proj: Linear,
    ln2: Norm,
    up: Linear,
    down: Linear,
}

struct Cached {
    ids: Vec<usize>,
    state: State,
    logp: Vec<f32>,
}

pub struct CharLm {
    cache: Mutex<Option<Cached>>,
    ctx: usize,
    dim: usize,
    heads: usize,
    tok: Linear,
    pos: Vec<f32>,
    blocks: Vec<Block>,
    ln: Norm,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if self.0.len() < n {
            return Err("charlm weights are truncated".into());
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u32(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")) as usize)
    }

    fn f32s(&mut self, n: usize) -> Result<Vec<f32>, String> {
        Ok(self
            .take(4 * n)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect())
    }

    fn linear(&mut self, out: usize, inp: usize, bias: bool) -> Result<Linear, String> {
        let w = self.take(out * inp)?.iter().map(|b| *b as i8).collect();
        let scale = self.f32s(out)?;
        let bias = if bias {
            self.f32s(out)?
        } else {
            vec![0.0; out]
        };
        Ok(Linear {
            w,
            scale,
            bias,
            inp,
        })
    }

    fn norm(&mut self, dim: usize) -> Result<Norm, String> {
        Ok(Norm {
            w: self.f32s(dim)?,
            b: self.f32s(dim)?,
        })
    }
}

/// Attention keys and values for every token processed so far.
#[derive(Clone)]
struct State {
    len: usize,
    k: Vec<Vec<f32>>,
    v: Vec<Vec<f32>>,
}

impl State {
    /// Drops everything after the first `len` tokens.
    fn truncate(&mut self, len: usize, dim: usize) {
        self.len = len;
        for buf in self.k.iter_mut().chain(&mut self.v) {
            buf.truncate(len * dim);
        }
    }
}

fn log_softmax(logits: &mut [f32]) {
    let max = logits.iter().cloned().fold(f32::MIN, f32::max);
    let lse = logits.iter().map(|l| (l - max).exp()).sum::<f32>().ln() + max;
    logits.iter_mut().for_each(|l| *l -= lse);
}

fn gelu(x: f32) -> f32 {
    0.5 * x * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh())
}

fn token(c: char) -> usize {
    VOCAB.chars().position(|v| v == c).unwrap_or(SPACE)
}

impl CharLm {
    /// The weights bundled into the binary.
    pub fn bundled() -> Self {
        Self::load(WEIGHTS).expect("bundled charlm weights are valid")
    }

    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        if r.take(MAGIC.len())? != MAGIC {
            return Err("not a charlm weights file".into());
        }
        let (ctx, dim, layers, heads, vocab) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        if vocab != VOCAB.chars().count() {
            return Err("charlm vocabulary mismatch".into());
        }
        let tok = r.linear(vocab, dim, false)?;
        let pos = r.f32s(ctx * dim)?;
        let mut blocks = Vec::with_capacity(layers);
        for _ in 0..layers {
            blocks.push(Block {
                ln1: r.norm(dim)?,
                qkv: r.linear(3 * dim, dim, true)?,
                proj: r.linear(dim, dim, true)?,
                ln2: r.norm(dim)?,
                up: r.linear(4 * dim, dim, true)?,
                down: r.linear(dim, 4 * dim, true)?,
            });
        }
        Ok(Self {
            cache: Mutex::new(None),
            ctx,
            dim,
            heads,
            tok,
            pos,
            blocks,
            ln: r.norm(dim)?,
        })
    }

    fn fresh(&self) -> State {
        State {
            len: 0,
            k: vec![Vec::new(); self.blocks.len()],
            v: vec![Vec::new(); self.blocks.len()],
        }
    }

    /// Feeds one token and returns log-probabilities of the next one.
    fn step(&self, st: &mut State, tok: usize) -> Vec<f32> {
        let d = self.dim;
        let hd = d / self.heads;
        let mut x: Vec<f32> = (0..d)
            .map(|i| {
                f32::from(self.tok.w[tok * d + i]) * self.tok.scale[tok] + self.pos[st.len * d + i]
            })
            .collect();
        for (l, b) in self.blocks.iter().enumerate() {
            let mut qkv = vec![0.0; 3 * d];
            b.qkv.apply(&b.ln1.apply(&x), &mut qkv);
            st.k[l].extend_from_slice(&qkv[d..2 * d]);
            st.v[l].extend_from_slice(&qkv[2 * d..]);
            let mut att = vec![0.0; d];
            for h in 0..self.heads {
                let q = &qkv[h * hd..(h + 1) * hd];
                let mut w: Vec<f32> = (0..=st.len)
                    .map(|t| {
                        let k = &st.k[l][t * d + h * hd..t * d + (h + 1) * hd];
                        q.iter().zip(k).map(|(a, b)| a * b).sum::<f32>() / (hd as f32).sqrt()
                    })
                    .collect();
                let max = w.iter().cloned().fold(f32::MIN, f32::max);
                w.iter_mut().for_each(|s| *s = (*s - max).exp());
                let sum: f32 = w.iter().sum();
                for (t, wt) in w.iter().enumerate() {
                    let v = &st.v[l][t * d + h * hd..t * d + (h + 1) * hd];
                    att[h * hd..(h + 1) * hd]
                        .iter_mut()
                        .zip(v)
                        .for_each(|(o, v)| *o += wt / sum * v);
                }
            }
            let mut proj = vec![0.0; d];
            b.proj.apply(&att, &mut proj);
            x.iter_mut().zip(&proj).for_each(|(x, p)| *x += p);
            let mut hidden = vec![0.0; 4 * d];
            b.up.apply(&b.ln2.apply(&x), &mut hidden);
            hidden.iter_mut().for_each(|h| *h = gelu(*h));
            let mut down = vec![0.0; d];
            b.down.apply(&hidden, &mut down);
            x.iter_mut().zip(&down).for_each(|(x, p)| *x += p);
        }
        st.len += 1;
        let mut logits = vec![0.0; VOCAB.chars().count()];
        self.tok.apply(&self.ln.apply(&x), &mut logits);
        log_softmax(&mut logits);
        logits
    }

    /// Reads `text` so continuations can be scored. Cheap when `text` extends the previous call's text.
    pub fn context(&self, text: &str) -> Context<'_> {
        let chars: Vec<char> = text.chars().collect();
        let start = chars.len().saturating_sub(WINDOW) / WINDOW_STEP * WINDOW_STEP;
        // The model was trained on documents separated by newlines, so a context at the document start begins with one.
        let ids: Vec<usize> = (start == 0)
            .then(|| token('\n'))
            .into_iter()
            .chain(chars[start..].iter().map(|c| token(*c)))
            .collect();
        let (mut state, mut logp, done) = match self.cache.lock().expect("lm cache").take() {
            Some(c) if ids.starts_with(&c.ids) => (c.state, c.logp, c.ids.len()),
            _ => (self.fresh(), Vec::new(), 0),
        };
        for id in &ids[done..] {
            logp = self.step(&mut state, *id);
        }
        *self.cache.lock().expect("lm cache") = Some(Cached {
            ids,
            state: state.clone(),
            logp: logp.clone(),
        });
        Context {
            lm: self,
            state: RefCell::new(state),
            logp,
        }
    }

    #[cfg(test)]
    fn prime(&self, ids: &[usize]) -> Context<'_> {
        let mut state = self.fresh();
        let mut logp = Vec::new();
        for id in ids {
            logp = self.step(&mut state, *id);
        }
        Context {
            lm: self,
            state: RefCell::new(state),
            logp,
        }
    }
}

pub struct Context<'a> {
    lm: &'a CharLm,
    /// Scored continuations extend it temporarily and are rolled back, which avoids copying the cache per candidate.
    state: RefCell<State>,
    /// Log-probabilities of the next character.
    logp: Vec<f32>,
}

impl Context<'_> {
    /// Log-probability of `continuation` following the context.
    pub fn score(&self, continuation: &str) -> f32 {
        let mut state = self.state.borrow_mut();
        let base = state.len;
        let mut logp = self.logp.clone();
        let mut total = 0.0;
        for c in continuation.chars().take(self.lm.ctx - base) {
            let t = token(c);
            total += logp[t];
            logp = self.lm.step(&mut state, t);
        }
        state.truncate(base, self.lm.dim);
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        ctx: String,
        next: usize,
        top2: Vec<usize>,
    }

    #[test]
    fn matches_the_python_model() {
        let lm = CharLm::bundled();
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../tests/charlm_fixture.json")).unwrap();
        let (mut exact, mut near) = (0, 0);
        for c in &cases {
            let ids: Vec<usize> = c.ctx.chars().map(token).collect();
            let logp = lm.prime(&ids).logp;
            let best = (0..logp.len())
                .max_by(|a, b| logp[*a].total_cmp(&logp[*b]))
                .unwrap();
            exact += usize::from(best == c.next);
            near += usize::from(c.top2.contains(&best));
        }
        // int8 and f32 rounding can flip near-ties, never more than that.
        assert!(
            exact * 100 >= cases.len() * 95,
            "exact {exact}/{}",
            cases.len()
        );
        assert_eq!(near, cases.len());
    }

    #[test]
    fn scores_continuations_and_reuses_the_cache() {
        let lm = CharLm::bundled();
        let ctx = lm.context("see you tomo");
        assert!(ctx.score("rrow ") > ctx.score("zzzz "));
        let first = lm.context("see you tomo").score("rrow ");
        // The same text built up one keystroke at a time must give the same answer.
        let mut text = String::new();
        for c in "see you tomo".chars() {
            text.push(c);
            lm.context(&text);
        }
        assert!((lm.context(&text).score("rrow ") - first).abs() < 1e-4);
    }
}
