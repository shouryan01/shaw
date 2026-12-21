use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};
async fn read(mut pipe: impl AsyncRead + Unpin, log: Option<jobs::Log>) -> Result<String> {
    let mut data = vec![];
    let mut buf = [0; 4096];
    let mut total = 0;
    loop {
        let n = pipe.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        if let Some(l) = &log {
            l.push(&buf[..n])
        }
        total += n;
        data.extend_from_slice(&buf[..n.min(16384 - data.len())]);
    }
    let mut s = String::from_utf8_lossy(&data).into_owned();
    if total > data.len() {
        s.push_str("\n[truncated at 16384 bytes]")
    }
    Ok(s)
}
struct Cleanup(u32);
impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                libc::kill(-(self.0 as i32), libc::SIGKILL);
            }
        }
    }
}
pub async fn run(cmd: &str) -> Result<String> {
    execute(cmd, false).await
}
pub async fn execute(cmd: &str, restricted: bool) -> Result<String> {
    capture(cmd, restricted, None).await
}
pub async fn capture(cmd: &str, restricted: bool, log: Option<jobs::Log>) -> Result<String> {
    let mut bash = Command::new("/bin/bash");
    bash.args(["--noprofile", "--norc", "-c"]);
    if restricted {
        match inspect_args(cmd) {
            Ok(args) => {
                bash.env_clear().args(["exec \"$@\"", "shaw"]).args(args);
            }
            Err(e) => return Ok(format!("Read-only mode denied command: {e}")),
        }
    } else {
        bash.arg(cmd);
    }
    let mut child = bash
        .env_remove("MODEL_API_KEY")
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut guard = Cleanup(child.id().unwrap());
    let (stdout, stderr, status) = tokio::try_join!(
        read(child.stdout.take().unwrap(), log.clone()),
        read(child.stderr.take().unwrap(), log),
        async { Ok::<_, anyhow::Error>(child.wait().await?) }
    )?;
    guard.0 = 0;
    Ok(format!("{status}\n{stdout}\n{stderr}"))
}

fn inspect_args(cmd: &str) -> Result<Vec<String>> {
    let mut words = cmd.split_whitespace();
    let tool = words.next().context("empty command")?;
    anyhow::ensure!(
        matches!(tool, "ls" | "cat" | "head" | "tail" | "grep" | "pwd"),
        "unsupported command"
    );
    let mut args = vec![format!("/bin/{tool}")];
    if !std::path::Path::new(&args[0]).exists() {
        args[0] = format!("/usr/bin/{tool}")
    }
    if tool == "grep" {
        args.extend(["-n".into(), "-F".into()]);
    }
    args.push("--".into());
    if tool == "pwd" {
        anyhow::ensure!(words.next().is_none(), "unexpected argument");
        args.pop();
        return Ok(args);
    }
    if tool == "grep" {
        args.push(words.next().context("missing pattern")?.into())
    }
    let root = std::env::current_dir()?;
    let mut count = 0;
    for word in words {
        anyhow::ensure!(
            !word.starts_with('-')
                && word
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._-/".contains(c)),
            "literal paths only"
        );
        let path = std::path::Path::new(word);
        anyhow::ensure!(
            path.components().all(|c| matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )),
            "relative paths only"
        );
        let mut full = root.clone();
        for component in path.components() {
            full.push(component);
            anyhow::ensure!(!full.symlink_metadata()?.is_symlink(), "symlinks disabled");
        }
        anyhow::ensure!(
            full.is_file() || tool == "ls" && full.is_dir(),
            "invalid path"
        );
        anyhow::ensure!(!word.split('/').any(|v|v.starts_with(".env")||matches!(v,"credentials.json"|".ssh"|".git")),"private path");
        args.push(full.to_string_lossy().into_owned());
        count += 1;
    }
    anyhow::ensure!(tool == "ls" || count > 0, "missing file");
    Ok(args)
}
#[test]
fn restricted_commands() {
    assert!(inspect_args("cat Cargo.toml").is_ok());
    for cmd in [
        "cat ../file",
        "touch x",
        "ls > out",
        "ls; pwd",
        "cat $(pwd)",
        "grep x -r .",
        "cat /etc/passwd",
    ] {
        assert!(inspect_args(cmd).is_err())
    }
}

#[tokio::test]
async fn inspection_uses_bash_without_shell_expansion() {
    let text = execute("grep edition Cargo.toml", true).await.unwrap();
    assert!(text.contains("2021"), "{text}");
    assert!(execute("cat Cargo.toml; ls", true)
        .await
        .unwrap()
        .contains("denied"));
}
