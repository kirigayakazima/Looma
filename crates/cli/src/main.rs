use std::path::PathBuf;
use std::sync::Arc;
use chrono::Utc;
use clap::{Args, Parser, Subcommand};
use directories::ProjectDirs;
use serde_json::{json, Value};

use looma_core::models::*;
use looma_core::{LoomaCore, LoomaError};
use looma_database::LoomaDb;
use looma_mcp::McpServer;
use looma_scanner::{ScanOptions, Scanner};

#[derive(Parser)]
#[command(name = "looma")]
#[command(author = "Looma Team")]
#[command(version = "0.2.0")]
#[command(about = "Looma - Local-First Personal Digital Vault CLI", long_about = None)]
struct Cli {
    #[arg(short, long, help = "Custom vault root directory path")]
    vault: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Display vault status, statistics, and storage paths")]
    Status,

    #[command(about = "Trigger incremental scanner on a directory")]
    Scan(ScanArgs),

    #[command(about = "Search assets, entities, or memories")]
    Search(SearchArgs),

    #[command(about = "Asset management commands")]
    Asset {
        #[command(subcommand)]
        action: AssetCommands,
    },

    #[command(about = "Entity concept management commands")]
    Entity {
        #[command(subcommand)]
        action: EntityCommands,
    },

    #[command(about = "Personal Records & Works management (Anime, Game, Movie, Book, Project, Music)")]
    Work {
        #[command(subcommand)]
        action: WorkCommands,
    },

    #[command(about = "Memory notes management commands")]
    Memory {
        #[command(subcommand)]
        action: MemoryCommands,
    },

    #[command(about = "List collection groupings")]
    Collection,

    #[command(about = "View unified chronological timeline")]
    Timeline(TimelineArgs),

    #[command(about = "Manage external references (GitHub, Bilibili, Steam, Web)")]
    Ref {
        #[command(subcommand)]
        action: RefCommands,
    },

    #[command(about = "Personal footprints & experience lifecycle")]
    Experience {
        #[command(subcommand)]
        action: ExperienceCommands,
    },

    #[command(about = "Display recent audit trail of operations")]
    Audit {
        #[arg(short, long, default_value_t = 30, help = "Number of audit entries to show")]
        limit: usize,
    },

    #[command(about = "Vault backup, export, and disaster recovery")]
    Backup(BackupArgs),

    #[command(about = "Inspect vault health, check missing files and compact database")]
    Doctor(DoctorArgs),

    #[command(about = "Generate AI smart insights and relationship suggestions")]
    Suggest(SuggestArgs),

    #[command(about = "Bangumi (bgm.tv) bidirectional collection and progress sync")]
    Bangumi {
        #[command(subcommand)]
        action: BangumiCommands,
    },

    #[command(about = "Run Model Context Protocol (MCP) server over stdio for AI agents")]
    Mcp,
}

#[derive(Args)]
struct SuggestArgs {
    #[arg(short, long, help = "Filter suggestion type: relation, tag, cluster")]
    kind: Option<String>,

    #[arg(long, help = "Automatically apply all high-confidence suggestions")]
    auto_apply: bool,
}

#[derive(Args)]
struct ScanArgs {
    #[arg(help = "Filesystem path to scan")]
    path: PathBuf,

    #[arg(short = 'H', long, help = "Compute streaming SHA-256 hash")]
    hash: bool,
}

#[derive(Args)]
struct SearchArgs {
    #[arg(help = "Search query keyword")]
    query: String,

    #[arg(short, long, help = "Filter by kind: image, video, audio, document, code, archive, model3d")]
    kind: Option<String>,
}

#[derive(Subcommand)]
enum AssetCommands {
    #[command(about = "List indexed assets")]
    List {
        #[arg(short, long, help = "Filter by kind")]
        kind: Option<String>,
        #[arg(short, long, default_value_t = 20, help = "Max assets to list")]
        limit: usize,
    },
    #[command(about = "Get detailed asset metadata by ID")]
    Get {
        #[arg(help = "Asset ID")]
        id: String,
    },
    #[command(about = "Delete an indexed asset record from the vault")]
    Delete {
        #[arg(help = "Asset ID")]
        id: String,
    },
}

#[derive(Subcommand)]
enum EntityCommands {
    #[command(about = "List entity concepts")]
    List {
        #[arg(short = 't', long, help = "Filter by entity type")]
        entity_type: Option<String>,
    },
    #[command(about = "Get entity details by ID")]
    Get {
        #[arg(help = "Entity ID")]
        id: String,
    },
    #[command(about = "Create a new typed entity concept")]
    Create {
        #[arg(help = "Entity title")]
        title: String,
        #[arg(short = 't', long, default_value = "concept", help = "Entity type")]
        entity_type: String,
        #[arg(short, long, help = "Optional description")]
        desc: Option<String>,
    },
    #[command(about = "Delete an entity concept by ID")]
    Delete {
        #[arg(help = "Entity ID")]
        id: String,
    },
}

#[derive(Subcommand)]
enum MemoryCommands {
    #[command(about = "List memory notes")]
    List {
        #[arg(short, long, default_value_t = 20, help = "Max memories to list")]
        limit: usize,
    },
    #[command(about = "Create a new memory note")]
    Create {
        #[arg(help = "Note title")]
        title: String,
        #[arg(help = "Markdown body content")]
        content: String,
        #[arg(short, long, default_value = "journal", help = "Category")]
        category: String,
    },
    #[command(about = "Delete a memory note by ID")]
    Delete {
        #[arg(help = "Memory ID")]
        id: String,
    },
}

#[derive(Subcommand)]
enum WorkCommands {
    #[command(about = "List registered works")]
    List {
        #[arg(short = 't', long, help = "Filter by type (anime, game, movie, tv_series, music, book, novel, etc.)")]
        kind: Option<String>,
        #[arg(short, long, help = "Filter by status (planned, in_progress, completed, paused, dropped, revisit)")]
        status: Option<String>,
    },
    #[command(about = "Register a new personal work")]
    Create {
        #[arg(help = "Title of the work")]
        title: String,
        #[arg(short = 't', long, default_value = "anime", help = "Work type (anime, game, movie, book, project, etc.)")]
        kind: String,
        #[arg(short, long, default_value = "planned", help = "Status (planned, in_progress, completed, paused, dropped, revisit, archived)")]
        status: String,
        #[arg(long, help = "Original native title")]
        orig: Option<String>,
        #[arg(short, long, help = "Description or synopsis")]
        desc: Option<String>,
        #[arg(long, value_delimiter = ',', help = "Alternative titles or aliases (comma-separated)")]
        aliases: Vec<String>,
    },
    #[command(about = "Add an alias title to a work")]
    Alias {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(help = "Alias to add")]
        alias: String,
    },
    #[command(about = "Update consumption status of a work")]
    Status {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(help = "New status (planned, in_progress, completed, paused, dropped, revisit, archived)")]
        status: String,
    },
    #[command(about = "Update consumption progress (episode, chapter, page, percentage)")]
    Progress {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(help = "Current position (e.g. 24 or 520)")]
        position: f64,
        #[arg(short = 't', long, help = "Position type: episode, chapter, page, minute, percentage, custom")]
        kind: Option<String>,
        #[arg(long, help = "Total positions (e.g. 24 episodes total)")]
        total: Option<f64>,
        #[arg(short, long, help = "Custom unit (e.g. 集, 话, 页, %)")]
        unit: Option<String>,
    },
    #[command(about = "Inspect full personal record and digital footprint for a work")]
    Show {
        #[arg(help = "Work Entity ID")]
        id: String,
    },
    #[command(about = "Link a work to an asset or memory")]
    Relate {
        #[arg(help = "Work Entity ID")]
        work_id: String,
        #[arg(help = "Target Item ID (Asset ID or Memory ID)")]
        target_id: String,
        #[arg(short, long, default_value = "referenced_by", help = "Relation descriptor (attaches, referenced_by, created_by, etc.)")]
        relation: String,
    },
    #[command(about = "Ensure a local directory asset and link it to a work")]
    LinkDir {
        #[arg(help = "Work Entity ID")]
        work_id: String,
        #[arg(help = "Filesystem directory path")]
        path: PathBuf,
    },
    #[command(about = "Relocate a work's directory asset to a new filesystem path")]
    RelocateDir {
        #[arg(help = "Work Entity ID")]
        work_id: String,
        #[arg(help = "Old Asset ID to replace")]
        old_asset_id: String,
        #[arg(help = "New directory path")]
        new_path: PathBuf,
    },
    #[command(about = "Validate integrity and invariants of a work entity")]
    Check {
        #[arg(help = "Work Entity ID")]
        id: String,
    },
    #[command(about = "Repair integrity violations of a work entity using a deterministic plan")]
    Repair {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(long, help = "Deterministic Plan ID generated by preview")]
        plan: String,
    },
    #[command(about = "Complete a work and atomically record a footprint/experience")]
    Complete {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(long, help = "Occurrence date: 'unknown', 'YYYY', 'YYYY-MM', 'YYYY-MM-DD', or RFC3339")]
        date: Option<String>,
        #[arg(short, long, help = "Brief note or reflection")]
        note: Option<String>,
        #[arg(long, help = "Title of the experience (default: auto)")]
        title: Option<String>,
        #[arg(long, help = "Platform (PC, PS5, Switch, Steam, Emulator, etc.)")]
        platform: Option<String>,
        #[arg(long, help = "Environment / emulator / notes")]
        environment: Option<String>,
    },
    #[command(about = "Auto-match and download missing covers for game works")]
    MatchCovers,
    #[command(about = "Download from URL or import a local image file as a work's cover")]
    SetCover {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(long, help = "Remote image URL")]
        url: Option<String>,
        #[arg(long, help = "Local image file path")]
        file: Option<PathBuf>,
    },
    #[command(about = "Refresh Steam titles and achievement cache for PC game works")]
    RefreshPcMeta,
    #[command(about = "Merge a duplicate same-platform work into a target work")]
    Merge {
        #[arg(help = "Target Work Entity ID to keep")]
        keep_id: String,
        #[arg(help = "Duplicate Work Entity ID to merge and remove")]
        drop_id: String,
    },
    #[command(about = "Rename a work entity title")]
    Rename {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(help = "New title")]
        title: String,
    },
    #[command(about = "Update PC Steam AppID, executable path, or save path (preserving omitted fields)")]
    SetPcConfig {
        #[arg(help = "Work Entity ID")]
        id: String,
        #[arg(long, help = "Steam AppID")]
        appid: Option<String>,
        #[arg(long, help = "Game executable path")]
        exe: Option<String>,
        #[arg(long, help = "Save file path")]
        save: Option<String>,
    },
    #[command(about = "Import enriched manga records from a JSON file")]
    ImportMangaJson {
        #[arg(help = "Path to enriched manga JSON file")]
        file: PathBuf,
        #[arg(long, help = "Preview import actions without modifying the vault")]
        dry_run: bool,
    },
    #[command(about = "Apply in-place manga metadata, external links, and cover patches from a JSON file")]
    EnrichMangaJson {
        #[arg(help = "Path to manga enrichment patch JSON file")]
        file: PathBuf,
        #[arg(long, help = "Preview enrichment patches without modifying the vault")]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum ExperienceCommands {
    #[command(about = "List experiences / footprints")]
    List {
        #[arg(short, long, help = "Filter by work/entity ID")]
        work: Option<String>,
        #[arg(short, long, help = "Filter by event type (completed, started, replayed, etc.)")]
        event: Option<String>,
        #[arg(long, help = "Limit results")]
        limit: Option<usize>,
    },
    #[command(about = "Add a personal experience / footprint")]
    Add {
        #[arg(short, long, help = "Target Work / Entity ID")]
        work: String,
        #[arg(short, long, default_value = "completed", help = "Event type (completed, started, replayed, milestone, published, created, reflection)")]
        event: String,
        #[arg(short, long, help = "Experience title")]
        title: Option<String>,
        #[arg(long, help = "Occurrence date: 'unknown', 'YYYY', 'YYYY-MM', 'YYYY-MM-DD', or RFC3339")]
        date: Option<String>,
        #[arg(short, long, help = "Brief reflection or note")]
        note: Option<String>,
        #[arg(long, help = "Platform")]
        platform: Option<String>,
        #[arg(long, help = "Environment")]
        environment: Option<String>,
    },
    #[command(about = "Show experience details")]
    Show {
        #[arg(help = "Experience ID")]
        id: String,
    },
    #[command(about = "Archive an experience entry (hide from timeline)")]
    Archive {
        #[arg(help = "Experience ID")]
        id: String,
    },
}

fn parse_cli_date(raw: Option<String>) -> (String, Option<String>) {
    match raw {
        None => ("unknown".to_string(), None),
        Some(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
                ("unknown".to_string(), None)
            } else if trimmed.len() == 4 && trimmed.chars().all(|c| c.is_ascii_digit()) {
                ("year".to_string(), Some(trimmed.to_string()))
            } else if trimmed.len() == 7 && trimmed.contains('-') {
                ("month".to_string(), Some(trimmed.to_string()))
            } else if trimmed.len() == 10 && trimmed.matches('-').count() == 2 {
                ("day".to_string(), Some(trimmed.to_string()))
            } else {
                ("instant".to_string(), Some(trimmed.to_string()))
            }
        }
    }
}

#[derive(Subcommand)]
enum RefCommands {
    #[command(about = "List external references")]
    List {
        #[arg(short, long, help = "Filter by entity ID")]
        entity_id: Option<String>,
    },
    #[command(about = "Add an external reference")]
    Add {
        #[arg(short, long, help = "Provider (github, bilibili, steam, website, document)")]
        provider: String,
        #[arg(short, long, help = "Target URL")]
        url: String,
        #[arg(short, long, help = "Display title")]
        title: Option<String>,
        #[arg(short, long, help = "Associated Entity ID")]
        entity_id: Option<String>,
        #[arg(long, help = "Mark this reference as primary entry point")]
        primary: bool,
    },
    #[command(about = "Set an external reference as primary for its entity")]
    Primary {
        #[arg(help = "Work Entity ID")]
        entity_id: String,
        #[arg(help = "Reference ID to mark as primary")]
        reference_id: String,
    },
    #[command(about = "Delete an external reference by ID")]
    Delete {
        #[arg(help = "Reference ID")]
        id: String,
    },
}

#[derive(Args)]
struct TimelineArgs {
    #[arg(short, long, help = "Filter by type: asset | entity | memory | experience")]
    item_type: Option<String>,
    #[arg(short, long, help = "Timeline track: personal (default) | system | all")]
    track: Option<String>,
    #[arg(short, long, default_value_t = 30, help = "Max items to display")]
    limit: usize,
}

#[derive(Args)]
struct BackupArgs {
    #[arg(short, long, help = "Export backup package to destination directory")]
    export: Option<PathBuf>,

    #[arg(short, long, help = "Restore vault database from backup directory")]
    restore: Option<PathBuf>,
}

#[derive(Args)]
struct DoctorArgs {
    #[arg(short, long, help = "Mark missing files and run SQLite VACUUM compaction")]
    clean: bool,
}

#[derive(Subcommand)]
enum BangumiCommands {
    #[command(about = "Show Bangumi sync configuration status and vault binding counts")]
    Status,
    #[command(about = "Save and verify Bangumi Personal Access Token locally in .looma/bangumi_sync.json")]
    Login {
        #[arg(long, help = "Bangumi Personal Access Token (prefer --token-env for shell safety)")]
        token: Option<String>,
        #[arg(long, help = "Environment variable name holding Bangumi Personal Access Token")]
        token_env: Option<String>,
        #[arg(long, default_value = "nsfw-private", help = "Privacy policy: nsfw-private | all-private | all-public")]
        privacy: String,
        #[arg(long, default_value = "conservative", help = "Conflict policy: conservative | prefer-remote | prefer-local")]
        policy: String,
    },
    #[command(about = "Disconnect local Bangumi token config")]
    Logout,
    #[command(about = "Preview sync diff between Looma vault and Bangumi without making writes")]
    Preview {
        #[arg(long, help = "Only include manga")]
        manga_only: bool,
        #[arg(long, help = "Only include games")]
        games_only: bool,
        #[arg(long, help = "Only include anime")]
        anime_only: bool,
    },
    #[command(about = "Execute Bangumi synchronization")]
    Sync {
        #[arg(long, default_value = "bidirectional", help = "Sync mode: bidirectional | push-only | pull-only")]
        mode: String,
        #[arg(long, help = "Only sync manga")]
        manga_only: bool,
        #[arg(long, help = "Only sync games")]
        games_only: bool,
        #[arg(long, help = "Only sync anime")]
        anime_only: bool,
    },
    #[command(about = "Bind verified Bangumi subject IDs to local works from a JSON array file")]
    BindJson {
        #[arg(help = "Path to JSON array of {work_id, subject_id, title, subject_type, nsfw}")]
        file: PathBuf,
    },
}

fn resolve_bangumi_scope(
    manga_only: bool,
    games_only: bool,
    anime_only: bool,
) -> (Option<bool>, Option<bool>, Option<bool>) {
    if manga_only || games_only || anime_only {
        (Some(manga_only), Some(games_only), Some(anime_only))
    } else {
        (None, None, None)
    }
}

fn resolve_default_vault_path(custom: Option<PathBuf>) -> PathBuf {
    if let Some(p) = custom {
        return p;
    }
    if let Some(proj_dirs) = ProjectDirs::from("com", "looma", "Looma") {
        let data_dir = proj_dirs.data_dir();
        std::fs::create_dir_all(data_dir).ok();
        data_dir.to_path_buf()
    } else {
        PathBuf::from("./looma_vault")
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let vault_path = resolve_default_vault_path(cli.vault);

    // Mcp command does not print headers so that stdio remains clean for JSON-RPC
    if let Commands::Mcp = cli.command {
        let db = LoomaDb::open(&vault_path)?;
        let core = LoomaCore::new(Arc::new(db));
        let server = McpServer::new(core);
        server.run_stdio()?;
        return Ok(());
    }

    println!("======================================================");
    println!("  Looma Digital Vault CLI (v0.2.0 - Core Facade)      ");
    println!("  Vault Root: {}", vault_path.display());
    println!("======================================================\n");

    let db = LoomaDb::open(&vault_path)?;
    let core = LoomaCore::new(Arc::new(db)).with_scan_engine(Arc::new(Scanner));

    match cli.command {
        Commands::Status => {
            let info = core.get_vault_info()?;
            let stats = core.get_vault_stats()?;
            println!("Vault Name:       {}", info.name);
            println!("Architecture:     v{}", info.version);
            println!("Database:         {}", info.database_path.display());
            println!("Indexed Assets:   {}", stats.total_assets);
            println!("Typed Entities:   {}", stats.total_entities);
            println!("Memories Count:   {}", stats.total_memories);
            println!("Collections:      {}", stats.total_collections);
            println!("Database Size:    {:.2} MB", stats.database_size_bytes as f64 / (1024.0 * 1024.0));
        }

        Commands::Scan(args) => {
            println!("Scanning directory: {}", args.path.display());
            println!("Compute SHA-256:    {}", args.hash);
            let options = ScanOptions {
                compute_hash: args.hash,
                ..Default::default()
            };
            let summary = core.scan_directory(
                &args.path,
                Some(options),
                Some(|prog: looma_core::models::ScanProgress| {
                    print!(
                        "\rDiscovered: {} | New: {} | Modified: {} | Unchanged: {}",
                        prog.total_discovered,
                        prog.new_assets,
                        prog.modified_assets,
                        prog.unchanged_assets
                    );
                    std::io::Write::flush(&mut std::io::stdout()).ok();
                }),
            )?;
            println!();
            println!("\nScan Summary:");
            println!("  Total files:     {}", summary.total_scanned);
            println!("  New indexed:     {}", summary.new_assets);
            println!("  Updated:         {}", summary.modified_assets);
            println!("  Unchanged:       {}", summary.unchanged_assets);
            println!("  Missing/deleted: {}", summary.missing_assets);
            println!("  Suppressed:      {}", summary.suppressed_assets);
        }

        Commands::Search(args) => {
            let kind = args.kind.and_then(|k| serde_json::from_str(&format!("\"{}\"", k)).ok());
            let filter = AssetFilter {
                search_query: Some(args.query.clone()),
                kind,
                limit: Some(25),
                ..Default::default()
            };
            let assets = core.query_assets(&filter)?;
            println!("Found {} assets matching '{}':\n", assets.len(), args.query);
            for a in assets {
                let name = a.path.as_deref().unwrap_or(&a.id);
                println!("  [{:?}] {} (ID: {})", a.kind, name, a.id);
            }
        }

        Commands::Asset { action } => match action {
            AssetCommands::List { kind, limit } => {
                let kind_enum = kind.and_then(|k| serde_json::from_str(&format!("\"{}\"", k)).ok());
                let filter = AssetFilter {
                    kind: kind_enum,
                    limit: Some(limit),
                    ..Default::default()
                };
                let assets = core.query_assets(&filter)?;
                println!("Indexed Assets (showing up to {}):\n", limit);
                for a in assets {
                    let name = a.path.as_deref().unwrap_or(&a.id);
                    println!("  - [{:?}] {}", a.kind, name);
                }
            }
            AssetCommands::Get { id } => {
                if let Some(a) = core.get_asset(&id)? {
                    println!("{}", serde_json::to_string_pretty(&a)?);
                } else {
                    println!("Asset not found: {}", id);
                }
            }
            AssetCommands::Delete { id } => {
                let deleted = core.delete_asset("cli", &id)?;
                if deleted {
                    println!("Asset deleted: {}", id);
                } else {
                    println!("Asset not found: {}", id);
                }
            }
        },

        Commands::Entity { action } => match action {
            EntityCommands::List { entity_type } => {
                let filter = EntityFilter {
                    entity_type,
                    ..Default::default()
                };
                let entities = core.list_entities(&filter)?;
                println!("Entity Concepts ({}):\n", entities.len());
                for e in entities {
                    println!("  * [{}] {} (ID: {})", e.entity_type, e.title, e.id);
                    if let Some(d) = e.description {
                        println!("    {}", d);
                    }
                }
            }
            EntityCommands::Get { id } => {
                if let Some(e) = core.get_entity(&id)? {
                    println!("{}", serde_json::to_string_pretty(&e)?);
                } else {
                    println!("Entity not found: {}", id);
                }
            }
            EntityCommands::Create { title, entity_type, desc } => {
                let entity = Entity {
                    id: format!("ent_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                    entity_type,
                    title: title.clone(),
                    description: desc,
                    properties: json!({}),
                    created_at: Utc::now(),
                    updated_at: Utc::now(),
                };
                core.create_entity("cli", &entity)?;
                println!("Created entity: {} (ID: {})", title, entity.id);
            }
            EntityCommands::Delete { id } => {
                let deleted = core.delete_entity("cli", &id)?;
                if deleted {
                    println!("Entity deleted: {}", id);
                } else {
                    println!("Entity not found: {}", id);
                }
            }
        },

        Commands::Work { action } => match action {
            WorkCommands::List { kind, status } => {
                let works = core.list_works(kind.as_deref(), status.as_deref())?;
                println!("Personal Records & Works ({}):\n", works.len());
                for w in works {
                    let meta = w.as_work_metadata();
                    let st = meta.as_ref().map(|m| m.status.as_str()).unwrap_or("unknown");
                    let prog_str = meta.as_ref().and_then(|m| m.progress.as_ref()).map(|p| {
                        let u = p.unit.as_deref().unwrap_or(p.position_type.as_str());
                        if let Some(t) = p.total_positions {
                            format!(" [{:.0}/{:.0} {}]", p.position, t, u)
                        } else {
                            format!(" [{:.0} {}]", p.position, u)
                        }
                    }).unwrap_or_default();
                    println!("  * [{:^10}] [{:^11}]{} {} (ID: {})", w.entity_type, st, prog_str, w.title, w.id);
                    if let Some(d) = &w.description {
                        println!("      {}", d);
                    }
                }
            }
            WorkCommands::Create { title, kind, status, orig, desc, aliases } => {
                let work_type = WorkType::parse(&kind);
                let record_status = RecordStatus::parse(&status);
                let mut work = core.create_work("cli", &title, work_type, record_status, orig, desc)?;
                if !aliases.is_empty() {
                    work = core.update_work_aliases("cli", &work.id, aliases)?;
                }
                println!("Registered new work: {} [{}] ({}) ID: {}", title, work_type.as_str(), record_status.as_str(), work.id);
            }
            WorkCommands::Alias { id, alias } => {
                let entity = core.get_entity(&id)?
                    .ok_or_else(|| looma_core::LoomaError::NotFound(format!("Work entity not found: {id}")))?;
                let mut existing_aliases = entity.as_work_metadata().map(|m| m.aliases).unwrap_or_default();
                if !existing_aliases.contains(&alias) {
                    existing_aliases.push(alias.clone());
                }
                let updated = core.update_work_aliases("cli", &id, existing_aliases)?;
                let aliases_now = updated.as_work_metadata().map(|m| m.aliases).unwrap_or_default();
                println!("Updated aliases for {}: {:?}", updated.title, aliases_now);
            }
            WorkCommands::Status { id, status } => {
                let record_status = RecordStatus::parse(&status);
                let updated = core.update_work_status("cli", &id, record_status)?;
                println!("Updated work status: {} -> [{}]", updated.title, record_status.as_str());
            }
            WorkCommands::Progress { id, position, kind, total, unit } => {
                let p_type = kind.map(|k| ProgressPositionType::parse(&k));
                let updated = core.update_work_progress("cli", &id, position, p_type, total, unit)?;
                let meta = updated.as_work_metadata();
                let prog_display = meta.and_then(|m| m.progress).map(|p| {
                    let u = p.unit.as_deref().unwrap_or(p.position_type.as_str());
                    if let Some(t) = p.total_positions {
                        format!("{:.0}/{:.0} {}", p.position, t, u)
                    } else {
                        format!("{:.0} {}", p.position, u)
                    }
                }).unwrap_or_else(|| format!("{position}"));
                println!("Updated work progress: {} -> [{}]", updated.title, prog_display);
            }
            WorkCommands::Show { id } => {
                if let Some(summary) = core.get_work_summary(&id)? {
                    let w = &summary.entity;
                    let meta = summary.work_metadata.as_ref();
                    let st = meta.map(|m| m.status.as_str()).unwrap_or("unknown");
                    println!("======================================================");
                    println!("  Work: {} [{}]", w.title, w.entity_type);
                    println!("  ID:     {}", w.id);
                    println!("  Status: {}", st);
                    if let Some(m) = meta {
                        if !m.aliases.is_empty() {
                            println!("  Aliases: {}", m.aliases.join(", "));
                        }
                        if let Some(p) = &m.progress {
                            let u = p.unit.as_deref().unwrap_or(p.position_type.as_str());
                            if let Some(t) = p.total_positions {
                                println!("  Progress: {:.0} / {:.0} {} ({})", p.position, t, u, p.position_type.as_str());
                            } else {
                                println!("  Progress: {:.0} {} ({})", p.position, u, p.position_type.as_str());
                            }
                        }
                        if let Some(orig) = &m.original_title {
                            println!("  Native: {}", orig);
                        }
                    }
                    if let Some(d) = &w.description {
                        println!("  Description: {}", d);
                    }
                    println!("------------------------------------------------------");
                    println!("  Linked Assets ({})", summary.linked_assets.len());
                    for a in &summary.linked_assets {
                        let path = a.path.as_deref().unwrap_or(&a.id);
                        println!("    - [{:?}] {}", a.kind, path);
                    }
                    println!("  Linked Memories ({})", summary.linked_memories.len());
                    for m in &summary.linked_memories {
                        println!("    - [{}] {}", m.recorded_at.format("%Y-%m-%d"), m.title);
                    }
                    println!("  Linked Collections ({})", summary.linked_collections.len());
                    for c in &summary.linked_collections {
                        println!("    - # {}", c.title);
                    }
                    println!("  External References ({})", summary.external_references.len());
                    for r in &summary.external_references {
                        let primary_tag = if r.is_primary() { " [PRIMARY]" } else { "" };
                        println!("    - [{}] {}{} -> {}", r.provider, r.title, primary_tag, r.url);
                    }
                    println!("  Personal Footprints / Experiences ({})", summary.experiences.len());
                    for exp in &summary.experiences {
                        let date_str = exp.occurred_value.as_deref().unwrap_or("时间待补充 (unknown)");
                        let title_str = exp.title.as_deref().unwrap_or(exp.event_type.as_str());
                        println!("    - [{}] {} | {} ({})", exp.event_type, title_str, date_str, exp.id);
                        if let Some(note) = &exp.note {
                            println!("        Note: {}", note);
                        }
                    }
                    println!("======================================================");
                } else {
                    println!("Work not found: {}", id);
                }
            }
            WorkCommands::Relate { work_id, target_id, relation } => {
                if target_id.starts_with("mem_") {
                    let rel = core.link_work_memory("cli", &work_id, &target_id)?;
                    println!("Linked work {} <-> memory {} with [{}] (Rel ID: {})", work_id, target_id, rel.relation_type, rel.id);
                } else {
                    let rel = core.link_work_asset("cli", &work_id, &target_id, Some(&relation))?;
                    println!("Linked work {} <-> asset {} with [{}] (Rel ID: {})", work_id, target_id, rel.relation_type, rel.id);
                }
            }
            WorkCommands::LinkDir { work_id, path } => {
                let path_str = path.to_string_lossy();
                let (asset, rel) = core.link_work_directory("cli", &work_id, &path_str)?;
                println!("Successfully linked directory asset:");
                println!("  Asset ID: {}", asset.id);
                println!("  Path:     {}", asset.path.unwrap_or_default());
                println!("  Relation: {} [{}]", rel.id, rel.relation_type);
            }
            WorkCommands::RelocateDir { work_id, old_asset_id, new_path } => {
                let path_str = new_path.to_string_lossy();
                let (asset, rel) = core.relocate_work_directory("cli", &work_id, &old_asset_id, &path_str)?;
                println!("Successfully relocated work directory asset:");
                println!("  Work ID:      {}", work_id);
                println!("  Old Asset ID: {}", old_asset_id);
                println!("  New Asset ID: {}", asset.id);
                println!("  New Path:     {}", asset.path.unwrap_or_default());
                println!("  New Relation: {} [{}]", rel.id, rel.relation_type);
            }
            WorkCommands::Check { id } => {
                let report = core.validate_work_integrity(&id)?;
                if report.valid {
                    println!("Work Integrity: PASS\n");
                    println!("Checked:");
                    println!("  Relations:  {}", report.checked_relations);
                    println!("  References: {}", report.checked_references);
                    println!("  Assets:     {}", report.checked_assets);
                    println!("\nNo violations found.");
                } else {
                    println!("Work Integrity: FAIL\n");
                    for v in &report.violations {
                        println!("[{}]", v.code.as_str());
                        println!("{}\n", v.message);
                    }
                    std::process::exit(1);
                }
            }
            WorkCommands::Repair { id, plan } => {
                let preview = core.preview_work_integrity_repair(&id)?;
                if !preview.repairable || preview.operations.is_empty() {
                    println!("Work Integrity Repair: NO-OP\n");
                    println!("No repairable violations found.");
                    return Ok(());
                }

                match core.repair_work_integrity("cli", &id, &plan) {
                    Ok(report) => {
                        if report.valid {
                            println!("Work Integrity Repair: PASS\n");
                            println!("Plan: {}\n", plan);
                            println!("Applied operations: {}\n", preview.operations.len());
                            println!("Final Integrity: PASS");
                        } else {
                            println!("Work Integrity Repair: FAILED\n");
                            println!("Transaction rolled back.");
                            std::process::exit(1);
                        }
                    }
                    Err(LoomaError::Conflict(msg)) => {
                        println!("Work Integrity Repair: CONFLICT\n");
                        println!("{}\n", msg);
                        std::process::exit(2);
                    }
                    Err(e) => {
                        println!("Work Integrity Repair: FAILED\n");
                        println!("Transaction rolled back: {}\n", e);
                        std::process::exit(1);
                    }
                }
            }
            WorkCommands::Complete { id, date, note, title, platform, environment } => {
                let (precision, val) = parse_cli_date(date);
                let mut ctx = serde_json::Map::new();
                if let Some(p) = platform {
                    ctx.insert("platform".to_string(), json!(p));
                }
                if let Some(env) = environment {
                    ctx.insert("environment".to_string(), json!(env));
                }

                let mut exp = ExperienceEntry::new(&id, experience_events::COMPLETED);
                exp.title = title;
                exp.note = note;
                exp.occurred_precision = precision;
                exp.occurred_value = val;
                exp.context_json = Value::Object(ctx);

                let (updated_work, created_exp) = core.complete_work_and_record_experience(
                    "cli",
                    &id,
                    exp,
                    &[],
                    None,
                )?;

                println!("Completed work: {} [{}]", updated_work.title, updated_work.id);
                let date_str = created_exp.occurred_value.as_deref().unwrap_or("时间未填写 (unknown)");
                println!("Footprint recorded: {} | {} ({}) ID: {}",
                    created_exp.title.as_deref().unwrap_or("完成首次通关"),
                    date_str,
                    created_exp.occurred_precision,
                    created_exp.id
                );
            }
            WorkCommands::MatchCovers => {
                let res = core.batch_auto_match_game_covers_with_progress("cli", |prog| {
                    println!(
                        "[{}/{}] {} (matched={}, failed={})",
                        prog.current, prog.total, prog.title, prog.matched_count, prog.failed_count
                    );
                })?;
                println!(
                    "Cover match done: matched={}, skipped={}, failed={}",
                    res.matched_count, res.skipped_count, res.failed_count
                );
            }
            WorkCommands::SetCover { id, url, file } => {
                if let Some(u) = url {
                    let asset = core.download_and_set_work_cover("cli", &id, &u, true)?;
                    println!("Set cover for {} from URL -> Asset {}", id, asset.id);
                } else if let Some(f) = file {
                    let asset = core.set_work_cover_from_file("cli", &id, &f, true)?;
                    println!("Set cover for {} from file -> Asset {}", id, asset.id);
                } else {
                    return Err(Box::new(LoomaError::Validation("Specify --url or --file".to_string())));
                }
            }
            WorkCommands::RefreshPcMeta => {
                let cache_dir = core.steam_achievement_cache_dir()?;
                let works = core.list_works(Some("game"), None)?;
                let mut renamed = 0usize;
                let mut cached = 0usize;
                for mut w in works {
                    let appid = match w.as_work_metadata().and_then(|m| m.type_metadata) {
                        Some(TypeSpecificMetadata::Game(g)) => g.steam_appid,
                        _ => None,
                    };
                    let Some(appid) = appid else { continue };
                    let schema = looma_core::pc_offline::get_or_fetch_steam_schema(&cache_dir, &appid, true);
                    if let Some(sc) = schema {
                        cached += 1;
                        if w.title.starts_with("Steam Game ") {
                            if let Some(ref gn) = sc.game_name {
                                if !gn.trim().is_empty() {
                                    println!("Renaming work {} ({}) -> {}", w.id, w.title, gn);
                                    w.title = gn.trim().to_string();
                                    w.updated_at = Utc::now();
                                    core.update_entity("cli", &w)?;
                                    renamed += 1;
                                }
                            }
                        }
                    }
                    if let Some(status) = core.get_work_achievements(&w.id, true)? {
                        let total = (status.total_count > 0).then_some(status.total_count);
                        core.record_unlocked_achievement_for_appid(
                            "cli",
                            &appid,
                            status.unlocked_count,
                            total,
                            &status.sources,
                        )?;
                        println!(
                            "Refreshed achievements for {} [AppID {}]: {}/{}",
                            status.game_name.as_deref().unwrap_or(&w.title),
                            appid,
                            status.unlocked_count,
                            status.total_count
                        );
                    }
                }
                println!("RefreshPcMeta complete: schemas={}, renamed={}", cached, renamed);
            }
            WorkCommands::Merge { keep_id, drop_id } => {
                let merged = core.merge_same_platform_works("cli", &keep_id, &drop_id)?;
                println!("Merged {} into {} ({})", drop_id, merged.id, merged.title);
            }
            WorkCommands::Rename { id, title } => {
                let mut entity = core.get_entity(&id)?
                    .ok_or_else(|| Box::new(LoomaError::NotFound(format!("Work entity not found: {id}"))))?;
                let old_title = entity.title.clone();
                entity.title = title.trim().to_string();
                entity.updated_at = Utc::now();
                core.update_entity("cli", &entity)?;
                println!("Renamed {} : {} -> {}", id, old_title, entity.title);
            }
            WorkCommands::SetPcConfig { id, appid, exe, save } => {
                let entity = core.get_entity(&id)?
                    .ok_or_else(|| Box::new(LoomaError::NotFound(format!("Work entity not found: {id}"))))?;
                let existing = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
                    Some(TypeSpecificMetadata::Game(g)) => g,
                    _ => GameSpecificMeta::default(),
                };
                let final_appid = appid.or(existing.steam_appid);
                let final_exe = exe.or(existing.executable_path);
                let final_save = save.or(existing.save_path);
                let updated = core.update_work_pc_config("cli", &id, final_appid, final_exe, final_save)?;
                println!("Updated PC config for {} ({})", updated.id, updated.title);
            }
            WorkCommands::ImportMangaJson { file, dry_run } => {
                #[derive(serde::Deserialize)]
                struct MangaImportExtRef {
                    provider: String,
                    title: String,
                    url: String,
                    #[serde(default)]
                    description: Option<String>,
                    #[serde(default)]
                    is_primary: bool,
                }
                fn default_manga_status() -> String {
                    "planned".to_string()
                }
                #[derive(serde::Deserialize)]
                struct MangaImportRecord {
                    title: String,
                    #[serde(default)]
                    original_title: Option<String>,
                    #[serde(default)]
                    aliases: Vec<String>,
                    #[serde(default = "default_manga_status")]
                    status: String,
                    #[serde(default)]
                    description: Option<String>,
                    #[serde(default)]
                    progress_position: Option<f64>,
                    #[serde(default)]
                    progress_unit: Option<String>,
                    #[serde(default)]
                    progress_total: Option<f64>,
                    #[serde(default)]
                    author: Option<String>,
                    #[serde(default)]
                    magazine: Option<String>,
                    #[serde(default)]
                    total_chapters: Option<u32>,
                    #[serde(default)]
                    total_volumes: Option<u32>,
                    #[serde(default)]
                    external_refs: Vec<MangaImportExtRef>,
                    #[serde(default)]
                    cover_file: Option<String>,
                }

                let raw = std::fs::read_to_string(&file)?;
                let records: Vec<MangaImportRecord> = serde_json::from_str(&raw)?;
                let existing_manga = core.list_works(Some("manga"), None)?;
                let mut existing_keys = std::collections::HashSet::new();
                let mut existing_manga_ids = std::collections::HashSet::new();
                for w in &existing_manga {
                    existing_manga_ids.insert(w.id.clone());
                    existing_keys.insert(w.title.trim().to_lowercase());
                    if let Some(meta) = w.as_work_metadata() {
                        for al in &meta.aliases {
                            let t = al.trim().to_lowercase();
                            if !t.is_empty() {
                                existing_keys.insert(t);
                            }
                        }
                    }
                }
                let mut existing_hikari_urls = std::collections::HashSet::new();
                for r in core.list_external_references(None)? {
                    if r.provider == "hikarinagi"
                        && r.entity_id
                            .as_ref()
                            .map_or(false, |eid| existing_manga_ids.contains(eid))
                    {
                        existing_hikari_urls.insert(r.url.trim().to_string());
                    }
                }

                let mut created = 0usize;
                let mut skipped = 0usize;
                let mut covers_attached = 0usize;
                let mut external_refs_added = 0usize;
                let mut errors = 0usize;

                for rec in &records {
                    let title_trimmed = rec.title.trim();
                    if title_trimmed.is_empty() {
                        skipped += 1;
                        continue;
                    }
                    let title_key = title_trimmed.to_lowercase();
                    let hikari_hit = rec.external_refs.iter().any(|r| {
                        r.provider == "hikarinagi" && existing_hikari_urls.contains(r.url.trim())
                    });
                    if existing_keys.contains(&title_key) || hikari_hit {
                        skipped += 1;
                        continue;
                    }

                    if dry_run {
                        created += 1;
                        external_refs_added += rec.external_refs.len();
                        if rec.cover_file.as_ref().map_or(false, |p| std::path::Path::new(p).is_file()) {
                            covers_attached += 1;
                        }
                        continue;
                    }

                    let status_enum = RecordStatus::parse(&rec.status);
                    let orig_clean = rec
                        .original_title
                        .as_ref()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let desc_clean = rec
                        .description
                        .as_ref()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());

                    let entity = match core.create_work(
                        "cli",
                        title_trimmed,
                        WorkType::Manga,
                        status_enum,
                        orig_clean,
                        desc_clean,
                    ) {
                        Ok(e) => e,
                        Err(e) => {
                            eprintln!("WARN create_work failed for '{}': {}", title_trimmed, e);
                            errors += 1;
                            continue;
                        }
                    };
                    created += 1;
                    existing_keys.insert(title_key);

                    let mut clean_aliases = Vec::new();
                    for al in &rec.aliases {
                        let t = al.trim().to_string();
                        if !t.is_empty()
                            && !t.eq_ignore_ascii_case(title_trimmed)
                            && !clean_aliases.iter().any(|x: &String| x.eq_ignore_ascii_case(&t))
                        {
                            clean_aliases.push(t);
                        }
                    }
                    if !clean_aliases.is_empty() {
                        if let Err(e) = core.update_work_aliases("cli", &entity.id, clean_aliases) {
                            eprintln!("WARN update_work_aliases failed for '{}': {}", title_trimmed, e);
                            errors += 1;
                        }
                    }

                    if rec.author.is_some()
                        || rec.magazine.is_some()
                        || rec.total_chapters.is_some()
                        || rec.total_volumes.is_some()
                    {
                        let meta = TypeSpecificMetadata::Manga(MangaSpecificMeta {
                            author: rec.author.clone(),
                            magazine: rec.magazine.clone(),
                            total_chapters: rec.total_chapters,
                            total_volumes: rec.total_volumes,
                        });
                        if let Err(e) = core.update_work_type_metadata("cli", &entity.id, Some(meta)) {
                            eprintln!("WARN update_work_type_metadata failed for '{}': {}", title_trimmed, e);
                            errors += 1;
                        }
                    }

                    if rec.progress_position.is_some() || rec.progress_total.is_some() {
                        let unit = rec.progress_unit.clone().unwrap_or_else(|| "话".to_string());
                        let pos_type = if unit == "卷" {
                            ProgressPositionType::Custom("volume".to_string())
                        } else {
                            ProgressPositionType::Chapter
                        };
                        let pos = rec.progress_position.unwrap_or(0.0);
                        if let Err(e) = core.update_work_progress(
                            "cli",
                            &entity.id,
                            pos,
                            Some(pos_type),
                            rec.progress_total,
                            Some(unit),
                        ) {
                            eprintln!("WARN update_work_progress failed for '{}': {}", title_trimmed, e);
                            errors += 1;
                        }
                    }

                    let mut primary_ref_id: Option<String> = None;
                    let mut first_ref_id: Option<String> = None;
                    for er in &rec.external_refs {
                        let ref_id = format!("ref_{}", &uuid::Uuid::new_v4().to_string()[..8]);
                        let now = Utc::now();
                        let ext_ref = ExternalReference {
                            id: ref_id.clone(),
                            entity_id: Some(entity.id.clone()),
                            provider: er.provider.clone(),
                            title: er.title.clone(),
                            url: er.url.clone(),
                            description: er.description.clone(),
                            metadata: json!({}),
                            created_at: now,
                            updated_at: now,
                        };
                        match core.create_external_reference("cli", &ext_ref) {
                            Ok(()) => {
                                external_refs_added += 1;
                                if first_ref_id.is_none() {
                                    first_ref_id = Some(ref_id.clone());
                                }
                                if er.is_primary && primary_ref_id.is_none() {
                                    primary_ref_id = Some(ref_id);
                                }
                                if er.provider == "hikarinagi" {
                                    existing_hikari_urls.insert(er.url.trim().to_string());
                                }
                            }
                            Err(e) => {
                                eprintln!("WARN create_external_reference failed for '{}': {}", title_trimmed, e);
                                errors += 1;
                            }
                        }
                    }
                    if let Some(pid) = primary_ref_id.or(first_ref_id) {
                        let _ = core.set_primary_external_reference("cli", &entity.id, &pid);
                    }

                    if let Some(ref cover_path_str) = rec.cover_file {
                        let cp = std::path::Path::new(cover_path_str);
                        if cp.is_file() {
                            match core.set_work_cover_from_file("cli", &entity.id, cp, false) {
                                Ok(_) => covers_attached += 1,
                                Err(e) => {
                                    eprintln!("WARN cover attach failed for '{}' ({}): {}", title_trimmed, cover_path_str, e);
                                    errors += 1;
                                }
                            }
                        }
                    }
                }

                println!(
                    "ImportMangaJson ({}) summary: created={}, skipped={}, covers_attached={}, external_refs_added={}, errors={}",
                    if dry_run { "DRY-RUN" } else { "COMMIT" },
                    created,
                    skipped,
                    covers_attached,
                    external_refs_added,
                    errors
                );
            }
            WorkCommands::EnrichMangaJson { file, dry_run } => {
                #[derive(serde::Deserialize)]
                struct MangaPatchExtRef {
                    provider: String,
                    title: String,
                    url: String,
                    #[serde(default)]
                    description: Option<String>,
                    #[serde(default)]
                    is_primary: bool,
                }
                #[derive(serde::Deserialize)]
                struct MangaEnrichPatch {
                    work_id: String,
                    #[serde(default)]
                    new_title: Option<String>,
                    #[serde(default)]
                    original_title: Option<String>,
                    #[serde(default)]
                    aliases: Vec<String>,
                    #[serde(default)]
                    author: Option<String>,
                    #[serde(default)]
                    magazine: Option<String>,
                    #[serde(default)]
                    total_chapters: Option<u32>,
                    #[serde(default)]
                    total_volumes: Option<u32>,
                    #[serde(default)]
                    external_refs: Vec<MangaPatchExtRef>,
                    #[serde(default)]
                    cover_file: Option<String>,
                }

                let raw = std::fs::read_to_string(&file)?;
                let patches: Vec<MangaEnrichPatch> = serde_json::from_str(&raw)?;
                let mut updated = 0usize;
                let mut renamed = 0usize;
                let mut covers_attached = 0usize;
                let mut external_refs_added = 0usize;
                let mut errors = 0usize;

                for patch in &patches {
                    let Some(mut entity) = core.get_entity(&patch.work_id)? else {
                        eprintln!("WARN work not found: {}", patch.work_id);
                        errors += 1;
                        continue;
                    };
                    let old_title = entity.title.clone();
                    let work_meta = entity.as_work_metadata().unwrap_or_default();
                    let mut existing_refs = core.list_external_references(Some(&patch.work_id))?;
                    let existing_urls: std::collections::HashSet<String> = existing_refs
                        .iter()
                        .map(|r| r.url.trim().to_string())
                        .collect();
                    let has_non_legacy_primary = existing_refs
                        .iter()
                        .any(|r| r.is_primary() && r.provider != "legacy_manga_site");

                    if dry_run {
                        updated += 1;
                        if let Some(ref nt) = patch.new_title {
                            let nt_clean = nt.trim();
                            if !nt_clean.is_empty() && !nt_clean.eq_ignore_ascii_case(&old_title) {
                                renamed += 1;
                            }
                        }
                        for er in &patch.external_refs {
                            if !existing_urls.contains(er.url.trim()) {
                                external_refs_added += 1;
                            }
                        }
                        if work_meta.cover_asset_id.is_none()
                            && patch.cover_file.as_ref().map_or(false, |p| std::path::Path::new(p).is_file())
                        {
                            covers_attached += 1;
                        }
                        continue;
                    }

                    let mut entity_dirty = false;
                    let mut was_renamed = false;
                    if let Some(ref nt) = patch.new_title {
                        let nt_clean = nt.trim();
                        if !nt_clean.is_empty() && !nt_clean.eq_ignore_ascii_case(&old_title) {
                            entity.title = nt_clean.to_string();
                            entity_dirty = true;
                            was_renamed = true;
                            renamed += 1;
                        }
                    }

                    if let Some(ref orig) = patch.original_title {
                        let orig_clean = orig.trim();
                        if !orig_clean.is_empty()
                            && work_meta.original_title.as_deref().map_or(true, |s| s.trim().is_empty())
                        {
                            if let Some(obj) = entity.properties.as_object_mut() {
                                if let Some(w_val) = obj.get_mut("work") {
                                    if let Some(w_obj) = w_val.as_object_mut() {
                                        w_obj.insert("original_title".to_string(), json!(orig_clean));
                                        entity_dirty = true;
                                    }
                                }
                            }
                        }
                    }

                    if entity_dirty {
                        entity.updated_at = Utc::now();
                        core.update_entity("cli", &entity)?;
                    }

                    // Merge aliases (keep old title if renamed)
                    let mut merged_aliases = work_meta.aliases.clone();
                    let current_title = entity.title.clone();
                    let mut candidate_aliases = patch.aliases.clone();
                    if was_renamed {
                        candidate_aliases.push(old_title.clone());
                    }
                    let orig_cur = entity.as_work_metadata().and_then(|m| m.original_title);
                    for al in candidate_aliases {
                        let t = al.trim().to_string();
                        if !t.is_empty()
                            && !t.eq_ignore_ascii_case(&current_title)
                            && orig_cur.as_deref() != Some(t.as_str())
                            && !merged_aliases.iter().any(|x| x.eq_ignore_ascii_case(&t))
                        {
                            merged_aliases.push(t);
                        }
                    }
                    merged_aliases.retain(|x| !x.eq_ignore_ascii_case(&current_title));
                    if merged_aliases != work_meta.aliases {
                        core.update_work_aliases("cli", &patch.work_id, merged_aliases)?;
                    }

                    // Merge MangaSpecificMeta preserving existing non-None values
                    let mut manga_meta = match work_meta.type_metadata {
                        Some(TypeSpecificMetadata::Manga(m)) => m,
                        _ => MangaSpecificMeta::default(),
                    };
                    let mut meta_dirty = false;
                    if manga_meta.author.is_none() && patch.author.as_ref().map_or(false, |s| !s.trim().is_empty()) {
                        manga_meta.author = patch.author.as_ref().map(|s| s.trim().to_string());
                        meta_dirty = true;
                    }
                    if manga_meta.magazine.is_none() && patch.magazine.as_ref().map_or(false, |s| !s.trim().is_empty()) {
                        manga_meta.magazine = patch.magazine.as_ref().map(|s| s.trim().to_string());
                        meta_dirty = true;
                    }
                    if manga_meta.total_chapters.is_none() && patch.total_chapters.is_some() {
                        manga_meta.total_chapters = patch.total_chapters;
                        meta_dirty = true;
                    }
                    if manga_meta.total_volumes.is_none() && patch.total_volumes.is_some() {
                        manga_meta.total_volumes = patch.total_volumes;
                        meta_dirty = true;
                    }
                    if meta_dirty {
                        core.update_work_type_metadata(
                            "cli",
                            &patch.work_id,
                            Some(TypeSpecificMetadata::Manga(manga_meta)),
                        )?;
                    }

                    // Add new external references
                    let mut promote_ref_id: Option<String> = None;
                    for er in &patch.external_refs {
                        let url_clean = er.url.trim();
                        if url_clean.is_empty() {
                            continue;
                        }
                        if let Some(existing) = existing_refs.iter().find(|r| r.url.trim() == url_clean) {
                            if er.is_primary && !has_non_legacy_primary && promote_ref_id.is_none() {
                                promote_ref_id = Some(existing.id.clone());
                            }
                            continue;
                        }
                        let ref_id = format!("ref_{}", &uuid::Uuid::new_v4().to_string()[..8]);
                        let now = Utc::now();
                        let ext_ref = ExternalReference {
                            id: ref_id.clone(),
                            entity_id: Some(patch.work_id.clone()),
                            provider: er.provider.clone(),
                            title: er.title.clone(),
                            url: url_clean.to_string(),
                            description: er.description.clone(),
                            metadata: json!({}),
                            created_at: now,
                            updated_at: now,
                        };
                        match core.create_external_reference("cli", &ext_ref) {
                            Ok(()) => {
                                external_refs_added += 1;
                                existing_refs.push(ext_ref);
                                if er.is_primary && !has_non_legacy_primary && promote_ref_id.is_none() {
                                    promote_ref_id = Some(ref_id);
                                }
                            }
                            Err(e) => {
                                eprintln!("WARN create_external_reference failed for '{}': {}", current_title, e);
                                errors += 1;
                            }
                        }
                    }
                    if let Some(pid) = promote_ref_id {
                        let _ = core.set_primary_external_reference("cli", &patch.work_id, &pid);
                    }

                    // Attach cover if work doesn't have one yet
                    if work_meta.cover_asset_id.is_none() {
                        if let Some(ref cover_path_str) = patch.cover_file {
                            let cp = std::path::Path::new(cover_path_str);
                            if cp.is_file() {
                                match core.set_work_cover_from_file("cli", &patch.work_id, cp, false) {
                                    Ok(_) => covers_attached += 1,
                                    Err(e) => {
                                        eprintln!("WARN cover attach failed for '{}' ({}): {}", current_title, cover_path_str, e);
                                        errors += 1;
                                    }
                                }
                            }
                        }
                    }
                    updated += 1;
                }

                println!(
                    "EnrichMangaJson ({}) summary: updated={}, renamed={}, covers_attached={}, external_refs_added={}, errors={}",
                    if dry_run { "DRY-RUN" } else { "COMMIT" },
                    updated,
                    renamed,
                    covers_attached,
                    external_refs_added,
                    errors
                );
            }
        },

        Commands::Memory { action } => match action {
            MemoryCommands::List { limit } => {
                let memories = core.list_memories(limit, 0)?;
                println!("Memory Notes ({}):\n", memories.len());
                for m in memories {
                    let cat = m.category.unwrap_or_else(|| "general".to_string());
                    println!("  [{} | {}] {}", m.recorded_at.format("%Y-%m-%d"), cat, m.title);
                }
            }
            MemoryCommands::Create { title, content, category } => {
                let memory = Memory {
                    id: format!("mem_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                    title: title.clone(),
                    content,
                    category: Some(category),
                    metadata: json!({}),
                    recorded_at: Utc::now(),
                    created_at: Utc::now(),
                    updated_at: Utc::now(),
                };
                core.create_memory("cli", &memory)?;
                println!("Created memory note: {} (ID: {})", title, memory.id);
            }
            MemoryCommands::Delete { id } => {
                let deleted = core.delete_memory("cli", &id)?;
                if deleted {
                    println!("Memory deleted: {}", id);
                } else {
                    println!("Memory not found: {}", id);
                }
            }
        },

        Commands::Ref { action } => match action {
            RefCommands::List { entity_id } => {
                let refs = core.list_external_references(entity_id.as_deref())?;
                println!("External References ({}):\n", refs.len());
                for r in refs {
                    let primary_tag = if r.is_primary() { " [PRIMARY]" } else { "" };
                    println!("  [{}] {}{} -> {} (ID: {})", r.provider, r.title, primary_tag, r.url, r.id);
                }
            }
            RefCommands::Add { provider, url, title, entity_id, primary } => {
                let ext_ref = ExternalReference {
                    id: format!("ref_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                    entity_id: entity_id.clone(),
                    provider,
                    title: title.unwrap_or_else(|| url.clone()),
                    url: url.clone(),
                    description: None,
                    metadata: json!({}),
                    created_at: Utc::now(),
                    updated_at: Utc::now(),
                }.with_primary(primary);
                core.create_external_reference("cli", &ext_ref)?;
                if primary {
                    if let Some(ref eid) = entity_id {
                        let _ = core.set_primary_external_reference("cli", eid, &ext_ref.id);
                    }
                }
                println!("Created external reference: {} (ID: {}, Primary: {})", ext_ref.url, ext_ref.id, primary);
            }
            RefCommands::Primary { entity_id, reference_id } => {
                let updated = core.set_primary_external_reference("cli", &entity_id, &reference_id)?;
                println!("Set reference {} as primary for entity {}. Total references: {}", reference_id, entity_id, updated.len());
            }
            RefCommands::Delete { id } => {
                let deleted = core.delete_external_reference("cli", &id)?;
                if deleted {
                    println!("External reference deleted: {}", id);
                } else {
                    println!("External reference not found: {}", id);
                }
            }
        },

        Commands::Experience { action } => match action {
            ExperienceCommands::List { work, event, limit } => {
                let filter = ExperienceFilter {
                    subject_id: work,
                    event_type: event,
                    limit,
                    ..Default::default()
                };
                let list = core.list_experiences(&filter)?;
                println!("Personal Footprints & Experiences ({}):\n", list.len());
                for e in list {
                    let date_str = e.occurred_value.as_deref().unwrap_or("时间待补充 (unknown)");
                    let title_str = e.title.as_deref().unwrap_or(e.event_type.as_str());
                    println!("  * [{:^10}] {:<25} | {} (ID: {}, Subject: {})",
                        e.event_type,
                        title_str,
                        date_str,
                        e.id,
                        e.subject_id
                    );
                    if let Some(n) = &e.note {
                        println!("      Note: {}", n);
                    }
                }
            }
            ExperienceCommands::Add { work, event, title, date, note, platform, environment } => {
                let (precision, val) = parse_cli_date(date);
                let mut ctx = serde_json::Map::new();
                if let Some(p) = platform {
                    ctx.insert("platform".to_string(), json!(p));
                }
                if let Some(env) = environment {
                    ctx.insert("environment".to_string(), json!(env));
                }

                let mut exp = ExperienceEntry::new(&work, event);
                exp.title = title;
                exp.note = note;
                exp.occurred_precision = precision;
                exp.occurred_value = val;
                exp.context_json = Value::Object(ctx);

                let created = core.record_experience("cli", &exp, &[], None)?;
                let date_str = created.occurred_value.as_deref().unwrap_or("时间待补充 (unknown)");
                println!("Recorded footprint: {} [{}] | {} ID: {}",
                    created.title.as_deref().unwrap_or(created.event_type.as_str()),
                    created.event_type,
                    date_str,
                    created.id
                );
            }
            ExperienceCommands::Show { id } => {
                let exp = core.get_experience(&id)?
                    .ok_or_else(|| LoomaError::NotFound(format!("Experience not found: {id}")))?;
                let links = core.list_experience_links(&id).unwrap_or_default();
                println!("Experience: {}\n", exp.id);
                println!("  Subject ID:   {}", exp.subject_id);
                println!("  Subject Type: {}", exp.subject_type);
                println!("  Event Type:   {}", exp.event_type);
                println!("  Title:        {}", exp.title.as_deref().unwrap_or("-"));
                println!("  Occurred:     {} ({})", exp.occurred_value.as_deref().unwrap_or("-"), exp.occurred_precision);
                println!("  Visibility:   {}", exp.visibility);
                println!("  Context:      {}", serde_json::to_string(&exp.context_json).unwrap_or_default());
                if let Some(n) = &exp.note {
                    println!("  Note:         {}", n);
                }
                if !links.is_empty() {
                    println!("  Links ({}):", links.len());
                    for l in links {
                        println!("    - [{}] {} ({})", l.linked_type, l.linked_id, l.relation_type);
                    }
                }
            }
            ExperienceCommands::Archive { id } => {
                let archived = core.archive_experience("cli", &id)?;
                if archived {
                    println!("Experience archived (hidden from default timeline): {id}");
                } else {
                    println!("Experience not found: {id}");
                }
            }
        },

        Commands::Audit { limit } => {
            let logs = core.list_recent_audits(limit)?;
            println!("Recent Audit Trail (showing up to {}):\n", limit);
            for log in logs {
                println!(
                    "  {} [{}] {} {} on {} -> {}",
                    log.timestamp.format("%Y-%m-%d %H:%M:%S"),
                    log.actor,
                    log.operation,
                    log.target_type,
                    log.target_id,
                    log.result
                );
            }
        }

        Commands::Collection => {
            let cols = core.list_collections()?;
            println!("Collections ({}):\n", cols.len());
            for c in cols {
                println!("  # {} (ID: {})", c.title, c.id);
                if let Some(d) = c.description {
                    println!("    {}", d);
                }
            }
        }

        Commands::Timeline(args) => {
            let filter = TimelineFilter {
                item_types: args.item_type.map(|t| vec![t]),
                track: args.track,
                limit: Some(args.limit),
                offset: None,
            };
            let items = core.query_timeline(&filter)?;
            println!("Timeline Stream ({} events):\n", items.len());
            for item in items {
                println!(
                    "  {} [{}] {}",
                    item.timestamp.format("%Y-%m-%d %H:%M"),
                    item.item_type,
                    item.title
                );
            }
        }

        Commands::Backup(args) => {
            if let Some(dest) = args.export {
                println!("Exporting vault backup to {}...", dest.display());
                let res = core.export_backup("cli", &dest)?;
                println!("Backup successful! Path: {}", res.backup_path);
                println!("Duration: {} ms", res.duration_ms);
            } else if let Some(restore_path) = args.restore {
                println!("Restoring vault from {}...", restore_path.display());
                let res = core.restore_backup("cli", &restore_path)?;
                println!("Restore complete!");
                println!("  Restored Assets:      {}", res.restored_assets);
                println!("  Restored Entities:    {}", res.restored_entities);
                println!("  Restored Memories:    {}", res.restored_memories);
                println!("  Restored Collections: {}", res.restored_collections);
                println!("  Duration:             {} ms", res.duration_ms);
            } else {
                let manifest = core.generate_manifest()?;
                println!("Vault Manifest Snapshot:");
                println!("{}", serde_json::to_string_pretty(&manifest)?);
            }
        }

        Commands::Doctor(args) => {
            println!("Running Vault Doctor inspection...");
            let report = core.doctor_inspect()?;
            println!("  SQLite Integrity:      {}", report.integrity_message);
            println!("  Active Assets:         {}", report.active_assets);
            println!("  Total Assets:          {}", report.total_assets);
            println!("  Missing Assets Count:  {}", report.missing_assets.len());
            println!("  Database Size:         {:.2} KB", report.database_size_bytes as f64 / 1024.0);

            if !report.missing_assets.is_empty() {
                println!("\nMissing files:");
                for p in &report.missing_assets {
                    println!("    - {}", p);
                }
            }

            if args.clean {
                println!("\nCleaning missing assets and compacting database (VACUUM)...");
                let cleaned = core.doctor_cleanup_missing("cli")?;
                println!("Successfully cleaned {} missing items and compacted SQLite database!", cleaned);
            }
        }

        Commands::Suggest(args) => {
            println!("Generating Smart Insights & Relationship Suggestions (Phase 6)...");
            let insights = looma_intelligence::IntelligenceEngine::generate_insights(&core)?;

            println!(
                "\nFound {} suggestions in total: {} relations, {} tags, {} clusters\n",
                insights.total_suggestions,
                insights.relation_suggestions.len(),
                insights.tag_suggestions.len(),
                insights.cluster_suggestions.len()
            );

            // Filter if requested
            let filter = args.kind.as_deref().unwrap_or("all");

            if filter == "all" || filter == "relation" {
                if !insights.relation_suggestions.is_empty() {
                    println!("--- Relationship Suggestions ---");
                    for s in &insights.relation_suggestions {
                        println!("  [{:.0}% Confidence] {}", s.confidence * 100.0, s.title);
                        println!("     Reason: {}", s.description);
                    }
                    println!();
                }
            }

            if filter == "all" || filter == "cluster" {
                if !insights.cluster_suggestions.is_empty() {
                    println!("--- Collection Clustering Suggestions ---");
                    for s in &insights.cluster_suggestions {
                        println!("  [{:.0}% Confidence] {}", s.confidence * 100.0, s.title);
                        println!("     Reason: {}", s.description);
                    }
                    println!();
                }
            }

            if filter == "all" || filter == "tag" {
                if !insights.tag_suggestions.is_empty() {
                    println!("--- Smart Tag Suggestions (First 5) ---");
                    for s in insights.tag_suggestions.iter().take(5) {
                        println!("  {} -> [{}]", s.title, s.tags.join(", "));
                    }
                    println!();
                }
            }

            if args.auto_apply {
                println!("Auto-applying high-confidence suggestions...");
                let mut applied_count = 0;
                for s in &insights.relation_suggestions {
                    if s.confidence >= 0.85 {
                        if looma_intelligence::IntelligenceEngine::apply_suggestion(&core, "cli", s)? {
                            applied_count += 1;
                        }
                    }
                }
                for s in &insights.cluster_suggestions {
                    if s.confidence >= 0.85 {
                        if looma_intelligence::IntelligenceEngine::apply_suggestion(&core, "cli", s)? {
                            applied_count += 1;
                        }
                    }
                }
                println!("Applied {} smart suggestions successfully!", applied_count);
            }
        }

        Commands::Bangumi { action } => match action {
            BangumiCommands::Status => {
                let st = core.get_bangumi_sync_status()?;
                println!("Bangumi Sync Status:");
                println!("  Configured:     {}", st.configured);
                println!("  Account:        {} (uid={:?}, username={:?})", st.nickname.as_deref().unwrap_or("-"), st.user_id, st.username);
                println!("  Token Preview:  {}", st.token_preview.as_deref().unwrap_or("-"));
                println!("  Privacy Mode:   {}", st.privacy_mode.as_str());
                println!("  Conflict Mode:  {}", st.conflict_policy.as_str());
                println!("  NSFW Cached:    {} subjects", st.cached_nsfw_count);
                println!("  Last Synced At: {:?}", st.last_synced_at.map(|d| d.to_rfc3339()));
                println!(
                    "  Bound Counts:   manga={}/{} | games={}/{} | anime={}/{}",
                    st.bound_counts.manga_bound,
                    st.bound_counts.manga_bound + st.bound_counts.manga_unbound,
                    st.bound_counts.game_bound,
                    st.bound_counts.game_bound + st.bound_counts.game_unbound,
                    st.bound_counts.anime_bound,
                    st.bound_counts.anime_bound + st.bound_counts.anime_unbound,
                );
            }
            BangumiCommands::Login {
                token,
                token_env,
                privacy,
                policy,
            } => {
                let resolved_token = if let Some(env_name) = token_env {
                    Some(std::env::var(&env_name).map_err(|_| {
                        LoomaError::Validation(format!("Environment variable '{env_name}' is not set"))
                    })?)
                } else {
                    token
                };
                let priv_mode = BangumiPrivacyMode::parse(&privacy)
                    .map_err(LoomaError::Validation)?;
                let conf_policy = BangumiConflictPolicy::parse(&policy)
                    .map_err(LoomaError::Validation)?;
                let st = core.save_bangumi_sync_config(
                    "cli",
                    resolved_token,
                    priv_mode,
                    conf_policy,
                    true,
                    true,
                    true,
                )?;
                println!("Bangumi login saved!");
                println!("  User:     {} (uid={:?})", st.nickname.as_deref().unwrap_or("-"), st.user_id);
                println!("  Token:    {}", st.token_preview.as_deref().unwrap_or("-"));
                println!("  Privacy:  {}", st.privacy_mode.as_str());
                println!("  Policy:   {}", st.conflict_policy.as_str());
            }
            BangumiCommands::Logout => {
                core.clear_bangumi_sync_config("cli")?;
                println!("Cleared local Bangumi sync configuration.");
            }
            BangumiCommands::Preview {
                manga_only,
                games_only,
                anime_only,
            } => {
                let (m, g, a) = resolve_bangumi_scope(manga_only, games_only, anime_only);
                let prev = core.preview_bangumi_sync(m, g, a)?;
                println!(
                    "Bangumi Sync Preview for {} ({}) [privacy={}, policy={}]",
                    prev.nickname.as_deref().unwrap_or(&prev.username),
                    prev.username,
                    prev.privacy_mode.as_str(),
                    prev.conflict_policy.as_str()
                );
                println!("  Push Create:     {}", prev.push_create_count);
                println!("  Push Update:     {}", prev.push_update_count);
                println!("  Pull Create:     {}", prev.pull_create_count);
                println!("  Pull Update:     {}", prev.pull_update_count);
                println!("  Already In Sync: {}", prev.in_sync_count);
                println!("  Skipped Unbound: {}", prev.skipped_unbound_count);
                let actionable: Vec<_> = prev
                    .items
                    .iter()
                    .filter(|i| i.action != BangumiSyncActionKind::InSync)
                    .collect();
                if !actionable.is_empty() {
                    println!("\nSample Diff Items (first 25 of {}):", actionable.len());
                    for item in actionable.iter().take(25) {
                        println!(
                            "  [{:?}] ({}) {} | sid={:?} | {} -> {}",
                            item.action,
                            item.work_type,
                            item.title,
                            item.subject_id,
                            item.local_status.as_deref().unwrap_or("-"),
                            item.remote_status.as_deref().unwrap_or("-")
                        );
                    }
                }
            }
            BangumiCommands::Sync {
                mode,
                manga_only,
                games_only,
                anime_only,
            } => {
                let sync_mode = BangumiSyncMode::parse(&mode)
                    .map_err(LoomaError::Validation)?;
                let (m, g, a) = resolve_bangumi_scope(manga_only, games_only, anime_only);
                println!("Executing Bangumi sync (mode={})...", sync_mode.as_str());
                let res = core.execute_bangumi_sync("cli", sync_mode, m, g, a)?;
                println!("Bangumi Sync Complete ({} ms):", res.duration_ms);
                println!("  Pushed Created:  {}", res.pushed_created);
                println!("  Pushed Updated:  {}", res.pushed_updated);
                println!("  Pulled Created:  {}", res.pulled_created);
                println!("  Pulled Updated:  {}", res.pulled_updated);
                println!("  Already In Sync: {}", res.in_sync);
                println!("  Skipped Unbound: {}", res.skipped_unbound);
                println!("  Marked Private:  {} (Public: {})", res.nsfw_private_count, res.public_count);
                println!("  Errors:          {}", res.errors.len());
                for err in res.errors.iter().take(20) {
                    eprintln!("  ERR: {err}");
                }
            }
            BangumiCommands::BindJson { file } => {
                let raw = std::fs::read_to_string(&file)?;
                let entries: Vec<BangumiGameBindEntry> = serde_json::from_str(&raw)?;
                let res = core.bind_bangumi_subjects("cli", &entries)?;
                println!("Bangumi Bind Complete:");
                println!("  Newly Bound:     {}", res.bound);
                println!("  Already Bound:   {}", res.already_bound);
                println!("  Skipped Missing: {}", res.skipped_missing);
                println!("  Errors:          {}", res.errors.len());
                for err in res.errors.iter().take(20) {
                    eprintln!("  ERR: {err}");
                }
            }
        }

        Commands::Mcp => unreachable!(),
    }

    Ok(())
}
