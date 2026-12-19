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
