use super::*;

#[cfg(target_os = "macos")]
const SERVICE: &str = "com.github.shouryan01.shaw";

pub fn load(endpoint: &str) -> Result<String> {
    let env = std::env::var("MODEL_API_KEY").unwrap_or_default();
    if !env.trim().is_empty() {
        return Ok(env.trim().to_owned());
    }
    #[cfg(target_os = "macos")]
    match security_framework::passwords::get_generic_password(
        SERVICE,
        endpoint.trim_end_matches('/'),
    ) {
        Ok(bytes) => return String::from_utf8(bytes).context("Invalid Keychain entry"),
        Err(e) if e.code() == -25300 => {}
        Err(e) => return Err(e).context("Cannot read shaw key from Keychain"),
    }
    #[cfg(not(target_os = "macos"))]
    let _ = endpoint;
    Ok(String::new())
}

pub fn save(endpoint: &str, key: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    security_framework::passwords::set_generic_password(
        SERVICE,
        endpoint.trim_end_matches('/'),
        key.as_bytes(),
    )
    .context("Cannot save API key in Keychain")?;
    #[cfg(not(target_os = "macos"))]
    let _ = (endpoint, key);
    Ok(())
}
