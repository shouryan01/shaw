use super::*;
use std::collections::BTreeMap;
#[derive(Default)]
struct Stream {
    text: String,
    calls: BTreeMap<u64, (String, String, String)>,
    done: bool,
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
            bail!("Provider error: {}", v["error"]["message"])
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
pub async fn complete(
    client: &reqwest::Client,
    opt: &Options,
    messages: &[Value],
    out: &Output<'_>,
) -> Result<Value> {
    let key = &opt.key;
    let mut body = json!({"model":opt.model,"messages":messages,"stream":true,"stream_options":{"include_usage":true},
 "tools":[{"type":"function","function":{"name":"bash","description":"Run a Bash command in a fresh shell in the project directory.","parameters":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}}]});
    if let Some(level) = &opt.effort {
        body["reasoning_effort"] = json!(level);
    }
    let mut res = client
        .post(format!(
            "{}/chat/completions",
            opt.base_url.trim_end_matches('/')
        ))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    let mut pending = Vec::new();
    let mut s = Stream::default();
    while let Some(chunk) = res.chunk().await? {
        pending.extend_from_slice(&chunk);
        while let Some(i) = pending.iter().position(|b| *b == 10) {
            s.line(std::str::from_utf8(&pending[..i])?, out)?;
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

pub async fn catalog(opt: &Options) -> Result<Value> {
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
    Ok(data)
}

pub fn describe(data: &Value, model: &str, effort: bool) -> String {
    let items = data["data"]
        .as_array()
        .or_else(|| data["models"].as_array())
        .into_iter()
        .flatten();
    let mut ids = vec![];
    for item in items {
        let Some(id) = item["id"].as_str().or_else(|| item["slug"].as_str()) else {
            continue;
        };
        ids.push(id);
        if effort && id == model {
            for field in [
                "supported_reasoning_efforts",
                "supported_reasoning_levels",
                "reasoning_efforts",
            ] {
                if let Some(values) = item[field].as_array() {
                    let levels: Vec<_> = values
                        .iter()
                        .filter_map(|x| x.as_str().or_else(|| x["effort"].as_str()))
                        .collect();
                    if !levels.is_empty() {
                        return format!(
                            "Provider levels: {}. Reset with /effort default.",
                            levels.join(", ")
                        );
                    }
                }
            }
        }
    }
    if effort {
        return "No provider levels reported. Try /effort low, medium or high if supported. Reset with /effort default.".into();
    }
    ids.sort_unstable();
    ids.dedup();
    format!(
        "Provider models: {}\nSwitch with /model <id>.",
        ids.join(", ")
    )
}

#[test]
fn model_metadata() {
    let data = json!({"data":[{"id":"example","supported_reasoning_efforts":["fast","deep"]}]});
    assert!(describe(&data, "example", true).contains("fast, deep"));
    assert!(describe(&data, "example", false).contains("example"));
    assert!(describe(&data, "other", true).contains("No provider"));
}
