import {strict as assert} from 'node:assert';
import {test} from 'node:test';
import {existsSync, linkSync, mkdtempSync, readFileSync, statSync} from 'node:fs';
import {dirname, join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {folder, checkIdleCounters, readBytes, storeReport} from './evidence.mjs';

function fresh() {
  const root=resolve(dirname(fileURLToPath(import.meta.url)),'../..');
  const output=folder(folder(root,'target',true),'m7',true);
  return mkdtempSync(join(output,'resident-control-'));
}

test('an audit cannot create or overwrite a report, even with identical bytes',()=>{
  const path=fresh(), report=join(path,'series.json');
  const a='{"n":1}'+'\n', b='{"n":2}'+'\n';
  assert.throws(()=>storeReport(path,'series.json',a,true), {code:'ENOENT'});
  assert.equal(existsSync(report),false);
  storeReport(path,'series.json',a,false);
  const original=statSync(report,{bigint:true});
  storeReport(path,'series.json',a,true);
  assert.throws(()=>storeReport(path,'series.json',b,true),/changed/);
  for (const value of [a,b]) assert.throws(()=>storeReport(path,'series.json',value,false),{code:'EEXIST'});
  assert.equal(readFileSync(report,'utf8'),a);
  const after=statSync(report,{bigint:true});
  for(const key of ['dev','ino','mtimeNs','ctimeNs']) assert.equal(after[key],original[key]);
});

test('directory, traversal and shared-file controls',()=>{
  const path=fresh(), name='first.json';
  for(const part of ['..','.','x/y','x\\y','x:other']) {
    assert.throws(()=>folder(path,part,true),/component/);
    assert.throws(()=>storeReport(path,part+'/out.json','{}',false),/report name/);
  }
  storeReport(path,name,'{}',false);
  assert.throws(()=>folder(path,name),/directory/);
  assert.throws(()=>readBytes(path),/file/);
  linkSync(join(path,name),join(path,'linked.json'));
  assert.throws(()=>storeReport(path,name,'{}',true),/file/);
  assert.throws(()=>readBytes(join(path,'linked.json')),/file/);
});

test('every period uses one documented logical-processor count including idle zero deltas',()=>{
  const n=value=>({logical_processors:value});
  const samples=values=>values.map(k=>({usage:{...n(k),one_core_pct:0,machine_pct:0}}));
  for (const [meta,report] of [[{},{}],[n(32),n(32)]]) {
    checkIdleCounters(meta,report,samples([32,32,32]));
    for(const counts of [[],[32,64,32],[0],[1.1],[true],['32'],[32,undefined]]) {
      assert.throws(()=>checkIdleCounters(meta,report,samples(counts)),/denominator/);
    }
  }
  for(const [meta,report] of [[n(16),n(16)],[n(64),n(32)],[n(32),{}],[{},n(32)]]) {
    assert.throws(()=>checkIdleCounters(meta,report,samples([32,32])),/denominator/);
  }
});
