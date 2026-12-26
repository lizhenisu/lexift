// Offline checks for full, alternating two-monitor runs. No input or app APIs.
import { existsSync } from 'node:fs';
import { folder, readBytes, storeReport, checkIdleCounters } from './evidence.mjs';
import { dirname, join, resolve, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { checkObservation, slowInputs } from './observer.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const presets = ['20261214T134415.4972302Z', '20261214T134852.0093769Z'];
const digest = data => createHash('sha256').update(data).digest('hex').toUpperCase();
const fields = 'private_bytes working_set_bytes handles threads user gdi top_level_windows visible_windows gpu_committed_bytes gpu_dedicated_bytes gpu_shared_bytes'.split(' ');
const residentTimes = 'foreground_ms editable_ms hotkey_to_value_ms input_to_value_ms input_to_result_ms input_to_flush_ms field_read_ms tree_read_ms click_to_theme_ms dismiss_to_source_ms'.split(' ');
const probeTimes = 'open_reply_ms open_to_focus_ms open_to_input_ms input_to_revision_ms input_to_render_ms'.split(' ');
const monitors = ['primary', 'secondary'];
const mapKeys = (keys, f) => Object.fromEntries(keys.map(key => [key, f(key)]));
const round = n => Math.round(n * 1e5) / 1e5;
const near = (a,b,eps=0.000051) => Number.isFinite(a) && Number.isFinite(b) && Math.abs(a-b) <= eps;
const median = v => (v[Math.floor((v.length-1)/2)] + v[Math.floor(v.length/2)]) / 2;
const valid = (test, reason) => { if (!test) throw new Error(reason); };
const ordered = a => a.every((x,i) => !i || x >= a[i-1]);
const count = (x,name,min=0) => valid(Number.isSafeInteger(x) && x>=min, 'Invalid count: ' + name);
const duration = (x,name) => valid(Number.isFinite(x) && x>0, 'Invalid duration: ' + name);
const rowsAt = (rows,n) => rows.length === n && rows.every((r,i) => r.round === i+1);

function readSuite(type, argument, retirement=false, snapshotSeries=false) {
  const id = basename(argument);
  const path = join(root,'target',type,id);
  valid(/^\d{8}T\d{6}\.\d{7}Z$/.test(id) && (argument === id || path === resolve(argument)), 'Expected a run in target/' + type);
  const category = folder(folder(root,'target'),type);
  valid(folder(category,id)===path && !existsSync(join(path,'failure.json')), 'Missing or failed ' + type + ' run');
  const hashes = {};
  function read(file, binary=false) {
    const filename = join(path,file);
    const data = readBytes(filename);
    hashes[file] = digest(data);
    if (binary) return hashes[file];
    const text = data.toString('utf8').replace(/^\uFEFF/,'').replace(/\r?\n$/,'');
    try {
      return file.endsWith('.jsonl') ? text.split(/\r?\n/).map(line => JSON.parse(line)) : JSON.parse(text);
    } catch { throw new Error('Invalid JSON in ' + file); }
  }
  const meta = read('session.json');
  valid(meta.utc === id && /^[A-F0-9]{64}$/.test(meta.executable_sha256), 'Unexpected session identity');
  count(meta.rounds,'rounds',100);
  valid(meta.rounds<=5000 && meta.rounds%2===0,'Expected complete display pairs, 100–5000 rounds');
  const resident = type === 'resident';
  const report = read(resident ? 'report.json' : 'result.json');
  valid(((retirement || snapshotSeries) ? report.status==='diagnostic' : ['review','measured'].includes(report.status)) &&
        Array.isArray(report.review) &&
        report.review.every(k=>typeof k==='string' && /^[a-z0-9_]+$/.test(k)) &&
        (retirement || snapshotSeries || (report.status==='review')===(report.review.length>0)), 'Diagnostic runs are not complete evidence');
  const files = resident
    ? ['startup','trials','samples','idle','observer','quit']
    : ['launch','panel','samples','recovery'];
  const rows = mapKeys(files, f=>read(f+'.jsonl'));
  if (resident) {
    valid(read('lexift-next-native.exe',true)===meta.executable_sha256, 'Resident build differs from session');
    if (retirement) rows.quiet=read('quiet.jsonl');
    else rows.untrimmed = read('untrimmed.json');
    if (meta.recoveries>1) {
      valid(Number.isSafeInteger(meta.recoveries) && meta.recoveries<=100,'Unexpected cycle count');
      rows.recoveries=read('recoveries.jsonl');
      rows.pretrim=Array.from({length:meta.recoveries},(_,i)=>i===0?
        rows.untrimmed:read('untrimmed-'+(i+1)+'.json'));
    }
  }
  return { id, meta, hashes, report, ...rows };
}

function stats(values) {
  valid(values.length>0 && values.every(Number.isFinite), 'Missing or invalid numeric observations');
  const v = values.slice().sort((a,b)=>a-b);
  return {n:v.length, min:round(v[0]), median:round(median(v)), p95:round(v[Math.ceil(0.95*v.length)-1]), max:round(v.at(-1))};
}

function sameStats(raw, reported, what) {
  valid(reported && raw.n===reported.n && ['median','p95','max'].every(key=>near(raw[key],reported[key],0.000061)),
        'Published summary does not match raw records: '+what);
}

function trend(values, skipFirst) {
  const start = skipFirst ? 1 : 0;
  const n = values.length-start;
  valid(n>=10, 'Insufficient samples for five trend buckets');
  const edge = i => start+Math.floor(i*n/5);
  const m = Array.from({length:5},(_,i)=>stats(values.slice(edge(i),edge(i+1))).median);
  const rise = m[0]<m[2] && m[2]<m[4] && m[1]<m[3];
  const series = values.slice(start);
  // Descriptive slope only. Interleaved screens and driver caches are correlated.
  const slope = series.reduce((a,x,i)=>a+(i-(n-1)/2)*x,0) * 12 / (n*(n*n-1));
  return {n, median_buckets:m, change:m[4]-m[0], sustained_rise:rise, ols_per_sample:round(slope)};
}

function compareTrend(raw, original, metric) {
  valid(original && isDeepStrictEqual(raw.median_buckets,original.bucket_medians) &&
        raw.sustained_rise===original.sustained_rise && raw.change===original.change, 'Retirement trend mismatch: '+metric);
}

function checkTimings(t, names, display, dpi) {
  valid(t.display===display && t.dpi===dpi[display], 'Mismatched monitor or DPI');
  for (const key of names) duration(t[key],key);
  if (names[0]==='foreground_ms') {
    valid(ordered([t.foreground_ms,t.editable_ms,t.hotkey_to_value_ms]) &&
          ordered([t.input_to_value_ms,t.input_to_result_ms,t.input_to_flush_ms]), 'Invalid resident timing order');
  } else {
    valid(t.foreground_granted===true && ordered([t.open_reply_ms,t.open_to_focus_ms,t.open_to_input_ms]) &&
          t.input_to_render_ms>=t.input_to_revision_ms, 'Invalid probe input measurements');
  }
}

function sampleReader(samples) {
  let pos=0;
  return {
    take(round,phase,visible) {
      const prev = samples[pos-1];
      const row = samples[pos++];
      valid(row && row.phase===phase && row.round===round, 'Missing or out-of-order '+phase+' sample at '+round);
      count(row.visible_windows,'visible_windows');
      valid(row.visible_windows===visible, 'Unexpected visible windows at '+phase);
      // A device-free background process has no PDH instance before its first UI.
      // Preserve null as absent rather than claiming a measured zero allocation.
      const deviceFree = phase==='startup' && row.gpu_memory_instances===0;
      if (deviceFree) valid(row.gpu_engine_instances===0,'Startup GPU instances disagree');
      for (const key of fields) {
        if (deviceFree && key.startsWith('gpu_')) valid(row[key]===null,'Unexpected startup GPU bytes');
        else count(row[key],key);
      }
      count(row.gpu_memory_instances,'GPU memory instances',deviceFree?0:1);
      for (const key of ['threads','handles','working_set_bytes','private_bytes']) count(row[key],key,1);
      duration(row.elapsed_ms,'elapsed_ms');
      valid(Number.isFinite(row.cpu_ms) && row.cpu_ms>=0 &&
            (!prev || (prev.elapsed_ms<row.elapsed_ms && (phase==='startup' || row.cpu_ms>=prev.cpu_ms))), 'Nonmonotonic sample clocks');
      count(row.gpu_engine_instances,'GPU engines');
      valid(row.gpu_engine_instances===0 ? row.gpu_busiest_engine_pct===null :
            Number.isFinite(row.gpu_busiest_engine_pct) && row.gpu_busiest_engine_pct>=0, 'Invalid GPU usage observation');
      if (phase==='open' || phase==='reopen-open') valid(row.gpu_engine_instances>0 && row.gpu_committed_bytes>0,'Missing active GPU data');
      return row;
    },
    nextPhase() { return samples[pos]?.phase; },
    finish() { valid(pos===samples.length,'Extra resource samples'); },
  };
}

function latency(trials, keys) {
  return mapKeys(keys, key=>stats(trials.map(t=>t[key])));
}

function segment(pairs, keys) {
  const closed = pairs.map(p=>p.closed);
  const result = {
    first_round:closed[0].round, last_round:closed.at(-1).round, n:pairs.length,
    latency:latency(pairs.map(p=>p.t),keys),
    retired_median:mapKeys(fields,k=>stats(closed.map(r=>r[k])).median),
    gpu_drop_rounds:pairs.filter(p=>p.open.gpu_committed_bytes>p.closed.gpu_committed_bytes).length,
    no_gpu_drop:pairs.filter(p=>p.open.gpu_committed_bytes<=p.closed.gpu_committed_bytes)
      .map(p=>({round:p.t.round, delta_bytes:p.closed.gpu_committed_bytes-p.open.gpu_committed_bytes})),
    gpu_drop_bytes:stats(pairs.map(p=>p.open.gpu_committed_bytes-p.closed.gpu_committed_bytes)),
  };
  if (keys===residentTimes) {
    result.foreground_to_editable_ms=stats(pairs.map(p=>p.t.editable_ms-p.t.foreground_ms));
    result.result_to_flush_ms=stats(pairs.map(p=>p.t.input_to_flush_ms-p.t.input_to_result_ms));
  }
  return result;
}

function breakdown(pairs, keys, batchSize) {
  const group = list => {
    const half=list.slice(Math.floor(list.length/2));
    return {
      full:segment(list,keys),
      original_rule:mapKeys(fields,k=>trend(list.map(p=>p.closed[k]),true)),
      latter_half:segment(half,keys),
      latter_half_trend:mapKeys(fields,k=>trend(half.map(p=>p.closed[k]),false)),
    };
  };
  const onScreen = (list,screen) => list.filter(p=>p.t.display===screen);
  const batches=[];
  for (let i=0;i<pairs.length;i+=batchSize) {
    const part=pairs.slice(i,i+batchSize);
    batches.push({...segment(part,keys),monitors:mapKeys(monitors,m=>segment(onScreen(part,m),keys))});
  }
  return {...group(pairs),monitors:mapKeys(monitors,m=>group(onScreen(pairs,m))),batches};
}

function crossCheck(summary,retired,graphics,original,screenTimes,keys) {
  const required=keys===residentTimes ? fields : fields.filter(k=>k!=='visible_windows');
  valid(isDeepStrictEqual(Object.keys(retired).sort(),required.slice().sort()),'Missing retirement metrics');
  for (const key of Object.keys(retired)) {
    valid(fields.includes(key), 'Unexpected retirement metric');
    compareTrend(summary.original_rule[key],retired[key],key);
  }
  for (const screen of monitors) {
    const group=summary.monitors[screen];
    for (const key of keys) sameStats(group.full.latency[key],screenTimes[screen][key],screen+' '+key);
    valid(graphics[screen].rounds===group.full.n && graphics[screen].decrease_count===group.full.gpu_drop_rounds, 'GPU counts changed');
    sameStats(group.full.gpu_drop_bytes,graphics[screen].open_minus_retired_bytes,'GPU release');
    for (const unit of ['committed','dedicated','shared']) {
      compareTrend(group.original_rule['gpu_'+unit+'_bytes'],graphics[screen]['retired_'+unit+'_bytes'],screen+' '+unit);
    }
  }
  const rising=Object.keys(retired).filter(k=>summary.original_rule[k].sustained_rise).map(k=>'sustained_'+k).sort();
  valid(isDeepStrictEqual(rising,original.filter(k=>k.startsWith('sustained_')).sort()), 'Original growth flags missing or changed');
}

function idleUsage(start,end,usage,resident=true) {
  const period=end.elapsed_ms-start.elapsed_ms;
  count(usage.logical_processors,'logical processors',1);
  const oneCore=100*(end.cpu_ms-start.cpu_ms)/period;
  valid(near(period,usage.interval_ms,.0006) && near(oneCore,usage.one_core_pct,.00006) &&
        near(oneCore/usage.logical_processors,usage.machine_pct,.000006) &&
        near(usage.working_set_mib,end.working_set_bytes/2**20,.00051) &&
        near(usage.private_mib,end.private_bytes/2**20,.00051),'Idle timing or memory summary mismatch');
  for (const k of ['handles','threads','gdi','user','top_level_windows','gpu_committed_bytes','gpu_dedicated_bytes','gpu_shared_bytes']) {
    valid(end[k]===usage[k],'Idle metric mismatch: '+k);
  }
  if (resident) {
    for (const k of ['gpu_memory_instances','gpu_engine_instances','gpu_busiest_engine_pct']) {
      valid(end[k]===usage[k],'Idle GPU counter mismatch: '+k);
    }
  }
  return {...usage, cpu_delta_ms:end.cpu_ms-start.cpu_ms};
}

function startup(rows,id,reported,expected=5) {
  valid(rows.length===expected && rows.every((r,i)=>r[id]===i+1),'Incomplete startup observations');
  for (const t of rows) duration(t.ready_ms,'startup');
  const values=stats(rows.map(x=>x.ready_ms));
  sameStats(values, reported,'startup');
  return {first_ms:rows[0].ready_ms, ...values};
}

// Never infer success on a slow screen from the pooled P95. The nearest-rank
// value in a group with fewer than twenty trials is only descriptive.
function coldChecks(stats) {
  return mapKeys(['editable_ms','input_to_result_ms','input_to_flush_ms'],k=>{
    const t=stats[k];
    return t.n<20 ? null : t.p95<=(k==='editable_ms'?200:50);
  });
}

function verifyResumes(s, take, dpi, pairs, cold) {
  const {meta, report:r}=s;
  const count=meta.recoveries;
  const phases=meta.long_idle?['warm','headless','settled']:['warm','headless'];
  valid(s.idle.length===phases.length*count && s.recoveries.length===count &&
        r.recovery_series.count===count && isDeepStrictEqual(s.recoveries[0],r.idle),
        'Incomplete recovery intervals');
  const sets=[];
  let closed=pairs.at(-1).closed;
  for (const [i,item] of s.recoveries.entries()) {
    const n=i+1;
    const trial=cold[i];
    const prior=s.recoveries[i-1];
    valid(trial.kind==='recovery' && trial.round===n && isDeepStrictEqual(trial,item.recovery),
          'Recovery mismatch at '+n);
    checkTimings(trial,residentTimes,monitors[i%2],dpi);
    valid(item.headless_after_ms>=59000 && item.headless_after_ms<=75000 &&
          item.idle_pages_offered===true && Number.isFinite(item.headless_stamp) &&
          Number.isFinite(item.pages_stamp) && item.pages_stamp>item.headless_stamp &&
          item.headless_stamp>(prior?.pages_stamp??0),'Missing or stale PID transition at '+n);
    const idle={headless_after_ms:item.headless_after_ms};
    for (const [p,phase] of phases.entries()) {
      if (phase==='headless') {
        const raw=take.take(0,'untrimmed',0);
        valid(isDeepStrictEqual(s.pretrim[i],item.untrimmed) &&
              near(raw.working_set_bytes/2**20,item.untrimmed.working_set_mib,.00051) &&
              near(raw.private_bytes/2**20,item.untrimmed.private_mib,.00051) &&
              raw.elapsed_ms-closed.elapsed_ms>=59000 &&
              ['handles','threads','gpu_dedicated_bytes','gpu_shared_bytes','gpu_committed_bytes']
                .every(k=>raw[k]===item.untrimmed[k]),'Untrimmed readings changed');
        idle.untrimmed=raw;
      }
      const a=take.take(0,phase+'-start',0), b=take.take(0,phase+'-end',0);
      const row=s.idle[i*phases.length+p];
      valid(row.phase===phase && isDeepStrictEqual(row.usage,item[phase]),'Idle phase changed');
      idle[phase]=idleUsage(a,b,row.usage);
      valid(idle[phase].interval_ms>=(meta.long_idle && !p?30000:15000),'Idle duration too short');
      if (phase==='settled') {
        valid(item.settled_after_ms>=120000 && a.elapsed_ms-closed.elapsed_ms>=120000,
              'No two minute settled reading');
        idle.final=take.take(0,'post-settle',0);
        valid(['handles','threads','gdi','user','top_level_windows','visible_windows']
                .every(k=>item.settled_objects[k]===idle.final[k]),'Settled counts changed');
      }
    }
    const active=take.take(n,'recovery-open',1);
    closed=take.take(n,'recovery-retired',0);
    sets.push({round:n, trial, idle, active, closed});
  }
  const summary=(trials, published)=>{
    const latencyStats=latency(trials,residentTimes);
    for (const k of residentTimes) sameStats(latencyStats[k],published[k],'recovery '+k);
    return latencyStats;
  };
  const overall=summary(cold,r.recovery_series.latency);
  const screens=mapKeys(monitors,m=>summary(cold.filter(t=>t.display===m),r.recovery_series[m]));
  const firstByDisplay=mapKeys(monitors,m=>latency(
    s.trials.slice(0,meta.launches).filter(t=>t.display===m),residentTimes));
  const startupInfo=startup(s.startup,'launch',r.startup_ms,meta.launches);
  const checks={
    startups_p95_at_most_1000ms:startupInfo.p95<=1000,
    first_editable_p95_at_most_200ms:coldChecks(r.first).editable_ms,
    first_result_p95_at_most_50ms:coldChecks(r.first).input_to_result_ms,
    first_flush_p95_at_most_50ms:coldChecks(r.first).input_to_flush_ms,
    first_by_display:mapKeys(monitors,m=>coldChecks(firstByDisplay[m])),
    warm_editable_result_flush:mapKeys(monitors,m=>{
      const v=r.reopen.by_display[m];
      return [v.editable_ms.p95<=100,v.input_to_result_ms.p95<=50,v.input_to_flush_ms.p95<=50];
    }),
    every_idle_cpu_at_most_0_1pct:sets.every(({idle})=>phases.every(p=>idle[p].machine_pct<=.1)),
    every_settled_working_set_at_most_50mib:meta.long_idle?
        sets.every(({idle})=>idle.settled.working_set_mib<=50):null,
    every_suspended_gpu_released:sets.every(({idle})=>
      ['untrimmed','headless',...(meta.long_idle?['settled','final']:[])]
        .every(k=>idle[k].gpu_dedicated_bytes===0 && idle[k].gpu_shared_bytes===0)),
    every_recovery_editable_at_most_200ms:cold.every(t=>t.editable_ms<=200),
    recovery_editable_p95_at_most_200ms:count>=20?overall.editable_ms.p95<=200:null,
    recovery_result_p95_at_most_50ms:coldChecks(overall).input_to_result_ms,
    recovery_by_display:mapKeys(monitors,m=>coldChecks(screens[m])),
    recovery_flush_p95_at_most_50ms:count>=20?overall.input_to_flush_ms.p95<=50:null,
  };
  return {intervals:sets,overall,screens,first_by_display:firstByDisplay,startup:startupInfo,checks};
}

function analyzeResident(s,series=false,retirement=false,snapshotSeries=false) {
  const {meta,report:r}=s;
  const n=meta.rounds;
  const launches=retirement?1:series?meta.launches:5, recoveries=retirement?0:series?meta.recoveries:1;
  if (retirement) {
    valid(!series && n%200===0 && meta.launches===1 && r.clean_exits===1 && meta.recoveries===0 &&
          !r.recovery_series && r.status==='diagnostic' && s.quiet.length===n/100 &&
          ['no_suspend','retirement_breaks'].every(k=>meta[k]===true && r[k]===true) &&
          ['quick','long_idle','no_uia','no_toggle','collect_observer'].every(k=>meta[k]===false && r[k]===false),
          'Expected a single UIA process, no suspension and complete retirement batches');
  } else {
    valid(!meta.retirement_breaks && !r.retirement_breaks,'Mixed diagnostic and release runs');
    count(launches,'launches',5);
    count(recoveries,'recoveries',series?2:1);
    valid(launches<=100 && recoveries<=100 && meta.launches===launches && r.clean_exits===launches &&
          (meta.long_idle===true || (series && meta.long_idle===false)) && meta.long_idle===r.long_idle &&
          ['quick','no_suspend','no_uia','no_toggle','collect_observer'].every(k=>meta[k]===false && r[k]===false),
          'Resident evidence must be a full UIA run with long idle');
  }
  checkIdleCounters(meta,r,s.idle);
  valid(r.reopen.rounds===n && r.reopen.focus_restored===n && s.trials.length===n+launches+recoveries && s.quit.length===launches,
        'Resident launches, closes or trials missing');
  count(r.startup_focus_changes,'focus changes');
  count(r.uia_field_reads,'UIA field reads',n);
  count(r.uia_tree_reads,'UIA result reads',n);
  valid(meta.displays.length===2 && meta.displays[0].Primary===true && meta.displays[1].Primary===false,
        'Expected primary then secondary display');
  const dpi={primary:meta.displays[0].Dpi,secondary:meta.displays[1].Dpi};
  valid(isDeepStrictEqual(Object.values(dpi).sort((a,b)=>a-b),[96,120]),'Expected both DPIs');
  const take=sampleReader(s.samples);
  const first=s.trials.slice(0,launches), reopened=s.trials.slice(launches,s.trials.length-recoveries), cold=s.trials.at(-1);
  valid(rowsAt(first,launches) && rowsAt(reopened,n),'Resident trial indices out of order');
  for (const [i,t] of first.entries()) {
    valid(t.kind==='first','First-open record missing');
    checkTimings(t,residentTimes,monitors[i%2],dpi);
    const background=take.take(i+1,'startup',0);
    const firstOpen=take.take(i+1,'first-open',1);
    if (!background.gpu_memory_instances) valid(firstOpen.gpu_committed_bytes>0,'No first UI allocation');
    take.take(i+1,'first-retired',0);
    const q=s.quit[i];
    valid(q.kind==='quit' && q.round===(i<launches-1 ? i+1 : 0),'Invalid quit record');
    checkTimings(q,residentTimes.slice(0,-2),monitors[i===launches-1?1:0],dpi);
  }
  const firstStats=latency(first,residentTimes);
  for (const k of residentTimes) sameStats(firstStats[k],r.first[k],'first '+k);
  const breaks=[];
  const pairs=reopened.map((t,i)=>{
    valid(t.kind==='reopen','Reopen trial missing');
    checkTimings(t,residentTimes,monitors[i%2],dpi);
    const pair={t,open:take.take(i+1,'reopen-open',1),closed:take.take(i+1,'reopen-retired',0)};
    if (retirement && (i+1)%200===0) {
      const batch={round:i+1,retired:pair.closed};
      let prev=null;
      for (const ms of [2000,12000]) {
        const instant=take.take(i+1,'quiet-'+ms,0);
        const q=s.quiet[breaks.length*2+Number(ms===12000)];
        valid(q.round===i+1 && isDeepStrictEqual(instant,q.sample) &&
              Number.isFinite(q.delay_ms) && q.delay_ms>=ms && q.delay_ms<ms+3000,
              'Retirement observation missing or delayed');
        // elapsed_ms is sampled inside Get-ProcessSnapshot. delay_ms is
        // read immediately afterwards, measured from the same close.
        const start=instant.elapsed_ms-q.delay_ms;
        valid(start>pair.open.elapsed_ms-250 && start<=pair.closed.elapsed_ms &&
              (prev===null || Math.abs(start-prev)<250),'Retirement clocks disagree');
        prev=start;
        batch['after_'+ms]={...instant,delay_ms:q.delay_ms};
      }
      breaks.push(batch);
    }
    return pair;
  });
  const view=breakdown(pairs,residentTimes,50);
  crossCheck(view,r.reopen.trend,r.reopen.graphics,r.review,r.reopen.by_display,residentTimes);
  for (const k of residentTimes) sameStats(view.full.latency[k],r.reopen.latency[k],'all '+k);
  valid(r.reopen.batches.length===view.batches.length,'Published batch count mismatch');
  view.batches.forEach((b,i)=>{
    const published=r.reopen.batches[i];
    valid(published.first===b.first_round && published.last===b.last_round &&
          isDeepStrictEqual(published.median,b.retired_median),'Published batch mismatch');
  });
  const observer=s.observer;
  const {method,deltas}=checkObservation(s,{retirement,snapshotSeries});
  const client={
    method, slow_inputs:slowInputs(s.trials),
    handle_deltas:deltas?mapKeys(Object.keys(deltas),k=>{
      const raw=stats(deltas[k]);
      sameStats(raw,r.observer_handle_deltas[k],'observer '+k);
      return raw;
    }):null,
  };
  // Older diagnostics did not record the observer's COM apartment.
  const apartment=meta.observer_apartment;
  valid(apartment===r.observer_apartment &&
        (apartment===undefined || ['MTA','STA'].includes(apartment)),'Observer apartment mismatch');
  valid(observer.length===view.batches.length+2,'Observer record count mismatch');
  for (const [i,x] of observer.entries()) {
    const expected=i===0 ? 'start' : i===observer.length-1 ? 'exit' : 'retired';
    valid(x.phase===expected && x.round===Math.min(50*i,n) && x.uia_client_loaded===true &&
          x.apartment===apartment,'Observer phase or apartment mismatch');
    duration(x.elapsed_ms,'observer');
    if (i) valid(observer[i-1].elapsed_ms<x.elapsed_ms,'Observer clock moved backwards');
    for (const key of ['private_bytes','working_set_bytes','managed_bytes','handles','threads','major_collections']) count(x[key],key);
  }
  if(retirement) {
    valid(s.idle.length===1 && s.idle[0].phase==='warm' && isDeepStrictEqual(s.idle[0].usage,r.idle.warm) &&
          !r.idle.recovery && !r.idle.headless,'Unexpected diagnostics after last batch');
    const idle=idleUsage(take.take(0,'warm-start',0),take.take(0,'warm-end',0),r.idle.warm);
    take.finish();
    const phases=['retired','after_2000','after_12000'];
    const statsByPhase=mapKeys(phases,phase=>mapKeys(fields,k=>stats(breaks.map(b=>b[phase][k]))));
    const released=mapKeys(phases.slice(1),phase=>mapKeys(fields,k=>stats(breaks.map(b=>b.retired[k]-b[phase][k]))));
    return {session:s.id, sha256:meta.executable_sha256, source_digests:s.hashes, review:r.review, dpi,
            startup:startup(s.startup,'launch',r.startup_ms,1), batches:breaks, stats:statsByPhase,
            released, original_rule:view.original_rule, idle, observer, client};
  }
  if(series) {
    const coldSeries=verifyResumes(s,take,dpi,pairs,s.trials.slice(-recoveries));
    take.finish();
    return {session:s.id, sha256:meta.executable_sha256, source_digests:s.hashes, review:r.review, dpi,
            first:firstStats, first_trials:first, startup_focus_changes:r.startup_focus_changes,
            reopen:view, observer, client, ...coldSeries};
  }
  const idle = {};
  duration(r.idle.headless_after_ms,'headless_after_ms');
  duration(r.idle.settled_after_ms,'settled_after_ms');
  valid(s.idle.length===3 && r.idle.headless_after_ms>=59000 && r.idle.headless_after_ms<=75000 &&
        r.idle.settled_after_ms>=120000 && r.idle.idle_pages_offered===true, 'Missing long-idle transition');
  for (const [i,phase] of ['warm','headless','settled'].entries()) {
    if (phase==='headless') {
      const raw=take.take(0,'untrimmed',0);
      valid(isDeepStrictEqual(s.untrimmed,r.idle.untrimmed) &&
            near(raw.working_set_bytes/2**20,s.untrimmed.working_set_mib,.00051) &&
            near(raw.private_bytes/2**20,s.untrimmed.private_mib,.00051),'Untrimmed sample mismatch');
      idle.untrimmed=raw;
    }
    const a=take.take(0,phase+'-start',0), b=take.take(0,phase+'-end',0);
    valid(s.idle[i].phase===phase && isDeepStrictEqual(s.idle[i].usage,r.idle[phase]),'Idle summary mismatch');
    idle[phase]=idleUsage(a,b,s.idle[i].usage);
    valid(idle[phase].interval_ms>=(i===0 ? 30000 : 15000),'Short resident idle sample');
    if (phase==='settled') valid(a.elapsed_ms-pairs.at(-1).closed.elapsed_ms>=120000,'Premature settled sample');
  }
  idle.headless_after_ms=r.idle.headless_after_ms;
  idle.settled_after_ms=r.idle.settled_after_ms;
  idle.final=take.take(0,'post-settle',0);
  valid(Object.entries(r.idle.settled_objects).every(([k,v])=>v===idle.final[k]),'Settled object counts mismatch');
  valid(cold.kind==='recovery' && cold.round===1 && isDeepStrictEqual(cold,r.idle.recovery),'Invalid recovery observation');
  checkTimings(cold,residentTimes,'primary',dpi);
  take.take(1,'recovery-open',1);
  take.take(1,'recovery-retired',0);
  take.finish();
  const launch=startup(s.startup,'launch',r.startup_ms);
  const checks={
    five_launches_under_1000ms:launch.p95<=1000,
    first_hotkey_editable_p95_at_most_200ms:firstStats.editable_ms.p95<=200,
    monitors:mapKeys(monitors,m=>{
      const v=view.monitors[m].full.latency;
      return { editable_p95_at_most_100ms:v.editable_ms.p95<=100,
               result_p95_at_most_50ms:v.input_to_result_ms.p95<=50, flush_p95_at_most_50ms:v.input_to_flush_ms.p95<=50 };
    }),
    all_idle_machine_cpu_at_most_0_1pct:['warm','headless','settled'].every(p=>idle[p].machine_pct<=.1),
    settled_working_set_at_most_50mib:idle.settled.working_set_mib<=50,
    retired_gpu_zero:['untrimmed','headless','settled','final'].every(p=>idle[p].gpu_dedicated_bytes===0 && idle[p].gpu_shared_bytes===0),
    cold_single_editable_at_most_200ms:cold.editable_ms<=200,
  };
  return {session:s.id, sha256:meta.executable_sha256, source_digests:s.hashes, review:r.review,
          startup:launch, first:firstStats, first_trials:first, startup_focus_changes:r.startup_focus_changes, dpi,
          // Original M7 pairs predate UIA observer tracing. Keep the exact
          // report shape when the raw records contain no observer version.
          reopen:view,last_retired:pairs.at(-1).closed,observer,client:method==='legacy'?undefined:client,idle,
          observer_handle_change:observer.at(-2).handles-observer[0].handles,
          client_reads:{field:r.uia_field_reads,result:r.uia_tree_reads},recovery:{n:1,p95:null,trial:cold,
            foreground_to_editable_ms:round(cold.editable_ms-cold.foreground_ms)}, checks};
}

function analyzeProbe(s,dpi) {
  const {meta, report:r}=s;
  const n=meta.rounds;
  count(meta.idle_seconds,'probe idle seconds',15);
  valid(meta.check_suspension===true && meta.batch_size===0 && meta.launch_trials===5 &&
        r.rounds===n && r.inputs===0 && r.callbacks===0 && r.released===n*4 && r.created===n*4 &&
        rowsAt(s.panel,n) && s.recovery.length===1, 'Expected a full continuous four-window probe with recovery');
  const take=sampleReader(s.samples);
  const baseline=take.take(0,'background',0);
  valid(isDeepStrictEqual(baseline,r.initial_background),'Baseline mismatch');
  const lifetimes=(sample,created,live)=>{
    valid(sample.created===created && sample.released===created-live && sample.windows===live &&
          sample.callbacks===(live ? 1 : 0) && sample.inputs===(live ? 1 : 0),'Probe lifecycle counts mismatch');
  };
  lifetimes(baseline,0,0);
  const pairs=s.panel.map((t,i)=>{
    checkTimings(t,probeTimes,monitors[i%2],dpi);
    const open=take.take(i+1,'open',4), closed=take.take(i+1,'retired',0);
    lifetimes(open,4*(i+1),4);
    lifetimes(closed,4*(i+1),0);
    return {t,open,closed};
  });
  const view=breakdown(pairs,probeTimes,10);
  crossCheck(view,r.retirement,r.graphics,r.review,r,probeTimes.slice(1));
  const warm=latency(s.panel.slice(1),probeTimes);
  for (const k of probeTimes.slice(1)) sameStats(warm[k],r.reopen[k],'probe reopen '+k);
  valid(isDeepStrictEqual(s.panel[0],r.first_panel) && s.launch[0].ready_ms===r.first_start_ms,
        'Probe first-open record mismatch');
  const snapshots=[];
  while(take.nextPhase()==='idle') snapshots.push(take.take(n,'idle',0));
  valid(snapshots.length>=2,'Missing probe idle endpoints');
  const idle=idleUsage(snapshots[0],snapshots.at(-1),r.idle,false);
  valid(idle.interval_ms>=meta.idle_seconds*1000-250,'Idle sampling interval unexpectedly short');
  idle.at_least_requested_duration=idle.interval_ms>=meta.idle_seconds*1000;
  const cold=s.recovery[0], release=r.suspension;
  valid(cold.round===n+1 && isDeepStrictEqual(cold,release.recovered),'Probe recovery summary mismatch');
  checkTimings(cold,probeTimes,'primary',dpi);
  const phases={};
  for (const phase of ['before','after','final']) {
    if (phase==='after') {
      const reopened=take.take(n+1,'recovered',1);
      lifetimes(reopened,n*4+1,1);
      valid(isDeepStrictEqual(reopened,release.active),'Recovered resource record mismatch');
    }
    phases[phase]=Array.from({length:4},()=>take.take(phase==='before'?n:n+1,'suspended',0));
    valid(isDeepStrictEqual(phases[phase][3],release[phase].sample),'Suspension summary mismatch');
    duration(release[phase].suspend_ms,'suspend');
    duration(release[phase].elapsed_ms,'suspended elapsed_ms');
    valid(release[phase].elapsed_ms>=2000,'Suspension release interval truncated');
  }
  take.finish();
  valid(release.created===n*4+1 && release.released===release.created,'Recovery lifecycle incomplete');
  duration(release.explicit_resume_ms,'explicit_resume_ms');
  return {session:s.id, sha256:meta.executable_sha256,source_digests:s.hashes,review:r.review,
          startup:startup(s.launch,'trial',r.startup_ms),dpi,all_rounds:view,reopen_excluding_first:warm,
          retired_instances:r.released,final_released:release.released,idle,baseline,last_retired:pairs.at(-1).closed,suspension_phases:phases,
          gpu_release_zero:Object.values(phases).every(group=>group[3].gpu_dedicated_bytes===0 && group[3].gpu_shared_bytes===0),
          recovery:{n:1,p95:null,trial:cold,explicit_resume_ms:release.explicit_resume_ms}};
}

function verify(a,b) {
  valid(a.meta.os_build===b.meta.os_build,'Different Windows builds');
  const resident=analyzeResident(a);
  const lifecycle=analyzeProbe(b,resident.dpi);
  return {
    status:'review', os_build:a.meta.os_build, resident, lifecycle,
    method:'Raw monotonic times, even-n midpoint median, nearest-rank P95. First observation omitted only in the original five growth buckets. Latter half includes all its samples.',
    limitations:[
      'A single recovery observation per workload is not a recovery distribution. No pooled P95.',
      'The resident run observes UIA and DwmFlush. The probe observes a render callback. Neither yields actual frame rate.',
      'Resident batches of 50 and probe batches of 10 are post-hoc summaries, not independent restarts.',
      'Heap allocations, per-type handle retention, graphics-driver ownership and dual-source readiness are not measured here.',
      'Observer and application are separate processes. RSS trimming is not deallocation.',
    ],
  };
}

function selfTest(a,b) {
  const cases=[
    ['missing trial',r=>r.trials.splice(8,1)],
    ['negative time',r=>{r.trials[11].input_to_result_ms=-1;}],
    ['duplicate sample',r=>{r.samples[20]=r.samples[21];}],
    ['missing GPU reading',r=>{r.samples[25].gpu_shared_bytes=null;}],
    ['wrong DPI',r=>{r.trials[17].dpi=111;}],
    ['disabled observation',r=>{r.meta.no_uia=true;}],
    ['truncated idle',r=>{r.meta.long_idle=false;}],
    ['missing observer',r=>r.observer.pop()],
    ['summary mismatch',r=>{r.report.reopen.latency.editable_ms.p95++;}],
    ['omitted retirement metric',r=>{delete r.report.reopen.trend.gdi;}],
    ['missing probe round',(_,p)=>p.panel.pop()],
    ['invalid retirement',(_,p)=>{p.samples[2].callbacks=1;}],
    ['incomplete recovery',(_,p)=>p.samples.pop()],
    ['nonfinite reading',(_,p)=>{p.panel[0].open_to_focus_ms=Infinity;}],
  ];
  for (const [label,mutate] of cases) {
    const left=structuredClone(a),right=structuredClone(b);
    mutate(left,right);
    let rejected=false;
    try { verify(left,right); } catch { rejected=true; }
    valid(rejected,'Negative test unexpectedly accepted: '+label);
  }
  return cases.map(([label])=>label);
}

function seriesControls(data,snapshotSeries=false) {
  const boundary={editable_ms:{n:20,p95:200},input_to_result_ms:{n:19,p95:12},input_to_flush_ms:{n:20,p95:50.00001}};
  valid(isDeepStrictEqual(coldChecks(boundary),{
    editable_ms:true,input_to_result_ms:null,input_to_flush_ms:false
  }),'P95 sample-size or latency boundary changed');
  const cases=[
    ['stale marker',s=>{s.recoveries[1].headless_stamp=s.recoveries[0].headless_stamp;}],
    ['absent release',s=>{s.recoveries.at(-1).idle_pages_offered=false;}],
    ['missing launch',s=>s.startup.pop()],
    ['zero PDH instances with bytes',s=>{s.samples[0].gpu_memory_instances=0;s.samples[0].gpu_committed_bytes=0;}],
    ['startup engines without memory',s=>{s.samples[0].gpu_memory_instances=0;s.samples[0].gpu_engine_instances=1;}],
    ['missing startup counter',s=>{delete s.samples[0].gpu_shared_bytes;}],
    ['no allocation on first UI',s=>{
      Object.assign(s.samples[0], {gpu_memory_instances:0, gpu_engine_instances:0, gpu_busiest_engine_pct:null,
        gpu_committed_bytes:null, gpu_dedicated_bytes:null, gpu_shared_bytes:null});
      s.samples[1].gpu_committed_bytes=0;
    }],
    ['absent counter with UI',s=>{s.samples[1].gpu_memory_instances=0;}],
    ['wrong monitor',s=>{s.trials.at(-1).dpi=105;}],
    ['missing transition',s=>s.idle.pop()],
    ['truncated recovery',s=>s.trials.pop()],
    ['incorrect sequence',s=>{s.samples.at(-2).phase='reopen-open';}],
    ['lost resources',s=>{delete s.samples.at(-1).handles;}],
    ['unverified pretrim',s=>{s.pretrim.at(-1).threads++;}],
    ['altered result P95',s=>{s.report.recovery_series.latency.input_to_result_ms.p95++;}],
    ['altered secondary P95',s=>{s.report.recovery_series.secondary.input_to_flush_ms.p95++;}],
    ['altered P95',s=>{s.report.recovery_series.latency.editable_ms.p95++;}],
    ['incorrect exit',s=>{s.report.clean_exits--;}],
    ['unchecked UIA',s=>{s.meta.no_uia=true;}],
    ['observer substituted',s=>{s.meta.snapshot_uia=!s.meta.snapshot_uia;}],
    ['altered observation count',s=>{s.trials[0].field_reads=0;}],
  ];
  for (const [label,change] of cases) {
    const s=structuredClone(data);
    change(s);
    let rejected=false;
    try { analyzeResident(s,true,false,snapshotSeries); } catch { rejected=true; }
    valid(rejected,'Bad recovery evidence accepted: '+label);
  }
  return cases.map(([name])=>name);
}

function retirementControls(s) {
  const cases=[
    ['missing late snapshot',x=>x.quiet.pop()],
    ['mixed test mode',x=>{x.meta.long_idle=true;}],
    ['truncated batches',x=>{x.meta.rounds--;}],
    ['wrong close record',x=>{x.quiet[0].round=100;}],
    ['different observer apartment',x=>{x.observer[1].apartment=x.meta.observer_apartment==='MTA'?'STA':'MTA';}],
    ['observer mode changed',x=>{x.report.trace_observer=!x.meta.trace_observer;}],
    ['unexpected observer handles',x=>{x.trials[0].observer_handles={};}],
    ['early',x=>{x.quiet[0].delay_ms=1999;}],
    ['late',x=>{x.quiet[1].delay_ms=15000;}],
    ['drifting clock',x=>{x.quiet[1].delay_ms=14500;}],
    ['altered reading',x=>{x.quiet[0].sample.private_bytes++;}],
    ['changed foreground',x=>{x.samples.find(v=>v.phase==='quiet-2000').visible_windows=1;}],
    ['changed trend',x=>{x.report.reopen.batches[0].median.handles++;}],
    ['missing exit',x=>x.quit.pop()],
    ['launch timing',x=>{x.startup[0].ready_ms++;}],
    ['stale process',x=>{x.samples.at(-1).cpu_ms=0;}],
  ];
  for(const [label,change] of cases) {
    const x=structuredClone(s);
    change(x);
    let rejected=false;
    try { analyzeResident(x,false,true); } catch { rejected=true; }
    valid(rejected,'Retirement tamper accepted: '+label);
  }
  return cases.map(([label])=>label);
}

try {
  const args=process.argv.slice(2);
  const audit=args.at(-1)==='--audit';
  if (audit) args.pop();
  valid(!args.includes('--audit'),'Specify --audit only once at the end.');
  const test=args.includes('--self-test');
  const snapshotSeries=args.includes('--snapshot-series');
  valid(!snapshotSeries||!args.includes('--series'),'Choose one series measurement method.');
  const series=args.includes('--series')||snapshotSeries;
  const retirement=args.includes('--retirement');
  const dirs=args.filter(s=>!['--retirement','--self-test','--series','--snapshot-series'].includes(s));
  let result,name;
  if (args[0]==='--idle-comparison') {
    valid(args.length===dirs.length && [5,7].includes(args.length),'Pass two SHA256s, then AB or ABBA run IDs.');
    const {idleArm,compareIdle}=await import('./idle-comparison.mjs');
    const [,before,after,...ids]=args;
    const arms=ids.map(id=>{
      valid(/^\d{8}T\d{6}\.\d{7}Z$/.test(id),'Expected a native run ID');
      const s=readSuite('resident',id);
      return idleArm(s.meta,analyzeResident(s,true),s.samples);
    });
    result=compareIdle(before,after,arms);
    name=ids.join('_')+'_idle.json';
  } else if (retirement) {
    valid(!series && dirs.length===1,'Pass one retirement run without --series.');
    const s=readSuite('resident',dirs[0],true);
    result={status:'diagnostic',os_build:s.meta.os_build,resident:analyzeResident(s,false,true),
            limitations:['Retirement delays interrupt warm reopen cycles. No suspension or cold recovery is measured.']};
    if(test) result.invalid_inputs_rejected=retirementControls(s);
    name=s.id+'_retirement.json';
  } else if (series) {
    valid(dirs.length===1,'Pass one resident run with multiple recoveries.');
    const s=readSuite('resident',dirs[0],false,snapshotSeries);
    const r=analyzeResident(s,true,false,snapshotSeries);
    result={status:snapshotSeries?'diagnostic':'review',os_build:s.meta.os_build,resident:r,
            limitations:['Each cycle waits for the application timer. This measures the same process.',
                         'Only long-idle runs check settled memory after two minutes.',
                         'First-open and recovery P95 checks require twenty samples in each reported group.']};
    if (snapshotSeries) result.limitations.push('Cached UIA is a diagnostic comparison only.');
    if(test) result.invalid_inputs_rejected=seriesControls(s,snapshotSeries);
    name=s.id+(snapshotSeries?'_snapshot_series.json':'_series.json');
  } else {
    valid(dirs.length===0 || dirs.length===2,'Pass both run directories, or neither.');
    const [resident,probe]=dirs.length ? dirs : presets;
    const a=readSuite('resident',resident), b=readSuite('lifecycle',probe);
    result=verify(a,b);
    if (test) result.invalid_inputs_rejected=selfTest(a,b);
    name=a.id+'_'+b.id+'.json';
  }
  const out=folder(folder(folder(root,'target'),'m7',!audit),'analysis',!audit);
  const report=JSON.stringify(result,null,2)+'\n';
  storeReport(out,name,report,audit);
  console.log((audit?'Confirmed':'Stored')+' report SHA256 '+digest(report));
  console.log('Verified raw measurements. Review remains open.');
  console.log('Output target/m7/analysis/'+name);
  if (result.resident) console.log('Resident: '+result.resident.review.join(', '));
  if (result.lifecycle) console.log('Lifecycle: '+result.lifecycle.review.join(', '));
  if(test) console.log('Negative controls rejected: '+result.invalid_inputs_rejected.length);
} catch (error) {
  console.error('Rejected analysis. '+(error.code || error.message));
  process.exitCode=1;
}
