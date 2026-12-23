//! One prebound instruction per admitted logical owner. Port slots remain
//! kernel-owned. No successor may execute as part of this invocation.
use crate::fixed_numeric_signal_back::FixedElementwiseOperation as Op;

pub(crate) type Instruction = fn(&[u8], &[u8], &mut [u8]) -> Result<(), u16>;

pub(crate) fn bind(op: Op) -> Option<Instruction> {
    Some(match op {
        Op::Add => |a, b, out| binary(a, b, out, |x, y| x + y),
        Op::Multiply => |a, b, out| binary(a, b, out, |x, y| x * y),
        Op::Sigmoid => |a, _, out| unary(a, out, sigmoid),
        Op::Complement => |a, _, out| unary(a, out, |x| 1. - x),
        _ => return None,
    })
}

pub(crate) fn sigmoid(x: f32) -> f32 {
    if x >= 0. {
        1. / (1. + libm::expf(-x))
    } else {
        let exponential = libm::expf(x);
        exponential / (1. + exponential)
    }
}

fn lanes(input: &[u8], size: usize) -> Result<impl Iterator<Item = f32> + '_, u16> {
    if input.len() != size || !size.is_multiple_of(4) {
        return Err(1503);
    }
    Ok(input
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes))
}

// Scratch stays private until every lane passes. Invalid operands anywhere
// take precedence over arithmetic overflow, as in the canonical decoder.
fn write(out: &mut [u8], values: impl Iterator<Item = Result<f32, u16>>) -> Result<(), u16> {
    let mut overflow = false;
    for (slot, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        let value = value?;
        overflow |= !value.is_finite();
        *slot = value.to_le_bytes();
    }
    if overflow {
        Err(1505)
    } else {
        Ok(())
    }
}

fn unary(a: &[u8], out: &mut [u8], op: impl Fn(f32) -> f32) -> Result<(), u16> {
    let values = lanes(a, out.len())?;
    write(
        out,
        values.map(|x| if x.is_finite() { Ok(op(x)) } else { Err(1503) }),
    )
}
fn binary(a: &[u8], b: &[u8], out: &mut [u8], op: impl Fn(f32, f32) -> f32) -> Result<(), u16> {
    let values = lanes(a, out.len())?.zip(lanes(b, out.len())?);
    write(
        out,
        values.map(|(x, y)| {
            if x.is_finite() && y.is_finite() {
                Ok(op(x, y))
            } else {
                Err(1503)
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operand_failure_precedes_overflow_and_scratch_can_be_reused() {
        let mul = bind(Op::Multiply).unwrap();
        let mut out = [0; 8];
        let a = [f32::MAX.to_le_bytes(), (-0.0_f32).to_le_bytes()].concat();
        let mut b = [2_f32.to_le_bytes(), f32::NAN.to_le_bytes()].concat();
        assert_eq!(mul(&a, &b, &mut out), Err(1503));
        b[4..].copy_from_slice(&1_f32.to_le_bytes());
        assert_eq!(mul(&a, &b, &mut out), Err(1505));
        assert_eq!(mul(&a, &b[..7], &mut out), Err(1503));
        b[..4].copy_from_slice(&1_f32.to_le_bytes());
        mul(&a, &b, &mut out).unwrap();
        assert_eq!(out.as_slice(), a);
        assert!(bind(Op::Scale).is_none());
    }
}
