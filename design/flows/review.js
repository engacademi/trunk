// Shared light-canvas comparison for offline desktop and website review specimens.
const ReviewCanvas = (() => {
  const oldColor = "#7956a1",
    newColor = "#187b56";
  const clamp = (number, min, max) => Math.max(min, Math.min(max, number));
  const norm = (v) => Math.hypot(...v) || 1;
  const esc = (text) =>
    String(text).replace(
      /[&<>"']/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[c],
    );
  function limits(points) {
    const min = points[0].slice(),
      max = points[0].slice();
    for (const point of points)
      for (let i = 0; i < min.length; i++) {
        min[i] = Math.min(min[i], point[i]);
        max[i] = Math.max(max[i], point[i]);
      }
    return {
      center: min.map((v, i) => (v + max[i]) / 2),
      size: max.map((v, i) => v - min[i]),
    };
  }
  function objScene(raw) {
    const vertices = [],
      objects = new Map();
    let group = "Model";
    for (const line of raw.split(/\r?\n/)) {
      const [key, ...parts] = line.trim().split(/\s+/);
      if (key === "v") vertices.push(parts.slice(0, 3).map(Number));
      if (key === "g" || key === "o") group = parts.join(" ");
      if (key !== "f") continue;
      const polygon = parts.map((part) => {
        const n = Number(part.split("/")[0]);
        return vertices[n < 0 ? vertices.length + n : n - 1];
      });
      if (!objects.has(group))
        objects.set(group, { id: group, triangles: [], edges: new Map() });
      const object = objects.get(group);
      for (let j = 1; j < polygon.length - 1; j++) {
        const pts = [polygon[0], polygon[j], polygon[j + 1]];
        const [a, b, c] = pts,
          u = b.map((v, i) => v - a[i]),
          v = c.map((value, i) => value - a[i]);
        let n = [
          u[1] * v[2] - u[2] * v[1],
          u[2] * v[0] - u[0] * v[2],
          u[0] * v[1] - u[1] * v[0],
        ];
        const magnitude = norm(n);
        n = n.map((x) => x / magnitude);
        object.triangles.push({ pts, n });
        for (let k = 0; k < 3; k++) {
          const from = pts[k],
            to = pts[(k + 1) % 3],
            edgeId = [from.join(","), to.join(",")].sort().join("|");
          const edge = object.edges.get(edgeId);
          if (edge) edge.normals.push(n);
          else
            object.edges.set(edgeId, { key: edgeId, from, to, normals: [n] });
        }
      }
    }
    for (const o of objects.values()) {
      const points = o.triangles.flatMap((t) => t.pts);
      o.bounds = limits(points);
      o.signature = JSON.stringify(points);
      o.label = o.id.replace(/[_-]/g, " ");
      // This shipped fixture's bore is coaxial with Z and declares millimetres.
      if (o.id === "Bore" && /^#.*millimetres/im.test(raw))
        o.diameter =
          Math.round(
            Math.min(...points.map((p) => Math.hypot(p[0], p[1]))) * 20,
          ) / 10;
      o.outline = [...o.edges.values()].filter(
        (e) =>
          e.normals.length !== 2 ||
          Math.abs(
            e.normals[0].reduce((d, x, i) => d + x * e.normals[1][i], 0),
          ) < 0.96,
      );
    }
    return { objects, bounds: limits(vertices) };
  }
  function plotLine(ctx, points, color, width = 1, dash = []) {
    if (!points.length) return;
    ctx.beginPath();
    points.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.setLineDash(dash);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  function drawModel(
    ctx,
    scene,
    project,
    selected,
    outlineOnly,
    color,
    selectedIds,
    dashed,
  ) {
    if (!outlineOnly) shadeMesh(ctx, scene, project, selected);
    for (const o of scene.objects.values())
      if (selectedIds.has(o.id)) {
        for (const e of o.changeEdges)
          plotLine(
            ctx,
            [project(e.from), project(e.to)],
            color,
            selected === o.id ? 2.5 : 1.7,
            dashed ? [5, 3] : [],
          );
      }
  }

  let cachedModels;
  function models() {
    if (cachedModels) return cachedModels;
    cachedModels = reviewSpecimens.map((s) => objScene(s.obj));
    cachedModels.forEach((scene, i) => {
      for (const obj of scene.objects.values()) {
        const other = cachedModels[1 - i].objects.get(obj.id),
          keys = new Set(other?.outline.map((e) => e.key));
        const changed = obj.outline.filter((e) => !keys.has(e.key));
        obj.changeEdges = changed.length ? changed : obj.outline;
      }
    });
    return cachedModels;
  }
  function changes(pair, kind) {
    const ids = [...new Set(pair.flatMap((s) => [...s.objects.keys()]))];
    return ids.flatMap((id) => {
      const a = pair[0].objects.get(id),
        b = pair[1].objects.get(id);
      if (a && b && a.signature === b.signature) return [];
      const label = (b || a).label;
      const row = (property, detail) => ({ id, key: JSON.stringify([id, property]), label: property ? label + " · " + property : label, detail });
      if (!a || !b) return [row("", a ? "Removed" : "Added")];
      if (kind === "circuit") {
        const keys = new Set([...Object.keys(a.fields), ...Object.keys(b.fields)]);
        return Array.from(keys).filter(key => a.fields[key] !== b.fields[key]).map(key =>
          row(key, (a.fields[key] ?? "—") + " → " + (b.fields[key] ?? "—")));
      }
      const records = [];
      if (a.diameter !== undefined && b.diameter !== undefined && a.diameter !== b.diameter)
        records.push(row("Diameter", a.diameter + " → " + b.diameter + " mm"));
      for (let i = 0; i < 3; i++) {
        const axis = ["X", "Y", "Z"][i];
        for (const [type, field] of [["span", "size"], ["center", "center"]]) {
          const start = a.bounds[field][i], end = b.bounds[field][i];
          if (Math.abs(end - start) > .0001)
            records.push(row(axis + " " + type, Number(start.toFixed(3)) + " → " + Number(end.toFixed(3)) + " mm"));
        }
      }
      return records.length ? records : [row("", "Surface changed")];
    });
  }
  function mount(
    container,
    kind,
    { branches = ["main", "wide-bore"], reverse = false, circuits } = {},
  ) {
    let pair =
      kind === "geometry"
        ? models()
        : (circuits || reviewSpecimens.map((s) => s.circuit)).map(circuitScene);
    if (reverse) pair = [...pair].reverse();
    const deltas = changes(pair, kind),
      changed = new Set(deltas.map((d) => d.id));
    const full = limits(
      pair.flatMap((s) => [
        s.bounds.center.map((x, i) => x - s.bounds.size[i] / 2),
        s.bounds.center.map((x, i) => x + s.bounds.size[i] / 2),
      ]),
    );
    let center,
      zoom,
      panX,
      panY,
      yaw,
      pitch,
      selected, selectedRow,
      overlay = false,
      observer,
      frame = 0;
    let beforeFocus;
    function reset() {
      beforeFocus = null;
      center = full.center;
      zoom = 1;
      panX = 0;
      panY = 0;
      yaw = -1.02;
      pitch = 0.64;
      selected = selectedRow = null;
    }
    function leaveFocus() {
      if (!beforeFocus) return;
      ({ center, zoom, panX, panY, yaw, pitch } = beforeFocus);
      selected = selectedRow = null;
      beforeFocus = null;
      update();
    }
    function focus(key) {
      const delta = deltas.find(row => row.key === key);
      if (!delta) return;
      const id = delta.id;
      selectedRow = key;
      beforeFocus ??= { center, zoom, panX, panY, yaw, pitch };
      const objects = pair.map((s) => s.objects.get(id)).filter(Boolean);
      const box = limits(
        objects.flatMap((o) => [
          o.bounds.center.map((x, i) => x - o.bounds.size[i] / 2),
          o.bounds.center.map((x, i) => x + o.bounds.size[i] / 2),
        ]),
      );
      center = box.center;
      zoom = clamp(
        (Math.max(...full.size) / Math.max(1, ...box.size)) * 0.8,
        1.15,
        3,
      );
      panX = panY = 0;
      selected = id;
      update();
    }
    reset();
    function draw(canvas) {
      const box = canvas.getBoundingClientRect(),
        w = box.width,
        h = box.height;
      if (!w || !h) return;
      const dpr = Math.min(2, devicePixelRatio || 1);
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      const ctx = canvas.getContext("2d");
      ctx.scale(dpr, dpr);
      const m = kind === "geometry",
        side = Number(canvas.dataset.side);
      const scale =
        (m
          ? Math.min(
              w / (Math.hypot(...full.size.slice(0, 2)) * 1.08),
              h / (Math.max(...full.size) * 0.96),
            )
          : Math.min(w / (full.size[0] * 1.13), h / (full.size[1] * 1.28))) *
        zoom;
      const project = (p) => {
        const x = p[0] - center[0],
          y = p[1] - center[1];
        if (!m) return [w / 2 + x * scale + panX, h / 2 + y * scale + panY];
        const z = p[2] - center[2],
          u = -x * Math.sin(yaw) + y * Math.cos(yaw),
          v = x * Math.cos(yaw) + y * Math.sin(yaw);
        return [
          w / 2 + u * scale + panX,
          h / 2 + (v * Math.sin(pitch) - z * Math.cos(pitch)) * scale + panY,
          v * Math.cos(pitch) + z * Math.sin(pitch),
        ];
      };
      const emphasis = selected ? new Set([selected]) : new Set();
      const render = m ? drawModel : drawCircuit;
      if (overlay) {
        render(ctx, pair[0], project, selected, false, oldColor, changed, true);
        render(ctx, pair[1], project, selected, true, newColor, changed, false);
      } else
        render(
          ctx,
          pair[side],
          project,
          selected,
          false,
          side ? newColor : oldColor,
          emphasis,
          false,
        );
      canvas.dataset.camera = [zoom, yaw, pitch, panX, panY, ...center]
        .map((x) => x.toFixed(2))
        .join(",");
    }
    function update() {
      container
        .querySelectorAll("[data-delta]")
        .forEach((b) =>
          b.setAttribute("aria-pressed", String(selectedRow === b.dataset.delta)),
        );
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() =>
        container.querySelectorAll(".review-pane").forEach(draw),
      );
    }
    const label = kind === "geometry" ? "Flange geometry" : "Circuit diagram";
    container.innerHTML =
      '<div class="review-stage"><div class="review-tools"><strong>' +
      label +
      "</strong>" +
      '<div class="review-modes" aria-label="Comparison mode"><button type="button" data-mode="split">Side by side</button>' +
      '<button type="button" data-mode="overlay">Overlay</button></div></div><div class="review-glass"></div>' +
      '<div class="camera-tools"><small>' +
      (kind === "geometry"
        ? "Drag to orbit · Shift-drag to pan"
        : "Drag to pan") +
      " · Scroll to zoom</small>" +
      '<button type="button" data-camera="out" aria-label="Zoom out">−</button><button type="button" data-camera="in" aria-label="Zoom in">+</button>' +
      '<button type="button" data-camera="fit">Fit</button></div>' +
      '<h3 class="change-heading">Differences <span>' +
      deltas.length +
      "</span></h3>" +
      deltas
        .map(
          (d) =>
            '<button type="button" class="change-item" data-delta="' +
            esc(d.key) +
            '">' +
            esc(d.label) +
            "<span>" +
            esc(d.detail) +
            " ↗</span></button>",
        )
        .join("") +
      "</div>";
    const glass = container.querySelector(".review-glass");
    function panes() {
      observer?.disconnect();
      const token = (i) =>
        '<b class="' +
        (i ? "new-key" : "old-key") +
        '"></b>' +
        esc(branches[i]);
      glass.classList.toggle("over", overlay);
      glass.innerHTML = (overlay ? [0] : [0, 1])
        .map(
          (i) =>
            '<section><div class="review-caption">' +
            (overlay ? token(0) + token(1) : token(i)) +
            '</div><canvas tabindex="0" class="review-pane" data-side="' +
            i +
            '" aria-label="' +
            label +
            " · " +
            esc(overlay ? "overlay" : branches[i]) +
            '"></canvas></section>',
        )
        .join("");
      container
        .querySelectorAll("[data-mode]")
        .forEach((b) =>
          b.setAttribute(
            "aria-pressed",
            String((b.dataset.mode === "overlay") === overlay),
          ),
        );
      observer = new ResizeObserver(update);
      glass.querySelectorAll("canvas").forEach((c) => {
        let drag;
        observer.observe(c);
        c.addEventListener("pointerdown", (e) => {
          if (drag || e.button > 2) return;
          e.preventDefault();
          c.focus();
          c.setPointerCapture(e.pointerId);
          drag = {
            id: e.pointerId,
            startX: e.clientX,
            startY: e.clientY,
            moved: false,
            x: e.clientX,
            y: e.clientY,
            pan: e.shiftKey || e.button !== 0 || kind !== "geometry",
          };
        });
        c.addEventListener("pointermove", (e) => {
          if (!drag || drag.id !== e.pointerId) return;
          drag.moved ||= Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) > 4;
          const dx = e.clientX - drag.x,
            dy = e.clientY - drag.y;
          if (drag.pan) {
            panX += dx;
            panY += dy;
          } else {
            yaw -= dx * 0.011;
            pitch = clamp(pitch + dy * 0.011, -1.5, 1.5);
          }
          drag.x = e.clientX;
          drag.y = e.clientY;
          update();
        });
        c.addEventListener("pointerup", (e) => {
          if (!selected || !drag || e.pointerId !== drag.id || drag.moved || e.button !== 0) return;
          const rect = c.getBoundingClientRect();
          const x = Math.floor((e.clientX - rect.left) * c.width / rect.width);
          const y = Math.floor((e.clientY - rect.top) * c.height / rect.height);
          if (x < 0 || y < 0 || x >= c.width || y >= c.height) return;
          const rgba = c.getContext("2d").getImageData(x - 2, y - 2, 5, 5).data;
          if (!rgba.some((value, i) => i % 4 === 3 && value > 0)) {
            leaveFocus();
          }
        });
        c.addEventListener("lostpointercapture", () => {
          drag = null;
        });
        c.addEventListener("contextmenu", (e) => e.preventDefault());
        c.addEventListener(
          "wheel",
          (e) => {
            e.preventDefault();
            zoom = clamp(zoom * Math.exp(-e.deltaY * 0.0013), 0.25, 9);
            update();
          },
          { passive: false },
        );
        c.addEventListener("keydown", (e) => {
          if (e.key === "Escape" && selected) {
            leaveFocus();
            return;
          }
          const move = {
            ArrowLeft: [-18, 0],
            ArrowRight: [18, 0],
            ArrowUp: [0, -18],
            ArrowDown: [0, 18],
          }[e.key];
          if (!move) return;
          e.preventDefault();
          if (kind === "geometry" && !e.shiftKey) {
            yaw += move[0] * 0.012;
            pitch = clamp(pitch + move[1] * 0.012, -1.5, 1.5);
          } else {
            panX += move[0];
            panY += move[1];
          }
          update();
        });
      });
      update();
    }
    function click(e) {
      const btn = e.target.closest("button");
      if (!btn) return;
      if (btn.dataset.delta) focus(btn.dataset.delta);
      else if (btn.dataset.mode) {
        overlay = btn.dataset.mode === "overlay";
        panes();
      } else if (btn.dataset.camera) {
        if (btn.dataset.camera === "fit") reset();
        else
          zoom = clamp(
            zoom * (btn.dataset.camera === "in" ? 1.25 : 0.8),
            0.25,
            9,
          );
        update();
      }
    }
    function backgroundClick(e) {
      if (!selected || e.target.closest("button, a, input, select, label, canvas, summary, [role=dialog]")) return;
      if (e.target.matches("#content, .review-stage, .change-heading, .merge-foot, .camera-tools")) {
        leaveFocus();
      }
    }
    document.addEventListener("click", backgroundClick);
    container.addEventListener("click", click);
    panes();
    document.fonts.ready.then(() => {
      if (container.isConnected) update();
    });
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      document.removeEventListener("click", backgroundClick);
      container.removeEventListener("click", click);
    };
  }
  return { mount };
})();
