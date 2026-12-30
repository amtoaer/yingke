mod bytevc2;
mod check;
mod dist;
mod notices;
mod package;
mod playback;

use anyhow::Result;
use std::{env, path::Path, process::ExitCode};

const HELP: &str = "cargo xtask <command>
  release          Build and strip yingke and yingke-mpv
  package          Generate notices and create Linux and source archives
  check-package    Verify local archives and test the packaged worker
  bytevc2          Build and package the optional ByteVC2 converter
  notices          Update Cargo license notices
  fixtures         Generate stress test media with NVENC
  test [suites]    Run playback tests (default: core)
                   core worker ui platform stress idle soak switch";

fn main() -> Result<ExitCode> {
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))?;
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["release"] => package::release()?,
        ["package"] => package::package()?,
        ["check-package"] => check::packages()?,
        ["bytevc2"] => bytevc2::build()?,
        ["notices"] => notices::write()?,
        ["fixtures"] => playback::fixtures()?,
        ["test", suites @ ..] => match playback::filters(suites) {
            Ok(filters) => playback::run_tests(&filters, None)?,
            Err(e) => {
                eprintln!("{e}\n{HELP}");
                return Ok(ExitCode::from(2));
            }
        },
        _ => {
            eprintln!("Unknown arguments: {}\n{HELP}", args.join(" "));
            return Ok(ExitCode::from(2));
        }
    }
    Ok(ExitCode::SUCCESS)
}
