use std::io::Write;

pub struct CliOutput {
    pub raw: String,
    pub session_id: Option<String>,
}

fn shell_quote(value: &str) -> String {
    if cfg!(windows) {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// Extract the assistant answer from opencode's `--format json` event stream.
/// Each line is a JSON event; answer text lives in `type: "text"` events under `part.text`.
/// If stdout isn't an event stream, return it unchanged so plain CLI output still works.
pub fn extract_answer_text(raw: &str) -> String {
    let mut collected = String::new();
    let mut saw_event = false;
    for line in raw.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if v.get("type").and_then(|t| t.as_str()) == Some("text") {
                saw_event = true;
                if let Some(text) = v
                    .get("part")
                    .and_then(|p| p.get("text"))
                    .and_then(|t| t.as_str())
                {
                    collected.push_str(text);
                }
            }
        }
    }
    if saw_event && !collected.is_empty() {
        collected
    } else {
        raw.to_string()
    }
}

fn find_session_id(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, val) in map {
                if matches!(key.as_str(), "sessionID" | "session_id" | "sessionId") {
                    if let Some(id) = val.as_str() {
                        return Some(id.to_string());
                    }
                }
            }
            map.values().find_map(find_session_id)
        }
        serde_json::Value::Array(items) => items.iter().find_map(find_session_id),
        _ => None,
    }
}

pub fn extract_session_id(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(id) = find_session_id(&value) {
                return Some(id.to_string());
            }
        }
    }
    None
}

pub async fn call_llm_cli(
    cli_command: &str,
    prompt: &str,
    session_id: Option<&str>,
) -> Result<CliOutput, String> {
    let mut command = cli_command.trim().to_string();
    if command.is_empty() {
        return Err("CLI command is empty.".into());
    }
    if let Some(id) = session_id {
        if !command.contains(" --session ") && !command.contains(" -s ") {
            command.push_str(&format!(" --session {}", shell_quote(id)));
        }
    }
    let input = prompt.to_string();
    let output = tokio::task::spawn_blocking(move || {
        let mut cmd = if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.arg("/C").arg(&command);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            c
        } else {
            let mut c = std::process::Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        let output = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(input.as_bytes());
                    let _ = stdin.flush();
                }
                child.wait_with_output()
            })
            .map_err(|e| format!("Failed to launch CLI: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if !output.status.success() {
            let detail = if !stderr.trim().is_empty() {
                stderr.trim().chars().take(2000).collect::<String>()
            } else if !stdout.trim().is_empty() {
                stdout.trim().chars().take(2000).collect::<String>()
            } else {
                "no output".to_string()
            };
            return Err(format!("CLI exited {}: {}", output.status, detail));
        }
        Ok(stdout)
    })
    .await
    .map_err(|e| format!("CLI task failed: {e}"))??;

    Ok(CliOutput {
        session_id: extract_session_id(&output).or_else(|| session_id.map(str::to_string)),
        raw: output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_event_stream() {
        let raw = concat!(
            "{\"type\":\"step_start\",\"sessionID\":\"ses_123\",\"part\":{\"type\":\"step-start\"}}\n",
            "{\"type\":\"text\",\"sessionID\":\"ses_123\",\"part\":{\"type\":\"text\",\"text\":\"Hello \"}}\n",
            "{\"type\":\"text\",\"sessionID\":\"ses_123\",\"part\":{\"type\":\"text\",\"text\":\"world\"}}\n",
            "{\"type\":\"step_finish\",\"sessionID\":\"ses_123\",\"part\":{\"type\":\"step-finish\"}}\n",
        );
        assert_eq!(extract_answer_text(raw), "Hello world");
        assert_eq!(extract_session_id(raw).as_deref(), Some("ses_123"));
    }

    #[test]
    fn falls_back_to_raw_output() {
        let raw = "Plain CLI answer\n";
        assert_eq!(extract_answer_text(raw), raw);
        assert_eq!(extract_session_id(raw), None);
    }
}
