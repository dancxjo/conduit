//! Diagnostic ranking of distinct synthetic enrollment clips. No enrollment
//! or disclosure threshold is inferred from the evaluation queries.
use crate::{checked, proof};
use proof::read;

pub(super) fn compare(windows: usize, vectors: &[Vec<f64>]) {
    let program = checked::expression(
        include_str!("../../../../plots/live-conversation/familiarity-ranking.conduit"),
        "familiarity-ranking",
    );
    let mut display = proof::display(checked::expression(
        include_str!("../../../../plots/live-conversation/familiarity-display.conduit"),
        "familiarity-display",
    ));
    for support in 1..=3 {
        let mut rank = proof::ranker(program.clone(), 7, support);
        for excluded in 0..3 {
            let mut correct = 0;
            let mut wrong = 0;
            let mut unseen_supported = 0;
            let mut smallest_margin = u64::MAX;
            let mut largest_unseen_margin = 0;
            for (voice, group) in vectors.chunks_exact(6).enumerate() {
                for query in &group[3..] {
                    let hits = templates(vectors, query, excluded);
                    let result = rank(6, &hits);
                    assert_eq!(read(&result, "comparison_complete"), 1);
                    let winner = read(&result, "winner");
                    let margin = read(&result, "separation");
                    // Hold all other display preconditions favorable. Even
                    // unanimous synthetic evidence has no human calibration.
                    assert!(!display(&[
                        ("winner_slot", winner),
                        ("binding_slot", winner),
                        ("score", read(&result, "score")),
                        ("separation", margin),
                        ("minimum_score", 0),
                        ("minimum_separation", 0),
                        ("compatible_calibration", 0),
                    ]));
                    if voice == excluded {
                        unseen_supported += usize::from(margin > 0);
                        largest_unseen_margin = largest_unseen_margin.max(margin);
                    } else if margin > 0 {
                        if winner == voice as u64 {
                            correct += 1;
                            smallest_margin = smallest_margin.min(margin);
                        } else {
                            wrong += 1;
                        }
                    }
                }
            }
            let minimum = (correct > 0).then_some(smallest_margin);
            eprintln!("templates windows={windows} excluded={excluded} support={support} correct={correct}/6 wrong={wrong}/6 unseen_supported={unseen_supported}/3 minimum_correct_margin={minimum:?} maximum_unseen_margin={largest_unseen_margin}");
        }
    }
}

fn templates(vectors: &[Vec<f64>], query: &[f64], excluded: usize) -> Vec<proof::RankedSample> {
    let mut hits = Vec::with_capacity(6);
    for (slot, group) in vectors.chunks_exact(6).enumerate() {
        if slot == excluded {
            continue;
        }
        for template in &group[..3] {
            let cosine = template.iter().zip(query).map(|(a, b)| a * b).sum::<f64>();
            assert!((-1.0..=1.0).contains(&cosine));
            let score = ((cosine + 1.0) * 1_000_000.0).round() as u64;
            hits.push((0, 7, slot as u64, score));
        }
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.3));
    for (i, hit) in hits.iter_mut().enumerate() {
        hit.0 = i as u64 + 1;
    }
    hits
}
