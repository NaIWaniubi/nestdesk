// ai.rs — OpenAI 兼容 API 语义分类（只发送文件名，不发送文件内容）
// 结果必须经过严格 JSON 解析 + 组名清洗 + 路径白名单校验，才能进入归档。

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

const MAX_API_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct TempFile {
    path: std::path::PathBuf,
    armed: bool,
}
impl TempFile {
    fn create(prefix: &str) -> Result<(Self, std::fs::File), String> {
        for _ in 0..128 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "{prefix}-{}-{}-{}.tmp",
                std::process::id(),
                nanos,
                TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
            {
                Ok(f) => return Ok((Self { path, armed: true }, f)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create temp file failed: {e}")),
            }
        }
        Err("could not allocate unique temp file".into())
    }
}
impl Drop for TempFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AiSuggestion {
    pub path: String,
    pub name: String,
    pub group: String,
    #[serde(default)]
    pub reason: String,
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

/// 通过 PowerShell 发 POST。请求/响应均使用唯一 create_new 临时文件；响应边接收边
/// 限制 4MiB，Rust 侧再流式复核。密钥只通过 stdin 传递，不进入命令行或日志。
fn http_post_json(
    url: &str,
    api_key: &str,
    body: &str,
    timeout_secs: u64,
) -> Result<String, String> {
    use std::io::Write;
    let (_tmp_body, mut body_file) = TempFile::create("nestdesk-ai-body")?;
    body_file
        .write_all(body.as_bytes())
        .map_err(|e| format!("write request body failed: {e}"))?;
    body_file
        .flush()
        .map_err(|e| format!("flush request body failed: {e}"))?;
    body_file
        .sync_all()
        .map_err(|e| format!("sync request body failed: {e}"))?;
    drop(body_file);
    let (_tmp_out, out_file) = TempFile::create("nestdesk-ai-out")?;
    drop(out_file);
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; Add-Type -AssemblyName System.Net.Http; $u=[Console]::In.ReadLine(); $k=[Console]::In.ReadLine(); $f=[Console]::In.ReadLine(); $o=[Console]::In.ReadLine(); try {{ $s=[IO.File]::OpenRead($f); $content=[System.Net.Http.StreamContent]::new($s); $content.Headers.ContentType=[System.Net.Http.Headers.MediaTypeHeaderValue]::Parse('application/json; charset=utf-8'); $req=[System.Net.Http.HttpRequestMessage]::new([System.Net.Http.HttpMethod]::Post,$u); $req.Content=$content; if($k -ne ''){{ $req.Headers.Authorization=[System.Net.Http.Headers.AuthenticationHeaderValue]::new('Bearer',$k) }}; $h=New-Object System.Net.Http.HttpClientHandler; if($u.StartsWith('http://127.0.0.1:') -or $u.StartsWith('http://localhost:') -or $u.StartsWith('https://127.0.0.1:') -or $u.StartsWith('https://localhost:')){{ $h.UseProxy=$false }}; $c=New-Object System.Net.Http.HttpClient($h); $r=$c.SendAsync($req,[System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult(); if(-not $r.IsSuccessStatusCode){{exit 4}}; $i=$r.Content.ReadAsStreamAsync().GetAwaiter().GetResult(); $out=[IO.File]::Create($o); $b=New-Object byte[] 65536; $total=0L; while(($n=$i.Read($b,0,$b.Length)) -gt 0){{ $total += $n; if($total -gt {MAX_API_RESPONSE_BYTES}){{ exit 5 }}; $out.Write($b,0,$n) }}; $out.Dispose(); $i.Dispose(); $s.Dispose(); $c.Dispose() }} catch {{ exit 3 }}"
    );
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    {
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stdin unavailable".into());
        };
        if let Err(e) = writeln!(stdin, "{url}")
            .and_then(|_| writeln!(stdin, "{api_key}"))
            .and_then(|_| writeln!(stdin, "{}", _tmp_body.path.display()))
            .and_then(|_| writeln!(stdin, "{}", _tmp_out.path.display()))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("write API input failed: {e}"));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.saturating_add(10));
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
                let _ = child.wait();
                return Err(format!("wait failed: {e}"));
            }
        }
    };
    if !matches!(status, Some(s) if s.success()) {
        return Err(match status {
            None => "API 请求超时".into(),
            Some(s) if s.code() == Some(5) => "API response exceeds 4MiB limit".into(),
            Some(s) => format!("API 请求失败（退出码 {:?}）", s.code()),
        });
    }
    read_api_response(&_tmp_out.path)
}

fn read_api_response(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("读取 API 响应失败: {e}"))?;
    let mut bytes = Vec::with_capacity(MAX_API_RESPONSE_BYTES.min(1 << 20));
    file.take(MAX_API_RESPONSE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取 API 响应失败: {e}"))?;
    if bytes.len() > MAX_API_RESPONSE_BYTES {
        return Err("API response exceeds 4MiB limit".into());
    }
    String::from_utf8(bytes).map_err(|e| format!("API 响应不是 UTF-8: {e}"))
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
pub fn parse_openai_response(
    response: &str,
    allowed: &[(String, String)],
) -> Result<Vec<AiSuggestion>, String> {
    let root: serde_json::Value =
        serde_json::from_str(response).map_err(|e| format!("API 响应不是合法 JSON: {e}"))?;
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
        let path = item
            .get("path")
            .and_then(|x| x.as_str())
            .or_else(|| item.get("name").and_then(|x| x.as_str()))
            .unwrap_or("");
        let group_raw = item.get("group").and_then(|x| x.as_str()).unwrap_or("其他");
        let reason = item
            .get("reason")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if let Some((full_path, name)) = allowed.iter().find(|(fp, n)| {
            // 模型既可返回完整路径，也可只返回文件名
            fp == path
                || n == path
                || Path::new(n).file_name().and_then(|x| x.to_str()) == Some(path)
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
pub fn classify(
    base_url: &str,
    api_key: &str,
    model: &str,
    files: &[(String, String)],
) -> Result<Vec<AiSuggestion>, String> {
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
            (
                "C:/Users/x/Desktop/实习报告.pdf".into(),
                "实习报告.pdf".into(),
            ),
            (
                "C:/Users/x/Desktop/IMG_001.PNG".into(),
                "IMG_001.PNG".into(),
            ),
        ]
    }

    #[test]
    fn endpoint_normalization() {
        assert_eq!(
            endpoint("http://localhost:3065").unwrap(),
            "http://localhost:3065/v1/chat/completions"
        );
        assert_eq!(
            endpoint("http://localhost:3065/v1").unwrap(),
            "http://localhost:3065/v1/chat/completions"
        );
        assert_eq!(
            endpoint("http://localhost:3065/v1/chat/completions").unwrap(),
            "http://localhost:3065/v1/chat/completions"
        );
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

    #[test]
    fn rust_response_reader_enforces_limit_and_utf8() {
        use std::io::Write;

        let (oversized, mut file) = TempFile::create("nestdesk-ai-limit-test").unwrap();
        file.write_all(&vec![b'x'; MAX_API_RESPONSE_BYTES + 1])
            .unwrap();
        drop(file);
        assert!(read_api_response(&oversized.path)
            .unwrap_err()
            .contains("exceeds"));

        let (valid, mut file) = TempFile::create("nestdesk-ai-valid-test").unwrap();
        file.write_all(b"{\"ok\":true}").unwrap();
        drop(file);
        assert_eq!(read_api_response(&valid.path).unwrap(), "{\"ok\":true}");
    }

    #[test]
    #[ignore = "requires a responsive Windows PowerShell HTTP stack; run explicitly on a clean host"]
    fn http_post_rejects_oversized_response() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if std::time::Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stream.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let body = vec![b'x'; 4 * 1024 * 1024 + 1];
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let result = http_post_json(
            &format!("http://{addr}/v1/chat/completions"),
            "dummy-key",
            "{}",
            2,
        );
        server.join().unwrap();
        let err = result.expect_err("oversized API response must be rejected");
        assert!(err.contains("exceeds"), "wrong failure reason: {err}");
    }
}
