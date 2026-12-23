// Independent, diagnostic-only grouping. Never merge these rows with run.ps1.
import { lstatSync, readFileSync, existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { strict as assert } from 'node:assert';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const modes = ['Original', 'Paired', 'Quiet'];
const digest = s => typeof s === 'string' && /^[0-9A-F]{64}$/.test(s);
const positive = n => Number.isSafeInteger(n) && n > 0;
const close = (a,b) => Number.isFinite(a) && Number.isFinite(b) && Math.abs(a-b) < 0.00021;
const sequence = values => values.every((v,i) => Number.isFinite(v) && v >= 0 && (!i || v >= values[i-1]));

function read(id) {
    assert(/^[0-9]{8}T[0-9]{6}\.[0-9]{7}Z$/.test(id));
    let folder = root;
    for (const part of ['target','first-paint','runs',id]) {
        folder = join(folder,part);
        const info = lstatSync(folder);
        assert(info.isDirectory() && !info.isSymbolicLink());
    }
    const json = leaf => {
        const path = join(folder,leaf);
        const stat = lstatSync(path);
        assert(stat.isFile() && !stat.isSymbolicLink() && stat.nlink===1 && stat.size>0 && stat.size<=16384);
        return JSON.parse(readFileSync(path,'utf8'));
    };
    const meta = json('session.json');
    if (existsSync(join(folder,'failure.json'))) {
        const failure = json('failure.json');
        assert(failure.status==='failed' && !existsSync(join(folder,'result.json')));
        return {meta, failure:true};
    }
    return {meta, trial:json('first.json'), status:json('result.json'),
            profile:json('profiles.jsonl'), quit:json('quit.jsonl'),
            frames:existsSync(join(folder,'frames.json')) ? json('frames.json') : null};
}

function inspect(run) {
    const {meta:m,trial:t,status:s,frames:f,profile,quit} = run;
    const watching = m.mode !== 'Original', delayed = m.mode === 'Quiet';
    assert(modes.includes(m.mode) && [96,120].includes(m.dpi) && digest(m.app_sha256));
    assert(m.qualification===false && m.clipboard===false && m.diagnostic===true &&
        m.window_capture===watching && ['STA','MTA'].includes(m.apartment));
    if (watching) assert(digest(m.helper_sha256));
    else assert(m.helper_sha256==null || m.helper_sha256==='');
    if (run.failure===true) return;
    assert(s.mode===m.mode && s.dpi===m.dpi && s.status==='measured' && s.diagnostic===true);
    assert(profile.name==='perf' && /^perf-[0-9a-f]{32}$/.test(profile.id));
    assert(quit.kind==='quit' && quit.round===0 && quit.dpi===m.dpi);
    assert(t.kind==='first' && t.round===1 && t.mode===m.mode && t.dpi===m.dpi &&
           t.diagnostic===true && positive(t.lookup_tree_reads) && positive(t.lookup_field_reads));
    assert(sequence([t.input_to_value_ms,t.input_to_result_ms,t.input_to_flush_ms]));
    assert(Number.isFinite(t.field_read_ms) && t.field_read_ms>0 && Number.isFinite(t.tree_read_ms) && t.tree_read_ms>0);
    if (!watching) { assert(f===null && !t.deferred_uia); return; }
    assert(t.deferred_uia===delayed && f.deferred_uia===delayed && f.diagnostic===true && f.mode===m.mode);
    assert(positive(f.frames) && f.frames<=256 && positive(f.eligible) && f.eligible<=f.frames);
    assert(positive(f.changed_icon) && f.changed_icon>=8 && positive(f.changed_label) && f.changed_label>=64);
    assert(sequence([f.send_ms,f.value_ms,f.result_ms,f.flush_ms,f.observed_until_ms]));
    assert(sequence([f.send_ms,f.first_height_ms,f.matching_frame_ms,f.observed_until_ms]));
    assert(sequence([f.send_ms,f.received_ms,f.copied_ms,f.observed_until_ms]));
    assert(close(f.value_ms,t.input_to_value_ms) && close(f.result_ms,t.input_to_result_ms) &&
           close(f.flush_ms,t.input_to_flush_ms) && close(f.result_minus_frame_ms,f.result_ms-f.matching_frame_ms));
    assert(Number.isFinite(f.capture_offset_abs_max_ms) && f.capture_offset_abs_max_ms <= 150 &&
           close(f.received_minus_frame_ms,f.received_ms-f.matching_frame_ms) &&
           f.capture_offset_abs_max_ms + .00021 >= Math.abs(f.received_minus_frame_ms));
    assert(sequence([f.prepare_ms]) && sequence([f.ready_to_input_ms]) && sequence([f.reference_gap_ms]) && f.reference_gap_ms>0);
    if (delayed) assert(f.value_ms + .00021 >= f.send_ms+180);
}

function series(v) {
    const sorted=v.toSorted((a,b)=>a-b);
    const n=sorted.length;
    if (!n) return null;
    const median=(sorted[Math.floor((n-1)/2)]+sorted[Math.floor(n/2)])/2;
    return {median, p95:n>=20?sorted[Math.ceil(n*0.95)-1]:null, max:sorted.at(-1)};
}

function summarize(runs) {
    assert(runs.length>0 && runs.length<=512);
    const app=new Set(), helpers=new Set(), observers=new Set(), profiles=new Set();
    const buckets=new Map();
    for (const run of runs) {
        inspect(run);
        const {meta:m}=run;
        app.add(m.app_sha256);
        observers.add(m.apartment);
        if (m.window_capture) helpers.add(m.helper_sha256);
        const key=m.dpi+'-'+m.mode;
        if(!buckets.has(key)) buckets.set(key,{failed:0, rows:[]});
        const group=buckets.get(key);
        if(run.failure) { group.failed++; continue; }
        assert(!profiles.has(run.profile.id));
        profiles.add(run.profile.id);
        group.rows.push(run);
    }
    assert(app.size===1 && helpers.size<=1 && observers.size===1);
    const groups={};
    for (const [key,{failed,rows}] of buckets) {
        const data={failed,measured:rows.length};
        if (rows.length) {
            const mode=rows[0].meta.mode;
            if (mode!=='Quiet') {
                for (const field of ['input_to_value_ms','input_to_result_ms','input_to_flush_ms']) {
                    data[field]=series(rows.map(r=>r.trial[field]));
                }
                data.value_to_result_ms=series(rows.map(r=>r.trial.input_to_result_ms-r.trial.input_to_value_ms));
            }
            if(mode!=='Original'){
                for (const field of ['prepare_ms','first_height_ms','matching_frame_ms','received_ms',
                                     'copied_ms','received_minus_frame_ms','capture_offset_abs_max_ms']) {
                    data[field]=series(rows.map(r=>r.frames[field]));
                }
                if (mode==='Paired') {
                    data.result_minus_frame_ms=series(rows.map(r=>r.frames.result_minus_frame_ms));
                }
            }
        }
        groups[key]=data;
    }
    return {diagnostic:true,qualification:false,groups};
}

function check() {
    const run={
        meta:{mode:'Paired',dpi:120,app_sha256:'A'.repeat(64),helper_sha256:'B'.repeat(64),
              window_capture:true,diagnostic:true,qualification:false,clipboard:false,apartment:'MTA'},
        profile:{name:'perf',id:'perf-'+'a'.repeat(32)},quit:{kind:'quit',round:0,dpi:120},
        status:{mode:'Paired',dpi:120,status:'measured',diagnostic:true},
        trial:{kind:'first',round:1,mode:'Paired',dpi:120,diagnostic:true,lookup_field_reads:2,
               lookup_tree_reads:1,field_read_ms:1,tree_read_ms:2,input_to_value_ms:18,
               input_to_result_ms:32,input_to_flush_ms:48,deferred_uia:false},
        frames:{mode:'Paired',diagnostic:true,deferred_uia:false,frames:6,eligible:4,changed_icon:16,
            changed_label:80,prepare_ms:28,ready_to_input_ms:3,send_ms:1,value_ms:18,result_ms:32,
            flush_ms:48,first_height_ms:29,matching_frame_ms:40,received_ms:42,received_minus_frame_ms:2,copied_ms:45,
            result_minus_frame_ms:-8,capture_offset_abs_max_ms:3,observed_until_ms:245,reference_gap_ms:70}
    };
    const sample=summarize([run,{meta:run.meta,failure:true}]).groups['120-Paired'];
    assert(sample.failed===1 && sample.measured===1 && sample.matching_frame_ms.p95===null &&
           sample.result_minus_frame_ms.median===-8);
    const lead=structuredClone(run);
    lead.frames.received_ms=38;
    lead.frames.received_minus_frame_ms=-2;
    assert.equal(summarize([lead]).groups['120-Paired'].received_minus_frame_ms.median,-2);
    lead.frames.capture_offset_abs_max_ms=1;
    assert.throws(()=>summarize([lead]));
    assert.throws(()=>summarize([run,run]));
    for(const [part,field,value] of [
        ['meta','qualification',true], ['meta','clipboard',true], ['meta','window_capture',false],
        ['status','mode','Quiet'], ['trial','lookup_tree_reads',0], ['quit','dpi',96],
        ['frames','capture_offset_abs_max_ms',151], ['frames','received_minus_frame_ms',-2],
        ['frames','first_height_ms',41], ['frames','matching_frame_ms',47],
        ['frames','result_minus_frame_ms',8], ['frames','eligible',0], ['frames','capture_offset_abs_max_ms',1],
        ['frames','reference_gap_ms',0], ['frames','changed_label',63], ['frames','changed_icon',0],
    ]){
        const other=structuredClone(run);
        other[part][field]=value;
        assert.throws(()=>summarize([other]));
    }
    const larger=Array.from({length:20},(_,i)=>{
        const v=structuredClone(run);
        v.profile.id='perf-'+i.toString(16).padStart(32,'0');
        return v;
    });
    assert.equal(summarize(larger).groups['120-Paired'].matching_frame_ms.p95,40);
    return {offline_controls:true};
}

try {
    const ids=process.argv.slice(2);
    assert(ids.length<=512 && ids.length===new Set(ids).size);
    const result=ids.length===1 && ids[0]==='--check' ? check() : summarize(ids.map(read));
    console.log(JSON.stringify(result));
} catch {
    console.error('Invalid or incomplete diagnostic series');
    process.exitCode=1;
}
