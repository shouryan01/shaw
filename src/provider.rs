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
