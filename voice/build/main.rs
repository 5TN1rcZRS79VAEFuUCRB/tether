//! Puts down what the noise removal's network has learnt the way
//! `src/model/network.rs` uses it: only its tables, in the order they're read.

mod onnx;

use std::collections::HashMap;
use std::io::Read;

use onnx::Weights;

const ARCHIVE: &str = "model/DeepFilterNet3_onnx.tar.gz";

/// These are the same in `src/model/network.rs`.
const WIDTH: usize = 64;
type About = [f32; WIDTH];
const KEPT: usize = 256;

fn main() {
    println!("cargo::rerun-if-changed={ARCHIVE}");
    let files = unpack(&std::fs::read(ARCHIVE).expect("the model"));
    let read = |name: &str| Weights::read(&files[&format!("tmp/export/{name}.onnx")]);
    let tables = network(read("enc"), read("erb_dec"), read("df_dec"));
    let folder = std::env::var("OUT_DIR").expect("where to put it");
    std::fs::write(format!("{folder}/learnt"), tables.0).expect("room for the tables");
}

/// The files in an archive (.tar.gz) by name.
fn unpack(archive: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(archive).read_to_end(&mut bytes).expect("an archive");
    let (mut files, mut rest) = (HashMap::new(), &bytes[..]);
    // Before each file, and in as many blocks of 512 bytes as it needs, its
    // name and its size, as a text of eights.
    while let Some((about, more)) = rest.split_at_checked(512)
        && about[0] != 0
    {
        let text = |from: usize, to: usize| {
            let text = String::from_utf8_lossy(&about[from..to]);
            text.trim_matches(['\0', ' ']).to_owned()
        };
        let size = usize::from_str_radix(&text(124, 136), 8).expect("a file's size");
        files.insert(text(0, 100), more[..size].to_vec());
        rest = &more[size.next_multiple_of(512)..];
    }
    files
}

fn network(mut enc: Weights, mut erb: Weights, mut df: Weights) -> Tables {
    let mut tables = Tables(Vec::new());
    tables.blend(&mut enc, "onnx::Conv_282", "onnx::Conv_283", 9);
    tables.step(&mut enc, "erb_conv1.0.weight", "onnx::Conv_285", "onnx::Conv_286");
    tables.step(&mut enc, "erb_conv2.0.weight", "onnx::Conv_288", "onnx::Conv_289");
    tables.step(&mut enc, "erb_conv3.0.weight", "onnx::Conv_291", "onnx::Conv_292");
    // The tones' first step is two, with nothing between them that would keep
    // them from being one.
    let near = enc.take("df_conv0.1.weight", WIDTH * 9);
    let blend = enc.take("onnx::Conv_294", WIDTH * WIDTH);
    for input in 0..18 {
        tables.put((0..WIDTH).map(|output| {
            let half = input / 9 * 32;
            (half..half + 32).map(|n| blend[output * WIDTH + n] * near[n * 9 + input % 9]).sum()
        }));
    }
    tables.put(enc.take("onnx::Conv_295", WIDTH));
    tables.step(&mut enc, "df_conv1.0.weight", "onnx::Conv_297", "onnx::Conv_298");
    tables.put(enc.take("df_fc_emb.0.weight", 32 * 96 * 16));
    tables.put(enc.take("emb_gru.linear_in.0.weight", 16 * 32 * 16));
    tables.layer(
        &mut enc,
        ["/emb_gru/Constant_3_output_0", "/emb_gru/Constant_4_output_0", "/emb_gru/Constant_5_output_0"],
    );
    tables.put(enc.take("emb_gru.linear_out.0.weight", 16 * 16 * 32));

    tables.put(erb.take("emb_gru.linear_in.0.weight", 16 * 32 * 16));
    tables.layer(
        &mut erb,
        ["/emb_gru/Constant_3_output_0", "/emb_gru/Constant_4_output_0", "/emb_gru/Constant_5_output_0"],
    );
    tables.layer(
        &mut erb,
        ["/emb_gru/Constant_9_output_0", "/emb_gru/Constant_10_output_0", "/emb_gru/Constant_11_output_0"],
    );
    tables.put(erb.take("emb_gru.linear_out.0.weight", 16 * 16 * 32));
    for (weights, more) in [(288, 289), (294, 295), (300, 301), (306, 307)] {
        tables.put(erb.take(&format!("onnx::Conv_{weights}"), WIDTH));
        tables.put(erb.take(&format!("onnx::Conv_{more}"), WIDTH));
    }
    tables.step(&mut erb, "convt3.0.weight", "onnx::Conv_291", "onnx::Conv_292");
    tables.step(&mut erb, "convt2.0.weight", "onnx::Conv_297", "onnx::Conv_298");
    tables.step(&mut erb, "convt1.0.weight", "onnx::Conv_303", "onnx::Conv_304");
    // What a band adds to the one above it, to itself, and to the one below.
    for near in erb.take("onnx::Conv_309", WIDTH * 3).as_chunks::<3>().0 {
        tables.put(filled(near, 8));
    }
    tables.put(erb.take("onnx::Conv_310", 1));

    tables.put(df.take("df_gru.linear_in.0.weight", 8 * 64 * 32));
    tables.layer(&mut df, ["onnx::GRU_291", "onnx::GRU_292", "onnx::GRU_293"]);
    tables.layer(&mut df, ["onnx::GRU_311", "onnx::GRU_312", "onnx::GRU_313"]);
    tables.put(df.take("df_skip.weight", 16 * 32 * 16));
    for weights in df.take("df_out.0.weight", 16 * 16 * 60).as_chunks::<60>().0 {
        tables.put(filled(weights, WIDTH));
    }
    // The original also goes from each tone straight to its filter
    // (`df_convp`). But that has learnt to say nothing: in an hour of voices,
    // music, games and noise it did three times, and less than a hundredth.
    tables
}

/// With zeros up to this length.
fn filled(numbers: &[f32], length: usize) -> impl Iterator<Item = f32> {
    numbers.iter().copied().chain(std::iter::repeat(0.)).take(length)
}

struct Tables(Vec<u8>);

impl Tables {
    fn put(&mut self, numbers: impl IntoIterator<Item = f32>) {
        self.0.extend(numbers.into_iter().flat_map(f32::to_le_bytes));
    }

    /// Weights with those of the first input first, one for each output; the
    /// file has them the other way round.
    fn blend(&mut self, from: &mut Weights, weights: &str, more: &str, inputs: usize) {
        let weights = from.take(weights, WIDTH * inputs);
        for input in 0..inputs {
            self.put((0..WIDTH).map(|output| weights[output * inputs + input]));
        }
        self.put(from.take(more, WIDTH));
    }

    fn step(&mut self, from: &mut Weights, near: &str, blend: &str, more: &str) {
        let near = from.take(near, WIDTH * 3);
        for side in 0..3 {
            self.put((0..WIDTH).map(|n| near[n * 3 + side]));
        }
        self.blend(from, blend, more, WIDTH);
    }

    fn layer(&mut self, from: &mut Weights, [heard, kept, more]: [&str; 3]) {
        let heard = from.take(heard, 3 * KEPT * KEPT);
        let kept = from.take(kept, 3 * KEPT * KEPT);
        let more = from.take(more, 6 * KEPT);
        // Its two gates have both what it hears and what it has kept to go by.
        let gates = |input: usize, output: usize| match input.checked_sub(KEPT) {
            None => heard[output * KEPT + input],
            Some(input) => kept[output * KEPT + input],
        };
        self.rows(KEPT * 2, KEPT * 2, gates, |output| more[output] + more[3 * KEPT + output]);
        let new = |weights: &[f32], input: usize, output: usize| weights[(2 * KEPT + output) * KEPT + input];
        self.rows(KEPT, KEPT, |input, output| new(&heard, input, output), |output| more[2 * KEPT + output]);
        self.rows(KEPT, KEPT, |input, output| new(&kept, input, output), |output| more[5 * KEPT + output]);
    }

    /// Weights as small whole numbers, for 64 outputs at a time.
    fn rows(
        &mut self,
        inputs: usize,
        outputs: usize,
        weight: impl Fn(usize, usize) -> f32,
        more: impl Fn(usize) -> f32,
    ) {
        for first in (0..outputs).step_by(WIDTH) {
            let weights: Vec<About> =
                (0..inputs).map(|input| std::array::from_fn(|n| weight(input, first + n))).collect();
            let (inputs, outputs) = even(&weights);
            let outputs = outputs.map(|output| output / 127.);
            self.put(inputs.iter().copied());
            self.put(outputs);
            self.put((0..WIDTH).map(|n| more(first + n)));
            for (weights, input) in weights.iter().zip(&inputs) {
                self.0.extend(
                    weights
                        .iter()
                        .zip(&outputs)
                        .map(|(weight, output)| (weight / (input * output)).round() as i8 as u8),
                );
            }
        }
    }
}

/// What to divide each input's and each output's weights by, for the largest
/// of each to be 1: so they lose the least when they're made small.
fn even(weights: &[About]) -> (Vec<f32>, About) {
    let (mut inputs, mut outputs) = (vec![1f32; weights.len()], [1f32; WIDTH]);
    let largest = |inputs: &[f32], outputs: &About| {
        let (mut rows, mut columns) = (vec![1e-9f32; weights.len()], [1e-9f32; WIDTH]);
        for ((weights, input), row) in weights.iter().zip(inputs).zip(&mut rows) {
            for ((weight, output), column) in weights.iter().zip(outputs).zip(&mut columns) {
                let weight = weight.abs() / (input * output);
                *row = row.max(weight);
                *column = column.max(weight);
            }
        }
        (rows, columns)
    };
    // More rounds change nothing any more.
    for _ in 0..15 {
        let (rows, _) = largest(&inputs, &outputs);
        inputs.iter_mut().zip(rows).for_each(|(input, row)| *input *= row.sqrt());
        let (_, columns) = largest(&inputs, &outputs);
        outputs.iter_mut().zip(columns).for_each(|(output, column)| *output *= column.sqrt());
    }
    let (_, columns) = largest(&inputs, &outputs);
    outputs.iter_mut().zip(columns).for_each(|(output, column)| *output *= column);
    (inputs, outputs)
}
