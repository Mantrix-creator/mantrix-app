use anyhow::Result;
use clap::{Parser, Subcommand};
use mantrix_core::{AppConfig, ModelRegistry, ModelImporter, RuntimeManager};
use std::sync::Arc;
use tokio::sync::mpsc;
use std::path::PathBuf;
use std::io::{self, Write};

#[derive(Parser)]
#[command(name = "mantrix")]
#[command(about = "Mantrix LLM Manager", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
    /// Runtime profile (low_ram, high_performance)
    #[arg(short, long, global = true)]
    profile: Option<String>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// 🎨 Launch Graphical Interface (Default)
    Gui,
    /// 💬 Quick Chat with AI
    Chat {
        /// Mode: Fast, Balanced, or Creative
        #[arg(short, long, default_value = "balanced")]
        mode: String,
        /// Optional prompt to start with
        prompt: Option<String>,
    },
    /// 🌐 Browse and Add AI Models
    Add,
    /// ⚙️ Model Management
    Ai {
        #[command(subcommand)]
        action: AiCommands,
    },
    /// 🛠 User Preferences & Experience Mode
    Config {
        #[command(subcommand)]
        action: ConfigCommands,
    },
}

#[derive(Subcommand)]
pub enum ConfigCommands {
    /// Set the experience level: simple or advanced.
    Level { 
        level: String
    },
    /// Show current configuration
    Show,
}

#[derive(Subcommand)]
pub enum AiCommands {
    /// List available AI models
    List,
    /// Manually import a model file
    Import { path: PathBuf },
}

#[tokio::main]
pub async fn main() -> Result<()> {
    env_logger::init_from_env(env_logger::Env::default().default_filter_or("info"));
    
    let config = AppConfig::load()?;
    let registry = Arc::new(ModelRegistry::new(&config.database_path)?);
    let runtime = Arc::new(RuntimeManager::new()?);
    
    let cli = Cli::parse();
    
    // Step 32: Background update check
    let updater = mantrix_core::updater::UpdateChecker::new(env!("CARGO_PKG_VERSION"));
    tokio::spawn(async move {
        if let Ok(Some(release)) = updater.check_for_updates().await {
            eprintln!("\n🚀 A new version of Mantrix is available: {}!", release.tag_name);
            eprintln!("🔗 Download it here: {}", release.html_url);
        }
    });

    match cli.command {
        Commands::Gui => unreachable!("GUI handled by multiplexer"),
        Commands::Config { action } => match action {
            ConfigCommands::Level { level } => {
                use mantrix_core::config::ExperienceLevel;
                let new_level = match level.to_lowercase().as_str() {
                    "simple" => ExperienceLevel::Simple,
                    "advanced" => ExperienceLevel::Advanced,
                    _ => {
                        println!("Invalid level: {}. Use simple or advanced.", level);
                        return Ok(());
                    }
                };
                let mut new_config = AppConfig::load()?;
                new_config.experience_level = new_level;
                new_config.save()?;
                println!("✅ Experience level set to {:?}", new_config.experience_level);
            }
            ConfigCommands::Show => {
                println!("--- Mantrix Configuration ---");
                println!("Mode:     {:?}", config.experience_level);
                println!("Data Dir: {:?}", config.base_dir);
                println!("DB Path:  {:?}", config.database_path);
            }
        },
        Commands::Chat { mode, prompt } => {
            let models = registry.list_models()?;
            if models.is_empty() {
                println!("No AI brains installed. Use 'mantrix add' to browse.");
                return Ok(());
            }
            let model = models[0].clone(); 
            println!("✨ Starting {} experience ({} mode)...", model.name, mode);
            runtime.load_model(model.clone())?;
            
            let mut gen_config = mantrix_core::runtime::GenerationConfig::default();
            gen_config.user_profile = match mode.as_str() {
                "fast" => Some(mantrix_core::runtime::RuntimeProfile::Fast),
                "creative" => Some(mantrix_core::runtime::RuntimeProfile::Creative),
                _ => Some(mantrix_core::runtime::RuntimeProfile::Balanced),
            };
            
            let mut current_prompt = prompt.unwrap_or_else(|| {
                println!("System: Active. Type your message (or 'exit' to quit):");
                String::new()
            });

            loop {
                if current_prompt.is_empty() {
                    print!("User: ");
                    use std::io::{self, Write};
                    io::stdout().flush()?;
                    let mut input = String::new();
                    io::stdin().read_line(&mut input)?;
                    current_prompt = input.trim().to_string();
                }
                
                if current_prompt == "exit" || current_prompt == "quit" { break; }
                
                print!("Assistant: ");
                io::stdout().flush()?;
                
                let (tx, mut rx) = mpsc::channel(100);
                let gen_runtime = runtime.clone();
                let model_id = model.id;
                let cfg = gen_config.clone();
                let p = current_prompt.clone();
                
                tokio::task::spawn_blocking(move || {
                    let _ = gen_runtime.generate_sync(model_id, &p, cfg, tx);
                });
                
                while let Some(res) = rx.recv().await {
                    if let Ok(text) = res {
                        print!("{}", text);
                        io::stdout().flush()?;
                    }
                }
                println!("\n");
                current_prompt = String::new();
            }
        }
        Commands::Add => {
            println!("🌐 Fetching best AI brains for your system...");
            let mp = mantrix_core::marketplace::Marketplace::new();
            let models = mp.fetch_models().await?;
            println!("{:<20} {:<15} {:<10}", "Brain", "Personality", "Description");
            println!("{:-<60}", "");
            for m in models {
                let personality = if m.size_gb < 3.0 { "Very Precise ✨" } else if m.size_gb < 7.0 { "Balanced ⚖️" } else { "Advanced 💎" };
                println!("{:<20} {:<15} {:<10}", m.name, personality, m.description.unwrap_or_default());
            }
            println!("\nType 'mantrix ai import <file>' to add a custom brain.");
        }
        Commands::Ai { action } => match action {
            AiCommands::List => {
                let models = registry.list_models()?;
                if config.experience_level == mantrix_core::config::ExperienceLevel::Simple {
                    println!("{:<25} {:<15}", "Installed Brain", "Status");
                    println!("{:-<40}", "");
                    for model in models {
                        println!("{:<25} {:<15}", model.name, "Active ✅");
                    }
                } else {
                    println!("{:<5} {:<25} {:<15} {:<15}", "ID", "Name", "Quant", "Arch");
                    println!("{:-<60}", "");
                    for model in models {
                        println!("{:<5} {:<25} {:<15} {:<15}", 
                            model.id, 
                            model.name, 
                            model.quantization.as_deref().unwrap_or("N/A"),
                            model.architecture.as_deref().unwrap_or("N/A")
                        );
                    }
                }
            }
            AiCommands::Import { path } => {
                println!("Adding new brain core...");
                let importer = ModelImporter::new(config, registry.clone(), runtime.backend());
                let id = importer.import_gguf(&path)?;
                println!("✅ AI added successfully (Ref #{})", id);
            }
        },
    }

    Ok(())
}
