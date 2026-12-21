use super::*;
pub fn open(cmd: &str, opt: &Options, history: &[Value]) -> Result<()> {
    let estimate = history
        .iter()
        .map(|v| v.to_string().len())
        .sum::<usize>()
        .div_ceil(4);
    let bar = match memory::window(opt).filter(|&v| v > 0) {
        Some(max) => {
            let ratio = estimate as f64 / max as f64;
            let n = (ratio * 24.).round().min(24.) as usize;
            format!(
                "{}{}  {:.1}%  ~{estimate}/{max}",
                "█".repeat(n),
                "░".repeat(24 - n),
                ratio * 100.
            )
        }
        None => format!("~{estimate} tokens · limit unknown"),
    };
    let text = match cmd {
        "/usage" => opt.session.usage(&opt.profile)?,
        "/status" => {
            let branch = std::process::Command::new("git")
                .args(["branch", "--show-current"])
                .env_remove("MODEL_API_KEY")
                .output()
                .ok()
                .filter(|v| v.status.success())
                .map(|v| clean(String::from_utf8_lossy(&v.stdout).trim()))
                .unwrap_or_default();
            format!("# {}\n\nModel        {}\nProvider     {}\nEffort       {}\nMode         {}\nCredentials  {}\nDirectory    {}\nBranch       {}\nSession ID   {}\n\n# Context\n{bar}\n{}\n\n# Background jobs\n{}",opt.session.name()?,if opt.model.is_empty(){"auto"}else{&opt.model},catalog::label(&opt.profile),opt.effort.as_deref().unwrap_or("—"),session::mode(opt.mode),if opt.key.is_empty(){"missing"}else{"configured"},std::env::current_dir()?.display(),if branch.is_empty(){"—"}else{&branch},opt.session.id,opt.meter.describe(opt,history),opt.jobs.show(None,"list"))
        }
        _ => {
            let mut text = format!(
                "# Working context\n{bar}\n{}\n\n",
                opt.meter.describe(opt, history)
            );
            for (i, m) in history.iter().enumerate() {
                text += &format!(
                    "# {} · {} · ~{} tokens\n{}\n",
                    i + 1,
                    m["role"].as_str().unwrap_or("message"),
                    m.to_string().len().div_ceil(4),
                    m["content"].as_str().unwrap_or("")
                );
                if let Some(calls) = m["tool_calls"].as_array() {
                    for call in calls {
                        text +=
                            &format!("{}\n", call["function"]["arguments"].as_str().unwrap_or(""));
                    }
                }
                text.push('\n');
            }
            text
        }
    };
    plans::view(&mut plans::Plan {
        name: cmd.into(),
        text: clean(&text),
        reviewed: false,
    })
}
