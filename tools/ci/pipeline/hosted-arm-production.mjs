// Native hosted ARM is a mandatory subproducer of hosted-linux, not another
// product lane. Only exhaustive Integration currently selects hosted Linux.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readFileSync, statfsSync, writeFileSync } from 'node:fs';
import { open, mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { HOSTED_ARM_TARGET, HOSTED_ARM_JOB, hostedArmContractAtGit } from './hosted-arm-proof-contract.mjs';
import { ARM_ARCHIVE_FILE, ARM_CUSTODY_FILE, restoreHostedArmSubproof, validateHostedArmIdentity } from './hosted-arm-subproof.mjs';
import { createBoundedTrainArtifactCommand } from './train-artifacts.mjs';
import { command, digest } from './targets/common.mjs';
import { acquireApt } from './acquisition/apt.mjs';
import { verifyNativeArmIndices } from './acquisition/native-arm-indices.mjs';
import { COMMON_APT } from './acquisition/tools.mjs';
import { recordTool } from './acquisition/metrics.mjs';
import { recordProductCommand } from './producer-custody.mjs';

const GiB = 1024 ** 3;
const fail = reason => { throw new Error(`Hosted ARM producer: ${reason}`); };
const sha = value => /^[a-f0-9]{40}$/.test(value ?? '');
const positive = n => Number.isSafeInteger(n) && n > 0;
function capture(program, args) {
  const result = spawnSync(program, args, { encoding: 'utf8', maxBuffer: 2 * 1024 ** 2, timeout: 60000 });
  if (result.error || result.status !== 0) fail(`${program} observation failed`);
  return result.stdout.trim();
}
const git = args => capture('git', args);
export function requireNativeArmRunner(env = process.env, platform = process.platform, arch = process.arch) {
  if (platform !== 'linux' || arch !== 'arm64' || env.GITHUB_ACTIONS !== 'true' ||
      env.RUNNER_ENVIRONMENT !== 'github-hosted' || env.RUNNER_ARCH !== 'ARM64' ||
      env.GITHUB_JOB !== HOSTED_ARM_TARGET) fail('requires dedicated native GitHub-hosted ARM64 job');
}
export function resourceObservation(directory) {
  const disk = statfsSync(directory);
  const available = /^MemAvailable:\s+(\d+) kB$/m.exec(readFileSync('/proc/meminfo', 'utf8'));
  const memory = available ? Number(available[1]) * 1024 : 0;
  if (!positive(memory) || !positive(disk.bavail * disk.bsize)) fail('memory/disk observation unavailable');
  return { freeBytes: disk.bavail * disk.bsize, availableMemoryBytes: memory };
}
export function requireResourceReserve(observed, { disk = 4 * GiB, memory = GiB } = {}) {
  if (!positive(observed?.freeBytes) || !positive(observed?.availableMemoryBytes) ||
      observed.freeBytes < disk || observed.availableMemoryBytes < memory) fail('measured runner reserve unavailable');
  return observed;
}
function nativeIndexDirectory(env = process.env) {
  if (!path.isAbsolute(env.RUNNER_TEMP ?? '') || !/^[1-9][0-9]*$/.test(env.GITHUB_RUN_ID ?? '') || !/^[1-9][0-9]*$/.test(env.GITHUB_RUN_ATTEMPT ?? '')) fail('invalid private native index custody path');
  return path.join(env.RUNNER_TEMP, `conduit-arm-indices-${env.GITHUB_RUN_ID}-${env.GITHUB_RUN_ATTEMPT}`);
}
function currentNativeIndices(source) {
  const directory = nativeIndexDirectory();
  const acquisition = JSON.parse(readFileSync('target/acquisition/hosted-linux-arm64.json', 'utf8'));
  const records = acquisition.tools?.filter(tool => tool.name === 'native-arm-noble-indices');
  if (acquisition.target !== HOSTED_ARM_TARGET || acquisition.sourceSha !== source || acquisition.outcome !== 'success' || records?.length !== 1) fail('missing exact native signed index acquisition');
  const { name, ...expected } = records[0];
  return verifyNativeArmIndices(directory, expected);
}
export function setupNativeArm() {
  requireNativeArmRunner();
  const before = requireResourceReserve(resourceObservation('.'), { disk: 9 * GiB, memory: 8 * GiB });
  acquireApt([...COMMON_APT, 'libsdl2-dev', 'binutils', 'python3', 'ubuntu-keyring', 'gpgv'], { nativeArmIndexDestination: nativeIndexDirectory() });
  for (const name of ['gcc', 'g++']) {
    const machine = capture(`/usr/bin/${name}`, ['-dumpmachine']);
    if (machine !== 'aarch64-linux-gnu') fail('native GNU compiler target differs');
    recordTool(name, { machine, version: capture(`/usr/bin/${name}`, ['--version']) });
  }
  const after = requireResourceReserve(resourceObservation('.'), { disk: 8 * GiB, memory: 8 * GiB });
  recordTool('native-arm-resource-admission', { before, after });
}

// One actual native build, no x86 cache/SDK snapshot. Stop the whole owned
// process group on timeout or reserve exhaustion; never retry build/proof.
export async function boundedNativeBuild(args, directory, env) {
  const started = performance.now();
  const initial = requireResourceReserve(resourceObservation(directory), { disk: 8 * GiB, memory: 8 * GiB });
  let minimumFreeBytes = initial.freeBytes, minimumAvailableMemoryBytes = initial.availableMemoryBytes;
  const child = spawn('cargo', args, { detached: true, env, stdio: 'inherit' });
  let failure;
  const stop = reason => {
    failure ??= reason;
    if (child.pid) { try { process.kill(-child.pid, 'SIGKILL'); } catch (error) { if (error.code !== 'ESRCH') throw error; } }
  };
  function sample() {
    try {
      const actual = resourceObservation(directory);
      minimumFreeBytes = Math.min(minimumFreeBytes, actual.freeBytes);
      minimumAvailableMemoryBytes = Math.min(minimumAvailableMemoryBytes, actual.availableMemoryBytes);
      requireResourceReserve(actual);
    } catch (error) { stop(error.message); }
  }
  const interval = setInterval(sample, 2000);
  const timeout = setTimeout(() => stop('native build exceeded 45-minute wall budget'), 45 * 60_000);
  let outcome = 'failed';
  try {
    const status = await new Promise((resolve, reject) => {
      child.once('error', reject); child.once('close', resolve);
    });
    sample();
    if (failure || status !== 0) fail(failure ?? `native build exit ${status}`);
    outcome = 'success';
    return { initial, final: resourceObservation(directory), minimumFreeBytes, minimumAvailableMemoryBytes,
      sampledEveryMs: 2000, durationMs: Math.round(performance.now() - started),
      scope: 'runner-wide-available-memory-and-filesystem-free-bytes', notAllocatorOrPeakRss: true };
  } finally {
    clearInterval(interval); clearTimeout(timeout);
    recordProductCommand({ program: 'cargo', args, durationMs: performance.now() - started, outcome, environment: env });
  }
}

export async function runNativeArmProducer({ source, directory }) {
  requireNativeArmRunner();
  if (!sha(source) || source !== process.env.GITHUB_SHA || !hostedArmContractAtGit(source, git)) fail('unactivated or foreign Source');
  const indices = currentNativeIndices(source);
  const output = path.join(directory, 'install-bundle');
  if (existsSync(output)) fail('stale native release output');
  const task = await mkdtemp(path.join(process.env.RUNNER_TEMP ?? tmpdir(), 'conduit-arm-cargo-'));
  const env = { ...process.env, CARGO_TARGET_DIR: task, CARGO_BUILD_JOBS: '2' };
  const args = ['+1.98.1', 'xtask', 'make', 'host', 'release', '--platform', 'linux-aarch64',
    '--native-display', '--source-identity', source, '--output', output, '--aarch64-native-apt-lists', indices.directory, '--locked'];
  const measured = await boundedNativeBuild(args, task, env);
  const after = currentNativeIndices(source);
  if (JSON.stringify(indices) !== JSON.stringify(after)) fail('native signed index custody changed during build');
  for (const file of indices.files) {
    if (digest(path.join(output, `linux-aarch64-${file.suite}.InRelease`)) !== file.sha256) fail('sealed native index differs from reviewed private acquisition');
  }
  const executable = path.join(output, 'conduit-linux-aarch64');
  const loader = '/lib/ld-linux-aarch64.so.1';
  command(loader, ['--verify', executable]);
  const listed = command(loader, ['--list', executable], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 65536 });
  if (listed.stderr || !listed.stdout || /not found/i.test(listed.stdout)) fail('native loader dependency resolution refused');
  writeFileSync(path.join(directory, 'native-loader.txt'), listed.stdout, { flag: 'wx' });
  command(executable, ['--help']);
  command('python3', ['-B', 'products/conduit/install/test_install_linux_aarch64.py', '-v']);
  writeFileSync(path.join(directory, 'native-resource-observation.json'), JSON.stringify(measured, null, 2) + '\n', { flag: 'wx' });
}

export async function combineNativeArmSubproof({ source, directory, env = process.env }) {
  if (env.GITHUB_ACTIONS !== 'true' || env.GITHUB_JOB !== 'target' || !sha(source) || source !== env.GITHUB_SHA) fail('requires exact x86 Integration producer');
  const metadata = endpoint => JSON.parse(capture('gh', ['api', endpoint]));
  const base = `repos/${env.GITHUB_REPOSITORY}`;
  const id = Number(env.GITHUB_RUN_ID), attempt = Number(env.GITHUB_RUN_ATTEMPT);
  const run = metadata(`${base}/actions/runs/${id}`);
  const manifestDigest = env.CONDUIT_TRAIN_MANIFEST_DIGEST || null;
  const protectedRun = (run.event === 'workflow_dispatch' && /^train\/[a-f0-9]{64}$/.test(run.head_branch ?? '') && /^[a-f0-9]{64}$/.test(manifestDigest ?? '')) ||
    (run.event === 'push' && run.head_branch === 'dev' && manifestDigest === null);
  // Candidate's current scoped target scanner never selects hosted Linux.
  // If that changes, refuse until the merge-preview authority is implemented.
  if (!protectedRun || run.path !== '.github/workflows/integration.yml' || run.head_sha !== source || run.id !== id || run.run_attempt !== attempt ||
      run.repository?.full_name !== env.GITHUB_REPOSITORY || run.repository.id !== Number(env.GITHUB_REPOSITORY_ID)) fail('not exact exhaustive Integration run/attempt');
  const tree = git(['rev-parse', `${source}^{tree}`]);
  const jobs = metadata(`${base}/actions/runs/${id}/attempts/${attempt}/jobs?per_page=100`);
  const inventory = metadata(`${base}/actions/runs/${id}/artifacts?per_page=100`);
  if (!Array.isArray(inventory.artifacts) || inventory.total_count !== inventory.artifacts.length || inventory.artifacts.length > 100) fail('incomplete ARM artifact inventory');
  const name = `hosted-linux-arm64-proof-attempt-${attempt}`;
  const candidates = inventory.artifacts.filter(item => item.name === name);
  const producers = jobs.jobs?.filter(job => job.name === HOSTED_ARM_JOB) ?? [];
  if (candidates.length !== 1 || producers.length !== 1) fail('missing or duplicate native producer');
  const artifact = candidates[0];
  const custody = { schema: 'conduit.pipeline/hosted-arm-subproof@1', source, tree, runId: id, runAttempt: attempt,
    jobId: producers[0].id, artifact: { id: artifact.id, name, bytes: artifact.size_in_bytes, digest: artifact.digest } };
  validateHostedArmIdentity({ custody, artifact, run, source, tree, jobs });
  const destination = path.join(directory, ARM_ARCHIVE_FILE);
  const archive = await open(destination, 'wx');
  try {
    const download = createBoundedTrainArtifactCommand();
    const result = await download('gh', ['api', `${base}/actions/artifacts/${artifact.id}/zip`],
      { output: archive, maximumBytes: custody.artifact.bytes, maxBuffer: 65536, timeout: 10 * 60_000 });
    if (result.status !== 0) fail('native artifact download failed');
  } finally { await archive.close(); }
  writeFileSync(path.join(directory, ARM_CUSTODY_FILE), JSON.stringify(custody, null, 2) + '\n', { flag: 'wx' });
  const stage = await mkdtemp(path.join(env.RUNNER_TEMP ?? tmpdir(), 'conduit-arm-verify-'));
  await restoreHostedArmSubproof({ directory, extraction: path.join(stage, 'restored'), source, tree, run, manifestDigest, metadata });
  const current = metadata(`${base}/actions/runs/${id}`);
  if (current.id !== id || current.run_attempt !== attempt || current.head_sha !== source) fail('Integration changed during native subproof acquisition');
}
