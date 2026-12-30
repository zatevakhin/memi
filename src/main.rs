fn main() -> std::process::ExitCode {
    // SAFETY: this is the binary entry point, before Rust starts any other threads.
    unsafe { memi::cli::main() }
}
