#!/usr/bin/env node
// Check references against the pinned release, including in a Next-only checkout.
// This validates the inventory, never the application's acceptance status.
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const base = '93921edddc2544df453bd962f0b83ef42eb09f45'
const git = (...args) => execFileSync('git', args, { cwd: here, encoding: 'utf8' }).trim()
const legacy = git('ls-tree', '--full-tree', '-r', '--name-only', base).split(/\r?\n/)
const read = name => readFileSync(join(here, name), 'utf8')
const errors = []
const index = read('README.md')
const files = readdirSync(here).filter(name => /^\d\d-.*\.md$/.test(name)).sort()
const ids = new Map()
const evidence = new Set()
const progress = new Map()

if (files.length !== 12) errors.push('Expected twelve feature matrices.')
for (const [i, name] of files.entries()) {
  const lines = read(name).split(/\r?\n/)
  const key = 'FPTOSANIRVHW'[i]
  let rows = 0
  let inTable = false
  for (const [lineNumber, line] of lines.entries()) {
    if (line.startsWith('| 编号 |')) {
      inTable = true
      continue
    }
    if (!line.trim()) inTable = false
    if (!inTable || line.startsWith('|---')) continue
    const columns = line.split('|').map(s => s.trim())
    const at = name + ':' + (lineNumber + 1)
    if (columns.length !== 8 || columns[0] || columns[7] || columns.slice(1, 7).some(s => !s)) {
      errors.push(at + ' has an incomplete row.')
      continue
    }
    const [, id, , , , refs, state] = columns
    rows++
    if (!id.match(/^[A-Z]-\d{2,}$/) || id[0] !== key || ids.has(id)) {
      errors.push(at + ' unexpected or duplicate ID ' + id)
    }
    const sources = []
    for (const token of refs.split(/\s+/)) {
      if (token === '计划') {
        sources.push('Next plan in .agents/notes')
        continue
      }
      const suffix = token.slice(1, -1)
      const matches = legacy.filter(path => path === suffix || path.endsWith('/' + suffix))
      if (!/^\x60[^\x60]+\x60$/.test(token) || matches.length !== 1) {
        errors.push(at + ' invalid or ambiguous legacy reference ' + token)
      } else {
        sources.push(matches[0])
        evidence.add(matches[0])
      }
    }
    // A nonempty progress entry must point to its report. Several results may coexist.
    const states = new Set()
    for (const item of state.split('、')) {
      const status = item === '待验' ? item
        : item.match(/^\[(自动化通过|原生通过|实际失败|环境未覆盖|验收通过)\]\([^)]+\)$/)?.[1]
      if (status) {
        states.add(status)
        progress.set(status, (progress.get(status) ?? 0) + 1)
      } else errors.push(at + ' status must include an evidence link.')
    }
    ids.set(id, { at, sources, states })
  }
  const summary = index.split(/\r?\n/).find(line => line.includes('](' + name + ')'))
  if (!rows || !summary?.includes('| ' + key + ' | ' + rows + ' |')) {
    errors.push(name + ' is missing from README or has a different count.')
  }
}
for (const name of ['README.md', ...files]) {
  for (const match of read(name).matchAll(/\]\(([^)]+)\)/g)) {
    const local = match[1].split('#')[0]
    if (!local || !existsSync(resolve(here, local))) errors.push(name + ' unresolved link ' + match[1])
  }
}
const args = process.argv.slice(2)
const requested = args.filter(arg => arg !== '--summary')
for (const id of requested) {
  const row = ids.get(id)
  if (!row) errors.push('Unknown case ' + id)
  else console.log(id, row.at, ...row.sources.map(s => '\n  ' + s))
}
if (errors.length) {
  console.error(errors.join('\n'))
  process.exitCode = 1
} else {
  console.log(files.length, 'categories,', ids.size, 'cases,', evidence.size, 'unique legacy files')
  console.log('Evidence links and pending markers, including repeats:', Object.fromEntries(progress))
  if (args.includes('--summary')) {
    const labels = ['自动化通过', '原生通过', '待验', '实际失败', '环境未覆盖', '验收通过']
    const tally = rows => [rows.length, ...labels.map(label => rows.filter(r => r.states.has(label)).length)]
    const all = [...ids.values()]
    const groups = files.map(name => [name, ...tally(all.filter(r => r.at.startsWith(name + ':')))])
    console.log('每种状态按编号去重。同一编号可能有多种状态，失败记录含历史首败。')
    console.log(['类别', '总组数', ...labels].join('\t'))
    for (const values of [...groups, ['总计', ...tally(all)]]) console.log(values.join('\t'))
    for (const label of ['原生通过', '实际失败', '环境未覆盖']) {
      const absent = label === '原生通过'
      const selected = [...ids].filter(([, row]) => row.states.has(label) !== absent)
      console.log(absent ? '尚无原生通过记录' : '有' + label + '记录', ...selected.map(([id]) => id))
    }
  }
}
