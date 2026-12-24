//! Temporary exact lookup for subject validation within one borrowed Face.

use super::{FaceError, FaceSubject, MAX_FACE_SUBJECTS};

pub(super) struct SubjectIndex<'a> {
    subjects: &'a [FaceSubject],
    order: [u16; MAX_FACE_SUBJECTS],
}

impl<'a> SubjectIndex<'a> {
    pub(super) fn new(subjects: &'a [FaceSubject]) -> Result<Self, FaceError> {
        let mut order = [0; MAX_FACE_SUBJECTS];
        let order_slice = order
            .get_mut(..subjects.len())
            .ok_or(FaceError::TooManySubjects)?;
        let identity = |index: u16| subjects[usize::from(index)].identity.as_str();
        for (index, entry) in order_slice.iter_mut().enumerate() {
            *entry = index as u16;
        }
        order_slice.sort_unstable_by(|&left, &right| compare_identities(subjects, left, right));
        if order_slice
            .windows(2)
            .any(|pair| identity(pair[0]) == identity(pair[1]))
        {
            return Err(FaceError::DuplicateSubject);
        }
        Ok(Self { subjects, order })
    }

    pub(super) fn contains(&self, identity: &str) -> bool {
        self.order[..self.subjects.len()]
            .binary_search_by(|&index| {
                self.subjects[usize::from(index)]
                    .identity
                    .as_str()
                    .cmp(identity)
            })
            .is_ok()
    }
}

// Keep the exact byte-lexicographic comparison out of the generic sort network.
// The same unstable sort, finite index inventory and duplicate check still apply.
#[inline(never)]
fn compare_identities(subjects: &[FaceSubject], left: u16, right: u16) -> core::cmp::Ordering {
    subjects[usize::from(left)]
        .identity
        .as_str()
        .cmp(subjects[usize::from(right)].identity.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn subject(identity: alloc::string::String) -> FaceSubject {
        FaceSubject {
            name: identity.clone(),
            identity,
            role: super::super::FaceRole::Info,
        }
    }

    #[test]
    fn comparator_preserves_exact_permutation_order_and_finite_bounds() {
        let mut subjects = ["é", "a", "aa", "z", "a/", "ä", "A", "a\u{301}"]
            .into_iter()
            .map(|id| subject(id.into()))
            .collect::<Vec<_>>();
        for _ in 0..subjects.len() {
            let index = SubjectIndex::new(&subjects).unwrap();
            let mut expected = subjects
                .iter()
                .map(|s| s.identity.as_str())
                .collect::<Vec<_>>();
            expected.sort_unstable();
            let actual = index.order[..subjects.len()]
                .iter()
                .map(|&i| subjects[usize::from(i)].identity.as_str())
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
            assert!(!index.contains("a\u{300}"));
            subjects.rotate_left(1);
        }
        assert!(!SubjectIndex::new(&[]).unwrap().contains("a"));
        let mut full = (0..MAX_FACE_SUBJECTS)
            .map(|i| subject(alloc::format!("body/{:04}", (i * 619) % MAX_FACE_SUBJECTS)))
            .collect::<Vec<_>>();
        let index = SubjectIndex::new(&full).unwrap();
        assert!(index
            .order
            .windows(2)
            .all(|pair| compare_identities(&full, pair[0], pair[1]).is_lt()));
        full.push(subject("extra".into()));
        assert!(matches!(
            SubjectIndex::new(&full),
            Err(FaceError::TooManySubjects)
        ));
    }

    #[test]
    fn full_index_matches_exact_subjects_and_refuses_duplicate_ids() {
        let mut subjects = (0..MAX_FACE_SUBJECTS)
            .rev()
            .map(|ordinal| FaceSubject {
                identity: alloc::format!("body/shared-prefix/{ordinal:04}"),
                role: super::super::FaceRole::Info,
                name: alloc::format!("Subject {ordinal}"),
            })
            .collect::<Vec<_>>();
        let index = SubjectIndex::new(&subjects).unwrap();
        for subject in &subjects {
            assert!(index.contains(&subject.identity));
        }
        assert!(!index.contains("body/shared-prefix/000"));
        assert!(!index.contains("body/shared-prefix/1024"));

        let duplicate = subjects[0].identity.clone();
        subjects[MAX_FACE_SUBJECTS - 1].identity = duplicate;
        assert!(matches!(
            SubjectIndex::new(&subjects),
            Err(FaceError::DuplicateSubject)
        ));
    }
}
