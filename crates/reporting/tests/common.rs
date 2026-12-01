#![allow(
    clippy::missing_panics_doc,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use std::time::Duration;

use recon_interfaces::secrets_interface::secret_state::SecuredSecret;
use reporting::{config::Config, initialize_server};

pub struct TestApp {
    pub base_url: String,
    pub config: Config<SecuredSecret>,
}

impl TestApp {
    pub async fn new() -> Self {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let workspace_root = std::path::Path::new(manifest_dir)
            .parent()
            .expect("Failed to get parent")
            .parent()
            .expect("Failed to get workspace root");

        let config_path = workspace_root
            .join("config")
            .join("reporting")
            .join("test.toml");

        let secured_config =
            Config::with_config_path(Some(config_path)).expect("Failed to load test configuration");

        let (server, port, config) = initialize_server(secured_config.clone())
            .await
            .expect("Failed to initialize test server");

        tokio::spawn(server);

        tokio::time::sleep(Duration::from_millis(100)).await;

        let base_url = format!("http://{}:{}", config.server.host, port);

        Self {
            base_url,
            config: secured_config,
        }
    }

    pub async fn get(&self, path: &str) -> reqwest::Response {
        reqwest::get(format!("{}{path}", self.base_url))
            .await
            .expect("Failed to send request")
    }
}
