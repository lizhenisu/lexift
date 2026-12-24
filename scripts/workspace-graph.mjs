// Cargo's --no-deps metadata lists renamed and target-specific dependencies.
// Check the union so a cycle hidden behind two different OS predicates stays
// visible during a Windows-only build. Test edges participate in cycle checks.
const independent = new Set([
  'lexift-annotation', 'lexift-capture', 'lexift-commands', 'lexift-history',
  'lexift-locale', 'lexift-media', 'lexift-ocr', 'lexift-picture', 'lexift-platform',
  'lexift-recorder', 'lexift-storage', 'lexift-tools', 'lexift-translation', 'lexift-worker',
])
const isUi = name => name === 'lexift-ui' || name === 'lexift-panel' ||
  name === 'lexift-settings' || name.endsWith('-ui') || name.endsWith('-settings')

export function checkGraph(packages) {
  const byName = new Map(packages.map(p => [p.name, p]))
  const errors = new Set()
  if (byName.size !== packages.length) errors.add('Duplicate workspace package name')
  const complete = new Set()
  const stack = []
  function visit(name) {
    if (complete.has(name)) return
    const start = stack.indexOf(name)
    if (start !== -1) {
      errors.add('Local dependency cycle ' + [...stack.slice(start), name].join(' -> '))
      return
    }
    stack.push(name)
    for (const edge of byName.get(name).dependencies) {
      if (byName.has(edge.name)) visit(edge.name)
    }
    stack.pop()
    complete.add(name)
  }
  for (const name of byName.keys()) visit(name)

  // Production logic must remain usable without constructing a toolkit or
  // linking a presentation crate, even via an intermediate local dependency.
  for (const source of independent) {
    if (!byName.has(source)) continue
    const seen = new Set([source])
    const work = [[source]]
    for (const path of work) {
      for (const { name, kind } of byName.get(path.at(-1)).dependencies) {
        if (kind === 'dev' || seen.has(name)) continue
        seen.add(name)
        if (name === 'gpui-kit' || (byName.has(name) && isUi(name))) {
          errors.add('Presentation dependency ' + [...path, name].join(' -> '))
        } else if (byName.has(name)) {
          work.push([...path, name])
        }
      }
    }
  }
  return [...errors]
}
