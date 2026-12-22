use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorStatus {
    pub connected: bool,
    pub supported: bool,
    pub version: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorExecResult {
    pub ok: bool,
    pub output: String,
}

#[cfg(target_os = "windows")]
mod win32_pipe {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::fs::OpenOptionsExt;

    const PIPE_NAME: &str = r"\\.\pipe\Cryp3dExecutor";
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

    fn send_pipe_command(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(0)
            .open(PIPE_NAME)
            .map_err(|_| {
                "Internal executor pipe not connected. Inject cryp3d_internal.dll into RobloxPlayerBeta.exe first (Hyperion blocks standard LoadLibrary).".to_string()
            })?;

        let _ = FILE_FLAG_OVERLAPPED;
        let mut line = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        line.push('\n');
        file.write_all(line.as_bytes())
            .map_err(|e| format!("Failed writing to executor pipe: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed flushing executor pipe: {e}"))?;

        let mut reader = BufReader::new(file);
        let mut resp = String::new();
        reader
            .read_line(&mut resp)
            .map_err(|e| format!("Failed reading from executor pipe: {e}"))?;

        serde_json::from_str(&resp)
            .map_err(|e| format!("Invalid response from internal executor: {e}"))
    }

    pub fn get_status() -> ExecutorStatus {
        let ping = serde_json::json!({ "op": "ping" });
        match send_pipe_command(&ping) {
            Ok(v) => ExecutorStatus {
                connected: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                supported: true,
                version: v
                    .get("version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("0.751.0.7511602")
                    .to_string(),
                message: v
                    .get("message")
                    .and_then(|x| x.as_str())
                    .unwrap_or("Connected to cryp3d_internal.dll")
                    .to_string(),
            },
            Err(err) => ExecutorStatus {
                connected: false,
                supported: true,
                version: "0.751.0.7511602".into(),
                message: err,
            },
        }
    }

    pub fn execute(code: String, chunk_name: String, identity: u8) -> Result<ExecutorExecResult, String> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return Err("Script editor is empty.".into());
        }
        let req = serde_json::json!({
            "op": "exec",
            "chunk": chunk_name,
            "identity": identity,
            "code": code,
        });
        let v = send_pipe_command(&req)?;
        Ok(ExecutorExecResult {
            ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
            output: v
                .get("message")
                .and_then(|x| x.as_str())
                .unwrap_or("Executed.")
                .to_string(),
        })
    }

    pub fn set_config(identity: u8, auto_exec: bool) -> Result<(), String> {
        let req = serde_json::json!({
            "op": "config",
            "identity": identity,
            "auto_exec": auto_exec,
        });
        let _ = send_pipe_command(&req)?;
        Ok(())
    }
}

pub fn get_status() -> ExecutorStatus {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::get_status()
    }
    #[cfg(not(target_os = "windows"))]
    {
        ExecutorStatus {
            connected: false,
            supported: false,
            version: "0.751.0.7511602".into(),
            message: "Internal executor bridge is supported on Windows only.".into(),
        }
    }
}

pub fn execute(code: String, chunk_name: String, identity: u8) -> Result<ExecutorExecResult, String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::execute(code, chunk_name, identity)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (code, chunk_name, identity);
        Err("Internal executor bridge is supported on Windows only.".into())
    }
}

pub fn set_config(identity: u8, auto_exec: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::set_config(identity, auto_exec)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (identity, auto_exec);
        Err("Internal executor bridge is supported on Windows only.".into())
    }
}
