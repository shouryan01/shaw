use super::*;

struct Question {
    title: String,
    options: Vec<String>,
}

fn questions(text: &str) -> Vec<Question> {
    let text = text.trim();
    if !text.starts_with("QUESTION:") {
        if !text.contains('\n') && text.ends_with('?') {
            return vec![Question {
                title: text.to_owned(),
                options: vec![],
            }];
        }
        return vec![];
    }
    text.split("QUESTION:")
        .skip(1)
        .filter_map(|block| {
            let mut fields = block.split("OPTION:");
            let title = fields.next()?.trim().to_owned();
            let options = fields.map(choice_text).filter(|v| !v.is_empty()).collect();
            (!title.is_empty()).then_some(Question { title, options })
        })
        .collect()
}

fn ask(q: &Question, i: usize, total: usize) -> Result<Option<String>> {
    let title = format!(" {}/{} · {}", i + 1, total, q.title);
    if q.options.is_empty() {
        return plans::custom_answer(&title);
    }
    let mut entries = q.options.clone();
    entries[0].push_str(" (recommended)");
    entries.push("Type my own answer".into());
    loop {
        let Some(index) = plans::choose(&title, &entries, false)? else {
            return Ok(None);
        };
        if let Some(answer) = q.options.get(index) {
            return Ok(Some(answer.clone()));
        }
        if let Some(answer) = plans::custom_answer(&title)? {
            return Ok(Some(answer));
        }
    }
}

pub async fn run(
    opt: &Options,
    h: &mut Vec<Value>,
    output: &Output<'_>,
    timer: &std::cell::Cell<Instant>,
) -> Result<()> {
    loop {
        agent(opt, h, output).await?;
        if opt.mode != Mode::Grill {
            return Ok(());
        }
        let text = clean(h.last().and_then(|v| v["content"].as_str()).unwrap_or(""));
        let queue = questions(&text);
        if queue.is_empty() {
            return Ok(());
        }
        let mut answers = Vec::new();
        for (i, q) in queue.iter().enumerate() {
            let Some(answer) = ask(q, i, queue.len())? else {
                h.pop();
                for (question, answer) in queue.iter().zip(answers) {
                    h.push(json!({"role":"assistant","content":question.title}));
                    h.push(json!({"role":"user","content":answer}));
                }
                h.push(json!({"role":"assistant","content":format!("QUESTION: {}",q.title)}));
                return Ok(());
            };
            answers.push(answer);
        }
        let reply = queue
            .iter()
            .zip(answers)
            .map(|(q, a)| format!("{}\nAnswer: {a}", q.title))
            .collect::<Vec<_>>()
            .join("\n\n");
        h.push(json!({"role":"user","content":reply}));
        timer.set(Instant::now());
        tokio::task::yield_now().await;
    }
}

#[test]
fn queue_keeps_choices_separate() {
    let q=questions("QUESTION: First?\nOPTION: One (Recommended)\nOPTION: Two\nQUESTION: Next?\nQUESTION: Last?\nOPTION: Three");
    assert_eq!(q.len(), 3);
    assert_eq!(q[0].options, ["One", "Two"]);
    assert!(q[1].options.is_empty());
    assert_eq!(q[2].options, ["Three"]);
    assert!(questions("# Summary\nQUESTION: Example").is_empty());
}
