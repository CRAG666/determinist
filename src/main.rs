use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::exit;

use det::{commands, config, exec, hooks, relay, run};
use serde_json::Value;

const USAGE: &str = "usage: det COMMAND [ARGUMENT]";
const COMMANDS: [&str; 15] = [
    "status",
    "test",
    "next",
    "spec",
    "mutate",
    "trust",
    "hypothesis",
    "dispute",
    "run",
    "task",
    "spent",
    "cost",
    "object",
    "settle",
    "version",
];
const HOOKS: [&str; 5] = ["guard", "edited", "shell", "prompt", "stop"];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(name) = args.first().map(String::as_str) else {
        usage()
    };
    if !COMMANDS.contains(&name) && !HOOKS.contains(&name) {
        usage();
    }
    if name == "version" {
        println!("det {}", run::VERSION);
        return;
    }
    let orchestrated = env::var("DET_ORCHESTRATED").is_ok_and(|value| !value.is_empty());
    let cwd = env::current_dir().unwrap_or_default();
    if let Some(socket) = env::var_os("DET_SOCKET").filter(|socket| !socket.is_empty()) {
        exit(relay_call(&PathBuf::from(socket), &args, &cwd));
    }
    let code = if HOOKS.contains(&name) {
        hook_call(name, orchestrated)
    } else {
        command_call(&args, &cwd, orchestrated)
    };
    exit(code);
}

fn usage() -> ! {
    eprintln!("{USAGE}");
    exit(2);
}

fn read_stdin() -> String {
    let mut text = String::new();
    let _ = io::stdin().read_to_string(&mut text);
    text
}

fn emit(stdout: &str, stderr: &str) {
    let _ = io::stdout().write_all(stdout.as_bytes());
    let _ = io::stdout().flush();
    let _ = io::stderr().write_all(stderr.as_bytes());
    let _ = io::stderr().flush();
}

fn relay_call(socket: &Path, args: &[String], cwd: &Path) -> i32 {
    let stdin = if HOOKS.contains(&args[0].as_str()) {
        read_stdin()
    } else {
        String::new()
    };
    let request = relay::Request {
        argv: args.to_vec(),
        cwd: cwd.display().to_string(),
        stdin,
    };
    match relay::ask(socket, &request) {
        Ok(reply) => {
            emit(&reply.stdout, &reply.stderr);
            reply.code
        }
        Err(error) => {
            eprintln!("[det] the relay does not answer: {error}");
            1
        }
    }
}

fn hook_call(name: &str, orchestrated: bool) -> i32 {
    let Ok(event) = serde_json::from_str::<Value>(&read_stdin()) else {
        eprintln!("[det] the hook's input is not JSON");
        return 1;
    };
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let answer = hooks::hook(name, &event, &home, orchestrated);
    if !answer.message.is_empty() {
        eprintln!("{}", answer.message);
    }
    answer.code
}

fn command_call(args: &[String], cwd: &Path, orchestrated: bool) -> i32 {
    let Some(root) = hooks::find_root(cwd) else {
        eprintln!("[det] no det.toml in this directory or its parents");
        return 1;
    };
    let loaded = fs::read_to_string(root.join("det.toml"))
        .map_err(|error| error.to_string())
        .and_then(|text| {
            exec::limit_memory(config::memory_gb(&text)?);
            config::parse(&text)
        });
    let config = match loaded {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[det] {error}");
            return 1;
        }
    };
    let joined = (args.len() > 1).then(|| args[1..].join(" "));
    let argument = joined.as_deref();
    if args[0] == "run" {
        let det = env::current_exe().unwrap_or_default();
        let setup = run::Setup {
            root: &root,
            config: &config,
            task: argument,
            det: &det,
            orchestrated,
        };
        return run::run(&setup, &mut io::stdout());
    }
    let output = commands::command(&root, &config, &args[0], argument, orchestrated);
    emit(&output.stdout, &output.stderr);
    output.code
}
