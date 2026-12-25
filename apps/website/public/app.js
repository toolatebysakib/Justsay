const REPO_URL = "https://github.com/toolatebysakib/Justsay";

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
