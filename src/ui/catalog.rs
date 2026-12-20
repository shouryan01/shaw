use super::*;
use std::collections::BTreeMap;
use tokio::task::JoinSet;

#[derive(Default)]
pub struct Catalog {
    accounts: BTreeMap<String, Options>,
    lists: BTreeMap<String, Vec<provider::Model>>,
    jobs: JoinSet<(String, u64, Vec<provider::Model>)>,
    versions: BTreeMap<String, u64>,
}
pub fn label(profile: &str) -> String {
    let (url, name) = profile.split_once(' ').unwrap_or((profile, ""));
    let host = match url {
        "https://api.meta.ai/v1" => "meta",
        "https://openrouter.ai/api/v1" => "openrouter",
        "https://api.openai.com/v1" => "openai",
        _ => url
            .trim_start_matches("https://")
            .trim_start_matches("http://"),
    };
    if name.is_empty() {
        host.into()
    } else {
        format!("{host}/{name}")
    }
}
impl Catalog {
    pub fn new(opt: &Options) -> Result<Self> {
        let mut c = Self::default();
        for (profile, key) in credentials::saved()? {
            if profile == opt.profile || key.is_empty() {
                continue;
            }
            let raw = profile.split_once(' ').map_or(profile.as_str(), |p| p.0);
            if let Ok(url) = credentials::endpoint(raw) {
                let mut account = opt.clone();
                account.base_url = url;
                account.profile = profile;
                account.catalog = Default::default();
                account.key = key;
                account.model.clear();
                account.effort = None;
                c.refresh(&account);
            }
        }
        c.refresh(opt);
        Ok(c)
    }
    pub fn refresh(&mut self, opt: &Options) {
        if opt.key.is_empty() {
            return;
        }
        self.accounts.insert(opt.profile.clone(), opt.clone());
        let opt = opt.clone();
        let v = self.versions.entry(opt.profile.clone()).or_default();
        *v += 1;
        let version = *v;
        self.jobs.spawn(async move {
            let mut models = provider::catalog(&opt).await.cloned().unwrap_or_default();
            for m in &mut models {
                m.profile = opt.profile.clone()
            }
            (opt.profile, version, models)
        });
    }
    pub fn update(&mut self, opt: &mut Options) -> bool {
        let mut changed = false;
        while let Some(result) = self.jobs.try_join_next() {
            if let Ok((profile, v, models)) = result {
                if self.versions.get(&profile) != Some(&v) {
                    continue;
                }
                if profile == opt.profile && opt.model.is_empty() {
                    if let Some(first) = models.first() {
                        opt.effort = first.effort(opt);
                        opt.model = first.id.clone()
                    }
                }
                self.lists.insert(profile, models);
                changed = true;
            }
        }
        changed
    }
    pub fn entries(&self, opt: &Options) -> Vec<provider::Model> {
        let mut all: Vec<_> = self.lists.values().flatten().cloned().collect();
        for profile in self.accounts.keys() {
            if profile != &opt.profile && !all.iter().any(|m| &m.profile == profile) {
                all.push(provider::Model {
                    profile: profile.clone(),
                    ..Default::default()
                });
            }
        }
        if !all
            .iter()
            .any(|m| m.profile == opt.profile && m.id == opt.model)
        {
            all.insert(
                0,
                provider::Model {
                    id: opt.model.clone(),
                    profile: opt.profile.clone(),
                    ..Default::default()
                },
            );
        }
        all
    }
    pub fn select(&self, opt: &mut Options, m: &provider::Model) {
        if let Some(account) = self.accounts.get(&m.profile) {
            opt.base_url = account.base_url.clone();
            opt.profile = m.profile.clone();
            opt.key = account.key.clone();
            opt.catalog = account.catalog.clone();
        }
        opt.model = m.id.clone();
    }
}
