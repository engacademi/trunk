// Object identities, values and pin connectivity are read from each EASIM design.
function circuitScene(record) {
  const objects = new Map(),
    locations = [];
  const dimensions = { capacitor: "F", resistor: "Ω", inductor: "H" };
  for (const n of record.design.nodes) {
    const p = n.params,
      [x, y] = [n.position.x, n.position.y],
      device = p.device;
    const raw = p.values.value;
    const value =
      raw === undefined
        ? ""
        : String(raw).replace("u", "µ") + (dimensions[device] || "");
    const angle = ((p.rotation || 0) * Math.PI) / 180;
    const o = {
      id: n.id,
      label: p.reference,
      device,
      value,
      angle,
      x,
      y,
      fields: {
        Device: device, Reference: p.reference, Position: x + ", " + y,
        Rotation: (p.rotation || 0) + "°", Mirrored: p.mirrored ? "Yes" : "No",
        Net: p.netLabel || "", Model: p.model?.name || (typeof p.model === "string" ? p.model : ""),
        ...Object.fromEntries(Object.entries(p.values || {}).map(([key, item]) => {
          const property = key === "value" ? ({capacitor:"Capacitance",resistor:"Resistance",inductor:"Inductance"}[device] || "Value") : key;
          return [property, key === "value" ? value : String(item)];
        })),
      },
      signature: JSON.stringify(n),
      bounds: { center: [x, y], size: [80, 65] },
    };
    o.port = (port) => {
      if (device === "ground") return [x, y - 15];
      const sign = port === "p" ? -1 : 1;
      return [x + Math.cos(angle) * 32 * sign, y + Math.sin(angle) * 32 * sign];
    };
    objects.set(n.id, o);
    locations.push([x - 60, y - 42], [x + 60, y + 42]);
  }
  for (const e of record.design.edges) {
    const from = objects.get(e.from),
      to = objects.get(e.to);
    if (!from || !to) continue;
    const a = from.port(e.output),
      b = to.port(e.input);
    const bend = Math.abs(from.angle) > 0.5 ? [a[0], b[1]] : [b[0], a[1]];
    const corners = [a, bend, b],
      min = a.map((v, i) => Math.min(v, b[i])),
      max = a.map((v, i) => Math.max(v, b[i]));
    objects.set(e.id, {
      id: e.id,
      label: e.id,
      wire: corners,
      fields: {
        From: from.label + "." + e.output, To: to.label + "." + e.input,
        Path: corners.map(pt => pt.join(", ")).join(" → "),
      },
      signature: JSON.stringify([e, corners]),
      bounds: {
        center: min.map((v, i) => (v + max[i]) / 2),
        size: max.map((v, i) => v - min[i]),
      },
    });
  }
  const min = [0, 1].map((i) => Math.min(...locations.map((p) => p[i]))),
    max = [0, 1].map((i) => Math.max(...locations.map((p) => p[i])));
  return {
    objects,
    bounds: {
      center: min.map((v, i) => (v + max[i]) / 2),
      size: max.map((v, i) => v - min[i]),
    },
  };
}
function drawCircuit(
  ctx,
  scene,
  project,
  selected,
  outlineOnly,
  color,
  ids,
  dashed,
) {
  function line(points, tone, width, dash = []) {
    ctx.beginPath();
    points
      .map(project)
      .forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.lineWidth = width;
    ctx.strokeStyle = tone;
    ctx.setLineDash(dash);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  for (const o of scene.objects.values())
    if (o.wire && (!outlineOnly || ids.has(o.id))) {
      line(
        o.wire,
        ids.has(o.id) ? color : "#637e6d",
        ids.has(o.id) ? 2.4 : 1.5,
      );
    }
  for (const o of scene.objects.values()) {
    if (o.wire || (outlineOnly && !ids.has(o.id))) continue;
    const tone = ids.has(o.id) ? color : "#314d40",
      c = Math.cos(o.angle),
      s = Math.sin(o.angle);
    const pts = (xy) =>
      xy.map(([x, y]) => [o.x + c * x - s * y, o.y + s * x + c * y]);
    const stroke = (xy, width = 2) => line(pts(xy), tone, width);
    const arc = (r, start, end, dx = 0, dy = 0) =>
      Array.from({ length: 25 }, (_, i) => {
        const t = start + ((end - start) * i) / 24;
        return [dx + Math.cos(t) * r, dy + Math.sin(t) * r];
      });
    if (ids.has(o.id)) {
      const offset = dashed ? 4 : 0,
        rx = 42 + offset,
        ry = 26 + offset;
      const [a, b] = [
        project([o.x - rx, o.y - ry]),
        project([o.x + rx, o.y + ry]),
      ];
      ctx.fillStyle = color + "12";
      ctx.fillRect(a[0], a[1], b[0] - a[0], b[1] - a[1]);
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.7;
      ctx.setLineDash(dashed ? [4, 3] : []);
      ctx.strokeRect(a[0], a[1], b[0] - a[0], b[1] - a[1]);
      ctx.setLineDash([]);
    }
    if (o.device === "ground") {
      stroke([
        [0, -16],
        [0, 0],
      ]);
      stroke([
        [-15, 0],
        [15, 0],
      ]);
      stroke([
        [-10, 6],
        [10, 6],
      ]);
      stroke([
        [-5, 12],
        [5, 12],
      ]);
    } else {
      stroke([
        [-32, 0],
        [-19, 0],
      ]);
      stroke([
        [19, 0],
        [32, 0],
      ]);
      if (o.device === "resistor")
        stroke([
          [-19, 0],
          [-16, -8],
          [-10, 8],
          [-4, -8],
          [2, 8],
          [8, -8],
          [14, 8],
          [19, 0],
        ]);
      else if (o.device === "capacitor") {
        stroke([
          [-19, 0],
          [-4, 0],
        ]);
        stroke([
          [-4, -15],
          [-4, 15],
        ]);
        stroke([
          [4, -15],
          [4, 15],
        ]);
        stroke([
          [4, 0],
          [19, 0],
        ]);
      } else if (o.device === "inductor") {
        for (let k = 0; k < 4; k++)
          stroke(arc(4.75, Math.PI, 2 * Math.PI, -14.25 + k * 9.5));
      } else {
        // The source/probe body occupies the wire interior.
        const ctr = project([o.x, o.y]),
          rim = project([o.x + 18, o.y]);
        ctx.beginPath();
        ctx.arc(ctr[0], ctr[1], Math.abs(rim[0] - ctr[0]), 0, Math.PI * 2);
        ctx.fillStyle = "#f6f9f2";
        ctx.fill();
        ctx.strokeStyle = tone;
        ctx.lineWidth = 1.6;
        ctx.stroke();
        stroke(
          o.device === "voltage-pulse"
            ? [
                [-12, 4],
                [-5, 4],
                [-5, -5],
                [7, -5],
                [7, 4],
                [12, 4],
              ]
            : o.device === "current-probe"
              ? [
                  [-8, 0],
                  [8, 0],
                  [4, -4],
                ]
              : [
                  [-7, -5],
                  [0, 6],
                  [7, -5],
                ],
          1.5,
        );
      }
    }
    const tag = project([
      o.x + (Math.abs(s) > 0.5 ? 21 : 0),
      o.y + (Math.abs(s) > 0.5 ? 0 : -24),
    ]);
    ctx.fillStyle = tone;
    ctx.font = "13px Podkova, serif";
    ctx.textAlign = Math.abs(s) > 0.5 ? "left" : "center";
    if (!outlineOnly || !dashed) {
      const text = [o.label, o.value].filter(Boolean).join(" · ");
      const y = tag[1] + (outlineOnly ? 16 : 0),
        size = ctx.measureText(text).width;
      ctx.fillStyle = "#f5f9f0";
      ctx.fillRect(
        tag[0] - (ctx.textAlign === "center" ? size / 2 : 0) - 1,
        y - 11,
        size + 2,
        14,
      );
      ctx.fillStyle = tone;
      ctx.fillText(text, tag[0], y);
    }
  }
}
