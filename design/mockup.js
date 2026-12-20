/* Self-contained design specimen. All branch data and interactions stay in this page. */
const branches = {
  main: { id: "7bc2af1", capacitance: 10, message: "Record baseline filter" },
  "filter-tune": {
    id: "a49d8c2",
    capacitance: 22,
    message: "Lower the filter cutoff",
  },
};
let target = "main";
let source = "filter-tune";
const host = document.querySelector("#content");
const dialog = document.querySelector("dialog");
const beforeColor = "#7256a2";
const afterColor = "#397748";
const cutoff = (branch) =>
  1 / (2 * Math.PI * 10000 * branches[branch].capacitance * 1e-9);
const frequency = (branch) =>
  cutoff(branch) >= 1000
    ? (cutoff(branch) / 1000).toFixed(2) + " kHz"
    : Math.round(cutoff(branch)) + " Hz";

function canvasContext(canvas) {
  const { width, height } = canvas.getBoundingClientRect();
  const scale = window.devicePixelRatio || 1;
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const ctx = canvas.getContext("2d");
  ctx.scale(scale, scale);
  return { ctx, width, height };
}

function drawSchematic(canvas, branch, accent) {
  const { ctx, width, height } = canvasContext(canvas);
  for (let x = 10; x < width; x += 15) {
    for (let y = 10; y < height; y += 15) {
      ctx.fillStyle = "#c7d5bf";
      ctx.fillRect(x, y, 1, 1);
    }
  }
  const scale = Math.min((width - 12) / 372, (height - 6) / 185);
  ctx.translate((width - 372 * scale) / 2, (height - 185 * scale) / 2);
  ctx.scale(scale, scale);
  function line(points, color = "#425d48", lineWidth = 2) {
    ctx.beginPath();
    ctx.strokeStyle = color;
    ctx.lineWidth = lineWidth;
    points.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.stroke();
  }
  function label(value, x, y, color, font = "13px Podkova, serif") {
    ctx.fillStyle = color;
    ctx.font = font;
    ctx.fillText(value, x, y);
  }
  const rounded = (x, y, w, h, r, fill) => {
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, r);
    ctx.fillStyle = fill;
    ctx.fill();
  };
  rounded(197, 85, 118, 57, 5, branch === target ? "#ebe5f3" : "#e0edd4");
  line([
    [44, 73],
    [94, 73],
  ]);
  line([
    [94, 73],
    [99, 65],
    [105, 81],
    [111, 65],
    [117, 81],
    [123, 65],
    [129, 81],
    [135, 65],
    [141, 81],
    [147, 73],
  ]);
  line([
    [147, 73],
    [327, 73],
  ]);
  line([
    [215, 73],
    [215, 105],
  ]);
  line(
    [
      [202, 105],
      [228, 105],
    ],
    accent,
    2.8,
  );
  line(
    [
      [202, 112],
      [228, 112],
    ],
    accent,
    2.8,
  );
  line([
    [215, 112],
    [215, 158],
  ]);
  line([
    [201, 158],
    [229, 158],
  ]);
  line([
    [206, 164],
    [224, 164],
  ]);
  line([
    [211, 170],
    [219, 170],
  ]);
  for (const x of [44, 327]) {
    ctx.beginPath();
    ctx.arc(x, 73, 3.3, 0, 2 * Math.PI);
    ctx.fillStyle = "#f4f7ed";
    ctx.fill();
    ctx.strokeStyle = "#49634f";
    ctx.lineWidth = 2;
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.arc(215, 73, 3.8, 0, 2 * Math.PI);
  ctx.fillStyle = "#49634f";
  ctx.fill();
  label("VIN", 29, 58, "#536959", "11px Podkova, serif");
  label("VOUT", 310, 58, "#536959", "11px Podkova, serif");
  label("R1", 107, 37, "#253f2c");
  label("10 kΩ", 100, 54, "#536959");
  label("C1", 241, 108, accent);
  label(
    branches[branch].capacitance + " nF",
    241,
    129,
    accent,
    "bold 15px Podkova, serif",
  );
}

function drawPlot(canvas) {
  const { ctx, width, height } = canvasContext(canvas);
  const left = 48,
    right = 18,
    top = 16,
    bottom = 38;
  const w = width - left - right,
    h = height - top - bottom;
  const x = (f) => left + ((Math.log10(f) - 1) * w) / 4;
  const y = (gain) => top + ((2 - gain) * h) / 46;
  function line(x1, y1, x2, y2, color, dash = []) {
    ctx.beginPath();
    ctx.setLineDash(dash);
    ctx.strokeStyle = color;
    ctx.lineWidth = 1;
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  ctx.font = "11px Podkova, serif";
  for (const db of [0, -10, -20, -30, -40]) {
    line(left, y(db), width - right, y(db), "#c7d4c4");
    ctx.fillStyle = "#425745";
    ctx.textAlign = "right";
    ctx.fillText(db, left - 9, y(db) + 4);
  }
  const ticks = [
    [10, "10"],
    [100, "100"],
    [1000, "1k"],
    [10000, "10k"],
    [100000, "100k"],
  ];
  for (const [f, name] of ticks) {
    line(x(f), top, x(f), height - bottom, "#d0ddca");
    ctx.fillStyle = "#425745";
    ctx.textAlign = f === 100000 ? "right" : "center";
    ctx.fillText(name, x(f), height - bottom + 16);
  }
  ctx.textAlign = "center";
  ctx.fillText("Frequency (Hz)", left + w / 2, height - 4);
  ctx.save();
  ctx.translate(13, top + h / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText("Gain (dB)", 0, 0);
  ctx.restore();
  for (const [branch, color, dash] of [
    [target, beforeColor, [6, 4]],
    [source, afterColor, []],
  ]) {
    const fc = cutoff(branch);
    ctx.beginPath();
    ctx.strokeStyle = color;
    ctx.lineWidth = 2.6;
    ctx.setLineDash(dash);
    for (let i = 0; i <= 320; i++) {
      const f = 10 ** (1 + (4 * i) / 320),
        db = -10 * Math.log10(1 + (f / fc) ** 2);
      if (i === 0) ctx.moveTo(x(f), y(db));
      else ctx.lineTo(x(f), y(db));
    }
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(x(fc), y(-10 * Math.log10(2)), 3.8, 0, Math.PI * 2);
    ctx.fill();
  }
}

function tabs(view) {
  return (
    '<nav class="tabs" aria-label="Comparison view">' +
    ["design", "results"]
      .map(
        (id) =>
          '<a href="#' +
          id +
          '" class="' +
          (view === id ? "current" : "") +
          '"' +
          (view === id ? ' aria-current="page"' : "") +
          ">" +
          (id === "design" ? "Design" : "Results") +
          "</a>",
      )
      .join("") +
    "</nav>"
  );
}

function compare(view) {
  const isDesign = view === "design";
  const title = isDesign ? "Circuit comparison" : "Frequency response";
  const path = isDesign
    ? "designs/input-filter.cir"
    : "results/ac-response.csv";
  const headers =
    "<tr><th>Change</th><th>" + target + "</th><th>" + source + "</th></tr>";
  const values = isDesign
    ? [
        branches[target].capacitance + " nF",
        branches[source].capacitance + " nF",
      ]
    : [frequency(target), frequency(source)];
  const body = isDesign
    ? '<div class="pair board">' +
      [target, source]
        .map(
          (b, i) =>
            '<div class="pane"><div class="caption ' +
            (i ? "new" : "") +
            '"><i class="key"></i><b>' +
            b +
            "</b><small>" +
            (i ? "Source" : "Target") +
            '</small></div><canvas class="drawing" role="img" aria-label="RC low-pass filter with 10 kilohm resistor and ' +
            branches[b].capacitance +
            ' nanofarad capacitor"></canvas></div>',
        )
        .join("") +
      "</div>"
    : '<div class="board"><div class="series"><span><i class="key"></i><b>' +
      target +
      '</b> · dashed</span><span><i class="key new"></i><b>' +
      source +
      '</b> · solid</span><small>AC sweep · 10 Hz – 100 kHz</small></div><canvas class="plot" role="img" aria-label="First-order low-pass magnitude response. Cutoff shifts from ' +
      frequency(target) +
      " to " +
      frequency(source) +
      '"></canvas></div>';
  return (
    '<div class="card-title row"><div><h2>' +
    title +
    '</h2><div class="file-path">' +
    path +
    "</div></div>" +
    tabs(view) +
    "</div>" +
    body +
    "<table><thead>" +
    headers +
    "</thead><tbody><tr><td>" +
    (isDesign
      ? 'C1 <span class="sub">Capacitance</span>'
      : 'Cutoff <span class="sub">−3 dB</span>') +
    '</td><td class="cell-value">' +
    values[0] +
    '</td><td class="cell-value new">' +
    values[1] +
    '</td></tr></tbody></table><div class="card-foot"><p>1 design file · 1 result file</p><a href="#merge" class="primary">Review merge <span>→</span></a></div>'
  );
}

function review() {
  const from = branches[source],
    to = branches[target];
  return (
    '<div class="card-title row"><div><h2>Review merge</h2><div class="branch-tokens"><b class="token">' +
    source +
    '</b> into <b class="token">' +
    target +
    '</b></div></div><a class="back" href="#design">← Back to comparison</a></div>' +
    '<div class="review-banner"><span class="check">✓</span><div><strong>Ready to merge</strong><p>Both branches match the reviewed commits.</p></div></div>' +
    '<div class="review-body"><span class="eyebrow">Changes to ' +
    target +
    "</span>" +
    '<div class="review-file"><span class="file-mark">∿</span><div><strong>designs/input-filter.cir</strong><p>C1 capacitance · ' +
    to.capacitance +
    " nF → " +
    from.capacitance +
    ' nF</p></div><span class="tag">Modified</span></div>' +
    '<div class="review-file"><span class="file-mark">≋</span><div><strong>results/ac-response.csv</strong><p>Filter cutoff · ' +
    frequency(target) +
    " → " +
    frequency(source) +
    '</p></div><span class="tag">Modified</span></div></div>' +
    '<div class="card-foot"><p>Reviewed heads <code>' +
    to.id +
    "</code> ← <code>" +
    from.id +
    '</code></p><button class="primary" data-dialog="merge">Merge into ' +
    target +
    " <span>→</span></button></div>"
  );
}

function paint() {
  const view = location.hash.slice(1);
  if (view === "results") drawPlot(document.querySelector(".plot"));
  else if (view !== "merge")
    document
      .querySelectorAll(".drawing")
      .forEach((c, i) =>
        drawSchematic(c, i ? source : target, i ? afterColor : beforeColor),
      );
}
function render() {
  const view = ["results", "merge"].includes(location.hash.slice(1))
    ? location.hash.slice(1)
    : "design";
  host.classList.toggle("review", view === "merge");
  host.innerHTML = view === "merge" ? review() : compare(view);
  document.querySelectorAll("[data-file]").forEach((a) => {
    a.classList.toggle("active", a.dataset.file === view);
    if (a.dataset.file === view) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  });
  document.querySelectorAll(".branch-line").forEach((el, i) => {
    const name = i ? source : target;
    el.querySelector("b").textContent = name;
    el.querySelector("code").textContent = branches[name].id;
  });
  document.querySelector(".aside-note p").textContent =
    branches[source].message;
  document.querySelector(".aside-note code").textContent = branches[source].id;
  paint();
}
document.addEventListener("click", (event) => {
  const action = event.target.closest("[data-dialog]")?.dataset.dialog;
  if (!action) return;
  const content = {
    branches: [
      "Change branches",
      "Reverse the source and target in this two-branch example.",
    ],
    pull: [
      "Pull filter-tune",
      "Download the project’s filter-tune branch to the linked local checkout.",
    ],
    push: [
      "Push filter-tune",
      "Upload committed designs and results from local filter-tune to filter-tune in Instrument front end.",
    ],
    merge: [
      "Merge into " + target,
      "Apply the reviewed changes from " +
        source +
        " at " +
        branches[source].id +
        " to " +
        target +
        " at " +
        branches[target].id +
        ". A changed head requires a fresh comparison.",
    ],
  };
  document.querySelector("#dialog-title").textContent = content[action][0];
  document.querySelector("#dialog-body").textContent = content[action][1];
  const previous = dialog.querySelector(".swap");
  if (previous) previous.remove();
  if (action === "branches") {
    const swap = document.createElement("button");
    swap.className = "outline swap";
    swap.textContent = "Reverse branches";
    swap.onclick = () => {
      [target, source] = [source, target];
      render();
    };
    dialog.querySelector("form").append(swap);
  }
  dialog.showModal();
});
window.addEventListener("hashchange", render);
new ResizeObserver(paint).observe(host);
render();

document.fonts.ready.then(paint);
