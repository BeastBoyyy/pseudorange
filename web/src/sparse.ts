import type { BurstPoint, ReceiverMessage } from './protocol';

const field = (id:string) => document.getElementById(id)!;
const save = field('csv') as HTMLButtonElement;
const plot = field('track-map') as HTMLCanvasElement;
const points: BurstPoint[] = [];
let fixes = 0;
let pending = 0;
const compare = field('show-free') as HTMLInputElement;
compare.addEventListener('change',draw);

function clockPlot(data:number[]) {
  const canvas = field('clock-profile') as HTMLCanvasElement;
  const ctx = canvas.getContext('2d')!;
  const {width,height} = canvas;
  const x = (s:number) => 12 + (s+80)*(width-24)/160;
  const y = (v:number) => 9 + (1-v)*(height-18)/1.2;
  ctx.clearRect(0,0,width,height);
  if (!data.length) {
    ctx.fillStyle='#a2b7c9';
    ctx.font='16px Consolas, monospace';
    ctx.textAlign='center';
    ctx.fillText('No clock measurements',width/2,height/2);
    return;
  }
  ctx.strokeStyle='#334957';
  for (const level of [0,.3,.6,.9]) {
    ctx.beginPath(); ctx.moveTo(10,y(level)); ctx.lineTo(width-10,y(level)); ctx.stroke();
  }
  const [accepted,shift,score] = data;
  ctx.beginPath();
  for (let i=4; i<data.length; i+=2) ctx.lineTo(x(data[i]), y(data[i+1]));
  ctx.strokeStyle=accepted?'#66e6dd':'#f3bc70';
  ctx.lineWidth=2;
  ctx.stroke();
  ctx.fillStyle='#f3bc70';
  ctx.beginPath(); ctx.arc(x(shift),y(score),5,0,2*Math.PI); ctx.fill();
  ctx.lineWidth=1;
}

export function clearSparse() {
  clockPlot([]);
  points.length = fixes = 0;
  save.disabled = true;
  for (const name of ['bytes','share','anchor','confidence']) field(name).textContent = '—';
  field('coverage').textContent = 'Ready';
  draw();
}

export function updateSparse(message: Extract<ReceiverMessage,{type:'burst'}>) {
  const { point, bytes, total, windows, calibration } = message;
  if (calibration.length && !fixes) clockPlot(calibration);
  points.push(point);
  if (point.fix) fixes++;
  save.disabled = !fixes;
  field('coverage').textContent = `${fixes} / ${windows} fixes`;
  field('bytes').textContent = `${(bytes/1e6).toFixed(3)} MB`;
  field('share').textContent = (100 * bytes / total).toFixed(3) + '%';
  const [accepted,shift,score] = calibration;
  field('anchor').textContent = accepted ? `${shift > 0 ? '+' : ''}${shift} ms` : calibration.length ? 'Rejected' : 'Unavailable';
  field('confidence').textContent = calibration.length ? score.toFixed(3) : '—';
  if (!pending) pending = requestAnimationFrame(() => {pending = 0; draw();});
}

save.addEventListener('click', () => {
  const rows = points.map(({second,fix,before}) =>
    [second,fix?.week,fix?.tow,fix?.lat,fix?.lon,fix?.alt,...(fix?.ecef ?? [null,null,null]),...(before.length ? before : [null,null,null])].join(','));
  const header = 'seconds,week,tow,latitude,longitude,height_m,x_m,y_m,z_m,free_x_m,free_y_m,free_z_m';
  const url = URL.createObjectURL(new Blob([[header,...rows].join('\n')],{type:'text/csv'}));
  const link = document.createElement('a');
  link.download = 'pseudorange-trajectory.csv';
  link.href = url;
  link.click();
  setTimeout(()=>URL.revokeObjectURL(url),1000);
});

function draw() {
  const ctx = plot.getContext('2d')!;
  const w = plot.width, h = plot.height;
  ctx.clearRect(0,0,w,h);
  const start = points.find(p=>p.fix)?.fix;
  ctx.font = '17px Consolas, monospace';
  ctx.fillStyle = '#a2b7c9';
  ctx.textAlign = 'center';
  if (!start) {
    ctx.fillText('Waiting for the first position',w/2,h/2);
    return;
  }
  const lat = start.lat * Math.PI / 180, lon = start.lon * Math.PI / 180;
  function project(xyz:number[]) {
    const [x,y,z] = xyz.map((v,i)=>v-start!.ecef[i]);
    return [-Math.sin(lon)*x + Math.cos(lon)*y,
      -Math.sin(lat)*(Math.cos(lon)*x+Math.sin(lon)*y) + Math.cos(lat)*z];
  }
  const track = points.filter(p=>p.fix).map(p=>({t:p.second, now:project(p.fix!.ecef), before:project(p.before)}));
  let minX=0, maxX=0, minY=0, maxY=0;
  const layers = compare.checked ? (['before','now'] as const) : (['now'] as const);
  for (const item of track) {
    for (const key of layers) {
      const [x,y] = item[key];
      minX=Math.min(minX,x); maxX=Math.max(maxX,x);
      minY=Math.min(minY,y); maxY=Math.max(maxY,y);
    }
  }
  const scale = Math.min((w-160)/Math.max(10,maxX-minX),(h-90)/Math.max(10,maxY-minY));
  const X=(x:number)=>w/2+scale*(x-(minX+maxX)/2);
  const Y=(y:number)=>h/2-scale*(y-(minY+maxY)/2);
  const step=10**Math.ceil(Math.log10(60/scale));
  const grid=step*scale>350?step/5:step*scale>165?step/2:step;
  ctx.strokeStyle='#243947';
  for(let x=Math.ceil(((minX+maxX)/2-(w/2-75)/scale)/grid)*grid; X(x)<w-40;x+=grid) {
    ctx.beginPath(); ctx.moveTo(X(x),16); ctx.lineTo(X(x),h-36); ctx.stroke();
    ctx.fillText(x.toFixed(0)+' E', X(x),h-10);
  }
  for(let y=Math.ceil(((minY+maxY)/2-(h/2-46)/scale)/grid)*grid; Y(y)>16;y+=grid) {
    ctx.beginPath(); ctx.moveTo(66,Y(y)); ctx.lineTo(w-16,Y(y)); ctx.stroke();
    ctx.fillText(y.toFixed(0)+' N',34,Y(y)+5);
  }
  for(const key of layers) {
    const color=key==='now'?'#66e6dd':'#f3bc70';
    ctx.strokeStyle=color; ctx.fillStyle=color;
    ctx.lineWidth=key==='now'?2.6:1.2;
    ctx.beginPath();
    let last=-2;
    for(const p of track) {
      const [x,y]=p[key];
      if(p.t===last+1) ctx.lineTo(X(x),Y(y)); else ctx.moveTo(X(x),Y(y));
      last=p.t;
    }
    ctx.globalAlpha=key==='now' ? .9 : .45; ctx.stroke(); ctx.globalAlpha=1;
    for(const p of track) {
      const [x,y]=p[key];
      ctx.beginPath(); ctx.arc(X(x),Y(y),key==='now'?5:3,0,Math.PI*2); ctx.fill();
    }
  }
  const [x,y]=track.at(-1)!.now;
  ctx.beginPath(); ctx.arc(X(x),Y(y),10,0,Math.PI*2); ctx.stroke();
  ctx.lineWidth=1;
}
