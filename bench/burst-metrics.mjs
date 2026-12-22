// Compare the paired solutions on identical input windows. Files are generated
// by the receiver and the experiment, and fields have no commas or newlines.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import assert from 'node:assert/strict';
const file = name => new URL('./results/' + name + '.csv', import.meta.url);
function load(name) {
  const [headers, ...data] = readFileSync(file(name), 'utf8').trim().replaceAll('"','').split(/\r?\n/).map(line=>line.split(','));
  return data.map(values=>{
    assert.equal(values.length,headers.length);
    return Object.fromEntries(headers.map((key,i)=>[key,values[i]]));
  });
}
function write(name, rows) {
  const lines = [Object.keys(rows[0]), ...rows.map(row=>Object.values(row))];
  writeFileSync(file(name),lines.map(line=>line.join(',')).join('\n')+'\n');
  console.table(rows);
}
const quantile = (data,p=0.5)=>{
  if (!data.length) return '';
  assert.ok(data.every(Number.isFinite));
  const sorted = data.toSorted((a,b)=>a-b);
  const index = p*(sorted.length-1), low=Math.floor(index);
  return +(sorted[low]+(index-low)*(sorted[Math.ceil(index)]-sorted[low])).toFixed(5);
};
if(existsSync(file('bursts'))) {
  const data=load('bursts');
  const rows=[];
  for (const [dataset,group] of Map.groupBy(data,row=>row.dataset)) {
    const reference=dataset==='static'?[6378137,0,0]:[4840402,-312932,4128949];
    const velocity=dataset==='motion'?[17,-22,5]:[0,0,0];
    const error=(row,prefix)=>Math.hypot(...['x','y','z'].map((axis,i)=>
      Number(row[prefix+axis+'_m'])-reference[i]-velocity[i]*Number(row.sample)/4e6));
    const valid=group.filter(row=>row.mode!=='missing');
    const paired=valid.filter(row=>row.raw_x_m!=='');
    const bytes=group.reduce((sum,row)=>sum+Number(row.bytes_read)+Number(row.clock_bytes),0);
    const final=valid.map(r=>error(r,''));
    rows.push({dataset,epochs:group.length,fixes:valid.length,paired:paired.length,iq_bytes:bytes,
      reduction:+(Number(group[0].file_bytes)/bytes).toFixed(2),
      raw_p50_m:quantile(paired.map(r=>error(r,'raw_'))),
      smoothed_p50_m:quantile(paired.map(r=>error(r,'free_'))),
      final_p50_m:quantile(final),final_p95_m:quantile(final,.95),worst_m:quantile(final,1),
      fft_searches:group.filter(r=>r.mode!=='bridge').length,
      search_ms:quantile(group.filter(r=>r.mode==='search').map(r=>+r.elapsed_ms)),
      followup_ms:quantile(group.filter(r=>r.mode==='bridge').map(r=>+r.elapsed_ms)),
      total_ms:+group.reduce((s,r)=>s+Number(r.elapsed_ms),0).toFixed(3)});
    assert.ok(final.length>0);
    if(dataset==='recorded') {
      console.log('Start of file vs published GPS TOW (ns)', Math.round((Number(group[0].tow)-41542.21475090219)*1e9));
      console.log('Real file bytes',group[0].file_bytes);
    }
  }
  write('burst-summary',rows);
  assert.ok(rows.every(row=>row.fixes===row.epochs&&row.reduction>=100&&row.final_p50_m<10));
}
if(existsSync(file('clock-trials'))) {
  const data=load('clock-trials');
  const rows=[];
  for(const group of Map.groupBy(data,r=>r.dataset+'-'+r.plan).values()) {
    const {dataset,plan}=group[0];
    const valid=group.filter(r=>r.result_time_ms!=='');
    const candidates=valid.filter(r=>r.candidate_time_ms);
    const anchors=valid.filter(r=>r.decision==='anchor');
    const correct=anchors.filter(r=>Math.abs(Number(r.result_time_ms))<.5);
    rows.push({dataset,plan,total:group.length,initial_fixes:valid.length,anchors:anchors.length,
      within_half_ms:correct.length,wrong:anchors.length-correct.length,
      proposals:candidates.length,pre_guard_wrong:candidates.filter(r=>Math.abs(Number(r.candidate_time_ms))>=.5).length,
      tied:candidates.filter(r=>Number(r.tied_maxima)>1).length,
      local_gap_p50:quantile(anchors.map(r=>Number(r.local_margin??0))),
      free_p50_m:quantile(valid.map(r=>+r.free_error_m)),result_p50_m:quantile(valid.map(r=>+r.result_error_m)),
      result_p95_m:quantile(valid.map(r=>+r.result_error_m),.95)});
  }
  write('clock-summary',rows);
  for(const [name,group] of Map.groupBy(rows,r=>r.plan)) {
    const counts=['total','anchors','within_half_ms','wrong','tied','pre_guard_wrong'].map(k=>group.reduce((s,r)=>s+r[k],0));
    console.log(name,'total, anchored, within half ms, wrong, tied, pre-guard wrong',counts);
  }
  assert.ok(rows.filter(r=>r.plan==='permuted').every(r=>!r.anchors));
  if (data[0].candidate_time_ms !== undefined) {
    assert.equal(rows.length, 15);
    assert.ok(rows.every(r=>r.total===16 && r.wrong===0));
    assert.ok(rows.filter(r=>r.plan==='staggered').every(r=>r.anchors>=14));
    assert.ok(data.filter(r=>Number(r.tied_maxima)>1).every(r=>r.decision==='fallback'));
  }
}
