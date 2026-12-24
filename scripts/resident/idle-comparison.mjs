// Review an A/B or A/B/B/A series of real headless transitions. The caller
// must first verify each complete suite (including source and active windows).
import {isDeepStrictEqual} from 'node:util';

const mib = 2**20;
const memory = ['private_bytes', 'working_set_bytes'];
const times = ['editable_ms', 'input_to_result_ms', 'input_to_flush_ms'];
const displays = ['primary', 'secondary'];
const same = ['os_build', 'runtime', 'displays', 'launches', 'recoveries', 'rounds',
              'hotkey', 'long_idle', 'snapshot_uia', 'no_uia', 'no_toggle'];
function check(condition, error) {
  if (!condition) throw new Error(error);
}
function summary(values) {
  check(values.length > 0 && values.every(Number.isFinite), 'Missing comparison observations');
  const sorted = [...values].sort((a,b)=>a-b);
  const n = sorted.length;
  return {n, min: sorted[0], median:(sorted[(n-1)>>1]+sorted[n>>1])/2,
          p95:sorted[Math.ceil(n*0.95)-1], max:sorted[n-1]};
}

export function idleArm(meta, verified, samples) {
  const {session, sha256, source_digests, intervals, checks, review} = verified;
  check(session === meta.utc && sha256 === meta.executable_sha256 &&
        source_digests['lexift-next-native.exe'] === sha256 &&
        intervals.length === meta.recoveries, 'Unbound report');
  const points = phase => samples.filter(s=>s.phase===phase);
  const after = points('headless-end');
  const final = points('settled-end');
  check(after.length===intervals.length && final.length===(meta.long_idle ? intervals.length : 0),
        'Wrong number of idle samples');
  const rows = intervals.map(({round, trial, idle, closed}, i)=>{
    const before = idle.untrimmed;
    const post = after[i];
    const later = final[i];
    check(round===i+1 && trial.display===displays[i%2] && trial.dpi===meta.displays[i%2].Dpi &&
          post.elapsed_ms > before.elapsed_ms && (!later || later.elapsed_ms > post.elapsed_ms) &&
          closed.elapsed_ms > (later??post).elapsed_ms, 'Invalid resume sequence');
    const observe = (item, key)=>{
      const n = item[key];
      check(Number.isSafeInteger(n) && n>=0, 'Missing process memory');
      return n/mib;
    };
    const usage = {};
    for (const key of memory) {
      const name = key.replace(/_bytes$/, '');
      usage[name] = {before:observe(before,key), after:observe(post,key),
                     settled:later ? observe(later,key) : null, after_reclose:observe(closed,key)};
      usage[name].change = usage[name].after-usage[name].before;
    }
    const threads = idle.headless.logical_processors;
    check(Number.isSafeInteger(threads) && threads>0, 'CPU denominator');
    return {round, display:trial.display, threads, usage,
            headless_cpu:idle.headless.machine_pct, resume:Object.fromEntries(times.map(k=>[k,trial[k]]))};
  });
  return {session,sha256,source_digests,checks,review,rows,meta:Object.fromEntries(same.map(k=>[k,meta[k]]))};
}

function aggregate(runs) {
  const rows = runs.flatMap(arm=>arm.rows);
  const byDisplay = Object.fromEntries(displays.map(name=>{
    const group = rows.filter(r=>r.display===name);
    return [name, Object.fromEntries(times.map(k=>[k,summary(group.map(r=>r.resume[k]))]))];
  }));
  const phase = runs[0].meta.long_idle ? ['before','after','change','settled','after_reclose'] :
                                       ['before','after','change','after_reclose'];
  const usage = Object.fromEntries(['private','working_set'].map(type=>[type,
    Object.fromEntries(phase.map(p=>[p,summary(rows.map(r=>r.usage[type][p]))]))]));
  return {runs:runs.map(r=>r.session), intervals:rows.length, memory_mib:usage,
          cpu_pct:summary(rows.map(r=>r.headless_cpu)), recovery_ms:byDisplay};
}

export function compareIdle(a, b, runs) {
  check(/^[A-F0-9]{64}$/.test(a) && /^[A-F0-9]{64}$/.test(b) && a!==b, 'Distinct builds required');
  check([2,4].includes(runs.length), 'Require A/B or A/B/B/A');
  const first = runs[0], order = [a,b,b,a];
  for (const [i,arm] of runs.entries()) {
    check(/^\d{8}T\d{6}\.\d{7}Z$/.test(arm.session) &&
          (!i || runs[i-1].session < arm.session), 'Replayed or unordered comparison');
    check(arm.sha256===order[i] && arm.source_digests['lexift-next-native.exe']===order[i],
          'Unexpected executable');
    check(isDeepStrictEqual(arm.meta,first.meta) && arm.meta.snapshot_uia===false &&
          arm.meta.no_uia===false && arm.meta.no_toggle===false &&
          arm.meta.recoveries>=2 && arm.meta.recoveries%2===0 &&
          arm.rows.length===arm.meta.recoveries, 'Inconsistent controls');
    check(arm.rows.every((r,j)=>r.threads===first.rows[0].threads && r.round===j+1 &&
          r.display===displays[j%2]), 'Unmatched observations');
  }
  const left = aggregate(runs.filter(r=>r.sha256===a));
  const right = aggregate(runs.filter(r=>r.sha256===b));
  const delta = {};
  for (const type of ['private','working_set']) {
    delta[type] = {};
    for (const k of Object.keys(left.memory_mib[type])) {
      delta[type][k] = right.memory_mib[type][k].median-left.memory_mib[type][k].median;
    }
  }
  return {status:'review', design:runs.length===2?'AB':'ABBA', baseline:a, candidate:b,
          conditions:first.meta, evidence:runs, baseline_stats:left, candidate_stats:right,
          difference_of_medians_mib:delta,
          limitations:['Changes include the headless observation interval after the operation.',
            'Separate runs are descriptive. Review every underlying check and growth flag.',
            'Short runs do not measure two-minute residency. Per-display P95 needs 20 trials per display.']};
}
