//! Device-free synthetic comparison. No speaker decision or threshold.
use super::{
    controlled_action, host::hosted_microphone::FiniteCaptureSource, PreparedRecognitionWindow,
};
use std::io::Read;

fn unit(mut v: Vec<f64>) -> Vec<f64> {
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!(norm.is_finite() && norm > 0.0);
    for x in &mut v {
        *x /= norm;
    }
    v
}

fn mean(vectors: &[Vec<f64>]) -> Vec<f64> {
    let mut sum = vec![0.0; 256];
    for v in vectors {
        assert_eq!(v.len(), sum.len());
        for (x, value) in sum.iter_mut().zip(v) {
            *x += value;
        }
    }
    unit(sum)
}

pub(super) fn compare(
    path: &std::ffi::OsStr,
    producer: FiniteCaptureSource,
    converter: &PreparedRecognitionWindow,
    mut encode: impl FnMut(&[u8]) -> Vec<f32>,
) {
    // Three synthetic voices, six phrases each. Keep all windows of
    // each source together. No human clips or gallery writes here.
    let mut file = std::fs::File::open(path).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 18 * 80_000);
    let mut clip = vec![0; 80_000];
    let mut tensor = vec![0; 64_000];
    let mut single = Vec::new();
    let mut pooled = Vec::new();
    for index in 0..18 {
        file.read_exact(&mut clip).unwrap();
        let pcm: Vec<_> = clip
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        let input =
            controlled_action::controlled_on_clock("synthetic", index, &pcm, producer.clock());
        let capture = producer.qualify(input.qualified_turn().interval()).unwrap();
        let windows = [3308, 19845, 36383].map(|offset| {
            let window = capture
                .project(converter, &input.clip, offset, &mut tensor)
                .unwrap();
            assert_eq!(window.source(), capture);
            unit(encode(&tensor).into_iter().map(f64::from).collect())
        });
        single.push(windows[0].clone());
        pooled.push(mean(&windows));
    }
    for (count, vectors) in [(1, single), (3, pooled)] {
        let profiles = [mean(&vectors[..3]), mean(&vectors[6..9])];
        for (voice, group) in vectors.chunks_exact(6).enumerate() {
            // First three phrases only for enrollment. Third voice never enrolled.
            for (phrase, query) in group.iter().enumerate().skip(3) {
                let scores = profiles
                    .each_ref()
                    .map(|profile| profile.iter().zip(query).map(|(a, b)| a * b).sum::<f64>());
                eprintln!(
                    "synthetic windows={count} voice={voice} phrase={phrase} scores={scores:?}"
                );
            }
        }
    }
}
