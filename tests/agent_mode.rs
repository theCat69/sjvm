//! Tests for agent mode (`--agent` / `SJVM_AGENT`).
//!
//! Every test runs the real binary against its own temporary config, data and
//! JDK directories, so nothing outside the temp directory is read or modified.
//! Linux only: isolation relies on the XDG environment variables.
#![cfg(target_os = "linux")]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_sjvm");

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str, jdks: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("sjvm_agent_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for jdk in jdks {
            fs::create_dir_all(root.join("jvms").join(jdk).join("bin")).unwrap();
        }
        fs::create_dir_all(root.join("config/sjvm")).unwrap();
        let config = format!(
            r#"{{"jdks_dirs": ["{0}/jvms"], "symlink_dir": "{0}/current"}}"#,
            root.display()
        );
        fs::write(root.join("config/sjvm/sjvm-conf.json"), config).unwrap();
        Self { root }
    }

    fn jdk(&self, name: &str) -> PathBuf {
        self.root.join("jvms").join(name)
    }

    fn active(&self) -> Option<PathBuf> {
        fs::read_link(self.root.join("current")).ok()
    }

    fn env(&self) -> [(&'static str, PathBuf); 3] {
        [
            ("HOME", self.root.clone()),
            ("XDG_CONFIG_HOME", self.root.join("config")),
            ("XDG_DATA_HOME", self.root.join("data")),
        ]
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_remove("SJVM_AGENT")
            .envs(self.env())
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("failed to run sjvm")
    }

    /// Runs sjvm attached to a terminal on which nobody ever types, and returns
    /// its exit code. Panics if it is still running (waiting for input) after 10s.
    fn exit_code_on_silent_terminal(&self, args: &[&str]) -> Option<i32> {
        let (_pty, pts) = pty_process::blocking::open().expect("failed to open PTY");
        let mut child = pty_process::blocking::Command::new(BIN)
            .args(args)
            .env_remove("SJVM_AGENT")
            .envs(self.env())
            .spawn(pts)
            .expect("failed to spawn sjvm on a PTY");

        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status.code();
            }
            if start.elapsed() > Duration::from_secs(10) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("sjvm {args:?} is waiting for input");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_refused(output: &Output, expected: &str) {
    assert_eq!(output.status.code(), Some(1), "{}", stderr(output));
    assert!(stderr(output).contains(expected), "{}", stderr(output));
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap()
}

#[test]
fn test_agent_delete_without_yes_deletes_nothing() {
    let sandbox = Sandbox::new("delete_refused", &["jdk-17"]);
    assert_refused(&sandbox.run(&["--agent", "delete", "jdk-17"]), "--yes");
    assert!(sandbox.jdk("jdk-17").is_dir());
}

#[test]
fn test_agent_delete_with_yes_deletes_only_the_named_jdk() {
    let sandbox = Sandbox::new("delete_yes", &["jdk-17", "jdk-21"]);
    let output = sandbox.run(&["--agent", "delete", "jdk-17", "--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!sandbox.jdk("jdk-17").exists());
    assert!(sandbox.jdk("jdk-21").is_dir());
}

#[test]
fn test_delete_yes_works_outside_agent_mode() {
    let sandbox = Sandbox::new("delete_yes_human", &["jdk-17"]);
    assert!(sandbox.run(&["delete", "jdk-17", "-y"]).status.success());
    assert!(!sandbox.jdk("jdk-17").exists());
}

#[test]
fn test_agent_delete_yes_still_rejects_path_traversal() {
    let sandbox = Sandbox::new("delete_traversal", &["jdk-17"]);
    for name in ["..", ".", "../jvms", ""] {
        assert_refused(
            &sandbox.run(&["--agent", "delete", name, "--yes"]),
            "Invalid JDK name",
        );
    }
    assert!(sandbox.jdk("jdk-17").is_dir());
}

#[test]
fn test_agent_use_ambiguous_lists_candidates_and_switches_nothing() {
    let sandbox = Sandbox::new("use_ambiguous", &["jdk-17.0.1", "jdk-17.0.2"]);
    for args in [
        &["--agent", "use", "17"][..],
        &["--agent", "use", "17", "--local"][..],
    ] {
        let output = sandbox.run(args);
        assert_refused(&output, "jdk-17.0.1");
        assert_refused(&output, "jdk-17.0.2");
        assert!(output.stdout.is_empty(), "stdout must stay safe to eval");
    }
    assert_eq!(sandbox.active(), None);
}

#[test]
fn test_agent_use_full_name_is_never_ambiguous() {
    let names = ["jdk-17", "jdk-17.0.1", "jdk-21.0.2+13", "jdk-21.0.2+13-jre"];
    let sandbox = Sandbox::new("use_exact", &names);
    for name in names {
        let output = sandbox.run(&["--agent", "use", name]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(sandbox.active(), Some(canonical(&sandbox.jdk(name))));
    }
}

#[test]
fn test_use_ambiguous_without_agent_mode_keeps_first_match_when_piped() {
    let sandbox = Sandbox::new("use_piped", &["jdk-17.0.1", "jdk-17.0.2"]);
    assert!(sandbox.run(&["use", "17"]).status.success());
    assert_eq!(
        sandbox.active(),
        Some(canonical(&sandbox.jdk("jdk-17.0.1")))
    );
}

#[test]
fn test_agent_env_var_enables_and_disables_agent_mode() {
    let sandbox = Sandbox::new("env", &["jdk-17"]);
    let run = |value| {
        sandbox
            .command(&["delete", "jdk-17"])
            .env("SJVM_AGENT", value)
            .output()
            .unwrap()
    };
    assert_refused(&run("1"), "--yes");
    assert_refused(&run("true"), "--yes");
    // Falsey values keep the normal prompt, which aborts on EOF with exit code 0.
    assert_eq!(run("0").status.code(), Some(0));
    assert_eq!(run("").status.code(), Some(0));
    assert!(sandbox.jdk("jdk-17").is_dir());
}

#[test]
fn test_agent_mode_never_waits_for_input_on_a_terminal() {
    let sandbox = Sandbox::new("tty", &["jdk-17.0.1", "jdk-17.0.2"]);
    for args in [
        &["--agent", "delete", "jdk-17.0.1"][..],
        &["--agent", "use", "17"][..],
    ] {
        assert_eq!(sandbox.exit_code_on_silent_terminal(args), Some(1));
    }
    assert!(sandbox.jdk("jdk-17.0.1").is_dir());
}

#[test]
fn test_agent_errors_include_the_root_cause() {
    let sandbox = Sandbox::new("cause", &["jdk-17"]);
    let archive = sandbox.root.join("broken.tar.gz");
    fs::write(&archive, b"not a gzip archive").unwrap();
    let args = [
        "install",
        "17",
        "--local-archive",
        archive.to_str().unwrap(),
    ];

    let short = stderr(&sandbox.run(&args));
    let full = stderr(&sandbox.command(&args).arg("--agent").output().unwrap());
    assert!(short.contains("Failed to extract local archive"), "{short}");
    assert!(
        full.starts_with(short.trim_end()) && full.len() > short.len(),
        "expected more detail than {short:?}, got {full:?}"
    );
}

#[cfg(feature = "ui")]
#[test]
fn test_agent_mode_refuses_ui() {
    let sandbox = Sandbox::new("ui", &["jdk-17"]);
    assert_refused(
        &sandbox.run(&["--agent", "ui"]),
        "not available in agent mode",
    );
    let code = sandbox.exit_code_on_silent_terminal(&["--agent", "ui"]);
    assert_eq!(code, Some(1));
}
