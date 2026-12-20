const REPO_URL = "https://github.com/toolatebysakib/Justsay";
const R2_BASE = "https://pub-b4dcd918284748bf8a7d4114819cbf00.r2.dev";

const DOWNLOAD_URLS = {
  "win-setup": `${R2_BASE}/Justsay_2.4.0_x64-setup.exe`,
  "win-portable": `${R2_BASE}/Justsay-v2.4.0-Portable-x64.exe`,
  "android-apk": `${R2_BASE}/Justsay-v2.4.0-Android-debug.apk`,
};

document.querySelectorAll("[data-dl]").forEach((el) => {
  const key = el.getAttribute("data-dl");
  if (key && DOWNLOAD_URLS[key]) {
    el.setAttribute("href", DOWNLOAD_URLS[key]);
  }
});

// Interactive 3-Card Platform Showcase
const segTabs = document.querySelectorAll(".seg-tab");
const trioCards = document.querySelectorAll(".trio-card");

function activateMode(mode) {
  segTabs.forEach((btn) => {
    const active = btn.dataset.mode === mode;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-selected", String(active));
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

// Interactive Live Pill Style Switcher
const livePill = document.getElementById("live-pill");
const pillCaption = document.getElementById("pill-caption");
const pillStage = document.getElementById("pill-stage");
const styleChips = document.querySelectorAll(".style-chip");
const bgBtns = document.querySelectorAll(".bg-btn");

styleChips.forEach((chip) => {
  chip.addEventListener("click", () => {
    styleChips.forEach((c) => c.classList.remove("active"));
    chip.classList.add("active");
    if (livePill) {
      livePill.className = `ui-pill pill-lg pill-${chip.dataset.style}`;
    }
    if (pillCaption && chip.dataset.label) {
      pillCaption.textContent = chip.dataset.label;
    }
  });
});

bgBtns.forEach((btn) => {
  btn.addEventListener("click", () => {
    bgBtns.forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    if (pillStage) {
      pillStage.classList.toggle("dark", btn.dataset.bg === "dark");
    }
  });
});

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
