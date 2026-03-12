use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub google: GoogleConfig,
}

#[derive(Debug, Deserialize)]
pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: String,
    pub accounts: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccountTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct TokenStore {
    pub accounts: HashMap<String, AccountTokens>,
}

pub fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("com", "butler", "butler")
        .context("Could not determine config directory")
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(project_dirs()?.config_dir().to_path_buf())
}

pub fn data_dir() -> Result<PathBuf> {
    Ok(project_dirs()?.data_dir().to_path_buf())
}

pub fn config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.toml"))
}

pub fn tokens_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("tokens.json"))
}

pub fn db_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("butler.db"))
}

pub fn load_config() -> Result<Config> {
    let path = config_path()?;
    let contents = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read config from {:?}", path))?;
    let config: Config = toml::from_str(&contents)
        .context("Failed to parse config.toml")?;
    Ok(config)
}

pub fn load_token_store() -> Result<TokenStore> {
    let path = tokens_path()?;
    if !path.exists() {
        return Ok(TokenStore::default());
    }
    let contents = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read tokens from {:?}", path))?;
    let store: TokenStore = serde_json::from_str(&contents)
        .context("Failed to parse tokens.json")?;
    Ok(store)
}

pub fn load_tokens(account: &str) -> Result<AccountTokens> {
    let store = load_token_store()?;
    store
        .accounts
        .get(account)
        .cloned()
        .with_context(|| format!("No tokens found for account '{}'. Run 'butler auth {}'", account, account))
}

pub fn save_tokens(account: &str, tokens: &AccountTokens) -> Result<()> {
    let path = tokens_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut store = load_token_store().unwrap_or_default();
    store.accounts.insert(account.to_string(), tokens.clone());

    let contents = serde_json::to_string_pretty(&store)?;
    fs::write(&path, contents)?;
    Ok(())
}
