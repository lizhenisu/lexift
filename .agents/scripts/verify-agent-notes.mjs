#!/usr/bin/env node
/**
 * Verify a repository's Agent Notes tree.
 *
 * Checks: closed lifecycles and classes, filenames, the header block, the lifecycle
 * skeleton, the alternatives mandate, archive metadata, the sealed manifest and its
 * committed baseline, and relative links inside the notes tree.
 *
 * Usage:
 *   node verify-agent-notes.mjs [repoRoot] [--write-manifest]
 *
 *   repoRoot          repository to check; defaults to the nearest ancestor of the cwd
 *                     that contains `.agents/notes`
 *   --write-manifest  prove existing seals, then append hashes for newly archived notes
 *
 * Exit codes: 0 conforms, 1 violations, 2 usage error or missing notes tree.
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

// Closed sets: lifecycles, classes, and the archive directory.
const LIFECYCLES = ['proposed', 'implemented', 'rejected']
const CLASSES = ['feature', 'bug-fix', 'simplification', 'architecture', 'process', 'testing']
const ARCHIVE = 'archived'
const ALLOWED_ROOT_FILES = new Set(['AGENTS.md', 'CLAUDE.md'])
const ALLOWED_ARCHIVE_ROOT_FILES = new Set(['AGENTS.md', 'manifest.json'])

// Format-check constants.
const STATUS = {
  proposed: /^Status: proposed$/,
  implemented: /^Status: implemented$/,
  rejected: /^Status: rejected — .+$/,
}
const REQUIRED = {
  proposed: ['## Proposal', '## Acceptance criteria', '## Risks'],
  implemented: ['## Decision', '## Consequences'],
  rejected: ['## Proposal'],
}
const BANNED_IMPLEMENTED = /^## (?:Proposal\b|Plan\b|Migration plan\b|Acceptance criteria\b)/i
const FORMAT_ADOPTED = '2026-07-05'
const GRANDFATHER = '<!-- agent-note-format: alternatives-not-recorded (pre-format Agent Note) -->'
const LEGACY_MARKERS = ['XXX: legacy ADR/RFC body format', 'XXX: legacy ADR/Agent Note body format']

// Filename rule: any topic after the date.
const NOTE_FILE = /^(\d{4}-\d{2}-\d{2})-(.+)\.md$/
const ARCHIVED_LINE = /^Archived: (\d{4}-\d{2}-\d{2})$/

const argv = process.argv.slice(2)
if (argv.includes('--help') || argv.includes('-h')) {
  console.log('usage: node verify-agent-notes.mjs [repoRoot] [--write-manifest]')
  process.exit(0)
}
const flags = argv.filter((argument) => argument.startsWith('--'))
const unknownFlags = flags.filter((flag) => flag !== '--write-manifest')
if (unknownFlags.length > 0) {
  console.error(`verify-agent-notes: unknown option(s): ${unknownFlags.join(', ')}`)
  process.exit(2)
}
const writeMode = flags.includes('--write-manifest')
const repoRoot = resolve(argv.find((argument) => !argument.startsWith('--')) ?? findNotesRoot(process.cwd()))
const notesRoot = join(repoRoot, '.agents', 'notes')
if (!existsSync(notesRoot)) {
  console.error(`verify-agent-notes: ${notesRoot} does not exist; scaffold the repository first`)
  process.exit(2)
}

const errors = []
const notes = []
const archivedArtifacts = new Map()
const fail = (where, message) => errors.push(`${where}: ${message}`)
const sorted = (entries) => [...entries].sort((left, right) => left.name.localeCompare(right.name))
const readText = (path) => readFileSync(path, 'utf8').replace(/^\uFEFF/, '')
const sha256 = (content) => `sha256:${createHash('sha256').update(content).digest('hex')}`

walkActiveTree()
walkArchive()
checkLinks()

if (errors.length === 0) {
  const archived = archivedArtifacts.size
  console.log(`verify-agent-notes: ${notes.length} active note(s) and ${archived} archived note(s) conform`)
  process.exit(0)
}
console.error(`verify-agent-notes: ${errors.length} violation(s)`)
for (const error of errors) console.error(`  ${error}`)
process.exit(1)

/** Structure walk: closed lifecycles and classes, depth, filenames. */
function walkActiveTree() {
  for (const entry of sorted(readdirSync(notesRoot, { withFileTypes: true }))) {
    if (entry.name === 'INDEX.md') {
      fail('INDEX.md', 'centralized indexes are forbidden; browse the lifecycle/class tree or search the repository')
      continue
    }
    if (!entry.isDirectory()) continue
    if (entry.name === ARCHIVE) continue
    if (!LIFECYCLES.includes(entry.name)) {
      fail(`${entry.name}/`, `unknown lifecycle folder (allowed: ${LIFECYCLES.join(', ')}, ${ARCHIVE})`)
    }
  }
  for (const lifecycle of LIFECYCLES) {
    const lifecycleDir = join(notesRoot, lifecycle)
    if (!existsSync(lifecycleDir)) {
      fail(`${lifecycle}/`, 'missing lifecycle folder')
      continue
    }
    for (const entry of sorted(readdirSync(lifecycleDir, { withFileTypes: true }))) {
      if (entry.isFile()) {
        // Only agent instruction files may sit at the lifecycle root; other file names are out of scope.
        if (ALLOWED_ROOT_FILES.has(entry.name) || !entry.name.endsWith('.md')) continue
        fail(`${lifecycle}/${entry.name}`, 'notes must live in a class folder')
        continue
      }
      if (!entry.isDirectory()) continue
      if (!CLASSES.includes(entry.name)) {
        fail(`${lifecycle}/${entry.name}/`, `unknown class folder (allowed: ${CLASSES.join(', ')})`)
        continue
      }
      for (const file of sorted(readdirSync(join(lifecycleDir, entry.name), { withFileTypes: true }))) {
        if (file.name === '.gitkeep') continue
        const rel = `${lifecycle}/${entry.name}/${file.name}`
        if (!file.isDirectory() && !file.isFile()) continue
        if (file.isDirectory()) {
          fail(rel, 'notes must not nest deeper than {lifecycle}/{class}/{file}')
          continue
        }
        if (file.name.endsWith('.zh.md')) {
          fail(rel, 'bilingual counterpart in a single-language project; remove it')
          continue
        }
        // Only .md files are notes; a stray non-note file inside a class folder is out of scope.
        if (!file.name.endsWith('.md')) continue
        const match = NOTE_FILE.exec(file.name)
        if (match === null) {
          fail(rel, 'filename must be yyyy-mm-dd-topic-title.md')
          continue
        }
        const note = { lifecycle, rel, date: match[1], abs: join(lifecycleDir, entry.name, file.name) }
        notes.push(note)
        checkFormat(note)
      }
    }
  }
}

/** Format check: header block, lifecycle skeleton, alternatives, legacy markers. */
function checkFormat(note) {
  const lines = readText(note.abs).split(/\r?\n/)
  const prose = stripFences(lines)
  const failNote = (message) => fail(note.rel, message)

  if (!/^# Agent Note: \S/.test(lines[0] ?? '')) failNote('line 1 must be `# Agent Note: <title>`')
  if (lines[1] !== '') failNote('line 2 must be blank')
  if (!STATUS[note.lifecycle].test(lines[2] ?? '')) failNote(`line 3 must match the ${note.lifecycle} status grammar`)
  if (lines[3] !== '') failNote('line 4 must be blank')

  const statusLines = prose.filter((line) => line.startsWith('Status:'))
  if (statusLines.length !== 1) failNote(`must contain exactly one \`Status:\` line (found ${statusLines.length})`)

  const headings = prose.filter((line) => line.startsWith('## ')).map((line) => line.trimEnd())
  if (headings[0] !== '## Problem') failNote(`the first section must be \`## Problem\` (found ${JSON.stringify(headings[0] ?? '<none>')})`)
  for (const required of REQUIRED[note.lifecycle]) {
    if (!headings.includes(required)) failNote(`missing required \`${required}\``)
  }
  if (note.lifecycle === 'implemented') {
    for (const heading of headings.filter((value) => BANNED_IMPLEMENTED.test(value))) {
      failNote(`\`${heading}\` is a proposal-era heading; an implemented note states what is`)
    }
  }

  const hasSection = headings.includes('## Alternatives considered')
  const hasGrandfather = prose.includes(GRANDFATHER)
  if (hasSection && hasGrandfather) failNote('carries both `## Alternatives considered` and the pre-format comment')
  if (!hasSection && !hasGrandfather) failNote('missing `## Alternatives considered`: name what the decision beat')
  if (hasGrandfather && note.date >= FORMAT_ADOPTED) failNote(`the pre-format comment is only valid for notes dated before ${FORMAT_ADOPTED}`)

  if (prose.some((line) => LEGACY_MARKERS.some((marker) => line.includes(marker)))) {
    failNote('carries the retired legacy-format debt marker')
  }
}

/** Archive walk: class directories, archive metadata, sealing, baseline comparison. */
function walkArchive() {
  const archiveDir = join(notesRoot, ARCHIVE)
  if (!existsSync(archiveDir)) {
    fail(`${ARCHIVE}/`, 'missing archive folder')
    return
  }
  if (!existsSync(join(archiveDir, 'AGENTS.md'))) fail(`${ARCHIVE}/AGENTS.md`, 'is required')
  const kinds = new Set()
  for (const entry of sorted(readdirSync(archiveDir, { withFileTypes: true }))) {
    if (entry.isFile()) {
      if (!ALLOWED_ARCHIVE_ROOT_FILES.has(entry.name)) fail(`${ARCHIVE}/${entry.name}`, 'unexpected root file')
      continue
    }
    if (!entry.isDirectory()) {
      fail(`${ARCHIVE}/${entry.name}`, 'only regular files and class directories are allowed')
      continue
    }
    if (!CLASSES.includes(entry.name)) {
      fail(`${ARCHIVE}/${entry.name}/`, 'unknown Agent Note class')
      continue
    }
    kinds.add(entry.name)
    for (const child of sorted(readdirSync(join(archiveDir, entry.name), { withFileTypes: true }))) {
      if (child.name === '.gitkeep') continue
      const rel = `${entry.name}/${child.name}`
      if (!child.isFile()) {
        fail(`${ARCHIVE}/${rel}`, 'archived class directories contain regular files only')
        continue
      }
      const match = NOTE_FILE.exec(child.name)
      if (match === null) {
        fail(`${ARCHIVE}/${rel}`, 'expected {class}/yyyy-mm-dd-topic-title.md')
        continue
      }
      const content = readFileSync(join(archiveDir, entry.name, child.name))
      archivedArtifacts.set(rel, content)
      checkArchiveMetadata(`${ARCHIVE}/${rel}`, content, match[1])
    }
  }
  for (const name of CLASSES) {
    if (!kinds.has(name)) fail(`${ARCHIVE}/${name}/`, 'required class directory is missing')
  }

  const manifestPath = join(archiveDir, 'manifest.json')
  let manifest
  if (existsSync(manifestPath)) {
    try {
      manifest = parseManifest(readText(manifestPath))
    } catch (error) {
      fail(`${ARCHIVE}/manifest.json`, error.message)
      return
    }
  } else if (!writeMode) {
    if (archivedArtifacts.size > 0) fail(`${ARCHIVE}/manifest.json`, 'is required; seal with --write-manifest')
    return
  } else {
    manifest = { version: 1, files: {} }
  }

  let baseline
  try {
    baseline = readBaselineManifest()
  } catch (error) {
    fail(`${ARCHIVE}/manifest.json`, error.message)
    return
  }
  if (baseline !== undefined) errors.push(...validateManifestExtension(baseline, manifest))
  const extended = extendManifest(manifest, archivedArtifacts)
  errors.push(...extended.errors)
  if (!writeMode) {
    for (const path of extended.added) fail(`${ARCHIVE}/${path}`, 'is not sealed in manifest.json; run with --write-manifest')
    return
  }
  if (errors.length === 0) {
    const rendered = renderManifest(extended.files)
    if (!existsSync(manifestPath) || readText(manifestPath) !== rendered) writeFileSync(manifestPath, rendered)
    console.log(`verify-agent-notes: sealed ${extended.added.length} new note(s); existing seals unchanged`)
  }
}

/** Archive metadata: `Status: implemented` then a valid `Archived:` date not before the filename date. */
function checkArchiveMetadata(where, content, filenameDate) {
  const lines = content.toString('utf8').split(/\r?\n/)
  const status = lines.findIndex((line) => line.startsWith('Status:'))
  if (lines[status] !== 'Status: implemented') fail(where, 'requires `Status: implemented`')
  const archived = status < 0 ? undefined : ARCHIVED_LINE.exec(lines[status + 1] ?? '')?.[1]
  if (archived === undefined || !isRealDate(archived)) {
    fail(where, 'requires `Archived: YYYY-MM-DD` with a valid date immediately after the status')
    return
  }
  if (archived < filenameDate) fail(where, `archive date ${archived} predates the note filename`)
}

/** Parse the manifest: exactly `version` (1) and `files`, each hash `sha256:<64 hex>`. */
function parseManifest(content) {
  const value = JSON.parse(content)
  if (typeof value !== 'object' || value === null || Array.isArray(value)) throw new Error('expected a JSON object')
  const fields = Object.keys(value).sort()
  if (fields.join(',') !== 'files,version') throw new Error('expected exactly the fields `version` and `files`')
  if (value.version !== 1) throw new Error('unsupported manifest version (expected 1)')
  if (typeof value.files !== 'object' || value.files === null || Array.isArray(value.files)) throw new Error('`files` must be an object')
  const files = {}
  for (const [path, hash] of Object.entries(value.files)) {
    if (typeof hash !== 'string' || !/^sha256:[0-9a-f]{64}$/.test(hash)) throw new Error(`invalid content hash for ${path}`)
    files[path] = hash
  }
  return { version: 1, files }
}

/** Render the manifest with deterministic path ordering. */
function renderManifest(files) {
  return `${JSON.stringify({
    version: 1,
    files: Object.fromEntries(Object.entries(files).sort(([left], [right]) => left.localeCompare(right))),
  }, null, 2)}\n`
}

/** Preserve existing seals and append hashes for new artifacts. */
function extendManifest(existing, artifacts) {
  const problems = []
  const files = { ...existing.files }
  for (const [path, expected] of Object.entries(existing.files)) {
    const content = artifacts.get(path)
    if (content === undefined) problems.push(`${path}: sealed artifact is missing`)
    else if (sha256(content) !== expected) problems.push(`${path}: sealed content hash changed`)
  }
  const added = []
  for (const [path, content] of [...artifacts].sort(([left], [right]) => left.localeCompare(right))) {
    if (files[path] !== undefined) continue
    files[path] = sha256(content)
    added.push(path)
  }
  return { files, added, errors: problems }
}

/** A sealed entry may not vanish or change. */
function validateManifestExtension(baseline, current) {
  const problems = []
  for (const [path, expected] of Object.entries(baseline.files)) {
    const actual = current.files[path]
    if (actual === undefined) problems.push(`${path}: sealed manifest entry is missing`)
    else if (actual !== expected) problems.push(`${path}: sealed manifest hash changed`)
  }
  return problems
}

/**
 * Reading the committed baseline catches deleting an archived file together with its
 * manifest entry. A repository with no commits has an empty baseline, and a non-git
 * directory skips the check with a warning.
 */
function readBaselineManifest() {
  if (!existsSync(join(repoRoot, '.git'))) {
    console.warn('verify-agent-notes: not a git repository; the sealed-manifest baseline is skipped')
    return undefined
  }
  const ref = process.env.AGENT_NOTES_BASE_REF ?? 'HEAD'
  const git = (args) => {
    const result = execFileSync('git', args, { cwd: repoRoot, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
    return result
  }
  let commit
  try {
    commit = git(['rev-parse', '--verify', `${ref}^{commit}`]).trim()
  } catch {
    console.warn(`verify-agent-notes: ${ref} has no commit yet; the sealed-manifest baseline is skipped`)
    return undefined
  }
  const repoPath = '.agents/notes/archived/manifest.json'
  let listed
  try {
    listed = git(['ls-tree', '--name-only', commit, '--', repoPath]).trim()
  } catch (error) {
    throw new Error(`cannot read baseline ${JSON.stringify(ref)}: ${error.message}`)
  }
  if (listed === '') return { version: 1, files: {} }
  try {
    return parseManifest(git(['show', `${commit}:${repoPath}`]))
  } catch (error) {
    throw new Error(`cannot parse baseline ${JSON.stringify(ref)}: ${error.message}`)
  }
}

/**
 * Resolve relative Markdown links in the notes scope. Archived notes are skipped: the
 * archive rules intentionally never check links out of frozen snapshots.
 */
function checkLinks() {
  const sources = []
  for (const name of ['README.md', 'AGENTS.md']) {
    const path = join(notesRoot, name)
    if (existsSync(path)) sources.push({ rel: name, abs: path })
  }
  for (const lifecycle of LIFECYCLES) {
    for (const name of ['AGENTS.md', 'CLAUDE.md']) {
      const path = join(notesRoot, lifecycle, name)
      if (existsSync(path)) sources.push({ rel: `${lifecycle}/${name}`, abs: path })
    }
  }
  for (const note of notes) sources.push({ rel: note.rel, abs: note.abs })

  for (const source of sources) {
    const text = stripCode(readText(source.abs))
    const link = /\]\(([^()\s]+)\)/g
    let match
    while ((match = link.exec(text)) !== null) {
      const raw = match[1]
      if (/^(?:[a-z][a-z0-9+.-]*:|#)/i.test(raw)) continue
      if (raw.startsWith('<') || raw.includes('{{')) continue
      const target = raw.replace(/[#?].*$/, '')
      if (target === '') continue
      let decoded
      try {
        decoded = decodeURI(target)
      } catch {
        fail(source.rel, `malformed link target "${raw}"`)
        continue
      }
      if (!existsSync(resolve(dirname(source.abs), decoded))) fail(source.rel, `broken link "${raw}"`)
    }
  }
}

/** Heading and link detection must ignore fenced blocks and inline code. */
function stripFences(lines) {
  const prose = []
  let fenced = false
  for (const line of lines) {
    if (/^\s*```/.test(line)) {
      fenced = !fenced
      continue
    }
    if (!fenced) prose.push(line)
  }
  return prose
}

function stripCode(text) {
  return stripFences(text.split(/\r?\n/)).join('\n').replace(/`[^`\n]*`/g, '')
}

/** A real calendar date. */
function isRealDate(value) {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value)
  if (match === null) return false
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const date = new Date(Date.UTC(year, month - 1, day))
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
}

/** Resolve the repository from a subdirectory. */
function findNotesRoot(from) {
  let directory = resolve(from)
  for (;;) {
    if (existsSync(join(directory, '.agents', 'notes'))) return directory
    const parent = dirname(directory)
    if (parent === directory) return resolve(from)
    directory = parent
  }
}
