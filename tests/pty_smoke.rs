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
