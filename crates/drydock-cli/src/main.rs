//! Entry point for the `drydock` command-line tool.

mod commands;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match commands::run_cli(&args) {
        Ok(output) => {
            println!("{output}");
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
