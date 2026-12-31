#![cfg(test)]
//! Real PTY end-to-end smoke tests for `io/collet-tty` exercising both `AltScreen`
//! and `InlineDrawer` modes when `stdin` is a pipe and `stdout` is captured.

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use collet_term::{ColorTier, SgrStyle};
use collet_tui::{
    CellGrid, CursorPlacement, InputEvent, KeyCode, KeyDecoder, SurfaceMode, ViewportHeight,
    diff_frames,
};
use portable_pty::{Child, CommandBuilder, ExitStatus, PtySize, native_pty_system};
use rustix::fs::{Mode, OFlags, open};
use rustix::termios::{LocalModes, tcgetattr};
use tempfile::TempDir;

const CHILD_MODE_ENV: &str = "COLLET_PTY_CHILD_MODE";

/// Child process entrypoint invoked inside a real PTY with redirected `stdin` and `stdout`.
#[test]
fn pty_smoke_child_dispatch() {
    let Ok(mode_name) = std::env::var(CHILD_MODE_ENV) else {
        return;
    };

    // 1. Read piped stdin completely (decoupled from /dev/tty).
    let mut piped = String::new();
    std::io::stdin()
        .read_to_string(&mut piped)
        .expect("read piped stdin");

    // 2. Capture initial /dev/tty termios before entering raw mode.
    let pre_tty = open("/dev/tty", OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
        .expect("open /dev/tty before guard");
    let pre_termios = tcgetattr(&pre_tty).expect("tcgetattr pre");
    assert!(pre_termios.local_modes.contains(LocalModes::ICANON));
    drop(pre_tty);

    // 3. Open TtyGuard over /dev/tty in the requested surface mode.
    let (mode, marker) = match mode_name.as_str() {
        "alt" => (SurfaceMode::AltScreen, "COLLET-ALT-READY"),
        "inline" => (
            SurfaceMode::InlineDrawer {
                height: ViewportHeight::clamped(4),
            },
            "COLLET-INLINE-READY",
        ),
        other => panic!("unexpected mode {other}"),
    };

    let mut guard = collet_tty::TtyGuard::open_dev_tty(mode).expect("open_dev_tty");
    let geom = guard.size().expect("TIOCGWINSZ");
    let grid_rows = match mode {
        SurfaceMode::AltScreen => geom.rows,
        SurfaceMode::InlineDrawer { height } => height.as_u16().min(geom.rows),
    };
    let mut grid = CellGrid::new(geom.cols, grid_rows);
    grid.put_str(0, 0, geom.cols, marker, SgrStyle::PLAIN);

    let mut frame = Vec::new();
    diff_frames(
        None,
        &grid,
        mode,
        ColorTier::Ansi256,
        CursorPlacement::HIDDEN,
        &mut frame,
    );
    guard.flush_frame(&frame).expect("flush_frame");

    // 4. Wait synchronously on /dev/tty for 'q' keypress via KeyDecoder.
    let mut decoder = KeyDecoder::new();
    let mut buf = [0u8; 64];
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut quit = false;
    while !quit && Instant::now() < deadline {
        let ready = guard.poll(None, 250).expect("poll /dev/tty");
        if ready.tty_readable {
            let n = guard.read_bytes(&mut buf).expect("read /dev/tty");
            for ev in decoder.feed(&buf[..n]) {
                if matches!(
                    ev,
                    InputEvent::Key {
                        code: KeyCode::Char('q'),
                        ..
                    }
                ) {
                    quit = true;
                }
            }
        }
    }
    assert!(quit, "child timed out waiting for 'q' on /dev/tty");

    // 5. Explicitly finish the #[tauten::must_finish] guard.
    guard.finish().expect("finish TtyGuard");

    // 6. Verify /dev/tty termios (ICANON & ECHO) were cleanly restored.
    let post_tty = open("/dev/tty", OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
        .expect("open /dev/tty after guard");
    let post_termios = tcgetattr(&post_tty).expect("tcgetattr post");
    assert_eq!(
        post_termios.local_modes.contains(LocalModes::ICANON),
        pre_termios.local_modes.contains(LocalModes::ICANON),
        "ICANON was not restored on /dev/tty"
    );
    assert_eq!(
        post_termios.local_modes.contains(LocalModes::ECHO),
        pre_termios.local_modes.contains(LocalModes::ECHO),
        "ECHO was not restored on /dev/tty"
    );

    // 7. Write clean payload to captured stdout (zero ANSI escapes).
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "\nCAPTURED_PAYLOAD:{piped}").expect("write captured stdout");
    stdout.flush().expect("flush stdout");
}

fn wait_for_exit(
    child: &mut dyn Child,
    output: &Receiver<Vec<u8>>,
    captured_pty: &mut Vec<u8>,
    deadline: Instant,
) -> Result<ExitStatus, String> {
    while Instant::now() < deadline {
        while let Ok(chunk) = output.try_recv() {
            captured_pty.extend_from_slice(&chunk);
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            while let Ok(chunk) = output.recv_timeout(Duration::from_millis(50)) {
                captured_pty.extend_from_slice(&chunk);
            }
            return Ok(status);
        }
        if let Ok(chunk) = output.recv_timeout(Duration::from_millis(20)) {
            captured_pty.extend_from_slice(&chunk);
        }
    }
    Err("timed out waiting for PTY child exit".into())
}

fn run_pty_session(mode: &str, piped_input: &str, expected_marker: &str) -> (String, String) {
    let dir = TempDir::new().expect("tempdir");
    let out_file = dir.path().join("captured_stdout.txt");
    let exe = std::env::current_exe().expect("current_exe");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 20,
            cols: 60,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"printf '%s' "$3" | "$1" --exact pty_smoke_child_dispatch --nocapture > "$2""#,
        "sh",
        exe.to_str().expect("utf8 exe"),
        out_file.to_str().expect("utf8 out_file"),
        piped_input,
    ]);
    cmd.env(CHILD_MODE_ENV, mode);
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone master reader");
    let mut writer = pair.master.take_writer().expect("take master writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn sh in pty");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(16);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .ok_or(RecvTimeoutError::Timeout)
            .expect("deadline before marker");
        let chunk = rx.recv_timeout(left).unwrap_or_else(|err| {
            let _ = child.kill();
            panic!(
                "{err} waiting for {expected_marker:?}; PTY output: {:?}",
                String::from_utf8_lossy(&pty_bytes)
            );
        });
        pty_bytes.extend_from_slice(&chunk);
        if pty_bytes
            .windows(expected_marker.len())
            .any(|w| w == expected_marker.as_bytes())
        {
            break;
        }
    }

    writer.write_all(b"q").expect("send q to /dev/tty");
    writer.flush().expect("flush q");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).unwrap_or_else(|err| {
        let _ = child.kill();
        panic!(
            "{err}; PTY output: {:?}",
            String::from_utf8_lossy(&pty_bytes)
        );
    });
    drop(rx);
    let _ = reader_thread.join();

    assert!(
        status.success(),
        "PTY child failed ({status:?}); PTY output: {:?}",
        String::from_utf8_lossy(&pty_bytes)
    );

    let captured_stdout = std::fs::read_to_string(&out_file).expect("read captured stdout");
    (
        String::from_utf8_lossy(&pty_bytes).into_owned(),
        captured_stdout,
    )
}

#[test]
fn alt_screen_with_piped_stdin_and_captured_stdout() {
    let (pty_out, stdout) = run_pty_session("alt", "hello-from-pipe", "COLLET-ALT-READY");
    assert!(pty_out.contains("\x1b[?1049h"), "missing alt-screen enter");
    assert!(pty_out.contains("\x1b[?2026h"), "missing DECSET 2026 start");
    assert!(pty_out.contains("\x1b[?2026l"), "missing DECSET 2026 end");
    assert!(pty_out.contains("\x1b[?1049l"), "missing alt-screen leave");
    assert!(
        !stdout.contains('\x1b'),
        "ANSI escape leaked to captured stdout: {stdout:?}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l == "CAPTURED_PAYLOAD:hello-from-pipe"),
        "missing piped payload in captured stdout: {stdout:?}"
    );
}

#[test]
fn inline_drawer_with_piped_stdin_and_captured_stdout() {
    let (pty_out, stdout) = run_pty_session("inline", "inline-pipe-data", "COLLET-INLINE-READY");
    assert!(
        !pty_out.contains("\x1b[?1049h"),
        "inline drawer must never enter alt-screen"
    );
    assert!(pty_out.contains("\x1b[?2026h"), "missing DECSET 2026 start");
    assert!(pty_out.contains("\x1b[?2026l"), "missing DECSET 2026 end");
    assert!(pty_out.contains("\x1b[?25h"), "missing cursor restore");
    assert!(
        !stdout.contains('\x1b'),
        "ANSI escape leaked to captured stdout: {stdout:?}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l == "CAPTURED_PAYLOAD:inline-pipe-data"),
        "missing piped payload in captured stdout: {stdout:?}"
    );
}

fn gauge_bin_path() -> std::path::PathBuf {
    static BUILT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let mut exe = std::env::current_exe().expect("current_exe");
            exe.pop();
            if exe.file_name().is_some_and(|n| n == "deps") {
                exe.pop();
            }
            let bin = exe.join("gauge");
            if !bin.exists() {
                let status = std::process::Command::new(env!("CARGO"))
                    .args(["build", "--locked", "-p", "gauge", "--bin", "gauge"])
                    .status()
                    .expect("invoke cargo build -p gauge");
                assert!(status.success(), "cargo build -p gauge failed");
            }
            bin
        })
        .clone()
}

fn assert_no_json_floats(val: &serde_json::Value) {
    match val {
        serde_json::Value::Number(n) => {
            assert!(
                !n.is_f64(),
                "wire schema must never contain IEEE-754 floats: {n}"
            );
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                assert_no_json_floats(item);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                assert_no_json_floats(v);
            }
        }
        _ => {}
    }
}

#[test]
fn gauge_cli_summary_json_jsonl_and_epipe() {
    let bin = gauge_bin_path();
    assert!(
        bin.exists(),
        "gauge binary not built at {}; run cargo build --workspace",
        bin.display()
    );

    // 1. --summary with NO_COLOR=1 and --sample-ms 0
    let sum0 = std::process::Command::new(&bin)
        .args(["--summary", "--sample-ms", "0"])
        .env("NO_COLOR", "1")
        .output()
        .expect("run gauge --summary");
    assert!(
        sum0.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&sum0.stderr)
    );
    let sum0_txt = String::from_utf8(sum0.stdout).expect("utf8");
    assert!(
        !sum0_txt.contains('\x1b'),
        "NO_COLOR summary leaked ANSI escapes"
    );
    assert!(sum0_txt.contains("host    "));
    assert!(sum0_txt.contains("cpu     "));
    assert!(sum0_txt.contains("mem     "));

    // 2. --summary with default 25ms micro-delta window reports instantaneous CPU%
    let sum_live = std::process::Command::new(&bin)
        .args(["--summary", "--no-color"])
        .output()
        .expect("run gauge --summary live");
    assert!(sum_live.status.success());
    let sum_live_txt = String::from_utf8(sum_live.stdout).expect("utf8");
    assert!(
        sum_live_txt.contains("% avg"),
        "missing CPU% avg in {sum_live_txt:?}"
    );

    // 3. --json snapshot schema & zero floats
    let snap_out = std::process::Command::new(&bin)
        .args(["--json", "--sample-ms", "0"])
        .output()
        .expect("run gauge --json");
    assert!(snap_out.status.success());
    let snap_val: serde_json::Value =
        serde_json::from_slice(&snap_out.stdout).expect("valid snapshot json");
    assert_eq!(snap_val["schema_version"], 1);
    assert_eq!(snap_val["tool"], "gauge");
    assert_eq!(snap_val["kind"], "gauge.snapshot.v1");
    assert!(
        !snap_val["data"]["processes"]
            .as_array()
            .expect("procs")
            .is_empty()
    );
    assert_no_json_floats(&snap_val);

    // 4. --summary --json summary schema
    let sum_json_out = std::process::Command::new(&bin)
        .args(["--summary", "--json", "--sample-ms", "0"])
        .output()
        .expect("run gauge --summary --json");
    assert!(sum_json_out.status.success());
    let sum_val: serde_json::Value =
        serde_json::from_slice(&sum_json_out.stdout).expect("valid summary json");
    assert_eq!(sum_val["kind"], "gauge.summary.v1");
    assert_no_json_floats(&sum_val);

    // 5. --jsonl -i 20 -n 2 emits exactly 2 newline-delimited envelopes
    let jsonl_out = std::process::Command::new(&bin)
        .args(["--jsonl", "-i", "20", "-n", "2"])
        .output()
        .expect("run gauge --jsonl");
    assert!(jsonl_out.status.success());
    let lines: Vec<&str> = std::str::from_utf8(&jsonl_out.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "expected 2 jsonl lines, got {}",
        lines.len()
    );
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("valid jsonl line");
        assert_eq!(v["kind"], "gauge.snapshot.v1");
        assert_no_json_floats(&v);
    }

    // 6. Clean EPIPE handling (`gauge --jsonl | head -n 1`)
    let epipe_out = std::process::Command::new("sh")
        .args([
            "-c",
            r#""$1" --jsonl -i 10 | head -n 1"#,
            "sh",
            bin.to_str().expect("utf8 bin"),
        ])
        .output()
        .expect("run epipe pipeline");
    assert!(epipe_out.status.success());
    let first_line = String::from_utf8(epipe_out.stdout).expect("utf8");
    let v: serde_json::Value = serde_json::from_str(first_line.trim()).expect("valid json");
    assert_eq!(v["kind"], "gauge.snapshot.v1");
}

#[test]
fn gauge_ports_and_signal_mismatch_rejection() {
    let bin = gauge_bin_path();
    // Bind a real ephemeral loopback TCP listener owned by this test process.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let local_port = listener.local_addr().expect("local_addr").port();
    let my_pid = std::process::id();

    // 1. gauge --ports --json finds our exact listening port + owning (pid, start_ticks)
    let ports_json = std::process::Command::new(&bin)
        .args(["--ports", "--json"])
        .output()
        .expect("run gauge --ports --json");
    assert!(ports_json.status.success());
    let val: serde_json::Value =
        serde_json::from_slice(&ports_json.stdout).expect("valid gauge.ports.v1 json");
    assert_eq!(val["schema_version"], 1);
    assert_eq!(val["tool"], "gauge");
    assert_eq!(val["kind"], "gauge.ports.v1");
    assert_no_json_floats(&val);
    let ports = val["data"]["ports"].as_array().expect("ports array");
    let found = ports.iter().find(|p| {
        p["local_port"] == u64::from(local_port)
            && p["local_addr"] == "127.0.0.1"
            && p["pid"] == u64::from(my_pid)
    });
    assert!(
        found.is_some(),
        "expected port {local_port} owned by pid {my_pid} in {ports:?}"
    );

    // 2. gauge --ports human output includes the bound port and PROTO header
    let ports_txt = std::process::Command::new(&bin)
        .args(["--ports", "--no-color"])
        .output()
        .expect("run gauge --ports");
    assert!(ports_txt.status.success());
    let txt = String::from_utf8(ports_txt.stdout).expect("utf8");
    assert!(txt.contains("PROTO"));
    assert!(txt.contains(&local_port.to_string()));
    drop(listener);

    // 3. gauge signal rejects mismatched start_ticks safely (zero signals sent to self!)
    let sig_out = std::process::Command::new(&bin)
        .args([
            "signal",
            "--pid",
            &my_pid.to_string(),
            "--start-ticks",
            "999999999999",
            "--sig",
            "TERM",
            "--json",
        ])
        .output()
        .expect("run gauge signal mismatch");
    assert!(
        !sig_out.status.success(),
        "mismatched start_ticks must exit non-zero"
    );
    let sig_val: serde_json::Value =
        serde_json::from_slice(&sig_out.stdout).expect("valid gauge.signal.v1 json");
    assert_eq!(sig_val["kind"], "gauge.signal.v1");
    assert_eq!(sig_val["data"]["sent_count"], 0);
    assert_eq!(sig_val["data"]["failed_count"], 1);
    assert_eq!(sig_val["data"]["results"][0]["status"], "gone");
    assert_eq!(sig_val["data"]["results"][0]["delivered"], false);

    // 4. gauge signal --stdin-jsonl batch mode rejects mismatched start_ticks safely
    let mut batch_cmd = std::process::Command::new(&bin)
        .args(["signal", "--stdin-jsonl", "--sig", "TERM", "--json"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn gauge signal --stdin-jsonl");
    {
        let mut stdin = batch_cmd.stdin.take().expect("stdin");
        writeln!(stdin, "{{\"pid\":{my_pid},\"start_ticks\":999999999998}}").expect("write jsonl");
    }
    let batch_out = batch_cmd.wait_with_output().expect("wait batch");
    assert!(!batch_out.status.success());
    let batch_val: serde_json::Value =
        serde_json::from_slice(&batch_out.stdout).expect("valid batch json");
    assert_eq!(batch_val["data"]["results"][0]["status"], "gone");
}

#[test]
fn gauge_interactive_pty_alt_screen_keys_resize_and_termios_restore() {
    let bin = gauge_bin_path();
    assert!(bin.exists(), "missing gauge binary at {}", bin.display());

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"pre=$(stty -g); "$1"; rc=$?; post=$(stty -g); if [ "$pre" != "$post" ]; then echo "TERMIOS_MISMATCH"; exit 99; fi; echo "TERMIOS_OK"; exit $rc"#,
        "sh",
        bin.to_str().expect("utf8 bin"),
    ]);
    cmd.env("TERM", "xterm-256color");
    cmd.env("NO_COLOR", "1");

    let mut reader = pair.master.try_clone_reader().expect("clone master reader");
    let mut writer = pair.master.take_writer().expect("take master writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn gauge in pty");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    let wait_for_marker = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!("{e} waiting for {:?}", String::from_utf8_lossy(marker))
            });
            buf.extend_from_slice(&chunk);
        }
    };

    // Wait for initial AltScreen render.
    wait_for_marker(b"GAUGE", &mut pty_bytes);

    // `y` copies the selected PID through OSC 52.
    writer.write_all(b"3jy").expect("move and yank");
    writer.flush().expect("flush yank");
    wait_for_marker(b"\x1b]52;c;", &mut pty_bytes);

    // Exercise interactive keys: / filter + Esc, F5 tree, F groves, F back, F6 ports, Enter inspect, x signal + Esc cancel, Z freeze
    writer.write_all(b"/gauge\r").expect("filter");
    writer.flush().expect("flush filter");
    std::thread::sleep(Duration::from_millis(80));
    writer.write_all(b"/\x1b").expect("clear filter");
    writer.flush().expect("flush clear filter");
    std::thread::sleep(Duration::from_millis(80));
    writer
        .write_all(b"\x1b[15~FF\x1b[17~")
        .expect("F5 tree, F groves, F6 ports");
    writer.flush().expect("flush views");
    wait_for_marker(b"PROTO", &mut pty_bytes);
    writer
        .write_all(b"\x1b[17~\r")
        .expect("F6 back to flat, Enter inspector");
    writer.flush().expect("flush flat");
    std::thread::sleep(Duration::from_millis(80));
    writer.write_all(b"x").expect("x signal bar");
    writer.flush().expect("flush x");
    std::thread::sleep(Duration::from_millis(80));
    writer.write_all(b"\x1b").expect("Esc cancel signal bar");
    writer.flush().expect("flush Esc");
    std::thread::sleep(Duration::from_millis(80));
    writer.write_all(b"Z").expect("Z freeze");
    writer.flush().expect("flush freeze");

    // Wait for [FROZEN] badge to appear, then resize (SIGWINCH) and quit with 'q'.
    wait_for_marker(b"[FROZEN]", &mut pty_bytes);
    pair.master
        .resize(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("resize pty");
    writer.write_all(b"q").expect("send q");
    writer.flush().expect("flush q");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).unwrap_or_else(|err| {
        let _ = child.kill();
        panic!("{err}");
    });
    drop(rx);
    let _ = reader_thread.join();

    let out_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "gauge PTY failed ({status:?})");
    assert!(out_str.contains("\x1b[?1049h"), "missing alt-screen enter");
    assert!(out_str.contains("\x1b[?2026h"), "missing DECSET 2026 start");
    assert!(out_str.contains("\x1b[?1049l"), "missing alt-screen leave");
    assert!(out_str.contains("\x1b[?25h"), "missing cursor restore");
    assert!(
        out_str.contains("TERMIOS_OK"),
        "termios was not restored cleanly"
    );
}

fn seam_bin_path() -> std::path::PathBuf {
    static BUILT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let mut exe = std::env::current_exe().expect("current_exe");
            exe.pop();
            if exe.file_name().is_some_and(|n| n == "deps") {
                exe.pop();
            }
            let bin = exe.join("seam");
            if !bin.exists() {
                let status = std::process::Command::new(env!("CARGO"))
                    .args(["build", "--locked", "-p", "seam", "--bin", "seam"])
                    .status()
                    .expect("invoke cargo build -p seam");
                assert!(status.success(), "cargo build -p seam failed");
            }
            bin
        })
        .clone()
}

fn git_cmd(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Collet Test")
        .env("GIT_AUTHOR_EMAIL", "test@collet.dev")
        .env("GIT_COMMITTER_NAME", "Collet Test")
        .env("GIT_COMMITTER_EMAIL", "test@collet.dev")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .expect("spawn git fixture command");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn seam_in_process_git_worktree_staged_range_and_json_contracts() {
    let bin = seam_bin_path();
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();

    git_cmd(root, &["init", "-q", "-b", "main"]);
    std::fs::write(
        root.join("alpha.rs"),
        "fn alpha() -> u32 {\n    let x = 1;\n    x + 1\n}\n",
    )
    .expect("write alpha v1");
    std::fs::write(root.join("beta.rs"), "fn beta() -> u32 { 10 }\n").expect("write beta v1");
    git_cmd(root, &["add", "."]);
    git_cmd(root, &["commit", "-q", "-m", "initial"]);

    // Clean repo: --exit-code returns 0.
    let clean_rc = std::process::Command::new(&bin)
        .args(["--json", "--exit-code"])
        .current_dir(root)
        .output()
        .expect("seam clean");
    assert!(clean_rc.status.success());

    // Same size, and the same mtime as the index: only the content shows the change.
    let beta = root.join("beta.rs");
    let now = std::time::SystemTime::now();
    let stamp = |path: &std::path::Path| {
        let file = std::fs::File::options().write(true).open(path);
        file.and_then(|f| f.set_modified(now)).expect("set mtime");
    };
    stamp(&beta);
    git_cmd(root, &["add", "--refresh", "."]);
    std::fs::write(&beta, "fn beta() -> u32 { 11 }\n").expect("same-size edit");
    stamp(&beta);
    stamp(&root.join(".git/index"));
    let racy = std::process::Command::new(&bin)
        .args(["--json", "--exit-code"])
        .current_dir(root)
        .output()
        .expect("seam racy edit");
    assert_eq!(racy.status.code(), Some(1), "same-second edit must show");
    std::fs::write(&beta, "fn beta() -> u32 { 10 }\n").expect("restore beta");

    // Commit 2: modify alpha.rs.
    std::fs::write(
        root.join("alpha.rs"),
        "fn alpha() -> u32 {\n    let x = 42;\n    x + 1\n}\n",
    )
    .expect("write alpha v2");
    git_cmd(root, &["add", "alpha.rs"]);
    git_cmd(root, &["commit", "-q", "-m", "update alpha"]);

    // Stage a change in beta.rs (staged diff).
    std::fs::write(root.join("beta.rs"), "fn beta() -> u32 { 20 }\n").expect("write beta staged");
    git_cmd(root, &["add", "beta.rs"]);

    // Unstaged worktree edit in alpha.rs.
    std::fs::write(
        root.join("alpha.rs"),
        "fn alpha() -> u32 {\n    let x = 99;\n    let y = 7;\n    x + y\n}\n",
    )
    .expect("write alpha worktree");

    // 1. Unstaged worktree diff (`seam --json --exit-code`)
    let wt_out = std::process::Command::new(&bin)
        .args(["--json=full", "--exit-code"])
        .current_dir(root)
        .output()
        .expect("seam worktree --json=full");
    assert_eq!(wt_out.status.code(), Some(1), "expected --exit-code 1");
    let wt_val: serde_json::Value = serde_json::from_slice(&wt_out.stdout).expect("valid json");
    assert_eq!(wt_val["schema_version"], 1);
    assert_eq!(wt_val["tool"], "seam");
    assert_eq!(wt_val["kind"], "seam.diff.v1");
    assert_eq!(wt_val["data"]["totals"]["files_changed"], 1);
    assert_eq!(wt_val["data"]["files"][0]["new_path"], "alpha.rs");
    assert!(
        wt_val["data"]["files"][0]["hunks"][0]["lines"]
            .as_array()
            .is_some_and(|l| !l.is_empty()),
        "expected populated lines in --json=full"
    );
    assert_no_json_floats(&wt_val);

    // 2. Staged diff (`seam --staged --json`)
    let stg_out = std::process::Command::new(&bin)
        .args(["--staged", "--json"])
        .current_dir(root)
        .output()
        .expect("seam --staged --json");
    assert!(stg_out.status.success());
    let stg_val: serde_json::Value = serde_json::from_slice(&stg_out.stdout).expect("valid json");
    assert_eq!(stg_val["data"]["totals"]["files_changed"], 1);
    assert_eq!(stg_val["data"]["files"][0]["new_path"], "beta.rs");
    assert_no_json_floats(&stg_val);

    // 3. Commit range (`seam HEAD~1..HEAD --jsonl`)
    let rng_out = std::process::Command::new(&bin)
        .args(["HEAD~1..HEAD", "--jsonl"])
        .current_dir(root)
        .output()
        .expect("seam HEAD~1..HEAD --jsonl");
    assert!(rng_out.status.success());
    let lines: Vec<&str> = std::str::from_utf8(&rng_out.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(lines.len(), 2, "expected 1 file_diff + 1 totals jsonl line");
    let l0: serde_json::Value = serde_json::from_str(lines[0]).expect("file_diff jsonl");
    let l1: serde_json::Value = serde_json::from_str(lines[1]).expect("totals jsonl");
    assert_eq!(l0["kind"], "seam.file_diff.v1");
    assert_eq!(l1["kind"], "seam.totals.v1");
    assert_no_json_floats(&l0);
    assert_no_json_floats(&l1);
}

#[test]
fn seam_pty_piped_streaming_patch_keys_osc52_pick_hunk_and_termios_restore() {
    let bin = seam_bin_path();
    let dir = TempDir::new().expect("tempdir");
    let picked_file = dir.path().join("picked_hunk.patch");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    // Stream a 2-file unified diff in 2 chunks separated by a short delay while
    // /dev/tty drives interactive s/b/n/p/y/Y/q and stdout captures --pick-hunk!
    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"pre=$(stty -g); (
printf 'diff --git a/one.rs b/one.rs\n--- a/one.rs\n+++ b/one.rs\n@@ -1,3 +1,3 @@ fn one()\n fn one() {\n-    let a = 1;\n+    let a = 2;\n }\n'
sleep 0.08
printf 'diff --git a/two.rs b/two.rs\n--- a/two.rs\n+++ b/two.rs\n@@ -1,2 +1,3 @@ fn two()\n fn two() {\n+    let b = 3;\n }\n'
) | "$1" --pick-hunk > "$2"; rc=$?; post=$(stty -g); if [ "$pre" != "$post" ]; then echo "TERMIOS_MISMATCH"; exit 99; fi; echo "TERMIOS_OK"; exit $rc"#,
        "sh",
        bin.to_str().expect("utf8 bin"),
        picked_file.to_str().expect("utf8 picked_file"),
    ]);
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone master reader");
    let mut writer = pair.master.take_writer().expect("take master writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn seam in pty");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    let wait_for = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    // Wait for initial streamed frame AND second streamed file to arrive.
    wait_for(b"SEAM", &mut pty_bytes);
    wait_for(b"two.rs", &mut pty_bytes);

    // Exercise split/unified toggle (`s`), sidebar toggle (`gb`), hunk nav (`n`/`N`), OSC 52 yank (`yh`),
    // resize (`SIGWINCH`), and clean pick-hunk exit (`Enter`).
    writer.write_all(b"sgbnN").expect("write s gb n N");
    writer.flush().expect("flush");
    std::thread::sleep(Duration::from_millis(60));
    writer.write_all(b"yh").expect("write yh for OSC 52");
    writer.flush().expect("flush y");
    wait_for(b"\x1b]52;c;", &mut pty_bytes);

    pair.master
        .resize(PtySize {
            rows: 24,
            cols: 76,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("resize to narrow <80c auto-unified");
    std::thread::sleep(Duration::from_millis(60));

    writer
        .write_all(b"\r")
        .expect("write Enter to pick hunk & quit");
    writer.flush().expect("flush Enter");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).unwrap_or_else(|err| {
        let _ = child.kill();
        panic!("{err}");
    });
    drop(rx);
    let _ = reader_thread.join();

    let out_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "seam PTY failed ({status:?})");
    assert!(out_str.contains("\x1b[?1049h"), "missing alt-screen enter");
    assert!(out_str.contains("\x1b[?2026h"), "missing DECSET 2026 start");
    assert!(out_str.contains("\x1b[?1049l"), "missing alt-screen leave");
    assert!(out_str.contains("\x1b[?25h"), "missing cursor restore");
    assert!(
        out_str.contains("TERMIOS_OK"),
        "termios was not restored cleanly"
    );

    let picked = std::fs::read_to_string(&picked_file).expect("read picked hunk");
    assert!(
        !picked.contains('\x1b'),
        "ANSI leaked into picked hunk stdout: {picked:?}"
    );
    assert!(
        picked.contains("@@ -1,3 +1,3 @@") && picked.contains("+    let a = 2;"),
        "unexpected picked hunk content: {picked:?}"
    );
}

#[test]
fn seam_pty_mouse_drag_copy_and_visual_line_yank() {
    let bin = seam_bin_path();
    let dir = TempDir::new().expect("tempdir");
    let sample = dir.path().join("sample.txt");
    std::fs::write(
        &sample,
        "alpha line one\nbeta line two\ngamma line three\ndelta line four\nepsilon line five\n",
    )
    .expect("write sample");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 10,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new(&bin);
    cmd.arg(&sample);
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone master reader");
    let mut writer = pair.master.take_writer().expect("take master writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn seam in pty");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    let wait_for = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    // The cursor cell splits the first glyph off in the byte stream.
    wait_for(b"lpha line one", &mut pty_bytes);

    // 1. Mouse drag across row 3..4 (1-indexed: screen rows 2..3), starting in the code column (col 7 = 1-indexed 8)
    //    should copy on release via OSC 52!
    let expected_drag = collet_tui::osc52_sequence("alpha line one\nbeta line");
    writer
        .write_all(b"\x1b[<0;7;3M\x1b[<32;15;4M\x1b[<0;15;4m")
        .expect("write mouse drag");
    writer.flush().expect("flush mouse drag");
    wait_for(expected_drag.as_bytes(), &mut pty_bytes);

    // 2. Keyboard visual line selection (`V` -> `j` -> `y`) copies full lines via OSC 52!
    let expected_visual = collet_tui::osc52_sequence("alpha line one\nbeta line two");
    writer.write_all(b"Vjy").expect("write V j y");
    writer.flush().expect("flush V j y");
    wait_for(expected_visual.as_bytes(), &mut pty_bytes);

    // 3. Operator-pending text object, then click-to-place + count + motion (RFC-0014).
    let expected_word = collet_tui::osc52_sequence("line");
    writer.write_all(b"ggwyiw").expect("write gg w y i w");
    writer.flush().expect("flush text object yank");
    wait_for(expected_word.as_bytes(), &mut pty_bytes);
    let expected_click = collet_tui::osc52_sequence("line three");
    writer
        .write_all(b"\x1b[<0;13;5M\x1b[<0;13;5my2w")
        .expect("click `line` on row 3, then y2w");
    writer.flush().expect("flush click");
    wait_for(expected_click.as_bytes(), &mut pty_bytes);

    writer.write_all(b"q").expect("write q");
    writer.flush().expect("flush q");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).unwrap_or_else(|err| {
        let _ = child.kill();
        panic!("{err}");
    });
    drop(rx);
    let _ = reader_thread.join();

    let out_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "seam PTY failed ({status:?})");
    assert!(
        out_str.contains("\x1b[?1002h"),
        "missing SGR mouse button-drag enter"
    );
    assert!(
        out_str.contains("\x1b[?1002l"),
        "missing SGR mouse button-drag leave"
    );
}

fn stride_bin_path() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let mut exe = std::env::current_exe().expect("current_exe");
        exe.pop();
        if exe.file_name().is_some_and(|n| n == "deps") {
            exe.pop();
        }
        let bin = exe.join("stride");
        if !bin.exists() {
            let status = std::process::Command::new(env!("CARGO"))
                .args(["build", "--locked", "-p", "stride", "--bin", "stride"])
                .status()
                .expect("invoke cargo build -p stride");
            assert!(status.success(), "cargo build -p stride failed");
        }
        bin
    })
    .clone()
}

fn libstride_so_path() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let mut exe = std::env::current_exe().expect("current_exe");
        exe.pop();
        if exe.file_name().is_some_and(|n| n == "deps") {
            exe.pop();
        }
        let so = exe.join("libstride_builtin.so");
        if !so.exists() {
            let status = std::process::Command::new(env!("CARGO"))
                .args(["build", "--locked", "-p", "stride-builtin"])
                .status()
                .expect("invoke cargo build -p stride-builtin");
            assert!(status.success(), "cargo build -p stride-builtin failed");
        }
        so
    })
    .clone()
}

fn assert_readline_escapes_framed(s: &str) {
    let bytes = s.as_bytes();
    let mut in_rl = false;
    for &b in bytes {
        match b {
            0x01 => {
                assert!(!in_rl, "nested \\x01 in prompt: {s:?}");
                in_rl = true;
            }
            0x02 => {
                assert!(in_rl, "unmatched \\x02 in prompt: {s:?}");
                in_rl = false;
            }
            0x1b => {
                assert!(in_rl, "unframed ESC outside \\x01..\\x02 in prompt: {s:?}");
            }
            _ => {}
        }
    }
    assert!(!in_rl, "unclosed \\x01 in prompt: {s:?}");
}

#[test]
fn stride_prompt_json_framing_and_narrow_utf8_budgets() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let cjk_dir = td
        .path()
        .join("日本語_プロジェクト")
        .join("deep_worktree_dir");
    std::fs::create_dir_all(&cjk_dir).expect("mkdir cjk");

    for cols in ["24", "48", "80", "120"] {
        let out = std::process::Command::new(&bin)
            .args([
                "prompt",
                "--cwd",
                cjk_dir.to_str().expect("utf8"),
                "--cols",
                cols,
                "--status",
                "127",
                "--duration-ms",
                "3500",
            ])
            .env("HOME", td.path())
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env_remove("NO_COLOR")
            .output()
            .expect("run stride prompt");
        assert!(out.status.success());
        let prompt = String::from_utf8(out.stdout).expect("utf8");
        assert_readline_escapes_framed(&prompt);
        assert!(
            prompt.contains("127"),
            "exit status 127 lost at cols={cols}: {prompt:?}"
        );
    }

    let nocolor = std::process::Command::new(&bin)
        .args([
            "prompt",
            "--cwd",
            cjk_dir.to_str().expect("utf8"),
            "--cols",
            "60",
        ])
        .env("HOME", td.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run stride prompt NO_COLOR");
    assert!(nocolor.status.success());
    let nc_txt = String::from_utf8(nocolor.stdout).expect("utf8");
    assert_readline_escapes_framed(&nc_txt);
    assert!(
        !nc_txt.contains("\x1b[3") && !nc_txt.contains("\x1b[4") && !nc_txt.contains("\x1b[9"),
        "NO_COLOR emitted color SGR codes: {nc_txt:?}"
    );

    let json_out = std::process::Command::new(&bin)
        .args(["prompt", "--json", "--cwd", cjk_dir.to_str().expect("utf8")])
        .env("HOME", td.path())
        .output()
        .expect("run stride prompt --json");
    assert!(json_out.status.success());
    let val: serde_json::Value = serde_json::from_slice(&json_out.stdout).expect("parse json");
    assert_eq!(val["kind"], "stride.prompt.v1");
    assert_eq!(val["tool"], "stride");
    assert_no_json_floats(&val);
}

#[test]
fn stride_secret_redaction_disk_audit_and_0600_perms() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    let cases = [
        "GITHUB_TOKEN=ghp_1234567890abcdef1234567890abcdef1234 cargo publish",
        "OPENAI_API_KEY=sk-proj-supersecretvalue1234567890abcdef echo hi",
        "curl -H 'Authorization: Bearer supersecret_jwt_payload_999' https://example.com",
        " echo ignorespace_secret_never_persisted",
        "cargo test --workspace --locked",
    ];
    for cmd_text in cases {
        let st = std::process::Command::new(&bin)
            .args([
                "record",
                "--status",
                "0",
                "--duration-ms",
                "50",
                "--session",
                "77",
                "--cmd",
                cmd_text,
            ])
            .env("HOME", td.path())
            .env("STRIDE_DB", &db)
            .env("STRIDE_INDEX", &idx)
            .status()
            .expect("run stride record");
        assert!(st.success());
    }

    // Verify 0600 file permissions on DB and binary index.
    let db_st =
        rustix::fs::statat(rustix::fs::CWD, &db, rustix::fs::AtFlags::empty()).expect("stat db");
    assert_eq!(db_st.st_mode & 0o777, 0o600, "DB must be 0600");
    let idx_st =
        rustix::fs::statat(rustix::fs::CWD, &idx, rustix::fs::AtFlags::empty()).expect("stat idx");
    assert_eq!(idx_st.st_mode & 0o777, 0o600, "index must be 0600");

    // Raw-byte disk audit: zero plaintext secrets in sqlite, -wal, or stride-index.bin!
    let forbidden: &[&[u8]] = &[
        b"ghp_1234567890abcdef",
        b"sk-proj-supersecretvalue",
        b"supersecret_jwt_payload_999",
        b"ignorespace_secret_never_persisted",
    ];
    for path in [
        db.clone(),
        std::path::PathBuf::from(format!("{}-wal", db.display())),
        idx.clone(),
    ] {
        if let Ok(raw) = std::fs::read(&path) {
            for secret in forbidden {
                assert!(
                    !raw.windows(secret.len()).any(|w| w == *secret),
                    "secret {:?} leaked into raw disk bytes of {}",
                    String::from_utf8_lossy(secret),
                    path.display()
                );
            }
        }
    }

    // Verify deterministic integer-only --json and --jsonl outputs.
    let j1 = std::process::Command::new(&bin)
        .args(["history", "--json"])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .output()
        .expect("history --json");
    assert!(j1.status.success());
    let val: serde_json::Value = serde_json::from_slice(&j1.stdout).expect("parse history json");
    assert_eq!(val["kind"], "stride.history.v1");
    assert_no_json_floats(&val);
    let items = val["data"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 4, "ignorespace dropped, 4 commands persisted");

    let jsonl = std::process::Command::new(&bin)
        .args(["history", "--jsonl"])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .output()
        .expect("history --jsonl");
    assert!(jsonl.status.success());
    let lines: Vec<&str> = std::str::from_utf8(&jsonl.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(lines.len(), 4);
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("jsonl line");
        assert_eq!(v["kind"], "stride.history_item.v1");
        assert_no_json_floats(&v);
    }

    // Verify stride-index.bin excludes redacted entries and suggests clean command.
    let snap = std::fs::read(&idx).expect("read idx");
    let view = collet_index::IndexSnapshotView::parse(&snap).expect("parse idx");
    let ctx = collet_index::LocalityCtx::default();
    assert_eq!(view.suggest("GITHUB_TOKEN", &ctx), None);
    assert_eq!(
        view.suggest("cargo", &ctx),
        Some(" test --workspace --locked")
    );
}

#[test]
fn stride_jump_and_complete_cli_conformance() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let keep_dir = td.path().join("alpha/collet_ws");
    let stale_dir = td.path().join("beta/deleted_ws");
    std::fs::create_dir_all(&keep_dir).expect("mkdir keep");
    std::fs::create_dir_all(&stale_dir).expect("mkdir stale");

    for d in [&keep_dir, &stale_dir] {
        let st = std::process::Command::new(&bin)
            .args(["jump", "add", d.to_str().expect("utf8")])
            .env("HOME", td.path())
            .env("STRIDE_DB", &db)
            .status()
            .expect("jump add");
        assert!(st.success());
    }
    std::fs::remove_dir_all(&stale_dir).expect("rm stale");

    let q = std::process::Command::new(&bin)
        .args(["jump", "query", "collet_ws", "--json"])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .output()
        .expect("jump query");
    assert!(q.status.success());
    let val: serde_json::Value = serde_json::from_slice(&q.stdout).expect("jump json");
    assert_eq!(val["kind"], "stride.jump.v1");
    assert_no_json_floats(&val);
    assert_eq!(
        val["data"]["items"][0]["dir_path"].as_str(),
        Some(keep_dir.to_str().expect("utf8"))
    );

    let comp = std::process::Command::new(&bin)
        .args(["complete", "--line", "cargo ch"])
        .env("HOME", td.path())
        .output()
        .expect("stride complete");
    assert!(comp.status.success());
    let comp_txt = String::from_utf8(comp.stdout).expect("utf8");
    assert_eq!(comp_txt.lines().next(), Some("check"));
}

#[test]
fn stride_pick_inline_drawer_pty_preserves_scrollback_and_clean_stdout() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let out_file = td.path().join("pick_out.json");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"echo "SCROLLBACK_MARKER_ABOVE_PICK"; pre=$(stty -g); printf 'alpha-one\nbeta-two\ngamma-three\n' | "$1" pick --multi --json > "$2"; rc=$?; post=$(stty -g); if [ "$pre" != "$post" ]; then echo "TERMIOS_MISMATCH"; exit 99; fi; echo "TERMIOS_OK"; exit $rc"#,
        "sh",
        bin.to_str().expect("utf8 bin"),
        out_file.to_str().expect("utf8 out"),
    ]);
    cmd.env("HOME", td.path());
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn pick");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    while !pty_bytes.windows(b"pick*".len()).any(|w| w == b"pick*") {
        let left = deadline
            .checked_duration_since(Instant::now())
            .expect("deadline");
        let chunk = rx.recv_timeout(left).expect("recv pick frame");
        pty_bytes.extend_from_slice(&chunk);
    }

    // Mark first item (Tab advances cursor), move down, mark third item, confirm with Enter.
    writer.write_all(b"\t\x1b[B\t\r").expect("send keys");
    writer.flush().expect("flush");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();

    let pty_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "stride pick PTY failed: {pty_str:?}");
    assert!(pty_str.contains("SCROLLBACK_MARKER_ABOVE_PICK"));
    assert!(
        !pty_str.contains("\x1b[?1049h"),
        "pick must NOT use AltScreen"
    );
    assert!(pty_str.contains("\x1b[?2026h"), "missing DECSET 2026");
    assert!(pty_str.contains("TERMIOS_OK"), "termios not restored");

    let out_raw = std::fs::read_to_string(&out_file).expect("read pick json");
    assert!(!out_raw.contains('\x1b'), "ANSI leaked to pick stdout");
    let val: serde_json::Value = serde_json::from_str(&out_raw).expect("parse pick json");
    assert_eq!(val["kind"], "stride.pick.v1");
    assert_eq!(val["data"]["multi"], true);
    assert_eq!(val["data"]["cancelled"], false);
    assert_no_json_floats(&val);
    let sel = val["data"]["selected"].as_array().expect("selected");
    assert_eq!(sel.len(), 2);
    assert_eq!(sel[0]["line"], "alpha-one");
    assert_eq!(sel[1]["line"], "gamma-three");
}

#[test]
fn stride_ctrl_r_inline_drawer_pty_preserves_scrollback() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");
    let out_file = td.path().join("hist_selected.txt");

    for (cmd_text, exit_code) in [
        ("git status --short", "0"),
        ("cargo test --workspace --locked", "0"),
        ("cargo build --broken", "1"),
    ] {
        let st = std::process::Command::new(&bin)
            .args([
                "record",
                "--status",
                exit_code,
                "--duration-ms",
                "40",
                "--session",
                "99",
                "--cmd",
                cmd_text,
            ])
            .env("HOME", td.path())
            .env("STRIDE_DB", &db)
            .env("STRIDE_INDEX", &idx)
            .status()
            .expect("seed history");
        assert!(st.success());
    }

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"echo "SCROLLBACK_ABOVE_CTRL_R"; pre=$(stty -g); "$1" search --inline > "$2"; rc=$?; post=$(stty -g); if [ "$pre" != "$post" ]; then echo "TERMIOS_MISMATCH"; exit 99; fi; echo "TERMIOS_OK"; exit $rc"#,
        "sh",
        bin.to_str().expect("utf8 bin"),
        out_file.to_str().expect("utf8 out"),
    ]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn search");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    while !pty_bytes.windows(b"history".len()).any(|w| w == b"history") {
        let left = deadline
            .checked_duration_since(Instant::now())
            .expect("deadline");
        let chunk = rx.recv_timeout(left).expect("recv hist frame");
        pty_bytes.extend_from_slice(&chunk);
    }

    // Toggle Ctrl-O (exit-0 only), filter "cargo", press Enter.
    writer.write_all(b"\x0fcargo\r").expect("send filter");
    writer.flush().expect("flush");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();

    let pty_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "search PTY failed: {pty_str:?}");
    assert!(pty_str.contains("SCROLLBACK_ABOVE_CTRL_R"));
    assert!(
        !pty_str.contains("\x1b[?1049h"),
        "Ctrl-R must NOT use AltScreen"
    );
    assert!(pty_str.contains("TERMIOS_OK"));

    let selected = std::fs::read_to_string(&out_file).expect("read selected");
    assert_eq!(selected.trim(), "cargo test --workspace --locked");
}

#[test]
fn stride_bash_stage_a_and_stage_b_interactive_pty() {
    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("TERM", "xterm-256color");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut pty_bytes = Vec::new();
    let wait_marker = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    // 1. Load Stage B integration via `stride init bash --with-z`.
    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash --with-z)\"\r")
        .expect("init bash");
    writer.write_all(b"stride status\r").expect("stride status");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", &mut pty_bytes);

    // 2. Resize PTY across 80 -> 48 -> 24 -> 120 cols (Readline framing check).
    for cols in [48u16, 24u16, 120u16] {
        pair.master
            .resize(PtySize {
                rows: 24,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("resize");
        std::thread::sleep(Duration::from_millis(25));
    }

    // 3. Test zero-PS2 multiline editing via libstride.so: incomplete `for` stays in buffer!
    writer
        .write_all(b"for n in 1 2; do\recho \"ML_$n\"\rdone\r")
        .expect("multiline loop");
    writer.flush().expect("flush multiline");
    wait_marker(b"ML_2", &mut pty_bytes);

    // 4. Clean detach + Stage A verification + exit.
    writer
        .write_all(b"stride detach && echo STAGE_DETACHED && exit 0\r")
        .expect("detach and exit");
    writer.flush().expect("flush exit");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).expect("wait bash exit");
    drop(rx);
    let _ = reader_thread.join();

    let pty_str = String::from_utf8_lossy(&pty_bytes);
    assert!(status.success(), "bash PTY exited non-zero: {pty_str:?}");
    assert!(pty_str.contains("ML_1") && pty_str.contains("ML_2"));
    assert!(pty_str.contains("STAGE_DETACHED"));

    // 5. Verify Stage A fallback when STRIDE_DISABLE_BUILTIN=1.
    let stage_a = std::process::Command::new("/bin/bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            r#"eval "$("$1" init bash --with-z)"; echo "STAGE=$__stride_stage""#,
            "bash",
            bin.to_str().expect("utf8 bin"),
        ])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .env("STRIDE_DISABLE_BUILTIN", "1")
        .output()
        .expect("run stage A");
    assert!(stage_a.status.success());
    let sa_txt = String::from_utf8(stage_a.stdout).expect("utf8");
    assert!(
        sa_txt.contains("STAGE=A"),
        "unexpected Stage A output: {sa_txt:?}"
    );
}

#[test]
fn seam_universal_presenter_hex_inline_json_fifo_multi_hunk_and_locate() {
    let seam = seam_bin_path();
    let gauge = gauge_bin_path();
    let td = TempDir::new().expect("tempdir");

    // 1. seam --hex --inline on binary file (zero /dev/tty open!)
    let bin_path = td.path().join("sample.bin");
    std::fs::write(
        &bin_path,
        b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00hello",
    )
    .expect("write bin");
    let hex_out = std::process::Command::new(&seam)
        .args(["--hex", "--inline", "--no-color"])
        .arg(&bin_path)
        .output()
        .expect("run seam --hex --inline");
    assert!(hex_out.status.success());
    let hex_txt = String::from_utf8(hex_out.stdout).expect("utf8");
    assert!(hex_txt.contains("00000000 │ 7f 45 4c 46"));
    assert!(hex_txt.contains("│ .ELF"));
    assert!(hex_txt.contains("hello"));

    // 2. Auto-hex on binary file without --hex flag (--paging=never)
    let auto_hex = std::process::Command::new(&seam)
        .args(["--paging=never", "--no-color"])
        .arg(&bin_path)
        .output()
        .expect("run auto hex");
    assert!(auto_hex.status.success());
    assert!(
        String::from_utf8(auto_hex.stdout)
            .expect("utf8")
            .contains("7f 45 4c 46")
    );

    // 3. gauge --jsonl -n 1 | seam --inline (auto-detected JsonStream table!)
    let pipe_out = std::process::Command::new("/bin/bash")
        .args([
            "-c",
            r#""$1" --jsonl -i 10 -n 1 | "$2" --inline --no-color"#,
            "bash",
            gauge.to_str().expect("gauge"),
            seam.to_str().expect("seam"),
        ])
        .output()
        .expect("run gauge --jsonl | seam --inline");
    assert!(pipe_out.status.success());
    let pipe_txt = String::from_utf8(pipe_out.stdout).expect("utf8");
    assert!(
        pipe_txt.contains("gauge.snapshot.v1"),
        "expected gauge.snapshot.v1 in inline JsonStream output: {pipe_txt:?}"
    );

    // 4. hyperfine --export-json auto-table formatting
    let hf_path = td.path().join("bench.json");
    std::fs::write(
        &hf_path,
        r#"{"results":[{"command":"seam","mean":0.004,"stddev":0.0005,"min":0.003,"max":0.005},{"command":"delta","mean":0.012,"stddev":0.001,"min":0.010,"max":0.014}]}"#,
    )
    .expect("write hyperfine json");
    let hf_out = std::process::Command::new(&seam)
        .args(["--inline", "--no-color"])
        .arg(&hf_path)
        .output()
        .expect("run seam --inline bench.json");
    assert!(hf_out.status.success());
    let hf_txt = String::from_utf8(hf_out.stdout).expect("utf8");
    assert!(hf_txt.contains("MEAN ± σ"));
    assert!(hf_txt.contains("3.00×"));

    // 5. Bash FIFO process substitution: seam --inline <(cmd1) <(cmd2)
    let fifo_out = std::process::Command::new("/bin/bash")
        .args([
            "-c",
            r#""$1" --inline --no-color <(printf 'alpha\nbeta\n') <(printf 'alpha\ngamma\n')"#,
            "bash",
            seam.to_str().expect("seam"),
        ])
        .output()
        .expect("run seam FIFO diff");
    assert!(fifo_out.status.success());
    let fifo_txt = String::from_utf8(fifo_out.stdout).expect("utf8");
    assert!(fifo_txt.contains("-beta"), "missing -beta in {fifo_txt:?}");
    assert!(
        fifo_txt.contains("+gamma"),
        "missing +gamma in {fifo_txt:?}"
    );

    // 6. --locate emits path:line:col on Enter in a real PTY
    let src_file = td.path().join("hello.rs");
    let mut big_src = String::new();
    for i in 1..=30 {
        big_src.push_str(&format!("fn f_{i}() {{}}\n"));
    }
    std::fs::write(&src_file, &big_src).expect("write hello.rs");
    let loc_out_file = td.path().join("locate.out");
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 20,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");
    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#""$1" --locate "$2" > "$3""#,
        "sh",
        seam.to_str().expect("seam"),
        src_file.to_str().expect("src"),
        loc_out_file.to_str().expect("out"),
    ]);
    cmd.env("TERM", "xterm-256color");
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn seam --locate");
    drop(pair.slave);
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let t = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pty_bytes = Vec::new();
    while !pty_bytes.windows(4).any(|w| w == b"SEAM") {
        let chunk = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("wait seam --locate render");
        pty_bytes.extend_from_slice(&chunk);
    }
    writer
        .write_all(b"j\r")
        .expect("scroll down 1 line and Enter");
    writer.flush().expect("flush");
    let st = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).expect("wait locate");
    drop(rx);
    let _ = t.join();
    assert!(st.success());
    let loc_txt = std::fs::read_to_string(&loc_out_file).expect("read locate out");
    assert!(
        loc_txt.trim().ends_with("hello.rs:2:1"),
        "expected hello.rs:2:1, got {loc_txt:?}"
    );
}

#[test]
fn stride_libstride_issue_31_no_dangling_gaugeog_pty() {
    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    // Seed stride-index.bin with "git log" so typing "g" paints faint "it log" (7 cols total),
    // while typing "gauge" (5 cols) has NO ghost suggestion — the exact Issue #31 'gaugeog' trigger!
    let rec = std::process::Command::new(&bin)
        .args([
            "record",
            "--status",
            "0",
            "--duration-ms",
            "15",
            "--session",
            "31",
            "--cmd",
            "git log",
        ])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .env("STRIDE_INDEX", &idx)
        .status()
        .expect("seed git log");
    assert!(rec.success());

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut pty_bytes = Vec::new();
    let mut vt = collet_tests::vt_sim::VtLineSim::new(80, 24);
    let drain_into_vt = |buf: &mut Vec<u8>, sim: &mut collet_tests::vt_sim::VtLineSim, ms: u64| {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            let rem = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(rem.min(Duration::from_millis(25))) {
                Ok(chunk) => {
                    sim.feed(&chunk);
                    buf.extend_from_slice(&chunk);
                }
                Err(_) => break,
            }
        }
    };
    let wait_marker =
        |marker: &[u8], buf: &mut Vec<u8>, sim: &mut collet_tests::vt_sim::VtLineSim| {
            while !buf.windows(marker.len()).any(|w| w == marker) {
                let left = deadline
                    .checked_duration_since(Instant::now())
                    .expect("deadline before marker");
                let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                    panic!(
                        "{e} waiting for {:?}; pty={:?}",
                        String::from_utf8_lossy(marker),
                        String::from_utf8_lossy(buf)
                    )
                });
                sim.feed(&chunk);
                buf.extend_from_slice(&chunk);
            }
        };

    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\rstride status\r")
        .expect("init bash");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", &mut pty_bytes, &mut vt);
    // Let the fresh prompt finish drawing, then reset VtLineSim cleanly on a fresh prompt line.
    drain_into_vt(&mut pty_bytes, &mut vt, 120);
    let mut prompt_vt = collet_tests::vt_sim::VtLineSim::new(80, 8);
    let mut trace_bytes = Vec::new();

    // 1. Type 'g' and wait for faint ghost text "it log" to be rendered by libstride.so.
    writer.write_all(b"g").expect("type g");
    writer.flush().expect("flush g");
    wait_marker(b"it log", &mut trace_bytes, &mut prompt_vt);
    drain_into_vt(&mut trace_bytes, &mut prompt_vt, 80);

    // 2. Type "auge" char-by-char so Readline incrementally redraws each step (exact #31 repro).
    for ch in [b"a", b"u", b"g", b"e"] {
        writer.write_all(ch).expect("type char");
        writer.flush().expect("flush char");
        drain_into_vt(&mut trace_bytes, &mut prompt_vt, 40);
    }
    drain_into_vt(&mut trace_bytes, &mut prompt_vt, 80);

    let (_, cur_row) = prompt_vt.cursor_pos();
    let row_after_gauge = prompt_vt.row_text_trimmed(cur_row);
    assert!(
        row_after_gauge.ends_with("gauge"),
        "Issue #31 regression: expected line ending with 'gauge', got {row_after_gauge:?}"
    );
    assert!(
        !row_after_gauge.contains("gaugeog") && !row_after_gauge.contains("it log"),
        "Issue #31 regression: dangling ghost tail found in {row_after_gauge:?}"
    );

    // 3. Backspace all 5 chars and verify zero stale glyphs remain on the prompt line.
    for _ in 0..5 {
        writer.write_all(b"\x7f").expect("backspace");
        writer.flush().expect("flush bs");
        drain_into_vt(&mut trace_bytes, &mut prompt_vt, 30);
    }
    drain_into_vt(&mut trace_bytes, &mut prompt_vt, 80);
    let (_, bs_row) = prompt_vt.cursor_pos();
    let row_after_bs = prompt_vt.row_text_trimmed(bs_row);
    assert!(
        !row_after_bs.contains("gauge")
            && !row_after_bs.contains("og")
            && !row_after_bs.contains("it log"),
        "Issue #31 regression: stale tail remained after backspace: {row_after_bs:?}"
    );

    // 4. Execute a clean command and exit cleanly.
    writer
        .write_all(b"echo ISSUE_31_CLEAN && exit 0\r")
        .expect("echo and exit");
    writer.flush().expect("flush exit");
    let status = wait_for_exit(&mut *child, &rx, &mut trace_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();

    let trace_str = String::from_utf8_lossy(&trace_bytes);
    assert!(status.success(), "bash exited non-zero: {trace_str:?}");
    assert!(trace_str.contains("ISSUE_31_CLEAN"));
}

#[test]
fn stride_init_bash_stamp_zero_fork_clock_and_hairline_style() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    // 1. Inspect generated script for zero-fork Bash clock & env hooks.
    let init_out = std::process::Command::new(&bin)
        .args(["init", "bash"])
        .output()
        .expect("stride init bash");
    assert!(init_out.status.success());
    let script = String::from_utf8(init_out.stdout).expect("utf8");
    assert!(script.contains("STRIDE_STAMP"));
    assert!(script.contains("printf -v __stride_clock '%(%H:%M)T' -1"));
    assert!(script.contains("STRIDE_STYLE"));

    // 2. Run __stride_prompt_hook in real Bash with STRIDE_STAMP=TAREK & STRIDE_CLOCK=1 (R1).
    let r1 = std::process::Command::new("/bin/bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            r#"eval "$("$1" init bash)"; COLUMNS=114 __stride_prompt_hook; printf '%s' "$PS1""#,
            "bash",
            bin.to_str().expect("utf8 bin"),
        ])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .env("STRIDE_INDEX", &idx)
        .env("STRIDE_DISABLE_BUILTIN", "1")
        .env("STRIDE_STAMP", "TAREK")
        .env("STRIDE_CLOCK", "1")
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env_remove("NO_COLOR")
        .output()
        .expect("run bash r1 hook");
    assert!(r1.status.success());
    let r1_ps1 = String::from_utf8(r1.stdout).expect("utf8");
    assert_readline_escapes_framed(&r1_ps1);
    let r1_vis = collet_term::strip_readline_ignored(&r1_ps1).expect("valid framing");
    assert!(r1_vis.contains(" TAREK "), "missing kiln stamp: {r1_vis:?}");
    assert!(r1_vis.contains(':'), "missing HH:MM clock: {r1_vis:?}");

    // 3. Run __stride_prompt_hook in real Bash with STRIDE_STYLE=hairline (R2).
    let r2 = std::process::Command::new("/bin/bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            r#"eval "$("$1" init bash)"; COLUMNS=114 __stride_prompt_hook; printf '%s' "$PS1""#,
            "bash",
            bin.to_str().expect("utf8 bin"),
        ])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .env("STRIDE_INDEX", &idx)
        .env("STRIDE_DISABLE_BUILTIN", "1")
        .env("STRIDE_STAMP", "TAREK")
        .env("STRIDE_CLOCK", "1")
        .env("STRIDE_STYLE", "hairline")
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env_remove("NO_COLOR")
        .output()
        .expect("run bash r2 hook");
    assert!(r2.status.success());
    let r2_ps1 = String::from_utf8(r2.stdout).expect("utf8");
    assert_readline_escapes_framed(&r2_ps1);
    let r2_vis = collet_term::strip_readline_ignored(&r2_ps1).expect("valid framing");
    assert!(r2_vis.contains("────"), "missing hairline rule: {r2_vis:?}");
    assert!(
        !r2_vis.contains(" TAREK "),
        "hairline mode must be unstamped: {r2_vis:?}"
    );
}

#[test]
fn stride_libstride_stage_c_vi_modal_and_2d_multiline_pty() {
    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 96,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("STRIDE_KEYMAP", "vi");
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut pty_bytes = Vec::new();
    let wait_marker = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\rstride status\r")
        .expect("init bash");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", &mut pty_bytes);
    std::thread::sleep(Duration::from_millis(80));
    while let Ok(chunk) = rx.try_recv() {
        pty_bytes.extend_from_slice(&chunk);
    }

    // 1. Live modal Vi: type "echo hello world" -> Esc (NOR + DECSCUSR 2) -> b -> dw -> i (DECSCUSR 6) -> "vi_ok\r"
    let mut vi_bytes = Vec::new();
    writer.write_all(b"echo hello world").expect("type cmd");
    writer.flush().expect("flush cmd");
    std::thread::sleep(Duration::from_millis(50));
    writer.write_all(b"\x1b").expect("Esc to Normal");
    writer.flush().expect("flush Esc");
    wait_marker(b" NOR ", &mut vi_bytes);
    assert!(
        vi_bytes
            .windows(b"\x1b[2 q".len())
            .any(|w| w == b"\x1b[2 q"),
        "expected DECSCUSR 2 block cursor on Normal mode"
    );

    writer.write_all(b"bdwa").expect("b dw a");
    writer.flush().expect("flush b dw a");
    wait_marker(b"\x1b[6 q", &mut vi_bytes);

    writer.write_all(b"vi_ok\r").expect("type vi_ok and Enter");
    writer.flush().expect("flush submit");
    // The echoed command line also contains "hello vi_ok", so wait for the shell's own marks:
    // command finished (`133;D;0`), then a new prompt in raw mode (`133;A`). Typing earlier lands
    // in the cooked-mode gap between commands, where Enter reaches plain Readline instead.
    let mut run_bytes = Vec::new();
    let done: &[u8] = b"\x1b]133;D;0";
    wait_marker(done, &mut run_bytes);
    let end = run_bytes
        .windows(done.len())
        .position(|w| w == done)
        .expect("done mark");
    let mut prompt_bytes = run_bytes.split_off(end);
    wait_marker(b"\x1b]133;A", &mut prompt_bytes);
    vi_bytes.extend_from_slice(&run_bytes);
    assert!(
        String::from_utf8_lossy(&vi_bytes).contains("hello vi_ok\r\n"),
        "edited command must run"
    );

    // 2. 2D multiline Vi editing with ┃ active / ┆ inactive gutters & k/j navigation (zero PS2 > lock-in!)
    let mut ml_bytes = Vec::new();
    writer
        .write_all(b"for n in 1 2; do\recho ML_VI_$n")
        .expect("type 2-line loop");
    writer.flush().expect("flush 2-line");
    wait_marker("┃".as_bytes(), &mut ml_bytes);
    std::thread::sleep(Duration::from_millis(50));
    // Esc -> k (up to row 0) -> j (down to row 1) -> o (open row 2 in Insert) -> "done\r"
    writer.write_all(b"\x1b").expect("Esc in multiline");
    writer.flush().expect("flush Esc ml");
    wait_marker(b"row 2/2", &mut ml_bytes);
    writer.write_all(b"k").expect("k to row 0");
    writer.flush().expect("flush k");
    wait_marker("┆".as_bytes(), &mut ml_bytes);
    writer.write_all(b"jodone\r").expect("j o done Enter");
    writer.flush().expect("flush done");
    wait_marker(b"ML_VI_2", &mut ml_bytes);

    writer.write_all(b"exit 0\r").expect("exit");
    writer.flush().expect("flush exit");
    let status = wait_for_exit(&mut *child, &rx, &mut ml_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();

    let ml_str = String::from_utf8_lossy(&ml_bytes);
    assert!(status.success(), "bash PTY exited non-zero: {ml_str:?}");
    assert!(ml_str.contains("ML_VI_1") && ml_str.contains("ML_VI_2"));
}

#[test]
fn stride_libstride_stage_c_tab_popup_accept_and_dismiss_pty() {
    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 96,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("STRIDE_KEYMAP", "vi");
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut init_bytes = Vec::new();
    let wait_marker = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\rstride status\r")
        .expect("init bash");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", &mut init_bytes);
    std::thread::sleep(Duration::from_millis(80));
    while let Ok(chunk) = rx.try_recv() {
        init_bytes.extend_from_slice(&chunk);
    }

    // 1. Open Tab popup on `cargo --` -> verify rounded card -> cycle Tab -> Enter accept -> CSI J erase
    let mut tab_bytes = Vec::new();
    writer.write_all(b"cargo --\t").expect("cargo -- Tab");
    writer.flush().expect("flush cargo Tab");
    wait_marker("╭─ ".as_bytes(), &mut tab_bytes);
    wait_marker(b"completions", &mut tab_bytes);
    assert!(
        !tab_bytes
            .windows(b"\x1b[?1049h".len())
            .any(|w| w == b"\x1b[?1049h"),
        "Tab popup must NEVER enter alt-screen"
    );

    // Cycle to 2nd candidate with Tab, accept with Enter (must emit CSI J to erase popup!)
    writer.write_all(b"\t").expect("Tab cycle");
    writer.flush().expect("flush Tab cycle");
    wait_marker(b" 2 / ", &mut tab_bytes);

    let mut accept_bytes = Vec::new();
    writer.write_all(b"\r").expect("Enter accept");
    writer.flush().expect("flush Enter accept");
    wait_marker(b"\x1b[J", &mut accept_bytes);

    // Clear line with Ctrl-U, then test Tab open -> Esc clean dismiss (stays in Insert mode!)
    writer.write_all(b"\x15").expect("Ctrl-U");
    writer.flush().expect("flush Ctrl-U");
    std::thread::sleep(Duration::from_millis(40));
    while let Ok(chunk) = rx.try_recv() {
        accept_bytes.extend_from_slice(&chunk);
    }

    let mut esc_bytes = Vec::new();
    writer.write_all(b"cargo \t").expect("cargo Tab");
    writer.flush().expect("flush cargo Tab");
    wait_marker(b"completions", &mut esc_bytes);

    let mut dismiss_bytes = Vec::new();
    writer.write_all(b"\x1b").expect("Esc dismiss");
    writer.flush().expect("flush Esc dismiss");
    wait_marker(b"\x1b[J", &mut dismiss_bytes);
    assert!(
        !dismiss_bytes.windows(b" NOR ".len()).any(|w| w == b" NOR "),
        "Esc dismissing Tab popup must keep Insert mode, not enter Vi Normal"
    );

    // Clear line and verify normal command execution + clean exit
    writer
        .write_all(b"\x15echo TAB_STAGE_C_OK && exit 0\r")
        .expect("echo and exit");
    writer.flush().expect("flush exit");
    let status = wait_for_exit(&mut *child, &rx, &mut dismiss_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();

    let out_str = String::from_utf8_lossy(&dismiss_bytes);
    assert!(status.success(), "bash PTY exited non-zero: {out_str:?}");
    assert!(out_str.contains("TAB_STAGE_C_OK"));
}

/// A never-run executable on `$PATH` must be proposed as ghost text on the very first
/// prompt, and completed by `Tab`, with no history for it (ADR-0004).
#[test]
fn stride_libstride_ghost_and_tab_propose_never_run_path_executable_pty() {
    use std::os::unix::fs::PermissionsExt;

    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    // Two brand-new commands that no history has ever recorded: a plain executable, and a
    // symlink into a store directory (the way Gripsack links `~/.local/bin` entries).
    let tool_dir = td.path().join("bin");
    let store_dir = td.path().join("store");
    std::fs::create_dir_all(&tool_dir).expect("mkdir bin");
    std::fs::create_dir_all(&store_dir).expect("mkdir store");
    let write_tool = |path: &std::path::Path, marker: &str| {
        std::fs::write(path, format!("#!/bin/sh\necho {marker}\n")).expect("write tool");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    };
    write_tool(&tool_dir.join("zqfreshtool"), "FRESH_TOOL_RAN");
    write_tool(&store_dir.join("linked-real"), "LINKED_TOOL_RAN");
    std::os::unix::fs::symlink(store_dir.join("linked-real"), tool_dir.join("zqlinkedtool"))
        .expect("symlink tool");
    // A non-executable file on `$PATH` must never be proposed.
    std::fs::write(tool_dir.join("zqfr-notes"), "not a command\n").expect("write notes");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 96,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("PATH", &tool_dir);
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("STRIDE_KEYMAP", "vi");
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let wait_marker = |marker: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(marker.len()).any(|w| w == marker) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    // 1. First prompt after attach, empty history: typing `zqfr` paints the faint ghost tail
    //    `eshtool`. Those bytes are never typed, so only the ghost can produce them.
    let mut init_bytes = Vec::new();
    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\rstride status\r")
        .expect("init bash");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", &mut init_bytes);
    let mut ghost_bytes = Vec::new();
    writer.write_all(b"zqfr").expect("type zqfr");
    writer.flush().expect("flush zqfr");
    wait_marker(b"eshtool\x1b[0m", &mut ghost_bytes);
    assert!(
        !String::from_utf8_lossy(&ghost_bytes).contains("notes"),
        "a non-executable file on $PATH must not be proposed"
    );

    // 2. `Right` accepts the ghost and `Enter` runs the never-run command.
    let mut run_bytes = Vec::new();
    writer.write_all(b"\x1b[C\r").expect("Right + Enter");
    writer.flush().expect("flush accept");
    wait_marker(b"FRESH_TOOL_RAN", &mut run_bytes);

    // 3. A symlinked executable is proposed too, and `Tab` inserts it at once: it is the
    //    only command starting with `zql`. (`zqfreshtool` contains `z`, `q`, `l` in order,
    //    but fuzzy matches are a fallback, so no list opens and `Enter` runs the command.)
    let mut link_bytes = Vec::new();
    writer.write_all(b"zql").expect("type zql");
    writer.flush().expect("flush zql");
    wait_marker(b"inkedtool\x1b[0m", &mut link_bytes);
    writer.write_all(b"\t\r").expect("Tab + Enter");
    writer.flush().expect("flush Tab");
    wait_marker(b"LINKED_TOOL_RAN", &mut link_bytes);

    // 4. An alias and a function defined in this shell are commands too: they get ghost
    //    text and `Tab`, read from Bash's own tables at the next prompt.
    let mut shell_bytes = Vec::new();
    writer
        .write_all(b"alias zqalias='echo ALIAS_RAN'; zqfunction() { echo FUNCTION_RAN; }\r")
        .expect("define alias and function");
    writer.write_all(b"zqa").expect("type zqa");
    writer.flush().expect("flush zqa");
    wait_marker(b"lias\x1b[0m", &mut shell_bytes);
    writer.write_all(b"\x1b[C\r").expect("Right + Enter");
    writer.flush().expect("flush alias");
    wait_marker(b"ALIAS_RAN", &mut shell_bytes);
    writer.write_all(b"zqfu\t\r").expect("Tab + Enter");
    writer.flush().expect("flush function");
    wait_marker(b"FUNCTION_RAN", &mut shell_bytes);

    writer.write_all(b"exit 0\r").expect("exit");
    writer.flush().expect("flush exit");
    let status = wait_for_exit(&mut *child, &rx, &mut link_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();
    let out_str = String::from_utf8_lossy(&link_bytes);
    assert!(status.success(), "bash PTY exited non-zero: {out_str:?}");
}

/// `Ctrl-C` is a `SIGINT`, so Readline aborts the line without any key reaching libstride.
/// The completion popup and the Vi status strip must not stay on screen under the new prompt.
#[test]
fn stride_libstride_sigint_erases_popup_and_vi_status_strip_pty() {
    let bin = stride_bin_path();
    let so = libstride_so_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    // `VtLineSim` models a fixed grid that wraps eagerly, so the PTY is tall enough that
    // nothing scrolls and wide enough that no painted row reaches the last column.
    let (cols, rows) = (120_u16, 48_u16);
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_LIB", &so);
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("STRIDE_KEYMAP", "vi");
    for var in ["STRIDE_CLOCK", "STRIDE_STAMP", "STRIDE_STYLE"] {
        cmd.env_remove(var);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    // Every PTY byte of the session, replayed into a fresh screen model for each check.
    let mut session_bytes = Vec::new();
    let wait_marker = |marker: &[u8], from: usize, buf: &mut Vec<u8>| {
        while !buf
            .get(from..)
            .unwrap_or_default()
            .windows(marker.len())
            .any(|w| w == marker)
        {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline before marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(marker),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };
    // `VtLineSim` has no OSC parser, so drop `OSC ... ST` prompt marks before replaying.
    let screen = |bytes: &[u8]| -> String {
        let mut plain = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"\x1b]") {
                let end = bytes[i..]
                    .windows(2)
                    .position(|w| w == b"\x1b\\")
                    .map_or(bytes.len(), |p| i + p + 2);
                i = end;
            } else {
                plain.push(bytes[i]);
                i += 1;
            }
        }
        let mut sim = collet_tests::vt_sim::VtLineSim::new(usize::from(cols), usize::from(rows));
        sim.feed(&plain);
        (0..usize::from(rows))
            .map(|r| sim.row_text_trimmed(r))
            .collect::<Vec<_>>()
            .join("\n")
    };

    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\rstride status\r")
        .expect("init bash");
    writer.flush().expect("flush");
    wait_marker(b"stride: attached (bash 5.", 0, &mut session_bytes);
    let mark = session_bytes.len();
    wait_marker(b"\x1b]133;B", mark, &mut session_bytes);

    // Submitting a line erases below the cursor anyway, so the screen is checked on the
    // fresh prompt right after the interrupt, before anything else is typed.
    let settle = |from: usize, buf: &mut Vec<u8>| {
        wait_marker(b"\x1b]133;B", from, buf);
        while let Ok(chunk) = rx.recv_timeout(Duration::from_millis(150)) {
            buf.extend_from_slice(&chunk);
        }
    };

    // 1. Open the Tab popup, then Ctrl-C: no part of the card may stay under the new prompt.
    writer.write_all(b"cargo --\t").expect("cargo -- Tab");
    writer.flush().expect("flush Tab");
    wait_marker(b"close", mark, &mut session_bytes);
    assert!(
        screen(&session_bytes).contains("completions"),
        "popup must be open"
    );
    let mark = session_bytes.len();
    writer.write_all(b"\x03").expect("Ctrl-C");
    writer.flush().expect("flush Ctrl-C");
    settle(mark, &mut session_bytes);
    let shown = screen(&session_bytes);
    assert!(
        shown.contains("cargo --^C"),
        "line was interrupted:\n{shown}"
    );
    for stale in ["completions", "close", "\u{256f}", "\u{2502}"] {
        assert!(
            !shown.contains(stale),
            "popup remnant {stale:?} left on screen after Ctrl-C:\n{shown}"
        );
    }

    // 2. Vi Normal mode paints a status strip below the line; Ctrl-C must erase it too.
    let mark = session_bytes.len();
    writer.write_all(b"abc\x1b").expect("abc Esc");
    writer.flush().expect("flush Esc");
    wait_marker(b"NORMAL", mark, &mut session_bytes);
    assert!(
        screen(&session_bytes).contains("NORMAL"),
        "strip must be shown"
    );
    let mark = session_bytes.len();
    writer.write_all(b"\x03").expect("Ctrl-C");
    writer.flush().expect("flush Ctrl-C");
    settle(mark, &mut session_bytes);
    let shown = screen(&session_bytes);
    // `Esc` steps the block cursor back onto `c`, which is where the terminal echoes `^C`.
    assert!(shown.contains("ab^C"), "line was interrupted:\n{shown}");
    assert!(
        !shown.contains("NORMAL"),
        "Vi status strip left on screen after Ctrl-C:\n{shown}"
    );

    writer.write_all(b"exit 0\r").expect("exit");
    writer.flush().expect("flush exit");
    let status = wait_for_exit(&mut *child, &rx, &mut session_bytes, deadline).expect("wait exit");
    drop(rx);
    let _ = reader_thread.join();
    let out_str = String::from_utf8_lossy(&session_bytes);
    assert!(status.success(), "bash PTY exited non-zero: {out_str:?}");
}

#[test]
fn seam_ansi_git_show_parses_as_diff_and_respects_one_screen() {
    let seam_bin_pb = seam_bin_path();
    let seam_bin = seam_bin_pb.to_str().expect("utf8 seam bin");
    let colored_show = concat!(
        "\x1b[33mcommit a74645fafe567c4acaf918d6b6df50918126e5b3\x1b[m\n",
        "Author: Tarek Nawara <tarek@example.com>\n",
        "Date:   Thu Dec 31 05:49:19 2026 +0000\n",
        "\n",
        "    Fix ANSI diff parsing\n",
        "\n",
        "\x1b[38;2;150;143;133mdiff --git a/src/demo.rs b/src/demo.rs\x1b[m\n",
        "\x1b[38;2;150;143;133m--- a/src/demo.rs\x1b[m\n",
        "\x1b[38;2;150;143;133m+++ b/src/demo.rs\x1b[m\n",
        "\x1b[1;38;2;169;195;207m@@ -1,2 +1,2 @@\x1b[m \x1b[mfn demo()\x1b[m\n",
        "\x1b[38;2;239;149;132m-let old_val = 1;\x1b[m\n",
        "\x1b[38;2;164;211;189m+let new_val = 2;\x1b[m\n",
        " fn end() {}\x1b[m\n",
    );

    // 1. Tall terminal (120x40): -F prints styled inline diff directly without AltScreen.
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty one-screen");
    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"printf '%s' "$2" | "$1" -F"#,
        "sh",
        seam_bin,
        colored_show,
    ]);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn seam -F");
    drop(pair.slave);
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let rt = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut one_screen_bytes = Vec::new();
    let status = wait_for_exit(
        &mut *child,
        &rx,
        &mut one_screen_bytes,
        Instant::now() + Duration::from_secs(8),
    )
    .expect("seam -F one-screen exit");
    drop(rx);
    let _ = rt.join();
    let out = String::from_utf8_lossy(&one_screen_bytes);
    assert!(status.success(), "seam -F failed: {out:?}");
    assert!(
        !out.contains("\x1b[?1049h"),
        "one-screen -F must not flash AltScreen: {out:?}"
    );
    assert!(
        out.contains("src/demo.rs") && out.contains("(+1"),
        "expected parsed inline diff header: {out:?}"
    );

    // 2. Short terminal (120x4): exceeds one screen, opens interactive Split diff with commit summary (NOT Pager).
    let pair2 = pty_system
        .openpty(PtySize {
            rows: 4,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty short");
    let mut cmd2 = CommandBuilder::new("sh");
    cmd2.args([
        "-c",
        r#"printf '%s' "$2" | "$1" -F"#,
        "sh",
        seam_bin,
        colored_show,
    ]);
    cmd2.env("TERM", "xterm-256color");
    cmd2.env("COLORTERM", "truecolor");
    let mut reader2 = pair2.master.try_clone_reader().expect("reader2");
    let mut writer2 = pair2.master.take_writer().expect("writer2");
    let mut child2 = pair2.slave.spawn_command(cmd2).expect("spawn seam short");
    drop(pair2.slave);
    let (tx2, rx2) = mpsc::sync_channel::<Vec<u8>>(32);
    let rt2 = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader2.read(&mut buf) {
            if tx2.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline2 = Instant::now() + Duration::from_secs(8);
    let mut tui_bytes = Vec::new();
    while !tui_bytes.windows(b"a74645f".len()).any(|w| w == b"a74645f") {
        let left = deadline2
            .checked_duration_since(Instant::now())
            .expect("deadline waiting for commit header");
        let chunk = rx2.recv_timeout(left).expect("recv seam frame");
        tui_bytes.extend_from_slice(&chunk);
    }
    writer2.write_all(b"q").expect("quit seam");
    writer2.flush().expect("flush q");
    let status2 = wait_for_exit(&mut *child2, &rx2, &mut tui_bytes, deadline2).expect("seam quit");
    drop(rx2);
    let _ = rt2.join();
    let out2 = String::from_utf8_lossy(&tui_bytes);
    assert!(status2.success(), "seam interactive failed: {out2:?}");
    assert!(
        out2.contains("Split") && !out2.contains("Pager") && !out2.contains("0 files"),
        "expected interactive Diff mode, not Pager or 0 files: {out2:?}"
    );
}

#[test]
fn stride_pick_drawer_cancels_on_lone_escape() {
    let stride_bin_pb = stride_bin_path();
    let stride_bin = stride_bin_pb.to_str().expect("utf8 stride bin");
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty stride pick");
    let mut cmd = CommandBuilder::new("sh");
    cmd.args([
        "-c",
        r#"printf 'alpha\nbeta\ngamma\n' | "$1" pick"#,
        "sh",
        stride_bin,
    ]);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn stride pick");
    drop(pair.slave);
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
    let rt = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut pty_bytes = Vec::new();
    while !pty_bytes.windows(b"alpha".len()).any(|w| w == b"alpha") {
        let left = deadline
            .checked_duration_since(Instant::now())
            .expect("deadline waiting for alpha");
        let chunk = rx.recv_timeout(left).expect("recv drawer frame");
        pty_bytes.extend_from_slice(&chunk);
    }
    // Send a single lone ESC byte (no follow-up key) — drawer must exit cleanly on timeout flush.
    writer.write_all(b"\x1b").expect("send lone ESC");
    writer.flush().expect("flush ESC");
    let status =
        wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).expect("drawer exit on ESC");
    drop(rx);
    let _ = rt.join();
    assert_eq!(
        status.exit_code(),
        130,
        "Esc cancel in stride pick must exit 130 (EXIT_SIGINT): {status:?}"
    );
}

#[test]
fn cli_grammar_help_version_typo_hints_and_exit_code_matrix() {
    let gauge = gauge_bin_path();
    let seam = seam_bin_path();
    let stride = stride_bin_path();
    let td = TempDir::new().expect("tempdir");

    // 1. Unified --help and -V across all three binaries + stride subcommands (exit 0).
    for (bin, args, needle) in [
        (&gauge, vec!["--help"], "USAGE"),
        (&gauge, vec!["signal", "--help"], "--start-ticks"),
        (&seam, vec!["--help"], "EXIT STATUS"),
        (&stride, vec!["--help"], "COMMANDS"),
        (&stride, vec!["pick", "--help"], "--multi"),
        (&stride, vec!["search", "--help"], "--inline"),
        (&stride, vec!["jump", "--help"], "interactive"),
        (&stride, vec!["jump", "query", "--help"], "--json"),
        (&stride, vec!["theme", "--help"], "apply"),
        (&stride, vec!["help", "pick"], "--select-1"),
    ] {
        let out = std::process::Command::new(bin)
            .args(&args)
            .output()
            .expect("run --help");
        assert_eq!(
            out.status.code(),
            Some(0),
            "{bin:?} {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let txt = String::from_utf8(out.stdout).expect("utf8");
        assert!(
            !txt.contains('\x1b'),
            "piped --help leaked ANSI for {bin:?} {args:?}"
        );
        assert!(txt.contains(needle), "missing {needle:?} in {txt:?}");
    }

    for (bin, prefix) in [(&gauge, "gauge "), (&seam, "seam "), (&stride, "stride ")] {
        let out = std::process::Command::new(bin)
            .arg("-V")
            .output()
            .expect("run -V");
        assert_eq!(out.status.code(), Some(0));
        let txt = String::from_utf8(out.stdout).expect("utf8");
        assert!(txt.starts_with(prefix), "unexpected -V output: {txt:?}");
    }

    // 2. Usage errors exit 2 with uniform `<bin>: <message>\n  hint: ...` + typo suggestion.
    let bad_seam = std::process::Command::new(&seam)
        .arg("--stged")
        .output()
        .expect("seam typo");
    assert_eq!(bad_seam.status.code(), Some(2));
    let seam_err = String::from_utf8(bad_seam.stderr).expect("utf8");
    assert!(seam_err.contains("seam: unknown option '--stged'"));
    assert!(seam_err.contains("hint: did you mean '--staged'?"));

    let bad_gauge = std::process::Command::new(&gauge)
        .arg("--prts")
        .output()
        .expect("gauge typo");
    assert_eq!(bad_gauge.status.code(), Some(2));
    let gauge_err = String::from_utf8(bad_gauge.stderr).expect("utf8");
    assert!(gauge_err.contains("gauge: unknown option '--prts'"));
    assert!(gauge_err.contains("hint: did you mean '--ports'?"));

    let bad_stride = std::process::Command::new(&stride)
        .arg("pik")
        .output()
        .expect("stride typo");
    assert_eq!(bad_stride.status.code(), Some(2));
    let stride_err = String::from_utf8(bad_stride.stderr).expect("utf8");
    assert!(stride_err.contains("stride: unknown command 'pik'"));
    assert!(stride_err.contains("hint: did you mean 'pick'?"));

    // 3. Runtime errors exit 3 (EXIT_FAILURE), distinct from EXIT_NEGATIVE (1).
    let seam_runtime = std::process::Command::new(&seam)
        .args(["--json", "nonexistent_revspec_xyz"])
        .current_dir(td.path())
        .output()
        .expect("seam runtime error");
    assert_eq!(
        seam_runtime.status.code(),
        Some(3),
        "seam runtime failure must exit 3 (EXIT_FAILURE), got {:?}",
        seam_runtime.status.code()
    );
    let err_env: serde_json::Value =
        serde_json::from_slice(&seam_runtime.stdout).expect("ErrorEnvelope JSON on --json failure");
    assert_eq!(err_env["tool"], "seam");
    assert_eq!(err_env["error"]["code"], "seam.error");

    // 4. Negative outcome (0 matches / empty pick) exits 1 (EXIT_NEGATIVE).
    let empty_pick = std::process::Command::new(&stride)
        .args(["pick", "--filter", "--query", "zzz_no_match"])
        .stdin(std::process::Stdio::null())
        .output()
        .expect("empty pick");
    assert_eq!(empty_pick.status.code(), Some(1));

    // 5. stride init bash wrappers handle exit 130 cleanly.
    let init_out = std::process::Command::new(&stride)
        .args(["init", "bash", "--with-z"])
        .output()
        .expect("init bash --with-z");
    assert_eq!(init_out.status.code(), Some(0));
    let script = String::from_utf8(init_out.stdout).expect("utf8");
    assert!(script.contains("(( rc == 130 ))"));
}

#[test]
fn stride_osc133_prompt_marks_zero_fork_init_and_env_marker() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let db = td.path().join("stride-v1.sqlite");
    let idx = td.path().join("stride-index.bin");

    // 1. Verify init script contract: COLLET_STRIDE_INIT, zero-fork ${_j@P}, Bash 5.1-5.3 history.
    let init_out = std::process::Command::new(&bin)
        .args(["init", "bash"])
        .output()
        .expect("stride init bash");
    assert!(init_out.status.success());
    let script = String::from_utf8(init_out.stdout).expect("utf8");
    assert!(script.contains(r#"export COLLET_STRIDE_INIT="v3:osc133""#));
    assert!(script.contains(r#"local job_count="${_j@P}""#));
    assert!(!script.contains("builtin jobs -p"));
    assert!(script.contains("BASH_VERSINFO[1] >= 3"));

    // 2. Verify PS1 carries Readline-framed OSC 133;A/B and ${_j@P} tracks real background jobs.
    let hook_out = std::process::Command::new("/bin/bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            r#"eval "$("$1" init bash)"; sleep 5 & bgpid=$!; COLUMNS=100 __stride_prompt_hook; printf 'INIT=%s\nPS1=%s' "$COLLET_STRIDE_INIT" "$PS1"; kill "$bgpid" 2>/dev/null || true; wait "$bgpid" 2>/dev/null || true"#,
            "bash",
            bin.to_str().expect("utf8 bin"),
        ])
        .env("HOME", td.path())
        .env("STRIDE_DB", &db)
        .env("STRIDE_INDEX", &idx)
        .env("STRIDE_DISABLE_BUILTIN", "1")
        .env("TERM", "xterm-256color")
        .output()
        .expect("bash hook with bg job");
    assert!(hook_out.status.success());
    let stdout_s = String::from_utf8(hook_out.stdout).expect("utf8");
    let (init_line, ps1) = stdout_s
        .split_once("\nPS1=")
        .expect("expected INIT and PS1 output");
    assert_eq!(init_line, "INIT=v3:osc133");
    assert!(
        ps1.starts_with("\x01\x1b]133;A\x1b\\\x02"),
        "PS1 must start with Readline-framed OSC 133;A: {ps1:?}"
    );
    assert!(
        ps1.ends_with("\x01\x1b]133;B\x1b\\\x02"),
        "PS1 must end with Readline-framed OSC 133;B: {ps1:?}"
    );
    assert_readline_escapes_framed(ps1);
    let vis_ps1 = collet_term::strip_readline_ignored(ps1).expect("valid framing");
    assert!(!vis_ps1.contains("133;"), "OSC 133 leaked into visible PS1");
    assert!(
        vis_ps1.contains("⚙ 1"),
        "zero-fork ${{_j@P}} job count must surface 1 background job in PS1: {vis_ps1:?}"
    );

    // 3. Real interactive Bash PTY: verify raw OSC 133;C and 133;D;<exit> around commands.
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-i"]);
    cmd.env("HOME", td.path());
    cmd.env("STRIDE_DB", &db);
    cmd.env("STRIDE_INDEX", &idx);
    cmd.env("STRIDE_DISABLE_BUILTIN", "1");
    cmd.env("STRIDE_BIN_TEST", &bin);
    cmd.env("TERM", "xterm-256color");
    cmd.env("PS1", "READY> ");

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn bash");
    drop(pair.slave);

    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(128);
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut pty_bytes = Vec::new();
    let wait_for = |needle: &[u8], buf: &mut Vec<u8>| {
        while !buf.windows(needle.len()).any(|w| w == needle) {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("deadline waiting for PTY marker");
            let chunk = rx.recv_timeout(left).unwrap_or_else(|e| {
                panic!(
                    "{e} waiting for {:?}; pty={:?}",
                    String::from_utf8_lossy(needle),
                    String::from_utf8_lossy(buf)
                )
            });
            buf.extend_from_slice(&chunk);
        }
    };

    wait_for(b"READY> ", &mut pty_bytes);
    writer
        .write_all(b"eval \"$(\"$STRIDE_BIN_TEST\" init bash)\"\r")
        .expect("eval init bash");
    writer.flush().expect("flush");
    wait_for(b"\x1b]133;B\x1b\\", &mut pty_bytes);

    writer
        .write_all(b"echo \"OSC_INIT=$COLLET_STRIDE_INIT\"\r")
        .expect("echo init var");
    writer.flush().expect("flush");
    wait_for(b"OSC_INIT=v3:osc133", &mut pty_bytes);
    wait_for(b"\x1b]133;D;0\x1b\\", &mut pty_bytes);

    writer.write_all(b"false\r").expect("run false");
    writer.flush().expect("flush");
    wait_for(b"\x1b]133;D;1\x1b\\", &mut pty_bytes);

    writer.write_all(b"exit 0\r").expect("exit bash");
    writer.flush().expect("flush");

    let status = wait_for_exit(&mut *child, &rx, &mut pty_bytes, deadline).unwrap_or_else(|err| {
        let _ = child.kill();
        panic!("{err}");
    });
    drop(rx);
    let _ = reader_thread.join();

    assert!(status.success(), "interactive bash exited non-zero");
    let has_seq = |seq: &[u8]| pty_bytes.windows(seq.len()).any(|w| w == seq);
    assert!(
        has_seq(b"\x1b]133;A\x1b\\"),
        "missing OSC 133;A in PTY stream"
    );
    assert!(
        has_seq(b"\x1b]133;B\x1b\\"),
        "missing OSC 133;B in PTY stream"
    );
    assert!(
        has_seq(b"\x1b]133;C\x1b\\"),
        "missing raw OSC 133;C in PTY stream"
    );
    assert!(
        !has_seq(b"\x01\x1b]133;C\x1b\\\x02"),
        "OSC 133;C must NOT carry Readline \\x01/\\x02 framing"
    );
    assert!(
        !has_seq(b"\x01\x1b]133;D;0\x1b\\\x02"),
        "OSC 133;D must NOT carry Readline \\x01/\\x02 framing"
    );
}

#[test]
fn stride_doctor_json_skip_neutrality_and_theme_adopt_symlink_refusal() {
    let bin = stride_bin_path();
    let td = TempDir::new().expect("tempdir");
    let cfg_dir = td.path().join(".config");

    // 1. stride doctor --help exits 0 with usage & exit status documentation.
    let help = std::process::Command::new(&bin)
        .args(["doctor", "--help"])
        .output()
        .expect("doctor --help");
    assert_eq!(help.status.code(), Some(0));
    let help_s = String::from_utf8(help.stdout).expect("utf8");
    assert!(help_s.contains("stride doctor"));
    assert!(help_s.contains("--json"));

    // 2. Seed a symlinked yazi/theme.toml and tmux.conf (simulating Gripsack) + adopt --write.
    let store = td.path().join("gripsack-store");
    std::fs::create_dir_all(&store).expect("mkdir store");
    let store_tmux = store.join("tmux.conf");
    std::fs::write(&store_tmux, "# managed tmux #e8985f\n").expect("seed tmux");
    let tmux_dir = cfg_dir.join("tmux");
    std::fs::create_dir_all(&tmux_dir).expect("mkdir tmux");
    let tmux_link = tmux_dir.join("tmux.conf");
    std::os::unix::fs::symlink(&store_tmux, &tmux_link).expect("symlink tmux");

    let adopt_dry = std::process::Command::new(&bin)
        .args(["theme", "adopt"])
        .env("HOME", td.path())
        .env("XDG_CONFIG_HOME", &cfg_dir)
        .output()
        .expect("adopt dry");
    assert_eq!(adopt_dry.status.code(), Some(0));
    let dry_s = String::from_utf8(adopt_dry.stdout).expect("utf8");
    assert!(dry_s.contains("dry-run"));
    assert!(dry_s.contains("symlink(managed)"));

    let adopt_write = std::process::Command::new(&bin)
        .args(["theme", "adopt", "--write", "--theme", "strop-copper"])
        .env("HOME", td.path())
        .env("XDG_CONFIG_HOME", &cfg_dir)
        .output()
        .expect("adopt write");
    assert_eq!(adopt_write.status.code(), Some(0));
    let write_s = String::from_utf8(adopt_write.stdout).expect("utf8");
    assert!(write_s.contains("refused (symlink)"));
    assert!(
        std::fs::symlink_metadata(&tmux_link)
            .expect("lstat tmux")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_to_string(&store_tmux).expect("read tmux"),
        "# managed tmux #e8985f\n"
    );
    assert!(cfg_dir.join("collet/theme/env.sh").exists());
    assert!(cfg_dir.join("collet/theme/gitconfig-colors").exists());

    // 3. stride doctor --json in clean temp HOME (fail == 0, exit 0, absent tools Skip).
    std::fs::write(
        td.path().join(".gitconfig"),
        "[include]\n\tpath = ~/.config/collet/theme/gitconfig-colors\n[core]\n\tpager = seam -F\n",
    )
    .expect("seed gitconfig");
    let doc_ok = std::process::Command::new(&bin)
        .args(["doctor", "--json"])
        .env("HOME", td.path())
        .env("XDG_CONFIG_HOME", &cfg_dir)
        .env("XDG_RUNTIME_DIR", td.path().join("rt"))
        .env_remove("COLLET_REEL")
        .env("COLLET_STRIDE_INIT", "v3:osc133")
        .env("COLLET_THEME", "strop-copper")
        .env("COLORTERM", "truecolor")
        .output()
        .expect("doctor --json ok");
    assert_eq!(
        doc_ok.status.code(),
        Some(0),
        "doctor --json should exit 0: {}",
        String::from_utf8_lossy(&doc_ok.stdout)
    );
    let env_ok: serde_json::Value =
        serde_json::from_slice(&doc_ok.stdout).expect("valid doctor JSON");
    assert_eq!(env_ok["schema_version"], 1);
    assert_eq!(env_ok["tool"], "stride");
    assert_eq!(env_ok["kind"], "stride.doctor.v1");
    assert_eq!(env_ok["data"]["summary"]["fail"], 0);
    assert_eq!(env_ok["data"]["summary"]["skip"], 6);

    // 4. Stale #e08a52 drift in yazi/theme.toml triggers Fail & exit 1 (EXIT_NEGATIVE).
    let yazi_dir = cfg_dir.join("yazi");
    std::fs::create_dir_all(&yazi_dir).expect("mkdir yazi");
    std::fs::write(yazi_dir.join("theme.toml"), "fg = \"#e08a52\"\n").expect("seed stale yazi");
    let doc_fail = std::process::Command::new(&bin)
        .args(["doctor", "--json"])
        .env("HOME", td.path())
        .env("XDG_CONFIG_HOME", &cfg_dir)
        .env("XDG_RUNTIME_DIR", td.path().join("rt"))
        .env_remove("COLLET_REEL")
        .env("COLLET_STRIDE_INIT", "v3:osc133")
        .env("COLLET_THEME", "strop-copper")
        .env("COLORTERM", "truecolor")
        .output()
        .expect("doctor --json fail");
    assert_eq!(doc_fail.status.code(), Some(1));
    let env_fail: serde_json::Value =
        serde_json::from_slice(&doc_fail.stdout).expect("valid doctor JSON fail");
    assert_eq!(env_fail["data"]["summary"]["fail"], 1);
}

#[test]
fn m8_record_preserving_pick_and_gauge_ports_procs_jsonl_pipeline() {
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::process::{Command, Stdio};

    let gauge = gauge_bin_path();
    let stride = stride_bin_path();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral tcp port");
    let local_port = listener.local_addr().expect("local_addr").port();
    let my_pid = std::process::id();

    // 1. gauge --ports --jsonl emits flat per-port JSONL carrying top-level pid/start_ticks/local_port/comm/grove
    let ports_out = Command::new(&gauge)
        .args(["--ports", "--jsonl"])
        .output()
        .expect("run gauge --ports --jsonl");
    assert!(
        ports_out.status.success(),
        "gauge --ports --jsonl failed: {}",
        String::from_utf8_lossy(&ports_out.stderr)
    );
    let ports_jsonl = String::from_utf8(ports_out.stdout).expect("utf8 ports jsonl");
    assert!(
        ports_jsonl.lines().any(|line| {
            serde_json::from_str::<serde_json::Value>(line).is_ok_and(|v| {
                v["kind"] == "gauge.port.v1"
                    && v["local_port"] == u64::from(local_port)
                    && v["pid"] == u64::from(my_pid)
                    && v["start_ticks"].as_u64().is_some()
            })
        }),
        "expected port {local_port} for pid {my_pid} in gauge --ports --jsonl: {ports_jsonl}"
    );

    // 2. Pipe gauge --ports --jsonl -> stride pick --jsonl --filter <port> --show local_port,comm,grove
    let mut pick_ports = Command::new(&stride)
        .args([
            "pick",
            "--jsonl",
            "--show",
            "local_port,comm,grove",
            "--filter",
            &local_port.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn stride pick --jsonl");
    pick_ports
        .stdin
        .take()
        .expect("stdin")
        .write_all(ports_jsonl.as_bytes())
        .expect("write ports jsonl");
    let picked_ports_out = pick_ports.wait_with_output().expect("wait pick ports");
    assert!(picked_ports_out.status.success());
    let picked_line = String::from_utf8(picked_ports_out.stdout).expect("utf8 picked line");
    let first_picked = picked_line
        .lines()
        .next()
        .expect("at least one picked port");
    // Byte-exact original record membership (L-IVa):
    assert!(
        ports_jsonl.lines().any(|orig| orig == first_picked),
        "emitted record must be byte-exact original JSONL line: {first_picked:?}"
    );

    // 3. Verify gauge signal --stdin-jsonl accepts the picked JSONL record shape seamlessly
    //    (use tampered start_ticks so 0 signals hit our own test process!).
    let mut tampered: serde_json::Value =
        serde_json::from_str(first_picked).expect("valid picked jsonl");
    tampered["start_ticks"] = serde_json::json!(1u64);
    let mut sig_child = Command::new(&gauge)
        .args(["signal", "--stdin-jsonl", "--sig", "TERM", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn gauge signal --stdin-jsonl");
    writeln!(sig_child.stdin.take().expect("stdin"), "{tampered}").expect("write target");
    let sig_out = sig_child.wait_with_output().expect("wait signal");
    let sig_val: serde_json::Value =
        serde_json::from_slice(&sig_out.stdout).expect("valid gauge.signal.v1");
    assert_eq!(sig_val["kind"], "gauge.signal.v1");
    assert_eq!(sig_val["data"]["results"][0]["pid"], u64::from(my_pid));
    assert_eq!(sig_val["data"]["results"][0]["status"], "gone");
    drop(listener);

    // 4. gauge --procs --jsonl emits per-process JSONL with top-level pid & start_ticks
    let procs_out = Command::new(&gauge)
        .args(["--procs", "--jsonl"])
        .output()
        .expect("run gauge --procs --jsonl");
    assert!(procs_out.status.success());
    let procs_jsonl = String::from_utf8(procs_out.stdout).expect("utf8 procs jsonl");
    assert!(
        procs_jsonl.lines().any(|line| {
            serde_json::from_str::<serde_json::Value>(line).is_ok_and(|v| {
                v["kind"] == "gauge.proc.v1"
                    && v["pid"] == u64::from(my_pid)
                    && v["start_ticks"].as_u64().is_some()
                    && v["comm"].as_str().is_some()
            })
        }),
        "expected self pid {my_pid} in gauge --procs --jsonl"
    );

    // 5. stride pick --delimiter=$'\t' --show 1,2 --emit 1 (L-IVb)
    let mut delim_pick = Command::new(&stride)
        .args([
            "pick",
            "--delimiter",
            "\t",
            "--show",
            "1,2",
            "--emit",
            "1",
            "--filter",
            "feature",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn delim pick");
    delim_pick
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"abc111\tFix crash\textra\ndef222\tAdd feature\textra\n")
        .expect("write delim");
    let delim_out = delim_pick.wait_with_output().expect("wait delim pick");
    assert!(delim_out.status.success());
    assert_eq!(
        String::from_utf8(delim_out.stdout).expect("utf8"),
        "def222\n"
    );

    // 6. stride pick --read0 --print0 preserves records containing embedded newlines
    let mut nul_pick = Command::new(&stride)
        .args(["pick", "--read0", "--print0", "--filter", "weird"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn read0/print0 pick");
    nul_pick
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"normal.txt\0weird\nname.txt\0other.rs\0")
        .expect("write read0");
    let nul_out = nul_pick.wait_with_output().expect("wait nul pick");
    assert!(nul_out.status.success());
    assert_eq!(nul_out.stdout, b"weird\nname.txt\0");
}

#[test]
fn m8_seam_man_overstrike_search_and_styled_git_log_vs_diff_pty() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let seam = seam_bin_path();
    let td = TempDir::new().expect("tempdir");

    // 1. seam --man on groff overstrike fixture (inline + file arg + interactive PTY `/` search)
    let man_fixture = concat!(
        "N\x08NA\x08AM\x08ME\x08E\n",
        "       collet - daily terminal instruments\n\n",
        "S\x08SY\x08YN\x08NO\x08OP\x08PS\x08SI\x08IS\x08S\n",
        "       seam [_\x08-_\x08-_\x08m_\x08a_\x08n] [+\x08o item]\n",
    );
    let man_path = td.path().join("collet.1.txt");
    std::fs::write(&man_path, man_fixture).expect("write man fixture");

    // 1a. MANPAGER="seam --man" with file argument & --inline preserves bold/underline, zero \b
    let man_inline = Command::new(&seam)
        .args(["--man", "--inline", "--color", "always"])
        .arg(&man_path)
        .output()
        .expect("run seam --man --inline <file>");
    assert!(man_inline.status.success());
    let man_out = String::from_utf8(man_inline.stdout).expect("utf8 man inline");
    assert!(
        !man_out.contains('\x08'),
        "raw backspace leaked: {man_out:?}"
    );
    assert!(
        man_out.contains("\x1b[1"),
        "expected bold SGR in man output: {man_out:?}"
    );
    assert!(
        man_out.contains("\x1b[4"),
        "expected underline SGR in man output: {man_out:?}"
    );
    assert!(man_out.contains("NAME") && man_out.contains("SYNOPSIS") && man_out.contains("--man"));
    assert!(
        man_out.contains('·'),
        "expected bullet glyph in man output: {man_out:?}"
    );

    // 1b. Interactive PTY: piped stdin `seam --man`, search `/SYNOPSIS\r` finds stripped heading across c\bc
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty seam --man");
    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args([
        "--noprofile",
        "--norc",
        "-c",
        r#"cat "$2" | "$1" --man"#,
        "bash",
        seam.to_str().expect("utf8 seam"),
        man_path.to_str().expect("utf8 man_path"),
    ]);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn seam --man");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let reader_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut pty_bytes = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if pty_bytes
            .windows(b"SYNOPSIS".len())
            .any(|w| w == b"SYNOPSIS")
        {
            break;
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Ok(chunk) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            pty_bytes.extend_from_slice(&chunk);
        }
    }
    assert!(
        pty_bytes
            .windows(b"SYNOPSIS".len())
            .any(|w| w == b"SYNOPSIS"),
        "expected stripped SYNOPSIS in seam --man PTY: {:?}",
        String::from_utf8_lossy(&pty_bytes)
    );
    assert!(
        pty_bytes.windows(b"Man".len()).any(|w| w == b"Man"),
        "expected Man pill in masthead"
    );

    // Search for stripped word across c\bc overstrike (`SYNOPSIS`), confirm with Enter, then quit.
    writer
        .write_all(b"/SYNOPSIS\r")
        .expect("write /SYNOPSIS search");
    writer.flush().expect("flush");
    let search_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < search_deadline {
        if pty_bytes
            .windows(b"1 / 1 matches".len())
            .any(|w| w == b"1 / 1 matches")
        {
            break;
        }
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(100)) {
            pty_bytes.extend_from_slice(&chunk);
        }
    }
    assert!(
        pty_bytes
            .windows(b"1 / 1 matches".len())
            .any(|w| w == b"1 / 1 matches"),
        "expected /SYNOPSIS search hit '1 / 1 matches' across c\\bc overstrike: {:?}",
        String::from_utf8_lossy(&pty_bytes)
    );
    writer.write_all(b"q").expect("quit seam --man");
    writer.flush().expect("flush quit");
    let status = child.wait().expect("wait seam --man");
    assert!(status.success(), "seam --man exited non-zero: {status:?}");
    drop(writer);
    let _ = reader_handle.join();

    // 2. Colored `git log --graph --stat` pipes into `seam --inline` as Styled (preserving ANSI colors)
    let colored_log = "\x1b[33m* commit a1b2c3d\x1b[0m\n| Author: Dev\n|  src/lib.rs | 4 \x1b[32m+++\x1b[31m-\x1b[0m\n";
    let mut log_child = Command::new(&seam)
        .args(["--inline", "--color", "always"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn seam on colored git log");
    log_child
        .stdin
        .take()
        .expect("stdin")
        .write_all(colored_log.as_bytes())
        .expect("write colored log");
    let log_out = log_child.wait_with_output().expect("wait colored log");
    assert!(log_out.status.success());
    let log_str = String::from_utf8(log_out.stdout).expect("utf8 log out");
    assert!(
        log_str.contains("\x1b[33m")
            && log_str.contains("\x1b[32m")
            && log_str.contains("\x1b[31m"),
        "Styled lens must preserve ANSI colors on git log --graph --stat: {log_str:?}"
    );

    // 3. Colored `git show --color=always` STILL parses as UnifiedDiff (NOT downgraded to Styled!)
    let colored_show = concat!(
        "\x1b[33mcommit deadbeef\x1b[0m\n",
        "Author: Dev <dev@example.com>\n\n",
        "    fix: keep diff view\n\n",
        "\x1b[1mdiff --git a/a.rs b/a.rs\x1b[0m\n",
        "\x1b[1m--- a/a.rs\x1b[0m\n",
        "\x1b[1m+++ b/a.rs\x1b[0m\n",
        "\x1b[36m@@ -1,2 +1,2 @@\x1b[0m\n",
        "\x1b[31m-let x = 1;\x1b[0m\n",
        "\x1b[32m+let x = 2;\x1b[0m\n",
        " fn ok() {}\n",
    );
    let mut show_child = Command::new(&seam)
        .args(["--inline", "--color", "always"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn seam on colored git show");
    show_child
        .stdin
        .take()
        .expect("stdin")
        .write_all(colored_show.as_bytes())
        .expect("write colored show");
    let show_out = show_child.wait_with_output().expect("wait colored show");
    assert!(show_out.status.success());
    let show_str = String::from_utf8(show_out.stdout).expect("utf8 show out");
    assert!(
        show_str.contains("a.rs  (+1 −1)") && show_str.contains("@@ -1,2 +1,2 @@"),
        "colored git show must STILL classify and render as UnifiedDiff: {show_str:?}"
    );
}

#[test]
fn m8_seam_locations_rg_cargo_lake_nul_handoff_and_stride_verbs() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let seam = seam_bin_path();
    let stride = stride_bin_path();
    let td = TempDir::new().expect("tempdir");

    // 1. rg --json piped to `seam --locate=nul` in real PTY -> Enter emits exact `path\0line\0col\0`
    let rg_fixture = concat!(
        r#"{"type":"begin","data":{"path":{"text":"src/main.rs"}}}"#,
        "\n",
        r#"{"type":"match","data":{"path":{"text":"src/main.rs"},"lines":{"text":"    fn main() {\n"},"line_number":12,"absolute_offset":100,"submatches":[{"match":{"text":"main"},"start":7,"end":11}]}}"#,
        "\n",
        r#"{"type":"match","data":{"path":{"text":"src/lib.rs"},"lines":{"text":"pub fn locate() {}\n"},"line_number":44,"absolute_offset":200,"submatches":[{"match":{"text":"locate"},"start":7,"end":13}]}}"#,
        "\n",
        r#"{"type":"summary","data":{"elapsed_total":{"secs":0}}}"#,
        "\n",
    );
    let rg_in = td.path().join("rg.jsonl");
    let rg_out = td.path().join("loc_nul.bin");
    std::fs::write(&rg_in, rg_fixture).expect("write rg fixture");

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty seam locations");
    let mut cmd = CommandBuilder::new("/bin/bash");
    cmd.args([
        "--noprofile",
        "--norc",
        "-c",
        r#"cat "$2" | "$1" --locate=nul > "$3""#,
        "bash",
        seam.to_str().expect("utf8 seam"),
        rg_in.to_str().expect("utf8 rg_in"),
        rg_out.to_str().expect("utf8 rg_out"),
    ]);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .expect("spawn seam --locate=nul");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let reader_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut pty_bytes = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if pty_bytes
            .windows(b"Locations".len())
            .any(|w| w == b"Locations")
            && pty_bytes
                .windows(b"rc/main.rs:12:8".len())
                .any(|w| w == b"rc/main.rs:12:8")
        {
            break;
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Ok(chunk) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            pty_bytes.extend_from_slice(&chunk);
        }
    }
    assert!(
        pty_bytes
            .windows(b"rc/main.rs:12:8".len())
            .any(|w| w == b"rc/main.rs:12:8"),
        "expected rg location rendered in seam PTY: {:?}",
        String::from_utf8_lossy(&pty_bytes)
    );

    // Move down to second item with `j`, then press Enter to emit exact NUL-delimited loc!
    writer.write_all(b"j\r").expect("send j + Enter");
    writer.flush().expect("flush");
    let status = child.wait().expect("wait seam --locate=nul");
    assert!(
        status.success(),
        "seam --locate=nul exited non-zero: {status:?}"
    );
    drop(writer);
    let _ = reader_handle.join();

    let nul_bytes = std::fs::read(&rg_out).expect("read loc_nul.bin");
    assert_eq!(
        nul_bytes,
        b"src/lib.rs\x0044\x008\x00",
        "expected exact NUL-delimited path\\0line\\0col\\0: {:?}",
        String::from_utf8_lossy(&nul_bytes)
    );

    // 2. cargo --message-format=json fixture piped to `seam --inline` renders clean diagnostics
    let cargo_fixture = concat!(
        r#"{"reason":"compiler-message","message":{"message":"unused variable: `x`","code":{"code":"unused_variables"},"level":"warning","spans":[{"file_name":"src/a.rs","line_start":4,"column_start":9,"is_primary":true}]}}"#,
        "\n",
        r#"{"reason":"compiler-message","message":{"message":"mismatched types","code":{"code":"E0308"},"level":"error","spans":[{"file_name":"src/b.rs","line_start":18,"column_start":5,"is_primary":true}]}}"#,
        "\n",
        r#"{"reason":"build-finished","success":false}"#,
        "\n",
    );
    let mut cargo_child = Command::new(&seam)
        .args(["--inline", "--no-color"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn seam cargo-json --inline");
    cargo_child
        .stdin
        .take()
        .expect("stdin")
        .write_all(cargo_fixture.as_bytes())
        .expect("write cargo fixture");
    let cargo_out = cargo_child.wait_with_output().expect("wait cargo inline");
    assert!(cargo_out.status.success());
    let cargo_str = String::from_utf8(cargo_out.stdout).expect("utf8 cargo inline");
    let err_pos = cargo_str
        .find("ERR")
        .expect("expected ERR badge in cargo inline");
    let wrn_pos = cargo_str
        .find("WRN")
        .expect("expected WRN badge in cargo inline");
    assert!(
        err_pos < wrn_pos,
        "errors must sort before warnings: {cargo_str:?}"
    );
    assert!(
        cargo_str.contains("src/b.rs:18:5") && cargo_str.contains("[E0308] mismatched types"),
        "missing cargo diagnostic fields: {cargo_str:?}"
    );

    // 3. `lake build` error text piped to `seam --lens=loc --inline` parses `lean/Collet/Lens.lean:12:4`
    let lake_fixture = concat!(
        "info: [1/3] Building Collet.Lens\n",
        "error: lean/Collet/Lens.lean:12:4: unknown identifier 'foo'\n",
        "https://lean-lang.org:443/docs\n",
        "12:34:56: elapsed\n",
    );
    let mut lake_child = Command::new(&seam)
        .args(["--lens=loc", "--inline", "--no-color"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn seam --lens=loc --inline");
    lake_child
        .stdin
        .take()
        .expect("stdin")
        .write_all(lake_fixture.as_bytes())
        .expect("write lake fixture");
    let lake_out = lake_child.wait_with_output().expect("wait lake inline");
    assert!(lake_out.status.success());
    let lake_str = String::from_utf8(lake_out.stdout).expect("utf8 lake inline");
    assert!(
        lake_str.contains("lean/Collet/Lens.lean:12:4")
            && lake_str.contains("unknown identifier 'foo'"),
        "expected parsed Lean location: {lake_str:?}"
    );
    assert!(
        !lake_str.contains("lean-lang.org") && !lake_str.contains("12:34:56"),
        "URL/timestamp leaked into --lens=loc: {lake_str:?}"
    );

    // 4. `stride init bash --verbs` emits verbs and passes `bash -n` syntax check
    let init_out = Command::new(&stride)
        .args(["init", "bash", "--with-z", "--verbs"])
        .output()
        .expect("run stride init bash --verbs");
    assert!(init_out.status.success());
    let init_script = String::from_utf8(init_out.stdout).expect("utf8 init script");
    for needle in [
        "__collet_edit_loc()",
        "seame()",
        "rgs()",
        "cks()",
        "gls()",
        "while true; do",
        "__stride_ctrl_t()",
        "__stride_alt_c()",
        r#""\C-t":__stride_ctrl_t"#,
        r#""\ec":__stride_alt_c"#,
    ] {
        assert!(
            init_script.contains(needle),
            "stride init bash --verbs missing {needle:?}"
        );
    }
    let mut bash_n = Command::new("bash")
        .arg("-n")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn bash -n");
    bash_n
        .stdin
        .take()
        .expect("stdin")
        .write_all(init_script.as_bytes())
        .expect("write init script");
    let bash_out = bash_n.wait_with_output().expect("wait bash -n");
    assert!(
        bash_out.status.success(),
        "bash -n rejected stride init bash --verbs: {}",
        String::from_utf8_lossy(&bash_out.stderr)
    );
}

fn reel_bin_path() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let mut exe = std::env::current_exe().expect("current_exe");
        exe.pop();
        if exe.file_name().is_some_and(|n| n == "deps") {
            exe.pop();
        }
        let bin = exe.join("reel");
        if !bin.exists() {
            let status = std::process::Command::new(env!("CARGO"))
                .args(["build", "--locked", "-p", "reel", "--bin", "reel"])
                .status()
                .expect("invoke cargo build -p reel");
            assert!(status.success(), "cargo build -p reel failed");
        }
        bin
    })
    .clone()
}

fn wait_for_pty_marker_from(
    rx: &Receiver<Vec<u8>>,
    captured: &mut Vec<u8>,
    start_offset: usize,
    marker: &[u8],
    timeout: Duration,
) -> usize {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(pos) = captured[start_offset..]
            .windows(marker.len())
            .position(|w| w == marker)
        {
            return start_offset + pos + marker.len();
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Ok(chunk) = rx.recv_timeout(rem.min(Duration::from_millis(100))) {
            captured.extend_from_slice(&chunk);
        }
    }
    panic!(
        "timed out waiting for PTY marker {:?}; captured tail: {:?}",
        String::from_utf8_lossy(marker),
        String::from_utf8_lossy(&captured[captured.len().saturating_sub(1024)..])
    );
}

#[test]
fn reel_pty_relay_captures_blocks_diffs_runs_extracts_locs_redacts_and_cleans_up() {
    let reel = reel_bin_path();
    let stride = stride_bin_path();
    let seam = seam_bin_path();

    let td = TempDir::new().expect("tempdir");
    let xdg_runtime = td.path().join("rt");
    let out_dir = td.path().join("out");
    std::fs::create_dir_all(&xdg_runtime).expect("mkdir rt");
    std::fs::create_dir_all(&out_dir).expect("mkdir out");

    let bin_dir = reel.parent().expect("bin dir");
    let orig_path = std::env::var("PATH").unwrap_or_default();
    let path_env = format!("{}:{orig_path}", bin_dir.display());

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 30,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty reel");

    let mut cmd = CommandBuilder::new(&reel);
    cmd.args(["exec", "--", "/bin/bash", "--noprofile", "--norc"]);
    cmd.env("HOME", td.path());
    cmd.env("XDG_RUNTIME_DIR", &xdg_runtime);
    cmd.env("XDG_CONFIG_HOME", td.path().join("cfg"));
    cmd.env("STRIDE_DB", td.path().join("stride.sqlite"));
    cmd.env("STRIDE_INDEX", td.path().join("stride.bin"));
    cmd.env("STRIDE_DISABLE_BUILTIN", "1");
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("PATH", &path_env);
    cmd.env("OUT", &out_dir);
    cmd.env("REEL_BIN", &reel);
    cmd.env("STRIDE_BIN", &stride);
    cmd.env("SEAM_BIN", &seam);
    cmd.env_remove("COLLET_NO_REEL");
    cmd.env_remove("COLLET_REEL_KEY");
    cmd.env_remove("COLLET_REEL_NONCE");

    let mut child = pair.slave.spawn_command(cmd).expect("spawn reel exec");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("clone reader");
    let mut writer = pair.master.take_writer().expect("take writer");
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let reader_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut pty_bytes = Vec::new();
    let mut cursor: usize = 0;
    // Wait for initial bash prompt before sending commands.
    cursor = wait_for_pty_marker_from(&rx, &mut pty_bytes, cursor, b"$ ", Duration::from_secs(5));

    let send_and_wait_prompt = |w: &mut Box<dyn Write + Send>,
                                line: &str,
                                tag: &str,
                                buf: &mut Vec<u8>,
                                cur: &mut usize| {
        let full = format!("{line}; printf '%s%s\\n' '{tag}' '_OK'\r");
        w.write_all(full.as_bytes()).expect("write cmd");
        w.flush().expect("flush");
        let expected = format!("{tag}_OK");
        *cur =
            wait_for_pty_marker_from(&rx, buf, *cur, expected.as_bytes(), Duration::from_secs(10));
        // Wait for OSC 133;B prompt end, proving 133;D already fired and sealed the block!
        *cur =
            wait_for_pty_marker_from(&rx, buf, *cur, b"\x1b]133;B\x1b\\", Duration::from_secs(10));
    };

    // 0. Initialize stride bash integration (captures & unsets COLLET_REEL_NONCE) + ignorespace
    send_and_wait_prompt(
        &mut writer,
        r#"eval "$("$STRIDE_BIN" init bash)"; HISTCONTROL=ignorespace; test -z "${COLLET_REEL_NONCE:-}""#,
        "M9_INIT",
        &mut pty_bytes,
        &mut cursor,
    );

    // 1. Two distinct commands -> reel last, reel out -2/-1, seam --inline diff, reel list --jsonl
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'alpha\ncommon\n'"#,
        "M9_S1A",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'beta\ncommon\n'"#,
        "M9_S1B",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" last > "$OUT/last.txt"; "$REEL_BIN" out -2 > "$OUT/m2.txt"; "$REEL_BIN" out -1 > "$OUT/m1.txt"; "$SEAM_BIN" --inline --no-color <("$REEL_BIN" out -2) <("$REEL_BIN" out -1) > "$OUT/diff.txt"; "$REEL_BIN" list --jsonl > "$OUT/list.jsonl""#,
        "M9_S1V",
        &mut pty_bytes,
        &mut cursor,
    );

    // 2. Rust/Lean diagnostic -> reel locs --jsonl | stride pick --jsonl --filter demo --show path,line,text
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'src/demo.rs:42:7: error: boom\n'"#,
        "M9_S2D",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" locs --jsonl | "$STRIDE_BIN" pick --jsonl --filter demo --show path,line,text > "$OUT/loc.jsonl""#,
        "M9_S2V",
        &mut pty_bytes,
        &mut cursor,
    );

    // 3. Colored secret redaction (raw secret never in output or tmpfs!)
    send_and_wait_prompt(
        &mut writer,
        r#"printf '\033[32m%s\033[0m\n' ghp_1234567890abcdef1234567890abcdef1234"#,
        "M9_S3S",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" last > "$OUT/redacted.txt""#,
        "M9_S3V",
        &mut pty_bytes,
        &mut cursor,
    );

    // Verify raw secret never appears anywhere inside tmpfs runtime dir!
    let collet_rt = xdg_runtime.join("collet");
    for entry in std::fs::read_dir(&collet_rt).expect("read collet rt") {
        let p = entry.expect("entry").path();
        for sub in [
            p.join("index.jsonl"),
            p.join("stats.json"),
            p.join("session.json"),
        ] {
            if let Ok(raw) = std::fs::read(&sub) {
                assert!(
                    !raw.windows(b"ghp_1234567890".len())
                        .any(|w| w == b"ghp_1234567890"),
                    "raw secret leaked into {}",
                    sub.display()
                );
            }
        }
        if let Ok(blocks) = std::fs::read_dir(p.join("blocks")) {
            for bf in blocks {
                let bp = bf.expect("block entry").path();
                let raw = std::fs::read(&bp).expect("read block raw");
                assert!(
                    !raw.windows(b"ghp_1234567890".len())
                        .any(|w| w == b"ghp_1234567890"),
                    "raw secret leaked into block {}",
                    bp.display()
                );
            }
        }
    }

    // 4. ignorespace command must NOT be recorded
    send_and_wait_prompt(
        &mut writer,
        r#" echo SECRET_SPACE_CMD"#,
        "M9_S4I",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" list --jsonl > "$OUT/after_space.jsonl"; "$REEL_BIN" last > "$OUT/after_space_last.txt""#,
        "M9_S4V",
        &mut pty_bytes,
        &mut cursor,
    );

    // 5. AltScreen exclusion alongside normal output
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'KEEP_BEFORE\033[?1049hALT_JUNK\033[?1049lKEEP_AFTER\n'"#,
        "M9_S5A",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" last > "$OUT/alt.txt""#,
        "M9_S5V",
        &mut pty_bytes,
        &mut cursor,
    );

    // 6. Forged unmarked OSC 133;C / 133;D (remote ssh simulation) must NOT split outer block
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'OUTER_PRE\033]133;C\033\\FORGED_INNER\033]133;D;0\033\\OUTER_POST\n'"#,
        "M9_S6F",
        &mut pty_bytes,
        &mut cursor,
    );
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" last > "$OUT/forged.txt""#,
        "M9_S6V",
        &mut pty_bytes,
        &mut cursor,
    );

    // 6b. reel's own queries, typed by name, are not recorded: `-n 1` stays the last real command.
    send_and_wait_prompt(
        &mut writer,
        r#"printf 'KEEP_OWN\n'"#,
        "M9_S6Q",
        &mut pty_bytes,
        &mut cursor,
    );
    for query in [
        "reel list",
        "reel list",
        "reel last -n 1 | cat",
        "reel status",
        r#"reel last > "$OUT/own.txt""#,
    ] {
        writer
            .write_all(format!("{query}\r").as_bytes())
            .expect("write query");
        writer.flush().expect("flush");
        cursor = wait_for_pty_marker_from(
            &rx,
            &mut pty_bytes,
            cursor,
            b"\x1b]133;B\x1b\\",
            Duration::from_secs(10),
        );
    }

    // 7. reel status --json + stride doctor --json + clean exit
    send_and_wait_prompt(
        &mut writer,
        r#""$REEL_BIN" status --json > "$OUT/status.json"; "$STRIDE_BIN" doctor --json > "$OUT/doctor.json""#,
        "M9_S7S",
        &mut pty_bytes,
        &mut cursor,
    );
    writer.write_all(b"exit 0\r").expect("send exit");
    writer.flush().expect("flush exit");

    let status = wait_for_exit(
        &mut *child,
        &rx,
        &mut pty_bytes,
        Instant::now() + Duration::from_secs(10),
    )
    .expect("reel exit");
    assert!(status.success(), "reel exited non-zero: {status:?}");
    drop(writer);
    let _ = reader_handle.join();

    // Assert Step 1 outputs
    let last_txt = std::fs::read_to_string(out_dir.join("last.txt")).expect("last.txt");
    let m2_txt = std::fs::read_to_string(out_dir.join("m2.txt")).expect("m2.txt");
    let m1_txt = std::fs::read_to_string(out_dir.join("m1.txt")).expect("m1.txt");
    let diff_txt = std::fs::read_to_string(out_dir.join("diff.txt")).expect("diff.txt");
    let list_jsonl = std::fs::read_to_string(out_dir.join("list.jsonl")).expect("list.jsonl");
    assert!(
        last_txt.contains("beta") && last_txt.contains("common"),
        "last={last_txt:?}"
    );
    assert!(
        m2_txt.contains("alpha") && m2_txt.contains("common"),
        "m2={m2_txt:?}"
    );
    assert_eq!(m1_txt, last_txt);
    assert!(
        diff_txt.contains("-alpha") && diff_txt.contains("+beta"),
        "zero-re-run seam diff missing changes: {diff_txt:?}"
    );
    let list_recs: Vec<serde_json::Value> = list_jsonl
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid reel.block.v1 jsonl"))
        .collect();
    assert!(list_recs.len() >= 2, "expected >= 2 blocks in list");
    assert!(
        list_recs.iter().all(|v| v["schema"] == "reel.block.v1"),
        "expected reel.block.v1 schema on every record: {list_recs:?}"
    );

    // Assert Step 2 loc pipeline
    let loc_line = std::fs::read_to_string(out_dir.join("loc.jsonl")).expect("loc.jsonl");
    let loc_val: serde_json::Value =
        serde_json::from_str(loc_line.trim()).expect("valid collet.loc.v1");
    assert_eq!(loc_val["schema"], "collet.loc.v1");
    assert_eq!(loc_val["path"], "src/demo.rs");
    assert_eq!(loc_val["line"], 42);
    assert_eq!(loc_val["col"], 7);
    assert_eq!(loc_val["text"], "boom");

    // Assert Step 3 redaction
    let redacted = std::fs::read_to_string(out_dir.join("redacted.txt")).expect("redacted.txt");
    assert!(
        redacted.contains("<REDACTED>"),
        "expected <REDACTED>: {redacted:?}"
    );
    assert!(
        !redacted.contains("ghp_1234567890"),
        "raw secret leaked: {redacted:?}"
    );

    let own = std::fs::read_to_string(out_dir.join("own.txt")).expect("own.txt");
    assert!(
        own.contains("KEEP_OWN"),
        "a reel query was recorded: {own:?}"
    );

    // Assert Step 4 ignorespace drop
    let after_space =
        std::fs::read_to_string(out_dir.join("after_space.jsonl")).expect("after_space.jsonl");
    let after_space_last =
        std::fs::read_to_string(out_dir.join("after_space_last.txt")).expect("after_space_last");
    assert!(
        !after_space.contains("SECRET_SPACE_CMD") && !after_space_last.contains("SECRET_SPACE_CMD"),
        "ignorespace command leaked into ring!"
    );

    // Assert Step 5 AltScreen exclusion
    let alt_txt = std::fs::read_to_string(out_dir.join("alt.txt")).expect("alt.txt");
    assert!(
        alt_txt.contains("KEEP_BEFORE") && alt_txt.contains("KEEP_AFTER"),
        "normal bytes missing around alt-screen: {alt_txt:?}"
    );
    assert!(
        !alt_txt.contains("ALT_JUNK"),
        "alt-screen traffic leaked into block: {alt_txt:?}"
    );

    // Assert Step 6 forged OSC 133 immunity
    let forged_txt = std::fs::read_to_string(out_dir.join("forged.txt")).expect("forged.txt");
    assert!(
        forged_txt.contains("OUTER_PRE")
            && forged_txt.contains("FORGED_INNER")
            && forged_txt.contains("OUTER_POST"),
        "forged unmarked OSC 133 broke outer block: {forged_txt:?}"
    );

    // Assert Step 7 status telemetry & stride doctor
    let status_val: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(out_dir.join("status.json"))
            .expect("status.json")
            .trim(),
    )
    .expect("valid status json");
    assert_eq!(status_val["tool"], "reel");
    assert_eq!(status_val["kind"], "reel.status.v1");
    let queries_served = status_val["data"]["queries_served"]
        .as_u64()
        .expect("queries_served u64");
    assert!(
        queries_served >= 4,
        "expected queries_served >= 4, got {queries_served}"
    );

    let doctor_val: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(out_dir.join("doctor.json"))
            .expect("doctor.json")
            .trim(),
    )
    .expect("valid doctor json");
    let reel_check = doctor_val["data"]["checks"]
        .as_array()
        .expect("checks array")
        .iter()
        .find(|c| c["id"] == "reel")
        .expect("reel doctor check");
    assert_eq!(
        reel_check["status"], "ok",
        "doctor reel check: {reel_check}"
    );

    // Assert complete tmpfs cleanup on exit
    let remaining_rings: Vec<_> = std::fs::read_dir(&collet_rt)
        .expect("read collet rt post-exit")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("reel-"))
        .collect();
    assert!(
        remaining_rings.is_empty(),
        "stale reel-* ring directory survived exit: {remaining_rings:?}"
    );
}

#[test]
fn reel_no_reel_kill_switch_and_plain_shell_fallback() {
    use std::process::Command;

    let reel = reel_bin_path();
    let td = TempDir::new().expect("tempdir");
    let xdg_runtime = td.path().join("rt");
    std::fs::create_dir_all(&xdg_runtime).expect("mkdir rt");

    // 1. Unconditional COLLET_NO_REEL=1 kill switch
    let bypass = Command::new(&reel)
        .args(["exec", "--", "sh", "-c", "echo BYPASS_OK"])
        .env("COLLET_NO_REEL", "1")
        .env("XDG_RUNTIME_DIR", &xdg_runtime)
        .output()
        .expect("run COLLET_NO_REEL=1 reel exec");
    assert!(bypass.status.success(), "kill switch exited non-zero");
    assert_eq!(
        String::from_utf8(bypass.stdout).expect("utf8").trim(),
        "BYPASS_OK"
    );
    assert!(
        !xdg_runtime.join("collet").exists(),
        "COLLET_NO_REEL=1 must not allocate a ring directory"
    );

    // 2. Non-TTY pre-exec error falls back cleanly to plain command without breaking shell
    let fallback = Command::new(&reel)
        .args(["exec", "--", "sh", "-c", "echo FALLBACK_OK"])
        .env_remove("COLLET_NO_REEL")
        .env("XDG_RUNTIME_DIR", &xdg_runtime)
        .output()
        .expect("run non-tty reel exec");
    assert!(fallback.status.success(), "plain-shell fallback failed");
    assert_eq!(
        String::from_utf8(fallback.stdout).expect("utf8").trim(),
        "FALLBACK_OK"
    );
    assert!(
        String::from_utf8_lossy(&fallback.stderr).contains("falling back"),
        "expected diagnostic on stderr: {:?}",
        String::from_utf8_lossy(&fallback.stderr)
    );
    assert!(
        !xdg_runtime.join("collet").exists(),
        "fallback must not allocate a ring directory"
    );
}
