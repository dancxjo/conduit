//! GNU loader version chains reached from actual PT_DYNAMIC addresses.
use super::{elf_hash, name, number, Image};
use std::collections::{BTreeMap, BTreeSet};

fn next(address: u64, offset: u64, minimum: u64) -> Result<u64, String> {
    if offset < minimum {
        return Err("nonadvancing/truncated ELF version chain".into());
    }
    address
        .checked_add(offset)
        .ok_or_else(|| "ELF version chain offset overflow".into())
}

fn chain_next(address: u64, offset: u64, minimum: u64, final_record: bool) -> Result<u64, String> {
    if final_record {
        if offset == 0 {
            return Ok(address);
        }
        return Err("ELF version chain exceeds its declared count".into());
    }
    next(address, offset, minimum)
}

pub(super) fn needs(
    image: &Image<'_>,
    strings: &[u8],
    table: Option<(u64, u64)>,
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut result = BTreeMap::new();
    let mut indices = BTreeSet::new();
    let Some((mut address, count)) = table else {
        return Ok(result);
    };
    if count > image.bytes.len() as u64 / 16 {
        return Err("ELF version need count exceeds file extent".into());
    }
    for index in 0..count {
        let row = image.read(address, 16)?;
        if number(row, 0, 2)? != 1 {
            return Err("unsupported ELF version need record".into());
        }
        let n = number(row, 2, 2)?;
        if n == 0 || n > image.bytes.len() as u64 / 16 {
            return Err("invalid ELF version need auxiliary count".into());
        }
        let library = name(strings, number(row, 4, 4)?)?.to_owned();
        let mut aux = next(address, number(row, 8, 4)?, 16)?;
        let mut versions = BTreeSet::new();
        for i in 0..n {
            let record = image.read(aux, 16)?;
            let version = name(strings, number(record, 8, 4)?)?;
            let version_index = number(record, 6, 2)? & 0x7fff;
            if number(record, 0, 4)? != u64::from(elf_hash(version))
                || version_index < 2
                || !indices.insert(version_index)
                || !versions.insert(version.to_owned())
            {
                return Err("malformed/duplicate ELF required version name/index/hash".into());
            }
            aux = chain_next(aux, number(record, 12, 4)?, 16, i + 1 == n)?;
        }
        if result.insert(library, versions).is_some() {
            return Err("duplicate ELF version need library".into());
        }
        let following = chain_next(address, number(row, 12, 4)?, 16, index + 1 == count)?;
        if index + 1 != count
            && following
                < aux
                    .checked_add(16)
                    .ok_or("ELF version need extent overflow")?
        {
            return Err("overlapping ELF version need records".into());
        }
        address = following;
    }
    Ok(result)
}

pub(super) fn definitions(
    image: &Image<'_>,
    strings: &[u8],
    table: Option<(u64, u64)>,
) -> Result<BTreeSet<String>, String> {
    let mut result = BTreeSet::new();
    let mut indices = BTreeSet::new();
    let Some((mut address, count)) = table else {
        return Ok(result);
    };
    if count > image.bytes.len() as u64 / 20 {
        return Err("ELF version definition count exceeds file extent".into());
    }
    for index in 0..count {
        let row = image.read(address, 20)?;
        if number(row, 0, 2)? != 1 {
            return Err("unsupported ELF version definition record".into());
        }
        let n = number(row, 6, 2)?;
        if n == 0 || n > image.bytes.len() as u64 / 8 {
            return Err("invalid ELF version definition auxiliary count".into());
        }
        let mut aux = next(address, number(row, 12, 4)?, 20)?;
        for i in 0..n {
            let record = image.read(aux, 8)?;
            let value = name(strings, number(record, 0, 4)?)?;
            // The first auxiliary row names the definition; remaining names
            // are parent definitions, not additional exported versions.
            if i == 0 {
                let version_index = number(row, 4, 2)? & 0x7fff;
                if number(row, 8, 4)? != u64::from(elf_hash(value))
                    || version_index == 0
                    || !indices.insert(version_index)
                    || !result.insert(value.to_owned())
                {
                    return Err("malformed/duplicate ELF version definition name/index/hash".into());
                }
            }
            aux = chain_next(aux, number(record, 4, 4)?, 8, i + 1 == n)?;
        }
        let following = chain_next(address, number(row, 16, 4)?, 20, index + 1 == count)?;
        if index + 1 != count
            && following
                < aux
                    .checked_add(8)
                    .ok_or("ELF version definition extent overflow")?
        {
            return Err("overlapping ELF version definition records".into());
        }
        address = following;
    }
    Ok(result)
}
