// /download/windows, /download/portable, /download/mac and /download/linux
import { fromContext, KINDS, latestRelease, readR2Copy, RELEASES_PAGE } from "../../lib/releases.js";

const NOT_STORED = { "cache-control": "no-store" };

export async function onRequest(context) {
  const { request, params } = context;
  if (!["GET", "HEAD"].includes(request.method)) {
    return new Response("Method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  const kind = String(params.kind).toLowerCase();
  if (!KINDS.includes(kind)) return missing();

  const options = fromContext(context);
  let file = (await latestRelease(options)).files[kind];
  // For example a release that was made without the portable file.
  file ??= (await readR2Copy(options.bucket)).files[kind];
  if (!file) return missing();
  if (file.url) return new Response(null, { status: 302, headers: { location: file.url, ...NOT_STORED } });

  const bucket = options.bucket;
  const object = request.method === "HEAD" ? await bucket.head(file.key) : await bucket.get(file.key);
  if (!object) return missing();
  return new Response(object.body ?? null, {
    headers: {
      "content-type": "application/octet-stream",
      "content-length": String(object.size),
      "content-disposition": `attachment; filename="${file.name.replace(/[^\w.+-]/g, "_")}"`,
      "x-content-type-options": "nosniff",
      etag: object.httpEtag,
      ...NOT_STORED,
    },
  });
}

function missing() {
  const html = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>No file yet</title><body style="font:17px/1.5 system-ui;max-width:32rem;margin:15vh auto;padding:0 20px">
<h1 style="font-size:1.6rem">There is no such file yet</h1>
<p>See <a href="/#download">the downloads</a> or <a href="${RELEASES_PAGE}">all versions on GitHub</a>.</p>`;
  return new Response(html, { status: 404, headers: { "content-type": "text/html; charset=utf-8", ...NOT_STORED } });
}
