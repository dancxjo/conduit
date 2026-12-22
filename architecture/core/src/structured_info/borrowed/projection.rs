//! Borrow exact sequence elements and active variant payloads without copying.
use super::{
    malformed, split_type, validate_value, Cursor, StructuredInfoRefusal,
    ValidatedCanonicalStructuredValue, MAXIMUM_STRUCTURED_INFO_NODES,
};
/// Forward traversal of an already validated fixed collection or bounded sequence.
pub struct CanonicalCollectionElements<'a> {
    element: &'a [u8],
    cursor: Cursor<'a>,
    remaining: usize,
    nodes: usize,
}

impl CanonicalCollectionElements<'_> {
    /// Number of encoded elements still to visit, independent of Type capacity.
    pub fn remaining(&self) -> usize {
        self.remaining
    }
}

impl<'a> Iterator for CanonicalCollectionElements<'a> {
    type Item = Result<ValidatedCanonicalStructuredValue<'a>, StructuredInfoRefusal>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let beginning = self.cursor.remaining;
        if let Err(refusal) = validate_value(self.element, &mut self.cursor, 1, &mut self.nodes) {
            self.remaining = 0;
            return Some(Err(refusal));
        }
        self.remaining -= 1;
        Some(Ok(ValidatedCanonicalStructuredValue {
            type_bytes: self.element,
            value_node: &beginning[..beginning.len() - self.cursor.remaining.len()],
        }))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining))
    }
}

impl<'a> ValidatedCanonicalStructuredValue<'a> {
    pub fn collection_elements(
        self,
    ) -> Result<CanonicalCollectionElements<'a>, StructuredInfoRefusal> {
        let mut representation = self.type_bytes;
        for _ in 0..super::MAXIMUM_STRUCTURED_INFO_DEPTH {
            let mut nominal = Cursor::new(representation);
            if nominal.byte()? != 5 {
                break;
            }
            nominal.text()?;
            representation = nominal.remaining;
        }
        let mut kind = Cursor::new(representation);
        match kind.byte()? {
            1 => {
                kind.u16()?;
            }
            4 => {
                kind.u16()?;
                kind.u16()?;
            }
            _ => return Err(StructuredInfoRefusal::WrongType),
        }
        let mut scratch = MAXIMUM_STRUCTURED_INFO_NODES;
        let (element, remaining) = split_type(kind.remaining, 1, &mut scratch)?;
        if !remaining.is_empty() {
            return Err(malformed());
        }
        let mut cursor = Cursor::new(self.value_node);
        if cursor.byte()? != 1 {
            return Err(malformed());
        }
        let remaining = cursor.length()?;
        Ok(CanonicalCollectionElements {
            element,
            cursor,
            remaining,
            nodes: MAXIMUM_STRUCTURED_INFO_NODES,
        })
    }

    pub fn collection_index(self, index: u16) -> Result<Option<Self>, StructuredInfoRefusal> {
        let mut elements = self.collection_elements()?;
        if usize::from(index) >= elements.remaining() {
            return Ok(None);
        }
        for _ in 0..index {
            elements.next().transpose()?;
        }
        elements.next().transpose()
    }

    pub fn variant_payload(self, wanted: &str) -> Result<Option<Self>, StructuredInfoRefusal> {
        let mut kind = Cursor::new(self.type_bytes);
        if kind.byte()? != 3 {
            return Err(StructuredInfoRefusal::WrongType);
        }
        kind.text()?;
        let count = kind.length()?;
        let mut value = Cursor::new(self.value_node);
        if value.byte()? != 3 {
            return Err(malformed());
        }
        let active = value.text()?;
        if active != wanted {
            return Ok(None);
        }
        for _ in 0..count {
            let tag = kind.text()?;
            let mut scratch = MAXIMUM_STRUCTURED_INFO_NODES;
            let (payload, remaining) = split_type(kind.remaining, 1, &mut scratch)?;
            kind.remaining = remaining;
            if tag == wanted {
                return Ok(Some(Self {
                    type_bytes: payload,
                    value_node: value.remaining,
                }));
            }
        }
        Err(malformed())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        kind_id, validate_canonical_structured_value, StructuredInfoType, StructuredInfoValue,
    };
    use alloc::vec::Vec;

    #[test]
    fn forward_cursor_tracks_actual_count_and_matches_indexed_selection() {
        let element = StructuredInfoType::leaf(kind_id("value/i32")).unwrap();
        for count in [0, 3, 64] {
            let ty = StructuredInfoType::sequence(element.clone(), 64).unwrap();
            let values = (0..count)
                .map(|index: i32| {
                    StructuredInfoValue::leaf(element.clone(), index.to_le_bytes().to_vec())
                        .unwrap()
                })
                .collect::<Vec<_>>();
            let encoded = StructuredInfoValue::sequence(ty, values)
                .unwrap()
                .canonical_bytes()
                .unwrap();
            let value = validate_canonical_structured_value(&encoded).unwrap();
            let mut elements = value.collection_elements().unwrap();
            for index in 0..count {
                assert_eq!(elements.remaining(), (count - index) as usize);
                let item = elements.next().unwrap().unwrap();
                assert_eq!(item, value.collection_index(index as u16).unwrap().unwrap());
                assert_eq!(&item.value_node()[5..], &index.to_le_bytes());
            }
            assert_eq!(elements.remaining(), 0);
            assert!(elements.next().is_none());
            assert!(value.collection_index(count as u16).unwrap().is_none());
        }
    }
}
