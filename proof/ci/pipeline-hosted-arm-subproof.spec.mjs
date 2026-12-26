import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, writeFile, readFile, rm } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import { HOSTED_ARM_JOB, HOSTED_ARM_TARGET, NOBLE_ARM_SUITES, nobleArmIndexName } from '../../tools/ci/pipeline/hosted-arm-proof-contract.mjs';
import { sealTarget } from '../../tools/ci/pipeline/receipts.mjs';
import { validateHostedArmIdentity, validateHostedArmProduct, restoreHostedArmSubproof,
  ARM_UPLOAD_STEP, ARM_CUSTODY_FILE, ARM_ARCHIVE_FILE } from '../../tools/ci/pipeline/hosted-arm-subproof.mjs';
import { producerFixture } from './helpers/producer-fixture.mjs';

function fixture() {
  const source = 'a'.repeat(40), tree = 'b'.repeat(40), manifestDigest = 'c'.repeat(64);
  const run = { id: 500, run_attempt: 2, head_sha: source, repository: { full_name: 'example/conduit', id: 7 },
    head_repository: { full_name: 'example/conduit', id: 7 }, event: 'workflow_dispatch', head_branch: `train/${'c'.repeat(64)}` };
  const artifact = { id: 555, name: 'hosted-linux-arm64-proof-attempt-2', size_in_bytes: 1234, digest: `sha256:${'d'.repeat(64)}`,
    expired: false, created_at: '2026-01-01T00:02:00Z', workflow_run: { id: run.id, head_sha: source, repository_id: 7, head_repository_id: 7 } };
  const custody = { schema: 'conduit.pipeline/hosted-arm-subproof@1', source, tree, runId: run.id, runAttempt: run.run_attempt,
    jobId: 501, artifact: { id: artifact.id, name: artifact.name, bytes: artifact.size_in_bytes, digest: artifact.digest } };
  const jobs = { total_count: 1, jobs: [{ id: 501, name: HOSTED_ARM_JOB, run_id: run.id, run_attempt: run.run_attempt,
    head_sha: source, status: 'completed', conclusion: 'success', labels: ['ubuntu-24.04-arm'], started_at: '2026-01-01T00:00:00Z',
    completed_at: '2026-01-01T00:03:00Z', steps: [{ name: ARM_UPLOAD_STEP, status: 'completed', conclusion: 'success',
      started_at: '2026-01-01T00:01:00Z', completed_at: '2026-01-01T00:03:00Z' }] }] };
  const producer = producerFixture({ source, tree, target: HOSTED_ARM_TARGET, run, manifestDigest });
  producer.run.job = HOSTED_ARM_TARGET; producer.environment.arch = 'arm64'; producer.toolchain.rustc = 'rustc 1.98.1 fixture';
  producer.selection.commands[0].program = '/fixture/conduit-linux-aarch64'; producer.selection.commands[0].args = ['--help'];
  const privateDirectory = `/runner/temp/conduit-arm-indices-${run.id}-${run.run_attempt}`;
  const indexFiles = NOBLE_ARM_SUITES.map(suite => {
    const bytes = Buffer.from(`inert fixture linux-aarch64-${suite}.InRelease`);
    return { suite, name: nobleArmIndexName(suite), bytes: bytes.length,
      sha256: createHash('sha256').update(bytes).digest('hex') };
  });
  const acquired = { name: 'native-arm-noble-indices', schema: 'conduit.ci/native-arm-noble-indices@1', directory: privateDirectory,
    source: 'https://ports.ubuntu.com/ubuntu-ports', keyringSha256: '7'.repeat(64), files: indexFiles };
  producer.toolchain.acquisition.report.tools.push(acquired);
  producer.toolchain.acquisition.sha256 = createHash('sha256').update(JSON.stringify(producer.toolchain.acquisition.report, null, 2) + '\n').digest('hex');
  producer.selection.commands.push({ ...producer.selection.commands[0], program: 'cargo', args: ['xtask', 'make', 'host', 'release', '--aarch64-native-apt-lists', privateDirectory] });
  const abi = { schema: 'conduit.release/hosted-linux-aarch64-abi@1', source_identity: source, source_tree: tree,
    target: 'aarch64-unknown-linux-gnu', native_display: true,
    artifact: { path: 'conduit-linux-aarch64', bytes: 50, sha256: `sha256:${'e'.repeat(64)}` },
    abi: { elf_class: 64, elf_machine: 183, interpreter: '/lib/ld-linux-aarch64.so.1', declared_maximum_imported_glibc: '2.39', highest_imported_glibc: '2.39' },
    toolchain: { signed_index_source: 'ports.ubuntu.com/ubuntu-ports', signed_index_custody: 'explicit-private-reviewed-directory',
      ubuntu_archive_keyring_sha256: `sha256:${acquired.keyringSha256}`, gpgv: '/usr/bin/gpgv',
      gpgv_sha256: `sha256:${'8'.repeat(64)}`, gpgv_package_owner: 'gpgv',
      verified_signed_indices: indexFiles.map(file => ({ artifact: `linux-aarch64-${file.suite}.InRelease`,
        source_filename: file.name, sha256: `sha256:${file.sha256}` })) },
    profiles: ['raspberry-pi-3-model-b-plus-rev-1.3', 'raspberry-pi-5-model-b-rev-1.1-8gb'].map(machine => ({
      target_id: `std/aarch64/${machine}`, profile_artifact: `${machine}-aarch64-linux.host.conduit`,
      profile_sha256: `sha256:${'1'.repeat(64)}`, image_artifact: `${machine}-aarch64-linux.image.json`,
      image_sha256: `sha256:${'2'.repeat(64)}`,
    })) };
  const receipt = { files: [{ path: 'install-bundle/conduit-linux-aarch64', size: 50, sha256: 'e'.repeat(64) },
    ...indexFiles.map(file => ({ path: `install-bundle/linux-aarch64-${file.suite}.InRelease`, size: file.bytes, sha256: file.sha256 })),
    ...abi.profiles.flatMap(profile => [
      { path: `install-bundle/${profile.profile_artifact}`, sha256: '1'.repeat(64) },
      { path: `install-bundle/${profile.image_artifact}`, sha256: '2'.repeat(64) },
      { path: `install-bundle/linux-aarch64-${profile.target_id.split('/').at(-1)}.json`, sha256: '3'.repeat(64) },
    ]), ...['linux-aarch64-build.json', 'install-linux-aarch64.sh', 'install-linux-aarch64.py',
      'install-linux-aarch64.md'].map(name => ({ path: `install-bundle/${name}`, size: 1, sha256: '4'.repeat(64) }))] };
  return { custody, artifact, run, source, tree, jobs, producer, abi, receipt, manifestDigest };
}
test('exact native ARM producer and independently authenticated artifact are admitted', () => {
  const f = fixture();
  assert.deepEqual(validateHostedArmIdentity(f), f.custody);
  assert.deepEqual(validateHostedArmProduct(f), f.abi);
});
for (const [name, mutate] of [
  ['wrong source', f => { f.artifact.workflow_run.head_sha = '0'.repeat(40); }],
  ['wrong attempt', f => { f.jobs.jobs[0].run_attempt = 1; }],
  ['skipped job', f => { f.jobs.jobs[0].conclusion = 'skipped'; }],
  ['missing job', f => { f.jobs.jobs = []; f.jobs.total_count = 0; }],
  ['duplicate job', f => { f.jobs.jobs.push({ ...f.jobs.jobs[0] }); f.jobs.total_count++; }],
  ['foreign artifact ID', f => { f.artifact.id++; }],
  ['wrong artifact digest', f => { f.artifact.digest = `sha256:${'0'.repeat(64)}`; }],
  ['preexisting artifact', f => { f.artifact.created_at = '2025-12-31T00:00:00Z'; }],
  ['failed upload', f => { f.jobs.jobs[0].steps[0].conclusion = 'failure'; }],
  ['wrong runner', f => { f.jobs.jobs[0].labels = ['ubuntu-24.04']; }],
]) test(`subproof refuses ${name}`, () => {
  const f = fixture(); mutate(f); assert.throws(() => validateHostedArmIdentity(f), /Hosted ARM subproof/);
});
for (const [name, mutate] of [
  ['x86 producer', f => { f.producer.environment.arch = 'x64'; }],
  ['foreign producer attempt', f => { f.producer.run.attempt--; }],
  ['unobserved startup', f => { f.producer.selection.commands[0].args = ['not-help']; }],
  ['wrong ABI machine', f => { f.abi.abi.elf_machine = 62; }],
  ['substituted binary', f => { f.receipt.files[0].sha256 = '0'.repeat(64); }],
  ['stale ABI Source', f => { f.abi.source_identity = '0'.repeat(40); }],
  ['ABI above common floor', f => { f.abi.abi.highest_imported_glibc = '2.43'; }],
  ['missing Pi5 board evidence', f => { f.abi.profiles.pop(); }],
  ['extra unqualified executable', f => { f.receipt.files.push({ path: 'install-bundle/unreviewed-tool', size: 1, sha256: '9'.repeat(64) }); }],
  ['aliased board profile', f => { f.abi.profiles[1].profile_artifact = f.abi.profiles[0].profile_artifact; }],
  ['substituted profile', f => { f.receipt.files[4].sha256 = '0'.repeat(64); }],
  ['substituted signed index', f => { f.receipt.files[1].sha256 = '0'.repeat(64); }],
  ['foreign signed index source', f => { f.abi.toolchain.signed_index_source = 'global apt'; }],
  ['missing signed index', f => { f.abi.toolchain.verified_signed_indices.pop(); }],
  ['wrong private build index path', f => { f.producer.selection.commands[1].args[5] = '/var/lib/apt/lists'; }],
  ['wrong ABI keyring hash', f => { f.abi.toolchain.ubuntu_archive_keyring_sha256 = `sha256:${'0'.repeat(64)}`; }],
]) test(`subproof refuses ${name}`, () => {
  const f = fixture(); mutate(f); assert.throws(() => validateHostedArmProduct(f));
});

async function archivedFixture(t, variation) {
  const f = fixture();
  const root = await mkdtemp(path.join(os.tmpdir(), 'conduit-arm-subproof-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const product = path.join(root, HOSTED_ARM_TARGET);
  const installer = path.join(product, 'install-bundle');
  const outer = path.join(root, 'outer');
  await mkdir(installer, { recursive: true }); await mkdir(outer);
  const hash = bytes => createHash('sha256').update(bytes).digest('hex');
  // Inert archive bytes: this is a custody/extraction test, never ARM execution.
  const binary = Buffer.from('inert binary fixture');
  await writeFile(path.join(installer, 'conduit-linux-aarch64'), binary);
  f.abi.artifact.bytes = binary.length; f.abi.artifact.sha256 = `sha256:${hash(binary)}`;
  for (const profile of f.abi.profiles) {
    for (const [name, sha] of [['profile_artifact', 'profile_sha256'], ['image_artifact', 'image_sha256']]) {
      const bytes = Buffer.from(profile[name]);
      await writeFile(path.join(installer, profile[name]), bytes);
      profile[sha] = `sha256:${hash(bytes)}`;
    }
  }
  await writeFile(path.join(installer, 'linux-aarch64-build.json'), JSON.stringify(f.abi));
  const common = ['conduit-linux-aarch64', 'linux-aarch64-build.json', 'install-linux-aarch64.sh', 'install-linux-aarch64.py', 'install-linux-aarch64.md',
    'linux-aarch64-noble.InRelease', 'linux-aarch64-noble-updates.InRelease', 'linux-aarch64-noble-security.InRelease'];
  for (const name of common.slice(2)) await writeFile(path.join(installer, name), `inert fixture ${name}`);
  for (const profile of f.abi.profiles) {
    const files = [];
    for (const name of [...common, profile.profile_artifact, profile.image_artifact]) {
      const data = await readFile(path.join(installer, name));
      files.push({ path: name, bytes: data.length, sha256: `sha256:${hash(data)}` });
    }
    if (variation === 'omitted-installer') files.splice(2, 1);
    if (variation === 'omitted-python-preflight') files.splice(3, 1);
    if (variation === 'omitted-install-doc') files.splice(4, 1);
    if (variation === 'substituted-image') files.at(-1).sha256 = `sha256:${'0'.repeat(64)}`;
    const bundleHash = createHash('sha256').update('conduit.release/host-bundle-content@1\0');
    for (const file of files) bundleHash.update(file.path).update('\0').update(file.sha256).update('\n');
    const manifest = { schema: 'conduit.release/host-bundle@1',
      target_id: variation === 'wrong-board' ? 'std/aarch64/foreign' : profile.target_id,
      source_identity: f.source, make_package_id: 'conduit-host-raspberry-pi@1', output: 'native-bundle',
      builder_adapter: 'conduit-host-raspberry-pi/build-raspios-native@1',
      deployment_adapter: 'conduit-host-raspberry-pi/install-raspios-package@1',
      bundle_sha256: `sha256:${bundleHash.digest('hex')}`, files };
    await writeFile(path.join(installer, `linux-aarch64-${profile.target_id.split('/').at(-1)}.json`), JSON.stringify(manifest));
  }
  if (variation === 'extra-unqualified-tool') await writeFile(path.join(installer, 'unreviewed-tool'), Buffer.from([0x7f, 0x45, 0x4c, 0x46]));
  await writeFile(path.join(product, 'producer.json'), JSON.stringify(f.producer));
  await sealTarget({ directory: product, target: HOSTED_ARM_TARGET, sha: f.source, proofClass: 'executable' });
  const archive = path.join(outer, ARM_ARCHIVE_FILE);
  const made = spawnSync('python3', ['-c', `import io,sys,tarfile,zipfile
root,target,output=sys.argv[1:]
buf=io.BytesIO()
with tarfile.open(fileobj=buf,mode='w',format=tarfile.USTAR_FORMAT) as tar:
 tar.add(root,arcname=target)
with zipfile.ZipFile(output,'w',compression=zipfile.ZIP_DEFLATED) as zip:
 zip.writestr(target+'.tar',buf.getvalue())
`, product, HOSTED_ARM_TARGET, archive], { encoding: 'utf8' });
  assert.equal(made.status, 0, made.stderr);
  const bytes = await readFile(archive);
  f.artifact.size_in_bytes = f.custody.artifact.bytes = bytes.length;
  f.artifact.digest = f.custody.artifact.digest = `sha256:${hash(bytes)}`;
  await writeFile(path.join(outer, ARM_CUSTODY_FILE), JSON.stringify(f.custody));
  const state = { reads: 0, duplicate: false, staleAfter: false };
  const metadata = async endpoint => {
    if (endpoint.endsWith('/artifacts?per_page=100')) return state.duplicate
      ? { total_count: 2, artifacts: [f.artifact, { ...f.artifact, id: 777 }] }
      : { total_count: 1, artifacts: [f.artifact] };
    if (endpoint.endsWith(`/artifacts/${f.artifact.id}`)) {
      state.reads++;
      return state.staleAfter && state.reads > 1 ? { ...f.artifact, expired: true } : f.artifact;
    }
    if (endpoint.includes('/attempts/')) return f.jobs;
    assert.fail(endpoint);
  };
  return { ...f, state, root, outer, archive, metadata, runRestore: () => restoreHostedArmSubproof({
    directory: outer, extraction: path.join(root, 'extract'), source: f.source, tree: f.tree,
    run: f.run, manifestDigest: f.manifestDigest, metadata }) };
}

test('real bounded nested archive restoration authenticates inert product bytes and reobserves custody', async t => {
  const f = await archivedFixture(t);
  assert.deepEqual(await f.runRestore(), f.custody);
  assert.equal(f.state.reads, 2);
});
test('real nested archive restoration refuses modified bytes before extraction', async t => {
  const f = await archivedFixture(t);
  const bytes = await readFile(f.archive); bytes[0] ^= 1; await writeFile(f.archive, bytes);
  await assert.rejects(f.runRestore(), /archive digest differs/);
});
test('real nested restoration refuses ambiguous artifact inventory', async t => {
  const f = await archivedFixture(t); f.state.duplicate = true;
  await assert.rejects(f.runRestore(), /ambiguous or missing/);
});
test('real nested restoration refuses expired artifact after otherwise valid decoded proof', async t => {
  const f = await archivedFixture(t); f.state.staleAfter = true;
  await assert.rejects(f.runRestore(), /foreign or substituted artifact/);
});

for (const [variation, expected] of [['wrong-board', /wrong board manifest/],
  ['omitted-installer', /required files/], ['omitted-python-preflight', /required files/], ['omitted-install-doc', /required files/], ['extra-unqualified-tool', /unexpected or missing ARM installer package file/],
  ['substituted-image', /differs from sealed product bytes/]]) {
  test(`authentic nested ZIP refuses ${variation} despite valid outer archive digest`, async t => {
    const f = await archivedFixture(t, variation);
    await assert.rejects(f.runRestore(), expected);
  });
}
