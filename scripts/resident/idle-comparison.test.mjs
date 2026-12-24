import {strict as assert} from 'node:assert';
import {test} from 'node:test';
import {idleArm,compareIdle} from './idle-comparison.mjs';

const a='A'.repeat(64), b='B'.repeat(64);
const mib=2**20;

function source(n, host, long=false) {
  const session='20261224T12000'+n+'.1000000Z';
  const meta={utc:session, executable_sha256:host, os_build:1, runtime:'7.6',
    launches:5,recoveries:2,rounds:100,hotkey:'Ctrl+F9',no_uia:false,no_toggle:false,
    long_idle:long,snapshot_uia:false,displays:[{Dpi:120},{Dpi:96}]};
  const point=(phase,time,value)=>({phase,elapsed_ms:time,private_bytes:value*mib,working_set_bytes:8*mib});
  const samples=[];
  const intervals=[1,2].map(round=>{
    const t=(round-1)*150000;
    samples.push(point('headless-end',t+82000,(host===a?38:22)+round));
    if (long) samples.push(point('settled-end',t+136000,19+round));
    return {round, trial:{display:round===1?'primary':'secondary',dpi:round===1?120:96,
      editable_ms:100+n,input_to_result_ms:20,input_to_flush_ms:round===1?22:49},
      idle:{untrimmed:point('untrimmed',t+61500,40+round),
            headless:{logical_processors:8,machine_pct:0.01}},
      closed:point('recovery-retired',t+138000,52+round)};
  });
  const verified={session,sha256:host,source_digests:{'lexift-next-native.exe':host},
                  intervals,checks:{test:false},review:['sustained_private_bytes']};
  return [meta,verified,samples];
}
const run=(i,host,long=false)=>idleArm(...source(i,host,long));

test('raw memory changes and retained review flags',()=>{
  const pair=compareIdle(a,b,[run(1,a),run(2,b)]);
  assert.equal(pair.status,'review');
  assert.equal(pair.baseline_stats.memory_mib.private.change.median,-2);
  assert.equal(pair.candidate_stats.memory_mib.private.change.median,-18);
  assert.equal(pair.difference_of_medians_mib.private.change,-16);
  assert.equal(pair.difference_of_medians_mib.private.settled,undefined);
  assert.equal(pair.baseline_stats.recovery_ms.secondary.input_to_flush_ms.p95,49);
  assert.equal(pair.evidence[1].checks.test,false);
  assert.deepEqual(pair.evidence[0].review,['sustained_private_bytes']);
  const long=compareIdle(a,b,[run(1,a,true),run(2,b,true),run(3,b,true),run(4,a,true)]);
  assert.equal(long.design,'ABBA');
  assert.equal(long.candidate_stats.memory_mib.private.settled.median,20.5);
  assert.equal(long.baseline_stats.recovery_ms.primary.editable_ms.median,102.5);
});

test('reject wrong process, missing samples, and bad event order',()=>{
  for(const change of [
    ([m])=>{m.executable_sha256=b;},
    ([,r])=>{r.source_digests['lexift-next-native.exe']=b;},
    ([,r])=>{r.intervals.reverse();},
    ([,r])=>{r.intervals[1].trial.dpi=120;},
    ([,,s])=>s.pop(),
    ([,,s])=>{s[0].elapsed_ms=50000;},
    ([,,s])=>{s[0].private_bytes=null;},
    ([,,s])=>{s[1].working_set_bytes=-3;},
    ([,,s])=>{s[2].elapsed_ms=100;},
  ]){
    const trial=source(1,a,true);
    change(trial);
    assert.throws(()=>idleArm(...trial));
  }
});

test('reject unpaired environments, repeated identities and unequal samples',()=>{
  for (const entries of [[run(1,a)],[run(1,a),run(1,b)],[run(1,a),run(2,a)],
    [run(1,a,true),run(2,b)],[run(1,a),run(2,b),run(3,a),run(4,b)]]) {
    assert.throws(()=>compareIdle(a,b,entries));
  }
  assert.throws(()=>compareIdle(a,a,[run(1,a),run(2,a)]));
  for(const change of [
    x=>{x.meta.runtime='7.4';},
    x=>{x.meta.snapshot_uia=true;},
    x=>{x.meta.rounds+=2;},
    x=>{x.meta.displays[0].Dpi=144;},
    x=>{x.rows[1].threads++;},
    x=>{x.rows.pop();},
    x=>{x.rows[0].resume.editable_ms=Number.NaN;},
  ]){
    const other=run(2,b);
    change(other);
    assert.throws(()=>compareIdle(a,b,[run(1,a),other]));
  }
});
