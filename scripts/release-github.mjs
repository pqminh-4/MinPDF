/**
 * MinPDF — Signed Release Synchronizer & Trigger (`P0-07`)
 * Default workflow (authoritative CI OTA): syncs versions across all manifests & both Cargo.lock files,
 * commits, creates tag `vX.Y.Z`, and pushes tag so GitHub Actions (`release.yml`) exclusively builds,
 * signs (Ed25519), and publishes NSIS + MSI + Portable + `latest.json` with zero race conditions.
 *
 * Usage:
 *   pnpm run release:gh -- 3.3.1 --notes "..."        (sync + lockfiles + push tag -> GHA publishes release)
 *   pnpm run release:gh -- 3.3.1 --sync-only          (only sync version files & Cargo.lock files)
 *   pnpm run release:gh -- 3.3.1 --local-gh --skip-git (manual local signed build + gh release create)
 */

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');
const DEFAULT_REPO = 'pqminh-4/MinPDF';

export function buildLatestJson({
  version,
  notes,
  pubDate = new Date().toISOString(),
  signature,
  repo = DEFAULT_REPO,
  installerFileName,
}) {
  const cleanVer = version.replace(/^v/i, '').trim();
  const fileName = installerFileName || `MinPDF_${cleanVer}_x64-setup.exe`;
  return {
    version: cleanVer,
    notes: notes || `MinPDF v${cleanVer}`,
    pub_date: pubDate,
    platforms: {
      'windows-x86_64': {
        signature: signature.trim(),
        url: `https://github.com/${repo}/releases/download/v${cleanVer}/${fileName}`,
      },
    },
  };
}

export function syncVersionFiles(newVersion, rootDir = ROOT) {
  const cleanVer = newVersion.replace(/^v/i, '').trim();
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(cleanVer)) {
    throw new Error(`Invalid SemVer version: "${newVersion}"`);
  }

  // 1. package.json
  const pkgPath = path.join(rootDir, 'package.json');
  const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  pkg.version = cleanVer;
  fs.writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n', 'utf8');

  // 2. src-tauri/tauri.conf.json
  const tauriConfPath = path.join(rootDir, 'src-tauri', 'tauri.conf.json');
  const tauriConf = JSON.parse(fs.readFileSync(tauriConfPath, 'utf8'));
  tauriConf.version = cleanVer;
  fs.writeFileSync(tauriConfPath, JSON.stringify(tauriConf, null, 2) + '\n', 'utf8');

  // 3. src-tauri/Cargo.toml
  const cargoPath = path.join(rootDir, 'src-tauri', 'Cargo.toml');
  const cargoRaw = fs.readFileSync(cargoPath, 'utf8');
  const cargoNext = cargoRaw.replace(
    /(\[package\][\s\S]*?\nversion\s*=\s*")([^"]+)(")/,
    `$1${cleanVer}$3`
  );
  fs.writeFileSync(cargoPath, cargoNext, 'utf8');

  // 4. crates/minpdf-core/Cargo.toml
  const coreCargoPath = path.join(rootDir, 'crates', 'minpdf-core', 'Cargo.toml');
  if (fs.existsSync(coreCargoPath)) {
    const coreCargoRaw = fs.readFileSync(coreCargoPath, 'utf8');
    const coreCargoNext = coreCargoRaw.replace(
      /(\[package\][\s\S]*?\nversion\s*=\s*")([^"]+)(")/,
      `$1${cleanVer}$3`
    );
    fs.writeFileSync(coreCargoPath, coreCargoNext, 'utf8');
  }

  return cleanVer;
}

function printUsage() {
  console.log(`MinPDF Release Synchronizer & Trigger

Usage:
  node scripts/release-github.mjs <version> [--notes "..."]          Sync versions + lockfiles, tag & push (GHA publishes OTA)
  node scripts/release-github.mjs [version] --sync-only              Only sync manifest versions & both Cargo.lock files
  node scripts/release-github.mjs <version> --local-gh --skip-git    Manual local signed build + gh release upload
  node scripts/release-github.mjs --help                             Show this help text`);
}

function parseCliArgs(argv) {
  const args = argv.slice(2);
  let version = null;
  let notes = '';
  let syncOnly = false;
  let skipGit = false;
  let localGh = false;
  let help = false;

  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === '--help' || a === '-h') {
      help = true;
    } else if (a === '--notes' && args[i + 1]) {
      notes = args[++i];
    } else if (a === '--sync-only') {
      syncOnly = true;
    } else if (a === '--skip-git') {
      skipGit = true;
    } else if (a === '--local-gh') {
      localGh = true;
    } else if (a === '--skip-gh') {
      localGh = false;
    } else if (a.startsWith('-')) {
      throw new Error(`Unknown option: ${a}. Run with --help for usage.`);
    } else if (!version) {
      version = a;
    } else {
      throw new Error(`Unexpected extra argument: ${a}. Run with --help for usage.`);
    }
  }

  if (help) {
    return { help: true, version: '', notes, syncOnly, skipGit, localGh };
  }

  if (!version) {
    if (!syncOnly) {
      throw new Error(
        'Missing version argument (e.g. "3.3.1"). Pass --sync-only to sync the current version without git/release actions.'
      );
    }
    const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'));
    version = pkg.version;
  }
  return { help: false, version: version.replace(/^v/i, ''), notes, syncOnly, skipGit, localGh };
}

function runCmd(cmd, args, extraEnv = {}) {
  const isWin = process.platform === 'win32';
  const executable = isWin && (cmd === 'pnpm' || cmd === 'npm') ? `${cmd}.cmd` : cmd;
  execFileSync(executable, args, {
    cwd: ROOT,
    stdio: 'inherit',
    shell: isWin && (cmd === 'pnpm' || cmd === 'npm'),
    env: { ...process.env, ...extraEnv },
  });
}

function resolvePrivateKey() {
  if (process.env.TAURI_SIGNING_PRIVATE_KEY) {
    return process.env.TAURI_SIGNING_PRIVATE_KEY;
  }
  const keyFile = path.join(os.homedir(), '.tauri', 'minpdf.key');
  if (!fs.existsSync(keyFile)) {
    throw new Error(
      `Signing key not found at ${keyFile}. Generate one with:\n  pnpm tauri signer generate -w "${keyFile}" --ci`
    );
  }
  return fs.readFileSync(keyFile, 'utf8').trim();
}

function syncCargoLockfiles() {
  console.log('[MinPDF Release] Synchronizing root Cargo.lock & src-tauri/Cargo.lock...');
  runCmd('cargo', ['check', '-p', 'minpdf-core', '--quiet']);
  runCmd('cargo', ['check', '--manifest-path', 'src-tauri/Cargo.toml', '--quiet']);
}

function main() {
  const opts = parseCliArgs(process.argv);
  if (opts.help) {
    printUsage();
    return;
  }
  const version = syncVersionFiles(opts.version);
  syncCargoLockfiles();
  console.log(`\n[MinPDF Release] Version & Cargo.lock files synchronized to v${version}`);

  if (opts.syncOnly) {
    console.log('[MinPDF Release] --sync-only complete.');
    return;
  }

  const tag = `v${version}`;

  if (!opts.localGh) {
    if (!opts.skipGit) {
      console.log(
        `[MinPDF Release] Committing & pushing tag ${tag} so GitHub Actions (release.yml) builds, signs & publishes OTA...`
      );
      runCmd('git', [
        'add',
        'package.json',
        'Cargo.lock',
        'crates/minpdf-core/Cargo.toml',
        'src-tauri/Cargo.toml',
        'src-tauri/Cargo.lock',
        'src-tauri/tauri.conf.json',
      ]);
      try {
        runCmd('git', ['commit', '-m', `release: v${version}`]);
      } catch {
        console.log('[MinPDF Release] Version files already committed; proceeding to tag.');
      }
      try {
        runCmd('git', ['tag', '-a', tag, '-m', opts.notes || `MinPDF ${tag}`]);
      } catch {
        console.log(`[MinPDF Release] Tag ${tag} already exists locally.`);
      }
      runCmd('git', ['push', 'origin', 'main']);
      runCmd('git', ['push', 'origin', tag]);
      console.log(
        `\n[MinPDF Release] Tag ${tag} pushed! Track authoritative CI release build & Ed25519 latest.json at:\n  https://github.com/${DEFAULT_REPO}/actions`
      );
    }
    return;
  }

  // Explicit --local-gh mode (requires --skip-git to prevent racing with GitHub Actions on tag push)
  if (!opts.skipGit) {
    throw new Error(
      'Refusing to push tag AND run local `gh release create` simultaneously (races with release.yml). Pass `--skip-git` with `--local-gh`, or omit `--local-gh` to let CI publish.'
    );
  }

  const privateKey = resolvePrivateKey();
  const privateKeyPassword = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? '';

  console.log('[MinPDF Release] Building & signing Windows installers locally via Tauri v2...');
  runCmd('pnpm', ['run', 'tauri:build'], {
    TAURI_SIGNING_PRIVATE_KEY: privateKey,
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: privateKeyPassword,
  });

  const bundleBase = path.join(ROOT, 'src-tauri', 'target', 'release', 'bundle');
  const nsisDir = path.join(bundleBase, 'nsis');
  const msiDir = path.join(bundleBase, 'msi');

  const nsisExeName = `MinPDF_${version}_x64-setup.exe`;
  const nsisExePath = path.join(nsisDir, nsisExeName);
  const nsisSigPath = `${nsisExePath}.sig`;
  const msiPath = path.join(msiDir, `MinPDF_${version}_x64_en-US.msi`);

  if (!fs.existsSync(nsisExePath) || !fs.existsSync(nsisSigPath)) {
    throw new Error(
      `Expected signed NSIS artifacts not found:\n  ${nsisExePath}\n  ${nsisSigPath}`
    );
  }

  const signature = fs.readFileSync(nsisSigPath, 'utf8').trim();
  const releaseNotes =
    opts.notes ||
    `MinPDF v${version} — Editorial PDF Studio\n\n- Ký số mật mã Ed25519 hỗ trợ tự động cập nhật trực tiếp trong ứng dụng.\n- Đầy đủ bộ cài Windows NSIS (.exe) và WiX (.msi).`;

  const manifest = buildLatestJson({
    version,
    notes: releaseNotes,
    signature,
    installerFileName: nsisExeName,
  });

  const stagingDir = path.join(ROOT, 'release-artifacts');
  fs.mkdirSync(stagingDir, { recursive: true });
  const latestJsonPath = path.join(stagingDir, 'latest.json');
  fs.writeFileSync(latestJsonPath, JSON.stringify(manifest, null, 2) + '\n', 'utf8');
  console.log(`[MinPDF Release] Generated signed updater manifest: ${latestJsonPath}`);

  const uploadFiles = [nsisExePath, nsisSigPath, latestJsonPath];
  if (fs.existsSync(msiPath)) uploadFiles.push(msiPath);

  console.log(`[MinPDF Release] Publishing GitHub Release ${tag} via gh CLI...`);
  runCmd('gh', [
    'release',
    'create',
    tag,
    ...uploadFiles,
    '--title',
    `MinPDF ${tag} — Editorial PDF Studio`,
    '--notes',
    releaseNotes,
    '--latest',
  ]);
  console.log(
    `\n[MinPDF Release] Published! Updater endpoint live at:\n  https://github.com/${DEFAULT_REPO}/releases/latest/download/latest.json`
  );
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  main();
}
