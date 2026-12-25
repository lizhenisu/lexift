// Validate dependency direction across all declared targets and local documentation.
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join, dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { checkGraph } from './workspace-graph.mjs'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const read = path => readFileSync(join(root, path), 'utf8')
const run = (exe, ...args) => execFileSync(exe, args, { cwd: root, encoding: 'utf8' }).trim()
const workspace = JSON.parse(run('cargo', 'metadata', '--no-deps', '--format-version', '1', '--locked'))
const local = new Set(workspace.packages.map(p => p.name))
const errors = checkGraph(workspace.packages)
const recorder = workspace.packages.find(pkg => pkg.name === 'lexift-recorder')
if (JSON.stringify(recorder?.features?.['heap-stats']) !== '["native-tests","lexift-platform/native-tests"]' ||
    !recorder.dependencies.some(d => d.name === 'lexift-platform' && d.kind === 'dev') ||
    recorder.dependencies.some(d => d.name === 'lexift-platform' && d.kind !== 'dev')) {
  errors.push('Recording heap measurements require an isolated test executable')
}
const worker = workspace.packages.find(pkg => pkg.name === 'lexift-worker')
const workerClients = new Set([
  'lexift-platform', 'lexift-desktop-capture', 'lexift-recorder', 'lexift-live-pin', 'lexift-media',
])
if (!worker || worker.dependencies.some(d => d.kind !== 'dev' && d.name !== 'windows-sys')) {
  errors.push('Worker verification must remain independent of feature and UI crates')
}
for (const pkg of workspace.packages) {
  for (const dep of pkg.dependencies.filter(d => d.name === 'lexift-worker')) {
    if (!workerClients.delete(pkg.name) || dep.target !== 'cfg(windows)' || dep.kind !== null || dep.optional) {
      errors.push(pkg.name + ' has an invalid worker verification dependency')
    }
  }
}
if (workerClients.size) errors.push('Missing worker verification in ' + [...workerClients].join(', '))
const adapters = new Map([
  ['adapter-profile', ['native-tests']],
  ['adapter-low-power', ['native-tests', 'adapter-profile']],
  ['adapter-output', ['native-tests', 'adapter-profile']],
])
for (const [name, expected] of adapters) {
  const actual = recorder?.features?.[name] || []
  if (actual.length !== expected.length || !expected.every(feature => actual.includes(feature))) {
    errors.push('Invalid isolated recorder adapter experiment ' + name)
  }
}
if (JSON.stringify(recorder?.features?.['prepare-profile']) !== '["native-tests"]') {
  errors.push('Recording preparation profiling must require native-tests')
}
// Only a deliberately selected test binary can arm the private cursor source.
const cursorTests = new Map([
  ['pointer-proof', new Map([
    ['lexift-next', ['native-tests', 'lexift-desktop-capture/pointer-proof']],
    ['lexift-desktop-capture', ['native-tests']],
  ])],
  ['window-pointer-proof', new Map([
    ['lexift-next', ['pointer-proof', 'lexift-desktop-capture/window-pointer-proof']],
    ['lexift-desktop-capture', [
      'pointer-proof', 'windows-sys/Win32_System_LibraryLoader', 'windows-sys/Win32_System_SystemInformation',
    ]],
  ])],
])
for (const [key, owners] of cursorTests) {
  for (const [name, allowed] of owners) {
    const enabled = workspace.packages.find(pkg => pkg.name === name)?.features?.[key]
    if (enabled?.length !== allowed.length || !allowed.every(feature => enabled.includes(feature))) {
      errors.push(name + ' has an invalid ' + key + ' feature boundary')
    }
  }
}
if (/^name = "(?:i-)?slint(?:-|")/m.test(read('Cargo.lock'))) errors.push('Slint in the dependency graph')

for (const pkg of workspace.packages) {
  for (const [name, enables] of Object.entries(pkg.features)) {
    if (adapters.has(name) ? pkg !== recorder :
        enables.some(feature => adapters.has(feature.split('/').at(-1)))) {
      errors.push(pkg.name + ' may activate a recording adapter experiment')
    }
    if ((name === 'prepare-profile' && pkg !== recorder) ||
        enables.some(feature => feature === 'prepare-profile' || feature.endsWith('/prepare-profile'))) {
      errors.push(pkg.name + ' implicitly enables recording preparation profiling')
    }
    // The two exact feature lists above are the only allowed opt-ins.
    if (cursorTests.has(name) ? !cursorTests.get(name).has(pkg.name) :
        enables.some(feature => cursorTests.has(feature.split('/').at(-1)))) {
      errors.push(pkg.name + ' may enable cursor testing through an unrelated feature')
    }
  }
  for (const dep of pkg.dependencies) {
    if (dep.features.some(feature => adapters.has(feature))) errors.push(pkg.name + ' enables an adapter experiment')
    if (dep.features.includes('prepare-profile')) errors.push(pkg.name + ' unconditionally enables prepare-profile')
    if (dep.features.some(feature => cursorTests.has(feature))) {
      errors.push(pkg.name + ' unconditionally enables cursor testing')
    }
    // Use the resolved package name, including renamed, development and
    // platform-specific dependencies. GPUI Kit owns every lower-level import.
    if (/^gpui(?:[-_]|$)/.test(dep.name) && dep.name !== 'gpui-kit') {
      errors.push(pkg.name + ' bypasses GPUI Kit via ' + dep.name)
    }
    if (!local.has(dep.name)) continue
    if (dep.name === 'lexift-next') errors.push(pkg.name + ' depends on the application shell')
    if (pkg.name === 'lexift-platform' && dep.name === 'lexift-worker') continue
    if (['lexift-ui', 'lexift-platform'].includes(pkg.name) &&
        !['lexift-commands', 'lexift-model'].includes(dep.name)) {
      errors.push(pkg.name + ' depends on ' + dep.name)
    }
  }
}

const documents = ['README.md', 'AGENTS.md']
for (const folder of ['.agents/work', '.agents/notes', 'crates', 'scripts', 'third_party']) {
  documents.push(...readdirSync(join(root, folder), { recursive: true })
    .filter(file => file.endsWith('.md')).map(file => join(folder, file)))
}
for (const file of documents) {
  // The notes guide contains a literal example path in an inline code span.
  const prose = read(file).replace(/```[\s\S]*?```|~~~[\s\S]*?~~~|`[^`\n]*`/g, '')
  for (const [, url] of prose.matchAll(/\[[^\]]*\]\(([^)]+)\)/g)) {
    const path = url.split('#')[0]
    if (!path || /^https?:/.test(path)) continue
    if (!existsSync(resolve(root, dirname(file), path))) errors.push(file + ' missing link ' + path)
  }
}
if (errors.length) {
  console.error(errors.join('\n'))
  process.exitCode = 1
} else {
  console.log('Checked %d workspace packages and %d project documents', local.size, documents.length)
}
