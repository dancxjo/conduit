import assert from 'node:assert/strict';
import { copyFileSync, readFileSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';
import { createPublisher } from '../../tools/ci/pipeline/publish.mjs';
import { sealTarget } from '../../tools/ci/pipeline/receipts.mjs';

const source = 'a'.repeat(40);
const previous = 'b'.repeat(40);
const accepted = 'c'.repeat(40);
const tree = 'd'.repeat(40);
const repository = 'example/conduit';
const targets = [{ id: 'hosted-linux', proofClass: 'executable' }];

async function fixture(t, repositoryName = null, adoptionStager = null, sitePreparer = null, publicationIdentity = null) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'pipeline-publish-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const directory = path.join(root, 'bundle');
  const product = path.join(directory, 'hosted-linux');
  const storage = path.join(root, 'uploaded');
  await mkdir(product, { recursive: true });
  await mkdir(storage);
  await writeFile(path.join(product, 'conduit'), 'tested binary');
  await sealTarget({ directory: product, target: 'hosted-linux', sha: source, proofClass: 'executable' });
  const state = {
    integration: { id: 123, run_attempt: 1, repository: { id: 101, full_name: repository }, head_repository: { id: 101, full_name: repository },
      event: 'push', head_branch: 'dev', path: '.github/workflows/integration.yml',
      status: 'completed', conclusion: 'success', head_sha: source },
    head: source, main: previous, acceptedTree: tree, ancestor: true,
    dev: '9'.repeat(40), devContainsSource: true,
    open: [], own: [], refs: [], releases: [], assets: [], calls: [], uploads: 0,
    publisher: { id: 456, run_attempt: 1, path: '.github/workflows/publish.yml', event: 'workflow_run',
      status: 'in_progress', conclusion: null, repository: { id: 101, full_name: repository },
      head_repository: { id: 101, full_name: repository } },
  };
  const response = value => ({ status: 0, stdout: typeof value === 'string' ? value : JSON.stringify(value), stderr: '' });
  const command = (program, args, options) => {
    state.calls.push([program, ...args]);
    if (program === 'tar') return spawnSync(program, args, options);
    if (program === 'git') return response(args[1] === 'HEAD' ? state.head : tree);
    assert.equal(program, 'gh');
    if (args[0] === 'repo') return response(repository);
    if (args[0] === 'release') {
      const name = args[1] === 'upload' ? path.basename(args[3]) : args[args.indexOf('--pattern') + 1];
      if (args[1] === 'upload') {
        state.uploads++;
        if (state.failUpload === state.uploads) return { status: 1, stderr: 'simulated upload failure' };
        copyFileSync(args[3], path.join(storage, name));
        state.assets.push({ name, id: state.assets.length + 1 });
        if (state.moveTagDuringUpload) state.tagSha = previous;
      } else {
        copyFileSync(path.join(storage, name), path.join(args[args.indexOf('--dir') + 1], name));
      }
      return response('');
    }
    assert.equal(args[0], 'api');
    const endpoint = args[1].replace(`repos/${repositoryName || repository}/`, '');
    const method = args.includes('--method') ? args[args.indexOf('--method') + 1] : 'GET';
    const fields = Object.fromEntries(args.flatMap((arg, i) => ['-F', '-f'].includes(arg) ? [args[i + 1].split(/=(.*)/s).slice(0, 2)] : []));
    let result;
    if (endpoint === 'actions/runs/123') result = state.integration;
    else if (endpoint === 'actions/runs/456') result = state.publisher;
    else if (endpoint === `git/commits/${source}`) result = { tree: { sha: tree } };
    else if (endpoint === `git/commits/${accepted}`) result = state.mainCommit ?? { tree: { sha: state.acceptedTree } };
    else if (endpoint === `git/commits/${previous}`) result = { tree: { sha: tree }, parents: [] };
    else if (endpoint === `git/commits/${'f'.repeat(40)}`) result = { tree: { sha: state.priorSourceTree } };
    else if (endpoint === 'git/ref/heads/dev') result = { object: { sha: state.dev } };
    else if (endpoint === `compare/${source}...${state.dev}`) {
      result = { status: state.devContainsSource ? 'ahead' : 'diverged',
        merge_base_commit: { sha: state.devContainsSource ? source : previous } };
    }
    else if (endpoint === 'git/ref/heads/main') result = { object: { sha: state.main } };
    else if (endpoint.startsWith('compare/')) {
      const ancestor = endpoint.slice('compare/'.length).split('...')[0];
      const allowed = state.ancestor || state.allowedAncestors?.includes(ancestor);
      result = { status: allowed ? 'ahead' : 'diverged', merge_base_commit: { sha: allowed ? ancestor : 'e'.repeat(40) } };
    } else if (endpoint.startsWith('pulls?state=open')) result = state.open;
    else if (endpoint.startsWith('pulls?state=all')) result = state.own;
    else if (endpoint.startsWith('git/matching-refs/heads/')) result = state.refs;
    else if (endpoint.startsWith('git/matching-refs/tags/')) result = state.tagSha ? [{ ref: `refs/tags/release-${source}`, object: { sha: state.tagSha } }] : [];
    else if (endpoint === 'git/refs' && method === 'POST') {
      result = { ref: fields.ref, object: { sha: fields.sha } };
      if (fields.ref.startsWith('refs/tags/')) {
        if (state.failTagCreation) return { status: 1, stderr: 'simulated tag authorization failure' };
        assert.equal(fields.sha, accepted);
        state.tagSha = fields.sha;
      } else state.refs.push(result);
    } else if (endpoint === 'pulls' && method === 'POST') {
      result = { number: 9, state: 'open', head: { sha: source, repo: { full_name: repository }, ref: fields.head } };
      state.own.push(result);
    } else if (endpoint === `statuses/${source}` && method === 'POST') {
      if (state.failStatus) return { status: 1, stderr: 'simulated status failure' };
      assert.equal(fields.state, 'success');
      assert.equal(fields.context, 'release-verification');
      assert.equal(fields.target_url, `https://github.com/${repository}/actions/runs/123`);
      result = fields;
    } else if (endpoint === 'pulls/9/merge' && method === 'PUT') {
      assert.equal(fields.sha, source);
      assert.equal(fields.merge_method, 'merge');
      state.main = accepted;
      state.mainCommit = undefined;
      Object.assign(state.own[0], { state: 'closed', merged_at: '2026-10-02T00:00:00Z', merge_commit_sha: accepted });
      result = { merged: true, sha: accepted };
    } else if (endpoint === 'releases?per_page=100') result = state.releases;
    else if (endpoint === 'releases' && method === 'POST') {
      assert.equal(state.tagSha, accepted, 'exact accepted tag must precede release creation');
      assert.equal(fields.target_commitish, undefined, 'existing tag owns identity without historical target_commitish');
      assert.equal(fields.draft, 'true');
      result = { id: 7, tag_name: fields.tag_name, target_commitish: 'dev', draft: true, prerelease: false };
      state.releases.push(result);
    } else if (endpoint === 'releases/7/assets?per_page=100') result = state.assets;
    else if (endpoint === 'releases/7' && method === 'PATCH') {
      state.releases[0].draft = false;
      state.releases[0].make_latest = fields.make_latest;
      if (fields.make_latest === 'true') state.latestTag = state.releases[0].tag_name;
      result = state.releases[0];
    } else if (endpoint === `commits/release-${source}`) result = { sha: state.tagSha ?? accepted };
    else assert.fail(`Unexpected API operation ${method} ${endpoint}`);
    return response(args.includes('--slurp') ? [result] : result);
  };
  const output = path.join(root, 'output');
  const publicationReceipt = path.join(root, 'publication-receipt.json');
  const publish = createPublisher({ command, targets, output, repositoryName, adoptionStager, sitePreparer,
    publicationIdentity, publicationReceipt });
  return { state, directory, product, output, storage, publicationReceipt, publish: () => publish('123', directory) };
}

function mutations(state) {
  return state.calls.filter(call => call.includes('POST') || call.includes('PUT') || call.includes('PATCH') || call[2] === 'upload');
}

test('promotes a release PR and publishes verified artifacts with separate source/main identities', async t => {
  const f = await fixture(t);
  const result = await f.publish();
  assert.equal(result.sourceSha, source);
  assert.equal(result.mainSha, accepted);
  assert.equal(result.treeSha, tree);
  assert.equal(f.state.releases[0].draft, false);
  assert.equal(f.state.releases[0].make_latest, 'true');
  assert.equal(f.state.latestTag, `release-${source}`);
  assert.equal(f.state.uploads, 2);
  const statusIndex = f.state.calls.findIndex(call => call[2] === `repos/${repository}/statuses/${source}`);
  const mergeIndex = f.state.calls.findIndex(call => call[2] === `repos/${repository}/pulls/9/merge`);
  assert.ok(statusIndex > 0);
  assert.equal(mergeIndex, statusIndex + 1, 'exact-source status must succeed immediately before guarded merge');
  const manifest = JSON.parse(await readFile(path.join(f.storage, 'manifest.json'), 'utf8'));
  assert.equal(manifest.testedSourceSha, source);
  assert.equal(manifest.acceptedMainSha, accepted);
  assert.equal(manifest.targets[0].proofClass, 'executable');
  assert.equal(await readFile(f.output, 'utf8'), `bundle=${f.directory}\nmain-sha=${accepted}\nsource-sha=${source}\nsite-current=true\n`);
  assert.ok(!f.state.calls.some(call => call.includes('--clobber') || call.includes('cargo')));
  assert.ok(!f.state.calls.some(call => call.includes('PATCH') && call[2].includes('git/refs')));
});

test('uses Actions repository identity without a GraphQL repository lookup', async t => {
  const f = await fixture(t, repository);
  await f.publish();
  assert.equal(f.state.calls.some(call => call[0] === 'gh' && call[1] === 'repo'), false);
});

test('refuses an Actions repository identity inconsistent with the integration run', async t => {
  const f = await fixture(t, 'other/conduit');
  await assert.rejects(f.publish(), /successful dev integration run/);
  assert.equal(mutations(f.state).length, 0);
});

for (const [name, mutate] of [
  ['failed run', s => { s.integration.conclusion = 'failure'; }],
  ['skipped run', s => { s.integration.conclusion = 'skipped'; }],
  ['cancelled run', s => { s.integration.conclusion = 'cancelled'; }],
  ['unfinished run', s => { s.integration.status = 'in_progress'; }],
  ['PR run', s => { s.integration.event = 'pull_request'; }],
  ['wrong branch', s => { s.integration.head_branch = 'main'; }],
  ['wrong workflow', s => { s.integration.path = '.github/workflows/candidate.yml'; }],
  ['wrong repository', s => { s.integration.repository.full_name = 'other/conduit'; }],
  ['fork source', s => { s.integration.head_repository.full_name = 'other/conduit'; }],
  ['wrong checkout', s => { s.head = previous; }],
  ['diverged main', s => { s.ancestor = false; }],
  ['source removed from dev', s => { s.devContainsSource = false; }],
  ['another release', s => { s.open = [{ head: { ref: 'release/another' } }]; }],
  ['open synchronization', s => { s.open = [{ head: { ref: 'sync/another' } }]; }],
]) {
  test(`refuses ${name} before any GitHub mutation`, async t => {
    const f = await fixture(t);
    mutate(f.state);
    await assert.rejects(f.publish());
    assert.equal(mutations(f.state).length, 0);
  });
}

test('tampered bundle cannot promote main', async t => {
  const f = await fixture(t);
  await writeFile(path.join(f.product, 'conduit'), 'tampered');
  await assert.rejects(f.publish(), /digest or file set/);
  assert.equal(mutations(f.state).length, 0);
});

test('a merge tree mismatch refuses release publication', async t => {
  const f = await fixture(t);
  f.state.acceptedTree = 'e'.repeat(40);
  await assert.rejects(f.publish(), /tree differs/);
  assert.equal(f.state.uploads, 0);
  assert.equal(f.state.releases.length, 0);
});

test('resumes a partially uploaded draft without merging or replacing verified assets', async t => {
  const f = await fixture(t);
  f.state.failUpload = 2;
  await assert.rejects(f.publish(), /upload failure/);
  assert.equal(f.state.assets.length, 1);
  assert.equal(f.state.releases[0].draft, true);
  const mergeCount = () => f.state.calls.filter(call => call[2]?.endsWith('/merge')).length;
  assert.equal(mergeCount(), 1);
  await f.publish();
  assert.equal(mergeCount(), 1);
  assert.equal(f.state.assets.length, 2);
  assert.equal(f.state.uploads, 3);
  assert.equal(f.state.releases[0].draft, false);
  // A fully completed rerun only checks existing assets and identities.
  await f.publish();
  assert.equal(mergeCount(), 1);
  assert.equal(f.state.uploads, 3);
});

test('an existing different asset is never overwritten', async t => {
  const f = await fixture(t);
  await f.publish();
  await writeFile(path.join(f.storage, 'hosted-linux.tar.gz'), 'different bytes');
  await assert.rejects(f.publish(), /Existing asset differs/);
  assert.equal(f.state.uploads, 2);
  assert.equal(readFileSync(path.join(f.storage, 'hosted-linux.tar.gz'), 'utf8'), 'different bytes');
});

test('a moved release tag is refused on rerun', async t => {
  const f = await fixture(t);
  await f.publish();
  f.state.tagSha = previous;
  await assert.rejects(f.publish(), /tag has moved/);
  assert.equal(f.state.uploads, 2);
});


test('a second release accepts the prior source lineage without syncing the main merge to dev', async t => {
  const f = await fixture(t);
  const priorSource = 'f'.repeat(40);
  f.state.main = accepted;
  f.state.ancestor = false;
  f.state.allowedAncestors = [priorSource];
  f.state.priorSourceTree = 'e'.repeat(40);
  f.state.mainCommit = { tree: { sha: f.state.priorSourceTree }, parents: [{ sha: previous }, { sha: priorSource }] };
  const result = await f.publish();
  assert.equal(result.treeSha, tree);
  assert.equal(f.state.uploads, 2);
});

test('main-only content in a previous release merge blocks the next promotion', async t => {
  const f = await fixture(t);
  f.state.main = accepted;
  f.state.ancestor = false;
  f.state.priorSourceTree = 'e'.repeat(40);
  f.state.mainCommit = { tree: { sha: tree }, parents: [{ sha: previous }, { sha: 'f'.repeat(40) }] };
  await assert.rejects(f.publish(), /tree differs/);
  assert.equal(mutations(f.state).length, 0);
});


test('failed commit status prevents the release PR merge and publication', async t => {
  const f = await fixture(t);
  f.state.failStatus = true;
  await assert.rejects(f.publish(), /status failure/);
  assert.equal(f.state.main, previous);
  assert.ok(!f.state.calls.some(call => call[2]?.endsWith('/merge')));
  assert.equal(f.state.uploads, 0);
  assert.equal(f.state.releases.length, 0);
});


test('tag authorization failure leaves main accepted but creates no release or assets', async t => {
  const f = await fixture(t);
  f.state.failTagCreation = true;
  await assert.rejects(f.publish(), /tag authorization failure/);
  assert.equal(f.state.main, accepted);
  assert.equal(f.state.releases.length, 0);
  assert.equal(f.state.uploads, 0);
});

test('pre-existing wrong tag is never replaced', async t => {
  const f = await fixture(t);
  f.state.tagSha = previous;
  await assert.rejects(f.publish(), /tag has moved/);
  assert.equal(f.state.tagSha, previous);
  assert.equal(f.state.releases.length, 0);
});

test('tag movement while assets upload prevents publishing the draft', async t => {
  const f = await fixture(t);
  f.state.moveTagDuringUpload = true;
  await assert.rejects(f.publish(), /tag changed before publication/);
  assert.equal(f.state.releases[0].draft, true);
});


test('resuming a historical draft preserves the newer latest release', async t => {
  const f = await fixture(t);
  f.state.failUpload = 2;
  await assert.rejects(f.publish(), /upload failure/);
  assert.equal(f.state.releases[0].draft, true);
  // Another tested batch has since advanced main and published successfully.
  f.state.main = '8'.repeat(40);
  f.state.latestTag = 'release-newer-tested-source';
  await f.publish();
  assert.equal(f.state.releases[0].draft, false);
  assert.equal(f.state.releases[0].make_latest, 'false');
  assert.match(await readFile(f.output, 'utf8'), /site-current=false\n$/);
  assert.equal(f.state.latestTag, 'release-newer-tested-source');
  assert.equal(f.state.assets.length, 2);
});

test('publication requires its own authenticated staging before any stable mutation', async t => {
  const f = await fixture(t, null, async () => { throw new Error('archive custody failed'); });
  await assert.rejects(f.publish(), /archive custody failed/);
  assert.equal(mutations(f.state).length, 0);
});

test('publisher uses the authenticated bundle and retains original train/acceptance identities', async t => {
  let staged;
  const f = await fixture(t, null, async () => staged);
  staged = { adopted: true, bundle: f.directory, proofRunId: 77, runAttempt: 2,
    acceptanceRunId: 123, acceptanceRunAttempt: 1, manifestDigest: 'e'.repeat(64) };
  await f.publish();
  const manifest = JSON.parse(await readFile(path.join(f.storage, 'manifest.json'), 'utf8'));
  assert.deepEqual(manifest.adoptedProof, { runId: 77, runAttempt: 2,
    acceptanceRunId: 123, acceptanceRunAttempt: 1, manifestDigest: 'e'.repeat(64) });
  assert.match(await readFile(f.output, 'utf8'), new RegExp('bundle='));
  assert.ok(!f.state.calls.some(call => call.includes('cargo')));
});


test('site composition failure refuses promotion before any GitHub mutation', async t => {
  const f = await fixture(t, null, null, async ({ source: actual }) => {
    assert.equal(actual, source);
    throw new Error('composed site contains broken links');
  });
  await assert.rejects(f.publish(), /composed site contains broken links/);
  assert.equal(mutations(f.state).length, 0);
});

test('publisher prepares the authenticated bundle before promotion and exposes its fresh site', async t => {
  let f;
  const site = path.join(os.tmpdir(), 'prepared-pages-site');
  f = await fixture(t, null, async () => ({ bundle: f.directory }), async ({ directory, source: actual }) => {
    assert.equal(directory, f.directory);
    assert.equal(actual, source);
    assert.equal(mutations(f.state).length, 0);
    return site;
  });
  await f.publish();
  assert.ok((await readFile(f.output, 'utf8')).includes(`pages-site=${site}\n`));
});


const publicationIdentity = { runId: 456, runAttempt: 1, workflow: '.github/workflows/publish.yml' };
test('run-bound publication receipt preserves stable release manifest bytes', async t => {
  const { createHash } = await import('node:crypto');
  const f = await fixture(t, null, null, null, publicationIdentity);
  await f.publish();
  const bytes = await readFile(path.join(f.storage, 'manifest.json'));
  const manifest = JSON.parse(bytes);
  const receipt = JSON.parse(await readFile(f.publicationReceipt));
  assert.equal(manifest.publication, undefined, 'attempt identity must not destabilize resumable release assets');
  assert.deepEqual(receipt.publication, publicationIdentity);
  assert.equal(receipt.integrationRun, 123);
  assert.equal(receipt.acceptanceRunAttempt, 1);
  assert.equal(receipt.testedSourceSha, source);
  assert.equal(receipt.acceptedMainSha, accepted);
  assert.equal(receipt.treeSha, tree);
  assert.equal(receipt.releaseManifestSha256, createHash('sha256').update(bytes).digest('hex'));
});
for (const [field, value] of [['run_attempt', 2], ['event', 'push'], ['path', '.github/workflows/ci.yml'], ['status', 'completed']]) {
  test(`publisher refuses wrong publication ${field} before stable mutations`, async t => {
    const f = await fixture(t, null, null, null, publicationIdentity);
    f.state.publisher[field] = value;
    await assert.rejects(f.publish(), /Publication run identity refused/);
    assert.equal(mutations(f.state).length, 0);
  });
}
test('publisher refuses publication run movement before promotion after site preparation', async t => {
  let f;
  f = await fixture(t, null, null, async () => {
    f.state.publisher.run_attempt = 2;
    return path.join(os.tmpdir(), 'fixture-site');
  }, publicationIdentity);
  await assert.rejects(f.publish(), /Publication run identity refused/);
  assert.equal(mutations(f.state).length, 0);
});

test('publisher emits the verified ARM subbundle as a separate release download without extra target', async t => {
  let staged;
  const f = await fixture(t, repository, async () => staged);
  const armBundle = path.join(path.dirname(f.directory), 'validated-arm');
  const arm = path.join(armBundle, 'hosted-linux-arm64');
  const install = path.join(arm, 'install-bundle');
  await mkdir(install, { recursive: true });
  // Inert fixtures at the already-authenticated staging boundary; nested
  // source/attempt/ABI and board manifest attacks are tested in subproof tests.
  const boardNames = ['raspberry-pi-3-model-b-plus-rev-1.3', 'raspberry-pi-5-model-b-rev-1.1-8gb'];
  const names = ['conduit-linux-aarch64', 'linux-aarch64-build.json', 'install-linux-aarch64.sh', 'install-linux-aarch64.py', 'install-linux-aarch64.md',
    'linux-aarch64-noble.InRelease', 'linux-aarch64-noble-updates.InRelease', 'linux-aarch64-noble-security.InRelease',
    ...boardNames.flatMap(board => [`linux-aarch64-${board}.json`, `${board}-aarch64-linux.host.conduit`, `${board}-aarch64-linux.image.json`])];
  for (const name of names) await writeFile(path.join(install, name), `retained inert ${name}`);
  await sealTarget({ directory: arm, target: 'hosted-linux-arm64', sha: source, proofClass: 'executable' });
  for (const name of ['hosted-linux-arm64-proof.json', 'hosted-linux-arm64-proof.zip']) await writeFile(path.join(f.product, name), 'retained nested fixture');
  await sealTarget({ directory: f.product, target: 'hosted-linux', sha: source, proofClass: 'executable' });
  staged = { adopted: false, bundle: f.directory };
  await assert.rejects(f.publish(), /must retain the authenticated hosted ARM/);
  assert.equal(mutations(f.state).length, 0);
  staged.hostedArmBundle = armBundle;
  await f.publish();
  assert.equal(f.state.uploads, 3);
  const manifest = JSON.parse(await readFile(path.join(f.storage, 'manifest.json'), 'utf8'));
  assert.deepEqual(manifest.targets.map(target => target.target), ['hosted-linux']);
  assert.equal(manifest.hostedLinuxArmSubproof.target, 'hosted-linux-arm64');
  assert.deepEqual(manifest.assets.map(asset => asset.name), ['hosted-linux.tar.gz', 'hosted-linux-arm64.tar.gz']);
  const archive = path.join(f.storage, 'hosted-linux-arm64.tar.gz');
  const tar = spawnSync('tar', ['-tzf', archive], { encoding: 'utf8' });
  assert.equal(tar.status, 0);
  for (const name of names) {
    const member = `hosted-linux-arm64/install-bundle/${name}`;
    assert.ok(tar.stdout.split('\n').includes(member), member);
    const extracted = spawnSync('tar', ['-xOzf', archive, member], { encoding: 'utf8' });
    assert.equal(extracted.status, 0);
    assert.equal(extracted.stdout, `retained inert ${name}`);
  }
  // Existing immutable release cannot silently omit the new required asset.
  f.state.assets = f.state.assets.filter(asset => asset.name !== 'hosted-linux-arm64.tar.gz');
  await assert.rejects(f.publish(), /Published release is incomplete/);
  assert.equal(f.state.uploads, 3);
});
