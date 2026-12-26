use super::*;

const BASE: u64 = 0x400000;
const PHT: usize = 64;
const DYNAMIC: usize = 0x200;
const STRINGS: usize = 0x400;
const NEEDS: usize = 0x500;
const DEFS: usize = 0x600;
const INTERP: usize = 0x180;

fn put(bytes: &mut [u8], offset: usize, value: u64, len: usize) {
    bytes[offset..offset + len].copy_from_slice(&value.to_le_bytes()[..len]);
}
fn ph(bytes: &mut [u8], idx: usize, kind: u64, flags: u64, offset: usize, len: usize) {
    let at = PHT + idx * 56;
    put(bytes, at, kind, 4);
    put(bytes, at + 4, flags, 4);
    put(bytes, at + 8, offset as u64, 8);
    put(bytes, at + 16, BASE + offset as u64, 8);
    put(bytes, at + 32, len as u64, 8);
    put(bytes, at + 40, len as u64, 8);
}
fn dynamic(bytes: &mut [u8], tags: &[(u64, u64)]) {
    for (i, &(tag, value)) in tags.iter().chain(std::iter::once(&(0, 0))).enumerate() {
        put(bytes, DYNAMIC + i * 16, tag, 8);
        put(bytes, DYNAMIC + i * 16 + 8, value, 8);
    }
    ph(bytes, 1, 2, 6, DYNAMIC, (tags.len() + 1) * 16);
}
fn str_index(bytes: &mut [u8], next: &mut usize, name: &str) -> u64 {
    let offset = *next;
    bytes[STRINGS + offset..STRINGS + offset + name.len()].copy_from_slice(name.as_bytes());
    *next += name.len() + 1;
    offset as u64
}
fn base(product: bool) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x900];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put(&mut bytes, 16, 3, 2);
    put(&mut bytes, 18, 183, 2);
    put(&mut bytes, 20, 1, 4);
    if product {
        put(&mut bytes, 24, BASE + 0x100, 8);
    }
    put(&mut bytes, 32, PHT as u64, 8);
    put(&mut bytes, 52, 64, 2);
    put(&mut bytes, 54, 56, 2);
    put(&mut bytes, 56, if product { 3 } else { 2 }, 2);
    let len = bytes.len();
    ph(&mut bytes, 0, 1, 5, 0, len);
    if product {
        bytes[INTERP..INTERP + INTERPRETER.len()].copy_from_slice(INTERPRETER.as_bytes());
        ph(&mut bytes, 2, 3, 4, INTERP, INTERPRETER.len() + 1);
    }
    bytes
}
fn product(version: &str, sdl: bool) -> Vec<u8> {
    // Deliberately no section table: parser observes the same actual loader
    // metadata used for a stripped executable, not an invented section name.
    let mut bytes = base(true);
    let mut len = 1;
    let libc = str_index(&mut bytes, &mut len, "libc.so.6");
    let ver = str_index(&mut bytes, &mut len, version);
    let mut tags = vec![(1, libc)];
    if sdl {
        let name = str_index(&mut bytes, &mut len, "libSDL2-2.0.so.0");
        tags.push((1, name));
    }
    tags.extend([
        (5, BASE + STRINGS as u64),
        (10, len as u64),
        (0x6ffffffe, BASE + NEEDS as u64),
        (0x6fffffff, 1),
    ]);
    dynamic(&mut bytes, &tags);
    put(&mut bytes, NEEDS, 1, 2); // vn_version
    put(&mut bytes, NEEDS + 2, 1, 2); // vn_cnt
    put(&mut bytes, NEEDS + 4, libc, 4);
    put(&mut bytes, NEEDS + 8, 16, 4);
    put(&mut bytes, NEEDS + 16, u64::from(elf_hash(version)), 4);
    put(&mut bytes, NEEDS + 22, 2, 2); // actual version index
    put(&mut bytes, NEEDS + 24, ver, 4);
    bytes
}
fn library(soname: &str, version: &str) -> Vec<u8> {
    let mut bytes = base(false);
    let mut len = 1;
    let so = str_index(&mut bytes, &mut len, soname);
    let ver = str_index(&mut bytes, &mut len, version);
    dynamic(
        &mut bytes,
        &[
            (5, BASE + STRINGS as u64),
            (10, len as u64),
            (14, so),
            (0x6ffffffc, BASE + DEFS as u64),
            (0x6ffffffd, 1),
        ],
    );
    put(&mut bytes, DEFS, 1, 2);
    put(&mut bytes, DEFS + 4, 2, 2); // vd_ndx
    put(&mut bytes, DEFS + 6, 1, 2); // vd_cnt
    put(&mut bytes, DEFS + 8, u64::from(elf_hash(version)), 4);
    put(&mut bytes, DEFS + 12, 20, 4);
    put(&mut bytes, DEFS + 20, ver, 4);
    bytes
}

#[test]
fn exact_loader_metadata_needs_and_common_floor() {
    let abi = inspect(&product("GLIBC_2.39", true)).unwrap();
    assert_eq!(abi.require_product(true).unwrap(), (2, 39, 0));
    assert!(abi.needed.contains("libSDL2-2.0.so.0"));
    assert_eq!(
        abi.needs["libc.so.6"],
        BTreeSet::from(["GLIBC_2.39".to_owned()])
    );
    let libc = inspect(&library("libc.so.6", "GLIBC_2.39")).unwrap();
    assert_eq!(libc.require_libc_floor().unwrap(), (2, 39, 0));
    libc.require_library("libc.so.6", Some(&abi.needs["libc.so.6"]))
        .unwrap();
    assert!(libc.require_library("wrong.so", None).is_err());
    assert!(inspect(&library("libc.so.6", "GLIBC_2.43"))
        .unwrap()
        .require_libc_floor()
        .is_err());
    assert!(inspect(&library("libc.so.6", "GLIBC_2.38"))
        .unwrap()
        .require_library("libc.so.6", Some(&abi.needs["libc.so.6"]))
        .is_err());
    for version in [
        "GLIBC_2.40",
        "GLIBC_2.39.1",
        "GLIBC_PRIVATE",
        "GLIBC_ABI_DT_RELR",
        "GLIBC_2..39",
    ] {
        assert!(
            inspect(&product(version, false))
                .unwrap()
                .require_product(false)
                .is_err(),
            "{version}"
        );
    }
    assert!(inspect(&product("GLIBC_2.39", false))
        .unwrap()
        .require_product(true)
        .is_err());
}

#[test]
fn forged_header_wrong_machine_interpreter_and_load_mapping_refuse() {
    let good = product("GLIBC_2.39", false);
    let mut wrong = good.clone();
    put(&mut wrong, 18, 62, 2);
    assert!(inspect(&wrong).is_err());
    let mut forged = good[..64].to_vec();
    // A correct-looking AArch64 header cannot stand in for the loader.
    assert!(inspect(&forged).is_err());
    forged.resize(0x900, 0);
    assert!(inspect(&forged).is_err());
    let mut wrong = good.clone();
    wrong[INTERP + 1] = b'x';
    assert!(inspect(&wrong).unwrap().require_product(false).is_err());
    let mut bad = good.clone();
    put(&mut bad, PHT + 56 + 8, 0xffff_ffff_ffff_ff00, 8);
    assert!(inspect(&bad).is_err());
    let mut ambiguous = good.clone();
    put(&mut ambiguous, 56, 4, 2);
    let len = ambiguous.len();
    ph(&mut ambiguous, 3, 1, 4, 0, len);
    assert!(inspect(&ambiguous).is_err());
    let mut bad = good.clone();
    put(&mut bad, 32, u64::MAX - 1, 8);
    assert!(inspect(&bad).is_err());
}

#[test]
fn dynamic_and_version_forgery_refuse_without_section_header_help() {
    let good = product("GLIBC_2.39", false);
    let mut bad = good.clone();
    put(&mut bad, NEEDS + 2, 2, 2); // declared two auxiliary rows; actual one
    assert!(inspect(&bad).is_err());
    let mut bad = good.clone();
    put(&mut bad, NEEDS + 16, 0, 4); // version name/hash conflict
    assert!(inspect(&bad).is_err());
    let mut bad = good.clone();
    put(&mut bad, DYNAMIC + 3 * 16 + 8, u64::MAX, 8); // unmappable VERNEED
    assert!(inspect(&bad).is_err());
    let mut bad = good.clone();
    put(&mut bad, DYNAMIC + 3 * 16, 5, 8); // duplicate string table tag
    assert!(inspect(&bad).is_err());
    let mut bad = good.clone();
    put(&mut bad, DYNAMIC + 4 * 16, 0, 8); // omit matching VERNEEDNUM
    assert!(inspect(&bad).is_err());
    let mut bad = good.clone();
    put(&mut bad, DYNAMIC + 5 * 16, 29, 8); // replace terminator with RUNPATH
    ph(&mut bad, 1, 2, 6, DYNAMIC, 7 * 16);
    assert!(inspect(&bad).unwrap().require_product(false).is_err());
    let mut bad = good.clone();
    put(&mut bad, NEEDS + 4, 0, 4); // bogus/missing required library
    assert!(inspect(&bad).is_err());
}
