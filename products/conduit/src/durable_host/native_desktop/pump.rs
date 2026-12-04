//! Finite raw-entry streaming; visual batching never coalesces observations.
pub(super) enum Entry<T> {
    Idle,
    Ignored,
    Occurrence(T),
}
pub(super) fn drain<C, T>(
    context: &mut C,
    mut next: impl FnMut(&mut C) -> Result<Entry<T>, String>,
    mut accept: impl FnMut(&mut C, T) -> Result<(), String>,
) -> Result<(), String> {
    for _ in 0..16 {
        match next(context)? {
            Entry::Idle => break,
            Entry::Ignored => (),
            Entry::Occurrence(event) => accept(context, event)?,
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    #[test]
    fn raw_entries_bound_work_and_keep_accepted_occurrence_order() {
        let mut state = (
            VecDeque::from_iter((0..20).map(|i| if i % 4 == 0 { None } else { Some(i) })),
            Vec::new(),
            0,
        );
        for expected in [16, 20] {
            drain(
                &mut state,
                |state| {
                    let Some(next) = state.0.pop_front() else {
                        return Ok(Entry::Idle);
                    };
                    state.2 += 1;
                    Ok(next.map_or(Entry::Ignored, Entry::Occurrence))
                },
                |state, event| {
                    state.1.push(event);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(state.2, expected);
        }
        assert_eq!(state.1, (0..20).filter(|i| i % 4 != 0).collect::<Vec<_>>());
    }
    #[test]
    fn observation_failure_stops_before_later_physical_occurrences() {
        let mut state = (0, Vec::new());
        let result = drain(
            &mut state,
            |state| {
                state.0 += 1;
                Ok(Entry::Occurrence(state.0))
            },
            |state, event| {
                if event == 3 {
                    return Err("input loss".into());
                }
                state.1.push(event);
                Ok(())
            },
        );
        assert_eq!(result, Err("input loss".into()));
        assert_eq!(state, (3, vec![1, 2]));
    }
}
