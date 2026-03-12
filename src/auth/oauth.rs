use anyhow::{Context, Result};
use oauth2::basic::BasicClient;
use oauth2::reqwest::async_http_client;
use oauth2::{
    AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, RefreshToken, Scope, TokenResponse, TokenUrl,
};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use crate::config::{self, AccountTokens, Config};

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REDIRECT_PORT: u16 = 8080;

fn build_client(config: &Config) -> Result<BasicClient> {
    let client = BasicClient::new(
        ClientId::new(config.google.client_id.clone()),
        Some(ClientSecret::new(config.google.client_secret.clone())),
        AuthUrl::new(AUTH_URL.to_string())?,
        Some(TokenUrl::new(TOKEN_URL.to_string())?),
    )
    .set_redirect_uri(RedirectUrl::new(format!(
        "http://127.0.0.1:{}",
        REDIRECT_PORT
    ))?);

    Ok(client)
}

pub async fn authenticate(account: &str) -> Result<()> {
    let config = config::load_config()?;
    let client = build_client(&config)?;

    let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

    let (mut auth_url, _csrf_token) = client
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new(
            "https://www.googleapis.com/auth/calendar.readonly".to_string(),
        ))
        .set_pkce_challenge(pkce_challenge)
        .url();

    // Add login_hint to suggest which account to use
    auth_url
        .query_pairs_mut()
        .append_pair("login_hint", account);

    println!("Opening browser for authentication ({})...", account);
    open::that(auth_url.as_str()).context("Failed to open browser")?;

    let code = wait_for_callback()?;
    exchange_code(&client, &code, pkce_verifier, account).await?;

    println!("Authentication successful for {}! Tokens saved.", account);
    Ok(())
}

fn wait_for_callback() -> Result<String> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", REDIRECT_PORT))
        .context("Failed to bind to callback port")?;

    println!("Waiting for OAuth callback on port {}...", REDIRECT_PORT);

    let (mut stream, _) = listener.accept()?;
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;

    let code = request_line
        .split_whitespace()
        .nth(1)
        .and_then(|path| {
            path.split('?')
                .nth(1)
                .and_then(|query| {
                    query.split('&').find_map(|param| {
                        let mut parts = param.splitn(2, '=');
                        if parts.next() == Some("code") {
                            parts.next().map(String::from)
                        } else {
                            None
                        }
                    })
                })
        })
        .context("No authorization code in callback")?;

    let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html><body><h1>Authentication successful!</h1><p>You can close this window.</p></body></html>";
    stream.write_all(response.as_bytes())?;

    Ok(code)
}

async fn exchange_code(
    client: &BasicClient,
    code: &str,
    pkce_verifier: PkceCodeVerifier,
    account: &str,
) -> Result<()> {
    let token_result = client
        .exchange_code(AuthorizationCode::new(code.to_string()))
        .set_pkce_verifier(pkce_verifier)
        .request_async(async_http_client)
        .await
        .context("Failed to exchange authorization code")?;

    let tokens = AccountTokens {
        access_token: token_result.access_token().secret().clone(),
        refresh_token: token_result.refresh_token().map(|t| t.secret().clone()),
        expires_at: token_result.expires_in().map(|d| {
            chrono::Utc::now().timestamp() + d.as_secs() as i64
        }),
    };

    config::save_tokens(account, &tokens)?;
    Ok(())
}

pub async fn get_valid_token(account: &str) -> Result<String> {
    let tokens = config::load_tokens(account)?;

    if let Some(expires_at) = tokens.expires_at {
        if chrono::Utc::now().timestamp() < expires_at - 60 {
            return Ok(tokens.access_token);
        }
    }

    if let Some(refresh_token) = tokens.refresh_token {
        return refresh_access_token(account, &refresh_token).await;
    }

    anyhow::bail!(
        "Token expired and no refresh token available for '{}'. Please run 'butler auth {}'",
        account,
        account
    )
}

async fn refresh_access_token(account: &str, refresh_token: &str) -> Result<String> {
    let config = config::load_config()?;
    let client = build_client(&config)?;

    let token_result = client
        .exchange_refresh_token(&RefreshToken::new(refresh_token.to_string()))
        .request_async(async_http_client)
        .await
        .context("Failed to refresh token")?;

    let tokens = AccountTokens {
        access_token: token_result.access_token().secret().clone(),
        refresh_token: token_result
            .refresh_token()
            .map(|t| t.secret().clone())
            .or_else(|| Some(refresh_token.to_string())),
        expires_at: token_result.expires_in().map(|d| {
            chrono::Utc::now().timestamp() + d.as_secs() as i64
        }),
    };

    config::save_tokens(account, &tokens)?;
    Ok(tokens.access_token)
}
