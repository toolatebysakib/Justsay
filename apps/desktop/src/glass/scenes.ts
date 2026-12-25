/** Test backgrounds for the preview page, drawn here so that no picture has to be loaded. */
type Paint = (c: CanvasRenderingContext2D, w: number, h: number, t: number) => void;

const lines = (c: CanvasRenderingContext2D, color: string, text: string[], size = 13, gap = 19) => {
  c.fillStyle = color;
  c.font = `${size}px "Noto Sans Bengali", "Segoe UI", sans-serif`;
  text.forEach((line, i) => c.fillText(line, 14, 18 + i * gap));
};

export const SCENES: Array<{ name: string; moving?: boolean; paint: Paint }> = [
  {
    name: 'White document',
    paint: (c, w, h) => {
      c.fillStyle = '#fff';
      c.fillRect(0, 0, w, h);
      lines(c, '#1c1c1e', [
        'আজকের meeting-এ আমরা নতুন design নিয়ে কথা বলেছি, আর',
        'the client wants the first draft before Sunday evening so',
        'we need to finish the colour grade and send it for review',
        'কাল সকালে অফিসে গিয়ে বাকি কাজগুলো শেষ করব ইনশাআল্লাহ',
        'Please keep the old version until everyone has agreed.',
        'তারপর আমরা একসাথে বসে সবকিছু আবার দেখে নেব, ঠিক আছে?',
      ]);
    },
  },
  {
    name: 'Code editor',
    paint: (c, w, h) => {
      c.fillStyle = '#1e1f26';
      c.fillRect(0, 0, w, h);
      c.font = '13px Consolas, monospace';
      const words = ['const', 'frame', '=', 'await', 'source(rect)', 'if', '(!frame)', 'return', 'null;'];
      const colors = ['#c792ea', '#82aaff', '#89ddff', '#c792ea', '#ffcb6b', '#f78c6c', '#c3e88d', '#ff5370'];
      for (let y = 0; y < 8; y += 1) {
        let x = 12 + (y % 3) * 18;
        for (let i = 0; i < 6; i += 1) {
          const word = words[(y * 5 + i) % words.length];
          c.fillStyle = colors[(y * 3 + i) % colors.length];
          c.fillText(word, x, 16 + y * 18);
          x += c.measureText(word).width + 8;
        }
      }
    },
  },
  {
    name: 'Evening landscape',
    paint: (c, w, h) => {
      const sky = c.createLinearGradient(0, 0, 0, h);
      sky.addColorStop(0, '#2b3a7a');
      sky.addColorStop(0.45, '#e0719a');
      sky.addColorStop(0.7, '#ffb25e');
      c.fillStyle = sky;
      c.fillRect(0, 0, w, h);
      c.fillStyle = '#ffe9b8';
      c.beginPath();
      c.arc(w * 0.6, h * 0.52, 20, 0, 7);
      c.fill();
      for (const [base, color] of [[0.72, '#6b3a66'], [0.84, '#2c1d3f']] as const) {
        c.fillStyle = color;
        c.beginPath();
        c.moveTo(0, h);
        for (let x = 0; x <= w; x += 6) c.lineTo(x, h * (base - 0.09 * Math.sin(x * 0.03 + base * 20)));
        c.lineTo(w, h);
        c.fill();
      }
    },
  },
  {
    name: 'Colour blocks',
    paint: (c, w, h) => {
      const colors = ['#ff3b30', '#ff9500', '#ffcc00', '#34c759', '#00c7be', '#007aff', '#5856d6', '#af52de'];
      for (let x = 0; x < w; x += 30) {
        for (let y = 0; y < h; y += 30) {
          c.fillStyle = colors[(x / 30 + (y / 30) * 3) % colors.length];
          c.fillRect(x, y, 30, 30);
        }
      }
    },
  },
  {
    name: 'Hard contrast',
    paint: (c, w, h) => {
      for (let x = 0; x < w; x += 16) {
        for (let y = 0; y < h; y += 16) {
          c.fillStyle = (x / 16 + y / 16) % 2 ? '#000' : '#fff';
          c.fillRect(x, y, 16, 16);
        }
      }
    },
  },
  {
    name: 'Medium grey',
    paint: (c, w, h) => {
      c.fillStyle = '#808080';
      c.fillRect(0, 0, w, h);
      lines(c, '#d5d5d5', ['Settings', 'Colour management', 'Output blanking', 'Proxy media', 'Audio', 'Export']);
    },
  },
  {
    name: 'Black',
    paint: (c, w, h) => {
      c.fillStyle = '#000';
      c.fillRect(0, 0, w, h);
    },
  },
  {
    name: 'Moving video',
    moving: true,
    paint: (c, w, h, t) => {
      c.fillStyle = '#10261f';
      c.fillRect(0, 0, w, h);
      for (let i = 0; i < 9; i += 1) {
        const x = w * (0.5 + 0.48 * Math.sin(t * (0.3 + i * 0.05) + i * 2.1));
        const y = h * (0.5 + 0.45 * Math.cos(t * (0.4 + i * 0.03) + i));
        const spot = c.createRadialGradient(x, y, 2, x, y, 46);
        spot.addColorStop(0, `hsl(${(i * 47) % 360} 85% 62%)`);
        spot.addColorStop(1, 'transparent');
        c.fillStyle = spot;
        c.fillRect(0, 0, w, h);
      }
    },
  },
];
