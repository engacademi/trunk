use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    let cwd = if args.peek().is_some_and(|arg| arg == "-C") {
        args.next();
        match args.next() {
            Some(path) => path.into(),
            None => {
                eprintln!("trunk: -C requires a project directory");
                return ExitCode::FAILURE;
            }
        }
    } else {
        match env::current_dir() {
            Ok(path) => path,
            Err(error) => {
                eprintln!("trunk: cannot open current directory: {error}");
                return ExitCode::FAILURE;
            }
        }
    };
    match trunk::execute(&cwd, &args.collect::<Vec<_>>()) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("trunk: {error}");
            ExitCode::FAILURE
        }
    }
}
