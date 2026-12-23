// Independent accounting for the observer. No process APIs and no source text.
const requireValue = (test, message) => { if (!test) throw new Error(message); };
const positiveInteger = n => Number.isSafeInteger(n) && n > 0;
const stages = ['before','foreground','bound','editable','verified','dismiss','retired'];
const markers = ['read_counts_version','snapshot_uia','trace_observer'];
const reads = ['field_reads','tree_reads','lookup_field_reads','lookup_tree_reads'];

export function checkObservation(s, {retirement=false, snapshotSeries=false}={}) {
  const {meta, report}=s;
  const trials=[...s.trials,...s.quit];
  const traced=meta.trace_observer===true;
  const cached=meta.snapshot_uia===true;
  const versioned=markers.some(k=>Object.hasOwn(meta,k)||Object.hasOwn(report,k));
  if (!versioned) {
    requireValue(!snapshotSeries && !Object.hasOwn(report,'observer_handle_deltas') &&
      trials.every(t=>![...reads,'snapshot_uia','observer_handles'].some(k=>Object.hasOwn(t,k))),
      'Missing observer version');
    return {method:'legacy',deltas:null};
  }
  requireValue(meta.read_counts_version===1 &&
    markers.every(k=>meta[k]===report[k]) &&
    typeof meta.trace_observer==='boolean' && typeof meta.snapshot_uia==='boolean',
    'Observer settings changed');
  requireValue(!(snapshotSeries && retirement) && (retirement || cached===snapshotSeries) &&
    (!traced || retirement) && (!(cached||traced) || report.status==='diagnostic'),
    'Diagnostic observer cannot certify a release run');
  const deltas=traced ? Object.fromEntries(stages.slice(1).map(k=>[k,[]])) : null;
  let fields=0,trees=0;
  for (const t of trials) {
    // Each lookup also has a focused empty field and an independent full
    // post-DWM reread. Every non-exit trial checks the cleared query as well.
    requireValue(t.snapshot_uia===cached && reads.every(k=>positiveInteger(t[k])) &&
      t.field_reads>=t.lookup_field_reads+(t.kind==='quit'?2:3) &&
      t.tree_reads>=t.lookup_tree_reads+1,'Missing independent UIA observation');
    fields+=t.field_reads;
    trees+=t.tree_reads;
    if (traced && t.kind==='reopen') {
      const h=t.observer_handles;
      requireValue(h && Object.keys(h).length===stages.length &&
        stages.every(k=>positiveInteger(h[k])&&h[k]<=0xffffffff),'Missing observer stage');
      for (let i=1;i<stages.length;i++) {
        deltas[stages[i]].push(h[stages[i]]-h[stages[i-1]]);
      }
    } else {
      requireValue(!Object.hasOwn(t,'observer_handles'),'Unexpected observer trace');
    }
  }
  requireValue(fields===report.uia_field_reads && trees===report.uia_tree_reads,
    'UIA counters do not match individual observations');
  if (traced) {
    requireValue(deltas.retired.length===meta.rounds && report.observer_handle_deltas &&
      Object.keys(report.observer_handle_deltas).length===stages.length-1,'Incomplete observer batches');
  } else {
    requireValue(report.observer_handle_deltas===null,'Unexpected trace summary');
  }
  return {method:cached?'snapshot':'standard',deltas};
}

// Cumulative endpoints must stay in their original order. Split only after
// measurement. Never subtract an estimated observer cost from a threshold.
export function slowInputs(trials) {
  const slow=[];
  for (const t of trials) {
    const a=t.input_to_value_ms,b=t.input_to_result_ms,c=t.input_to_flush_ms;
    requireValue([a,b,c].every(n=>Number.isFinite(n)&&n>0) && a<=b && b<=c,
      'Invalid input endpoints');
    if (c<=50) continue;
    slow.push({
      kind:t.kind, round:t.round, dpi:t.dpi,
      input_to_value_ms:a, value_to_result_ms:Number((b-a).toFixed(5)),
      result_to_flush_ms:Number((c-b).toFixed(5)), input_to_result_ms:b, input_to_flush_ms:c,
      lookup_field_reads:t.lookup_field_reads??null, lookup_tree_reads:t.lookup_tree_reads??null,
    });
  }
  return slow;
}
