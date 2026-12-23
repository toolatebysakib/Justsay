const REPO_URL = "https://github.com/toolatebysakib/Justsay";
const R2_BASE = "https://pub-b4dcd918284748bf8a7d4114819cbf00.r2.dev";

const DOWNLOAD_URLS = {
  "win-setup": `${R2_BASE}/Justsay_2.4.0_x64-setup.exe`,
  "win-portable": `${R2_BASE}/Justsay-v2.4.0-Portable-x64.exe`,
};

document.querySelectorAll("[data-dl]").forEach((el) => {
  const key = el.getAttribute("data-dl");
  if (key && DOWNLOAD_URLS[key]) {
    el.setAttribute("href", DOWNLOAD_URLS[key]);
  }
});

// ---------------------------------------------------------------------------
// Real Optical Liquid Glass Refraction Filter (inspired by al1h3n/liquid-rust)
// Generates a Snell's law (eta = 1.5) squircle bevel normal map + per-channel
// RGB chromatic dispersion inside an inline SVG <filter>.
// ---------------------------------------------------------------------------
function mountLiquidGlassFilter() {
  const svg = document.getElementById("liquid-glass-svg");
  if (!svg) return;

  const w = 256;
  const h = 96;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const img = ctx.createImageData(w, h);
  const data = img.data;
  const r = Math.min(w, h) * 0.5;
  const bevel = r * 0.52;
  const n1OverN2 = 1.0 / 1.5;

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const px = x + 0.5 - w * 0.5;
      const py = y + 0.5 - h * 0.5;
      const halfStraight = Math.max(0, w * 0.5 - r);
      const qx = Math.max(Math.abs(px) - halfStraight, 0);
      const dist = Math.hypot(qx, py);
      const sdf = dist - r;

      let dx = 0;
      let dy = 0;

      if (sdf < 0 && -sdf < bevel) {
        const t = Math.max(0, Math.min(1, -sdf / bevel));
        const sinTheta = Math.sqrt(Math.max(0, 1 - t * t));
        const sinT = Math.min(0.99, n1OverN2 * sinTheta);
        const deflection = Math.max(0, sinTheta - sinT) * (1 - t * t * 0.85);
        const len = dist > 0.0001 ? dist : 1;
        dx = -((px >= 0 ? 1 : -1) * (qx / len)) * deflection;
        dy = -(py / len) * deflection;
      }

      const idx = (y * w + x) * 4;
      data[idx] = Math.round(Math.max(0, Math.min(255, 128 + dx * 127)));
      data[idx + 1] = Math.round(Math.max(0, Math.min(255, 128 + dy * 127)));
      data[idx + 2] = 128;
      data[idx + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  const mapUrl = canvas.toDataURL("image/png");

  svg.innerHTML = `
    <defs>
      <filter id="liquid-glass-refract" x="-15%" y="-15%" width="130%" height="130%" color-interpolation-filters="sRGB">
        <feImage href="${mapUrl}" x="0%" y="0%" width="100%" height="100%" preserveAspectRatio="none" result="dispMap" />
        <feDisplacementMap in="SourceGraphic" in2="dispMap" scale="22" xChannelSelector="R" yChannelSelector="G" result="redShift" />
        <feColorMatrix in="redShift" type="matrix" values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0" result="redOnly" />
        <feDisplacementMap in="SourceGraphic" in2="dispMap" scale="18" xChannelSelector="R" yChannelSelector="G" result="greenShift" />
        <feColorMatrix in="greenShift" type="matrix" values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0" result="greenOnly" />
        <feDisplacementMap in="SourceGraphic" in2="dispMap" scale="14" xChannelSelector="R" yChannelSelector="G" result="blueShift" />
        <feColorMatrix in="blueShift" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0" result="blueOnly" />
        <feBlend in="redOnly" in2="greenOnly" mode="screen" result="rg" />
        <feBlend in="rg" in2="blueOnly" mode="screen" />
      </filter>
    </defs>
  `;
}

mountLiquidGlassFilter();

// Interactive 3-Card Platform Showcase
const segTabs = document.querySelectorAll(".seg-tab");
const trioCards = document.querySelectorAll(".trio-card");

function activateMode(mode) {
  segTabs.forEach((btn) => {
    const active = btn.dataset.mode === mode;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", String(active));
  });
  trioCards.forEach((card) => {
    card.classList.toggle("active", card.dataset.card === mode);
  });
}

segTabs.forEach((btn) => {
  btn.addEventListener("click", () => activateMode(btn.dataset.mode));
});
trioCards.forEach((card) => {
  card.addEventListener("click", () => activateMode(card.dataset.card));
});

// Interactive Draggable Liquid Glass Pill Lens
const livePill = document.getElementById("live-pill");
const pillCaption = document.getElementById("pill-caption");
const pillStage = document.getElementById("pill-stage");
const styleChips = document.querySelectorAll(".style-chip");
const bgBtns = document.querySelectorAll(".bg-btn");

styleChips.forEach((chip) => {
  chip.addEventListener("click", () => {
    styleChips.forEach((c) => {
      c.classList.toggle("active", c === chip);
      c.setAttribute("aria-pressed", String(c === chip));
    });
    if (livePill) {
      livePill.className = `ui-pill pill-lg pill-real-glass pill-${chip.dataset.style} draggable-lens`;
    }
    if (pillCaption && chip.dataset.label) {
      pillCaption.textContent = chip.dataset.label;
    }
  });
});

bgBtns.forEach((btn) => {
  btn.addEventListener("click", () => {
    bgBtns.forEach((b) => {
      b.classList.toggle("active", b === btn);
      b.setAttribute("aria-pressed", String(b === btn));
    });
    if (pillStage) {
      pillStage.classList.toggle("dark", btn.dataset.bg === "dark");
    }
  });
});

if (livePill && pillStage) {
  let dragging = false;
  let offsetX = 0;
  let offsetY = 0;

  livePill.addEventListener("pointerdown", (e) => {
    dragging = true;
    livePill.setPointerCapture(e.pointerId);
    const pillRect = livePill.getBoundingClientRect();
    offsetX = e.clientX - (pillRect.left + pillRect.width / 2);
    offsetY = e.clientY - (pillRect.top + pillRect.height / 2);
  });

  livePill.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const stageRect = pillStage.getBoundingClientRect();
    const x = Math.max(76, Math.min(stageRect.width - 76, e.clientX - stageRect.left - offsetX));
    const y = Math.max(36, Math.min(stageRect.height - 46, e.clientY - stageRect.top - offsetY));
    livePill.style.left = `${x}px`;
    livePill.style.top = `${y}px`;
    announce(x, stageRect.width);
  });

  const announce = (x, width) => {
    livePill.setAttribute("aria-valuenow", String(Math.round(((x - 76) / Math.max(1, width - 152)) * 100)));
  };

  livePill.addEventListener("keydown", (e) => {
    const step = { ArrowLeft: -20, ArrowDown: -20, ArrowRight: 20, ArrowUp: 20 }[e.key];
    if (!step) return;
    e.preventDefault();
    const stageRect = pillStage.getBoundingClientRect();
    const pillRect = livePill.getBoundingClientRect();
    const now = pillRect.left + pillRect.width / 2 - stageRect.left;
    const x = Math.max(76, Math.min(stageRect.width - 76, now + step));
    livePill.style.left = `${x}px`;
    announce(x, stageRect.width);
  });

  const endDrag = () => {
    dragging = false;
  };
  livePill.addEventListener("pointerup", endDrag);
  livePill.addEventListener("pointercancel", endDrag);
}

// Feedback & Bug Report Form -> GitHub Issues + Email fallback
const form = document.getElementById("feedback-form");
const emailBtn = document.getElementById("fb-email-btn");

if (form) {
  const buildText = () => {
    const type = document.getElementById("fb-type").value;
    const platform = document.getElementById("fb-platform").value;
    const title = document.getElementById("fb-title").value.trim();
    const details = document.getElementById("fb-details").value.trim();
    const fullTitle = `[${type}] [${platform}] ${title || "Feedback"}`;
    const body = `**Type:** ${type}\n**Platform:** ${platform}\n\n${details}`;
    return { fullTitle, body };
  };

  form.addEventListener("input", () => {
    const { fullTitle, body } = buildText();
    if (emailBtn) {
      emailBtn.setAttribute(
        "href",
        `mailto:realsakibulhasan@gmail.com?subject=${encodeURIComponent(fullTitle)}&body=${encodeURIComponent(body)}`
      );
    }
  });

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const { fullTitle, body } = buildText();
    const issueUrl = `${REPO_URL}/issues/new?title=${encodeURIComponent(fullTitle)}&body=${encodeURIComponent(body)}`;
    window.open(issueUrl, "_blank", "noopener,noreferrer");
  });
}
