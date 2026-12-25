import assert from "node:assert/strict";
import { test } from "node:test";
import { formatDate, formatSize, latestRelease, pickFiles, readGithubRelease, REPO } from "../lib/releases.js";
import { onRequest } from "../functions/download/[kind].js";

const asset = (name, size = 5_000_000) => ({
  name,
  size,
  state: "uploaded",
  browser_download_url: `https://github.com/${REPO}/releases/download/v2.5.0/${name}`,
});
const ALL = [
  "Justsay_2.5.0_x64_en-US.msi",
  "Justsay_2.5.0_x64-portable.exe",
  "Justsay_2.5.0_x64-setup.exe",
  "Justsay_2.5.0_aarch64.dmg",
  "Justsay_2.5.0_amd64.deb",
  "Justsay_2.5.0_amd64.AppImage",
].map((n) => asset(n));
const RELEASE = { tag_name: "v2.5.0", published_at: "2026-12-26T20:00:00Z", assets: ALL };

function setup(answers) {
  const store = new Map();
  const jobs = [];
  const state = { time: 1_000_000, asked: 0 };
  const objects = {};
  const options = {
    now: () => state.time,
    waitUntil: (p) => jobs.push(p),
    cache: {
      match: async (key) => store.get(key)?.clone(),
      put: async (key, value) => void store.set(key, value),
    },
    bucket: {
      get: async (key) =>
        objects[key] && { json: async () => objects[key], body: "file", size: 4, httpEtag: '"x"' },
    },
    fetcher: async () => {
      const next = answers[Math.min(state.asked++, answers.length - 1)];
      if (next instanceof Error) throw next;
      return typeof next === "number" ? new Response("{}", { status: next }) : Response.json(next);
    },
  };
  return { options, state, objects, settle: () => Promise.all(jobs) };
}

test("picks the right file for each system, also when names change", () => {
  const names = (list) =>
    Object.fromEntries(Object.entries(pickFiles(list.map((n) => ({ name: n })))).map(([k, f]) => [k, f.name]));
  assert.deepEqual(names(ALL.map((a) => a.name)), {
    windows: "Justsay_2.5.0_x64-setup.exe",
    portable: "Justsay_2.5.0_x64-portable.exe",
    mac: "Justsay_2.5.0_aarch64.dmg",
    linux: "Justsay_2.5.0_amd64.AppImage",
  });
  assert.deepEqual(names(["JustSay.Portable.exe", "just-say-Installer.EXE"]), {
    windows: "just-say-Installer.EXE",
    portable: "JustSay.Portable.exe",
  });
  assert.deepEqual(names(["Justsay-Portable.exe", "latest.json"]), { portable: "Justsay-Portable.exe" });
});

test("does not offer drafts, unfinished uploads or files from elsewhere", () => {
  assert.equal(readGithubRelease({ ...RELEASE, draft: true }), null);
  assert.equal(readGithubRelease({ ...RELEASE, prerelease: true }), null);
  assert.equal(readGithubRelease({ ...RELEASE, assets: [{ ...ALL[2], state: "starter" }] }), null);
  const foreign = { ...ALL[2], browser_download_url: "https://example.com/a-setup.exe" };
  assert.equal(readGithubRelease({ ...RELEASE, assets: [foreign] }), null);
  assert.equal(readGithubRelease(RELEASE).version, "2.5.0");
});

test("asks GitHub once in five minutes and then refreshes behind the visitor's back", async () => {
  const { options, state, settle } = setup([RELEASE, { ...RELEASE, tag_name: "v2.6.0" }]);
  for (let i = 0; i < 5; i += 1) assert.equal((await latestRelease(options)).version, "2.5.0");
  assert.equal(state.asked, 1);
  state.time += 6 * 60_000;
  assert.equal((await latestRelease(options)).version, "2.5.0");
  await settle();
  assert.equal((await latestRelease(options)).version, "2.6.0");
  assert.equal(state.asked, 2);
});

test("keeps the last answer while GitHub is unavailable", async () => {
  const { options, state, settle } = setup([RELEASE, 403, new Error("offline")]);
  await latestRelease(options);
  for (let i = 0; i < 2; i += 1) {
    state.time += 6 * 60_000;
    assert.equal((await latestRelease(options)).version, "2.5.0");
    await settle();
  }
  // One good answer, then two failures that each try the API and the normal page.
  assert.equal(state.asked, 5);
});

test("a withdrawn release is not offered any more", async () => {
  const { options, state, settle } = setup([RELEASE, 404]);
  await latestRelease(options);
  state.time += 6 * 60_000;
  await latestRelease(options);
  await settle();
  assert.equal((await latestRelease(options)).version, "2.4.0");
});

test("falls back to the copy in R2, and before that exists to 2.4.0", async () => {
  for (const answer of [404, 403, new Error("offline"), { ...RELEASE, assets: [] }]) {
    const { options, objects, state } = setup([answer]);
    assert.equal((await latestRelease(options)).version, "2.4.0");
    const asked = state.asked;
    objects["latest.json"] = { version: "2.5.0", files: { windows: { key: "v2.5.0/a.exe", name: "a.exe" } } };
    const copy = await latestRelease(options);
    assert.deepEqual([copy.version, copy.source], ["2.5.0", "r2"]);
    assert.equal(state.asked, asked, "GitHub is not asked again at once");
  }
});

test("the download route redirects, streams the copy, and says when there is no file", async () => {
  const run = async (answer, kind, method = "GET") => {
    const { options, objects } = setup([answer]);
    objects["Justsay-v2.4.0-Portable-x64.exe"] = {};
    globalThis.caches = { default: options.cache };
    globalThis.fetch = options.fetcher;
    return onRequest({
      request: new Request("https://x.test/", { method }),
      params: { kind },
      env: { RELEASES: options.bucket },
      waitUntil: options.waitUntil,
    });
  };
  const found = await run(RELEASE, "windows");
  assert.equal(found.status, 302);
  assert.match(found.headers.get("location"), /Justsay_2\.5\.0_x64-setup\.exe$/);
  const copy = await run(404, "portable");
  assert.equal(copy.status, 200);
  assert.match(copy.headers.get("content-disposition"), /Justsay-v2\.4\.0-Portable-x64\.exe/);
  assert.equal((await run(404, "mac")).status, 404);
  assert.equal((await run(RELEASE, "android")).status, 404);
  assert.equal((await run(RELEASE, "windows", "POST")).status, 405);
});

test("writes sizes and dates for people", () => {
  assert.equal(formatSize(4043864), "4.0 MB");
  assert.equal(formatDate("2026-12-26T20:00:00Z"), "27 December 2026");
  assert.equal(formatDate(null), "");
});

test("finds the newest version without the API", async () => {
  const { askGithubPages } = await import("../lib/releases.js");
  const seen = [];
  const fetcher = async (url) => {
    seen.push(url);
    if (url.endsWith("/latest")) {
      return new Response(null, { status: 302, headers: { location: `https://github.com/${"toolatebysakib/Justsay"}/releases/tag/v2.6.0` } });
    }
    if (url.endsWith(".dmg") || url.endsWith(".AppImage")) return new Response(null, { status: 404 });
    return new Response(null, { headers: { "content-length": "123", "last-modified": "Fri, 25 Dec 2026 03:33:00 GMT" } });
  };
  const release = await askGithubPages(fetcher);
  assert.equal(release.version, "2.6.0");
  assert.deepEqual(Object.keys(release.files).sort(), ["portable", "windows"]);
  assert.equal(release.files.windows.url, "https://github.com/toolatebysakib/Justsay/releases/download/v2.6.0/Justsay_2.6.0_x64-setup.exe");
  assert.equal(release.publishedAt, "2026-12-25T03:33:00.000Z");
});

test("an unfinished release without a Windows file is not offered", async () => {
  const { askGithubPages } = await import("../lib/releases.js");
  const fetcher = async (url) =>
    url.endsWith("/latest")
      ? new Response(null, { status: 302, headers: { location: "https://github.com/toolatebysakib/Justsay/releases/tag/v2.6.0" } })
      : new Response(null, { status: 404 });
  await assert.rejects(askGithubPages(fetcher));
});
