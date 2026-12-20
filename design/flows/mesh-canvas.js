// An orthographic depth buffer keeps far triangles behind the near surface,
// including on the inside of a through-hole and while orbiting underneath.
function shadeMesh(ctx, scene, project, selected) {
  const { width, height } = ctx.canvas.getBoundingClientRect();
  const ratio = Math.min(1.5, devicePixelRatio || 1);
  const w = Math.ceil(width * ratio),
    h = Math.ceil(height * ratio);
  const buffer = document.createElement("canvas");
  buffer.width = w;
  buffer.height = h;
  const raster = buffer.getContext("2d"),
    image = raster.createImageData(w, h);
  const depth = new Float32Array(w * h).fill(-Infinity);
  const pixel = (p) => {
    const [x, y, z] = project(p);
    return [x * ratio, y * ratio, z];
  };
  const vertexCache = new Map();
  function vertex(p) {
    if (!vertexCache.has(p)) vertexCache.set(p, pixel(p));
    return vertexCache.get(p);
  }
  for (const object of scene.objects.values())
    for (const tri of object.triangles) {
      const [a, b, c] = tri.pts.map(vertex),
        ux = b[0] - a[0],
        uy = b[1] - a[1],
        vx = c[0] - a[0],
        vy = c[1] - a[1];
      const det = ux * vy - uy * vx;
      if (Math.abs(det) < 0.001) continue;
      const x0 = Math.max(0, Math.floor(Math.min(a[0], b[0], c[0]))),
        x1 = Math.min(w - 1, Math.ceil(Math.max(a[0], b[0], c[0])));
      const y0 = Math.max(0, Math.floor(Math.min(a[1], b[1], c[1]))),
        y1 = Math.min(h - 1, Math.ceil(Math.max(a[1], b[1], c[1])));
      const [nx, ny, nz] = tri.n;
      const shade = Math.max(
        0.37,
        Math.min(
          1.05,
          0.67 +
            0.37 * (-0.45 * nx - 0.45 * ny + 0.77 * nz) +
            Math.pow(Math.max(nz, 0), 9) * 0.05,
        ),
      );
      const rgb = (
        selected === object.id ? [147, 196, 161] : [169, 186, 185]
      ).map((n) => Math.round(n * shade));
      for (let y = y0; y <= y1; y++) {
        const py = y + 0.5 - a[1];
        for (let x = x0; x <= x1; x++) {
          const px = x + 0.5 - a[0],
            s = (px * vy - py * vx) / det,
            t = (ux * py - uy * px) / det;
          if (s < 0 || t < 0 || s + t > 1) continue;
          const i = y * w + x,
            z = a[2] + s * (b[2] - a[2]) + t * (c[2] - a[2]);
          if (z < depth[i]) continue;
          depth[i] = z;
          const j = i * 4;
          image.data[j] = rgb[0];
          image.data[j + 1] = rgb[1];
          image.data[j + 2] = rgb[2];
          image.data[j + 3] = 255;
        }
      }
    }
  raster.putImageData(image, 0, 0);
  ctx.drawImage(buffer, 0, 0, width, height);
}
