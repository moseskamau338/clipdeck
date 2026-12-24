use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Stdio;
use std::sync::Mutex;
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

/// Splits a byte stream into lines on `\n` *or* `\r`. aria2c redraws its
/// progress readout with bare `\r`, which `lines()` would never yield.
#[derive(Default)]
pub struct LineSplitter {
    buf: Vec<u8>,
}

impl LineSplitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut out = vec![];
        for &b in bytes {
            if b == b'\n' || b == b'\r' {
                self.flush_into(&mut out);
            } else {
                self.buf.push(b);
            }
        }
        out
    }

    pub fn finish(&mut self) -> Option<String> {
        let mut out = vec![];
        self.flush_into(&mut out);
        out.pop()
    }

    fn flush_into(&mut self, out: &mut Vec<String>) {
        let line = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        if !line.trim().is_empty() {
            out.push(line);
        }
    }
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
            use tokio::io::AsyncReadExt;
            let mut reader = reader;
            let mut splitter = LineSplitter::default();
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                for l in splitter.push(&buf[..n]) {
                    let _ = tx.send(l);
                }
            }
            if let Some(l) = splitter.finish() {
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

#[cfg(test)]
mod tests {
    use super::LineSplitter;

    #[test]
    fn splits_aria2_carriage_return_readouts() {
        let mut s = LineSplitter::default();
        let mut got = s.push(b"[download] Destination: a.mp4\n\r          \r[#7a2728 144KiB/614KiB(23%) CN:1 DL:126KiB ETA:3s]\r[#7a2");
        got.extend(s.push(b"728 614KiB/614KiB(100%) CN:1 DL:126KiB]CDPROG|100.0%\r\npartial"));
        got.extend(s.finish());
        assert_eq!(got, vec![
            "[download] Destination: a.mp4",
            "[#7a2728 144KiB/614KiB(23%) CN:1 DL:126KiB ETA:3s]",
            "[#7a2728 614KiB/614KiB(100%) CN:1 DL:126KiB]CDPROG|100.0%",
            "partial",
        ]);
    }
}
