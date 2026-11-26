// ai.rs — OpenAI 兼容 API 语义分类（只发送文件名，不发送文件内容）
// 结果必须经过严格 JSON 解析 + 组名清洗 + 路径白名单校验，才能进入归档。

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AiSuggestion {
    pub path: String,
    pub name: String,
    pub group: String,
    #[serde(default)]
    pub reason: String,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 规范化 OpenAI 兼容 endpoint。
pub fn endpoint(base: &str) -> Result<String, String> {
    let mut b = base.trim().trim_end_matches('/').to_string();
    if !(b.starts_with("http://") || b.starts_with("https://")) {
        return Err("API 地址必须以 http:// 或 https:// 开头".into());
    }
    if b.ends_with("/chat/completions") {
        return Ok(b);
    }
    if b.ends_with("/v1") {
        b.push_str("/chat/completions");
    } else {
        b.push_str("/v1/chat/completions");
    }
    Ok(b)
}

/// 通过 PowerShell 发 POST，body 先写临时文件（避免命令行引号与 UTF-8 编码问题）。
fn http_post_json(url: &str, api_key: &str, body: &str, timeout_secs: u64) -> Result<String, String> {
    let tmp_body = std::env::temp_dir().join(format!("nestdesk-ai-body-{}-{}.json", std::process::id(), now_ms()));
    let tmp_out = std::env::temp_dir().join(format!("nestdesk-ai-out-{}-{}.json", std::process::id(), now_ms()));
    std::fs::write(&tmp_body, body.as_bytes()).map_err(|e| format!("write request body failed: {e}"))?;
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; $u=[Console]::In.ReadLine(); $k=[Console]::In.ReadLine(); $f=[Console]::In.ReadLine(); $o=[Console]::In.ReadLine(); try {{ $json=[IO.File]::ReadAllText($f,[Text.Encoding]::UTF8); $h=@{{}}; if($k -ne ''){{ $h['Authorization']='Bearer '+$k }}; Invoke-WebRequest -Uri $u -Method Post -Headers $h -ContentType 'application/json; charset=utf-8' -Body $json -OutFile $o -UseBasicParsing -TimeoutSec {timeout_secs} }} catch {{ exit 3 }}"
    );
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        // 密钥只通过 stdin 传递，不进日志/命令行
        let _ = writeln!(stdin, "{url}");
        let _ = writeln!(stdin, "{api_key}");
        let _ = writeln!(stdin, "{}", tmp_body.to_string_lossy());
        let _ = writeln!(stdin, "{}", tmp_out.to_string_lossy());
    }
    let deadline = Instant::now() + Duration::from_secs(timeout_secs + 10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = std::fs::remove_file(&tmp_body);
                let _ = std::fs::remove_file(&tmp_out);
                return Err(format!("wait failed: {e}"));
            }
        }
    };
    let ok = matches!(status, Some(s) if s.success());
    let _ = std::fs::remove_file(&tmp_body);
    if !ok {
        let _ = std::fs::remove_file(&tmp_out);
        return Err(match status {
            None => "API 请求超时".into(),
            Some(s) => format!("API 请求失败（退出码 {:?}）", s.code()),
        });
    }
    let text = std::fs::read_to_string(&tmp_out).map_err(|e| format!("读取 API 响应失败: {e}"))?;
    let _ = std::fs::remove_file(&tmp_out);
    Ok(text)
}

/// 从模型回复中提取 assignments JSON：兼容 ```json 围栏、数组或 {"assignments":[...]}。
pub fn extract_assignments(content: &str) -> Vec<serde_json::Value> {
    let mut text = content.trim().to_string();
    if let Some(start) = text.find("```") {
        // 去掉首行 ```json 与末尾 ```
        if let Some(nl) = text[start..].find('\n') {
            text = text[start + nl + 1..].to_string();
        }
        if let Some(end) = text.rfind("```") {
            text = text[..end].to_string();
        }
    }
    let text = text.trim();
    // 优先找 assignments 数组
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(a) = v.get("assignments").and_then(|x| x.as_array()) {
            return a.clone();
        }
        if let Some(a) = v.as_array() {
            return a.clone();
        }
    }
    // 容错：截取最外层 [ ... ]
    if let Some(start) = text.find('[') {
        if let Some(end) = text.rfind(']') {
            if end > start {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text[start..=end]) {
                    if let Some(a) = v.as_array() {
                        return a.clone();
                    }
                }
            }
        }
    }
    Vec::new()
}

/// 解析 OpenAI 响应，返回文件名 → 组名建议。
pub fn parse_openai_response(response: &str, allowed: &[(String, String)]) -> Result<Vec<AiSuggestion>, String> {
    let root: serde_json::Value = serde_json::from_str(response)
        .map_err(|e| format!("API 响应不是合法 JSON: {e}"))?;
    let content = root
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .ok_or("API 响应缺少 choices[0].message.content")?;
    let items = extract_assignments(content);
    if items.is_empty() {
        return Err("模型未返回可识别的 assignments JSON".into());
    }
    let mut out = Vec::new();
    for item in items {
        let path = item.get("path").and_then(|x| x.as_str())
            .or_else(|| item.get("name").and_then(|x| x.as_str()))
            .unwrap_or("");
        let group_raw = item.get("group").and_then(|x| x.as_str()).unwrap_or("其他");
        let reason = item.get("reason").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if let Some((full_path, name)) = allowed.iter().find(|(fp, n)| {
            // 模型既可返回完整路径，也可只返回文件名
            fp == path || n == path || Path::new(n).file_name().and_then(|x| x.to_str()) == Some(path)
        }) {
            out.push(AiSuggestion {
                path: full_path.clone(),
                name: name.clone(),
                group: crate::fs_core::safe_group(group_raw),
                reason,
            });
        }
    }
    if out.is_empty() {
        return Err("模型返回的文件名与当前桌面不匹配".into());
    }
    Ok(out)
}

/// 调 OpenAI 兼容 API，对给定文件清单做语义分类。
pub fn classify(base_url: &str, api_key: &str, model: &str, files: &[(String, String)]) -> Result<Vec<AiSuggestion>, String> {
    if files.is_empty() {
        return Err("桌面没有可分析的文件".into());
    }
    if model.trim().is_empty() {
        return Err("请先填写模型名".into());
    }
    let url = endpoint(base_url)?;
    let names: Vec<String> = files.iter().map(|(_, n)| n.clone()).collect();
    let prompt = format!(
        "你是桌面文件语义分类助手。请仅根据文件名判断语义分类，不要读取文件内容。\n\
         可用类别优先使用：图片、文档、视频、音频、安装包、压缩包、代码、论文、数据集、其他。\n\
         如果文件名显示明确语义（如实习材料、比赛报名、课程作业、CAD图纸、字体），可以创建更具体的新类别（中文，2-8字）。\n\
         请只返回 JSON 数组，每项形如 {{\"name\":\"原文件名\",\"group\":\"类别\",\"reason\":\"简短原因\"}}。\n\
         必须覆盖全部文件，name 必须与输入完全一致。文件清单：\n{}",
        serde_json::to_string(&names).unwrap_or_else(|_| "[]".into())
    );
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            {"role": "system", "content": "你只输出合法 JSON，不要 Markdown，不要解释。"},
            {"role": "user", "content": prompt}
        ]
    });
    let response = http_post_json(&url, api_key, &body.to_string(), 60)?;
    parse_openai_response(&response, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<(String, String)> {
        vec![
            ("C:/Users/x/Desktop/实习报告.pdf".into(), "实习报告.pdf".into()),
            ("C:/Users/x/Desktop/IMG_001.PNG".into(), "IMG_001.PNG".into()),
        ]
    }

    #[test]
    fn endpoint_normalization() {
        assert_eq!(endpoint("http://localhost:3065").unwrap(), "http://localhost:3065/v1/chat/completions");
        assert_eq!(endpoint("http://localhost:3065/v1").unwrap(), "http://localhost:3065/v1/chat/completions");
        assert_eq!(endpoint("http://localhost:3065/v1/chat/completions").unwrap(), "http://localhost:3065/v1/chat/completions");
    }

    #[test]
    fn parse_array_and_fences() {
        let resp = r#"{"choices":[{"message":{"content":"```json\n[{\"name\":\"实习报告.pdf\",\"group\":\"实习材料\",\"reason\":\"实习相关\"},{\"name\":\"IMG_001.PNG\",\"group\":\"图片\"}]\n```"}}]}"#;
        let out = parse_openai_response(resp, &files()).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].group, "实习材料");
        assert_eq!(out[1].group, "图片");
    }

    #[test]
    fn rejects_unknown_file_and_bad_group() {
        let resp = r#"{"choices":[{"message":{"content":"[{\"name\":\"不存在.txt\",\"group\":\"x\"},{\"name\":\"实习报告.pdf\",\"group\":\"../../evil\"}]"}}]}"#;
        let out = parse_openai_response(resp, &files()).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].group, "其他", "路径穿越组名必须回落到其他");
    }

    #[test]
    fn supports_assignments_object() {
        let resp = r#"{"choices":[{"message":{"content":"{\"assignments\":[{\"name\":\"IMG_001.PNG\",\"group\":\"图片\"}]}"}}]}"#;
        let out = parse_openai_response(resp, &files()).unwrap();
        assert_eq!(out.len(), 1);
    }
}
