import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { validateNativeTextEditReceipt } from '../conduitos-text-edit-receipt.mjs';
import { command, copyFile, digest, toolchain, xtask } from './targets/common.mjs';
import { setup } from './targets/setup.mjs';
import { browser } from './targets/browser.mjs';
import { embedded } from './targets/embedded.mjs';
import { stageCheckedSourceEvidence } from './targets/native-source-evidence.mjs';
import { requireHostedHelloOutput } from './targets/hosted-hello.mjs';

const lane = (id, family, runner, proofClass) => Object.freeze({ id, family, runner, proofClass });
export const TARGETS = Object.freeze([
  lane('browser', 'browser', 'ubuntu-24.04', 'browser'),
  lane('hosted-linux', 'hosted', 'ubuntu-24.04', 'executable'),
  lane('hosted-windows', 'hosted', 'windows-2025', 'executable'),
  lane('hosted-macos', 'hosted', 'macos-15', 'executable'),
  ...['x86_64', 'aarch64', 'ia32', 'riscv64', 'loongarch64'].map(arch =>
    lane(`conduitos-${arch}`, 'conduitos', arch === 'loongarch64' ? 'ubuntu-26.04' : 'ubuntu-24.04', 'emulator')),
  ...['c3', 's3', 'wroom'].map(chip => lane(`esp32-${chip}`, 'esp32', 'ubuntu-24.04', 'build')),
  ...['avr', 'raspberry-pi', 'orange-pi', 'rp2040'].map(id => lane(id, id, 'ubuntu-24.04', 'build')),
]);

function target(id) {
  const selected = TARGETS.find(item => item.id === id);
  if (!selected) throw new Error(`Unknown target: ${id}`);
  return selected;
}
export function setupTarget(id) { setup(target(id)); }

/** Return only after the retained product passes its declared proof class. */
export async function runTarget(id, directory, sourceCommit) {
  const selected = target(id);
  directory = path.resolve(directory);
  mkdirSync(directory, { recursive: true });
  if (readdirSync(directory).length) throw new Error(`Target output must be empty: ${directory}`);
  if (selected.family === 'browser') await browser(directory);
  else if (selected.family === 'hosted') await hosted(id, directory, sourceCommit);
  else if (selected.family === 'conduitos') conduitos(id, directory);
  else embedded(id, directory);
}

async function hosted(id, directory, sourceCommit) {
  const platform = id.slice('hosted-'.length);
  const expected = { linux: 'linux', windows: 'win32', macos: 'darwin' }[platform];
  if (process.platform !== expected) throw new Error(`${id} requires its native runner`);
  if (platform === 'linux') {
    const { loadHostedProductCacheConfig } = await import('./hosted-cache-command.mjs');
    const { cachedHostedLinux } = await import('./targets/hosted-cached.mjs');
    const configuration = await loadHostedProductCacheConfig(process.env.CONDUIT_HOSTED_CACHE_CONFIG);
    await cachedHostedLinux({ ...configuration, directory });
    const executable = path.join(directory, 'conduit');
    const installer = path.join(directory, 'install-bundle');
    const before = digest(executable);
    xtask('make', 'host', 'seal-linux-installer', executable, '--output', installer,
      '--source-identity', configuration.snapshot.sourceCommit);
    const installExecutable = path.join(installer, 'conduit-linux-x86_64');
    const state = path.join(configuration.taskRoot, 'installer-proof-state');
    command('sh', [path.join(installer, 'install-linux-x86_64.sh'), '--state-dir', state, '--no-start'],
      { cwd: configuration.taskRoot });
    const installation = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'));
    if (installation.schema !== 'conduit.install/durable-host@1' ||
        installation.release_source_identity !== configuration.snapshot.sourceCommit ||
        !installation.host_id || existsSync(path.join(state, 'runtime.json')) ||
        digest(executable) !== before || digest(installExecutable) !== before ||
        digest(installation.product_executable) !== before) {
      throw new Error('Installer must install the exact retained Linux executable without starting a Host');
    }
    const ambientProfiles = [
      ['linux-ambient-clock', 'std/resident-ambient-clock-face@1'],
      ['linux-ambient-wallpaper', 'std/resident-ambient-wallpaper-face@1'],
      ['linux-ambient', 'std/resident-ambient-home@1'],
    ];
    for (const [profile, ambientBack] of ambientProfiles) {
      command(installation.product_executable, ['host', 'service', 'configure',
        path.join(installer, `${profile}.host.conduit`), '--image',
        path.join(installer, `${profile}.image.json`), '--state-dir', state],
      { cwd: configuration.taskRoot });
      const selected = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'))
        .selected_host_configuration?.host_image;
      const implementations = selected?.payload?.implementations ?? [];
      if (selected?.manifest?.source_identity !== configuration.snapshot.sourceCommit ||
          !implementations.includes(ambientBack) ||
          !implementations.includes('std/patchbay-accept-interaction@1') ||
          existsSync(path.join(state, 'runtime.json'))) {
        throw new Error(`The retained installer must configure ${profile} and Patchbay before Boot`);
      }
    }
    return;
  }
  const name = platform === 'windows' ? 'conduit.exe' : 'conduit';
  const binary = path.join(directory, name);
  if (platform === 'macos') {
    if (process.arch !== 'arm64') throw new Error('The macOS installer requires an AArch64 runner');
    const installer = path.join(directory, 'install-bundle');
    xtask('make', 'host', 'release', '--platform', 'macos', '--output', installer,
      '--source-identity', sourceCommit);
    const installExecutable = path.join(installer, 'conduit-macos-aarch64');
    copyFile(installExecutable, binary);
    const state = path.join(path.dirname(directory), 'macos-installer-proof-state');
    command('sh', [path.join(installer, 'install-macos-aarch64.sh'), '--state-dir', state, '--no-start']);
    const installation = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'));
    if (installation.schema !== 'conduit.install/durable-host@1' || !installation.host_id ||
        installation.release_source_identity !== sourceCommit ||
        !existsSync(path.join(state, 'org.conduit.host.plist')) ||
        existsSync(path.join(state, 'runtime.json')) ||
        digest(installation.product_executable) !== digest(binary)) {
      throw new Error('Installer must install the retained macOS executable without starting a Host');
    }
    command(installation.product_executable, ['host', 'service', 'configure',
      path.join(installer, 'macos-ambient.host.conduit'), '--image',
      path.join(installer, 'macos-ambient.image.json'), '--state-dir', state]);
    const selected = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'))
      .selected_host_configuration?.host_image;
    const implementations = selected?.payload?.implementations ?? [];
    if (selected?.manifest?.source_identity !== sourceCommit ||
        !implementations.includes('std/resident-ambient-home@1') ||
        !implementations.includes('std/patchbay-accept-interaction@1') ||
        existsSync(path.join(state, 'runtime.json'))) {
      throw new Error('The retained macOS installer must configure Ambient Home and Patchbay before Boot');
    }
  } else {
    if (process.arch !== 'x64') throw new Error('The Windows installer requires an x86-64 runner');
    const installer = path.join(directory, 'install-bundle');
    xtask('make', 'host', 'release', '--platform', 'windows', '--output', installer,
      '--source-identity', sourceCommit);
    const installExecutable = path.join(installer, 'conduit-windows-x86_64.exe');
    copyFile(installExecutable, binary);
    const localAppData = process.env.LOCALAPPDATA;
    if (!localAppData) throw new Error('The Windows installer requires LocalAppData');
    const stateParent = mkdtempSync(path.join(localAppData, 'conduit-ci-'));
    const state = path.join(stateParent, 'state');
    command(installExecutable, ['host', 'service', 'install',
      path.join(installer, 'hosted-windows-x86_64.json'), '--state-dir', state, '--no-start']);
    const installation = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'));
    if (installation.schema !== 'conduit.install/durable-host@1' || !installation.host_id ||
        installation.release_source_identity !== sourceCommit ||
        existsSync(path.join(state, 'runtime.json')) ||
        digest(installation.product_executable) !== digest(binary)) {
      throw new Error('Installer must install the retained Windows executable without starting a Host');
    }
    command(installation.product_executable, ['host', 'service', 'configure',
      path.join(installer, 'windows-ambient.host.conduit'), '--image',
      path.join(installer, 'windows-ambient.image.json'), '--state-dir', state]);
    const selected = JSON.parse(readFileSync(path.join(state, 'installation.json'), 'utf8'))
      .selected_host_configuration?.host_image;
    const implementations = selected?.payload?.implementations ?? [];
    if (selected?.manifest?.source_identity !== sourceCommit ||
        !implementations.includes('std/resident-ambient-home@1') ||
        !implementations.includes('std/patchbay-accept-interaction@1') ||
        existsSync(path.join(state, 'runtime.json'))) {
      throw new Error('The retained Windows installer must configure Ambient Home and Patchbay before Boot');
    }
  }
  const before = digest(binary);
  const report = path.join(directory, 'hello-report.json');
  const result = command(binary, ['run', 'plots/hello/main.conduit', '--await-terminal', '--report', report,
    '--artifacts', path.join(directory, 'hello-artifacts')], { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', timeout: 60_000 });
  const output = result.stdout;
  process.stdout.write(output);
  requireHostedHelloOutput(output);
  const snapshot = JSON.parse(readFileSync(report, 'utf8'));
  if (snapshot.schema !== 'conduit.observatory.snapshot/v2' || snapshot.hosts.length !== 1 || snapshot.plans.length !== 1) {
    throw new Error('Retained executable produced an invalid runtime report');
  }
  if (digest(binary) !== before) throw new Error('Executable changed during proof');
  writeFileSync(path.join(directory, 'hello-stdout.txt'), output);
}

function conduitos(id, directory) {
  const arch = id.slice('conduitos-'.length);
  const profile = arch === 'x86_64' ? 'conduitos-native' : `conduitos-${arch}-${arch === 'ia32' ? 'pc' : 'virt'}`;
  const build = ['make', 'host', 'build', `targets/conduitos/profiles/${profile}.host.conduit`, '--output', directory];
  if (arch === 'x86_64') {
    command('cargo', [`+${toolchain()}`, 'xtask', ...build, '--locked'], { timeout: 60 * 60_000 });
  } else {
    xtask(...build);
  }
  xtask('make', 'host', 'verify', directory, '--boot');
  if (arch === 'x86_64') xtask('make', 'host', 'verify', directory, '--journey');
  xtask('make', 'host', 'verify', directory);
  const evidence = path.join(process.env.CONDUIT_CONDUITOS_TARGET_ROOT || 'target/conduitos', arch);
  mkdirSync(path.join(directory, 'evidence'));
  for (const name of readdirSync(evidence)) {
    if ((name.includes('-product-') && /\.(json|log|bin)$/.test(name)) || name === 'profile-built-boot.log') {
      copyFile(path.join(evidence, name), path.join(directory, 'evidence', name));
    }
  }
  if (!readdirSync(path.join(directory, 'evidence')).some(name => name.endsWith('-product-proof.json'))) {
    throw new Error(`${id} omitted its exact product boot proof`);
  }
  if (arch === 'x86_64') {
    const journey = JSON.parse(readFileSync(path.join(evidence, 'journey-proof.json'), 'utf8'));
    const paired = JSON.parse(readFileSync(path.join(evidence, 'native-shell-paired-linear.json'), 'utf8'));
    if (journey.schema !== 'conduit.conduitos/face-journey-proof@1'
      || journey.paired_reconstruction !== 'native-shell-paired-linear.json'
      || paired.schema !== 'conduit.native-shell/paired-linear@1'
      || paired.proof_class !== 'freestanding-emulator' || paired.source_commit !== journey.source_commit
      || paired.image_sha256 !== journey.image_sha256 || paired.body_id !== journey.body_id
      || paired.birth_count !== 1 || !(paired.accepted_action_count > 0) || !(paired.refused_action_count > 0)
      || paired.fresh_action_after_refusal !== true) {
      throw new Error('ConduitOS paired Face evidence differs from its verified product journey');
    }
    validateNativeTextEditReceipt(journey,
      JSON.parse(readFileSync(path.join(evidence, 'memory-lantern-native-edit.json'), 'utf8')),
      readFileSync(path.join(evidence, 'journey-serial.log')));
    stageCheckedSourceEvidence(journey, evidence, path.join(directory, 'evidence'));
    // These files enter the product directory before the caller seals its receipt.
    for (const name of ['journey-proof.json', 'native-shell-paired-linear.json', 'journey-serial.log', 'journey-qmp.log', 'memory-lantern-native-edit.json']) {
      copyFile(path.join(evidence, name), path.join(directory, 'evidence', name));
    }
    cpSync(path.join(evidence, 'journey-frames'), path.join(directory, 'evidence/journey-frames'),
      { recursive: true, errorOnExist: true, force: false });
  }
}
