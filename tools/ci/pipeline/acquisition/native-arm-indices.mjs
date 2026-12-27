// Only the actual private signed Ubuntu Noble ARM APT list files are retained;
// never use the runner's global lists or claim an immutable archive snapshot.
import { createHash } from 'node:crypto';
import { constants, chmodSync, copyFileSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';

import { NOBLE_ARM_SUITES, nobleArmIndexName } from '../hosted-arm-proof-contract.mjs';
export { NOBLE_ARM_SUITES, nobleArmIndexName };
const fail = reason => { throw new Error(`Native ARM signed index: ${reason}`); };
const keyringPath = '/usr/share/keyrings/ubuntu-archive-keyring.gpg';
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
function canonicalDirectory(directory) {
  if (!path.isAbsolute(directory) || realpathSync(directory) !== directory || !lstatSync(directory).isDirectory()) fail('directory must be absolute and canonical');
}
function readBounded(filename, maximum = 2 * 1024 ** 2) {
  const info = lstatSync(filename);
  if (!info.isFile() || info.isSymbolicLink() || info.size < 1 || info.size > maximum) fail('invalid index or keyring file');
  return readFileSync(filename);
}
function gpgv(filename, keyring) {
  const result = spawnSync('/usr/bin/gpgv', ['--keyring', keyring, '--', filename],
    { encoding: 'utf8', timeout: 30000, maxBuffer: 65536 });
  if (result.error || result.status !== 0) fail('Ubuntu archive signature verification refused');
}
function fields(bytes, suite) {
  const text = bytes.toString('utf8');
  const match = /^-----BEGIN PGP SIGNED MESSAGE-----\r?\n(?:[^\r\n]+\r?\n)+\r?\n([\s\S]+?)\r?\n-----BEGIN PGP SIGNATURE-----\r?\n/.exec(text);
  if (!match) fail('expected clear-signed InRelease');
  for (const [key, expected] of [['Origin', 'Ubuntu'], ['Suite', suite], ['Codename', 'noble']]) {
    const values = match[1].split(/\r?\n/).filter(line => line.startsWith(`${key}:`));
    if (values.length !== 1 || values[0] !== `${key}: ${expected}`) fail(`wrong ${key} for ${suite}`);
  }
  const architectures = match[1].split(/\r?\n/).filter(line => line.startsWith('Architectures:'));
  if (architectures.length !== 1 || !architectures[0].slice('Architectures:'.length).trim().split(/\s+/).includes('arm64')) fail('signed index does not admit arm64');
}
function observe(directory, { keyring = keyringPath, verify = gpgv, exact = true } = {}) {
  canonicalDirectory(directory);
  const names = NOBLE_ARM_SUITES.map(nobleArmIndexName);
  if (exact && JSON.stringify(readdirSync(directory).sort()) !== JSON.stringify([...names].sort())) fail('expected exactly three private Noble InRelease files');
  const keyringHash = hash(readBounded(keyring, 4 * 1024 ** 2));
  const files = NOBLE_ARM_SUITES.map(suite => {
    const name = nobleArmIndexName(suite), filename = path.join(directory, name);
    const bytes = readBounded(filename), sha256 = hash(bytes);
    verify(filename, keyring);
    if (hash(readBounded(filename)) !== sha256) fail('index changed during signature verification');
    fields(bytes, suite);
    return { suite, name, bytes: bytes.length, sha256 };
  });
  if (hash(readBounded(keyring, 4 * 1024 ** 2)) !== keyringHash) fail('archive keyring changed during verification');
  return { schema: 'conduit.ci/native-arm-noble-indices@1', directory,
    source: 'https://ports.ubuntu.com/ubuntu-ports', keyringSha256: keyringHash, files };
}
export function retainNativeArmIndices(lists, directory, options = {}) {
  if (!path.isAbsolute(directory) || realpathSync(path.dirname(directory)) !== path.dirname(directory)) fail('fresh destination parent is not canonical');
  const before = observe(lists, { ...options, exact: false });
  mkdirSync(directory, { mode: 0o700 }); // never overwrite or reuse a prior run
  for (const file of before.files) {
    const destination = path.join(directory, file.name);
    copyFileSync(path.join(lists, file.name), destination, constants.COPYFILE_EXCL);
    chmodSync(destination, 0o444);
  }
  const retained = observe(directory, options);
  if (retained.keyringSha256 !== before.keyringSha256 || JSON.stringify(retained.files) !== JSON.stringify(before.files)) fail('private index retention changed authenticated bytes');
  return retained;
}
export function verifyNativeArmIndices(directory, expected, options = {}) {
  const observed = observe(directory, options);
  if (!expected || JSON.stringify(observed) !== JSON.stringify(expected)) fail('private index custody changed');
  return observed;
}
