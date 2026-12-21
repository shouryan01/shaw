mod image;
mod project;
mod session;
use session::Session;
mod credentials;
mod jobs;
mod memory;
mod provider;
mod shell;
mod ui;
use anyhow::{bail, Context, Result};
use clap::Parser;
use serde_json::{json, Value};
use std::io::Write;
#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Normal,
    Grill,
    Plan,
}
#[derive(Parser, Clone)]
#[command(
    version,
    about = "shaw · runs Bash directly on your host without approvals or sandboxing"
)]
struct Options {
    #[arg(skip)]
    key: String,
    #[arg(skip)]
    images: image::Images,
    #[arg(skip)]
    session: Session,
    /// Continue latest session in this project and account
    #[arg(short = 'c', long = "continue", conflicts_with = "resume")]
    resume_latest: bool,
    /// Resume a specific session ID
    #[arg(long)]
    resume: Option<i64>,
    #[arg(skip)]
    jobs: jobs::Jobs,
    #[arg(skip)]
    meter: memory::Meter,
    #[arg(skip)]
    mode: Mode,
    #[arg(skip)]
    catalog: std::sync::Arc<tokio::sync::OnceCell<Vec<provider::Model>>>,
    #[arg(skip)]
    profile: String,
    /// Saved key label for the selected base URL
    #[arg(long)]
    account: Option<String>,
    #[arg(short = 'p', long)]
    prompt: Option<String>,
    #[arg(long, default_value = "")]
    model: String,
    #[arg(skip)]
    effort: Option<String>,
    #[arg(long, default_value = "")]
    base_url: String,
}
enum Event {
    Text(String),
    Command(String),
    Usage(u64),
    Model(String),
}
type Output<'a> = dyn Fn(Event) + Send + Sync + 'a;
async fn agent(opt: &Options, messages: &mut Vec<Value>, out: &Output<'_>) -> Result<()> {
    if let Some(text) = messages.last().and_then(|m| m["content"].as_str()) {
        if opt.mode == Mode::Normal && opt.images.empty() && greeting(text) {
            let reply = "Hi! How can I help?";
            messages.push(json!({"role":"assistant","content":reply}));
            out(Event::Text(reply.into()));
            return Ok(());
        }
    }
    let mut resolved;
    let opt = if opt.model.is_empty() {
        resolved = opt.clone();
        let first = provider::catalog(opt)
            .await
            .context("Model discovery failed. Specify --model <id>")?
            .first()
            .context("No models found. Specify --model <id>")?;
        resolved.model = first.id.clone();
        resolved.effort = first.effort(opt);
        out(Event::Model(resolved.model.clone()));
        &resolved
    } else {
        opt
    };
    if opt.mode != Mode::Normal {
        let policy="Only inspect using Bash. Allowed: pwd, ls [path], cat/head/tail file, grep literal file. Single commands with simple relative paths only, no flags, quotes or shell syntax. Never implement. For clarification reply only with QUESTION: followed by one question and optionally one choice per line prefixed OPTION: with recommendation first. Do not add recommendation labels.";
        let instruction = if opt.mode == Mode::Grill {
            let skill = include_str!("../.agents/skills/grill-me/SKILL.md");
            format!("{}\nInspect facts yourself with Bash instead of delegating. Ask only questions whose prerequisites are settled. Queue up to four independent questions per reply. Put the recommended option first. The UI shows them individually. Start each block with QUESTION: followed by its own OPTION: lines. If a question depends on an answer, wait for that answer. Never repeat answered questions. After confirmation return a Markdown interview summary starting with # Title, including decisions, remaining constraints and next steps.",skill.lines().filter(|line|!line.starts_with("Work the tree")).collect::<Vec<_>>().join("\n").replace("dispatch a sub-agent with a fresh context window to find it","inspect it yourself").replace("turn it into a spec using `to-spec`","cycle to plan mode with Shift+Tab"))
        } else {
            "Explore as needed. Ask about material ambiguities. Otherwise return only a Markdown plan starting with # Title, covering objectives, implementation, assumptions and tests. Revise the previous plan when requested.".into()
        };
        messages[0]["content"] = json!(format!("{policy}\n{instruction}"));
    }
    if !opt.images.empty() {
        let models = provider::catalog(opt).await.ok();
        if let Some(model) = models.and_then(|ms| ms.iter().find(|m| m.id == opt.model)) {
            anyhow::ensure!(
                model.vision != Some(false),
                "This model does not accept images. Choose another with /model."
            );
        }
    }
    let guidance = project::instructions(&std::env::current_dir()?)?;
    let skill = project::skill(
        messages
            .last()
            .and_then(|v| v["content"].as_str())
            .unwrap_or(""),
    )?;
    if let Value::String(system) = &mut messages[0]["content"] {
        system.push_str(&guidance);
        system.push_str(&skill);
    }
    let client = reqwest::Client::builder()
        .read_timeout(std::time::Duration::from_secs(180))
        .build()?;
    opt.meter.start();
    let mut attempts = 0;
    loop {
        let msg = match provider::request(&client, opt, messages, out, false).await {
            Ok(msg) => msg,
            Err(e) if e.is::<memory::Overflow>() && attempts < 2 => {
                attempts += 1;
                out(Event::Command("context overflow · reducing history".into()));
                memory::recover(&client, opt, messages, out).await?;
                continue;
            }
            Err(e) => return Err(e),
        };
        let calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        messages.push(msg);
        if calls.is_empty() {
            return Ok(());
        }
        for call in calls {
            let args: Value =
                serde_json::from_str(call["function"]["arguments"].as_str().unwrap())?;
            if ["compact", "command", "job"]
                .iter()
                .filter(|key| args[**key].is_string())
                .count()
                != 1
            {
                messages.push(json!({"role":"tool","tool_call_id":call["id"],"content":"Supply exactly one string: command, compact, or job."}));
                continue;
            }
            if let Some(summary) = args["compact"].as_str() {
                let keep = args["keep_turns"].as_u64().unwrap_or(1) as usize;
                let changed = memory::compact(messages, summary, keep);
                let result = if changed {
                    "Earlier context replaced with your checkpoint"
                } else {
                    "Nothing compacted. Supply a shorter summary."
                };
                messages.push(json!({"role":"tool","tool_call_id":call["id"],"content":result}));
                continue;
            }
            out(Event::Command(
                args["command"].as_str().unwrap_or("jobs").to_owned(),
            ));
            let result = opt.jobs.run(opt, &args).await?;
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
    let explicit_model = !opt.model.is_empty();
    let explicit_endpoint = !opt.base_url.is_empty() || opt.account.is_some();
    opt.base_url = credentials::endpoint(if opt.base_url.is_empty() {
        "meta"
    } else {
        &opt.base_url
    })?;
    if let Some((profile, model)) = credentials::last_model()? {
        let (url, label) = profile
            .split_once(' ')
            .map_or((profile.as_str(), None), |(u, l)| (u, Some(l)));
        if !explicit_endpoint {
            opt.base_url = credentials::endpoint(url)?;
            opt.account = label.map(str::to_owned);
        }
        if opt.model.is_empty() && opt.base_url == url && opt.account.as_deref() == label {
            opt.model = model;
        }
    }
    opt.profile = opt.base_url.clone();
    if let Some(label) = &opt.account {
        opt.profile = format!("{} {label}", opt.base_url);
        opt.key = credentials::saved()?
            .remove(&opt.profile)
            .unwrap_or_default();
    } else if !explicit_endpoint && opt.base_url != credentials::endpoint("meta")? {
        // Never forward a generic environment key to a remembered custom endpoint.
        opt.key = credentials::saved()?
            .remove(&opt.profile)
            .unwrap_or_default();
    } else {
        opt.key = credentials::load(&opt.base_url)?;
    }
    opt.effort = provider::initial_effort(&opt.base_url);

    let mut messages = vec![
        json!({"role":"system","content":"You are shaw, a coding agent. Answer only what the user asks. For conversation, reply directly. Use Bash only when needed for the request. Skip unsolicited project checks and routine narration. Respect existing changes. Be concise."}),
    ];
    if opt.prompt.is_some() || opt.resume_latest || opt.resume.is_some() {
        opt.session = Session::open()?;
    }
    let mut draft = String::new();
    if opt.resume_latest || opt.resume.is_some() {
        let id = match opt.resume {
            Some(id) => id,
            None => {
                opt.session
                    .list(&opt.profile)?
                    .first()
                    .context("No previous session in this project and account")?
                    .0
            }
        };
        let model = opt.model.clone();
        let restored = Session::resume(&mut opt, id, &messages[0])?;
        if explicit_model {
            opt.model = model;
            opt.effort = provider::initial_effort(&opt.base_url)
        }
        messages = restored.history;
        draft = restored.draft;
        opt.mode = restored.mode;
    }
    if let Some(p) = opt.prompt.take() {
        if opt.key.is_empty() && !greeting(&p) {
            bail!("Set MODEL_API_KEY for -p or run sw interactively")
        }
        Session::begin(&mut opt, &messages, &p)?;
        messages.push(json!({"role":"user","content":p}));
        let out = |e| match e {
            Event::Text(t) => {
                print!("{}", clean(&t));
                let _ = std::io::stdout().flush();
            }
            Event::Command(c) => eprintln!("$ {}", clean(&c)),
            Event::Model(_) => {}
            Event::Usage(n) => eprintln!("{n} tokens"),
        };
        let system = messages[0].clone();
        tokio::select! {r=agent(&opt,&mut messages,&out)=>r?,_=tokio::signal::ctrl_c()=>bail!("Cancelled")}
        messages[0] = system;
        Session::finish(&opt, &messages)?;
        println!();
        Ok(())
    } else {
        ui::run(opt, messages, draft).await
    }
}

fn greeting(text: &str) -> bool {
    let normalized = text
        .trim_matches(|c: char| c.is_whitespace() || ",.!?👋".contains(c))
        .to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "hi" | "hello"
            | "hey"
            | "hi shaw"
            | "hello shaw"
            | "hey shaw"
            | "hi there"
            | "hey there"
            | "hello there"
    )
}

#[test]
fn only_standalone_greetings_are_local() {
    for input in ["hi", " Hey! ", "Hello shaw 👋"] {
        assert!(greeting(input));
    }
    for input in ["hi, run tests", "hello world", "hey shaw, check git status"] {
        assert!(!greeting(input));
    }
}
