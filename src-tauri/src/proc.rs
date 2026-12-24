use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Stdio;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

#[derive(Default)]
pub struct Jobs {
    pids: Mutex<HashMap<String, u32>>,
    cancelled: Mutex<HashSet<String>>,
}

impl Jobs {
    pub fn is_cancelled(&self, id: &str) -> bool {
        self.cancelled.lock().unwrap().contains(id)
    }

    pub fn cancel(&self, id: &str) {
        self.cancelled.lock().unwrap().insert(id.to_string());
        if let Some(pid) = self.pids.lock().unwrap().get(id).copied() {
            kill_tree(pid);
        }
    }

    pub fn finish(&self, id: &str) {
        self.pids.lock().unwrap().remove(id);
        self.cancelled.lock().unwrap().remove(id);
    }
}

fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &format!("-{pid}")])
            .status();
    }
}

/// A Command that never flashes a console window and gets its own process group.
pub fn command(bin: &str) -> Command {
    let mut c = Command::new(bin);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    #[cfg(unix)]
    c.process_group(0);
    c
}

/// Runs a process, feeding every stdout/stderr line to `on_line`.
/// On failure returns the last few output lines as the error.
pub async fn run(
    jobs: &Jobs,
    id: &str,
    bin: &str,
    args: &[String],
    mut on_line: impl FnMut(&str),
) -> Result<(), String> {
    if jobs.is_cancelled(id) {
        return Err("Cancelled".into());
    }
    let mut child = command(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start {bin}: {e}"))?;
    if let Some(pid) = child.id() {
        jobs.pids.lock().unwrap().insert(id.to_string(), pid);
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    for reader in [Box::new(out) as Box<dyn tokio::io::AsyncRead + Unpin + Send>, Box::new(err)] {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let _ = tx.send(l);
            }
        });
    }
    drop(tx);

    let mut tail: VecDeque<String> = VecDeque::new();
    while let Some(line) = rx.recv().await {
        on_line(&line);
        let is_noise = crate::progress::parse_progress(&line).is_some() || line.contains('=');
        if !is_noise || line.contains("ERROR") {
            tail.push_back(line);
            if tail.len() > 6 {
                tail.pop_front();
            }
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    jobs.pids.lock().unwrap().remove(id);

    if jobs.is_cancelled(id) {
        Err("Cancelled".into())
    } else if status.success() {
        Ok(())
    } else {
        let msg: Vec<String> = tail.into_iter().filter(|l| !l.trim().is_empty()).collect();
        Err(if msg.is_empty() { format!("{bin} failed ({status})") } else { msg.join("\n") })
    }
}

/// Runs to completion and returns stdout (for quick, non-cancellable calls).
pub async fn output(bin: &str, args: &[&str]) -> Result<String, String> {
    let o = command(bin)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Could not start {bin}: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&o.stderr);
        let out = String::from_utf8_lossy(&o.stdout);
        Err(format!("{}{}", err.trim(), out.trim()).trim().to_string())
    }
}
