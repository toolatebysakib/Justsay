//! Looks up the newest release on GitHub. The app only tells the user about it and opens the
//! download page; nothing is downloaded or installed here.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

use crate::error::{KothaError, Result};

pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/toolatebysakib/Justsay/releases/latest";
/// Redirects to the page of the newest release. Unlike the API it has no small hourly limit, which
/// other programs on the same network may have used up.
const LATEST_RELEASE_PAGE: &str = "https://github.com/toolatebysakib/Justsay/releases/latest";
pub const DOWNLOAD_PAGE: &str = "https://justsay.sakibulhasan.bd/#download";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    /// `None` when nothing has been released yet.
    pub latest: Option<String>,
    pub newer: bool,
    pub published_at: Option<String>,
    pub page: String,
}

/// "v2.5.0" -> (2, 5, 0). A pre-release such as "2.6.0-beta" gives `None`, so nobody is told to
/// install one.
fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let raw = raw.trim().trim_start_matches(['v', 'V']);
    let mut parts = raw.split('.').map(|p| p.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?);
    parts.next().is_none().then_some(version)
}

fn read_release(release: &Value, current: &str) -> UpdateInfo {
    let text = |name: &str| release.get(name).and_then(|v| v.as_str()).map(str::to_string);
    let hidden = ["draft", "prerelease"]
        .iter()
        .any(|name| release.get(name).and_then(|v| v.as_bool()) == Some(true));
    let latest = text("tag_name").filter(|tag| !hidden && parse_version(tag).is_some());
    let newer = match (latest.as_deref().and_then(parse_version), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    };
    UpdateInfo {
        current: current.to_string(),
        published_at: latest.as_ref().and_then(|_| text("published_at")),
        latest: latest.map(|tag| tag.trim_start_matches(['v', 'V']).to_string()),
        newer,
        page: DOWNLOAD_PAGE.to_string(),
    }
}

/// Asks GitHub for the newest release. Sends nothing about the user or the PC.
pub async fn check_for_update(current: &str) -> Result<UpdateInfo> {
    check_at(LATEST_RELEASE_API, LATEST_RELEASE_PAGE, current).await
}

async fn check_at(url: &str, page: &str, current: &str) -> Result<UpdateInfo> {
    let http = |e: reqwest::Error| KothaError::Http(e.without_url().to_string());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        // GitHub refuses requests without a user agent.
        .user_agent("Justsay-update-check")
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(http)?;
    let response = client
        .get(url)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(http)?;
    match response.status().as_u16() {
        // No release has been published.
        404 => Ok(read_release(&Value::Null, current)),
        200 => Ok(read_release(&response.json::<Value>().await.map_err(http)?, current)),
        code @ (403 | 429) => {
            let answer = client.get(page).send().await.map_err(http)?;
            let location = answer.headers().get("location").and_then(|v| v.to_str().ok());
            match location.and_then(|to| to.split_once("/releases/tag/")) {
                Some((_, tag)) => Ok(read_release(&serde_json::json!({ "tag_name": tag }), current)),
                None => Err(KothaError::Http(format!("GitHub answered with code {code}"))),
            }
        }
        code => Err(KothaError::Http(format!("GitHub answered with code {code}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gemini_rest::fake::serve;
    use serde_json::json;

    #[test]
    fn only_a_higher_finished_version_counts_as_new() {
        let newer = |tag: &str, current: &str| read_release(&json!({ "tag_name": tag }), current).newer;
        assert!(newer("v2.5.1", "2.5.0"));
        assert!(newer("v2.10.0", "2.9.9"));
        assert!(newer("3.0", "2.5.0"));
        assert!(!newer("v2.5.0", "2.5.0"));
        assert!(!newer("v2.4.0", "2.5.0"));
        assert!(!newer("v2.6.0-beta.1", "2.5.0"));
        assert!(!newer("nightly", "2.5.0"));
        let draft = read_release(&json!({ "tag_name": "v9.0.0", "prerelease": true }), "2.5.0");
        assert_eq!((draft.latest, draft.newer), (None, false));
    }

    #[tokio::test]
    async fn reads_the_release_and_survives_there_being_none() {
        let (port, seen) = serve(|r| {
            if r.head.contains("/none") {
                (404, json!({ "message": "Not Found" }), 0)
            } else if r.head.contains("/busy") {
                (403, json!({ "message": "rate limit" }), 0)
            } else {
                (200, json!({ "tag_name": "v9.1.0", "published_at": "2027-01-02T03:04:05Z" }), 0)
            }
        })
        .await;
        let url = |path: &str| format!("http://127.0.0.1:{port}{path}");
        let info = check_at(&url("/latest"), &url("/page"), "2.5.0").await.unwrap();
        assert_eq!(info.latest.as_deref(), Some("9.1.0"));
        assert_eq!(info.published_at.as_deref(), Some("2027-01-02T03:04:05Z"));
        assert!(info.newer);
        assert!(!check_at(&url("/none"), &url("/page"), "2.5.0").await.unwrap().newer);
        assert!(check_at(&url("/busy"), &url("/page"), "2.5.0").await.is_err());
        assert!(seen.lock().unwrap()[0].head.to_lowercase().contains("user-agent: justsay-update-check"));
    }
}
