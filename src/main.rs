//! sacred-saver: a dark, slow sacred-geometry screensaver for the COSMIC desktop.
//!
//! It never locks or unlocks anything. On the lock screen it only draws a
//! picture over COSMIC's own lock and never takes the keyboard. If it stalls or
//! crashes, the picture disappears and the lock screen is still there.

mod app;
mod gfx;
mod session;
mod watch;

use sacred_saver_common::{config::Config, scenes};
use std::io::Write;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const USAGE: &str = "\
usage: sacred-saver            run in the background
       sacred-saver preview [SCENE]
                               show it now; any key, click or mouse move closes it
       sacred-saver check      report what this desktop supports
       sacred-saver scenes     list the scenes and their names in the config file
       sacred-saver snapshot SCENE SECONDS WIDTHxHEIGHT FILE.ppm
                               save one frame to a file";

const NO_SCENE: &str = "no such scene, see: sacred-saver scenes";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => return supervise(),
        ["preview"] => app::run(Some(None)),
        ["preview", scene] => match scenes::find(scene) {
            Some(i) => app::run(Some(Some(i))),
            None => Err(NO_SCENE.into()),
        },
        ["check"] => app::check(),
        ["scenes"] => {
            for s in &scenes::SCENES {
                println!("{:<14}{}", s.key, s.name);
            }
            Ok(())
        }
        ["snapshot", scene, seconds, size, file] => snapshot(scene, seconds, size, file),
        ["help" | "-h" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["-V" | "--version"] => {
            println!("sacred-saver {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    report(result)
}

fn report(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sacred-saver: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Background mode: run the saver in a child process and restart it if it
/// crashes, giving up after five failures in quick succession.
fn supervise() -> ExitCode {
    let mut fails = 0;
    while fails < 5 {
        let began = Instant::now();
        // SAFETY: this process has a single thread, so the child may carry on
        // as normal after the fork.
        let status = unsafe {
            let parent = libc::getpid();
            let pid = libc::fork();
            if pid < 0 {
                None
            } else if pid == 0 {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                if libc::getppid() != parent {
                    return ExitCode::SUCCESS;
                }
                return report(app::run(None));
            } else {
                let mut status = 0;
                while libc::waitpid(pid, &mut status, 0) < 0
                    && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                {}
                Some(status)
            }
        };
        if status.is_some_and(|s| libc::WIFEXITED(s) && libc::WEXITSTATUS(s) == 0) {
            return ExitCode::SUCCESS;
        }
        fails = if began.elapsed() > Duration::from_secs(600) { 1 } else { fails + 1 };
        std::thread::sleep(Duration::from_secs(3));
    }
    eprintln!("sacred-saver: giving up after repeated failures");
    ExitCode::FAILURE
}

fn snapshot(scene: &str, seconds: &str, size: &str, file: &str) -> Result<(), String> {
    let scene = scenes::find(scene).ok_or(NO_SCENE)?;
    let seconds = seconds.parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0).ok_or("bad number of seconds")?;
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?)))
        .filter(|(w, h)| (1..=8192).contains(w) && (1..=8192).contains(h))
        .ok_or("the size must look like 1920x1080")?;
    let cfg = Config::load();
    let moment = gfx::Moment {
        seconds,
        scene,
        scene_time: seconds % cfg.scene_seconds,
        scene_seconds: cfg.scene_seconds,
        brightness: cfg.brightness,
    };
    let rgb = gfx::Gfx::offscreen()?.snapshot(w, h, &moment)?;
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend(rgb);
    std::fs::File::create(file).and_then(|mut f| f.write_all(&out)).map_err(|e| format!("{file}: {e}"))
}
