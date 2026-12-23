// Revisions use the same drawing coordinates and scales on both sides.
function drawFigure(canvas) {
  const bounds = canvas.getBoundingClientRect();
  if (!bounds.width || !bounds.height) return;
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.round(bounds.width * ratio);
  canvas.height = Math.round(bounds.height * ratio);
  const ctx = canvas.getContext('2d');
  const scale = Math.min(canvas.width / 360, canvas.height / 190);
  ctx.translate((canvas.width - 360 * scale) / 2, (canvas.height - 190 * scale) / 2);
  ctx.scale(scale, scale);
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  const newer = canvas.dataset.side === 'new';
  const ink = '#304d3e';
  const accent = newer ? '#31714b' : '#715590';
  function line(points, color = ink, width = 2) {
    ctx.beginPath();
    points.forEach(([x, y], i) => i ? ctx.lineTo(x, y) : ctx.moveTo(x, y));
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.stroke();
  }
  function label(value, x, y, size = 13, color = ink, align = 'left') {
    ctx.font = '550 ' + size + 'px Podkova, serif';
    ctx.textAlign = align;
    ctx.fillStyle = color;
    ctx.fillText(value, x, y);
  }
  if (canvas.dataset.figure === 'circuit') {
    line([[28,77],[80,77],[85,67],[92,87],[99,67],[106,87],[113,67],[120,87],[127,77],[327,77]]);
    line([[213,77],[213,108]]);
    line([[201,108],[225,108]], accent, 2.5); line([[201,115],[225,115]],accent,2.5);
    line([[213,115],[213,144]]); line([[200,144],[226,144]]);
    line([[204,150],[222,150]]); line([[209,156],[217,156]]);
    for (const x of [28,213,327]) {
      ctx.beginPath(); ctx.arc(x,77,3.6,0,2*Math.PI); ctx.fillStyle = x===213?ink:'#f6f9f2'; ctx.fill();
      ctx.lineWidth=1.8; ctx.strokeStyle=ink; ctx.stroke();
    }
    label('VIN',22,64,12); label('VOUT',338,64,12,ink,'right');
    label('R1',103,43,15,ink,'center'); label('10 kΩ',103,58,13,ink,'center');
    label('C1',237,109,14,accent); label(newer?'22 nF':'10 nF',237,128,14,accent);
  } else if (canvas.dataset.figure === 'curves') {
    const left=54, right=337, top=19, bottom=149;
    for(let n=0;n<=4;n++) {
      const y=bottom-n*(bottom-top)/4;
      line([[left,y],[right,y]],'#c1d1c2',1);
      label((n*.05).toFixed(2),left-6,y+4,12,ink,'right');
    }
    for(let n=0;n<=4;n++){
      const x=left+n*(right-left)/4;line([[x,top],[x,bottom]],'#c9d7c8',1);
      label(n/2,x,bottom+16,12,ink,'center');
    }
    const peak=newer?.17:.12;
    const samples=Array.from({length:9},(_,n)=>[left+n*(right-left)/8,bottom-peak/.2*(bottom-top)*n/8]);
    line(samples,accent,2.8);
    samples.forEach(([x,y])=>{ctx.beginPath();ctx.arc(x,y,2.8,0,Math.PI*2);ctx.fillStyle=accent;ctx.fill();});
    label('Load (kN)',195,184,14,ink,'center');
    ctx.save();ctx.translate(12,88);ctx.rotate(-Math.PI/2);label('Displacement (mm)',0,0,13,ink,'center');ctx.restore();
  } else if (canvas.dataset.figure === 'timing') {
    const origin=64, pitch=34;
    for(let i=0;i<=8;i++) line([[origin+i*pitch,36],[origin+i*pitch,147]],'#c4d2c3',1);
    label('clk',45,66,13,ink,'right'); label('count',45,116,13,ink,'right');
    const edges=[[origin,73]];
    for(let i=0;i<8;i++){const x=origin+i*pitch; edges.push([x+pitch/2,73],[x+pitch/2,51],[x+pitch,51],[x+pitch,73]);} line(edges,ink,1.8);
    for(let i=0;i<4;i++){
      const x=origin+i*2*pitch;
      line([[x,112],[x+5,101],[x+2*pitch-5,101],[x+2*pitch,112],[x+2*pitch-5,123],[x+5,123],[x,112]],accent,1.6);
      label(newer?Math.max(0,i-1):i,x+pitch,117,15,accent,'center');
    }
    ctx.setLineDash([4,4]);line([[origin+3.5*pitch,32],[origin+3.5*pitch,146]],'#8a5a27',1.4);ctx.setLineDash([]);
    label('35 ns',origin+3.5*pitch,25,13,'#7b4924','center');
    for(let i=0;i<=4;i++) label(i*20,origin+2*i*pitch,162,12,ink,'center');
    label('Time (ns)',199,183,13,ink,'center');
  }
}
function paintFigures() { document.querySelectorAll('canvas[data-figure]').forEach(drawFigure); }
