import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { TARGETS } from '../../tools/ci/pipeline/targets.mjs';
import { requireNativeArmRunner, requireResourceReserve, combineNativeArmSubproof } from '../../tools/ci/pipeline/hosted-arm-production.mjs';

const env = { GITHUB_ACTIONS: 'true', RUNNER_ENVIRONMENT: 'github-hosted', RUNNER_ARCH: 'ARM64', GITHUB_JOB: 'hosted-linux-arm64' };
const GiB = 1024 ** 3;
test('native ARM producer refuses self-host, x86, simulated architecture and wrong job', () => {
  assert.doesNotThrow(() => requireNativeArmRunner(env, 'linux', 'arm64'));
  for (const change of [{ GITHUB_ACTIONS: 'false' }, { RUNNER_ENVIRONMENT: 'self-hosted' }, { RUNNER_ARCH: 'X64' }, { GITHUB_JOB: 'target' }]) {
    assert.throws(() => requireNativeArmRunner({ ...env, ...change }, 'linux', 'arm64'), /requires dedicated native/);
  }
  assert.throws(() => requireNativeArmRunner(env, 'linux', 'x64'), /requires dedicated native/);
  assert.throws(() => requireNativeArmRunner(env, 'darwin', 'arm64'), /requires dedicated native/);
});
test('capacity admission fails closed, no nominal runner promises substitute for measurements', () => {
  assert.doesNotThrow(() => requireResourceReserve({ freeBytes: 4 * GiB, availableMemoryBytes: GiB }));
  for (const observed of [{ freeBytes: 4 * GiB - 1, availableMemoryBytes: GiB }, { freeBytes: 4 * GiB, availableMemoryBytes: GiB - 1 }, {}, { freeBytes: Infinity, availableMemoryBytes: GiB }]) {
    assert.throws(() => requireResourceReserve(observed), /reserve unavailable/);
  }
  assert.throws(() => requireResourceReserve({ freeBytes: 14 * GiB, availableMemoryBytes: 2 * GiB }, { disk: 8 * GiB, memory: 8 * GiB }), /reserve unavailable/);
});
test('ordinary scoped Candidate cannot masquerade as an Integration combiner', async () => {
  await assert.rejects(combineNativeArmSubproof({ source: 'a'.repeat(40), directory: '/unused', env: {} }), /requires exact x86 Integration producer/);
});
test('the subproducer and release download do not inflate target census', () => {
  assert.equal(TARGETS.length, 15);
  assert.equal(TARGETS.filter(target => target.id === 'hosted-linux').length, 1);
  assert.equal(TARGETS.some(target => target.id === 'hosted-linux-arm64'), false);
  const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
  assert.match(workflow, /name: hosted-linux-arm64-proof-attempt-\$\{\{ github.run_attempt \}\}/);
  assert.doesNotMatch(workflow, /name: product-hosted-linux-arm64/);
  assert.match(workflow, /name: target \/ hosted-linux/);
  assert.match(workflow, /other-target-matrix/);
});
