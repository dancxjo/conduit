//! Loader-facing AArch64 ELF64 observations for hosted product releases.
//! Existing freestanding ELF proofs intentionally reject PT_DYNAMIC/PT_INTERP;
//! this uses the same little-endian checked program-header approach but
//! follows only the runtime PT_DYNAMIC and PT_LOAD mappings, not potentially
//! forged/missing section headers. No target code is executed here.
use std::collections::{BTreeMap, BTreeSet};

#[path = "host_release_linux_abi/versions.rs"]
mod versions;

pub(super) const INTERPRETER: &str = "/lib/ld-linux-aarch64.so.1";
pub(super) const GLIBC_FLOOR: (u32, u32, u32) = (2, 39, 0);

#[derive(Debug)]
pub(super) struct ElfAbi {
    executable: bool,
    shared_object: bool,
    interpreter: Option<String>,
    pub(super) needed: BTreeSet<String>,
    soname: Option<String>,
    pub(super) needs: BTreeMap<String, BTreeSet<String>>,
    definitions: BTreeSet<String>,
    alternate_lookup: bool,
}

#[derive(Clone, Copy)]
struct Segment {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    filesz: u64,
    memsz: u64,
}

pub(super) fn inspect(bytes: &[u8]) -> Result<ElfAbi, String> {
    if bytes.get(..7) != Some(b"\x7fELF\x02\x01\x01")
        || !matches!(bytes.get(7), Some(0 | 3))
        || bytes.get(8) != Some(&0)
        || number(bytes, 18, 2)? != 183
        || !matches!(number(bytes, 16, 2)?, 2 | 3)
        || number(bytes, 20, 4)? != 1
        || number(bytes, 48, 4)? != 0
        || number(bytes, 52, 2)? != 64
        || number(bytes, 54, 2)? != 56
    {
        return Err("expected Linux AArch64 ELF64 little-endian executable/shared object".into());
    }
    let table = number(bytes, 32, 8)?;
    let count = number(bytes, 56, 2)?;
    if table < 64 || count == 0 || count == 0xffff {
        return Err("malformed/extended ELF program table".into());
    }
    let headers = file_range(
        bytes,
        table,
        count.checked_mul(56).ok_or("ELF table extent")?,
    )?;
    let mut loads = Vec::new();
    let mut dynamic = None;
    let mut interpreter = None;
    for header in headers.as_chunks::<56>().0 {
        let segment = Segment {
            kind: number(header, 0, 4)? as u32,
            flags: number(header, 4, 4)? as u32,
            offset: number(header, 8, 8)?,
            address: number(header, 16, 8)?,
            filesz: number(header, 32, 8)?,
            memsz: number(header, 40, 8)?,
        };
        match segment.kind {
            1 | 2 => {
                if segment.filesz > segment.memsz
                    || segment.address.checked_add(segment.memsz).is_none()
                {
                    return Err("ELF segment memory extent".into());
                }
                file_range(bytes, segment.offset, segment.filesz)?;
                if segment.kind == 1 {
                    loads.push(segment);
                } else if dynamic.replace(segment).is_some() {
                    return Err("duplicate PT_DYNAMIC".into());
                }
            }
            3 => {
                let raw = file_range(bytes, segment.offset, segment.filesz)?;
                if !raw.ends_with(b"\0") || raw[..raw.len() - 1].contains(&0) {
                    return Err("malformed PT_INTERP".into());
                }
                let name = std::str::from_utf8(&raw[..raw.len() - 1])
                    .map_err(|_| "non-UTF-8 PT_INTERP")?;
                if interpreter.replace(name.to_owned()).is_some() {
                    return Err("duplicate PT_INTERP".into());
                }
            }
            _ => {}
        }
    }
    let image = Image { bytes, loads };
    let dynamic = dynamic.ok_or("missing PT_DYNAMIC")?;
    if dynamic.filesz == 0
        || dynamic.filesz % 16 != 0
        || image.file_offset(dynamic.address, dynamic.filesz)? != dynamic.offset
    {
        return Err("malformed PT_DYNAMIC file mapping".into());
    }
    let tags = Dynamic::read(file_range(bytes, dynamic.offset, dynamic.filesz)?)?;
    let strings = image.read(tags.required(5)?, tags.required(10)?)?;
    if strings.first() != Some(&0) {
        return Err("invalid dynamic string table".into());
    }
    let mut needed = BTreeSet::new();
    for index in &tags.needed {
        if !needed.insert(name(strings, *index)?.to_owned()) {
            return Err("duplicate DT_NEEDED".into());
        }
    }
    let soname = tags
        .values
        .get(&14)
        .map(|i| name(strings, *i).map(str::to_owned))
        .transpose()?;
    let needs = versions::needs(&image, strings, tags.pair(0x6ffffffe, 0x6fffffff)?)?;
    if needs.keys().any(|name| !needed.contains(name)) {
        return Err("version need does not name a direct DT_NEEDED dependency".into());
    }
    let definitions = versions::definitions(&image, strings, tags.pair(0x6ffffffc, 0x6ffffffd)?)?;
    let entry = number(bytes, 24, 8)?;
    let executable = entry != 0
        && image.loads.iter().any(|segment| {
            segment.flags & 1 != 0
                && entry >= segment.address
                && entry - segment.address < segment.filesz
        });
    Ok(ElfAbi {
        executable,
        shared_object: number(bytes, 16, 2)? == 3,
        interpreter,
        needed,
        soname,
        needs,
        definitions,
        alternate_lookup: tags.alternate_lookup,
    })
}

impl ElfAbi {
    pub(super) fn require_product(&self, native_display: bool) -> Result<(u32, u32, u32), String> {
        if !self.executable
            || self.soname.is_some()
            || self.interpreter.as_deref() != Some(INTERPRETER)
            || self.alternate_lookup
            || !self.needed.contains("libc.so.6")
            || (native_display && !self.needed.contains("libSDL2-2.0.so.0"))
        {
            return Err(
                "hosted AArch64 executable interpreter, dependency or dynamic lookup refusal"
                    .into(),
            );
        }
        let mut highest = None;
        for version in self
            .needs
            .values()
            .flatten()
            .filter(|v| v.starts_with("GLIBC_"))
        {
            let numeric =
                glibc(version).ok_or_else(|| format!("unsupported imported {version}"))?;
            if numeric > GLIBC_FLOOR {
                return Err(format!(
                    "imported {version} exceeds reviewed GLIBC_2.39 floor"
                ));
            }
            highest = Some(highest.map_or(numeric, |prior: (u32, u32, u32)| prior.max(numeric)));
        }
        if !self
            .needs
            .get("libc.so.6")
            .is_some_and(|versions| versions.iter().any(|v| glibc(v).is_some()))
        {
            return Err("missing actual libc imported GLIBC version needs".into());
        }
        highest.ok_or_else(|| "missing GLIBC version needs".into())
    }

    pub(super) fn require_library(
        &self,
        dependency: &str,
        required: Option<&BTreeSet<String>>,
    ) -> Result<(), String> {
        if !self.shared_object
            || self.soname.as_deref() != Some(dependency)
            || self.alternate_lookup
        {
            return Err(format!("SDK ELF SONAME/lookup mismatch for {dependency}"));
        }
        if let Some(required) = required {
            if !required.is_subset(&self.definitions) {
                return Err(format!(
                    "SDK dependency {dependency} lacks imported version definition"
                ));
            }
        }
        Ok(())
    }

    pub(super) fn require_libc_floor(&self) -> Result<(u32, u32, u32), String> {
        self.require_library("libc.so.6", None)?;
        let highest = self
            .definitions
            .iter()
            .filter_map(|name| glibc(name))
            .max()
            .ok_or("SDK libc lacks numeric GLIBC definitions")?;
        if highest > GLIBC_FLOOR {
            return Err(format!(
                "SDK libc exports GLIBC_{}.{}.{} above reviewed 2.39",
                highest.0, highest.1, highest.2
            ));
        }
        Ok(highest)
    }
}

fn glibc(name: &str) -> Option<(u32, u32, u32)> {
    fn decimal(piece: &str) -> Option<u32> {
        if piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        piece.parse().ok()
    }
    let numeric = name.strip_prefix("GLIBC_")?;
    let mut pieces = numeric.split('.');
    let major = decimal(pieces.next()?)?;
    let minor = decimal(pieces.next()?)?;
    let patch = match pieces.next() {
        Some(piece) => decimal(piece)?,
        None => 0,
    };
    if pieces.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// The GNU loader version records carry the standard ELF name hash.
fn elf_hash(name: &str) -> u32 {
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = (hash << 4).wrapping_add(u32::from(byte));
        let high = hash & 0xf000_0000;
        if high != 0 {
            hash ^= high >> 24;
        }
        hash &= !high;
    }
    hash
}

struct Dynamic {
    values: BTreeMap<u64, u64>,
    needed: Vec<u64>,
    alternate_lookup: bool,
}
impl Dynamic {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut data = Self {
            values: BTreeMap::new(),
            needed: Vec::new(),
            alternate_lookup: false,
        };
        for entry in bytes.as_chunks::<16>().0 {
            let tag = number(entry, 0, 8)?;
            let value = number(entry, 8, 8)?;
            match tag {
                0 => return Ok(data),
                1 => data.needed.push(value),
                // String table, SONAME and GNU version linked record pairs.
                5 | 10 | 14 | 0x6ffffffc | 0x6ffffffd | 0x6ffffffe | 0x6fffffff => {
                    if data.values.insert(tag, value).is_some() {
                        return Err(format!("duplicate ELF dynamic tag {tag:#x}"));
                    }
                }
                // RPATH/RUNPATH, GNU audit/depaudit and auxiliary/filter lookup.
                15 | 29 | 0x6ffffefb | 0x6ffffefc | 0x7ffffffd | 0x7fffffff => {
                    data.alternate_lookup = true
                }
                _ => {}
            }
        }
        Err("missing DT_NULL".into())
    }
    fn required(&self, tag: u64) -> Result<u64, String> {
        self.values
            .get(&tag)
            .copied()
            .ok_or_else(|| format!("missing ELF dynamic tag {tag:#x}"))
    }
    fn pair(&self, addr: u64, count: u64) -> Result<Option<(u64, u64)>, String> {
        match (self.values.get(&addr), self.values.get(&count)) {
            (None, None) => Ok(None),
            (Some(&a), Some(&n)) if a != 0 && n != 0 => Ok(Some((a, n))),
            _ => Err("missing/malformed dynamic version record pair".into()),
        }
    }
}

struct Image<'a> {
    bytes: &'a [u8],
    loads: Vec<Segment>,
}
impl<'a> Image<'a> {
    fn file_offset(&self, address: u64, len: u64) -> Result<u64, String> {
        let end = address
            .checked_add(len)
            .ok_or("ELF virtual extent overflow")?;
        let mut mapped = None;
        for segment in &self.loads {
            let file_end = segment
                .address
                .checked_add(segment.filesz)
                .ok_or("ELF LOAD extent")?;
            if address >= segment.address && end <= file_end {
                let offset = segment
                    .offset
                    .checked_add(address - segment.address)
                    .ok_or("ELF mapped offset")?;
                if mapped.replace(offset).is_some() {
                    return Err("ambiguous ELF PT_LOAD file mapping".into());
                }
            }
        }
        mapped.ok_or_else(|| "ELF dynamic address outside file-backed PT_LOAD".into())
    }
    fn read(&self, address: u64, len: u64) -> Result<&'a [u8], String> {
        file_range(self.bytes, self.file_offset(address, len)?, len)
    }
}

fn file_range(bytes: &[u8], offset: u64, len: u64) -> Result<&[u8], String> {
    let start = usize::try_from(offset).map_err(|_| "ELF file offset overflow")?;
    let end = usize::try_from(offset.checked_add(len).ok_or("ELF file extent overflow")?)
        .map_err(|_| "ELF file extent overflow")?;
    bytes
        .get(start..end)
        .ok_or_else(|| "ELF file extent out of bounds".into())
}

fn number(bytes: &[u8], offset: u64, size: u64) -> Result<u64, String> {
    let value = file_range(bytes, offset, size)?;
    Ok(value
        .iter()
        .rev()
        .fold(0, |accum, byte| (accum << 8) | u64::from(*byte)))
}

fn name(strings: &[u8], index: u64) -> Result<&str, String> {
    let start = usize::try_from(index).map_err(|_| "dynamic string index overflow")?;
    let rest = strings
        .get(start..)
        .ok_or("dynamic string index out of bounds")?;
    let end = rest
        .iter()
        .position(|&byte| byte == 0)
        .ok_or("unterminated dynamic string")?;
    let text = std::str::from_utf8(&rest[..end]).map_err(|_| "invalid dynamic name")?;
    if text.is_empty()
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
    {
        return Err("unsupported dynamic dependency/version name".into());
    }
    Ok(text)
}

#[cfg(test)]
#[path = "host_release_linux_abi/tests.rs"]
mod tests;
