use super::*;
use std::{
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
static PLAYING: AtomicBool = AtomicBool::new(false);
fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".config/shaw/sound"))
}
pub fn load() -> usize {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| s.parse().ok())
        .filter(|n: &usize| *n < 3)
        .unwrap_or(0)
}
pub fn select(mode: &mut usize) -> Result<()> {
    if let Some(i) = plans::choose(
        "Sound effects",
        &["Off".into(), "Notifications only".into(), "Full".into()],
        false,
    )? {
        let p = path().context("Missing HOME")?;
        let dir = p.parent().unwrap();
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        write!(file, "{i}")?;
        file.persist(p)?;
        *mode = i;
    }
    Ok(())
}
pub fn play(mode: usize, cue: &str) {
    if mode == 0 || mode == 1 && !matches!(cue, "success" | "error") {
        return;
    }
    macro_rules! audio{($($s:literal),*)=>{match cue{$($s=>include_bytes!(concat!("../../assets/sounds/",$s,".caf")).as_slice(),)*_=>return}}}
    let data = audio!("bloom", "press", "click", "release", "toggle", "success", "error");
    if PLAYING.swap(true, Ordering::Relaxed) {
        return;
    }
    if std::thread::Builder::new()
        .spawn(move || {
            let _ = play_file(data);
            PLAYING.store(false, Ordering::Relaxed);
        })
        .is_err()
    {
        PLAYING.store(false, Ordering::Relaxed)
    }
}
fn play_file(data: &[u8]) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut file = tempfile::Builder::new().suffix(".caf").tempfile()?;
    file.write_all(data)?;
    let mut cmd = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/afplay")
    } else {
        let mut c = Command::new("ffplay");
        c.args(["-nodisp", "-autoexit"]);
        c
    };
    cmd.arg(file.path())
        .env_remove("MODEL_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(())
}
