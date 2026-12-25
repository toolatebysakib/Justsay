// Copies the files of a GitHub release into the R2 bucket, then writes latest.json, which the
// website uses when GitHub does not answer. Older files stay.
//
//   node scripts/mirror-release.js            shows what would be copied (newest release)
//   node scripts/mirror-release.js v2.5.0 --upload
//
// If GitHub answers with 403, set GITHUB_TOKEN="$(gh auth token)" for the command.
// Uploading needs CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID in the environment.
import { createHash } from "node:crypto";
import { formatSize, MANIFEST_KEY, readGithubRelease, REPO } from "../lib/releases.js";

const BUCKET = "justsay-releases";
const args = process.argv.slice(2);
const upload = args.includes("--upload");
const tag = args.find((a) => !a.startsWith("--"));

function stop(message) {
  console.error(message);
  process.exit(1);
}

const github = { "user-agent": "justsay-mirror", accept: "application/vnd.github+json" };
// Without a token GitHub allows only 60 requests an hour for each address.
if (process.env.GITHUB_TOKEN) github.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
const where = tag ? `tags/${encodeURIComponent(tag)}` : "latest";
const answer = await fetch(`https://api.github.com/repos/${REPO}/releases/${where}`, { headers: github });
if (answer.status === 404) stop(tag ? `There is no release ${tag}.` : "There is no published release yet.");
if (!answer.ok) stop(`GitHub answered with ${answer.status}.`);
const json = await answer.json();
const release = readGithubRelease(json);
if (!release) stop("This release is a draft or a pre-release, or has no Windows installer.");

const { CLOUDFLARE_API_TOKEN: token, CLOUDFLARE_ACCOUNT_ID: account } = process.env;
if (upload && !(token && account)) stop("Set CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID first.");

async function put(key, body, type) {
  const path = key.split("/").map(encodeURIComponent).join("/");
  const url = `https://api.cloudflare.com/client/v4/accounts/${account}/r2/buckets/${BUCKET}/objects/${path}`;
  const result = await fetch(url, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}`, "content-type": type },
    body,
  });
  if (!result.ok) stop(`R2 refused ${key}: ${result.status} ${(await result.text()).slice(0, 300)}`);
}

const manifest = { version: release.version, publishedAt: release.publishedAt, files: {} };
for (const [kind, file] of Object.entries(release.files)) {
  const key = `v${release.version}/${file.name}`;
  const response = await fetch(file.url);
  if (!response.ok) stop(`Could not download ${file.name}: ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  const sha256 = createHash("sha256").update(bytes).digest("hex");
  const expected = json.assets.find((a) => a.name === file.name)?.digest;
  if (bytes.length !== file.size) stop(`${file.name} arrived incomplete.`);
  if (expected?.startsWith("sha256:") && expected !== `sha256:${sha256}`) stop(`${file.name} is damaged.`);
  if (upload) await put(key, bytes, "application/octet-stream");
  console.log(`${upload ? "copied" : "would copy"} ${kind.padEnd(9)} ${key}  ${formatSize(file.size)}  ${sha256}`);
  manifest.files[kind] = { name: file.name, size: file.size, key, sha256 };
}
// Last, so that it never names a file that is not there.
if (upload) await put(MANIFEST_KEY, JSON.stringify(manifest, null, 2), "application/json");
console.log(`${upload ? "wrote" : "would write"} ${MANIFEST_KEY} for version ${release.version}`);
