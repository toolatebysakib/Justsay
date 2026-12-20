/**
 * Generates an optical squircle-bevel normal displacement map inspired by
 * al1h3n/liquid-rust (Snell's law refraction, IOR eta = 1.5).
 *
 * Output PNG encodes:
 * - Red channel (X displacement): 128 = neutral, 0..255 = bend left/right
 * - Green channel (Y displacement): 128 = neutral, 0..255 = bend up/down
 */
export function buildLiquidGlassDisplacementMap(
  width = 256,
  height = 96,
  bevelRatio = 0.42,
  ior = 1.5
): string {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';

  const img = ctx.createImageData(width, height);
  const data = img.data;
  const r = Math.min(width, height) * 0.5;
  const bevel = Math.max(4, r * bevelRatio);
  const n1OverN2 = 1.0 / ior;

  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      // Signed distance inside pill/capsule centered at (width/2, height/2)
      const px = x + 0.5 - width * 0.5;
      const py = y + 0.5 - height * 0.5;
      const halfStraight = Math.max(0, width * 0.5 - r);
      const qx = Math.max(Math.abs(px) - halfStraight, 0);
      const distFromCore = Math.hypot(qx, py);
      const sdf = distFromCore - r; // negative inside pill

      let dx = 0;
      let dy = 0;

      if (sdf < 0 && -sdf < bevel) {
        // Normalized inward edge depth t in [0..1] (0 = rim, 1 = flat inner plateau)
        const t = Math.max(0, Math.min(1, -sdf / bevel));
        // Convex squircle lens slope profile (smooth tangent near rim, flat inside)
        const cosTheta = Math.max(0.05, Math.min(1, t));
        const sinTheta = Math.sqrt(Math.max(0, 1 - cosTheta * cosTheta));
        // Snell's law bend magnitude
        const sinT = Math.min(0.99, n1OverN2 * sinTheta);
        const deflection = Math.max(0, sinTheta - sinT) * (1 - t * t);

        const len = distFromCore > 0.0001 ? distFromCore : 1;
        const nx = (px >= 0 ? 1 : -1) * (qx / len);
        const ny = py / len;

        dx = -nx * deflection;
        dy = -ny * deflection;
      }

      const idx = (y * width + x) * 4;
      data[idx] = Math.round(Math.max(0, Math.min(255, 128 + dx * 127)));
      data[idx + 1] = Math.round(Math.max(0, Math.min(255, 128 + dy * 127)));
      data[idx + 2] = 128;
      data[idx + 3] = 255;
    }
  }

  ctx.putImageData(img, 0, 0);
  return canvas.toDataURL('image/png');
}
