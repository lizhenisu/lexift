// Local reports are immutable once created. Check every directory below the
// workspace, including parents of fixtures and of the analysis output.
import {closeSync, fstatSync, lstatSync, mkdirSync, openSync, readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';

function require(condition, reason) {
  if (!condition) throw new Error(reason);
}

export function folder(base, component, create=false) {
  require(/^[a-z0-9][a-z0-9._-]*$/i.test(component), 'Invalid directory component');
  const path = join(base,component);
  if (create) {
    try { mkdirSync(path); } catch (error) {
      if (error.code!=='EEXIST') throw error;
    }
  }
  const dir = lstatSync(path);
  require(dir.isDirectory() && !dir.isSymbolicLink(), 'Unexpected evidence directory');
  return path;
}

export function readBytes(path) {
  const before = lstatSync(path, {bigint:true});
  require(before.isFile() && !before.isSymbolicLink() && before.nlink===1n &&
          before.size>0 && before.size<=128n*1024n*1024n, 'Invalid evidence file');
  const same = stat => ['dev','ino','size','nlink','mtimeNs','ctimeNs'].every(key=>stat[key]===before[key]);
  const fd = openSync(path,'r');
  try {
    require(same(fstatSync(fd,{bigint:true})), 'Replaced evidence file');
    const data = readFileSync(fd);
    require(BigInt(data.length)===before.size && same(fstatSync(fd,{bigint:true})) &&
            same(lstatSync(path,{bigint:true})), 'Evidence changed while reading');
    return data;
  } finally {
    closeSync(fd);
  }
}

export function storeReport(out, name, payload, audit) {
  require(/^[a-z0-9][a-z0-9_.-]*\.json$/i.test(name), 'Invalid report name');
  const file = join(out,name);
  const data = Buffer.from(payload,'utf8');
  if (!audit) writeFileSync(file,data,{flag:'wx'});
  require(data.equals(readBytes(file)), 'Stored report changed');
}

export function checkIdleCounters(meta, report, rows) {
  // Earlier suites carried the denominator only on each interval.
  const registered = 'logical_processors' in meta || 'logical_processors' in report;
  const expected = registered ? meta.logical_processors : rows[0]?.usage.logical_processors;
  require(Number.isSafeInteger(expected) && expected>0 &&
          (!registered || report.logical_processors===expected) &&
          rows.length>0 && rows.every(row=>row.usage.logical_processors===expected),
          'Idle CPU denominator changed');
}
