// Finds the files of the newest version: GitHub first, then the copy in R2, then version 2.4.0,
// which was published before there were GitHub releases.

export const REPO = "toolatebysakib/Justsay";
export const RELEASES_PAGE = `https://github.com/${REPO}/releases`;
const API = `https://api.github.com/repos/${REPO}/releases/latest`;
/** Written by scripts/mirror-release.js. */
export const MANIFEST_KEY = "latest.json";

/** GitHub allows 60 requests an hour for each address, and Cloudflare's addresses are shared. */
const FRESH_MS = 5 * 60_000;
/** After a failure GitHub is left alone for a moment. */
const RETRY_MS = 60_000;
const KEEP_SECONDS = 7 * 24 * 3600;
const GITHUB_TIMEOUT_MS = 2500;

const VERSION_2_4_0 = {
  source: "r2",
  version: "2.4.0",
  publishedAt: "2026-12-20T13:50:10Z",
  files: {
    windows: { name: "Justsay_2.4.0_x64-setup.exe", size: 4043864, key: "Justsay_2.4.0_x64-setup.exe" },
    portable: {
      name: "Justsay-v2.4.0-Portable-x64.exe",
      size: 15974400,
      key: "Justsay-v2.4.0-Portable-x64.exe",
    },
  },
};

const isPortable = (name) => /portable/i.test(name);
/** For each kind of download: what fits, best first. File names may change a little over time. */
const PICK = {
  windows: [
    (n) => /\.exe$/i.test(n) && !isPortable(n) && /set-?up|install/i.test(n),
    (n) => /\.msi$/i.test(n),
    (n) => /\.exe$/i.test(n) && !isPortable(n),
  ],
  portable: [(n) => /\.(exe|zip)$/i.test(n) && isPortable(n)],
  mac: [(n) => /\.dmg$/i.test(n) && /universal/i.test(n), (n) => /\.dmg$/i.test(n)],
  linux: [(n) => /\.appimage$/i.test(n), (n) => /\.deb$/i.test(n)],
};
export const KINDS = Object.keys(PICK);

export function pickFiles(assets) {
  const files = {};
  for (const [kind, rules] of Object.entries(PICK)) {
    for (const fits of rules) {
      const found = assets.find((asset) => fits(asset.name));
      if (found) {
        files[kind] = found;
        break;
      }
    }
  }
  return files;
}

/** GitHub's answer in the shape used here, or null if the release cannot be offered yet. */
export function readGithubRelease(json) {
  if (!json || json.draft || json.prerelease || !json.tag_name) return null;
  const assets = (json.assets ?? [])
    .filter((a) => a.state === "uploaded" && a.size > 0)
    .map((a) => ({ name: a.name, size: a.size, url: a.browser_download_url }))
    .filter((a) => a.url?.startsWith(`https://github.com/${REPO}/releases/download/`));
  const files = pickFiles(assets);
  // The release was only just created and its files are still on their way.
  if (!files.windows) return null;
  return {
    source: "github",
    version: String(json.tag_name).replace(/^v/i, ""),
    publishedAt: json.published_at ?? null,
    files,
  };
}

async function askGithub(fetcher) {
  const response = await fetcher(API, {
    headers: { "user-agent": "justsay-website", accept: "application/vnd.github+json" },
    signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
  });
  // Nothing is published, or it was withdrawn. An older answer would lead to a missing file.
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`GitHub answered with ${response.status}`);
  return readGithubRelease(await response.json());
}

/** The names our builds give their files. */
const buildNames = (version) => [
  `Justsay_${version}_x64-setup.exe`,
  `Justsay_${version}_x64-portable.exe`,
  `Justsay_${version}_aarch64.dmg`,
  `Justsay_${version}_amd64.AppImage`,
];

/**
 * The same answer without the API, whose hourly limit is shared by everyone on Cloudflare:
 * github.com/…/releases/latest leads to the newest tag, and each expected file is then looked up.
 */
export async function askGithubPages(fetcher) {
  const options = { method: "HEAD", headers: { "user-agent": "justsay-website" } };
  const signal = AbortSignal.timeout(2 * GITHUB_TIMEOUT_MS);
  const latest = await fetcher(`${RELEASES_PAGE}/latest`, { ...options, redirect: "manual", signal });
  const tag = latest.headers.get("location")?.match(/\/releases\/tag\/([\w.+-]+)$/)?.[1];
  if (!tag) throw new Error(`GitHub's page answered with ${latest.status}`);
  const version = tag.replace(/^v/i, "");
  const found = await Promise.all(
    buildNames(version).map(async (name) => {
      const url = `${RELEASES_PAGE}/download/${tag}/${name}`;
      const file = await fetcher(url, { ...options, signal });
      if (file.status === 404) return null;
      const size = Number(file.headers.get("content-length"));
      if (!file.ok || !size) throw new Error(`${name}: ${file.status}`);
      return { name, size, url, modified: file.headers.get("last-modified") };
    }),
  );
  const assets = found.filter(Boolean);
  const files = pickFiles(assets.map(({ name, size, url }) => ({ name, size, url })));
  // Other names or files still on their way: the caller falls back to an earlier answer.
  if (!files.windows) throw new Error(`No Windows file found for ${tag}`);
  const modified = new Date(assets[0].modified ?? NaN);
  const publishedAt = Number.isNaN(modified.getTime()) ? null : modified.toISOString();
  return { source: "github", version, publishedAt, files };
}

export async function readR2Copy(bucket) {
  try {
    const manifest = await (await bucket?.get(MANIFEST_KEY))?.json();
    if (manifest?.version && manifest.files?.windows?.key) return { ...manifest, source: "r2" };
  } catch (error) {
    console.warn("The copy in R2 cannot be read", error);
  }
  return VERSION_2_4_0;
}

/**
 * The newest version. The last good answer from GitHub is remembered: after five minutes it is
 * still shown once more while a new one is fetched, so nobody waits for GitHub.
 */
export async function latestRelease({ bucket, cache, fetcher = fetch, waitUntil, now = Date.now }) {
  const cacheKey = "https://justsay.sakibulhasan.bd/_cache/latest-release";
  const saved = await cache
    .match(cacheKey)
    .then((r) => r?.json())
    .catch(() => undefined);

  const refresh = async () => {
    let release = null;
    let failed = false;
    try {
      release = await askGithub(fetcher).catch((error) => {
        console.warn("GitHub's API did not answer", String(error));
        return askGithubPages(fetcher);
      });
    } catch (error) {
      failed = true;
      console.warn("GitHub lookup failed", String(error));
    }
    // A failed lookup must not forget a good answer.
    const keep = release ?? (failed ? (saved?.release ?? null) : null);
    const entry = { release: keep, checkAgainAt: now() + (failed ? RETRY_MS : FRESH_MS) };
    const body = JSON.stringify(entry);
    const headers = { "content-type": "application/json", "cache-control": `max-age=${KEEP_SECONDS}` };
    await cache.put(cacheKey, new Response(body, { headers })).catch(() => undefined);
    return keep;
  };

  let release = saved?.release ?? null;
  if (!saved || (!release && now() >= saved.checkAgainAt)) release = await refresh();
  else if (now() >= saved.checkAgainAt) waitUntil(refresh());
  return release ?? (await readR2Copy(bucket));
}

export const fromContext = (context) => ({
  bucket: context.env.RELEASES,
  cache: caches.default,
  waitUntil: (promise) => context.waitUntil(promise),
});

export function formatSize(bytes) {
  return `${(bytes / 1_000_000).toFixed(1)} MB`;
}

export function formatDate(iso) {
  const date = new Date(iso);
  if (!iso || Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("en-GB", {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "Asia/Dhaka",
  });
}
