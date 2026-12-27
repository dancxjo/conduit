/** Signed-repository acquisition with a content-verified, baseline-specific deb cache. */
import { assertAptResolution } from './apt-resolution.mjs';
import { aptScope } from './apt-scope.mjs';
import { retainNativeArmIndices } from './native-arm-indices.mjs';
import { emitAptFailureDiagnostics, privilegedCommand } from './apt-failure-diagnostics.mjs';
import { recoverUbuntuDns, ubuntuDnsFailure } from './ubuntu-dns.mjs';
import { recordOperation, recordTool } from './metrics.mjs';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync, lstatSync, mkdtempSync, chmodSync } from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';

const hash = value => createHash('sha256').update(value).digest('hex');
const mirrorIndexSizeMismatch = /^E: Failed to fetch https:\/\/(?:archive|security)\.ubuntu\.com\/ubuntu\/dists\/\S+\s+File has unexpected size \(\d+ != \d+\)\. Mirror sync in progress\?/m;
const mirrorIndexTransportFailure = /^E: Failed to fetch https:\/\/(?:archive|security)\.ubuntu\.com\/ubuntu\/dists\/\S+\s+(?:Connection failed|Could not wait for server fd - select \(11: Resource temporarily unavailable\))\s+\[IP: [^\]\r\n]+\]\s*$/m;
const primaryReleaseRouteFailure = /^Err:\d+ https:\/\/archive\.ubuntu\.com\/ubuntu noble(?:-updates)? (?:InRelease|Release)\r?\n[ \t]+Cannot initiate the connection to archive\.ubuntu\.com:443 \([0-9a-f]*:[0-9a-f:]+\)\. - connect \(101: Network is unreachable\)/m;
const mirrorPackageTransportFailure = /^E: Failed to fetch https:\/\/(?:archive|security)\.ubuntu\.com\/ubuntu\/pool\/\S+\.deb\s+(?:Connection failed|Could not wait for server fd - select \(11: Resource temporarily unavailable\))\s+\[IP: [^\]\r\n]+\]\s*$/m;
const mirrorPackageMissing = /^E: Failed to fetch https:\/\/(?:archive|security)\.ubuntu\.com\/ubuntu\/pool\/\S+\.deb\s+404\s+Not Found/m;
function execute(program, args, { input } = {}) {
  const result = spawnSync(program, args, { encoding: 'utf8', input, env: { ...process.env, LC_ALL: 'C' }, timeout: 20 * 60_000, maxBuffer: 32 * 1024 * 1024 });
  if (result.error || result.status !== 0) throw new Error(`${program} ${args.join(' ')} failed: ${result.error?.message ?? `${result.stdout}\n${result.stderr}`}`);
  return result.stdout;
}
function installed(run) {
  const output = run('dpkg-query', ['-W', '-f=${Package}\t${Version}\t${Architecture}\t${db:Status-Status}\n']);
  return new Map(output.trim().split('\n').filter(Boolean).map(line => line.split('\t'))
    .filter(row => row[3] === 'installed').map(([name, version, architecture]) => [`${name}:${architecture}`, version]));
}
function packageVersion(packages, name, nativeArchitecture) {
  const [base, requestedArchitecture = nativeArchitecture] = name.split(':');
  return packages.get(`${base}:${requestedArchitecture}`) ?? packages.get(`${base}:all`);
}
function assertFile(file) {
  if (!lstatSync(file).isFile()) throw new Error(`APT cache entry is not a regular file: ${file}`);
}
export function acquireApt(requested, options = {}) {
  const started = Date.now();
  const run = options.run ?? execute;
  const root = options.root ?? '/';
  const privileged = options.privileged ?? ((program, args, config) => {
    const command = privilegedCommand(program, args);
    return run(command.program, command.args, config);
  });
  const packages = [...new Set(requested)].sort();
  if (!packages.length || packages.some(name => !/^[a-z0-9][a-z0-9+.-]*(?::[a-z0-9-]+)?$/.test(name))) throw new Error('Invalid APT package list');
  const arch = run('dpkg', ['--print-architecture']).trim();
  if (!/^[a-z0-9-]+$/.test(arch)) throw new Error('Invalid native APT architecture');
  const scope = aptScope(root, arch);
  const nativeDestination = options.nativeArmIndexDestination;
  if (nativeDestination !== undefined && (arch !== 'arm64' || scope.suite !== 'noble')) throw new Error('Native ARM signed index retention requires Noble arm64');
  const before = installed(run);
  const report = { schema: 'conduit.ci/apt-acquisition@1', requested: packages, repositoryScope: scope, cache: 'installed', downloadedPackages: 0, downloadedBytes: 0, installedVersions: {}, durationMs: 0 };
  const finish = () => {
    const after = installed(run);
    for (const name of packages) {
      const version = packageVersion(after, name, arch);
      if (!version) throw new Error(`APT package remains unavailable: ${name}`);
      report.installedVersions[name] = version;
    }
    report.durationMs = Date.now() - started;
    recordOperation({ kind: 'apt', program: 'apt-get', args: packages, durationMs: report.durationMs, outcome: 'success', cacheHit: report.cache !== 'miss', downloadedBytes: report.downloadedBytes });
    (options.recordTool ?? recordTool)('apt-packages', { repositoryScope: { ...scope, source: report.effectiveSource ?? scope.source }, versions: report.installedVersions, resolutionKey: report.resolutionKey ?? null, resolvedPackages: report.resolvedPackages ?? [] });
    (options.report ?? (value => console.log(JSON.stringify(value))))(report);
    return report;
  };
  const missing = packages.filter(name => !packageVersion(before, name, arch));
  if (!missing.length && nativeDestination === undefined) return finish();
  const baseline = {
    architecture: arch,
    os: scope.os,
    image: options.imageVersion ?? process.env.ImageVersion ?? '',
    installed: [...before].sort(([a], [b]) => a.localeCompare(b)),
    scope,
    requested: packages,
  };
  const key = hash(JSON.stringify(baseline));
  report.resolutionKey = key;
  const directory = path.join(options.cacheRoot ?? path.join(homedir(), '.cache/conduit-ci/apt'), key);
  const archives = path.join(directory, 'archives');
  const manifestPath = path.join(directory, 'manifest.json');
  mkdirSync(archives, { recursive: true });
  for (const folder of [directory, archives]) if (!lstatSync(folder).isDirectory() || lstatSync(folder).isSymbolicLink()) throw new Error(`APT cache directory is unsafe: ${folder}`);
  for (const name of ['partial', 'lock']) {
    const entry = path.join(archives, name);
    if (existsSync(entry) && lstatSync(entry).isSymbolicLink()) throw new Error(`APT cache working entry is unsafe: ${entry}`);
  }
  // Each attempt authenticates fresh indices; neither host sources nor host
  // lists can contribute a candidate or authenticate a cached package.
  const attempt = mkdtempSync(path.join(directory, 'scope-'));
  let dns;
  try {
    chmodSync(attempt, 0o755);
    const sourceFile = path.join(attempt, 'ubuntu.sources');
    let lists = path.join(attempt, 'lists');
    writeFileSync(sourceFile, scope.source);
    mkdirSync(lists);
    const scopeOptions = () => ['-o', `Dir::Etc::sourcelist=${sourceFile}`, '-o', 'Dir::Etc::sourceparts=-', '-o', 'Dir::Cache::pkgcache=', '-o', 'Dir::Cache::srcpkgcache=', '-o', `Dir::State::lists=${lists}`];
    const aptOptions = () => [...scopeOptions(), ...(nativeDestination === undefined ? [] : ['-o', 'Acquire::Check-Valid-Until=true', '-o', 'Acquire::Check-Date=true']), '-o', 'APT::Get::Allow-Downgrades=true', '-o', 'APT::Keep-Downloaded-Packages=true', '-o', 'Binary::apt-get::APT::Keep-Downloaded-Packages=true', '-o', 'APT::Update::Error-Mode=any', '-o', 'Acquire::Retries=1', '-o', 'Acquire::http::Timeout=30', '-o', 'Acquire::https::Timeout=30', '-o', 'APT::Get::AllowUnauthenticated=false', '-o', 'Acquire::AllowWeakRepositories=false', '-o', 'Acquire::AllowInsecureRepositories=false', '-o', 'Acquire::AllowDowngradeToInsecureRepositories=false', '-o', `Dir::Cache::archives=${archives}`];
    const validateResolution = identities => {
      const simulation = run('apt-get', [...aptOptions(), 'install', '--simulate', '--no-install-recommends', ...identities]);
      assertAptResolution(simulation, before, arch,
        (next, previous) => run('dpkg', ['--compare-versions', next, 'ge', previous]));
    };
    const refreshIndexes = (source = scope.source) => {
      writeFileSync(sourceFile, source);
      report.effectiveSource = source;
      lists = path.join(attempt, 'retry-lists');
      mkdirSync(lists);
      privileged('apt-get', [...aptOptions(), '-o', 'Acquire::https::No-Cache=true', 'update']);
      report.mirrorIndexRefreshed = true;
    };
    try {
      privileged('apt-get', [...aptOptions(), 'update']);
    } catch (error) {
      try { (options.failureDiagnostics ?? emitAptFailureDiagnostics)(); } catch {}
      const message = error?.message ?? String(error);
      if (ubuntuDnsFailure(error)) {
        dns = (options.recoverDns ?? recoverUbuntuDns)();
        if (!dns) throw error;
        report.dnsRecovery = dns.identity;
        privileged('apt-get', [...aptOptions(), 'update']);
      } else if (mirrorIndexTransportFailure.test(message) ||
          (scope.transportFallbackSource && primaryReleaseRouteFailure.test(message))) {
        refreshIndexes(scope.transportFallbackSource ?? scope.source);
      } else if (mirrorIndexSizeMismatch.test(message)) {
        // Discard the failed index set and request fresh authenticated metadata.
        refreshIndexes();
      } else {
        throw error;
      }
    }
    const retainIndices = () => {
      if (nativeDestination === undefined) return;
      const receipt = retainNativeArmIndices(lists, nativeDestination, {
        keyring: path.join(root, 'usr/share/keyrings/ubuntu-archive-keyring.gpg'),
        ...(options.verifyNativeArmSignature ? { verify: options.verifyNativeArmSignature } : {}),
      });
      if (receipt.keyringSha256 !== scope.signingKeySha256 || (report.effectiveSource && report.effectiveSource !== scope.source)) throw new Error('Native ARM signed index source or keyring differs');
      report.nativeArmIndices = receipt;
      (options.recordTool ?? recordTool)('native-arm-noble-indices', receipt);
    };
    if (!missing.length) { retainIndices(); return finish(); }
    let manifest;
    if (existsSync(manifestPath)) {
      assertFile(manifestPath);
      manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
      if (manifest.schema !== report.schema || manifest.key !== key || JSON.stringify(manifest.baseline) !== JSON.stringify(baseline) || !Array.isArray(manifest.debs) || !manifest.debs.length) throw new Error('APT cache manifest mismatch');
      report.cache = 'hit';
    } else {
      // An incomplete acquisition is not a valid warm cache. APT validates any
      // partial archive against its authenticated index before reusing it.
      const preexistingDebs = readdirSync(archives).filter(name => name.endsWith('.deb'));
      const download = () => {
        validateResolution(missing);
        privileged('apt-get', [...aptOptions(), 'install', '--download-only', '-y', '--no-install-recommends', ...missing]);
      };
      try {
        download();
      } catch (error) {
        const message = error?.message ?? String(error);
        if (dns || report.mirrorIndexRefreshed ||
            !(mirrorPackageMissing.test(message) || mirrorPackageTransportFailure.test(message))) throw error;
        refreshIndexes();
        download();
      }
      const debs = readdirSync(archives).filter(name => name.endsWith('.deb')).sort().map(file => {
        const full = path.join(archives, file);
        assertFile(full);
        const fields = run('dpkg-deb', ['-f', full, 'Package', 'Version', 'Architecture']).trim().split('\n').map(line => line.replace(/^[A-Za-z]+: /, ''));
        const [name, version, architecture] = fields;
        return { file, name, version, architecture, sha256: hash(readFileSync(full)), bytes: lstatSync(full).size };
      });
      if (!debs.length) throw new Error('APT acquisition produced no package closure');
      manifest = { schema: report.schema, key, baseline, debs };
      report.cache = 'miss';
      report.downloadedPackages = preexistingDebs.length ? null : debs.length;
      report.downloadedBytes = preexistingDebs.length ? null : debs.reduce((sum, deb) => sum + deb.bytes, 0);
    }
    const actualFiles = readdirSync(archives).filter(name => name.endsWith('.deb')).sort();
    if (JSON.stringify(actualFiles) !== JSON.stringify(manifest.debs.map(deb => deb.file).sort())) throw new Error('APT cache file set mismatch');
    const exact = [];
    for (const deb of manifest.debs) {
      if (!/^[a-z0-9][a-z0-9+.-]*$/.test(deb.name) || !/^[a-z0-9-]+$/.test(deb.architecture) || !/^[A-Za-z0-9.+:~_-]+$/.test(deb.version) || path.basename(deb.file) !== deb.file || !deb.file.endsWith('.deb')) throw new Error('APT cache package identity malformed');
      const file = path.join(archives, deb.file);
      assertFile(file);
      if (hash(readFileSync(file)) !== deb.sha256 || lstatSync(file).size !== deb.bytes) throw new Error(`APT cache digest mismatch: ${deb.file}`);
      const identity = `${deb.name}${deb.architecture === 'all' ? '' : `:${deb.architecture}`}=${deb.version}`;
      const metadata = run('apt-cache', [...scopeOptions(), 'show', '--all-versions', `${deb.name}:${deb.architecture === 'all' ? arch : deb.architecture}`]);
      if (!metadata.split('\n\n').some(stanza => stanza.split('\n').includes(`Package: ${deb.name}`) && stanza.split('\n').includes(`Version: ${deb.version}`) && stanza.split('\n').includes(`Architecture: ${deb.architecture}`) && stanza.split('\n').includes(`SHA256: ${deb.sha256}`))) throw new Error(`APT cached version is not authenticated by current repository: ${identity}`);
      exact.push(identity);
    }
    validateResolution([...missing, ...exact]);
    privileged('apt-get', [...aptOptions(), 'install', '--no-download', '-y', '--no-install-recommends', ...missing, ...exact]);
    const after = installed(run);
    for (const deb of manifest.debs) if (packageVersion(after, `${deb.name}:${deb.architecture}`, arch) !== deb.version) throw new Error(`APT installed version differs: ${deb.name}`);
    // APT owns its lock and _apt/0700 partial directory. Cache actions run as
    // the unprivileged runner and must be able to archive this acquisition tree.
    // These public package files contain no credentials; limit permission changes
    // to this baseline's checked archive directory, after apt has finished.
    privileged('chmod', ['-R', 'a+rX', archives]);
    report.resolvedPackages = manifest.debs.map(({ name, version, architecture, sha256, bytes }) => ({ name, version, architecture, sha256, bytes }));
    writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
    retainIndices();
    return finish();
  } finally {
    try { dns?.restore(); }
    finally { privileged('rm', ['-rf', '--', attempt]); }
  }
}
