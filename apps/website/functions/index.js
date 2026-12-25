// The home page. Writes the version, date and sizes into it, so it needs no JavaScript.
import { formatDate, formatSize, fromContext, latestRelease } from "../lib/releases.js";

export async function onRequest(context) {
  const page = await context.next();
  if (!page.ok || context.request.method !== "GET") return page;
  let release;
  try {
    release = await latestRelease(fromContext(context));
  } catch (error) {
    // The page is complete without these details.
    console.error("Version lookup failed", error);
    return page;
  }
  const date = formatDate(release.publishedAt);
  const text = {
    version: `Version ${release.version}`,
    summary: [`Version ${release.version}`, date].filter(Boolean).join(", "),
  };
  const response = new HTMLRewriter()
    .on("[data-release]", {
      element(el) {
        const value = text[el.getAttribute("data-release")];
        if (value) el.setInnerContent(value);
      },
    })
    .on("[data-size]", {
      element(el) {
        const file = release.files[el.getAttribute("data-size")];
        if (file) el.setInnerContent(formatSize(file.size));
      },
    })
    .on("[data-needs-file]", {
      element(el) {
        if (release.files[el.getAttribute("data-needs-file")]) el.removeAttribute("hidden");
      },
    })
    .transform(page);
  const headers = new Headers(response.headers);
  // The tag belongs to the page without the version.
  headers.delete("etag");
  headers.set("cache-control", "no-cache");
  return new Response(response.body, { status: response.status, headers });
}
