//! `noir`: the NoirEngine command-line toolchain.

use std::process::ExitCode;

const USAGE: &str = "\
Usage: noir run --headless [--frames N] [--seed S] [--dump]

Commands:
  run    Run the built-in bouncing-boxes sample

Options for run:
  --headless   Run without a window (required for now)
  --frames N   Number of fixed 60 Hz steps to simulate (default 600)
  --seed S     RNG seed, a non-negative integer (default 0)
  --dump       Print the final world state as text
  -h, --help   Show this help";

#[derive(Debug, PartialEq)]
struct RunArgs {
    frames: u64,
    seed: u64,
    dump: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match parse(&args) {
        Ok(run) => {
            let world = noir_core::sample::run(run.seed, run.frames);
            if run.dump {
                print!("{}", world.dump());
            }
            println!("hash {:016x}", world.state_hash());
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {msg}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn parse(args: &[String]) -> Result<RunArgs, String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Err("no command given. Try `noir run --headless`.".into());
    };
    if cmd != "run" {
        return Err(format!(
            "unknown command `{cmd}`. The only command so far is `run`."
        ));
    }
    let mut out = RunArgs {
        frames: 600,
        seed: 0,
        dump: false,
    };
    let mut headless = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--headless" => headless = true,
            "--dump" => out.dump = true,
            "--frames" | "--seed" => {
                let value = it
                    .next()
                    .ok_or_else(|| format!("`{arg}` needs a value, e.g. `{arg} 42`."))?;
                let n: u64 = value.parse().map_err(|_| {
                    format!("`{arg}` must be a non-negative integer, got `{value}`.")
                })?;
                if arg == "--frames" {
                    out.frames = n;
                } else {
                    out.seed = n;
                }
            }
            other => {
                return Err(format!("unknown option `{other}`. See the options below."));
            }
        }
    }
    if !headless {
        return Err("windowed mode is not available yet. Add `--headless`.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<RunArgs, String> {
        parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn parses_full_command() {
        assert_eq!(
            p("run --headless --frames 600 --seed 42 --dump"),
            Ok(RunArgs {
                frames: 600,
                seed: 42,
                dump: true
            })
        );
    }

    #[test]
    fn rejects_bad_input_with_a_fix() {
        assert!(p("").unwrap_err().contains("noir run --headless"));
        assert!(p("run").unwrap_err().contains("--headless"));
        assert!(
            p("run --headless --frames")
                .unwrap_err()
                .contains("needs a value")
        );
        assert!(
            p("run --headless --seed -1")
                .unwrap_err()
                .contains("non-negative")
        );
        assert!(
            p("run --headless --fast")
                .unwrap_err()
                .contains("unknown option")
        );
        assert!(p("build").unwrap_err().contains("unknown command"));
    }
}
