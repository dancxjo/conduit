import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import test from 'node:test';

const ci = readFileSync('.github/workflows/ci.yml', 'utf8');
const candidate = readFileSync('.github/workflows/candidate.yml', 'utf8');
const integration = readFileSync('.github/workflows/integration.yml', 'utf8');
function job(source, name) {
  return source.split(`\n  ${name}:\n`)[1]?.split(/\n  [A-Za-z_][A-Za-z0-9_-]*:\n/)[0];
}

test('candidate proof fails fast while exhaustive Integration preserves complete aggregation', () => {
  for (const name of ['unit', 'target-other']) {
    assert.match(job(ci, name), /needs: preflight\n/);

    assert.match(job(ci, name), /fail-fast: \$\{\{ !inputs\.exhaustive \}\}/);
  }
  assert.match(job(ci, 'unit'), /matrix: \$\{\{ fromJSON\(needs.preflight.outputs.unit-matrix\) \}\}/);
  assert.match(job(ci, 'complete'), /needs: \[preflight, unit, admission, target, target-other, hosted-linux-arm64\]/);
  assert.match(job(ci, 'target'), /needs: \[preflight, hosted-linux-arm64\]/);
  assert.match(job(ci, 'target-other'), /other-target-matrix/);
  assert.match(job(ci, 'target'), /name: target \/ hosted-linux/);
  assert.match(job(ci, 'hosted-linux-arm64'), /runs-on: ubuntu-24.04-arm/);
  assert.match(job(ci, 'complete'), /if: \$\{\{ always\(\) && !cancelled\(\) \}\}/);
});

test('code-changing PR events run exact proof without restarting on visibility changes', () => {
  const events = new Set(candidate.match(/types:\s*\[([^\]]+)\]/)[1].split(/\s*,\s*/));
  for (const event of ['opened', 'synchronize', 'reopened']) assert.ok(events.has(event));
  for (const event of ['ready_for_review', 'converted_to_draft']) assert.ok(!events.has(event));
  assert.match(job(candidate, 'proof'), /exhaustive: false/);
  assert.match(job(candidate, 'proof'), /sha: \$\{\{ github.sha \}\}/);
  assert.match(job(candidate, 'candidate'), /if: \$\{\{ always\(\) && !cancelled\(\) \}\}/);
  assert.match(job(candidate, 'candidate'), /needs: \[proof, cheap\]/);
  assert.match(job(candidate, 'candidate'), /test "\$RESULT" = success/);
  assert.match(job(ci, 'preflight'), /name: candidate\/quick/);
  assert.match(ci, /exhaustive:\n        type: boolean\n        default: true/);
  assert.match(integration, /base: all/);
  assert.doesNotMatch(integration, /exhaustive: false/);
  assert.match(integration, /cancel-in-progress: false/);
});

test('the actual AND gate rejects every failed, cancelled, or missing selected lane', () => {
  const script = job(ci, 'complete').split('        run: |\n')[1].replace(/^          /gm, '');
  const base = { PREFLIGHT: 'success', EXHAUSTIVE: 'true', DOCS_ONLY: 'false', UNIT: 'success', TARGET: 'success', ADMISSION: 'success', BROAD_ADMISSION: 'false', HOSTED_SELECTED: 'true', OTHER_SELECTED: 'true', ARM: 'success', OTHER: 'success' };
  function passes(overrides) {
    return spawnSync('bash', ['-e', '-c', script], { env: { ...process.env, ...base, ...overrides } }).status === 0;
  }
  assert.equal(passes({}), true);
  for (const lane of ['PREFLIGHT', 'UNIT', 'TARGET', 'ARM', 'OTHER']) {
    for (const result of ['failure', 'cancelled', 'skipped', '']) assert.equal(passes({ [lane]: result }), false, `${lane}=${result}`);
  }
  assert.equal(passes({ DOCS_ONLY: 'true', UNIT: 'skipped', TARGET: 'skipped', ARM: 'skipped', OTHER: 'skipped', HOSTED_SELECTED: 'false', OTHER_SELECTED: 'false' }), true);
  assert.equal(passes({ EXHAUSTIVE: 'false', UNIT: 'skipped', TARGET: 'skipped', ARM: 'skipped', OTHER: 'skipped', HOSTED_SELECTED: 'false', OTHER_SELECTED: 'false' }), true);
  assert.equal(passes({ EXHAUSTIVE: 'false', PREFLIGHT: 'failure' }), false);
  assert.equal(passes({ HOSTED_SELECTED: 'false', TARGET: 'skipped', ARM: 'skipped' }), true);
  assert.equal(passes({ HOSTED_SELECTED: 'false', TARGET: 'skipped', ARM: 'success' }), false);
  assert.equal(passes({ OTHER_SELECTED: 'false', OTHER: 'skipped' }), true);
  assert.equal(passes({ HOSTED_SELECTED: '' }), false);
  assert.equal(passes({ OTHER_SELECTED: '' }), false);
  assert.equal(passes({ EXHAUSTIVE: 'false', BROAD_ADMISSION: 'true' }), true);
  for (const result of ['failure', 'cancelled', 'skipped', '', 'pending']) {
    assert.equal(passes({ EXHAUSTIVE: 'false', BROAD_ADMISSION: 'true', UNIT: result }), false);
  }
  for (const route of ['', 'unknown']) {
    assert.equal(passes({ EXHAUSTIVE: 'false', BROAD_ADMISSION: route }), false);
  }
  for (const result of ['failure', 'cancelled', 'skipped', '']) {
    assert.equal(passes({ EXHAUSTIVE: 'false', ADMISSION: result }), false);
    assert.equal(passes({ EXHAUSTIVE: 'false', TARGET: result }), false);
  }
});


test('required candidate accepts healthy drafts and rejects unsuccessful proof', () => {
  const script = job(candidate, 'candidate').split('        run: |\n')[1].replace(/^          /gm, '');
  function passes(draft, result) {
    return spawnSync('bash', ['-e', '-c', script], {
      env: { ...process.env, DRAFT: draft, RESULT: result, CHEAP: 'skipped', TIER: '' },
    }).status === 0;
  }
  assert.equal(passes('false', 'success'), true);
  assert.equal(passes('true', 'success'), true);
  for (const result of ['failure', 'cancelled', 'skipped', '']) assert.equal(passes('true', result), false);
  for (const result of ['failure', 'cancelled', 'skipped', '']) assert.equal(passes('false', result), false);

});

test('PR scopes use the actual merge-preview parent, including admission', () => {
  assert.match(job(ci, 'preflight'), /proof_base=\$\(git rev-parse "\$SHA\^1"\)/);
  assert.match(job(ci, 'preflight'), /git merge-base --is-ancestor "\$BASE" "\$proof_base"/);
  assert.match(job(ci, 'preflight'), /BASE: \$\{\{ steps\.base\.outputs\.sha \}\}/);
  assert.match(job(ci, 'admission'), /BASE: \$\{\{ needs\.preflight\.outputs\.base \}\}/);
});

test('Integration earns its distinct protected context only with successful exhaustive proof', () => {
  const gate = job(integration, 'train-accepted');
  assert.match(gate, /if: \$\{\{ always\(\) \}\}/);
  assert.match(gate, /needs: \[train-source, adoption, proof\]/);
  const script = gate.split('        run: |\n')[1].split('\n      - ')[0].replace(/^          /gm, '');
  for (const guard of ['success', 'skipped', 'failure', 'cancelled', '']) {
    for (const result of ['success', 'failure', 'cancelled', 'skipped', '']) {
      const observed = spawnSync('bash', ['-e', '-c', script], {
        env: { ...process.env, GUARD: guard, RESULT: result, ADOPTION: 'skipped', ADOPTED: '' },
      }).status === 0;
      assert.equal(observed, ['success', 'skipped'].includes(guard) && result === 'success',
        `guard=${guard} proof=${result}`);
    }
  }
});

test('accepted train proof replaces dev rebuild only after successful adoption', () => {
  const gate = job(integration, 'train-accepted');
  const script = gate.split('        run: |\n')[1].split('\n      - ')[0].replace(/^          /gm, '');
  for (const adoption of ['success', 'failure', 'cancelled', 'skipped', '']) {
    for (const adopted of ['true', 'false', '', 'unknown']) {
      for (const result of ['success', 'failure', 'cancelled', 'skipped', '']) {
        const observed = spawnSync('bash', ['-e', '-c', script], {
          env: { ...process.env, GUARD: 'skipped', ADOPTION: adoption, ADOPTED: adopted, RESULT: result },
        }).status === 0;
        const reused = adoption === 'success' && adopted === 'true' && result === 'skipped';
        const rebuilt = result === 'success' && adopted !== 'true' &&
          (adoption === 'skipped' || (adoption === 'success' && adopted === 'false'));
        assert.equal(observed, reused || rebuilt, `${adoption}/${adopted}/${result}`);
      }
    }
  }
  assert.match(job(integration, 'proof'), /needs\.adoption\.outputs\.adopted == 'false'/);
  assert.match(job(integration, 'adoption'), /train-adoption "\$RUN_ID"/);
});


test('diagnostic runtime measurements run on demand without occupying every Candidate', () => {
  const measurements = readFileSync('.github/workflows/runtime-performance.yml', 'utf8');
  assert.equal(job(candidate, 'runtime-performance-report'), undefined);
  assert.match(measurements, /workflow_dispatch:/);
  assert.doesNotMatch(measurements, /pull_request:|push:/);
  const measurement = job(measurements, 'runtime-performance-report');
  assert.match(measurement, /ref: \$\{\{ github.sha \}\}/);
  assert.match(measurement, /cargo xtask prove runtime-performance/);
  assert.match(measurement, /if: \$\{\{ always\(\) \}\}/);
  assert.doesNotMatch(measurement, /continue-on-error: true/);
});
