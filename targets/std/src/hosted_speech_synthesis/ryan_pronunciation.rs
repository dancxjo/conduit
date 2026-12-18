//! Optional provider-local pronunciation data, separate from committed wording.

pub(super) const FILE: &str = "pronunciations.tsv";
pub(super) const MAXIMUM_FILE_BYTES: u64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pronunciations(Vec<(String, String)>);

impl Pronunciations {
    pub(super) fn parse(bytes: &[u8], supported: impl Fn(char) -> bool) -> Option<Self> {
        if bytes.is_empty() || bytes.len() as u64 > MAXIMUM_FILE_BYTES {
            return None;
        }
        let mut entries: Vec<(String, String)> = Vec::new();
        for line in std::str::from_utf8(bytes).ok()?.lines() {
            let (term, phonemes) = line.split_once('\t')?;
            if entries.len() == 8
                || term.is_empty()
                || term.len() > 64
                || term.trim() != term
                || !term
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '’'))
                || !term.chars().any(char::is_alphabetic)
                || phonemes.is_empty()
                || phonemes.len() > 128
                || phonemes.trim() != phonemes
                || !phonemes
                    .chars()
                    .all(|c| !c.is_control() && !matches!(c, '[' | ']') && supported(c))
                || entries.iter().any(|(existing, _)| existing == term)
            {
                return None;
            }
            entries.push((term.into(), phonemes.into()));
        }
        entries.sort_by_key(|(term, _)| std::cmp::Reverse(term.len()));
        Some(Self(entries))
    }

    pub(super) fn render<'a>(&self, text: &str, storage: &'a mut [u8]) -> Option<&'a [u8]> {
        if text.contains("[[") || text.contains("]]") {
            return None;
        }
        let mut remaining = text;
        let mut boundary = true;
        let mut length = 0;
        while !remaining.is_empty() {
            let pronunciation = self.0.iter().find(|(term, _)| {
                boundary
                    && remaining
                        .strip_prefix(term)
                        .is_some_and(|tail| tail.chars().next().is_none_or(|c| !word_character(c)))
            });
            if let Some((term, phonemes)) = pronunciation {
                let end = length + phonemes.len() + 4;
                let target = storage.get_mut(length..end)?;
                let close = phonemes.len() + 2;
                target[..2].copy_from_slice(b"[[");
                target[2..close].copy_from_slice(phonemes.as_bytes());
                target[close..].copy_from_slice(b"]]");
                length = end;
                remaining = &remaining[term.len()..];
                boundary = false;
            } else {
                let character = remaining.chars().next()?;
                let width = character.len_utf8();
                storage
                    .get_mut(length..length + width)?
                    .copy_from_slice(&remaining.as_bytes()[..width]);
                length += width;
                remaining = &remaining[width..];
                boundary = !word_character(character);
            }
        }
        Some(&storage[..length])
    }
}

fn word_character(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '\'' | '’')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_only_complete_terms_and_prefers_the_longest_match() {
        let mapping = Pronunciations::parse(
            "Oakesworth\toʊkswɜθ\nPete Oakesworth\tpiːt oʊkswɜθ\n".as_bytes(),
            |_| true,
        )
        .unwrap();
        let source = "Pete Oakesworth, Oakesworthy and McOakesworth.";
        let mut storage = [0; 256];
        assert_eq!(
            std::str::from_utf8(mapping.render(source, &mut storage).unwrap()).unwrap(),
            "[[piːt oʊkswɜθ]], Oakesworthy and McOakesworth."
        );
    }

    #[test]
    fn refuses_untrusted_directives_and_oversized_rendering() {
        assert!(Pronunciations::parse(b"Name\t[[directive]]\n", |_| true).is_none());
        assert!(Pronunciations::parse(b"Name\tn\nName\tm\n", |_| true).is_none());
        assert!(Pronunciations::parse(b"Name\tn\n", |_| false).is_none());
        let mapping = Pronunciations::parse(b"Name\tn\n", |_| true).unwrap();
        assert!(mapping.render("Name", &mut [0; 4]).is_none());
        assert!(mapping.render("[[Name]]", &mut [0; 64]).is_none());
    }
}
