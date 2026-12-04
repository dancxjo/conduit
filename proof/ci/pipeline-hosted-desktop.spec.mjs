import assert from 'node:assert/strict';
import { test } from 'node:test';
import { hostedDesktopRisk, runAdmission } from '../../tools/ci/pipeline/admission.mjs';
const metadata = { workspace_members: ['product'], packages: [
  { id: 'product', name: 'conduit', manifest_path: '/repo/products/conduit/Cargo.toml' },
] };
const checked = calls => calls.some(([program, args]) => program === 'cargo'
  && args[0] === 'check' && args.includes('native-display') && args.includes('--all-targets'));
test('changed hosted interfaces compile the actual optional desktop consumer', () => {
  for (const name of [
    'targets/std/display/src/input.rs',
    'targets/std/src/selected_native_mask/session.rs',
    'targets/std/src/secure_websocket/native_client.rs',
    'products/conduit/src/durable_host/native_desktop/input.rs',
    'products/conduit/src/durable_body_join_route/current_member.rs',
    'targets/std/src/kernel_preparation/image_memory.rs',
    'targets/std/src/image_initialization/tests/startup/native_bridge.rs',
    'targets/conduitos/src/product_bases.rs',
    'targets/conduitos/mask-offer/src/selected_host.rs',
    'products/conduit/src/cli.rs',
    'products/conduit/src/durable_host_presentation/native_route.rs',
    'products/conduit/src/body_owner/native_mask_route/profile.rs',
    'semantics/face/src/mask_show.rs',
    'architecture/plan-lowering/src/lowering/owned_layout.rs',
  ]) {
    assert.equal(hostedDesktopRisk([name]), true, name);
    const calls = [];
    runAdmission([name], metadata, '/repo', (...call) => calls.push(call));
    assert.equal(checked(calls), process.platform === 'linux', name);
  }
});
test('parallel broad proof retains optional consumer check while documentation does not add it', () => {
  const calls = [];
  runAdmission(['Cargo.toml'], metadata, '/repo', (...call) => calls.push(call), { workspaceChecked: true });
  assert.equal(checked(calls), process.platform === 'linux');
  const docs = [];
  runAdmission(['docs/contributing/hosted-native-desktop.md'], metadata, '/repo', (...call) => docs.push(call));
  assert.equal(checked(docs), false);
  assert.equal(hostedDesktopRisk(['products/conduit/tests/installed_screen_free_birth.rs']), false);
});
