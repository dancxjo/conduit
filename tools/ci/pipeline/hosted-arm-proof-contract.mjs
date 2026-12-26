// One exact, source-bound, monotonic hosted ARM proof activation. The marker
// is intentionally absent until the separate reviewed workflow activation.
// An arbitrary flag, job name, or missing API response is not activation.
import { createHash } from 'node:crypto';

export const HOSTED_ARM_TARGET = 'hosted-linux-arm64';
export const NOBLE_ARM_SUITES = Object.freeze(['noble', 'noble-updates', 'noble-security']);
export const nobleArmIndexName = suite => `ports.ubuntu.com_ubuntu-ports_dists_${suite}_InRelease`;
export const HOSTED_ARM_JOB = 'proof / hosted-linux-arm64';
export const HOSTED_ARM_MARKER_PATH = '.github/conduit-hosted-arm-proof';
export const HOSTED_ARM_MARKER = 'conduit.pipeline/hosted-linux-arm64-proof@1\n';
const bytes = Buffer.from(HOSTED_ARM_MARKER);
export const HOSTED_ARM_MARKER_BLOB = createHash('sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
const sha = value => typeof value === 'string' && /^[a-f0-9]{40}$/.test(value);
const fail = why => { throw new Error(`Hosted ARM proof contract: ${why}`); };
const keys = (value, expected) => value && JSON.stringify(Object.keys(value).sort()) === JSON.stringify([...expected].sort());

function entry(tree, name) {
  if (!Array.isArray(tree.tree) || tree.truncated !== false || tree.tree.length > 4096 ||
      tree.tree.some(item => !item || typeof item.path !== 'string' || !item.path || item.path.includes('/') ||
        !sha(item.sha) || !['blob', 'tree', 'commit'].includes(item.type) || !/^[0-9]{6}$/.test(item.mode ?? '')) ||
      new Set(tree.tree.map(item => item.path)).size !== tree.tree.length) fail('incomplete immutable tree inventory');
  return tree.tree.find(item => item?.path === name);
}
function marker(item) {
  if (!item) return false;
  if (item.type !== 'blob' || item.mode !== '100644' || item.sha !== HOSTED_ARM_MARKER_BLOB) {
    fail('unrecognized activation marker');
  }
  return true;
}

// A generator keeps the same immutable object checks in the synchronous
// Candidate observer and asynchronous protected artifact restoration.
function* contractQueries(repository, source, expectedTree) {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repository ?? '') || !sha(source) ||
      (expectedTree !== undefined && !sha(expectedTree))) fail('invalid Source identity');
  const base = `repos/${repository}/git`;
  const commit = yield `${base}/commits/${source}`;
  const rootSha = commit?.tree?.sha;
  if (commit?.sha !== source || !sha(rootSha) ||
      (expectedTree !== undefined && rootSha !== expectedTree)) fail('Source tree differs');
  const root = yield `${base}/trees/${rootSha}`;
  if (root?.sha !== rootSha) fail('immutable root tree differs');
  const github = entry(root, '.github');
  if (!github) return false;
  if (github.type !== 'tree' || github.mode !== '040000' || !sha(github.sha)) fail('workflow directory differs');
  const directory = yield `${base}/trees/${github.sha}`;
  if (directory?.sha !== github.sha) fail('immutable workflow tree differs');
  return marker(entry(directory, 'conduit-hosted-arm-proof'));
}

export function readHostedArmContractAt(repository, source, api) {
  const queries = contractQueries(repository, source);
  let step = queries.next();
  while (!step.done) step = queries.next(api(step.value));
  return step.value;
}

export async function readHostedArmContractAtAsync(repository, source, api, expectedTree) {
  const queries = contractQueries(repository, source, expectedTree);
  let step = queries.next();
  while (!step.done) step = queries.next(await api(step.value));
  return step.value;
}

export function canonicalHostedArmContract(value) {
  if (!keys(value, ['baseSource', 'headSource', 'baseRequired', 'required']) ||
      !sha(value.baseSource) || !sha(value.headSource) ||
      typeof value.baseRequired !== 'boolean' || typeof value.required !== 'boolean') fail('invalid Source-bound contract');
  if (value.baseRequired && !value.required) fail('protected hosted ARM requirement cannot be removed');
  return { baseSource: value.baseSource, headSource: value.headSource,
    baseRequired: value.baseRequired, required: value.required };
}

export function observeHostedArmContract(repository, baseSource, headSource, api) {
  return canonicalHostedArmContract({ baseSource, headSource,
    baseRequired: readHostedArmContractAt(repository, baseSource, api),
    required: readHostedArmContractAt(repository, headSource, api) });
}

// Independent local check on Git's exact reconstructed train tree, never a
// claimed Candidate contract. Git's ls-tree emits no result for absent path.
export function hostedArmContractAtGit(source, git) {
  if (!sha(source)) fail('invalid local Source identity');
  const row = git(['ls-tree', source, '--', HOSTED_ARM_MARKER_PATH]);
  if (row === '') return false;
  const match = /^([0-9]+) (\w+) ([a-f0-9]{40})\t\.github\/conduit-hosted-arm-proof$/.exec(row);
  if (!match) fail('ambiguous local activation marker');
  return marker({ mode: match[1], type: match[2], sha: match[3] });
}
