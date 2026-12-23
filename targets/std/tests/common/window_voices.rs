//! Device-free synthetic comparison. No speaker decision or threshold.
use super::{
    controlled_action, host::hosted_microphone::FiniteCaptureSource, PreparedRecognitionWindow,
};
use std::io::Read;
#[path = "window_support.rs"]
mod support;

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
    producers: [FiniteCaptureSource; 2],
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
        let producer = producers[usize::from(index % 6 >= 3)];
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
        support::compare(count, &vectors);
        let profiles = [0, 6, 12].map(|start| mean(&vectors[start..start + 3]));
        // Rotate the excluded voice. Only the first three sentences of
        // the two enrolled voices enter a given comparison.
        for excluded in 0..3 {
            let mut correct = 0;
            let mut lowest_genuine = 1.0_f64;
            let mut highest_unseen = -1.0_f64;
            for (voice, group) in vectors.chunks_exact(6).enumerate() {
                for query in &group[3..] {
                    let score = |slot: usize| {
                        profiles[slot]
                            .iter()
                            .zip(query)
                            .map(|(a, b)| a * b)
                            .sum::<f64>()
                    };
                    if voice == excluded {
                        highest_unseen = highest_unseen
                            .max(score((excluded + 1) % 3))
                            .max(score((excluded + 2) % 3));
                    } else {
                        let genuine = score(voice);
                        lowest_genuine = lowest_genuine.min(genuine);
                        correct += usize::from(genuine > score(3 - voice - excluded));
                    }
                }
            }
            eprintln!("synthetic windows={count} excluded={excluded} correct={correct}/6 lowest_genuine={lowest_genuine:.6} highest_unseen={highest_unseen:.6}");
        }
    }
}
