#[global_allocator]
static ALLOC: noir_cli::alloc::Counting = noir_cli::alloc::Counting;

fn main() -> std::process::ExitCode {
    noir_cli::main()
}
