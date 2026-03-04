#[path = "cli/src/main.rs"]
mod mantrix_cli;

#[path = "gui/src/main.rs"]
mod mantrix_gui;

fn main() -> anyhow::Result<()> {
    // Determine whether to run GUI or CLI
    let args: Vec<String> = std::env::args().collect();
    
    // Launch GUI if no arguments or explicitly requested
    if args.len() == 1 || (args.len() == 2 && args[1].to_lowercase() == "gui") {
        println!("🚀 Launching Mantrix Visual Interface...");
        if let Err(e) = mantrix_gui::main() {
            eprintln!("Fatal GUI Error: {}", e);
            std::process::exit(1);
        }
        return Ok(());
    }
    
    // Otherwise, dispatch to CLI logic
    mantrix_cli::main()
}

