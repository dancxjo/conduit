//! Matched arithmetic reference only. This file also runs as an optimized
//! Rust test against the locked libm without linking the product runtime.
use std::{hint::black_box, time::Instant};

const SOURCE: &str = include_str!("../../examples/spectra.conduit");
type Frames = [[f32; 320]; 2];
type Output = [[f32; 322]; 2];

fn inputs() -> Frames {
    // Read the two known fixture literals. The Source checker, not this
    // extraction, qualifies the graph in the hosted and command tests.
    let mut frames = [[0.; 320]; 2];
    for (i, name) in ["first", "second"].into_iter().enumerate() {
        let prefix = format!(" {name}-frame: structured-info/literal(value = [");
        let text = SOURCE
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap()
            .strip_suffix("])")
            .unwrap();
        let mut values = text.split(", ");
        for v in &mut frames[i] {
            *v = values.next().unwrap().parse().unwrap();
        }
        assert!(values.next().is_none());
    }
    assert_eq!(
        frames[0],
        std::array::from_fn(|i| if i == 0 { 1. } else { 0. })
    );
    assert_eq!(
        frames[1],
        std::array::from_fn(|i| if i == 160 { 0.5 } else { 0. })
    );
    frames
}

// Same traversal, libm, angle expression, accumulator width, narrowing
// and finite checks as the two installed real-dft320 operations.
fn pair(inputs: &Frames) -> Output {
    let mut results = [[0.; 322]; 2];
    for (x, y) in inputs.iter().zip(&mut results) {
        assert!(x.iter().all(|v| v.is_finite()));
        for (k, bin) in y.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let (mut re, mut im) = (0., 0.);
            for (n, &sample) in x.iter().enumerate() {
                let angle = -2. * std::f64::consts::PI * k as f64 * n as f64 / 320.;
                re += f64::from(sample) * libm::cos(angle);
                im += f64::from(sample) * libm::sin(angle);
            }
            *bin = [re as f32, im as f32];
        }
        assert!(y.iter().all(|v| v.is_finite()));
    }
    results
}

#[test]
fn native_spectra_pair() {
    let frames = inputs();
    let start = Instant::now();
    let first = black_box(pair(black_box(&frames)));
    let cold = start.elapsed();
    let bits = first.map(|row| row.map(f32::to_bits));
    for (n, row) in first.iter().enumerate() {
        for (k, [real, imag]) in row.as_chunks::<2>().0.iter().enumerate() {
            let want = if n == 0 {
                1.
            } else if k % 2 == 0 {
                0.5
            } else {
                -0.5
            };
            assert_eq!(*real, want);
            assert!(imag.abs() < 1e-11);
        }
        println!("native_bits row={n} {:?}", bits[n]);
    }
    println!("native_pair first_ns={}", cold.as_nanos());
    for pass in 0..9 {
        let start = Instant::now();
        let result = black_box(pair(black_box(&frames)));
        let elapsed = start.elapsed();
        assert_eq!(result.map(|row| row.map(f32::to_bits)), bits);
        println!("native_pair pass={pass} elapsed_ns={}", elapsed.as_nanos());
    }
}
