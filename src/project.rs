use super::*;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn directories(cwd: &Path) -> Vec<&Path> {
    let root = cwd
        .ancestors()
        .find(|p| p.join(".git").exists())
        .unwrap_or(cwd);
    let mut dirs = vec![cwd];
    while *dirs.last().unwrap() != root {
        dirs.push(dirs.last().unwrap().parent().unwrap());
    }
    dirs.reverse();
    dirs
}

fn read(path: &Path, limit: usize) -> Result<String> {
    anyhow::ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular file: {}",
        path.display()
    );
    let mut text = String::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_string(&mut text)?;
    anyhow::ensure!(
        text.len() <= limit,
        "Instruction budget exceeded at {}",
        path.display()
    );
    Ok(text)
}

pub fn instructions(cwd: &Path) -> Result<String> {
    let mut text = String::new();
    let mut remaining = 16384;
    for dir in directories(cwd) {
        let path = dir.join("AGENTS.md");
        if path.try_exists()? {
            let file = read(&path, remaining)
                .with_context(|| format!("Cannot load {}", path.display()))?;
            remaining -= file.len();
            text.push_str(&format!("\nProject guidance ({}):\n{file}", path.display()));
        }
    }
    Ok(text)
}

pub fn skills() -> Result<BTreeMap<String, PathBuf>> {
    let cwd = std::env::current_dir()?;
    let mut skills = BTreeMap::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    for base in home.as_deref().into_iter().chain(directories(&cwd)) {
        let root = base.join(".agents/skills");
        if !root.try_exists()? {
            continue;
        }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let file = entry.path().join("SKILL.md");
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.contains(|c: char| c.is_control() || c.is_whitespace()) && file.is_file() {
                skills.insert(name, file);
            }
        }
    }
    Ok(skills)
}

pub fn skill(prompt: &str) -> Result<String> {
    let Some(name) = prompt
        .strip_prefix("/skills ")
        .and_then(|s| s.split_whitespace().next())
    else {
        return Ok(String::new());
    };
    let list = skills()?;
    let file = list
        .get(name)
        .context("Unknown skill. Use /skills to list available names.")?;
    let text = read(file, 32768)?;
    Ok(format!(
        "\nSelected skill ({}) for this turn:\n{text}",
        file.display()
    ))
}

#[test]
fn scope_and_budget() -> Result<()> {
    let root = tempfile::tempdir()?;
    let sub = root.path().join("sub");
    fs::create_dir(&sub)?;
    fs::write(root.path().join("AGENTS.md"), "parent")?;
    fs::write(sub.join("AGENTS.md"), "local")?;
    assert!(!instructions(&sub)?.contains("parent"));
    fs::create_dir(root.path().join(".git"))?;
    let s = instructions(&sub)?;
    assert!(s.find("parent").unwrap() < s.find("local").unwrap());
    fs::write(sub.join("AGENTS.md"), "a".repeat(16384))?;
    assert!(instructions(&sub).is_err());
    Ok(())
}
