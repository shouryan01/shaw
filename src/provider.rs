use super::*;
use std::collections::BTreeMap;
#[derive(Clone, Default)]
struct Stream {
    text: String,
    calls: BTreeMap<u64, (String, String, String)>,
    done: bool,
    usage: Value,
}
impl Stream {
    fn line(&mut self, line: &str, out: &Output<'_>) -> Result<()> {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(());
        };
        if data.trim() == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let v: Value = serde_json::from_str(data)?;
        if !v["error"].is_null() {
            if self.text.is_empty() && memory::overflow(&v["error"].to_string()) {
                return Err(memory::Overflow.into());
            }
            bail!("Provider error: {}", v["error"]["message"])
        }
        if v["usage"].is_object() {
            self.usage = v["usage"].clone()
        }
        if let Some(n) = v["usage"]["total_tokens"].as_u64() {
            out(Event::Usage(n))
        }
        let c = &v["choices"][0];
        if matches!(
            c["finish_reason"].as_str(),
            Some("length" | "content_filter")
        ) {
            bail!("Incomplete response: {}", c["finish_reason"])
        }
        let d = &c["delta"];
        if let Some(t) = d["content"].as_str() {
            self.text.push_str(t);
            out(Event::Text(t.into()))
        }
        if let Some(calls) = d["tool_calls"].as_array() {
            for call in calls {
                let (id, name, args) = self
                    .calls
                    .entry(call["index"].as_u64().context("Missing tool index")?)
                    .or_default();
                id.push_str(call["id"].as_str().unwrap_or(""));
                name.push_str(call["function"]["name"].as_str().unwrap_or(""));
                args.push_str(call["function"]["arguments"].as_str().unwrap_or(""));
            }
        }
        Ok(())
    }
}
pub async fn request(
    client: &reqwest::Client,
    opt: &Options,
    messages: &[Value],
    out: &Output<'_>,
    summary: bool,
) -> Result<Value> {
    let key = &opt.key;
    let mut body = json!({
        "model":opt.model, "messages":messages, "stream":true,
        "stream_options":{"include_usage":true},
        "tools":[{"type":"function","function":{
            "name":"bash",
            "description":"Choose one: command in a fresh project shell, job control, or compact earlier history.",
            "parameters":{"type":"object","properties":{
                "command":{"type":"string"},
                "timeout_seconds":{"type":"integer","minimum":1,"maximum":604800},
                "background":{"type":"boolean"},
                "compact":{"type":"string","description":"Replacement summary. Preserve goals, decisions, paths and pending work. Latest request and current tool exchange retained."},
                "keep_turns":{"type":"integer","minimum":1},
                "job":{"type":"string","description":"list, ID for status and output, or stop ID"}
            }}
        }}]
    });
    if summary {
        body.as_object_mut().unwrap().remove("tools");
        body["max_tokens"] = json!(512);
    } else {
        let last = &mut body["messages"][messages.len() - 1]["content"];
        if let Value::String(text) = last {
            text.push_str(&format!(
                "\n[shaw session: {}]",
                opt.meter.describe(opt, messages)
            ));
        }
    }
    if !summary {
        opt.images.apply(&mut body)?;
    }
    if let Some(level) = opt.effort.as_ref().filter(|_| !summary) {
        if opt.base_url == "https://openrouter.ai/api/v1" {
            body["reasoning"] = json!({"effort":level});
        } else {
            body["reasoning_effort"] = json!(level);
        }
    }
    let start = std::time::Instant::now();
    let mut first = None;
    let mut res = client
        .post(format!(
            "{}/chat/completions",
            opt.base_url.trim_end_matches('/')
        ))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await?;
    if matches!(res.status().as_u16(), 400 | 413 | 422) {
        let err = res.error_for_status_ref().unwrap_err();
        let body = res.text().await?;
        if memory::overflow(&body) {
            return Err(memory::Overflow.into());
        }
        return Err(err.into());
    }
    res.error_for_status_ref()?;
    let filtered = |e| {
        if !summary || matches!(e, Event::Usage(_)) {
            out(e)
        }
    };
    let out = &filtered;
    let mut pending = Vec::new();
    let mut s = Stream::default();
    while let Some(chunk) = res.chunk().await? {
        pending.extend_from_slice(&chunk);
        while let Some(i) = pending.iter().position(|b| *b == 10) {
            s.line(std::str::from_utf8(&pending[..i])?, out)?;
            if first.is_none() && (!s.text.is_empty() || !s.calls.is_empty()) {
                first = Some(start.elapsed().as_secs_f64());
            }
            pending.drain(..=i);
        }
        if s.done {
            break;
        }
    }
    if !pending.is_empty() {
        s.line(std::str::from_utf8(&pending)?, out)?
    }
    if !s.done {
        bail!("Stream interrupted")
    }
    opt.meter.record(&s.usage);
    Session::record(opt, &s.usage, first, start.elapsed().as_secs_f64())?;
    let mut msg = json!({"role":"assistant","content":s.text});
    if !s.calls.is_empty() {
        let mut calls = vec![];
        for (id, name, args) in s.calls.into_values() {
            if id.is_empty() || name != "bash" {
                bail!("Invalid tool call")
            }
            calls
                .push(json!({"id":id,"type":"function","function":{"name":name,"arguments":args}}));
        }
        msg["tool_calls"] = json!(calls);
    }
    Ok(msg)
}

pub async fn catalog(opt: &Options) -> Result<&Vec<Model>> {
    opt.catalog
        .get_or_try_init(|| async {
            let data: Value = reqwest::Client::new()
                .get(format!("{}/models", opt.base_url.trim_end_matches('/')))
                .timeout(std::time::Duration::from_secs(6))
                .bearer_auth(&opt.key)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            if data["data"].as_array().is_none() && data["models"].as_array().is_none() {
                bail!("Unrecognized model catalog")
            }
            Ok(models(&data))
        })
        .await
}

#[derive(Clone, Default)]
pub struct Model {
    pub id: String,
    pub profile: String,
    pub no_effort: bool,
    pub levels: Vec<String>,
    pub default: bool,
    pub window: Option<usize>,
    pub vision: Option<bool>,
}
pub fn models(data: &Value) -> Vec<Model> {
    let mut list = Vec::new();
    for item in data["data"]
        .as_array()
        .or_else(|| data["models"].as_array())
        .into_iter()
        .flatten()
    {
        let Some(id) = item["id"].as_str().or_else(|| item["slug"].as_str()) else {
            continue;
        };
        let supported = item["supported_parameters"].as_array();
        if supported.is_some_and(|a| !a.iter().any(|v| v == "tools"))
            || id.is_empty()
            || id.chars().any(char::is_control)
            || item["supports_tools"] == false
            || item["capabilities"]["tool_calling"] == false
            || item["output_modalities"]
                .as_array()
                .is_some_and(|a| !a.iter().any(|v| v == "text"))
        {
            continue;
        }
        let levels = [
            "supported_reasoning_efforts",
            "supported_reasoning_levels",
            "reasoning_efforts",
        ]
        .iter()
        .find_map(|field| item[*field].as_array())
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().or_else(|| x["effort"].as_str()))
        .filter(|v| !v.is_empty() && *v != "default")
        .map(clean)
        .collect();
        list.push(Model {
            id: id.to_owned(),
            vision: item["input_modalities"]
                .as_array()
                .or_else(|| item["architecture"]["input_modalities"].as_array())
                .map(|m| m.iter().any(|v| v == "image"))
                .or_else(|| item["capabilities"]["vision"].as_bool())
                .or_else(|| item["supports_vision"].as_bool()),
            window: ["context_length", "context_window", "max_context_window"]
                .iter()
                .find_map(|key| item[*key].as_u64())
                .and_then(|n| usize::try_from(n).ok()),
            profile: String::new(),
            no_effort: supported.is_some_and(|a| {
                !a.iter()
                    .any(|v| v == "reasoning" || v == "reasoning_effort")
            }),
            levels,
            default: item["is_default"] == true
                || item["default"] == true
                || data["default_model"] == id,
        });
    }
    list.sort_by_key(|m| !m.default);
    list
}
#[test]
fn model_metadata() {
    let data = json!({"data":[{"id":"image","output_modalities":["image"]},{"id":"example"},{"id":"preferred","is_default":true,"supported_reasoning_efforts":["fast","deep"]}]});
    let list = models(&data);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "preferred");
    assert_eq!(list[0].levels, ["fast", "deep"]);
}

pub fn initial_effort(url: &str) -> Option<String> {
    (url == "https://api.meta.ai/v1").then(|| "medium".to_owned())
}

impl Model {
    pub fn effort(&self, opt: &Options) -> Option<String> {
        if self.no_effort {
            return None;
        }
        if self.levels.is_empty() {
            return opt.effort.clone();
        }
        opt.effort
            .clone()
            .filter(|v| self.levels.contains(v))
            .or_else(|| self.levels.iter().find(|v| v.as_str() == "medium").cloned())
            .or_else(|| self.levels.first().cloned())
    }
}
