use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const PIPE_LIMIT: usize = 1024 * 1024;
const LIMIT: Duration = Duration::from_secs(120);

// Offline recognizer that ships with Windows. Recognize throws once the file ends.
const RECOGNIZE: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false
Add-Type -AssemblyName System.Speech
$info=[Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()|Select-Object -First 1
if(!$info){[Console]::Error.Write('No Windows speech recognizer is installed. Add a speech language in Windows Settings or set a local command.');exit 2}
$engine=New-Object Speech.Recognition.SpeechRecognitionEngine $info
$engine.LoadGrammar((New-Object Speech.Recognition.DictationGrammar))
$engine.SetInputToWaveFile($env:PUMICE_WAV)
$parts=@()
while($true){try{$r=$engine.Recognize()}catch{break};if($r){$parts+=$r.Text}}
[Console]::Out.Write($parts -join ' ')
"#;

struct TempWav(PathBuf);
impl TempWav {
    fn new(kind: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Self(std::env::temp_dir().join(format!("pumice-{kind}-{nonce}.wav")))
    }
}
impl Drop for TempWav {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

// Split on spaces outside double quotes. No shell is involved.
fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut part, mut quoted, mut started) = (String::new(), false, false);
    for c in line.trim().chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut part));
                    started = false
                }
            }
            c => {
                part.push(c);
                started = true
            }
        }
    }
    if started {
        out.push(part)
    }
    out
}

fn custom(line: &str, wav: &str) -> Result<Command, String> {
    let mut parts = split(line).into_iter();
    let program = parts.next().ok_or("The speech command is empty.")?;
    let mut cmd = Command::new(program);
    cmd.args(parts.map(|p| p.replace("{wav}", wav)));
    Ok(cmd)
}

fn run(mut cmd: Command, input: &[u8], limit: Duration) -> Result<String, String> {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (job, mut child) = crate::engine::spawn_contained(&mut cmd)
        .map_err(|e| format!("Could not start the speech command: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("No input pipe")?;
    let input = input.to_vec();
    thread::spawn(move || stdin.write_all(&input));
    // Drain both pipes while waiting so a chatty program cannot block itself.
    let out = crate::workspace::drain_capped(child.stdout.take().ok_or("No output pipe")?, PIPE_LIMIT);
    let err = crate::workspace::drain_capped(child.stderr.take().ok_or("No error pipe")?, PIPE_LIMIT);
    let until = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= until {
            drop(job);
            let _ = child.kill();
            let _ = child.wait();
            return Err("The speech command timed out.".into());
        }
        thread::sleep(Duration::from_millis(30));
    };
    // Descendants can inherit the pipes. Keep the deadline until both reach EOF.
    let receive = |pipe: std::sync::mpsc::Receiver<String>| {
        pipe.recv_timeout(until.saturating_duration_since(Instant::now()))
            .map_err(|_| "The speech command timed out.".to_owned())
    };
    let out = receive(out)?;
    let err = receive(err)?;
    job.release();
    if status.success() {
        return Ok(out.trim().to_owned());
    }
    let detail: String = err.trim().chars().take(400).collect();
    Err(if detail.is_empty() { format!("The speech command failed ({status}).") } else { detail })
}

fn transcribe_wav(wav: &[u8], command: &str) -> Result<String, String> {
    let file = TempWav::new("dictation");
    fs::write(&file.0, wav).map_err(|e| e.to_string())?;
    let path = file.0.to_string_lossy();
    let cmd = if command.trim().is_empty() {
        let mut cmd = Command::new(crate::connection::powershell());
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", RECOGNIZE]).env("PUMICE_WAV", &*path);
        cmd
    } else {
        let mut cmd = custom(command, &path)?;
        if !command.contains("{wav}") {
            cmd.arg(&*path);
        }
        cmd
    };
    run(cmd, &[], LIMIT)
}

// Text goes to stdin. A command without {wav} plays the audio itself and returns nothing.
fn synthesize(text: &str, command: &str) -> Result<Vec<u8>, String> {
    let file = TempWav::new("speech");
    run(custom(command, &file.0.to_string_lossy())?, text.as_bytes(), LIMIT)?;
    if !command.contains("{wav}") {
        return Ok(Vec::new());
    }
    fs::read(&file.0).map_err(|_| "The speech command wrote no audio to {wav}.".into())
}

#[tauri::command]
pub async fn transcribe(wav: Vec<u8>, command: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || transcribe_wav(&wav, &command))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn speak(text: String, command: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || synthesize(&text, &command))
        .await
        .map_err(|e| e.to_string())?
        .map(tauri::ipc::Response::new)
}

#[cfg(all(test,windows))]
mod tests {
    use super::*;
    #[test]
    fn speech_commands() {
        assert_eq!(
            split(r#""C:\My Tools\whisper.exe" -m "a b.bin"  -f {wav} """#),
            [r"C:\My Tools\whisper.exe", "-m", "a b.bin", "-f", "{wav}", ""]
        );
        assert!(split("  ").is_empty());
        let cmd=crate::connection::windows_tool("cmd.exe");
        let cmd=cmd.to_str().unwrap();
        // The recording reaches the program, and the temp file is gone afterwards.
        assert_eq!(transcribe_wav(b"hello words", &format!("{cmd} /d /c type {{wav}}")).unwrap(), "hello words");
        // Piper style: text in on stdin, audio out at {wav}.
        let copy = format!("{cmd} /d /c more > {{wav}}");
        assert!(String::from_utf8(synthesize("read me", &copy).unwrap()).unwrap().starts_with("read me"));
        assert!(synthesize("x", &format!("{cmd} /d /c exit 0 {{wav}}")).is_err());
        assert!(transcribe_wav(b"", r"C:\missing\whisper.exe").unwrap_err().contains("Could not start"));
        // More output than a pipe buffer holds must not hang.
        let mut big = Command::new(cmd);
        big.args(["/d", "/c", "for /l %i in (1,1,9000) do @echo 0123456789"]);
        assert!(run(big, &[], Duration::from_secs(30)).unwrap().len() > 70_000);
        let mut noisy = Command::new(crate::connection::powershell());
        noisy.args(["-NoProfile", "-Command", "[Console]::Error.Write('e'*1100000); [Console]::Write('x'*1100000)"]);
        assert_eq!(run(noisy, &[], Duration::from_secs(30)).unwrap().len(), PIPE_LIMIT);
        let mut slow = Command::new(crate::connection::windows_tool("ping.exe"));
        slow.args(["-n", "20", "127.0.0.1"]);
        assert!(run(slow, &[], Duration::from_millis(200)).unwrap_err().contains("timed out"));
    }
}
