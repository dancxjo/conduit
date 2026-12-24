import test from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { HOSTED_X86_PRODUCT_COMMAND, verifyHostedProductCommand, verifyHostedSelectedRecipe } from '../../tools/ci/compiler-cache/hosted-recipe.mjs';
import { HOSTED_CARGO_SANDBOX_SCRIPT, HOSTED_RUSTC_WRAPPER, HOSTED_METADATA_SCRIPT, hostedCachePolicy, runHostedCargoCache } from '../../tools/ci/compiler-cache/cargo-sandbox.mjs';
import { snapshotInventory } from '../../tools/ci/compiler-cache/cargo-snapshot.mjs';

function graph() {
  const root = 'path+file:///source/products/conduit#0.1.0';
  const dependency = 'registry+https://github.com/rust-lang/crates.io-index#example@1.0.0';
  const pkg = (id, name, version, directory, source) => ({ id, name, version, source, edition: '2021',
    rust_version: '1.80', links: null, manifest_path: `${directory}/Cargo.toml`, features: { default: [] },
    targets: [{ name, kind: ['lib'], crate_types: ['lib'], src_path: `${directory}/src/lib.rs`, test: true }] });
  return { version: 1, packages: [pkg(root, 'conduit', '0.1.0', '/source/products/conduit', null),
    pkg(dependency, 'example', '1.0.0', '/vendor/example-1.0.0', 'registry+https://github.com/rust-lang/crates.io-index')],
    resolve: { nodes: [{ id: root, features: [], deps: [{ name: 'example', pkg: dependency, dep_kinds: [{ kind: null, target: null }] }] },
      { id: dependency, features: ['default'], deps: [] }] } };
}
test('selected recipe accepts identical closure with reordered package inventory', () => {
  const expected = graph(), actual = structuredClone(expected); actual.packages.reverse();
  assert.equal(verifyHostedSelectedRecipe(expected, actual).packages, 2);
});
for (const [name, mutate] of [
  ['resolved feature', g => g.resolve.nodes[1].features.push('changed')],
  ['declared feature', g => g.packages[1].features.default.push('changed')],
  ['target source', g => { g.packages[1].targets[0].src_path = '/vendor/example-1.0.0/src/other.rs'; }],
  ['source identity', g => { g.packages[1].source = 'registry+https://other.invalid'; }],
  ['dependency kind', g => { g.resolve.nodes[0].deps[0].dep_kinds[0].kind = 'build'; }],
  ['missing edge', g => { g.resolve.nodes[0].deps = []; }],
  ['missing resolved package', g => { g.resolve.nodes.pop(); }],
  ['duplicate package identity', g => { g.packages.push(g.packages[0]); }],
]) test(`selected recipe refuses changed ${name}`, () => {
  const expected = graph(), actual = structuredClone(expected); mutate(actual);
  assert.throws(() => verifyHostedSelectedRecipe(expected, actual));
});

test('explicit hosted x86 profile reaches sealed Cargo and rotates exact recipe identity', async t => {
  const profile = 'profile.release.lto="thin"';
  const command = ['build', '--locked', '--release', '--config', profile, '-p', 'conduit', '--bin', 'conduit'];
  assert.deepEqual(HOSTED_X86_PRODUCT_COMMAND, command);
  const product = { name: 'conduit', command };
  verifyHostedProductCommand(product);
  const actual = HOSTED_CARGO_SANDBOX_SCRIPT.split('\n').find(line => line.startsWith('/toolchain/bin/cargo build '));
  assert.equal(actual, `/toolchain/bin/cargo build --locked --frozen --offline --config /closure/cargo-config.toml --manifest-path /source/Cargo.toml --target-dir /task/target --release --config '${profile}' -p conduit --bin conduit -j 2`);
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'hosted-profile-identity-'));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const snapshotRoot = path.join(root, 'snapshot'); await fs.mkdir(snapshotRoot);
  await fs.writeFile(path.join(snapshotRoot, 'input'), 'immutable fixture');
  const { sha256 } = await snapshotInventory(snapshotRoot);
  const snapshot = { schema: 'hosted-linux-cargo-snapshot-v1', root: snapshotRoot, sha256, package: product };
  const exact = await hostedCachePolicy(snapshot, { maxCacheBytes: 1024 });
  const sha = bytes => createHash('sha256').update(bytes).digest('hex');
  assert.equal(exact.policy.runnerSha256, sha(HOSTED_CARGO_SANDBOX_SCRIPT + HOSTED_RUSTC_WRAPPER + HOSTED_METADATA_SCRIPT));
  const oldScript = HOSTED_CARGO_SANDBOX_SCRIPT.replace(` --config '${profile}'`, '');
  const oldRunner = sha(oldScript + HOSTED_RUSTC_WRAPPER + HOSTED_METADATA_SCRIPT);
  assert.notEqual(oldRunner, exact.policy.runnerSha256);
  assert.notEqual(sha(JSON.stringify({ ...exact.policy, runnerSha256: oldRunner })), exact.namespace);
  for (const oldCommand of [command.filter((_, i) => i !== 3 && i !== 4), command.map(a => a === profile ? 'profile.release.lto=false' : a)]) {
    const stale = { ...snapshot, package: { name: 'conduit', command: oldCommand } };
    await assert.rejects(hostedCachePolicy(stale), { code: 'hosted-product-command-mismatch' });
    await assert.rejects(runHostedCargoCache({ snapshot: stale, cacheRoot: path.join(root, 'cache'), taskRoot: path.join(root, 'task') }), { code: 'hosted-product-command-mismatch' });
    assert.deepEqual(await fs.readdir(root), ['snapshot']);
  }
});
