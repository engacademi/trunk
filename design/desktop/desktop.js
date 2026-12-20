const tips = { main: "7bc2af1", source: "a49d8c2" };
const mainData = {
  name: "main",
  id: tips.main,
  bore: 26,
  peak: 0.12,
  size: "218 KB",
  image: "assets/flange-main.png",
};
const newData = {
  id: tips.source,
  bore: 38,
  peak: 0.17,
  size: "225 KB",
  image: "assets/flange-wide-bore.png",
};
const comparison = document.querySelector("#comparison");
const sourcePicker = document.querySelector("#source");
const dialog = document.querySelector("#action");
const content = document.querySelector("#dialog-content");
const confirmAction = document.querySelector("#confirm");
const cancel = document.querySelector("#cancel");
let previousView = "compare";
let actionKind = "";
const getSource = () => sourcePicker.value;
function resultChart(canvas, peak, accent) {
  const { width, height } = canvas.getBoundingClientRect();
  const pixelRatio = devicePixelRatio || 1;
  canvas.width = Math.round(width * pixelRatio);
  canvas.height = Math.round(height * pixelRatio);
  const ctx = canvas.getContext("2d");
  ctx.scale(pixelRatio, pixelRatio);
  const left = width > 240 ? 55 : 41,
    right = 16,
    top = 22,
    bottom = 38;
  const w = width - left - right,
    h = height - top - bottom;
  const x = (value) => left + (value / 2) * w;
  const y = (value) => top + (1 - value / 0.2) * h;
  ctx.font = '10px Podkova, serif';
  ctx.lineWidth = 1;
  const line = (x1, y1, x2, y2, color) => {
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.strokeStyle = color;
    ctx.stroke();
  };
  ctx.fillStyle = "#435847";
  for (let i = 0; i <= 4; i++) {
    const value = i * 0.05;
    line(left, y(value), width - right, y(value), "#bfccbd");
    ctx.textAlign = "right";
    ctx.fillText(value.toFixed(2), left - 7, y(value) + 3);
  }
  const xTicks = width > 240 ? [0, 0.5, 1, 1.5, 2] : [0, 1, 2];
  for (const value of xTicks) {
    line(x(value), top, x(value), y(0), "#ccd8c8");
    ctx.textAlign = "center";
    ctx.fillText(String(value), x(value), y(0) + 14);
  }
  ctx.textAlign = "center";
  ctx.fillText("Load (kN)", left + w / 2, height - 6);
  ctx.save();
  ctx.translate(12, top + h / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText("Displacement (mm)", 0, 0);
  ctx.restore();
  const points = Array.from({ length: 9 }, (_, i) => [
    x(i / 4),
    y((peak * i) / 8),
  ]);
  ctx.beginPath();
  ctx.moveTo(points[0][0], y(0));
  points.forEach(([px, py]) => ctx.lineTo(px, py));
  ctx.lineTo(x(2), y(0));
  ctx.closePath();
  const gradient = ctx.createLinearGradient(0, top, 0, y(0));
  gradient.addColorStop(0, accent + "45");
  gradient.addColorStop(1, accent + "05");
  ctx.fillStyle = gradient;
  ctx.fill();
  ctx.beginPath();
  ctx.lineWidth = 2.4;
  ctx.strokeStyle = accent;
  points.forEach(([px, py], i) =>
    i ? ctx.lineTo(px, py) : ctx.moveTo(px, py),
  );
  ctx.stroke();
  ctx.fillStyle = accent;
  for (const [px, py] of points) {
    ctx.beginPath();
    ctx.arc(px, py, 2.4, 0, Math.PI * 2);
    ctx.fill();
  }
}
function paint() {
  document
    .querySelectorAll(".chart")
    .forEach((canvas, index) =>
      resultChart(
        canvas,
        index ? newData.peak : mainData.peak,
        index ? "#397748" : "#7256a2",
      ),
    );
}
function render(view) {
  const newSide = { ...newData, name: getSource() };
  const config = {
    compare: {
      title: "Flange preview",
      path: "designs/flange.png",
      note: "Bore diameter",
      delta: "26 mm → 38 mm",
    },
    model: {
      title: "Model file",
      path: "designs/flange.step",
      note: "File size",
      delta: "218 KB → 225 KB",
    },
    results: {
      title: "Displacement under load",
      path: "results/load.csv",
      note: "At 2 kN",
      delta: "0.12 mm → 0.17 mm",
    },
  }[view];
  const pair = [mainData, newSide]
    .map((branch, i) => {
      const head =
        '<div class="scene-title"><i class="mark ' +
        (i ? "alt" : "") +
        '"></i>' +
        branch.name +
        "<code>" +
        branch.id +
        "</code></div>";
      let canvas;
      if (view === "compare")
        canvas =
          '<img src="' +
          branch.image +
          '" alt="Machined flange with a ' +
          branch.bore +
          ' millimetre central bore">';
      else if (view === "results")
        canvas =
          '<canvas class="chart" role="img" aria-label="Load versus displacement peaks at ' +
          branch.peak +
          ' millimetres at 2 kilonewtons"></canvas>';
      else
        canvas =
          '<div class="model-preview"><strong>STEP model</strong><code>' +
          branch.size +
          "</code></div>";
      return (
        '<section class="scene">' +
        head +
        '<div class="viewport">' +
        canvas +
        "</div></section>"
      );
    })
    .join("");
  comparison.innerHTML =
    '<header class="card-title"><h2>' +
    config.title +
    "</h2><code>" +
    config.path +
    '</code></header><div class="scenes">' +
    pair +
    '</div><div class="data-note"><span>' +
    config.note +
    "</span><strong>" +
    config.delta +
    "</strong></div>";
  document.querySelectorAll(".file").forEach((link) => {
    const selected = link.dataset.view === view;
    link.classList.toggle("active", selected);
    if (selected) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });
  paint();
}
function openDialog(kind) {
  actionKind = kind;
  confirmAction.hidden = false;
  cancel.textContent = "Cancel";
  if (kind === "merge") {
    content.innerHTML =
      '<h2>Merge into main?</h2><div class="review-pair"><b>' +
      getSource() +
      '</b><i>→</i><b>main</b></div><ul class="manifest"><li>designs/flange.png<small>Modified</small></li><li>designs/flange.step<small>Modified</small></li><li>results/load.csv<small>Modified</small></li></ul><p class="review-ids">Reviewed heads &nbsp;' +
      tips.source +
      " → " +
      tips.main +
      "</p>";
    confirmAction.textContent = "Merge into main";
  } else {
    const push = kind === "push";
    content.innerHTML =
      "<h2>" +
      (push ? "Push main?" : "Pull main?") +
      "</h2><p>" +
      (push
        ? "Upload committed revisions from this checkout to the linked project."
        : "Download revisions from the linked project into this checkout.") +
      '</p><div class="review-pair"><b>' +
      (push ? "Local main" : "Project main") +
      "</b><i>→</i><b>" +
      (push ? "Project main" : "Local main") +
      "</b></div>";
    confirmAction.textContent = push ? "Push" : "Pull";
  }
  if (!dialog.open) dialog.showModal();
}
function route() {
  const selected = location.hash.slice(1);
  if (selected === "merge") {
    render(previousView);
    openDialog("merge");
    return;
  }
  if (dialog.open) dialog.close();
  previousView = ["results", "model"].includes(selected) ? selected : "compare";
  render(previousView);
}
document.querySelector("#review").addEventListener("click", () => {
  location.hash = "merge";
});
sourcePicker.addEventListener("change", () => render(previousView));
document
  .querySelectorAll("[data-sync]")
  .forEach((button) =>
    button.addEventListener("click", () => openDialog(button.dataset.sync)),
  );
dialog.addEventListener("close", () => {
  if (location.hash === "#merge") location.hash = previousView;
});
confirmAction.addEventListener("click", () => {
  content.innerHTML =
    "<h2>Interface preview</h2><p>This prototype shows the " +
    actionKind +
    " workflow. Open Trunk to apply it.</p>";
  confirmAction.hidden = true;
  cancel.textContent = "Close";
  cancel.focus();
});
window.addEventListener("hashchange", route);
new ResizeObserver(paint).observe(comparison);
document.fonts.ready.then(paint);
route();
