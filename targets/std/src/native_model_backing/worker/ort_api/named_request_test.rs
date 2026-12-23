//! Fixed fixture envelope carrying a canonical, checked named bundle.
//! The wire never supplies a storage budget or changes the selected graph.
use super::{
    ledger_test::Inputs, protocol::request, result_custody_test, NativeBackingRefusal as R,
};
use conduit_ai::PreparedModelTensorIo;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
pub(super) const MAX_IDS: usize = 80;
const CAPACITY: usize = 64 * 1024;
const SCALES: [f32; 3] = [0.667, 1.0, 0.8];

pub(super) fn frame() -> Vec<u8> {
    request::prepare(CAPACITY + 4).unwrap()
}

fn tensor(
    name: &str,
    element: TensorElement,
    axes: &[(TensorAxisRole, u64)],
    bytes: &[u8],
) -> NamedTensor {
    NamedTensor {
        name: name.into(),
        value: TensorValue {
            element,
            dimensions: BoundedSequence::try_from_iter(axes.iter().map(|a| a.1)).unwrap(),
            axes: BoundedSequence::try_from_iter(axes.iter().map(|a| TensorAxis {
                role: a.0.clone(),
                identity: None,
                unit: None,
            }))
            .unwrap(),
            content_digest: tensor_content_digest(bytes),
            backing: TensorBacking::Inline(BoundedBytes::new(bytes).unwrap()),
        },
    }
}

pub(super) fn encode(frame: &mut [u8], sequence: u32, ids: &[i64]) {
    encode_parts(frame, sequence, ids, ids.len() as i64, SCALES);
}

pub(super) fn encode_parts(
    frame: &mut [u8],
    sequence: u32,
    ids: &[i64],
    length: i64,
    scales: [f32; 3],
) {
    use TensorAxisRole::{Batch, Feature};
    let values = NamedTensorBundle::from_values(vec![
        tensor(
            "tokens",
            TensorElement::I64,
            &[(Batch, 1), (Feature, ids.len() as u64)],
            &ids.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>(),
        ),
        tensor(
            "length",
            TensorElement::I64,
            &[(Batch, 1)],
            &length.to_le_bytes(),
        ),
        tensor(
            "scales",
            TensorElement::F32,
            &[(Feature, 3)],
            &scales
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        ),
    ])
    .unwrap();
    let bytes = values.encode().unwrap();
    request::encode(frame, sequence, |body| {
        let (size, slot) = body.split_at_mut(4);
        slot.get_mut(..bytes.len())
            .ok_or(R::Capacity)?
            .copy_from_slice(&bytes);
        slot[bytes.len()..].fill(0);
        size.copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        Ok(())
    })
    .unwrap()
}

pub(super) struct Reader {
    view: PreparedNamedTensorBundleView,
    io: PreparedModelTensorIo,
}
impl Reader {
    pub(super) fn prepare() -> Self {
        Self {
            view: PreparedNamedTensorBundleView::prepare().unwrap(),
            io: PreparedModelTensorIo::prepare(&result_custody_test::signature()).unwrap(),
        }
    }
    pub(super) fn bind(&self, frame: &[u8], sequence: u32, input: &mut Inputs) -> Result<(), R> {
        self.bind_payload(request::payload(frame, sequence)?, input)
    }
    pub(super) fn bind_payload(&self, body: &[u8], input: &mut Inputs) -> Result<(), R> {
        if body.len() != CAPACITY + 4 {
            return Err(R::Protocol);
        }
        let n = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
        let (bytes, padding) = body[4..].split_at_checked(n).ok_or(R::InvalidInput)?;
        if padding.iter().any(|&b| b != 0) {
            return Err(R::Protocol);
        }
        let values = self.view.read(bytes).map_err(|_| R::InvalidInput)?;
        self.io
            .validate_inputs(&values)
            .map_err(|_| R::InvalidInput)?;
        let get = |name: &str| {
            values
                .values()
                .find_map(|value| match value.backing {
                    TensorBackingView::Inline(b) if value.name == name => Some(b),
                    _ => None,
                })
                .ok_or(R::InvalidInput)
        };
        let tokens = get("tokens")?;
        let length = i64::from_le_bytes(get("length")?.try_into().map_err(|_| R::InvalidInput)?);
        let scales = get("scales")?;
        // Keep this proof within the tested short-input envelope.
        if !(1..=MAX_IDS as i64).contains(&length)
            || tokens.len() != length as usize * 8
            || scales != SCALES.map(f32::to_le_bytes).as_flattened()
        {
            return Err(R::InvalidInput);
        }
        let ids = tokens
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .map(i64::from_le_bytes);
        if ids.clone().any(|id| !(0..256).contains(&id)) {
            return Err(R::InvalidInput);
        }
        for (dst, id) in input.tokens.iter_mut().zip(ids) {
            *dst = id;
        }
        input.length = [length];
        input.scales = SCALES;
        Ok(())
    }
}

#[test]
fn reject_stale_or_inconsistent_named_input_before_rebinding() {
    let reader = Reader::prepare();
    let mut f = frame();
    let mut input = Inputs {
        tokens: [-1; 1024],
        length: [-1],
        scales: [0.; 3],
    };
    encode(&mut f, 2, super::SHORT);
    assert_eq!(reader.bind(&f, 1, &mut input), Err(R::Protocol));
    *f.last_mut().unwrap() = 1;
    assert_eq!(reader.bind(&f, 2, &mut input), Err(R::Protocol));
    for (id, len, scales) in [
        (1, 2, SCALES),
        (256, 1, SCALES),
        (1, 1, [1.; 3]),
        (1, 1, [f32::NAN; 3]),
    ] {
        encode_parts(&mut f, 2, &[id], len, scales);
        assert_eq!(reader.bind(&f, 2, &mut input), Err(R::InvalidInput));
    }
    assert_eq!(input.length, [-1]);
    assert_eq!(input.tokens, [-1; 1024]);
    assert_eq!(input.scales, [0.; 3]);
}
