use anyhow::{ensure, Context, Result};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

fn directory() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("Missing HOME")?);
    ensure!(home.is_absolute(), "HOME must be an absolute path");
    Ok(home.join(".config/shaw"))
}

fn read(dir: &Path) -> Result<BTreeMap<String, String>> {
    read_file(dir, "credentials.json")
}
fn read_file(dir: &Path, name: &str) -> Result<BTreeMap<String, String>> {
    let path = dir.join(name);
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(err) => return Err(err).with_context(|| format!("Cannot open {name}")),
    };
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
        "Expected a private {name} file owned by you (chmod 600)"
    );
    serde_json::from_reader(file).with_context(|| format!("Invalid {name}"))
}

pub fn load(endpoint: &str) -> Result<String> {
    let key = std::env::var("MODEL_API_KEY").unwrap_or_default();
    if !key.trim().is_empty() {
        return Ok(key.trim().to_owned());
    }
    Ok(read(&directory()?)?
        .remove(endpoint.trim_end_matches('/'))
        .unwrap_or_default())
}
pub fn save(endpoint: &str, key: &str) -> Result<()> {
    store(&directory()?, endpoint, key)
}
fn store(dir: &Path, endpoint: &str, key: &str) -> Result<()> {
    let mut keys = read(dir)?;
    keys.insert(endpoint.trim_end_matches('/').to_owned(), key.to_owned());
    write_file(dir, "credentials.json", &keys)
}
fn write_file(dir: &Path, name: &str, keys: &BTreeMap<String, String>) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0,
        "Expected a secure shaw configuration directory owned by you"
    );
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    serde_json::to_writer_pretty(&mut tmp, &keys)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name))?;
    Ok(())
}

#[test]
fn private_endpoint_keys() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("shaw");
    store(&dir, "a/", "first")?;
    store(&dir, "b", "second")?;
    store(&dir, "a", "replacement")?;
    let keys = read(&dir)?;
    assert_eq!(keys["a"], "replacement");
    assert_eq!(keys["b"], "second");
    let file = dir.join("credentials.json");
    assert_eq!(file.metadata()?.mode() & 0o777, 0o600);
    fs::set_permissions(file, fs::Permissions::from_mode(0o644))?;
    assert!(read(&dir).is_err());
    Ok(())
}

pub fn saved() -> Result<BTreeMap<String, String>> {
    read(&directory()?)
}

pub fn endpoint(value: &str) -> Result<String> {
    let url = match value {
        "meta" | "muse" => "https://api.meta.ai/v1",
        "openrouter" => "https://openrouter.ai/api/v1",
        "openai" => "https://api.openai.com/v1",
        other => other,
    };
    let parsed =
        reqwest::Url::parse(url).context("Use meta, openrouter, openai or a full API base URL")?;
    let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    ensure!(
        (parsed.scheme() == "https" || local && parsed.scheme() == "http")
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.query().is_none()
            && parsed.fragment().is_none(),
        "Use HTTPS or local HTTP without embedded credentials, query or fragment"
    );
    Ok(url.trim_end_matches('/').to_owned())
}

pub fn remember_model(profile: &str, model: &str) -> Result<()> {
    if model.is_empty() {
        return Ok(());
    }
    write_file(
        &directory()?,
        "model.json",
        &BTreeMap::from([
            ("profile".into(), profile.to_owned()),
            ("model".into(), model.to_owned()),
        ]),
    )
}
pub fn last_model() -> Result<Option<(String, String)>> {
    let mut values = read_file(&directory()?, "model.json")?;
    Ok(values.remove("profile").zip(values.remove("model")))
}
