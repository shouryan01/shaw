use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{path::Path, sync::Arc};
use tokio::{io::AsyncReadExt, process::Command};

const LIMIT: usize = 5 * 1024 * 1024;
#[derive(Clone, Default)]
pub struct Images {
    urls: Vec<Arc<String>>,
    size: usize,
}
impl Images {
    pub fn count(&self) -> usize {
        self.urls.len()
    }
    pub fn empty(&self) -> bool {
        self.urls.is_empty()
    }
    pub async fn attach(&mut self, path: Option<&str>) -> Result<()> {
        let data = if let Some(path) = path {
            let path = Path::new(path.trim_matches(['\'', '"']));
            anyhow::ensure!(path.metadata()?.is_file(), "Choose a regular image file");
            let mut bytes = Vec::new();
            tokio::fs::File::open(path)
                .await?
                .take(LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .await?;
            bytes
        } else {
            tokio::time::timeout(std::time::Duration::from_secs(3), clipboard())
                .await
                .context("Clipboard timed out")??
        };
        anyhow::ensure!(
            self.size + data.len() <= LIMIT && self.count() < 4,
            "Limit: 4 images and 5 MiB total"
        );
        let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if data.starts_with(b"\xff\xd8\xff") {
            "jpeg"
        } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
            "webp"
        } else {
            bail!("Choose a PNG, JPEG or WebP image")
        };
        self.urls.push(Arc::new(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(&data)
        )));
        self.size += data.len();
        Ok(())
    }
    pub fn apply(&self, body: &mut Value) -> Result<()> {
        if self.empty() {
            return Ok(());
        }
        let message = body["messages"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .rev()
            .find(|m| m["role"] == "user")
            .context("Image needs a user prompt")?;
        let mut parts = vec![json!({"type":"text","text":message["content"].take()})];
        for url in &self.urls {
            parts.push(json!({"type":"image_url","image_url":{"url":url.as_str()}}));
        }
        message["content"] = Value::Array(parts);
        Ok(())
    }
}
async fn clipboard() -> Result<Vec<u8>> {
    #[cfg(target_os = "macos")]
    let (program, args) = (
        "/usr/bin/osascript",
        vec![
            "-l",
            "JavaScript",
            "-e",
            r#"
        ObjC.import('AppKit');
        const image = $.NSImage.alloc.initWithPasteboard($.NSPasteboard.generalPasteboard);
        const bitmap = $.NSBitmapImageRep.imageRepWithData(image.TIFFRepresentation);
        ObjC.unwrap(bitmap.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({})).base64EncodedStringWithOptions(0))
    "#,
        ],
    );
    #[cfg(not(target_os = "macos"))]
    let (program, args) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-paste", vec!["--no-newline", "--type", "image/png"])
    } else {
        (
            "xclip",
            vec!["-selection", "clipboard", "-t", "image/png", "-o"],
        )
    };
    use std::process::Stdio;
    let mut child = Command::new(program)
        .args(args)
        .env_remove("MODEL_API_KEY")
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("Could not start {program}"))?;
    let mut data = Vec::new();
    let max = LIMIT * 4 / 3 + 8;
    child
        .stdout
        .take()
        .unwrap()
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .await?;
    anyhow::ensure!(data.len() <= max, "Clipboard image too large");
    anyhow::ensure!(
        child.wait().await?.success() && !data.is_empty(),
        "No image on clipboard"
    );
    #[cfg(target_os = "macos")]
    let data = STANDARD.decode(std::str::from_utf8(&data)?.trim())?;
    Ok(data)
}
