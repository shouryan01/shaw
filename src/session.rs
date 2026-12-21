use super::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub struct Session {
    db: Option<Arc<Mutex<Connection>>>,
    project: String,
    pub id: i64,
    pub turn: i64,
}
pub struct Resume {
    pub history: Vec<Value>,
    pub draft: String,
    pub mode: Mode,
}
impl Session {
    pub fn total(&self) -> Result<u64> {
        Ok(self.conn().query_row("SELECT COALESCE(sum(json_extract(usage,'$.total_tokens')),0) FROM requests JOIN turns ON turns.id=requests.turn WHERE session=?",[self.id],|r|r.get(0))?)
    }

    pub fn open() -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("Missing HOME")?);
        anyhow::ensure!(home.is_absolute(), "HOME must be absolute");
        let dir = home.join(".config/shaw");
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&dir)?;
        let meta = dir.symlink_metadata()?;
        anyhow::ensure!(
            meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0,
            "Unsafe shaw directory"
        );
        let path = dir.join("sessions.sqlite3");
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        let meta = f.metadata()?;
        anyhow::ensure!(
            meta.is_file() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "Expected private sessions.sqlite3 (chmod 600)"
        );
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN;
 CREATE TABLE IF NOT EXISTS sessions(id INTEGER PRIMARY KEY,project TEXT,profile TEXT,name TEXT,updated INTEGER,history TEXT,mode TEXT,model TEXT,effort TEXT);
 CREATE INDEX IF NOT EXISTS scoped ON sessions(project,profile,updated);
 CREATE TABLE IF NOT EXISTS turns(id INTEGER PRIMARY KEY,session INTEGER REFERENCES sessions(id),prompt TEXT,state TEXT);
 CREATE INDEX IF NOT EXISTS by_session ON turns(session,id);
 CREATE TABLE IF NOT EXISTS requests(id INTEGER PRIMARY KEY,turn INTEGER REFERENCES turns(id),model TEXT,created INTEGER,usage TEXT,ttft REAL,seconds REAL);
 CREATE INDEX IF NOT EXISTS by_turn ON requests(turn); COMMIT;")?;
        Ok(Self {
            db: Some(Arc::new(Mutex::new(db))),
            project: std::env::current_dir()?.to_string_lossy().into_owned(),
            ..Self::default()
        })
    }
    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.as_ref().expect("open session").lock().unwrap()
    }
    pub fn reset(&mut self) {
        self.id = 0;
        self.turn = 0;
    }
    pub fn list(&self, profile: &str) -> Result<Vec<(i64, String)>> {
        let db = self.conn();
        let mut q=db.prepare("SELECT id,printf('#%d  %s  %s',id,datetime(updated/1000,'unixepoch','localtime'),name) FROM sessions WHERE project=? AND profile=? ORDER BY updated DESC,id DESC")?;
        let rows = q.query_map(params![self.project, profile], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn prompts(&self, profile: &str) -> Result<Vec<String>> {
        let db = self.conn();
        let mut q=db.prepare("SELECT prompt FROM turns JOIN sessions ON sessions.id=turns.session WHERE project=? AND profile=? ORDER BY turns.id DESC LIMIT 500")?;
        let mut prompts = q
            .query_map(params![self.project, profile], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        prompts.reverse();
        prompts.dedup();
        Ok(prompts)
    }
    pub fn name(&self) -> Result<String> {
        Ok(self
            .conn()
            .query_row("SELECT name FROM sessions WHERE id=?", [self.id], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_else(|| "New session".into()))
    }
    pub fn create(opt: &mut Options, h: &[Value], title: &str) -> Result<()> {
        let name = clean(title)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(80)
            .collect::<String>();
        let id = {
            let db = opt.session.conn();
            db.execute("INSERT INTO sessions(project,profile,name,updated,history,mode,model,effort) VALUES(?,?,?,CAST((julianday('now')-2440587.5)*86400000 AS INTEGER),?,?,?,?)",params![opt.session.project,opt.profile,name,serde_json::to_string(h)?,mode(opt.mode),opt.model,opt.effort])?;
            db.last_insert_rowid()
        };
        opt.session.id = id;
        opt.session.turn = 0;
        opt.meter = Default::default();
        Ok(())
    }
    pub fn rename(&self, title: &str) -> Result<()> {
        anyhow::ensure!(
            self.id != 0 && !title.is_empty(),
            "Use /rename <name> in a session"
        );
        self.conn().execute(
            "UPDATE sessions SET name=? WHERE id=?",
            params![clean(title), self.id],
        )?;
        Ok(())
    }
    pub fn begin(opt: &mut Options, h: &[Value], prompt: &str) -> Result<()> {
        if opt.session.id == 0 {
            Self::create(opt, h, prompt)?
        }
        let turn = {
            let mut db = opt.session.conn();
            let tx = db.transaction()?;
            tx.execute("UPDATE sessions SET updated=CAST((julianday('now')-2440587.5)*86400000 AS INTEGER),mode=?,model=?,effort=? WHERE id=?",params![mode(opt.mode),opt.model,opt.effort,opt.session.id])?;
            tx.execute(
                "INSERT INTO turns(session,prompt,state) VALUES(?,?,'pending')",
                params![opt.session.id, prompt],
            )?;
            let id = tx.last_insert_rowid();
            tx.commit()?;
            id
        };
        opt.session.turn = turn;
        Ok(())
    }
    pub fn finish(opt: &Options, h: &[Value]) -> Result<()> {
        let mut db = opt.session.conn();
        let tx = db.transaction()?;
        tx.execute("UPDATE sessions SET history=?,updated=CAST((julianday('now')-2440587.5)*86400000 AS INTEGER),mode=?,model=?,effort=? WHERE id=?",params![serde_json::to_string(h)?,mode(opt.mode),opt.model,opt.effort,opt.session.id])?;
        tx.execute(
            "UPDATE turns SET state='done' WHERE id=?",
            [opt.session.turn],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn cancel(&self) -> Result<()> {
        self.conn()
            .execute("UPDATE turns SET state='cancelled' WHERE id=?", [self.turn])?;
        Ok(())
    }
    pub fn record(opt: &Options, usage: &Value, ttft: Option<f64>, seconds: f64) -> Result<()> {
        if opt.session.turn != 0 {
            let usage = json!({"prompt_tokens":usage["prompt_tokens"].as_u64(),"completion_tokens":usage["completion_tokens"].as_u64(),"total_tokens":usage["total_tokens"].as_u64(),"cost":usage["cost"].as_f64(),"prompt_tokens_details":{"cached_tokens":usage["prompt_tokens_details"]["cached_tokens"].as_u64()},"completion_tokens_details":{"reasoning_tokens":usage["completion_tokens_details"]["reasoning_tokens"].as_u64()}});
            opt.session.conn().execute("INSERT INTO requests(turn,model,created,usage,ttft,seconds) VALUES(?,?,CAST(strftime('%s','now') AS INTEGER),?,?,?)",params![opt.session.turn,opt.model,usage.to_string(),ttft,seconds])?;
        }
        Ok(())
    }
    pub fn resume(opt: &mut Options, id: i64, system: &Value) -> Result<Resume> {
        let (raw, mode, model, effort, turn, draft, usage) = {
            let db = opt.session.conn();
            let (raw,mode,model,effort):(String,String,String,Option<String>)=db.query_row("SELECT history,mode,model,effort FROM sessions WHERE id=? AND project=? AND profile=?",params![id,opt.session.project,opt.profile],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).context("Session unavailable for this project and account")?;
            let (turn,draft):(i64,String)=db.query_row("SELECT id,CASE WHEN state='pending' THEN prompt ELSE '' END FROM turns WHERE session=? ORDER BY id DESC LIMIT 1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.unwrap_or_default();
            let mut q = db.prepare(
                "SELECT usage FROM requests JOIN turns ON turns.id=requests.turn WHERE session=?",
            )?;
            let usage = q
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            (raw, mode, model, effort, turn, draft, usage)
        };
        let mut history: Vec<Value> = serde_json::from_str(&raw)?;
        anyhow::ensure!(!history.is_empty(), "Empty session");
        history[0] = system.clone();
        opt.session.id = id;
        opt.session.turn = turn;
        opt.meter = Default::default();
        for row in usage {
            opt.meter.record(&serde_json::from_str(&row)?)
        }
        if !model.is_empty() {
            opt.model = model;
            opt.effort = effort
        }
        Ok(Resume {
            history,
            draft,
            mode: match mode.as_str() {
                "plan" => Mode::Plan,
                "grill-me" => Mode::Grill,
                _ => Mode::Normal,
            },
        })
    }
}
pub fn mode(m: Mode) -> &'static str {
    match m {
        Mode::Normal => "normal",
        Mode::Grill => "grill-me",
        Mode::Plan => "plan",
    }
}

impl Session {
    pub fn usage(&self, profile: &str) -> Result<String> {
        let db = self.conn();
        let mut result = String::from("# Usage   ·   completed model requests\n\n");
        let mut totals = Vec::new();
        for (title,filter) in [
 ("Session","t.session=?1"),("Last turn","t.id=?2"),
 ("Today","date(r.created,'unixepoch','localtime')=date('now','localtime')"),
 ("This week","date(r.created,'unixepoch','localtime')>=date('now','localtime','-6 days','weekday 1')"),
 ("This month","date(r.created,'unixepoch','localtime')>=date('now','localtime','start of month')")]{
 let query=format!("WITH data AS (SELECT json_extract(usage,'$.prompt_tokens') AS inp,
 json_extract(usage,'$.completion_tokens') AS outp,
 json_extract(usage,'$.prompt_tokens_details.cached_tokens') AS cache,
 json_extract(usage,'$.completion_tokens_details.reasoning_tokens') AS reasoning,
 json_extract(usage,'$.cost') AS cost,ttft,seconds FROM requests r JOIN turns t ON t.id=r.turn
 JOIN sessions s ON s.id=t.session WHERE s.profile=?3 AND {filter})
 SELECT count(*),CASE WHEN count(inp)=count(*) THEN sum(inp) END,
 CASE WHEN count(outp)=count(*) THEN sum(outp) END,
 CASE WHEN count(cache)=count(*) THEN sum(cache) END,
 CASE WHEN count(reasoning)=count(*) THEN sum(reasoning) END,
 CASE WHEN count(cost)=count(*) THEN sum(cost) END,avg(ttft),
 CASE WHEN count(ttft)=count(*) AND count(outp)=count(*) THEN sum(outp)*1.0/sum(seconds-ttft) END FROM data");
 let (count,i,o,c,r,cost,time,speed)=db.query_row(&query,params![self.id,self.turn,profile],|row|Ok((
 row.get::<_,u64>(0)?,row.get::<_,Option<u64>>(1)?,row.get::<_,Option<u64>>(2)?,row.get::<_,Option<u64>>(3)?,row.get::<_,Option<u64>>(4)?,row.get::<_,Option<f64>>(5)?,row.get::<_,Option<f64>>(6)?,row.get::<_,Option<f64>>(7)?)))?;
 let n=|v:Option<u64>|v.map_or_else(||"—".into(),|x|x.to_string());
 let rate=i.zip(c).filter(|(x,_)|*x>0).map_or_else(||"—".into(),|(x,y)|format!("{:.1}%",100.*y as f64/x as f64));
 totals.push(vec![title.into(),n(i),n(o),n(c),n(r),rate,cost.map_or_else(||"—".into(),|v|format!("${v:.5}")),count.to_string(),time.map_or_else(||"—".into(),|v|format!("{v:.3}s")),speed.map_or_else(||"—".into(),|v|format!("{v:.1}"))]);
 }
        for (i, key) in [
            "",
            "Input",
            "Output",
            "Cached",
            "Reasoning",
            "Cache hit",
            "Cost",
            "Requests",
            "Avg first token",
            "Output tok/s",
        ]
        .iter()
        .enumerate()
        {
            result += &format!("{key:<18}{:>14}{:>14}\n", totals[0][i], totals[1][i]);
        }
        result += "\n# Account   ·   all projects, local time\n";
        for values in &totals[2..] {
            result += &format!(
                "{:<16} {:>13}  {} requests\n",
                values[0], values[6], values[7]
            )
        }
        result += "\n— unavailable · cost only when reported by provider";
        Ok(result)
    }
}
