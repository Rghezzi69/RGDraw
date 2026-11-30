use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: lh5dec <compressed-in> <out> <uncompressed-size>");
        return ExitCode::from(2);
    }
    let data = match std::fs::read(&args[1]) {
        Ok(d) => d,
        Err(e) => { eprintln!("cannot read {}: {e}", args[1]); return ExitCode::FAILURE; }
    };
    let Ok(size) = args[3].parse::<usize>() else {
        eprintln!("size must be a number");
        return ExitCode::from(2);
    };
    match lh5::decompress(&data, size) {
        Ok(out) => {
            if let Err(e) = std::fs::write(&args[2], &out) {
                eprintln!("cannot write {}: {e}", args[2]);
                return ExitCode::FAILURE;
            }
            println!("wrote {} bytes", out.len());
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("decode failed: {e}"); ExitCode::FAILURE }
    }
}
