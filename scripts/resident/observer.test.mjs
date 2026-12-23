import assert from 'node:assert/strict';
import { checkObservation, slowInputs } from './observer.mjs';

const base={read_counts_version:1,snapshot_uia:false,trace_observer:false};
const trial={
  round:1,kind:'reopen',dpi:120,field_reads:4,tree_reads:2,lookup_field_reads:1,lookup_tree_reads:1,
  snapshot_uia:false,input_to_value_ms:15,input_to_result_ms:45,input_to_flush_ms:50,
};
const standard={
  meta:{...base,rounds:1},report:{...base,status:'measured',observer_handle_deltas:null,
    uia_field_reads:7,uia_tree_reads:4},
  trials:[trial],quit:[{...trial,field_reads:3,kind:'quit'}],
};
assert.equal(checkObservation(standard).method,'standard');
assert.equal(checkObservation({meta:{},report:{},trials:[{}],quit:[{}]}).method,'legacy');
const snapshot=structuredClone(standard);
snapshot.meta.snapshot_uia=snapshot.report.snapshot_uia=true;
snapshot.trials[0].snapshot_uia=snapshot.quit[0].snapshot_uia=true;
snapshot.report.status='diagnostic';
assert.throws(()=>checkObservation(snapshot));
assert.throws(()=>checkObservation(standard,{snapshotSeries:true}));
assert.equal(checkObservation(snapshot,{snapshotSeries:true}).method,'snapshot');
const traced=structuredClone(snapshot);
traced.meta.trace_observer=traced.report.trace_observer=true;
traced.trials[0].observer_handles={before:711,foreground:710,bound:713,editable:714,verified:714,dismiss:717,retired:713};
traced.report.observer_handle_deltas={foreground:{},bound:{},editable:{},verified:{},dismiss:{},retired:{}};
assert.deepEqual(checkObservation(traced,{retirement:true}).deltas,
  {foreground:[-1],bound:[3],editable:[1],verified:[0],dismiss:[3],retired:[-4]});
const tampering=[
  s=>{s.report.trace_observer=false;}, s=>{s.report.snapshot_uia=false;},
  s=>{s.report.status='measured';}, s=>{s.trials[0].snapshot_uia=false;},
  s=>{s.quit[0].observer_handles={};}, s=>{delete s.trials[0].observer_handles.verified;},
  s=>{delete s.trials[0].observer_handles.bound;},
  s=>{s.trials[0].observer_handles.editable=0;}, s=>{s.trials[0].observer_handles.foreground=-5;},
  s=>{s.trials[0].observer_handles.retired=3.5;}, s=>{s.trials[0].observer_handles.before=2**32;},
  s=>{s.trials[0].lookup_field_reads=0;}, s=>{s.trials[0].lookup_tree_reads++;},
  s=>{s.report.uia_tree_reads++;}, s=>{s.report.uia_field_reads--;},
  s=>{delete s.report.read_counts_version;}, s=>{s.meta.rounds++;},
];
for (const change of tampering) {
  const s=structuredClone(traced);
  change(s);
  assert.throws(()=>checkObservation(s,{retirement:true}));
}
assert.deepEqual(slowInputs([trial]),[]);
const past={...trial,round:2,input_to_value_ms:14.3232,input_to_result_ms:51.8222,input_to_flush_ms:56.7912};
assert.deepEqual(slowInputs([trial,past]),[{
  kind:'reopen',round:2,dpi:120,input_to_value_ms:14.3232,value_to_result_ms:37.499,
  result_to_flush_ms:4.969,input_to_result_ms:51.8222,input_to_flush_ms:56.7912,
  lookup_field_reads:1,lookup_tree_reads:1,
}]);
assert.equal(slowInputs([{...trial,input_to_flush_ms:50.00001}]).length,1);
assert.throws(()=>slowInputs([{...trial,input_to_result_ms:13}]));
assert.throws(()=>slowInputs([{...trial,input_to_flush_ms:NaN}]));
console.log('Observer controls passed. Rejected '+tampering.length+' malformed observation sets.');
