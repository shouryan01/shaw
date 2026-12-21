use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::task::JoinHandle;

#[derive(Default, Clone)]
pub struct Jobs(Arc<Mutex<Registry>>);
#[derive(Default)]
struct Registry {
    next: u64,
    jobs: BTreeMap<u64, Job>,
}
struct Job {
    owner: String,
    state: Arc<Mutex<String>>,
    log: Log,
    handle: JoinHandle<()>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort()
    }
}
#[derive(Default, Clone)]
pub struct Log(Arc<Mutex<Vec<u8>>>);
impl Log {
    pub fn push(&self, bytes: &[u8]) {
        let mut log = self.0.lock().unwrap();
        log.extend_from_slice(bytes);
        let n = log.len().saturating_sub(16384);
        log.drain(..n);
    }
}
async fn timed(
    cmd: &str,
    seconds: Option<u64>,
    log: Option<Log>,
    restricted: bool,
) -> Result<String> {
    let run = shell::capture(cmd, restricted, log);
    if let Some(n) = seconds {
        match tokio::time::timeout(Duration::from_secs(n), run).await {
            Ok(result) => result,
            Err(_) => Ok(format!("Timed out after {n}s; stopped process group")),
        }
    } else {
        run.await
    }
}
impl Jobs {
    pub fn show(&self, owner: Option<&str>, args: &str) -> String {
        let reg = self.0.lock().unwrap();
        let mut lines = vec![];
        let mut words = args.split_whitespace();
        let first = words.next().unwrap_or("list");
        let stop = first == "stop";
        let id = if stop {
            words.next().unwrap_or("")
        } else {
            first
        };
        if id != "list" || stop {
            let Ok(id) = id.parse::<u64>() else {
                return "Usage: /jobs [id | stop id]".into();
            };
            let Some(j) = reg
                .jobs
                .get(&id)
                .filter(|j| owner.is_none_or(|o| o == j.owner))
            else {
                return "Unknown job".into();
            };
            let mut state = j.state.lock().unwrap();
            if stop && *state == "running" {
                j.handle.abort();
                *state = "stopped".into()
            }
            return format!(
                "Job {id} · {state}\n{}",
                String::from_utf8_lossy(&j.log.0.lock().unwrap())
            );
        }
        for (id, j) in &reg.jobs {
            if owner.is_none_or(|o| o == j.owner) {
                lines.push(format!("Job {id} · {}", j.state.lock().unwrap()))
            }
        }
        if lines.is_empty() {
            "No jobs".into()
        } else {
            lines.join("\n")
        }
    }
    pub async fn run(&self, opt: &Options, args: &Value) -> Result<String> {
        let restricted = opt.mode != Mode::Normal;
        if let Some(job) = args.get("job") {
            return Ok(if restricted {
                "Jobs unavailable in read-only mode".into()
            } else {
                self.show(Some(&opt.profile), job.as_str().unwrap_or(""))
            });
        }
        let cmd = args["command"].as_str().context("Missing command")?;
        let seconds = match args.get("timeout_seconds") {
            None => None,
            Some(n) => match n.as_u64() {
                Some(n @ 1..=604800) => Some(n),
                _ => return Ok("Use timeout_seconds 1..604800 or omit for no timeout".into()),
            },
        };
        if args["background"] != true {
            return timed(cmd, seconds, None, restricted).await;
        }
        if restricted {
            return Ok("Background execution denied in read-only mode".into());
        }
        let mut reg = self.0.lock().unwrap();
        if reg.jobs.len() >= 32 {
            if let Some(id) = reg
                .jobs
                .iter()
                .find(|(_, j)| j.handle.is_finished())
                .map(|(i, _)| *i)
            {
                reg.jobs.remove(&id);
            } else {
                return Ok("32 active jobs; stop one first".into());
            }
        }
        reg.next += 1;
        let id = reg.next;
        let log = Log::default();
        let output = log.clone();
        let state = Arc::new(Mutex::new("running".to_owned()));
        let result = state.clone();
        let command = cmd.to_owned();
        let handle = tokio::spawn(async move {
            let status = match timed(&command, seconds, Some(output), false).await {
                Ok(s) => s.lines().next().unwrap_or("finished").to_owned(),
                Err(e) => format!("failed: {e}"),
            };
            let mut state = result.lock().unwrap();
            if *state == "running" {
                *state = status
            }
        });
        reg.jobs.insert(
            id,
            Job {
                owner: opt.profile.clone(),
                state,
                log,
                handle,
            },
        );
        Ok(format!("Started job {id}; inspect with job=\"{id}\""))
    }
}

#[tokio::test]
async fn lifecycle() {
    let mut opt = Options::parse_from(["sw"]);
    let j = &opt.jobs;
    let args = json!({"command":"echo started; sleep 20","background":true});
    assert!(j.run(&opt, &args).await.unwrap().contains("job 1"));
    for _ in 0..100 {
        if j.show(None, "1").contains("started") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(j.show(None, "1").contains("started"));
    assert_eq!(j.show(Some("other"), "1"), "Unknown job");
    assert!(j.show(None, "stop 1").contains("stopped"));
    opt.mode = Mode::Plan;
    assert!(j.run(&opt, &args).await.unwrap().contains("denied"));
    assert!(timed("sleep 10", Some(1), None, false)
        .await
        .unwrap()
        .contains("Timed out"));
}
