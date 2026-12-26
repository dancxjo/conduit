import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { candidateAdmission, canonicalCandidateAdmission, ARM_INPUT_SCHEMA } from '../../tools/ci/pipeline/train-input-admission.mjs';
import { captureTrain } from '../../tools/ci/pipeline/train.mjs';
import { observeHostedArmContract, HOSTED_ARM_JOB, HOSTED_ARM_MARKER, HOSTED_ARM_MARKER_PATH,
  HOSTED_ARM_MARKER_BLOB, hostedArmContractAtGit, readHostedArmContractAtAsync } from '../../tools/ci/pipeline/hosted-arm-proof-contract.mjs';
import { TARGETS } from '../../tools/ci/pipeline/targets.mjs';
import { fixture } from './helpers/train-fixture.mjs';

const a = 'a'.repeat(40), b = 'b'.repeat(40), c = 'c'.repeat(40), d = 'd'.repeat(40), e = 'e'.repeat(40), f = 'f'.repeat(40);
const repository = 'example/conduit';
const sourceContract = { baseSource: a, headSource: b, baseRequired: false, required: true };

function apiFor(baseActive, headActive, badMarker = false) {
  return (endpoint) => {
    if (endpoint.endsWith(`/commits/${a}`)) return { sha: a, tree: { sha: c } };
    if (endpoint.endsWith(`/commits/${b}`)) return { sha: b, tree: { sha: d } };
    if (endpoint.endsWith(`/trees/${c}`)) return { sha: c, truncated: false, tree: baseActive ? [{ path: '.github', mode: '040000', type: 'tree', sha: e }] : [] };
    if (endpoint.endsWith(`/trees/${d}`)) return { sha: d, truncated: false, tree: headActive ? [{ path: '.github', mode: '040000', type: 'tree', sha: f }] : [] };
    if (endpoint.endsWith(`/trees/${e}`)) return { sha: e, truncated: false, tree: [{ path: 'conduit-hosted-arm-proof', type: 'blob', mode: '100644', sha: HOSTED_ARM_MARKER_BLOB }] };
    if (endpoint.endsWith(`/trees/${f}`)) return { sha: f, truncated: false, tree: [{ path: 'conduit-hosted-arm-proof', type: 'blob', mode: '100644', sha: badMarker ? a : HOSTED_ARM_MARKER_BLOB }] };
    assert.fail(endpoint);
  };
}

function candidate({ head = b, hosted = true, arm = 'success' } = {}) {
  const run = { id: 12, run_attempt: 3, head_sha: head, status: 'completed', conclusion: 'success' };
  const names = [['proof / candidate/quick', 'success'], ['proof / admission', 'success'], ['proof / unit', 'skipped'],
    ...(hosted ? TARGETS.filter(t => t.family === 'hosted').map(t => [`proof / target / ${t.id}`, 'success'])
      : [['proof / target', 'skipped']]),
    ...(arm === null ? [] : [[HOSTED_ARM_JOB, arm]]), ['proof / complete', 'success'], ['candidate', 'success']];
  return { run, inventory: { total_count: names.length, jobs: names.map(([name, conclusion], id) => ({
    id: id + 1, name, conclusion, run_id: run.id, run_attempt: run.run_attempt, head_sha: head, status: 'completed',
  })) } };
}

test('only exact immutable source marker activates and protected active base cannot regress', async () => {
  assert.deepEqual(observeHostedArmContract(repository, a, b, apiFor(false, true)), sourceContract);
  assert.equal(observeHostedArmContract(repository, a, b, apiFor(false, false)).required, false);
  assert.equal(observeHostedArmContract(repository, a, b, apiFor(true, true)).baseRequired, true);
  assert.throws(() => observeHostedArmContract(repository, a, b, apiFor(true, false)), /cannot be removed/);
  assert.throws(() => observeHostedArmContract(repository, a, b, apiFor(false, true, true)), /unrecognized activation/);
  await assert.rejects(readHostedArmContractAtAsync(repository, b, apiFor(false, true), c), /tree differs/);
  assert.equal(await readHostedArmContractAtAsync(repository, b, apiFor(false, true), d), true);
  const api = apiFor(false, true);
  assert.throws(() => observeHostedArmContract(repository, a, b, endpoint => endpoint.endsWith(`/trees/${d}`)
    ? { ...api(endpoint), truncated: true } : api(endpoint)), /incomplete immutable/);
  assert.throws(() => observeHostedArmContract(repository, a, b, endpoint => endpoint.endsWith(`/trees/${d}`)
    ? { ...api(endpoint), tree: [{ mode: '040000', sha: f, type: 'tree' }] } : api(endpoint)), /incomplete immutable/);
});

test('legacy output and exact 15-target shape remain unchanged; active hosted job mandatory', () => {
  assert.equal(TARGETS.length, 15);
  const { run, inventory } = candidate({ arm: null });
  const legacy = candidateAdmission(run, inventory);
  assert.deepEqual(candidateAdmission(run, inventory, { ...sourceContract, required: false }), legacy);
  assert.equal('schema' in legacy, false);
  assert.throws(() => candidateAdmission(run, inventory, sourceContract), /missing or skipped/);
  const actual = candidate();
  assert.throws(() => candidateAdmission(actual.run, actual.inventory), /unknown job/);
  const active = candidateAdmission(actual.run, actual.inventory, sourceContract);
  assert.equal(active.schema, ARM_INPUT_SCHEMA);
  assert.deepEqual(canonicalCandidateAdmission(active), active);
  assert.deepEqual(active.contract, sourceContract);
  const noHosted = candidate({ hosted: false, arm: 'skipped' });
  assert.equal(candidateAdmission(noHosted.run, noHosted.inventory, sourceContract).tier, 'complete-candidate');
  const unselected = candidate({ hosted: false, arm: 'success' });
  assert.throws(() => candidateAdmission(unselected.run, unselected.inventory, sourceContract), /explicitly skipped/);
});

for (const [name, change] of [
  ['skipped required ARM', ({inventory}) => { inventory.jobs.find(j => j.name === HOSTED_ARM_JOB).conclusion = 'skipped'; }],
  ['duplicate ARM identity', ({inventory}) => { inventory.jobs.push({ ...inventory.jobs.find(j => j.name === HOSTED_ARM_JOB), id: 99 }); inventory.total_count++; }],
  ['wrong attempt', ({inventory}) => { inventory.jobs.find(j => j.name === HOSTED_ARM_JOB).run_attempt++; }],
  ['wrong Source', ({inventory}) => { inventory.jobs.find(j => j.name === HOSTED_ARM_JOB).head_sha = a; }],
  ['wrong run', ({inventory}) => { inventory.jobs.find(j => j.name === HOSTED_ARM_JOB).run_id++; }],
  ['failed ARM', ({inventory,run}) => {
    run.conclusion = 'failure';
    for (const job of inventory.jobs) if ([HOSTED_ARM_JOB,'proof / complete','candidate'].includes(job.name)) job.conclusion = 'failure';
  }],
]) test(`active Candidate refuses ${name}`, () => {
  const value = candidate(); change(value);
  assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /Candidate admission/);
});

test('actual reconstructed Git tree independently requires source-bound marker evidence', async t => {
  const f = await fixture(t);
  f.git('checkout', '-b', 'activation', f.base);
  await mkdir(path.join(f.directory, '.github'));
  await writeFile(path.join(f.directory, HOSTED_ARM_MARKER_PATH), HOSTED_ARM_MARKER);
  f.git('add', HOSTED_ARM_MARKER_PATH); f.git('commit', '-m', 'explicit activation');
  const source = f.git('rev-parse', 'HEAD');
  assert.equal(hostedArmContractAtGit(f.base, args => f.git(...args)), false);
  assert.equal(hostedArmContractAtGit(source, args => f.git(...args)), true);
  const selection = structuredClone(f.selections[0]);
  selection.pr.head.sha = source;
  const job = candidate({ head: source });
  selection.candidateRun = { ...selection.candidateRun, ...job.run };
  selection.candidateJobs = job.inventory;
  selection.hostedArmProof = { baseSource: f.base, headSource: source, baseRequired: false, required: true };
  const manifest = f.capture({ source, selections: [selection] });
  assert.equal(manifest.inputs[0].admission.schema, ARM_INPUT_SCHEMA);
  const omitted = structuredClone(selection);
  delete omitted.hostedArmProof;
  omitted.candidateJobs.jobs = omitted.candidateJobs.jobs.filter(j => j.name !== HOSTED_ARM_JOB);
  omitted.candidateJobs.total_count--;
  assert.throws(() => f.capture({ source, selections: [omitted] }), /activation differs from exact input Source/);
  const forgedBase = structuredClone(selection);
  forgedBase.hostedArmProof.baseSource = source;
  assert.throws(() => f.capture({ source, selections: [forgedBase] }), /exact development base/);
});

test('active cheap tier binds Source policy but still requires its exact three-job existing contract', () => {
  const value = candidate({ hosted: false, arm: null });
  const names = ['cheap-input/v1', 'proof', 'candidate'];
  value.inventory = { total_count: names.length, jobs: names.map((name, i) => ({
    id: i + 1, name, status: 'completed', conclusion: name === 'proof' ? 'skipped' : 'success',
    run_id: value.run.id, run_attempt: value.run.run_attempt, head_sha: value.run.head_sha,
  })) };
  const legacy = candidateAdmission(value.run, value.inventory);
  assert.equal(legacy.tier, 'cheap-input-v1');
  const active = candidateAdmission(value.run, value.inventory, sourceContract);
  assert.equal(active.tier, 'cheap-input-v1');
  assert.deepEqual(active.contract, sourceContract);
  value.inventory.jobs.push({ ...value.inventory.jobs[0], id: 4, name: HOSTED_ARM_JOB });
  value.inventory.total_count++;
  assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /cheap input requires/);
});

test('activated dedicated x86 skipped placeholder is admitted only for unselected hosted family', () => {
  const { run, inventory } = candidate({ hosted: false, arm: 'skipped' });
  const template = inventory.jobs[0];
  inventory.jobs.push({ ...template, id: 99, name: 'proof / target / hosted-linux', conclusion: 'skipped' });
  inventory.total_count++;
  assert.equal(candidateAdmission(run, inventory, sourceContract).tier, 'complete-candidate');
  // Other selected families can proceed concurrently while both hosted jobs are skipped.
  const placeholder = inventory.jobs.find(job => job.name === 'proof / target');
  placeholder.name = 'proof / target / browser'; placeholder.conclusion = 'success';
  assert.equal(candidateAdmission(run, inventory, sourceContract).tier, 'complete-candidate');
  inventory.jobs.push({ ...template, id: 100, name: 'proof / target / hosted-windows', conclusion: 'success' });
  inventory.total_count++;
  assert.throws(() => candidateAdmission(run, inventory, sourceContract), /incomplete selected product family/);
  // Activation only: legacy exact classifier is not broadened.
  const legacy = candidate({ hosted: false, arm: null });
  legacy.inventory.jobs.push({ ...legacy.inventory.jobs[0], id: 99,
    name: 'proof / target / hosted-linux', conclusion: 'skipped' });
  legacy.inventory.total_count++;
  assert.throws(() => candidateAdmission(legacy.run, legacy.inventory), /ambiguous target selection/);
});


test('activated unexpanded target-other is one skipped-only matrix alternative', () => {
  const value = candidate({ hosted: false, arm: 'skipped' });
  const template = value.inventory.jobs[0];
  const placeholder = value.inventory.jobs.find(job => job.name === 'proof / target');
  placeholder.name = 'proof / target-other';
  value.inventory.jobs.push({ ...template, id: 99, name: 'proof / target / hosted-linux', conclusion: 'skipped' });
  value.inventory.total_count++;
  assert.equal(candidateAdmission(value.run, value.inventory, sourceContract).tier, 'complete-candidate');
  for (const result of ['success', 'failure']) {
    placeholder.conclusion = result;
    assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /unknown job/);
  }
  placeholder.conclusion = 'skipped';
  value.inventory.jobs.push({ ...template, id: 100, name: 'proof / target / ${{ matrix.id }}', conclusion: 'skipped' });
  value.inventory.total_count++;
  assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /missing target selection/);
  const duplicate = value.inventory.jobs.pop(); value.inventory.total_count--;
  value.inventory.jobs.push({ ...duplicate, name: 'proof / target / hosted-windows', conclusion: 'success' });
  value.inventory.total_count++;
  assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /ambiguous target selection/);
  // Even without the skipped placeholder, a selected hosted sibling cannot
  // mask the absent successful native x86 and other hosted family products.
  value.inventory.jobs = value.inventory.jobs.filter(job => job !== placeholder);
  value.inventory.total_count--;
  assert.throws(() => candidateAdmission(value.run, value.inventory, sourceContract), /incomplete selected product family/);
  const legacy = candidate({ hosted: false, arm: null });
  legacy.inventory.jobs.find(job => job.name === 'proof / target').name = 'proof / target-other';
  assert.throws(() => candidateAdmission(legacy.run, legacy.inventory), /unknown job/);
});
