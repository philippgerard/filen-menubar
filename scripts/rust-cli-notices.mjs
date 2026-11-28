// Cargo can resolve the same name/version from both crates.io and a Git fork.
// Join the native normal/build tree to package metadata using its origin too.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const [workspace, metadataPath, treePath, destination] = process.argv.slice(2);
const inputs = fileURLToPath(new URL('../third-party/filen-cli-rs/', import.meta.url));
const metadata = JSON.parse(fs.readFileSync(metadataPath));
const supplements = JSON.parse(fs.readFileSync(path.join(inputs, 'license-supplements.json')));
const packages = new Map();
for (const row of fs.readFileSync(treePath, 'utf8').trim().split('\n')) {
  const match = row.match(/^(\S+) v(\S+?)(?: \(proc-macro\))?(?: \(([^()]+)\))?(?: \(\*\))?$/);
  if (!match) throw new Error('Unrecognized cargo tree entry: ' + row);
  const [, name, version, origin] = match;
  const item = metadata.packages.find(pkg => {
    if (pkg.name !== name || pkg.version !== version) return false;
    if (pkg.source?.startsWith('registry+')) return !origin || origin === '*';
    if (pkg.source?.startsWith('git+')) return origin && pkg.source.slice(4).startsWith(origin);
    return path.dirname(pkg.manifest_path) === origin;
  });
  if (!item) throw new Error('Unknown Cargo package: ' + row);
  packages.set(item.id, item);
}

const utf8 = new TextDecoder('utf-8', { fatal: true });
const textBlocks = new Map();
function addText(label, text, references) {
  const digest = createHash('sha256').update(text).digest('hex');
  textBlocks.set(digest, text);
  references.push(`${label} [${digest}]`);
}

const isNotice = /^(?:licen[cs]e|copying|notice|copyright|patents|authors|credits)(?:$|[._ -])/i;
const isLicenseDirectory = /(?:^|\/)(?:licenses?|legal)\//i;
const isSourceCode = /\.(?:rs|c|cc|cpp|h|py|js|go|sh|toml|html|json|xml)$/i;
function collect(directory, relative, references) {
  const entries = fs.readdirSync(directory, { withFileTypes: true });
  for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name, 'en'))) {
    const name = entry.name;
    const file = path.join(directory, name);
    const label = path.join(relative, name);
    if (entry.isDirectory() && !['.git', 'target', 'node_modules'].includes(name)) {
      collect(file, label, references);
      continue;
    }
    if (!entry.isFile() || isSourceCode.test(name)) continue;
    if (!isNotice.test(name) && !isLicenseDirectory.test(label)) continue;
    const raw = fs.readFileSync(file);
    if (raw.includes(0)) continue;
    let text;
    try {
      text = utf8.decode(raw);
    } catch {
      text = raw.toString('latin1');
    }
    if (text.trim()) addText(label, text, references);
  }
}

const mitGrant = fs.readFileSync(path.join(inputs, 'MIT-terms.txt'), 'utf8');
const workspaceLicense = fs.readFileSync(path.join(workspace, 'LICENSE'), 'utf8');
const inventory = [];
for (const pkg of [...packages.values()].sort((a, b) => a.id.localeCompare(b.id, 'en'))) {
  const key = `${pkg.name}@${pkg.version}`;
  const directory = path.dirname(pkg.manifest_path);
  const refs = [];
  collect(directory, '', refs);
  if (!pkg.source) addText('Filen workspace LICENSE', workspaceLicense, refs);
  if (pkg.license_file) {
    const file = path.resolve(directory, pkg.license_file);
    addText(path.relative(directory, file), fs.readFileSync(file, 'utf8'), refs);
  }
  if (pkg.source?.startsWith('git+') && !fs.readdirSync(directory).some(name => isNotice.test(name))) {
    let root = directory;
    while (root !== path.dirname(root) && !fs.existsSync(path.join(root, '.git'))) {
      root = path.dirname(root);
    }
    const license = path.join(root, 'LICENSE');
    if (root !== directory && fs.existsSync(license)) {
      addText('Upstream repository LICENSE', fs.readFileSync(license, 'utf8'), refs);
    }
  }
  const supplement = supplements[key];
  if (supplement) {
    const raw = fs.readFileSync(path.join(inputs, supplement.file));
    if (createHash('sha256').update(raw).digest('hex') !== supplement.sha256) {
      throw new Error('Changed license supplement: ' + key);
    }
    addText(supplement.source, utf8.decode(raw), refs);
  }
  // Some upstream crates (including fax and objc2) declare MIT but omit its
  // permission text. Keep their attribution and include the standard grant.
  if (pkg.license?.split(/\W+/).includes('MIT')) {
    addText('MIT permission and warranty terms', mitGrant, refs);
  }
  if (!refs.length) throw new Error('No notices for ' + key);
  inventory.push([
    key, pkg.source || 'Filen workspace', pkg.license || 'See workspace license',
    pkg.authors.join(', '), pkg.repository, ...refs,
  ].filter(Boolean).join('\n'));
}
const texts = [...textBlocks].map(([digest, text]) => `[${digest}]\n${text}`);
fs.writeFileSync(destination, ['Filen Rust CLI and native dependencies', ...inventory, ...texts].join('\n\n') + '\n');
