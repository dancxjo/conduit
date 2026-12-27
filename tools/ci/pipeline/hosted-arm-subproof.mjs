// Independently authenticated ARM subproducer inside the existing hosted-linux
// product. The archive, not an x64-authored report about ARM, is the subproof.
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { lstat, readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { verifyBundle } from './receipts.mjs';
import { verifyProductCustody } from './producer-custody.mjs';
import { HOSTED_ARM_JOB, HOSTED_ARM_TARGET, NOBLE_ARM_SUITES, nobleArmIndexName } from './hosted-arm-proof-contract.mjs';

const SCHEMA = 'conduit.pipeline/hosted-arm-subproof@1';
const ABI_SCHEMA = 'conduit.release/hosted-linux-aarch64-abi@1';
export const ARM_CUSTODY_FILE = 'hosted-linux-arm64-proof.json';
export const ARM_ARCHIVE_FILE = 'hosted-linux-arm64-proof.zip';
export const ARM_UPLOAD_STEP = 'Retain hosted ARM subproof';
const MAXIMUM_ARCHIVE = 512 * 1024 ** 2;
const MAXIMUM_EXPANSION = 1024 ** 3;
const PI_TARGETS = ['std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3',
  'std/aarch64/raspberry-pi-5-model-b-rev-1.1-8gb'];
// The install bundle is deliberately a single reviewed executable and the
// exact selected board metadata/scripts. A newly shipped binary must get a
// separate reviewed ABI/startup proof before it can enter this contract.
const ARM_PACKAGE_COMMON = ['conduit-linux-aarch64', 'linux-aarch64-build.json',
  'install-linux-aarch64.sh', 'install-linux-aarch64.py', 'install-linux-aarch64.md',
  ...NOBLE_ARM_SUITES.map(suite => `linux-aarch64-${suite}.InRelease`)];
const boardPackageNames = target => {
  const board = target.split('/').at(-1);
  return { profile: `${board}-aarch64-linux.host.conduit`, image: `${board}-aarch64-linux.image.json`,
    manifest: `linux-aarch64-${board}.json` };
};
const exactNames = (actual, expected) => Array.isArray(actual) &&
  actual.length === expected.length && new Set(actual).size === actual.length &&
  expected.every(name => actual.includes(name));
const fail = why => { throw new Error(`Hosted ARM subproof: ${why}`); };
const positive = value => Number.isSafeInteger(value) && value > 0;
const sha = value => typeof value === 'string' && /^[a-f0-9]{40}$/.test(value);
const digest = value => typeof value === 'string' && /^sha256:[a-f0-9]{64}$/.test(value);
const keys = (value, names) => value && JSON.stringify(Object.keys(value).sort()) === JSON.stringify([...names].sort());

export function validateHostedArmIdentity({ custody, artifact, run, source, tree, jobs }) {
  if (!sha(source) || !sha(tree) || run?.head_sha !== source ||
      !positive(run.id) || !positive(run.run_attempt) ||
      !positive(run.repository?.id) || run.repository.id !== run.head_repository?.id ||
      !keys(custody, ['schema', 'source', 'tree', 'runId', 'runAttempt', 'jobId', 'artifact']) ||
      custody.schema !== SCHEMA || custody.source !== source || custody.tree !== tree ||
      custody.runId !== run.id || custody.runAttempt !== run.run_attempt ||
      !positive(custody.jobId) || !keys(custody.artifact, ['id', 'name', 'bytes', 'digest']) ||
      !positive(custody.artifact.id) || !positive(custody.artifact.bytes) ||
      custody.artifact.bytes > MAXIMUM_ARCHIVE || !digest(custody.artifact.digest) ||
      custody.artifact.name !== `hosted-linux-arm64-proof-attempt-${run.run_attempt}`) fail('invalid exact Source/attempt custody');
  const owner = artifact?.workflow_run;
  if (artifact?.id !== custody.artifact.id || artifact.name !== custody.artifact.name ||
      artifact.size_in_bytes !== custody.artifact.bytes || artifact.digest !== custody.artifact.digest ||
      artifact.expired !== false || owner?.id !== run.id || owner.head_sha !== source ||
      owner.repository_id !== run.repository.id || owner.head_repository_id !== run.head_repository.id) fail('foreign or substituted artifact');
  if (!Array.isArray(jobs?.jobs) || jobs.total_count !== jobs.jobs.length || jobs.jobs.length > 100 ||
      new Set(jobs.jobs.map(job => job.id)).size !== jobs.jobs.length) fail('incomplete producer job inventory');
  const selected = jobs.jobs.filter(job => job.name === HOSTED_ARM_JOB);
  const [job] = selected;
  if (selected.length !== 1 || job?.id !== custody.jobId || job.run_id !== run.id ||
      job.run_attempt !== run.run_attempt || job.head_sha !== source || job.status !== 'completed' ||
      job.conclusion !== 'success' || !Array.isArray(job.labels) ||
      !job.labels.includes('ubuntu-24.04-arm') || !Array.isArray(job.steps)) fail('missing exact successful native ARM job');
  const uploads = job.steps.filter(step => step.name === ARM_UPLOAD_STEP);
  const [upload] = uploads;
  if (uploads.length !== 1 || upload.status !== 'completed' || upload.conclusion !== 'success') fail('native ARM upload step absent');
  const times = [job.started_at, upload.started_at, artifact.created_at, upload.completed_at, job.completed_at].map(Date.parse);
  if (times.some((time, index) => !Number.isFinite(time) || (index && time < times[index - 1]))) fail('artifact does not belong to producer upload interval');
  return custody;
}

export function validateHostedArmProduct({ producer, abi, receipt, run, source, tree, manifestDigest }) {
  verifyProductCustody(producer, { source, tree, target: HOSTED_ARM_TARGET, run, manifestDigest });
  if (producer.run.job !== HOSTED_ARM_TARGET || producer.environment.platform !== 'linux' ||
      producer.environment.arch !== 'arm64' || !/^rustc 1\.98\.1(?:\s|$)/.test(producer.toolchain.rustc)) fail('wrong native producer architecture or toolchain');
  if (abi?.schema !== ABI_SCHEMA || abi.source_identity !== source || abi.source_tree !== tree ||
      abi.target !== 'aarch64-unknown-linux-gnu' || abi.native_display !== true ||
      abi.abi?.elf_class !== 64 || abi.abi.elf_machine !== 183 ||
      abi.abi.interpreter !== '/lib/ld-linux-aarch64.so.1' ||
      abi.abi.declared_maximum_imported_glibc !== '2.39' ||
      abi.artifact?.path !== 'conduit-linux-aarch64' || !positive(abi.artifact.bytes) ||
      !digest(abi.artifact.sha256)) fail('wrong ARM ABI or artifact identity');
  const highest = /^(\d+)\.(\d+)(?:\.(\d+))?$/.exec(abi.abi.highest_imported_glibc ?? '');
  if (!highest || Number(highest[1]) !== 2 || Number(highest[2]) > 39 ||
      (Number(highest[2]) === 39 && Number(highest[3] ?? 0) !== 0)) fail('ABI exceeds declared common GLIBC floor');
  const files = receipt?.files;
  const requiredPackage = [...ARM_PACKAGE_COMMON, ...PI_TARGETS.flatMap(target => {
    const names = boardPackageNames(target); return [names.profile, names.image, names.manifest];
  })];
  if (!Array.isArray(files) || !exactNames(files.filter(file => file.path?.startsWith('install-bundle/'))
      .map(file => file.path.slice('install-bundle/'.length)), requiredPackage)) fail('unexpected or missing ARM installer package file');
  const matchesFile = (name, sha256) => /^[a-zA-Z0-9_.-]+$/.test(name ?? '') && digest(sha256) &&
    files?.filter(file => file.path === `install-bundle/${name}` && `sha256:${file.sha256}` === sha256).length === 1;
  if (!Array.isArray(abi.profiles) || abi.profiles.length !== PI_TARGETS.length ||
      !PI_TARGETS.every(id => abi.profiles.filter(profile => profile.target_id === id).length === 1) ||
      abi.profiles.some(profile => {
        const names = boardPackageNames(profile.target_id);
        return profile.profile_artifact !== names.profile || profile.image_artifact !== names.image ||
          !matchesFile(profile.profile_artifact, profile.profile_sha256) ||
          !matchesFile(profile.image_artifact, profile.image_sha256) ||
          !files.some(file => file.path === `install-bundle/${names.manifest}`);
      })) {
    fail('exact board profile and IMAGE custody differs');
  }
  const binary = files?.filter(file => file.path === 'install-bundle/conduit-linux-aarch64');
  if (binary?.length !== 1 || binary[0].size !== abi.artifact.bytes ||
      `sha256:${binary[0].sha256}` !== abi.artifact.sha256) fail('ABI receipt does not bind the exact executable');
  // The exact acquired signed ports indices, the actual native command, the
  // Rust ABI receipt, and every retained release file must agree. Installed
  // packages alone cannot substitute for current reviewed metadata.
  const indexRecords = producer.toolchain.acquisition.report.tools?.filter(tool => tool.name === 'native-arm-noble-indices');
  const acquired = indexRecords?.[0], verified = abi.toolchain?.verified_signed_indices;
  if (indexRecords?.length !== 1 || acquired.schema !== 'conduit.ci/native-arm-noble-indices@1' ||
      acquired.source !== 'https://ports.ubuntu.com/ubuntu-ports' || !path.isAbsolute(acquired.directory ?? '') ||
      path.basename(acquired.directory) !== `conduit-arm-indices-${run.id}-${run.run_attempt}` ||
      !/^[a-f0-9]{64}$/.test(acquired.keyringSha256 ?? '') ||
      abi.toolchain?.signed_index_source !== 'ports.ubuntu.com/ubuntu-ports' ||
      abi.toolchain.signed_index_custody !== 'explicit-private-reviewed-directory' ||
      abi.toolchain.ubuntu_archive_keyring_sha256 !== `sha256:${acquired.keyringSha256}` ||
      abi.toolchain.gpgv !== '/usr/bin/gpgv' || !digest(abi.toolchain.gpgv_sha256) || !abi.toolchain.gpgv_package_owner ||
      !Array.isArray(acquired.files) || acquired.files.length !== 3 || !Array.isArray(verified) || verified.length !== 3) fail('private signed Noble acquisition/ABI custody differs');
  for (const [index, suite] of NOBLE_ARM_SUITES.entries()) {
    const file = acquired.files[index], indexReceipt = verified[index];
    const artifactName = `linux-aarch64-${suite}.InRelease`;
    if (file?.suite !== suite || file.name !== nobleArmIndexName(suite) || !positive(file.bytes) || file.bytes > 2 * 1024 ** 2 ||
        !/^[a-f0-9]{64}$/.test(file.sha256 ?? '') || indexReceipt?.source_filename !== file.name || indexReceipt.artifact !== artifactName ||
        indexReceipt.sha256 !== `sha256:${file.sha256}` ||
        files?.filter(member => member.path === `install-bundle/${artifactName}` && member.size === file.bytes && member.sha256 === file.sha256).length !== 1) {
      fail('sealed native signed index bytes differ from acquisition');
    }
  }
  const review = producer.selection.commands.filter(command => path.basename(command.program) === 'cargo' &&
    command.args.includes('--aarch64-native-apt-lists'));
  if (review.length !== 1 || review[0].args[review[0].args.indexOf('--aarch64-native-apt-lists') + 1] !== acquired.directory ||
      review[0].args.filter(arg => arg === '--aarch64-native-apt-lists').length !== 1) fail('native build did not use exact private signed index directory');
  if (!producer.selection.commands.some(command =>
    path.basename(command.program) === 'conduit-linux-aarch64' && command.args.length === 1 &&
    command.args[0] === '--help')) fail('actual native executable startup not observed');
  return abi;
}


export function validateHostedArmBoardManifest({ manifest, profile, receipt, source }) {
  const required = [...ARM_PACKAGE_COMMON, profile.profile_artifact, profile.image_artifact];
  if (manifest?.schema !== 'conduit.release/host-bundle@1' || manifest.target_id !== profile.target_id ||
      manifest.source_identity !== source || manifest.make_package_id !== 'conduit-host-raspberry-pi@1' ||
      manifest.output !== 'native-bundle' || manifest.builder_adapter !== 'conduit-host-raspberry-pi/build-raspios-native@1' ||
      manifest.deployment_adapter !== 'conduit-host-raspberry-pi/install-raspios-package@1' ||
      !Array.isArray(manifest.files) ||
      !exactNames(manifest.files.map(file => file?.path), required)) fail('wrong board manifest or required files');
  // Match the existing Rust host-bundle-content@1 digest in manifest order.
  const hash = createHash('sha256').update('conduit.release/host-bundle-content@1\0');
  for (const file of manifest.files) {
    if (!/^[a-zA-Z0-9_.-]+$/.test(file?.path ?? '') || !positive(file.bytes) || !digest(file.sha256) ||
        receipt.files.filter(entry => entry.path === `install-bundle/${file.path}` && entry.size === file.bytes &&
          `sha256:${entry.sha256}` === file.sha256).length !== 1) fail('board manifest differs from sealed product bytes');
    hash.update(file.path).update('\0').update(file.sha256).update('\n');
  }
  if (manifest.bundle_sha256 !== `sha256:${hash.digest('hex')}`) fail('board bundle content digest differs');
}

async function regularJson(filename, maximum) {
  const stat = await lstat(filename);
  if (!stat.isFile() || stat.isSymbolicLink() || stat.size < 2 || stat.size > maximum) fail('invalid bounded subproof receipt');
  return JSON.parse(await readFile(filename, 'utf8'));
}

export async function restoreHostedArmSubproof({ directory, extraction, source, tree, run, manifestDigest,
  metadata, sourceEnvironment }) {
  const custody = await regularJson(path.join(directory, ARM_CUSTODY_FILE), 16384);
  if (!positive(custody.artifact?.id)) fail('invalid artifact ID');
  const base = `repos/${run.repository.full_name}`;
  const observe = async () => {
    const inventory = await metadata(`${base}/actions/runs/${run.id}/artifacts?per_page=100`);
    if (!Array.isArray(inventory?.artifacts) || inventory.total_count !== inventory.artifacts.length ||
        inventory.artifacts.length > 100) fail('incomplete subproof artifact inventory');
    const selected = inventory.artifacts.filter(item => item.name === custody.artifact.name);
    if (selected.length !== 1 || selected[0].id !== custody.artifact.id) fail('ambiguous or missing subproof artifact');
    const artifact = await metadata(`${base}/actions/artifacts/${custody.artifact.id}`);
    const jobs = await metadata(`${base}/actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`);
    validateHostedArmIdentity({ custody, artifact: selected[0], run, source, tree, jobs });
    validateHostedArmIdentity({ custody, artifact, run, source, tree, jobs });
  };
  await observe();
  const archive = path.join(directory, ARM_ARCHIVE_FILE);
  const stat = await lstat(archive);
  if (!stat.isFile() || stat.isSymbolicLink() || stat.size !== custody.artifact.bytes) fail('archive size or type differs');
  const hash = createHash('sha256'); let bytes = 0;
  for await (const chunk of createReadStream(archive)) {
    bytes += chunk.length;
    if (bytes > custody.artifact.bytes) fail('subproof archive exceeds bound');
    hash.update(chunk);
  }
  if (bytes !== custody.artifact.bytes || `sha256:${hash.digest('hex')}` !== custody.artifact.digest) fail('subproof archive digest differs');
  const result = spawnSync('python3', [fileURLToPath(new URL('./train-restore.py', import.meta.url)),
    archive, HOSTED_ARM_TARGET, extraction, String(MAXIMUM_EXPANSION)], {
    ...(sourceEnvironment === undefined ? {} : { env: sourceEnvironment }),
    encoding: 'utf8', maxBuffer: 65536, timeout: 10 * 60 * 1000 });
  if (result.error || result.status !== 0) fail('bounded native subproof extraction refused');
  const extracted = path.join(extraction, 'bundle');
  const [receipt] = await verifyBundle({ directory: extracted, sha: source,
    targets: [{ id: HOSTED_ARM_TARGET, proofClass: 'executable' }] });
  const product = path.join(extracted, HOSTED_ARM_TARGET);
  const producer = await regularJson(path.join(product, 'producer.json'), 2 * 1024 ** 2);
  const abi = await regularJson(path.join(product, 'install-bundle', 'linux-aarch64-build.json'), 2 * 1024 ** 2);
  validateHostedArmProduct({ producer, abi, receipt, run, source, tree, manifestDigest });
  for (const profile of abi.profiles) {
    const board = profile.target_id.split('/').at(-1);
    const manifest = await regularJson(path.join(product, 'install-bundle', `linux-aarch64-${board}.json`), 256 * 1024);
    validateHostedArmBoardManifest({ manifest, profile, receipt, source });
  }
  await observe();
  // The surrounding restore reobserves the run attempt before returning.
  return custody;
}
