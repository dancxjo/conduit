import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { acquisitionIdentity } from '../../tools/ci/pipeline/acquisition/metrics.mjs';

test('acquisition cache separates source-independent tools by platform, runner image and exact specification', () => {
  const root = mkdtempSync(path.join(tmpdir(), 'conduit-acquisition-key-'));
  try {
    mkdirSync(path.join(root, 'tools/ci/pipeline/acquisition'), { recursive: true });
    const file = path.join(root, 'tools/ci/pipeline/acquisition/tools.mjs');
    writeFileSync(file, 'pinned tool v1');
    const options = { root, home: '/test/home', platform: 'linux', arch: 'x64', env: { ImageOS: 'ubuntu24', ImageVersion: '20261001', RUSTUP_TOOLCHAIN: '1.98.1' } };
    const first = acquisitionIdentity('browser', options);
    assert.equal(first.key, acquisitionIdentity('browser', options).key);
    assert.notEqual(first.key, acquisitionIdentity('browser', { ...options, arch: 'arm64' }).key);
    assert.notEqual(first.key, acquisitionIdentity('browser', { ...options, env: { ...options.env, ImageVersion: '20261002' } }).key);
    assert.notEqual(first.key, acquisitionIdentity('browser', { ...options, env: { ...options.env, RUSTUP_TOOLCHAIN: '1.99.0' } }).key);
    writeFileSync(file, 'pinned tool v2');
    assert.notEqual(first.key, acquisitionIdentity('browser', options).key);
  } finally { rmSync(root, { recursive: true }); }
});

test('curated caches exclude product evidence, installed system packages and arbitrary toolchains', () => {
  const options = { root: '/test/repository', home: '/test/home', env: {}, platform: 'linux', arch: 'x64' };
  for (const target of ['preflight', 'unit', 'conduitos-ia32', 'browser', 'avr', 'esp32-c3', 'esp32-s3', 'rp2040']) {
    const { paths } = acquisitionIdentity(target, options);
    assert.ok(paths.every(value => !value.includes('target/pipeline') && !value.includes('/usr') && !value.includes('/var/lib/dpkg')));
    assert.ok(!paths.includes('/test/home/.rustup/toolchains'));
  }
  assert.ok(acquisitionIdentity('browser', options).paths.includes('/test/home/.cache/ms-playwright'));
  assert.ok(!acquisitionIdentity('rp2040', options).paths.includes('/test/home/.cache/ms-playwright'));
  for (const target of ['unit', 'browser', 'hosted-linux', 'conduitos-x86_64',
    'conduitos-aarch64', 'conduitos-ia32', 'conduitos-riscv64',
    'conduitos-loongarch64', 'avr', 'esp32-c3', 'esp32-s3', 'esp32-wroom',
    'raspberry-pi', 'orange-pi', 'rp2040']) {
    assert.equal(acquisitionIdentity(target, options).cacheable, true, target);
  }
  for (const target of ['preflight', 'hosted-windows', 'hosted-macos']) {
    assert.equal(acquisitionIdentity(target, options).cacheable, false, target);
  }
  assert.throws(() => acquisitionIdentity('../../escape', options));
});

test('RISC-V64 caches only verified emulator outputs and its receipt', () => {
  const { paths } = acquisitionIdentity('conduitos-riscv64', { root: '/test/repo', home: '/test/home' });
  const tools = paths.filter(value => value.includes('riscv64-domain-qemu'));
  assert.equal(tools.length, 3);
  assert.ok(tools.some(value => value.endsWith('/receipt.json')));
  assert.ok(tools.every(value => !value.includes('attempt-') && !value.endsWith('/build')));
});


test('IA-32 cache retains verified firmware files without run variables or lock/staging state', () => {
  const { paths } = acquisitionIdentity('conduitos-ia32', { root: '/test/repo', home: '/test/home' });
  const tools = paths.filter(value => value.includes('ovmf-ia32'));
  assert.deepEqual(tools.map(value => path.basename(value)).sort(), ['OVMF32_CODE_4M.fd', 'OVMF32_VARS_4M.fd', 'copyright', 'manifest.json']);
});

test('target acquisition key uses the exact Node dispatcher with a cold Cargo home and failing Cargo', () => {
  const root = fileURLToPath(new URL('../../', import.meta.url));
  const workflow = readFileSync(path.join(root, '.github/workflows/ci.yml'), 'utf8');
  const command = workflow.match(/- name: Resolve acquisition cache\n[\s\S]*?^        run: (.+)$/m)?.[1];
  assert.equal(command, 'node tools/ci/pipeline/cli.mjs acquisition-key "$TARGET"');
  const temp = mkdtempSync(path.join(tmpdir(), 'conduit-acquisition-cold-'));
  try {
    const cargoHome = path.join(temp, 'cargo-home');
    const bin = path.join(temp, 'bin');
    const marker = path.join(temp, 'cargo-invoked');
    const output = path.join(temp, 'github-output');
    mkdirSync(cargoHome);
    mkdirSync(bin);
    writeFileSync(path.join(bin, 'cargo'), '#!/bin/sh\nprintf invoked > "$CARGO_MARKER"\nexit 97\n', { mode: 0o755 });
    const env = { ...process.env, PATH: [bin, path.dirname(process.execPath), process.env.PATH].join(path.delimiter),
      CARGO_HOME: cargoHome, CARGO_NET_OFFLINE: 'true', CARGO_MARKER: marker, GITHUB_OUTPUT: output,
      TARGET: 'conduitos-riscv64' };
    const expected = acquisitionIdentity(env.TARGET, { root, env });
    const result = spawnSync('bash', ['-c', command], { cwd: root, env, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout, JSON.stringify(expected) + '\n');
    assert.equal(readFileSync(output, 'utf8'), `key=${expected.key}\ncacheable=${expected.cacheable}\npaths<<CONDUIT_ACQUISITION_PATHS\n${expected.paths.join('\n')}\nCONDUIT_ACQUISITION_PATHS\n`);
    assert.ok(!existsSync(marker), 'acquisition-key must not launch Cargo');
    const invalid = spawnSync('bash', ['-c', command], { cwd: root, env: { ...env, TARGET: 'not-a-target' }, encoding: 'utf8' });
    assert.notEqual(invalid.status, 0);
    assert.match(invalid.stderr, /unknown target: not-a-target/);
    assert.ok(!existsSync(marker));
  } finally { rmSync(temp, { recursive: true, force: true }); }
});
