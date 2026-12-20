import { deepEqual, match } from 'node:assert/strict'
import { test } from 'node:test'
import { checkGraph } from './workspace-graph.mjs'

const pkg = (name, ...deps) => ({
  name,
  dependencies: deps.map(d => typeof d === 'string' ? { name: d, kind: null } : d),
})

test('shared dependencies and duplicate target edges have no cycle', () => {
  deepEqual(checkGraph([
    pkg('lexift-next', 'lexift-ui', 'lexift-commands', 'lexift-ui'),
    pkg('lexift-ui', 'lexift-locale', 'gpui-kit'),
    pkg('lexift-commands', 'lexift-locale'), pkg('lexift-locale', 'serde'),
  ]), [])
})

test('reports the cycle without the acyclic entry path across targets', () => {
  deepEqual(checkGraph([
    pkg('host', 'a'), pkg('a', { name: 'b', rename: 'drawing', target: 'cfg(windows)' }),
    pkg('b', { name: 'c', kind: 'build', target: 'cfg(unix)' }),
    pkg('c', { name: 'a', kind: 'dev' }),
  ]), ['Local dependency cycle a -> b -> c -> a'])
})

test('detects a self edge and an independent disconnected loop', () => {
  deepEqual(checkGraph([pkg('a', 'a'), pkg('other'), pkg('b', 'c'), pkg('c', 'b')]),
    ['Local dependency cycle a -> a', 'Local dependency cycle b -> c -> b'])
})

test('business logic cannot pull a view through an intermediate dependency', () => {
  deepEqual(checkGraph([
    pkg('lexift-capture', 'adapter'), pkg('adapter', 'lexift-studio-ui'),
    pkg('lexift-studio-ui', 'gpui-kit'),
  ]), ['Presentation dependency lexift-capture -> adapter -> lexift-studio-ui'])
  match(checkGraph([pkg('lexift-storage', { name: 'gpui-kit', rename: 'kit' })])[0], /gpui-kit/)
})

test('a test-only observer is not a production dependency', () => {
  deepEqual(checkGraph([pkg('lexift-media', { name: 'observer', kind: 'dev' }),
    pkg('observer', 'gpui-kit')]), [])
})
