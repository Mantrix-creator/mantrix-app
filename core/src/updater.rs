use anyhow::Result;
use semver::Version;
use serde::Deserialize;
use log::{info, warn};

#[derive(Deserialize, Debug)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
    pub body: Option<String>,
}

pub struct UpdateChecker {
    current_version: String,
    repo_owner: String,
    repo_name: String,
}

impl UpdateChecker {
    pub fn new(current_version: &str) -> Self {
        Self {
            current_version: current_version.to_string(),
            repo_owner: "mantrix-ai".to_string(), // Future placeholder
            repo_name: "mantrix".to_string(),
        }
    }

    pub async fn check_for_updates(&self) -> Result<Option<Release>> {
        let client = reqwest::Client::builder()
            .user_agent("Mantrix-Update-Checker")
            .build()?;
        
        // Note: For now we use a generic placeholder or the user's github if provided.
        // If we don't have a real repo yet, we'll gracefully return None.
        let url = format!("https://api.github.com/repos/{}/{}/releases/latest", 
            self.repo_owner, self.repo_name);

        info!("Checking for updates at {}", url);
        
        let response = match client.get(&url).send().await {
            Ok(res) => res,
            Err(e) => {
                warn!("Update check failed: {}", e);
                return Ok(None);
            }
        };

        if !response.status().is_success() {
            return Ok(None);
        }

        let release: Release = response.json().await?;
        let latest_ver = Version::parse(release.tag_name.trim_start_matches('v'))?;
        let current_ver = Version::parse(&self.current_version)?;

        if latest_ver > current_ver {
            Ok(Some(release))
        } else {
            Ok(None)
        }
    }
}
