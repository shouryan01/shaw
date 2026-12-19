use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};
async fn read(mut pipe: impl AsyncRead + Unpin) -> Result<String> {
    let mut data = vec![];
    let mut buf = [0; 4096];
    let mut total = 0;
    loop {
        let n = pipe.read(&mut buf).await?;
        if n == 0 {
            break;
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
    let mut child = Command::new("/bin/bash")
        .args(["--noprofile", "--norc", "-c", cmd])
        .env_remove("MODEL_API_KEY")
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut guard = Cleanup(child.id().unwrap());
    let (stdout, stderr, status) = tokio::try_join!(
        read(child.stdout.take().unwrap()),
        read(child.stderr.take().unwrap()),
        async { Ok::<_, anyhow::Error>(child.wait().await?) }
    )?;
    guard.0 = 0;
    Ok(format!("{status}\n{stdout}\n{stderr}"))
}
