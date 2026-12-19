mod provider;
mod shell;
mod ui;
use anyhow::{bail, Context, Result};
use clap::Parser;
use serde_json::{json, Value};
use std::io::Write;
#[derive(Parser, Clone)]
#[command(
    version,
    about = "Shaw · runs Bash directly on your host without approvals or sandboxing"
)]
struct Options {
    #[arg(skip)]
    key: String,
    #[arg(short = 'p', long)]
    prompt: Option<String>,
    #[arg(long, default_value = "muse-spark-1.3")]
    model: String,
    #[arg(skip)]
    effort: Option<String>,
    #[arg(long, default_value = "https://api.meta.ai/v1")]
    base_url: String,
}
enum Event {
    Text(String),
    Command(String),
    Usage(u64),
}
type Output<'a> = dyn Fn(Event) + Send + Sync + 'a;
async fn agent(opt: &Options, messages: &mut Vec<Value>, out: &Output<'_>) -> Result<()> {
    let client = reqwest::Client::builder()
        .read_timeout(std::time::Duration::from_secs(180))
        .build()?;
    loop {
        let msg = provider::complete(&client, opt, messages, out).await?;
        let calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        messages.push(msg);
        if calls.is_empty() {
            return Ok(());
        }
        for call in calls {
            let args: Value =
                serde_json::from_str(call["function"]["arguments"].as_str().unwrap())?;
            let cmd = args["command"].as_str().context("Missing command")?;
            out(Event::Command(cmd.into()));
            let result = shell::run(cmd).await?;
            messages.push(json!({"role":"tool","tool_call_id":call["id"],"content":result}));
        }
    }
}
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}
#[tokio::main(flavor = "current_thread")]
pub async fn run() -> Result<()> {
    let mut opt = Options::parse();
    opt.key = std::env::var("MODEL_API_KEY")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mut messages = vec![
        json!({"role":"system","content":"You are Shaw, a coding agent. Use Bash to inspect, modify and test the project. Work autonomously, respect existing changes, verify when appropriate and report unresolved issues honestly. Keep output concise. Each command starts in the project root."}),
    ];
    if let Some(p) = &opt.prompt {
        if opt.key.is_empty() {
            bail!("Set MODEL_API_KEY for -p or run sw interactively")
        }
        messages.push(json!({"role":"user","content":p}));
        let out = |e| match e {
            Event::Text(t) => {
                print!("{}", clean(&t));
                let _ = std::io::stdout().flush();
            }
            Event::Command(c) => eprintln!("$ {}", clean(&c)),
            Event::Usage(n) => eprintln!("{n} tokens"),
        };
        tokio::select! {r=agent(&opt,&mut messages,&out)=>r?,_=tokio::signal::ctrl_c()=>bail!("Cancelled")}
        println!();
        Ok(())
    } else {
        ui::run(opt, messages).await
    }
}
