// Offline result fixtures. Both revisions use the same controls and chart scales.
function mountSheets(root, revisions) {
  const columns = ["Height (mm)", "Section (mm²)"];
  const series = [26, 38].map((diameter) =>
    [11, 14, 17, 20, 23].map((height) => [
      height, Number((Math.PI * (26.53 ** 2 - (diameter / 2) ** 2)).toFixed(3)),
    ]),
  );
  const options = columns.map((name, i) => '<option value="' + i + '">' + name + "</option>").join("");
  root.innerHTML = '<section class="csv-panel"><header class="csv-tools"><strong>section.csv</strong>' +
    '<div class="review-modes"><button type="button" data-view="sheets" aria-pressed="false">Sheets</button><button type="button" data-view="chart" aria-pressed="true">Chart</button></div>' +
    '<label data-option>Style <select data-chart><option>Line</option><option>Scatter</option><option>Bar</option></select></label>' +
    '<label data-option>X <select data-x>' + options + '</select></label><label data-option>Y <select data-y>' + options + '</select></label></header>' +
    '<div class="csv-pair">' + revisions.map((revision, i) =>
      '<section class="csv-sheet"><h3><i class="' + (i ? 'new-key' : 'old-key') + '"></i>' + esc(revision) +
      '</h3><canvas aria-label="Plot for ' + esc(revision) + '"></canvas><div class="csv-scroll"><table aria-label="' + esc(revision) +
      ' spreadsheet"><thead><tr><td></td>' + columns.map((name, j) => '<th scope="col"><small>' + String.fromCharCode(65+j) + '</small> ' + name + '</th>').join('') +
      '</tr></thead><tbody>' + series[i].map((row, j) => '<tr><th scope="row">' + (j+2) + '</th>' + row.map((n) => '<td>' + n + '</td>').join('') + '</tr>').join('') +
      '</tbody></table></div></section>').join('') + '</div></section>';
  const xControl = root.querySelector('[data-x]'), yControl = root.querySelector('[data-y]'), chart = root.querySelector('[data-chart]');
  yControl.value = '1';
  let view = 'chart';
  function draw() {
    const x = +xControl.value, y = +yControl.value, all = series.flat();
    const range = (column, zero) => {
      const values = all.map(row => row[column]);
      let low = Math.min(...values), high = Math.max(...values);
      if (zero) { low = Math.min(0, low); high = Math.max(0, high); }
      const pad = ((high - low) || Math.abs(low) || 1) * 0.08;
      return [low - pad, high + pad];
    };
    const [xMin, xMax] = range(x, false), [yMin, yMax] = range(y, chart.value === 'Bar');
    root.querySelectorAll('canvas').forEach((canvas, side) => {
      canvas.hidden = view === 'sheets';
      if (canvas.hidden) return;
      const w = canvas.clientWidth, h = canvas.clientHeight;
      const ratio = Math.min(devicePixelRatio || 1, 2);
      canvas.width = Math.round(w * ratio); canvas.height = Math.round(h * ratio);
      const ctx = canvas.getContext('2d');
      ctx.scale(ratio, ratio);
      const left = 48, right = w - 14, top = 16, bottom = h - 28;
      const px = (val) => left + (right-left) * (val-xMin)/(xMax-xMin);
      const py = (val) => bottom - (bottom-top) * (val-yMin)/(yMax-yMin);
      const fmt = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });
      ctx.font = '12px Podkova, serif'; ctx.fillStyle = '#314d40';
      for (let tick = 0; tick <= 2; tick++) {
        const value = yMin+(yMax-yMin)*tick/2;
        ctx.strokeStyle = '#dbe5db'; ctx.beginPath(); ctx.moveTo(left,py(value)); ctx.lineTo(right,py(value)); ctx.stroke();
        ctx.textAlign = 'right'; ctx.fillText(fmt.format(value),left-5,py(value)+4);
        const vx = xMin+(xMax-xMin)*tick/2;
        ctx.textAlign = 'center'; ctx.fillText(fmt.format(vx),px(vx),bottom+15);
      }
      ctx.strokeStyle = ctx.fillStyle = side ? '#197452' : '#72539d';
      ctx.lineWidth = 2;
      const points = series[side].map(row => [px(row[x]),py(row[y])]);
      if (chart.value === 'Line') {
        ctx.beginPath(); points.forEach(([a,b],i) => i ? ctx.lineTo(a,b) : ctx.moveTo(a,b)); ctx.stroke();
      }
      points.forEach(([a,b]) => {
        if (chart.value === 'Bar') ctx.fillRect(a-4,b,8,py(0)-b);
        else {ctx.beginPath();ctx.arc(a,b,3,0,Math.PI*2);ctx.fill();}
      });
    });
  }
  function switchView(event) {
    const btn = event.target.closest('button[data-view]');
    if (!btn) return;
    view = btn.dataset.view;
    root.querySelectorAll('[data-view]').forEach(b => b.setAttribute('aria-pressed', String(b.dataset.view === view)));
    root.querySelectorAll('[data-option]').forEach(label => label.hidden = view === 'sheets');
    root.querySelectorAll('.csv-scroll').forEach(grid => grid.hidden = view === 'chart');
    draw();
  }
  root.querySelectorAll('.csv-scroll').forEach(grid => grid.hidden = true);
  root.addEventListener('click', switchView);
  root.addEventListener('change', draw);
  const observer = new ResizeObserver(draw);
  observer.observe(root);
  draw();
  return () => { observer.disconnect(); root.removeEventListener('change', draw); root.removeEventListener('click', switchView); };
}
