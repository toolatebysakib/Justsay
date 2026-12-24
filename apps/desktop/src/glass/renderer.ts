/**
 * Draws the pill as a piece of liquid glass with WebGL.
 *
 * All sizes are in CSS pixels. `body` is the pill, `drop` is a small second drop that separates
 * from it while translating; both are one shape that flows together. The glass bends the pixels of
 * the backdrop texture at its edges. Without a texture it draws a tinted, half-transparent version.
 */
export interface GlassShape {
  x: number;
  y: number;
  halfW: number;
  halfH: number;
  dropX: number;
  dropR: number;
}

export interface GlassLook {
  /** 0 = light glass with dark text, 1 = dark glass with light text. */
  dark: number;
  /** How much the backdrop is evened out behind text, 0 to 1. */
  calm: number;
  /** Loudness of the voice, 0 to 1. */
  voice: number;
  /** Strength of the lens that wanders through the pill while thinking, 0 to 1. */
  think: number;
  accent: [number, number, number];
  accentAmount: number;
  /** Seconds, for slow movement. */
  time: number;
  /** Direction the light comes from, in radians. */
  light: number;
}

export interface BackdropFrame {
  /** Size in pixels. */
  width: number;
  height: number;
  pixels: Uint8Array;
  /** Covered area in CSS pixels of the page. */
  rect: { x: number; y: number; width: number; height: number };
}

const VERTEX = `#version 300 es
in vec2 corner;
void main() { gl_Position = vec4(corner, 0.0, 1.0); }`;

const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size;
uniform float dpr;
uniform vec4 body;      // center x, y, half width, half height
uniform vec2 drop;      // center x, radius
uniform sampler2D scene;
uniform vec4 area;      // x, y, width, height of the texture
uniform float hasScene;
uniform float texelsPerPx;
uniform float dark, calm, voice, think, time, accentAmount;
uniform vec3 accent;
uniform vec2 light;
out vec4 color;

float shape(vec2 p) {
  vec2 q = p - body.xy;
  // The voice makes the surface tremble like water in a glass.
  float wave = voice * sin(q.x * 0.055 - time * 5.0) * sign(q.y) * smoothstep(0.0, body.w, abs(q.y));
  float r = body.w;
  float straight = max(body.z - r, 0.0);
  float d = length(vec2(max(abs(q.x) - straight, 0.0), q.y)) - r - wave * 0.7 - voice * 0.5;
  if (drop.y > 0.3) {
    float e = length(p - vec2(drop.x, body.y)) - drop.y;
    float k = 9.0;
    float h = max(k - abs(d - e), 0.0) / k;
    d = min(d, e) - h * h * k * 0.25;
  }
  return d;
}

vec3 behind(vec2 p, float blur) {
  vec2 uv = clamp((p - area.xy) / area.zw, 0.002, 0.998);
  float radius = blur * texelsPerPx;
  float level = max(log2(max(radius, 1.0)) - 0.6, 0.0);
  vec2 texel = blur / area.zw;
  vec3 sum = textureLod(scene, uv, level).rgb * 2.0;
  float weight = 2.0;
  for (int i = 0; i < 14; i++) {
    float a = float(i) * 2.399963;
    float r = sqrt((float(i) + 0.5) / 14.0);
    float w = 1.0 - r * 0.45;
    sum += textureLod(scene, clamp(uv + vec2(cos(a), sin(a)) * r * texel, 0.002, 0.998), level).rgb * w;
    weight += w;
  }
  return sum / weight;
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * dpr - gl_FragCoord.y) / dpr;
  float d = shape(p);
  float inside = clamp(0.5 - d * dpr, 0.0, 1.0);

  // A faint contact shadow, so that the glass does not float on a white page.
  float below = shape(p - vec2(0.0, 1.6));
  float shadow = (1.0 - inside) * 0.24 * exp(-max(below, 0.0) * 0.34) * smoothstep(0.0, 5.0, body.w);
  if (inside <= 0.0) {
    color = vec4(0.0, 0.0, 0.0, shadow);
    return;
  }

  const vec2 e = vec2(0.6, 0.0);
  vec2 n = vec2(shape(p + e.xy) - shape(p - e.xy), shape(p + e.yx) - shape(p - e.yx));
  n = length(n) > 0.0001 ? normalize(n) : vec2(0.0, -1.0);

  // The edge of the glass is round, the middle is flat.
  float bevel = clamp(body.w * 0.82, 3.0, 15.0);
  float depth = clamp(-d / bevel, 0.0, 1.0);
  float slope = pow(1.0 - depth, 2.4);

  // While thinking, a soft bulge wanders from end to end.
  float at = body.x + sin(time * 2.6) * max(body.z - body.w * 0.7, 0.0);
  vec2 toLens = (p - vec2(at, body.y)) / max(body.w * 0.95, 1.0);
  float lens = think * exp(-dot(toLens, toLens) * 1.7);

  vec3 glass;
  float alpha = 1.0;
  if (hasScene > 0.5) {
    vec2 bend = -n * slope * bevel * 1.55 - toLens * body.w * lens * 0.5;
    float blur = mix(mix(4.2, 8.0, calm), 0.5, smoothstep(0.02, 0.5, slope));
    // Glass bends blue light a little more than red light.
    vec3 mid = behind(p + bend, blur);
    float red = behind(p + bend * 0.93, blur).r;
    float blue = behind(p + bend * 1.07, blur).b;
    glass = vec3(red, mid.g, blue);
    float grey = dot(glass, vec3(0.299, 0.587, 0.114));
    glass = clamp(mix(vec3(grey), glass, 1.28), 0.0, 1.0);
    // Evens out the backdrop just enough for the text; the rim stays clear.
    float cover = mix(mix(0.44, 0.74, calm), 0.18, slope);
    vec3 darkGlass = glass * (1.0 - cover) + vec3(0.018, 0.02, 0.026);
    vec3 lightGlass = 1.0 - (1.0 - glass) * (1.0 - cover);
    glass = mix(lightGlass, darkGlass, dark);
  } else {
    glass = mix(vec3(0.95), vec3(0.075, 0.08, 0.095), dark);
    glass += (0.10 - 0.15 * (p.y - body.y + body.w) / max(2.0 * body.w, 1.0)) * mix(0.3, 1.0, dark);
    alpha = mix(mix(0.80, 0.92, calm), 0.52, slope * 0.8);
  }

  glass = mix(glass, accent, accentAmount * (0.10 + 0.38 * slope));

  // Light: a thin bright line on the side of the light, a weaker one opposite, and a soft glow
  // inside where the light leaves the glass.
  float facing = dot(n, light);
  float line = exp(-pow((d + 0.75) / 0.62, 2.0));
  float shine = pow(max(facing, 0.0), 2.2) + 0.55 * pow(max(-facing, 0.0), 3.0);
  float glow = exp(-pow((depth - 0.38) / 0.26, 2.0)) * max(-facing, 0.0);
  glass *= 1.0 - mix(0.20, 0.34, dark) * slope * max(-facing, 0.0) * (1.0 - line);
  // On light glass a white line alone is invisible, so a fine dark one sits just outside it.
  float edge = exp(-pow((d + 0.1) / 0.55, 2.0));
  glass *= 1.0 - edge * mix(0.42, 0.10, dark);
  float bright = line * (0.16 + (0.86 + 0.25 * voice) * shine) + glow * mix(0.16, 0.10, dark) + lens * 0.15;
  glass += (1.0 - glass) * clamp(bright, 0.0, 1.0);
  alpha = max(alpha, clamp(line * shine + 0.35 * line, 0.0, 0.95));

  float a = alpha * inside;
  color = vec4(clamp(glass, 0.0, 1.0) * a, a + shadow * (1.0 - a));
}`;

export class GlassRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly program: WebGLProgram;
  private readonly at = new Map<string, WebGLUniformLocation | null>();
  private readonly texture: WebGLTexture | null;
  private area: [number, number, number, number] = [0, 0, 1, 1];
  private texelsPerPx = 1;
  private hasScene = false;

  /** `null` when this device cannot draw with WebGL 2. */
  static create(canvas: HTMLCanvasElement): GlassRenderer | null {
    const gl = canvas.getContext('webgl2', {
      alpha: true,
      premultipliedAlpha: true,
      antialias: false,
      depth: false,
      powerPreference: 'low-power',
    });
    if (!gl) return null;
    try {
      return new GlassRenderer(gl);
    } catch (error) {
      console.warn('Glass effect is not available', error);
      return null;
    }
  }

  private constructor(gl: WebGL2RenderingContext) {
    this.gl = gl;
    const program = gl.createProgram()!;
    for (const [type, source] of [
      [gl.VERTEX_SHADER, VERTEX],
      [gl.FRAGMENT_SHADER, FRAGMENT],
    ] as const) {
      const shader = gl.createShader(type)!;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) {
        throw new Error(gl.getShaderInfoLog(shader) ?? 'shader');
      }
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) ?? 'program');
    }
    this.program = program;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const corner = gl.getAttribLocation(program, 'corner');
    gl.enableVertexAttribArray(corner);
    gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);

    this.texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    gl.generateMipmap(gl.TEXTURE_2D);
  }

  setBackdrop(frame: BackdropFrame | null) {
    this.hasScene = frame !== null;
    if (!frame) return;
    const gl = this.gl;
    gl.texImage2D(
      gl.TEXTURE_2D, 0, gl.RGBA, frame.width, frame.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, frame.pixels
    );
    gl.generateMipmap(gl.TEXTURE_2D);
    this.area = [frame.rect.x, frame.rect.y, frame.rect.width, frame.rect.height];
    this.texelsPerPx = frame.width / frame.rect.width;
  }

  private loc(name: string) {
    if (!this.at.has(name)) this.at.set(name, this.gl.getUniformLocation(this.program, name));
    return this.at.get(name)!;
  }

  draw(width: number, height: number, dpr: number, s: GlassShape, look: GlassLook) {
    const gl = this.gl;
    const canvas = gl.canvas as HTMLCanvasElement;
    const w = Math.round(width * dpr);
    const h = Math.round(height * dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.uniform2f(this.loc('size'), h > 0 ? w / dpr : 1, h / dpr);
    gl.uniform1f(this.loc('dpr'), dpr);
    gl.uniform4f(this.loc('body'), s.x, s.y, s.halfW, s.halfH);
    gl.uniform2f(this.loc('drop'), s.dropX, s.dropR);
    gl.uniform4f(this.loc('area'), ...this.area);
    gl.uniform1f(this.loc('texelsPerPx'), this.texelsPerPx);
    gl.uniform1f(this.loc('hasScene'), this.hasScene ? 1 : 0);
    gl.uniform1f(this.loc('dark'), look.dark);
    gl.uniform1f(this.loc('calm'), look.calm);
    gl.uniform1f(this.loc('voice'), look.voice);
    gl.uniform1f(this.loc('think'), look.think);
    gl.uniform1f(this.loc('time'), look.time);
    gl.uniform1f(this.loc('accentAmount'), look.accentAmount);
    gl.uniform3f(this.loc('accent'), ...look.accent);
    gl.uniform2f(this.loc('light'), Math.cos(look.light), Math.sin(look.light));
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}
