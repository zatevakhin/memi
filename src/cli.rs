use std::{
    io::{self, Read, Write},
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

use clap::{
    Arg, ArgAction, ArgMatches, Args, Command, CommandFactory, FromArgMatches, Parser, Subcommand,
    ValueEnum, error::ErrorKind,
};
use serde_json::{Value, json};
use tracing_subscriber::EnvFilter;

use crate::{
    client,
    config::{self, Config, Overrides, parse_duration},
    error::{Error, Result},
    lifecycle,
    model::{Attribution, ChangeReason, Fields, Importance, Kind, Reference},
    ops::{
        self, Operation, StatsRequest,
        catalog::CatalogRequest,
        changes::{
            DescribeScopeRequest, HistoryRequest, InvalidateRequest, LinkAddRequest,
            LinkRemoveRequest, LinkRequest, RestoreRequest,
        },
        doctor::{Check, DoctorRequest, DoctorResult},
        embeddings::{ReindexRequest, RetryRequest, StatusRequest},
        feed::{EventsRequest, FollowRequest},
        graph::GraphRequest,
        lua::{self, EvalRequest as LuaEvalRequest, WriteRequest as LuaWriteRequest},
        query::QueryRequest,
        read::{Filters, GetRequest, Order, UsedRequest},
        records::{ConsolidateRequest, NamedWriteRequest, WriteItem, WriteRequest},
        retention::{ForgetRequest, PurgeRequest},
        sources::{SourcesListRequest, SyncFormat, SyncRequest},
        transfer::{
            ExportRequest,
            import::{
                BATCH_SIZE, Conflict, Header, ImportRequest, ImportResult, ScopeDeclarations,
                parse_record,
            },
        },
        view::{SavedAddRequest, SavedRemoveRequest},
        wait::{self, WaitRequest},
    },
    paths::{Paths, absolute},
    render,
    retrieval::{ContextRequest, Mode, Privacy, RecallRequest, similar::SimilarRequest},
    server,
};

mod okf;

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Jsonl,
    Okf,
}

#[derive(Parser)]
#[command(name = "memi", version = crate::VERSION_DISPLAY, about = "Local memory store")]
struct Cli {
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[arg(
        long,
        global = true,
        help = "Connect to a remote memi server at http://host:port"
    )]
    url: Option<String>,
    #[arg(long, global = true, help = "Token for a remote memi server")]
    token: Option<String>,
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true, value_parser = positive_duration)]
    deadline: Option<Duration>,
    #[arg(long, global = true)]
    start_server: bool,
    #[arg(
        long,
        global = true,
        help = "Scope (repeatable); reads also take patterns like 'fleet:*' (quote them), writes are literal"
    )]
    scope: Vec<String>,
    /// Highest scope privacy level for this read (default: normal). Exact scopes still count.
    #[arg(long, global = true)]
    privacy: Option<Privacy>,
    #[arg(long, global = true)]
    no_touch: bool,
    #[arg(long, global = true)]
    quiet: bool,
    #[arg(long, global = true)]
    pretty: bool,
    #[arg(long, help = "Render human-readable output")]
    text: bool,
    #[arg(short = 'v', global = true, action = clap::ArgAction::Count)]
    verbose: u8,
    #[arg(long, global = true, value_enum)]
    log_format: Option<LogFormat>,
    #[command(subcommand)]
    command: Cmd,
    #[arg(skip)]
    batch: Option<std::sync::Arc<tokio::sync::Mutex<client::Client>>>,
    /// The `--scope` was copied from `memi exec`, not given on this line.
    #[arg(skip)]
    inherited_scope: bool,
}

/// The long help of `memi exec`: the batch format and an example (design V0).
const EXEC_HELP: &str = "Execute a batch of commands over one connection.

The batch (--in FILE, or standard input) holds one CLI command per line, without the
leading `memi`, shell-quoted as on a command line. Blank lines and lines starting with
`#` are skipped. Global options such as --scope normally apply to lines without
one. JSONL export selectors must be explicit on the export line; import takes
no selectors. The output is NDJSON: one result per command with its `line`
number, then a {\"type\":\"done\",...} line with the `succeeded` and `failed` counts.

Example batch file that writes two memories:

    # Write two facts in one connection.
    write --scope notes:batch --kind fact 'Builds run on every push'
    write --scope notes:batch --kind fact --topic reviews \"Reviews need one approval\"";

#[derive(Clone, Copy, ValueEnum)]
enum LogFormat {
    Text,
    Json,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the server in the foreground.
    Serve(ServeOptions),
    /// Bridge one MCP session to a running memi server.
    Mcp {
        /// MCP profile to use; defaults to `MEMI_MCP_PROFILE`, then `default`.
        #[arg(long)]
        profile: Option<String>,
    },
    /// Inspect or manage a memi server.
    Server {
        #[command(subcommand)]
        action: Lifecycle,
    },
    /// Inspect or initialize the local configuration.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Display the version without contacting the server.
    Version,
    /// Show store statistics. Requires a running memi server.
    Stats,
    /// Wait for background embeddings without changing them.
    Wait(WaitArgs),
    /// Check client configuration and server health.
    Doctor,
    /// Manage the embedding queue.
    Embeddings {
        #[command(subcommand)]
        action: EmbeddingsAction,
    },
    /// Sync and inspect managed Markdown sources.
    Sources {
        #[command(subcommand)]
        action: SourcesAction,
    },
    /// Create, patch or replace a memory. Requires a running memi server.
    ///
    /// `write [TEXT]` creates, `write --id ID` patches (only what you give changes; `--entity`
    /// and `--topic` replace the whole list) and `write --supersede ID` replaces. `--in FILE`
    /// or `--in -` supplies the whole request as JSON, including `writes` for an atomic batch.
    /// `write -` reads plain text from standard input.
    Write(Box<WriteArgs>),
    /// Fetch memories by ID. Requires a running memi server.
    Get {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        include_forgotten: bool,
    },
    /// Find memories by value, not relevance: filters, typed conditions or a named view.
    /// Requires a running memi server.
    Query(Box<QueryArgs>),
    /// Discover packages, types, views and scopes, or preview a binding with `package check`.
    Catalog(Box<CatalogArgs>),
    /// Read previous memory versions. Requires a running memi server.
    History { id: String },
    /// Retention, usage and consolidation: used, consolidate, invalidate, restore, forget,
    /// purge and describe-scope.
    Maintenance {
        #[command(subcommand)]
        action: MaintenanceAction,
    },
    /// Add, show or remove saved views and operations.
    Saved {
        #[command(subcommand)]
        action: SavedAction,
    },
    /// Evaluate Lua source without installing it. Requires server opt-in.
    Lua {
        #[command(subcommand)]
        action: LuaAction,
    },
    /// Read the neighbourhood of a memory or entity: relations, mentions and near-duplicates.
    /// `--scope` patterns restrict memory nodes and relation scopes (default: every allowed scope).
    Graph {
        /// Memory ID, entity ID, `type:key` or alias.
        node: String,
        /// Hops from the node, 1 to 3.
        #[arg(long)]
        depth: Option<u8>,
        /// Keep only this relation (repeatable; `mentions` and `near_duplicate` included).
        #[arg(long)]
        relation: Vec<String>,
        #[arg(long)]
        include_forgotten: bool,
    },
    /// Change relations between memories and entities. Requires a running memi server.
    Link {
        #[command(subcommand)]
        action: LinkAction,
    },
    /// Change knowledge packages (apply, bind, unbind) or preview a binding (check).
    Package {
        #[command(subcommand)]
        action: PackageAction,
    },
    /// List, show and curate entities (things named `type:key`).
    Entity {
        #[command(subcommand)]
        action: EntityAction,
    },
    /// Page or follow the durable change feed.
    Events(EventsArgs),
    /// Export portable JSONL or publish one scope as OKF Markdown.
    ///
    /// JSONL backs up all allowed scopes at all privacy levels by default, ignoring read
    /// defaults. Select a partial backup with one literal --scope or an inclusive --privacy
    /// limit. Forgotten records and stored vectors are opt-in. memi 0.5.0 and older ignore
    /// privacy. Selection does not redact included text (including inferred text), history,
    /// metadata, indirect references or definitions.
    ///
    /// Import restores the whole file: use an empty store for a faithful restore, otherwise
    /// it merges. Replace overwrites included records; interrupted imports keep committed
    /// batches. Use --out to keep any previous file until the new export completes.
    ///
    /// OKF is a public copy, not a backup. It needs one literal --scope and, above normal,
    /// an explicit --privacy at least as high as the scope's level. Publish only what others
    /// may read.
    Export {
        #[arg(long, value_enum, default_value = "jsonl")]
        format: ExportFormat,
        /// JSONL output file, or required publication folder for OKF.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Include forgotten records in JSONL.
        #[arg(long)]
        include_forgotten: bool,
        /// Include stored vectors in JSONL.
        #[arg(long)]
        include_vectors: bool,
    },
    /// Restore the whole JSONL file in committed batches.
    ///
    /// Export defaults to all allowed scopes at all levels; forgotten records and stored
    /// vectors are opt-in. A partial header describes the export, not a restore selector.
    /// memi 0.5.0 and older ignore privacy.
    ///
    /// Restore into an empty store for a faithful copy. In a populated store import merges:
    /// skip keeps existing records; replace overwrites included records, not omitted data.
    /// Interrupted imports keep committed batches (see recovery.committed).
    ///
    /// Import never lowers scope privacy, even with --on-conflict replace. It reports the
    /// retained level when it is higher. To lower it deliberately:
    /// memi maintenance describe-scope SCOPE --privacy normal
    ///
    /// Import does not add aliases to existing things. Review the conflict and use
    /// memi entity alias deliberately before retrying.
    Import {
        #[arg(long = "in")]
        input: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = Conflict::Skip)]
        on_conflict: Conflict,
        #[arg(long, value_parser = positive_duration)]
        wait: Option<Duration>,
    },
    /// Execute a batch of commands over one connection.
    #[command(long_about = EXEC_HELP)]
    Exec {
        #[arg(long = "in")]
        input: Option<PathBuf>,
        #[arg(long)]
        stop_on_error: bool,
    },
    /// Find relevant memories. Requires a running memi server.
    ///
    /// With no --scope, search all allowed scopes unless a default was supplied;
    /// a supplied default searches that literal scope and global within policy.
    Recall(Box<RecallArgs>),
    /// Find memories closest to a stored memory or text.
    Similar {
        #[arg(required_unless_present = "query_text")]
        id: Option<String>,
        #[arg(long = "query", id = "query_text", conflicts_with = "id")]
        query_text: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        min_similarity: Option<f64>,
    },
    /// Build a context briefing.
    ///
    /// With no --scope, discover across allowed scopes or use a supplied default alone.
    Context {
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        budget: Option<u32>,
    },
}

#[derive(Subcommand)]
enum SourcesAction {
    /// Reconcile a Markdown directory with its managed memories.
    Sync {
        path: PathBuf,
        #[arg(long)]
        source: String,
        #[arg(long)]
        layer: Option<String>,
        /// Use OKF to sync references without importing page bodies.
        #[arg(long, value_enum)]
        format: Option<SyncFormat>,
        /// Base URL for OKF places; defaults to absolute server paths.
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// List managed sources and their memory counts.
    List,
}

#[derive(Subcommand)]
enum EmbeddingsAction {
    /// Report queue coverage and endpoint health.
    Status,
    /// Discard stored vectors and queue every live memory for embedding.
    Reindex,
    /// Retry failed embeddings.
    Retry {
        #[arg(long, required_unless_present = "ids", conflicts_with = "ids")]
        failed: bool,
        ids: Vec<String>,
    },
}

#[derive(Args)]
struct WaitArgs {
    #[arg(long, required_unless_present = "pending", conflicts_with = "pending", num_args = 1.., value_delimiter = ',')]
    ids: Vec<String>,
    #[arg(long)]
    pending: bool,
    /// Maximum wait (default 120s; 0 waits indefinitely).
    #[arg(long, value_parser = parse_duration)]
    timeout: Option<Duration>,
}

#[derive(Args)]
struct EventsArgs {
    #[arg(long)]
    since: Option<i64>,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long = "kind")]
    kinds: Vec<String>,
    #[arg(long)]
    follow: bool,
    #[arg(long, requires = "follow", value_parser = parse_duration)]
    timeout: Option<Duration>,
    #[arg(long, requires = "follow")]
    until_count: Option<u64>,
}

#[derive(Args, Clone)]
struct RecallArgs {
    query: String,
    #[command(flatten)]
    filters: FilterArgs,
    /// Match only this record type.
    #[arg(long = "type")]
    type_name: Option<String>,
    #[arg(long, value_enum, default_value = "hybrid")]
    mode: Mode,
    #[arg(long, value_delimiter = ',')]
    include: Vec<String>,
    #[arg(long)]
    min_importance: Option<f64>,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    no_insights: bool,
    #[arg(long)]
    include_text: bool,
    /// Preview related memory IDs without expanding the ranked results.
    #[arg(long)]
    related: bool,
    #[arg(long)]
    explain: bool,
}

#[derive(Args, Clone)]
struct ConsolidateArgs {
    /// Wait for the new memory's embedding.
    #[arg(long, value_parser = positive_duration)]
    wait: Option<Duration>,
    #[arg(long = "source", required = true)]
    source_ids: Vec<String>,
    #[arg(long = "key")]
    idempotency_key: Option<String>,
    #[arg(long)]
    summary: String,
    #[arg(long)]
    insight: String,
    #[command(flatten)]
    attribution: Attribution,
    /// A JSON array of references with locator and optional description.
    #[arg(long, value_parser = parse_references)]
    references: Option<ReferenceList>,
    #[arg(long = "topic")]
    topics: Vec<String>,
    #[arg(long = "entity")]
    entities: Vec<String>,
    #[arg(long = "connection")]
    connections: Vec<String>,
    #[arg(long)]
    importance: Option<String>,
    #[arg(long)]
    pin: bool,
}

#[derive(Subcommand)]
enum PackageAction {
    /// Preview a binding: list stored entity strings, relations and typed fields that break
    /// the rules in effect, without changing anything.
    ///
    /// `--scope` (repeatable, patterns allowed) limits the scopes checked; `--name P` checks as
    /// if package P were also bound to them.
    Check {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Apply a package definition file (`.json`, `.yaml`, `.yml` or `.toml`, by extension); the
    /// stored definition becomes the file's.
    Apply {
        #[arg(long = "in")]
        input: PathBuf,
        #[command(flatten)]
        preview: PackagePreviewArgs,
    },
    /// Bind a package to a scope pattern (an exact scope, `*` or `prefix*`).
    Bind {
        package: String,
        pattern: String,
        #[command(flatten)]
        preview: PackagePreviewArgs,
    },
    /// Remove a binding; refused while stored data would break.
    Unbind { package: String, pattern: String },
}

#[derive(Args, Clone)]
struct PackagePreviewArgs {
    /// Check the change and show affected records without applying it.
    #[arg(long, conflicts_with = "yes")]
    dry_run: bool,
    /// Confirm changes to retention for existing records.
    #[arg(long)]
    yes: bool,
    /// Maximum number of visible scope and type groups.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000))]
    limit: Option<u32>,
}

impl PackagePreviewArgs {
    fn request(&self, scopes: &[String]) -> ops::vocab::PreviewOptions {
        ops::vocab::PreviewOptions {
            dry_run: self.dry_run,
            confirm: self.yes,
            limit: self.limit,
            scopes: scopes.to_vec(),
        }
    }
}

#[derive(Subcommand)]
enum LuaAction {
    /// Evaluate source from a file, or use `--in -` for standard input.
    Eval {
        #[arg(long = "in", value_name = "FILE")]
        input: PathBuf,
        /// JSON object available as `args`.
        #[arg(long)]
        parameters: Option<String>,
        /// Maximum JSON bytes in the Lua answer (up to 1048576).
        #[arg(long)]
        max_answer_bytes: Option<u32>,
        /// Run mutations and roll them back.
        #[arg(long, conflicts_with = "write")]
        dry_run: bool,
        /// Commit mutations atomically.
        #[arg(long)]
        write: bool,
    },
}

#[derive(Subcommand)]
enum SavedAction {
    /// Add a JSON view or self-describing Lua file (`-` reads stdin).
    #[command(after_help = r#"Example Lua file (answer.lua):
  return {
      type = "view", name = "answer", description = "The answer",
      run = function(args) return 42 end,
  }"#)]
    Add {
        #[arg(value_name = "FILE")]
        input: String,
        /// Replace the saved definition at this current version.
        #[arg(long)]
        expected_version: Option<i64>,
    },
    /// Print a saved definition as a file, without a JSON envelope.
    Show { name: String },
    /// Remove a local definition (`local.NAME`).
    Remove {
        name: String,
        #[arg(long)]
        expected_version: i64,
    },
}

#[derive(Subcommand)]
enum MaintenanceAction {
    /// Set an existing scope's description, privacy, or both.
    DescribeScope {
        name: String,
        /// An empty string clears the description.
        #[arg(long)]
        description: Option<String>,
    },
    /// Consolidate source memories into an insight.
    Consolidate(Box<ConsolidateArgs>),
    /// Mark memories as used.
    Used {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Mark memories as no longer true.
    Invalidate {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        force: bool,
    },
    /// Restore forgotten or invalidated memories.
    Restore {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Reversibly forget memories.
    Forget {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        force: bool,
    },
    /// Permanently remove forgotten memories.
    Purge {
        #[arg(
            required_unless_present = "forgotten_before",
            conflicts_with = "forgotten_before"
        )]
        ids: Vec<String>,
        #[arg(long)]
        forgotten_before: Option<String>,
        #[arg(long)]
        yes: bool,
        /// Clean the deleted text out of memi's own database at once; touches nothing else on the computer.
        #[arg(long)]
        vacuum: bool,
    },
}

#[derive(Subcommand)]
enum EntityAction {
    /// List visible entities ordered by key; `--scope` (repeatable, patterns allowed) counts
    /// and keeps only entities with memories or relations there.
    List {
        #[arg(long = "type")]
        types: Vec<String>,
        /// Case-insensitive substring of the key, an alias or the name.
        #[arg(long = "match")]
        match_text: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Show one entity by key, alias or ID, with its counts and type definition.
    Show { entity: String },
    /// Curate an entity, creating it if needed; the key must pass its type in some vocabulary.
    Add {
        entity: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long, value_parser = parse_metadata)]
        metadata: Option<Value>,
    },
    /// Set an entity's name, description or metadata (an empty value clears it).
    Set {
        entity: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long, value_parser = parse_metadata)]
        metadata: Option<Value>,
    },
    /// Add an alias (`type:alias`, same type) that resolves to the entity on every write.
    Alias { entity: String, alias: String },
    /// Remove an alias.
    Unalias { entity: String, alias: String },
    /// Clear an entity's curated attributes and aliases; deletes it if nothing references it.
    Remove { entity: String },
}

#[derive(Subcommand)]
enum LinkAction {
    /// Add a directed link. Requires a running memi server.
    Add(LinkArgs),
    /// Remove a directed link. Requires a running memi server.
    Remove(LinkArgs),
}

#[derive(Args, Clone)]
struct LinkArgs {
    /// Memory ID, or entity as `type:key`, alias or ID.
    from: String,
    /// Memory ID, or entity as `type:key`, alias or ID.
    to: String,
    #[arg(long)]
    relation: String,
    /// One of the relation's roles.
    #[arg(long)]
    role: Option<String>,
    /// Start of validity: RFC 3339 time or YYYY-MM-DD (add only).
    #[arg(long)]
    since: Option<String>,
    /// End of validity: RFC 3339 time or YYYY-MM-DD (add only).
    #[arg(long)]
    until: Option<String>,
    /// ID of a memory that is evidence for the relation (add only).
    #[arg(long)]
    evidence: Option<String>,
}

impl LinkArgs {
    /// `scope` is the relation's scope when both ends are entities (design D3).
    fn request(&self, scope: Option<String>) -> LinkRequest {
        let args = self.clone();
        LinkRequest {
            from: args.from,
            to: args.to,
            relation: args.relation,
            role: args.role,
            since: args.since,
            until: args.until,
            evidence: args.evidence,
            scope,
        }
    }
}

#[derive(Clone, Args)]
struct FilterArgs {
    #[arg(long, value_parser = parse_kind)]
    kind: Option<Kind>,
    #[arg(long = "topic")]
    topics: Vec<String>,
    #[arg(long = "entity")]
    entities: Vec<String>,
    #[arg(long = "entity-type")]
    entity_types: Vec<String>,
    #[arg(long)]
    since: Option<String>,
    #[arg(long)]
    until: Option<String>,
    #[arg(long)]
    pinned: bool,
}

impl From<FilterArgs> for Filters {
    fn from(args: FilterArgs) -> Self {
        Self {
            kind: args.kind,
            topics: args.topics,
            entities: args.entities,
            entity_types: args.entity_types,
            since: args.since,
            until: args.until,
            pinned: args.pinned.then_some(true),
        }
    }
}

#[derive(Args)]
struct QueryArgs {
    #[command(flatten)]
    filters: FilterArgs,
    #[arg(long)]
    unconsolidated: bool,
    #[arg(long, conflicts_with = "unconsolidated")]
    consolidated: bool,
    #[arg(long)]
    state: Option<String>,
    #[arg(long)]
    source: Option<String>,
    #[arg(long)]
    managed_source: Option<String>,
    /// Match a literal substring of the summary or text (ASCII case-insensitive).
    #[arg(long)]
    text_contains: Option<String>,
    /// Match an exact attached locator.
    #[arg(long)]
    reference: Option<String>,
    /// Show only insights with questionable or unavailable evidence.
    #[arg(long)]
    needs_review: bool,
    #[arg(long)]
    has_near_duplicates: bool,
    /// newest (default), oldest or last_used.
    #[arg(long, value_enum)]
    order: Option<Order>,
    #[arg(long)]
    stale: Option<String>,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    cursor: Option<String>,
    /// Match records of this memory type; needed for --where and --order-by.
    #[arg(long = "type")]
    type_name: Option<String>,
    /// untyped, complete or incomplete.
    #[arg(long)]
    validation: Option<String>,
    /// A typed condition as JSON, e.g. '{"field":"status","op":"in","value":["open"]}'
    /// (repeatable; all must hold).
    #[arg(long = "where", value_parser = parse_condition)]
    conditions: Vec<crate::views::Condition>,
    /// Order by a declared field, optionally `FIELD:desc`; missing values sort last.
    #[arg(long)]
    order_by: Option<String>,
    /// Run a named view: `<package>.<name>` or `local.<name>`.
    #[arg(long)]
    view: Option<String>,
    /// The view's parameters as a JSON object.
    #[arg(long, value_parser = parse_object)]
    parameters: Option<serde_json::Map<String, Value>>,
    /// Maximum JSON bytes in a computed view answer (up to 1048576).
    #[arg(long)]
    max_answer_bytes: Option<u32>,
    /// Read the whole query as JSON from a file or `-`.
    #[arg(long = "in", value_name = "FILE")]
    input: Option<String>,
}

#[derive(Args)]
struct CatalogArgs {
    /// Match names and descriptions.
    #[arg(long)]
    search: Option<String>,
    /// Show one package.
    #[arg(long)]
    package: Option<String>,
    /// Show one memory type.
    #[arg(long = "type")]
    type_name: Option<String>,
    /// Show one view: `<package>.<name>` or `local.<name>`.
    #[arg(long)]
    view: Option<String>,
    /// Inspect a named transactional operation.
    #[arg(long)]
    operation: Option<String>,
    /// List scopes with live memories instead.
    #[arg(long)]
    scopes: bool,
    /// With --scopes: only scopes starting with this prefix.
    #[arg(long)]
    prefix: Option<String>,
    /// List only scopes, including those whose non-forgotten memories are all non-live.
    #[arg(long)]
    all: bool,
}

#[derive(Args)]
struct WriteArgs {
    /// Wait for the memory's embedding.
    #[arg(long, value_parser = positive_duration)]
    wait: Option<Duration>,
    #[arg(id = "memory_text", value_name = "TEXT")]
    text: Option<String>,
    /// Patch this memory in place.
    #[arg(long)]
    id: Option<String>,
    /// Replace this live memory with a new assertion.
    #[arg(long)]
    supersede: Option<String>,
    /// Invoke a stored operation in one literal scope.
    #[arg(long)]
    operation: Option<String>,
    /// The operation's typed parameters as a JSON object.
    #[arg(long, value_parser = parse_object)]
    parameters: Option<serde_json::Map<String, Value>>,
    /// Maximum JSON bytes in a named operation answer (up to 1048576).
    #[arg(long)]
    max_answer_bytes: Option<u32>,
    /// Preview a named operation and roll back all changes.
    #[arg(long)]
    dry_run: bool,
    /// With --id or --supersede: fail with `conflict` if the version differs.
    #[arg(long)]
    expected_version: Option<i64>,
    /// With --id or --supersede: allow changing a memory managed by a source.
    #[arg(long)]
    force: bool,
    /// With --supersede: whether the assertion changed, corrects a mistake, or refines the original.
    #[arg(long, value_enum)]
    change_reason: Option<ChangeReason>,
    #[arg(long = "key")]
    idempotency_key: Option<String>,
    #[arg(long)]
    allow_duplicate: bool,
    /// Memory type active in the scope; with --id, gives an untyped memory its type.
    #[arg(long = "type")]
    type_name: Option<String>,
    /// Typed field values as a JSON object; with --id they merge and null clears a field.
    #[arg(long = "fields", value_parser = parse_object)]
    typed_fields: Option<serde_json::Map<String, Value>>,
    /// Memory ID cited as evidence (repeatable).
    #[arg(long)]
    evidence: Vec<String>,
    /// `local` (default) or `external`.
    #[arg(long)]
    authority: Option<String>,
    #[arg(long)]
    authority_locator: Option<String>,
    #[arg(long, conflicts_with = "pin")]
    unpin: bool,
    /// Read the whole request as one JSON object, or a `writes` envelope, from a file or `-`.
    #[arg(long = "in", value_name = "FILE")]
    input: Option<String>,
    #[command(flatten)]
    fields: FieldsArgs,
}

#[derive(Args, Clone)]
struct FieldsArgs {
    #[arg(long)]
    summary: Option<String>,
    #[arg(long)]
    source: Option<String>,
    #[command(flatten)]
    attribution: Attribution,
    /// A JSON array of references with locator and optional description.
    #[arg(long, value_parser = parse_references)]
    references: Option<ReferenceList>,
    #[arg(long, value_parser = parse_kind)]
    kind: Option<Kind>,
    #[arg(long = "entity")]
    entities: Vec<String>,
    #[arg(long = "topic")]
    topics: Vec<String>,
    #[arg(long = "connection")]
    connections: Vec<String>,
    #[arg(long, allow_hyphen_values = true)]
    importance: Option<String>,
    #[arg(long)]
    pin: bool,
    #[arg(long)]
    ttl: Option<String>,
    #[arg(long)]
    expires_at: Option<String>,
    /// A JSON object, e.g. '{"k":"v"}'.
    #[arg(long, value_parser = parse_metadata)]
    metadata: Option<Value>,
}

/// Parses `--metadata` as JSON. Without an explicit parser clap would take
/// the raw input as a JSON string (`From<String>` wins over `FromStr`).
fn parse_metadata(input: &str) -> Result<Value> {
    serde_json::from_str::<crate::package_file::JsonValue>(input)
        .map(|value| value.0)
        .map_err(|error| Error::usage(format!("metadata must be valid JSON: {error}")))
}

// One JSON array per option, rather than clap's repeatable Vec argument.
type ReferenceList = Vec<Reference>;

fn parse_references(input: &str) -> Result<ReferenceList> {
    serde_json::from_str(input).map_err(|error| {
        Error::usage(format!(
            "references must be a JSON array of attachments: {error}"
        ))
    })
}

fn read_lua_source(path: &std::path::Path) -> Result<String> {
    let mut bytes = Vec::new();
    let reader: Box<dyn Read> = if path == std::path::Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(std::fs::File::open(path).map_err(|_| Error::usage("cannot open Lua source"))?)
    };
    reader
        .take((lua::SOURCE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::usage("cannot read Lua source"))?;
    if bytes.len() > lua::SOURCE_BYTES {
        return Err(Error::new("lua_limit", lua::source_limit_message()));
    }
    String::from_utf8(bytes).map_err(|_| Error::usage("Lua source must be UTF-8 text"))
}

#[test]
fn lua_parameters_preserve_precision_even_without_a_local_runtime() {
    let args = parse_object(r#"{"n":0.9007199254740993}"#).unwrap();
    assert_eq!(args["n"].as_f64(), Some(0.9007199254740993));
}

fn parse_object(input: &str) -> Result<serde_json::Map<String, Value>> {
    match serde_json::from_str::<crate::package_file::JsonValue>(input) {
        Ok(crate::package_file::JsonValue(Value::Object(map))) => Ok(map),
        _ => Err(Error::usage("expected a JSON object")),
    }
}

fn parse_condition(input: &str) -> Result<crate::views::Condition> {
    serde_json::from_str(input).map_err(|error| {
        Error::usage(format!(
            "a condition is a JSON object with field, op and value: {error}"
        ))
    })
}

fn parse_kind(input: &str) -> Result<Kind> {
    serde_json::from_value(Value::String(input.into()))
        .map_err(|_| Error::usage("unknown memory kind"))
}

fn substitute_stdin(args: &mut [&mut String]) -> Result<()> {
    let mut inputs = args.iter_mut().filter(|arg| arg.as_str() == "-");
    if let Some(first) = inputs.next() {
        if inputs.next().is_some() {
            return Err(Error::usage(
                "only one argument may read from standard input",
            ));
        }
        let mut content = String::new();
        io::stdin()
            .read_to_string(&mut content)
            .map_err(|_| Error::usage("cannot read UTF-8 input from stdin"))?;
        if content.ends_with('\n') {
            content.pop();
            if content.ends_with('\r') {
                content.pop();
            }
        }
        **first = content;
    }
    Ok(())
}

impl From<FieldsArgs> for Fields {
    fn from(args: FieldsArgs) -> Self {
        Fields {
            summary: args.summary,
            source: args.source,
            attribution: args.attribution,
            references: args.references,
            kind: args.kind,
            entities: (!args.entities.is_empty()).then_some(args.entities),
            topics: (!args.topics.is_empty()).then_some(args.topics),
            connections: (!args.connections.is_empty()).then_some(args.connections),
            importance: args.importance.map(Importance::Level),
            pinned: args.pin.then_some(true),
            ttl: args.ttl,
            expires_at: args.expires_at,
            metadata: args.metadata,
        }
    }
}

#[derive(Default, Args)]
struct ServeOptions {
    #[arg(long)]
    db: Option<PathBuf>,
    #[arg(long)]
    read_only: bool,
    #[arg(long = "allow-scope")]
    allowed_scopes: Vec<String>,
    /// Serve the HTTP listener (`--http=false` for the Unix sockets only).
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true", value_name = "BOOL")]
    http: Option<bool>,
    /// HTTP listen address [default: 127.0.0.1].
    #[arg(long)]
    http_host: Option<String>,
    /// HTTP listen port [default: 3040].
    #[arg(long)]
    http_port: Option<u16>,
    /// Serve MCP at /mcp and on mcp.sock [default: true].
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true", value_name = "BOOL")]
    mcp: Option<bool>,
    /// Serve the CLI API at /api [default: true].
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true", value_name = "BOOL")]
    api: Option<bool>,
    /// Serve the web UI at / [default: false]. The UI has no login.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true", value_name = "BOOL")]
    ui: Option<bool>,
    /// Bearer token for /mcp (prefer MEMI_MCP_TOKEN).
    #[arg(long)]
    mcp_token: Option<String>,
    /// Bearer token for /api (prefer MEMI_API_TOKEN).
    #[arg(long)]
    api_token: Option<String>,
}

impl ServeOptions {
    fn with_previous(&self, previous: &Self) -> Self {
        Self {
            db: self.db.clone().or_else(|| previous.db.clone()),
            read_only: self.read_only || previous.read_only,
            allowed_scopes: if self.allowed_scopes.is_empty() {
                previous.allowed_scopes.clone()
            } else {
                self.allowed_scopes.clone()
            },
            http: self.http.or(previous.http),
            http_host: self
                .http_host
                .clone()
                .or_else(|| previous.http_host.clone()),
            http_port: self.http_port.or(previous.http_port),
            mcp: self.mcp.or(previous.mcp),
            api: self.api.or(previous.api),
            ui: self.ui.or(previous.ui),
            // Status never supplies bearer tokens for replay.
            mcp_token: self.mcp_token.clone(),
            api_token: self.api_token.clone(),
        }
    }
}

#[derive(Subcommand)]
enum Lifecycle {
    /// Check whether the server is running; never starts it.
    Status,
    /// Start a server and wait for readiness.
    Start {
        #[command(flatten)]
        options: ServeOptions,
        #[arg(long, default_value = "10s", value_parser = positive_duration)]
        timeout: Duration,
    },
    /// Stop the running memi server.
    Stop {
        #[arg(long, default_value = "30s", value_parser = positive_duration)]
        timeout: Duration,
    },
    /// Restart the running memi server.
    Restart {
        #[command(flatten)]
        options: ServeOptions,
        #[arg(long, default_value = "10s", value_parser = positive_duration)]
        timeout: Duration,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Show effective settings and where they came from.
    Show,
    /// Show the configuration file path.
    Path,
    /// Write a starter configuration.
    Init {
        #[arg(long)]
        preset: String,
        #[arg(long)]
        url: String,
        #[arg(long)]
        force: bool,
    },
}

struct ImportInput {
    declarations: tokio::sync::oneshot::Receiver<Result<ScopeDeclarations>>,
    rows: tokio::sync::mpsc::Receiver<Result<String>>,
}

fn read_import_input(path: Option<PathBuf>, limit: usize) -> Result<ImportInput> {
    use std::io::{BufRead, BufReader, Seek};
    let (sender, receiver) = tokio::sync::mpsc::channel(4);
    let (ready, declarations) = tokio::sync::oneshot::channel();
    // A blocked stdin read must not hold up the CLI when an import is interrupted.
    std::thread::Builder::new()
        .name("memi-import-input".into())
        .spawn(move || {
            let stage = || -> Result<_> {
                let mut input: Box<dyn BufRead> = if let Some(path) = path {
                    Box::new(BufReader::new(
                        std::fs::File::open(path)
                            .map_err(|e| Error::usage(format!("cannot open import: {e}")))?,
                    ))
                } else {
                    Box::new(io::stdin().lock())
                };
                let stage_error = |e| Error::new("io_error", format!("cannot stage import: {e}"));
                // Replay declarations first, in bounded batches, so even an interrupted
                // restore cannot commit records at a lower level than their declaration.
                let mut prelude = tempfile::tempfile().map_err(stage_error)?;
                let mut body = tempfile::tempfile().map_err(stage_error)?;
                let scopes = ScopeDeclarations::new()?;
                let mut first = true;
                let mut line = Vec::new();
                while !sender.is_closed() {
                    line.clear();
                    let bytes = (&mut input)
                        .take(limit as u64)
                        .read_until(b'\n', &mut line)
                        .map_err(|e| Error::usage(format!("cannot read import: {e}")))?;
                    if bytes == 0 {
                        break;
                    }
                    if bytes == limit {
                        return Err(Error::usage(
                            "import record exceeds the frame limit; shorten the JSONL record",
                        ));
                    }
                    if first {
                        Header::parse(std::str::from_utf8(&line).unwrap_or_default())?;
                        first = false;
                        prelude.write_all(&line).map_err(stage_error)?;
                        continue;
                    }
                    if let Ok(text) = std::str::from_utf8(&line) {
                        // Identify declarations independently of strict parsing: duplicate
                        // privacy keys must fail here, not after earlier batches commit.
                        #[derive(serde::Deserialize)]
                        struct Tag {
                            r#type: String,
                        }
                        let is_scope = match serde_json::from_str::<Tag>(text) {
                            Ok(tag) => tag.r#type == "scope",
                            // A repeated type fails Tag decoding. Use replay's last-key
                            // semantics to identify declarations, then validate strictly.
                            Err(_) => serde_json::from_str::<crate::package_file::JsonValue>(text)
                                .is_ok_and(|value| value.0["type"] == "scope"),
                        };
                        if is_scope {
                            scopes.check(&parse_record(text)?)?;
                            // A final scope line without a newline can now precede body rows.
                            prelude.write_all(&line).map_err(stage_error)?;
                            if !line.ends_with(b"\n") {
                                prelude.write_all(b"\n").map_err(stage_error)?;
                            }
                            continue;
                        }
                    }
                    body.write_all(&line).map_err(stage_error)?;
                }
                if first {
                    Header::parse("")?;
                }
                prelude.rewind().map_err(stage_error)?;
                body.rewind().map_err(stage_error)?;
                Ok((scopes, BufReader::new(prelude).chain(BufReader::new(body))))
            };
            let mut replay = match stage() {
                Ok((scopes, replay)) => {
                    if ready.send(Ok(scopes)).is_err() {
                        return;
                    }
                    replay
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            while !sender.is_closed() {
                let mut line = String::new();
                match replay.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if sender.blocking_send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.blocking_send(Err(Error::usage(format!(
                            "cannot read staged import: {error}"
                        ))));
                        break;
                    }
                }
            }
        })
        .map_err(|e| Error::new("io_error", format!("cannot start import input reader: {e}")))?;
    Ok(ImportInput {
        declarations,
        rows: receiver,
    })
}

fn wait_millis(duration: Duration) -> Result<u64> {
    u64::try_from(duration.as_millis().max(u128::from(!duration.is_zero())))
        .map_err(|_| Error::usage("wait timeout is out of range"))
}

fn wait_signal_error(_: io::Error) -> Error {
    Error::new("internal_error", "cannot install wait signal handler")
}

fn positive_duration(value: &str) -> Result<Duration> {
    let duration = parse_duration(value)?;
    if duration.is_zero() {
        return Err(Error::usage("duration must be greater than zero"));
    }
    Ok(duration)
}

impl Cli {
    fn overrides<'a>(&'a self, options: &'a ServeOptions) -> Overrides<'a> {
        Overrides {
            db: options.db.as_deref(),
            config: self.config.as_deref(),
            socket: self.socket.as_deref(),
            // `config init --url` names the embedding endpoint, not the control server.
            url: if matches!(
                self.command,
                Cmd::Config {
                    action: ConfigAction::Init { .. }
                }
            ) {
                None
            } else {
                self.url.as_deref()
            },
            token: self.token.as_deref(),
            scope: self.scope.last().map(String::as_str),
            deadline: self.deadline,
            start_server: self.start_server,
            read_only: options.read_only,
            allowed_scopes: &options.allowed_scopes,
            http: options.http,
            http_host: options.http_host.as_deref(),
            http_port: options.http_port,
            mcp: options.mcp,
            api: options.api,
            ui: options.ui,
            mcp_token: options.mcp_token.as_deref(),
            api_token: options.api_token.as_deref(),
        }
    }

    fn serve_args(&self, options: &ServeOptions) -> Result<Vec<String>> {
        let mut args = Vec::new();
        for (flag, path) in [
            ("--db", &options.db),
            ("--config", &self.config),
            ("--socket", &self.socket),
        ] {
            if let Some(path) = path {
                let path = absolute(path.clone())?;
                args.push(flag.into());
                args.push(
                    path.into_os_string()
                        .into_string()
                        .map_err(|_| Error::config("explicit server paths must be UTF-8"))?,
                );
            }
        }
        if options.read_only {
            args.push("--read-only".into());
        }
        for (flag, value) in [
            ("--http", options.http),
            ("--mcp", options.mcp),
            ("--api", options.api),
            ("--ui", options.ui),
        ] {
            if let Some(value) = value {
                args.push(format!("{flag}={value}"));
            }
        }
        if let Some(host) = &options.http_host {
            args.extend(["--http-host".into(), host.clone()]);
        }
        if let Some(port) = options.http_port {
            args.extend(["--http-port".into(), port.to_string()]);
        }
        for pattern in &options.allowed_scopes {
            args.extend(["--allow-scope".into(), pattern.clone()]);
        }
        if let Some(scope) = self.scope.last() {
            args.extend(["--scope".into(), scope.clone()]);
        }
        if let Some(format) = self.log_format {
            args.extend([
                "--log-format".into(),
                match format {
                    LogFormat::Text => "text",
                    LogFormat::Json => "json",
                }
                .into(),
            ]);
        }
        if self.verbose > 0 {
            args.push(format!("-{}", "v".repeat(self.verbose as usize)));
        }
        Ok(args)
    }

    async fn restart(&self, options: &ServeOptions, timeout: Duration) -> Result<Outcome> {
        let (paths, deadline) =
            config::LifecycleTarget::load_local(self.overrides(options), "restart")?;
        let previous = lifecycle::status(&paths, deadline).await?;
        let previous_args: Vec<String> =
            serde_json::from_value(previous["options"].clone()).unwrap_or_default();
        let mut restarted = Cli::try_parse_from(
            ["memi", "serve"]
                .into_iter()
                .chain(previous_args.iter().map(String::as_str)),
        )
        .map_err(|error| Error::config(error.to_string()))?;
        let Cmd::Serve(previous_options) = &restarted.command else {
            unreachable!()
        };
        let next_options = options.with_previous(previous_options);
        restarted.config = self.config.clone().or(restarted.config);
        restarted.socket = self.socket.clone().or(restarted.socket);
        restarted.log_format = self.log_format.or(restarted.log_format);
        if !self.scope.is_empty() {
            restarted.scope = self.scope.clone();
        }
        if self.verbose > 0 {
            restarted.verbose = self.verbose;
        }
        let args = restarted.serve_args(&next_options)?;
        let next = Config::load(restarted.overrides(&next_options))?;

        // Preserve the existing opt-in to a replacement env/file token via new serve flags.
        let use_fallback_token = !self.serve_args(options)?.is_empty();
        let token = options.mcp_token.as_deref();
        let api_token = options.api_token.as_deref();
        let serves_http = |enabled: &Value| previous["http"]["enabled"] == true && *enabled == true;
        if serves_http(&previous["http"]["mcp"])
            && previous["http"]["mcp_token"] == true
            && token.is_none()
            && (next.mcp_token.value.is_none()
                || (!use_fallback_token && previous["config"]["mcp_token"]["source"] == "flag"))
        {
            return Err(Error::usage(
                "restart requires the MCP token; pass --mcp-token again or explicitly switch to MEMI_MCP_TOKEN or the config file",
            ));
        }
        if serves_http(&previous["http"]["api"])
            && previous["http"]["api_token"] == true
            && api_token.is_none()
            && (next.api_token.value.is_none()
                || (!use_fallback_token && previous["config"]["api_token"]["source"] == "flag"))
        {
            return Err(Error::usage(
                "restart requires the API token; pass --api-token again or explicitly switch to MEMI_API_TOKEN or the config file",
            ));
        }
        lifecycle::stop(&paths, Duration::from_secs(30)).await?;
        Ok(Outcome::Result(
            "server restart",
            lifecycle::start_with_tokens(&next.paths, &args, token, api_token, timeout).await?,
        ))
    }

    async fn run(&self) -> Result<Outcome> {
        let no_options = ServeOptions::default();
        if matches!(self.command, Cmd::Import { .. })
            && (self.privacy.is_some() || (!self.scope.is_empty() && !self.inherited_scope))
        {
            return Err(Error::usage(
                "import takes the whole file; --scope and --privacy are export selectors",
            ));
        }
        match &self.command {
            Cmd::Version => return Ok(Outcome::Version),
            Cmd::Doctor => return self.doctor(&no_options).await,
            Cmd::Serve(options) => {
                let config = Config::load(self.overrides(options))?;
                server::serve(config, self.serve_args(options)?).await?;
                return Ok(Outcome::Silent);
            }
            Cmd::Server {
                action: Lifecycle::Start { options, timeout },
            } => {
                let (paths, _) =
                    config::LifecycleTarget::load_local(self.overrides(options), "start")?;
                let result = lifecycle::start_with_tokens(
                    &paths,
                    &self.serve_args(options)?,
                    options.mcp_token.as_deref(),
                    options.api_token.as_deref(),
                    *timeout,
                )
                .await?;
                if !self.quiet {
                    if let Some(url) = result["status"]["ui"]["url"].as_str() {
                        eprintln!("Web UI: {url}");
                    } else {
                        eprintln!("Web UI is off; set [server] ui = true to enable it.");
                    }
                }
                return Ok(Outcome::Result("server start", result));
            }
            Cmd::Server {
                action: Lifecycle::Restart { options, timeout },
            } => return self.restart(options, *timeout).await,
            Cmd::Server {
                action: Lifecycle::Stop { timeout },
            } => {
                let (paths, _) =
                    config::LifecycleTarget::load_local(self.overrides(&no_options), "stop")?;
                return Ok(Outcome::Result(
                    "server stop",
                    lifecycle::stop(&paths, *timeout).await?,
                ));
            }
            _ => {}
        }
        let config = Config::load(self.overrides(&no_options))?;
        let deadline = config.deadline.value;
        let paths = &config.paths;
        let (method, result) = match &self.command {
            Cmd::Mcp { profile } => {
                let profile = &crate::config::mcp_profile(profile.as_deref())?;
                let connect = || async {
                    let at = tokio::time::Instant::now()
                        .checked_add(deadline)
                        .ok_or_else(|| Error::usage("deadline is too large"))?;
                    let client = self.connect_at(&config, at).await?;
                    crate::mcp::attach_client(client, profile, at).await
                };
                let client = match connect().await {
                    Err(error)
                        if config.url.value.is_none()
                            && config.start_server.value
                            && error.code == "daemon_unavailable" =>
                    {
                        let args = self.serve_args(&no_options)?;
                        lifecycle::start_for_mcp(paths, &args, Duration::from_secs(10)).await?;
                        connect().await?
                    }
                    other => other?,
                };
                crate::mcp::bridge(client).await?;
                return Ok(Outcome::Silent);
            }
            Cmd::Exec {
                input,
                stop_on_error,
            } => return self.exec(&config, input.as_deref(), *stop_on_error).await,
            Cmd::Config {
                action: ConfigAction::Path,
            } => (
                "config path",
                json!({"path": paths.config, "exists": config.config_file_exists}),
            ),
            Cmd::Config {
                action: ConfigAction::Init { preset, url, force },
            } => (
                "config init",
                config::init(&paths.config, preset, url, *force)?,
            ),
            Cmd::Config {
                action: ConfigAction::Show,
            } => {
                let mut result = config.show_client();
                let status = if self.batch.is_some() || config.url.value.is_some() {
                    self.request(&config, "server.status", json!({}), false)
                        .await
                } else {
                    lifecycle::status(paths, deadline).await
                };
                if let Ok(status) = status
                    && let Some(server) = status.get("config")
                {
                    result["server"] = server.clone();
                }
                ("config show", result)
            }
            Cmd::Server {
                action: Lifecycle::Status,
            } => {
                let status = if config.url.value.is_some() {
                    self.request(&config, "server.status", json!({}), false)
                        .await?
                } else {
                    lifecycle::status_with_privacy(paths, deadline, self.privacy).await?
                };
                ("server status", status)
            }
            Cmd::Import {
                input,
                on_conflict,
                wait,
            } => {
                return self
                    .import(&config, input.as_deref(), *on_conflict, *wait)
                    .await;
            }
            Cmd::Export {
                format,
                out,
                include_forgotten,
                include_vectors,
            } => {
                if matches!(format, ExportFormat::Okf) {
                    let scope = match self.scope.as_slice() {
                        [scope] if !self.inherited_scope && !scope.contains('*') => scope,
                        _ => {
                            return Err(Error::usage(
                                "OKF export requires exactly one explicit literal --scope",
                            ));
                        }
                    };
                    crate::model::validate_scope(scope)?;
                    let path = out
                        .as_deref()
                        .filter(|p| !p.as_os_str().is_empty() && *p != std::path::Path::new("-"))
                        .ok_or_else(|| {
                            Error::usage("OKF export requires --out FOLDER, not stdout")
                        })?;
                    if *include_forgotten || *include_vectors {
                        return Err(Error::usage(
                            "OKF export cannot include forgotten records or vectors",
                        ));
                    }
                    return self.export_okf(&config, path, scope).await;
                }
                if self.inherited_scope || self.scope.len() > 1 {
                    return Err(Error::usage("export accepts one explicit literal --scope"));
                }
                return self
                    .export(
                        &config,
                        out.as_deref(),
                        ExportRequest {
                            scope: self.scope.first().cloned(),
                            privacy: self.privacy,
                            include_forgotten: *include_forgotten,
                            include_vectors: *include_vectors,
                        },
                    )
                    .await;
            }
            Cmd::Sources { action } => match action {
                SourcesAction::Sync {
                    path,
                    source,
                    layer,
                    format,
                    base_url,
                    dry_run,
                } => {
                    let path = absolute(path.clone())?
                        .into_os_string()
                        .into_string()
                        .map_err(|_| Error::usage("source directory path must be UTF-8"))?;
                    let result = self
                        .operation(
                            &config,
                            SyncRequest {
                                path,
                                source: source.clone(),
                                layer: layer.clone(),
                                scope: Some(config.default_scope.value.clone()),
                                format: *format,
                                base_url: base_url.clone(),
                                dry_run: *dry_run,
                            },
                        )
                        .await?;
                    let skipped = result["skipped"].as_u64().unwrap_or_default();
                    if !self.quiet {
                        for diagnostic in result["diagnostics"].as_array().into_iter().flatten() {
                            eprintln!(
                                "{}: {}: {}",
                                diagnostic["level"].as_str().unwrap_or_default(),
                                diagnostic["path"].as_str().unwrap_or_default(),
                                diagnostic["message"].as_str().unwrap_or_default()
                            );
                        }
                    }
                    if skipped != 0 {
                        let mut result = result;
                        result["ok"] = json!(false);
                        return Ok(Outcome::DiagnosticFailure("sources.sync", result));
                    }
                    (SyncRequest::META.method, result)
                }
                SourcesAction::List => (
                    SourcesListRequest::META.method,
                    self.operation(
                        &config,
                        SourcesListRequest {
                            scope: self.scope.last().cloned(),
                        },
                    )
                    .await?,
                ),
            },
            Cmd::Embeddings { action } => match action {
                EmbeddingsAction::Status => (
                    StatusRequest::META.method,
                    self.operation(&config, StatusRequest {}).await?,
                ),
                EmbeddingsAction::Reindex => (
                    ReindexRequest::META.method,
                    self.operation(&config, ReindexRequest {}).await?,
                ),
                EmbeddingsAction::Retry { ids, .. } => (
                    RetryRequest::META.method,
                    self.operation(&config, RetryRequest { ids: ids.clone() })
                        .await?,
                ),
            },
            Cmd::Wait(args) => {
                let request = WaitRequest {
                    ids: args.ids.clone(),
                    pending: args.pending,
                    scopes: self.scope.clone(),
                    timeout_ms: args.timeout.map(wait_millis).transpose()?,
                };
                (
                    WaitRequest::META.method,
                    self.waiting_request(
                        &config,
                        WaitRequest::META.method,
                        ops::request(request)?,
                        args.timeout.unwrap_or_else(wait::default_timeout),
                        false,
                    )
                    .await?,
                )
            }
            Cmd::Stats => (
                StatsRequest::META.method,
                self.operation(
                    &config,
                    StatsRequest {
                        scope: self.scope.last().cloned(),
                    },
                )
                .await?,
            ),
            Cmd::Write(args) => {
                let method = WriteRequest::META.method;
                let mut params = self.write_request(&config, args)?;
                let result = if let Some(bound) = args.wait {
                    params["wait_ms"] = json!(wait_millis(bound)?);
                    self.waiting_request(&config, method, params, bound, true)
                        .await?
                } else {
                    self.request(&config, method, params, true).await?
                };
                (method, result)
            }
            Cmd::Query(args) => {
                let request = self.query_request(&config, args)?;
                (
                    QueryRequest::META.method,
                    self.operation(&config, request).await?,
                )
            }
            Cmd::Catalog(args) => (
                CatalogRequest::META.method,
                self.operation(
                    &config,
                    CatalogRequest {
                        search: args.search.clone(),
                        package: args.package.clone(),
                        type_name: args.type_name.clone(),
                        view: args.view.clone(),
                        operation: args.operation.clone(),
                        scope: self.scope.last().cloned(),
                        section: args.scopes.then(|| "scopes".to_owned()),
                        prefix: args.prefix.clone(),
                        all: args.all,
                        privacy: self.privacy,
                        ..CatalogRequest::default()
                    },
                )
                .await?,
            ),
            Cmd::Saved { action } => return self.saved(&config, action).await,
            Cmd::Lua {
                action:
                    LuaAction::Eval {
                        input,
                        parameters,
                        max_answer_bytes,
                        dry_run,
                        write,
                    },
            } => {
                let mut scopes = self.scope.clone();
                let mode = if *write {
                    Some(lua::Mode::Commit)
                } else if *dry_run {
                    Some(lua::Mode::Preview)
                } else {
                    None
                };
                if mode.is_some() {
                    let [scope] = scopes.as_slice() else {
                        return Err(Error::usage(
                            "Lua mutations require exactly one literal --scope",
                        ));
                    };
                    crate::model::validate_scope(scope)?;
                } else if scopes.is_empty() {
                    scopes.push(config.default_scope.value.clone());
                }
                let script = read_lua_source(input)?;
                let parameters = parameters
                    .as_deref()
                    .map(parse_object)
                    .transpose()?
                    .unwrap_or_default();
                match mode {
                    Some(mode) => (
                        LuaWriteRequest::META.method,
                        self.operation(
                            &config,
                            LuaWriteRequest {
                                script,
                                scopes,
                                parameters,
                                max_answer_bytes: *max_answer_bytes,
                                privacy: self.privacy,
                                dry_run: mode == lua::Mode::Preview,
                            },
                        )
                        .await?,
                    ),
                    None => (
                        LuaEvalRequest::META.method,
                        self.operation(
                            &config,
                            LuaEvalRequest {
                                script,
                                scopes,
                                parameters,
                                max_answer_bytes: *max_answer_bytes,
                                privacy: self.privacy,
                            },
                        )
                        .await?,
                    ),
                }
            }
            Cmd::Maintenance { action } => self.maintenance(&config, action).await?,
            Cmd::Get {
                ids,
                include_forgotten,
            } => (
                GetRequest::META.method,
                self.operation(
                    &config,
                    GetRequest {
                        ids: ids.clone(),
                        include_forgotten: *include_forgotten,
                    },
                )
                .await?,
            ),
            Cmd::History { id } => (
                HistoryRequest::META.method,
                self.operation(&config, HistoryRequest { id: id.clone() })
                    .await?,
            ),
            Cmd::Link { action } => {
                // Like a creating write: `--scope` or MEMI_SCOPE; without them the server's default.
                let scope = (!self.scope.is_empty() || config.default_scope.source == "env")
                    .then(|| config.default_scope.value.clone());
                match action {
                    LinkAction::Add(args) => (
                        LinkAddRequest::META.method,
                        self.operation(
                            &config,
                            LinkAddRequest {
                                link: args.request(scope),
                            },
                        )
                        .await?,
                    ),
                    LinkAction::Remove(args) => (
                        LinkRemoveRequest::META.method,
                        self.operation(
                            &config,
                            LinkRemoveRequest {
                                link: args.request(scope),
                            },
                        )
                        .await?,
                    ),
                }
            }
            Cmd::Package { action } => self.package(&config, action).await?,
            Cmd::Entity { action } => self.entity(&config, action).await?,
            Cmd::Graph {
                node,
                depth,
                relation,
                include_forgotten,
            } => (
                GraphRequest::META.method,
                self.operation(
                    &config,
                    GraphRequest {
                        node: node.clone(),
                        depth: *depth,
                        relations: relation.clone(),
                        scopes: self.scope.clone(),
                        include_forgotten: *include_forgotten,
                    },
                )
                .await?,
            ),
            Cmd::Similar {
                id,
                query_text,
                limit,
                min_similarity,
            } => (
                SimilarRequest::META.method,
                self.operation(
                    &config,
                    SimilarRequest {
                        id: id.clone(),
                        text: query_text.clone(),
                        limit: *limit,
                        min_similarity: *min_similarity,
                        scopes: self.scope.clone(),
                        default_scope: (self.scope.is_empty()
                            && config.default_scope.source == "env")
                            .then(|| config.default_scope.value.clone()),
                    },
                )
                .await?,
            ),
            Cmd::Recall(args) => {
                // MEMI_SCOPE is read here but stays an implicit default on the server, which
                // drops default scopes the access policy disallows.
                let default_scope = (self.scope.is_empty() && config.default_scope.source == "env")
                    .then(|| config.default_scope.value.clone());
                (
                    RecallRequest::META.method,
                    self.operation(
                        &config,
                        RecallRequest {
                            scopes: self.scope.clone(),
                            default_scope,
                            query: args.query.clone(),
                            filters: args.filters.clone().into(),
                            type_name: args.type_name.clone(),
                            include: args.include.clone(),
                            min_importance: args.min_importance,
                            limit: args.limit,
                            include_insights: args.no_insights.then_some(false),
                            include_text: args.include_text,
                            related: args.related,
                            explain: args.explain,
                            mode: args.mode,
                        },
                    )
                    .await?,
                )
            }
            Cmd::Events(args) => {
                let request = EventsRequest {
                    since: args.since,
                    limit: args.limit,
                    kinds: args.kinds.clone(),
                    scope: self.scope.last().cloned(),
                };
                if args.follow {
                    return self
                        .follow(
                            &config,
                            FollowRequest {
                                events: request,
                                until_count: args.until_count,
                                timeout_ms: args
                                    .timeout
                                    .map(|duration| u64::try_from(duration.as_millis()))
                                    .transpose()
                                    .map_err(|_| Error::usage("event timeout is out of range"))?,
                            },
                        )
                        .await;
                }
                (
                    EventsRequest::META.method,
                    self.operation(&config, request).await?,
                )
            }
            Cmd::Context { query, budget } => {
                let default_scope = (self.scope.is_empty() && config.default_scope.source == "env")
                    .then(|| config.default_scope.value.clone());
                (
                    ContextRequest::META.method,
                    self.operation(
                        &config,
                        ContextRequest {
                            scopes: self.scope.clone(),
                            default_scope,
                            query: query.clone(),
                            budget: *budget,
                        },
                    )
                    .await?,
                )
            }
            _ => unreachable!(),
        };
        Ok(Outcome::Result(method, result))
    }

    async fn entity(
        &self,
        config: &Config,
        action: &EntityAction,
    ) -> Result<(&'static str, Value)> {
        use ops::entity::*;
        Ok(match action {
            EntityAction::List {
                types,
                match_text,
                limit,
                cursor,
            } => {
                let request = EntityListRequest {
                    types: types.clone(),
                    match_text: match_text.clone(),
                    scopes: self.scope.clone(),
                    limit: *limit,
                    cursor: cursor.clone(),
                };
                (
                    EntityListRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            EntityAction::Show { entity } => (
                EntityShowRequest::META.method,
                self.operation(
                    config,
                    EntityShowRequest {
                        entity: entity.clone(),
                    },
                )
                .await?,
            ),
            EntityAction::Add {
                entity,
                name,
                description,
                metadata,
            } => {
                let request = EntityAddRequest {
                    entity: entity.clone(),
                    name: name.clone(),
                    description: description.clone(),
                    metadata: metadata.clone(),
                };
                (
                    EntityAddRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            EntityAction::Set {
                entity,
                name,
                description,
                metadata,
            } => {
                let request = EntitySetRequest {
                    entity: entity.clone(),
                    name: name.clone(),
                    description: description.clone(),
                    metadata: metadata.clone(),
                };
                (
                    EntitySetRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            EntityAction::Alias { entity, alias } => {
                let request = EntityAliasRequest {
                    entity: entity.clone(),
                    alias: alias.clone(),
                };
                (
                    EntityAliasRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            EntityAction::Unalias { entity, alias } => {
                let request = EntityUnaliasRequest {
                    entity: entity.clone(),
                    alias: alias.clone(),
                };
                (
                    EntityUnaliasRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            EntityAction::Remove { entity } => (
                EntityRemoveRequest::META.method,
                self.operation(
                    config,
                    EntityRemoveRequest {
                        entity: entity.clone(),
                    },
                )
                .await?,
            ),
        })
    }

    fn write_request(&self, config: &Config, args: &WriteArgs) -> Result<Value> {
        // A creation names its scope (default scope when none was given); a patch never does;
        // a replacement moves scope only when asked.
        let create_scope = Some(config.default_scope.value.clone());
        // A patch applies where the memory lives: an explicit --scope would be ignored, so it is
        // refused rather than guessed at (one inherited from `memi exec` applies to creations only).
        let scoped_patch = || -> Result<()> {
            if self.scope.is_empty() || self.inherited_scope {
                return Ok(());
            }
            Err(Error::usage(
                "--scope does not apply to `write --id`: a patch keeps the memory's scope; \
                 use `write --supersede ID --scope S` to move it",
            ))
        };
        let record_options = args.text.is_some()
            || args.id.is_some()
            || args.supersede.is_some()
            || args.expected_version.is_some()
            || args.force
            || args.change_reason.is_some()
            || args.idempotency_key.is_some()
            || args.allow_duplicate
            || args.type_name.is_some()
            || args.typed_fields.is_some()
            || !args.evidence.is_empty()
            || args.authority.is_some()
            || args.authority_locator.is_some()
            || args.unpin
            || serde_json::to_value(Fields::from(args.fields.clone()))
                .ok()
                .and_then(|value| value.as_object().cloned())
                .is_none_or(|map| map.values().any(|v| !v.is_null()));
        if let Some(input) = &args.input {
            if record_options
                || args.operation.is_some()
                || args.parameters.is_some()
                || args.dry_run
                || args.max_answer_bytes.is_some()
            {
                return Err(Error::usage(
                    "--in supplies the whole request and cannot be combined with TEXT or other write options",
                ));
            }
            let text = if input == "-" {
                let mut text = String::new();
                io::stdin()
                    .read_to_string(&mut text)
                    .map_err(|_| Error::usage("cannot read UTF-8 input from stdin"))?;
                text
            } else {
                std::fs::read_to_string(input)
                    .map_err(|error| Error::usage(format!("cannot read {input}: {error}")))?
            };
            if let Ok(crate::package_file::JsonValue::<false>(raw)) = serde_json::from_str(&text)
                && raw.get("operation").is_some()
            {
                if args.wait.is_some() || (!self.scope.is_empty() && !self.inherited_scope) {
                    return Err(Error::usage(
                        "--in supplies the whole named operation request",
                    ));
                }
                return ops::request(NamedWriteRequest::parse(&text)?);
            }
            // Validate the original field stream before duplicate targets can collapse.
            let mut request = WriteRequest::parse_json(&text)
                .map_err(|error| Error::usage(format!("invalid write input: {error}")))?;
            if request.id.is_some() {
                scoped_patch()?;
            }
            if request.id.is_none() && request.supersede.is_none() {
                request.scope = request.scope.or(create_scope);
            }
            return ops::request(request);
        }
        if let Some(operation) = &args.operation {
            if record_options || args.wait.is_some() {
                return Err(Error::usage(
                    "--operation cannot be combined with record write options or --wait",
                ));
            }
            let [scope] = self.scope.as_slice() else {
                return Err(Error::usage("--operation requires one literal --scope"));
            };
            return ops::request(NamedWriteRequest {
                scope: scope.clone(),
                operation: operation.clone(),
                parameters: args.parameters.clone().unwrap_or_default(),
                privacy: self.privacy,
                dry_run: args.dry_run,
                max_answer_bytes: args.max_answer_bytes,
            });
        }
        if args.parameters.is_some() || args.dry_run || args.max_answer_bytes.is_some() {
            return Err(Error::usage(
                "--parameters, --dry-run and --max-answer-bytes require --operation",
            ));
        }
        if args.id.is_some() {
            scoped_patch()?;
        }
        let mut text = args.text.clone();
        let mut fields = args.fields.clone();
        let mut stdin_args = text.as_mut().into_iter().collect::<Vec<_>>();
        stdin_args.extend(fields.summary.as_mut());
        substitute_stdin(&mut stdin_args)?;
        let mut fields = Fields::from(fields);
        if args.unpin {
            fields.pinned = Some(false);
        }
        let scope = match (&args.id, &args.supersede) {
            (None, None) => create_scope,
            (None, Some(_)) => self.scope.last().cloned(),
            (Some(_), _) => None,
        };
        ops::request(WriteRequest {
            scope,
            writes: None,
            id: args.id.clone(),
            supersede: args.supersede.clone(),
            expected_version: args.expected_version,
            force: args.force,
            change_reason: args.change_reason,
            item: WriteItem {
                text,
                idempotency_key: args.idempotency_key.clone(),
                allow_duplicate: args.allow_duplicate,
                type_name: args.type_name.clone(),
                typed_fields: args.typed_fields.clone(),
                evidence: args.evidence.clone(),
                authority: args.authority.clone(),
                authority_locator: args.authority_locator.clone(),
                label: None,
                fields,
                ..Default::default()
            },
        })
    }

    fn query_request(&self, config: &Config, args: &QueryArgs) -> Result<QueryRequest> {
        let order_by = args
            .order_by
            .as_deref()
            .map(|text| {
                let (field, direction) = text.split_once(':').unwrap_or((text, "asc"));
                if !["asc", "desc"].contains(&direction) {
                    return Err(Error::usage("--order-by is FIELD or FIELD:desc"));
                }
                Ok(crate::views::OrderBy {
                    field: field.to_owned(),
                    direction: direction.to_owned(),
                })
            })
            .transpose()?;
        let inline = QueryRequest {
            filters: args.filters.clone().into(),
            order: args.order,
            stale: args.stale.clone(),
            limit: args.limit,
            cursor: args.cursor.clone(),
            state: args.state.clone(),
            source: args.source.clone(),
            managed_source: args.managed_source.clone(),
            text_contains: args.text_contains.clone(),
            reference: args.reference.clone(),
            needs_review: args.needs_review,
            has_near_duplicates: args.has_near_duplicates,
            unconsolidated: args
                .unconsolidated
                .then_some(true)
                .or(args.consolidated.then_some(false)),
            type_name: args.type_name.clone(),
            validation: args.validation.clone(),
            conditions: args.conditions.clone(),
            order_by,
            view: args.view.clone(),
            parameters: args.parameters.clone(),
            max_answer_bytes: args.max_answer_bytes,
            ..QueryRequest::default()
        };
        // Each --scope may be a pattern; the resolved default stays literal (D3).
        let default_scope = self
            .scope
            .is_empty()
            .then(|| config.default_scope.value.clone());
        let Some(input) = &args.input else {
            return Ok(QueryRequest {
                scopes: self.scope.clone(),
                default_scope,
                ..inline
            });
        };
        if serde_json::to_value(&inline).ok() != serde_json::to_value(QueryRequest::default()).ok()
        {
            return Err(Error::usage(
                "--in supplies the whole query and cannot be combined with other query options",
            ));
        }
        let text = if input == "-" {
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .map_err(|_| Error::usage("cannot read UTF-8 input from stdin"))?;
            text
        } else {
            std::fs::read_to_string(input)
                .map_err(|error| Error::usage(format!("cannot read {input}: {error}")))?
        };
        let mut request: QueryRequest = serde_json::from_str(&text)
            .map_err(|error| Error::usage(format!("invalid query input: {error}")))?;
        if request.scopes.is_empty() {
            request.scopes = self.scope.clone();
        }
        if request.scopes.is_empty() && request.default_scope.is_none() {
            request.default_scope = default_scope;
        }
        Ok(request)
    }

    async fn saved(&self, config: &Config, action: &SavedAction) -> Result<Outcome> {
        let [scope] = self.scope.as_slice() else {
            return Err(Error::usage(
                "name one literal definition scope with --scope",
            ));
        };
        crate::model::validate_scope(scope)?;
        if crate::model::is_scope_pattern(scope) {
            return Err(Error::usage(
                "name one literal definition scope with --scope",
            ));
        }
        match action {
            SavedAction::Add {
                input,
                expected_version,
            } => {
                let mut text = String::new();
                if input == "-" {
                    io::stdin()
                        .read_to_string(&mut text)
                        .map_err(|_| Error::usage("cannot read UTF-8 input from stdin"))?;
                } else {
                    text = std::fs::read_to_string(input)
                        .map_err(|e| Error::usage(format!("cannot read {input}: {e}")))?;
                }
                let (lua, view) = if text.trim_start().starts_with('{') {
                    let raw: Value = serde_json::from_str::<crate::package_file::JsonValue>(&text)
                        .map_err(|e| Error::usage(format!("invalid JSON view: {e}")))?
                        .0;
                    let view = crate::ops::view::decode_json_view(raw)?;
                    (None, Some(view))
                } else {
                    if text.len() > lua::SOURCE_BYTES {
                        return Err(Error::new("lua_limit", lua::source_limit_message()));
                    }
                    (Some(text), None)
                };
                let request = SavedAddRequest {
                    scope: scope.clone(),
                    expected_version: *expected_version,
                    lua,
                    view,
                };
                Ok(Outcome::Result(
                    SavedAddRequest::META.method,
                    self.operation(config, request).await?,
                ))
            }
            SavedAction::Show { name } => {
                let (_, short) = crate::views::split(name)?;
                let detail = |operation: bool| CatalogRequest {
                    scope: Some(scope.clone()),
                    view: (!operation).then(|| name.clone()),
                    operation: operation.then(|| name.clone()),
                    ..CatalogRequest::default()
                };
                let entry = match self.operation(config, detail(false)).await {
                    Ok(result) => result["views"][0].clone(),
                    Err(error) if error.code == "not_found" => self
                        .operation(config, detail(true))
                        .await
                        .map_err(|error| {
                            if error.code == "not_found" {
                                Error::new(
                                    "not_found",
                                    format!("saved definition `{name}` not found"),
                                )
                            } else {
                                error
                            }
                        })?["operations"][0]
                        .clone(),
                    Err(error) => return Err(error),
                };
                let mut out = io::stdout().lock();
                if let Some(lua) = entry["lua"].as_str() {
                    out.write_all(lua.as_bytes())
                        .map_err(|e| Error::usage(format!("cannot write saved file: {e}")))?;
                } else {
                    let view = json!({"name":short, "description":entry["description"], "query":entry["query"],
                        "parameters":entry["parameters"], "columns":entry["columns"]});
                    serde_json::to_writer_pretty(&mut out, &view)
                        .map_err(|e| Error::usage(format!("cannot write saved file: {e}")))?;
                    writeln!(out)
                        .map_err(|e| Error::usage(format!("cannot write saved file: {e}")))?;
                }
                out.flush()
                    .map_err(|e| Error::usage(format!("cannot write saved file: {e}")))?;
                Ok(Outcome::Silent)
            }
            SavedAction::Remove {
                name,
                expected_version,
            } => {
                let request = SavedRemoveRequest {
                    scope: scope.clone(),
                    name: name.clone(),
                    expected_version: *expected_version,
                };
                Ok(Outcome::Result(
                    SavedRemoveRequest::META.method,
                    self.operation(config, request).await?,
                ))
            }
        }
    }

    async fn maintenance(
        &self,
        config: &Config,
        action: &MaintenanceAction,
    ) -> Result<(&'static str, Value)> {
        Ok(match action {
            MaintenanceAction::DescribeScope { name, description } => (
                DescribeScopeRequest::META.method,
                self.operation(
                    config,
                    DescribeScopeRequest {
                        name: name.clone(),
                        description: description.clone(),
                        privacy: self.privacy,
                    },
                )
                .await?,
            ),
            MaintenanceAction::Consolidate(args) => {
                let mut args = args.as_ref().clone();
                substitute_stdin(&mut [&mut args.summary, &mut args.insight])?;
                (
                    ConsolidateRequest::META.method,
                    self.writing_operation(
                        config,
                        args.wait,
                        ConsolidateRequest {
                            source_ids: args.source_ids,
                            scope: self.scope.last().cloned(),
                            idempotency_key: args.idempotency_key,
                            summary: args.summary,
                            insight: args.insight,
                            attribution: args.attribution,
                            references: args.references,
                            topics: args.topics,
                            entities: args.entities,
                            connections: args.connections,
                            importance: args.importance.map(Importance::Level),
                            pinned: args.pin,
                        },
                    )
                    .await?,
                )
            }
            MaintenanceAction::Used { ids } => (
                UsedRequest::META.method,
                self.operation(config, UsedRequest { ids: ids.clone() })
                    .await?,
            ),
            MaintenanceAction::Invalidate { ids, reason, force } => (
                InvalidateRequest::META.method,
                self.operation(
                    config,
                    InvalidateRequest {
                        ids: ids.clone(),
                        force: *force,
                        reason: reason.clone(),
                    },
                )
                .await?,
            ),
            MaintenanceAction::Restore { ids } => (
                RestoreRequest::META.method,
                self.operation(config, RestoreRequest { ids: ids.clone() })
                    .await?,
            ),
            MaintenanceAction::Forget { ids, reason, force } => (
                ForgetRequest::META.method,
                self.operation(
                    config,
                    ForgetRequest {
                        ids: ids.clone(),
                        force: *force,
                        reason: reason.clone(),
                    },
                )
                .await?,
            ),
            MaintenanceAction::Purge {
                ids,
                forgotten_before,
                yes,
                vacuum,
            } => (
                PurgeRequest::META.method,
                self.operation(
                    config,
                    PurgeRequest {
                        ids: ids.clone(),
                        forgotten_before: forgotten_before.clone(),
                        confirm: *yes,
                        vacuum: *vacuum,
                        scope: self.scope.last().cloned(),
                    },
                )
                .await?,
            ),
        })
    }

    async fn package(
        &self,
        config: &Config,
        action: &PackageAction,
    ) -> Result<(&'static str, Value)> {
        use ops::vocab::*;
        Ok(match action {
            PackageAction::Check { name, limit } => {
                let request = CatalogRequest {
                    check: true,
                    package: name.clone(),
                    scopes: self.scope.clone(),
                    limit: *limit,
                    ..CatalogRequest::default()
                };
                (
                    CatalogRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            PackageAction::Apply { input, preview } => {
                // memory-cli: the CLI reads the package file itself (JSON, YAML or TOML by
                // extension) and sends the definition as a JSON object.
                let (mut value, lua_paths) = crate::package_file::load_with_paths(input)?;
                let lua = value
                    .as_object_mut()
                    .expect("package object")
                    .remove("lua")
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| Error::usage(format!("invalid Lua sources: {e}")))?
                    .unwrap_or_default();
                crate::vocab::check_settings_shape(&value)?;
                let definition = serde_json::from_value(value).map_err(|error| {
                    Error::usage(format!("invalid package file {}: {error}", input.display()))
                })?;
                (
                    PackageApplyRequest::META.method,
                    self.operation(
                        config,
                        PackageApplyRequest {
                            definition,
                            lua,
                            preview: preview.request(&self.scope),
                        },
                    )
                    .await
                    .map_err(|mut error| {
                        // Only the CLI has the original paths; the server reports source indices.
                        if let Some((index, message)) = error
                            .message
                            .strip_prefix("lua[")
                            .and_then(|message| message.split_once("]: "))
                            && let Ok(index) = index.parse::<usize>()
                            && let Some(path) = lua_paths.get(index)
                        {
                            error.message = format!("{path}: {message}");
                        }
                        error
                    })?,
                )
            }
            PackageAction::Bind {
                package,
                pattern,
                preview,
            } => {
                let request = PackageBindRequest {
                    package: package.clone(),
                    pattern: pattern.clone(),
                    preview: preview.request(&self.scope),
                };
                (
                    PackageBindRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
            PackageAction::Unbind { package, pattern } => {
                let request = PackageUnbindRequest {
                    package: package.clone(),
                    pattern: pattern.clone(),
                };
                (
                    PackageUnbindRequest::META.method,
                    self.operation(config, request).await?,
                )
            }
        })
    }

    async fn doctor(&self, options: &ServeOptions) -> Result<Outcome> {
        let config = Config::load(self.overrides(options));
        let config_check = match &config {
            Ok(config) => {
                let mut details = json!({
                    "path": config.paths.config,
                    "exists": config.config_file_exists,
                });
                if !config.config_file_exists {
                    details["message"] = json!("no configuration file; using built-in defaults");
                }
                Check::ok(details)
            }
            Err(error) => Check::fail(error.clone()),
        };
        let server = match config {
            Ok(config) => self.operation(&config, DoctorRequest {}).await,
            Err(error) if self.url.is_some() || std::env::var_os("MEMI_URL").is_some() => {
                Err(error)
            }
            Err(_) => match Paths::resolve(None, self.config.as_deref(), self.socket.as_deref()) {
                Ok(paths) => {
                    let mut params = json!({});
                    self.apply_read_privacy("doctor", &mut params);
                    client::call(
                        &paths.socket,
                        "doctor",
                        params,
                        self.deadline.unwrap_or(Duration::from_secs(30)),
                        true,
                        false,
                    )
                    .await
                }
                Err(error) => Err(error),
            },
        };
        let (mut report, server_check) = match server.and_then(|value| {
            serde_json::from_value::<DoctorResult>(value)
                .map_err(|_| Error::new("connection_lost", "invalid doctor response"))
        }) {
            Ok(report) => (
                report,
                Check::ok(json!({"protocol":crate::protocol::VERSION})),
            ),
            Err(error) => (DoctorResult::default(), Check::fail(error)),
        };
        report.checks.insert("config".into(), config_check);
        report.checks.insert("server".into(), server_check);
        if report.has_failures() {
            let mut error = render::error(&Error::new(
                "doctor_failed",
                "one or more health checks failed",
            ));
            error["checks"] = ops::encode(report.checks)?;
            if !report.warnings.is_empty() {
                error["warnings"] = ops::encode(report.warnings)?;
            }
            Ok(Outcome::DiagnosticFailure("doctor", error))
        } else {
            Ok(Outcome::Result("doctor", ops::encode(report)?))
        }
    }

    async fn connect_at(
        &self,
        config: &Config,
        deadline: tokio::time::Instant,
    ) -> Result<client::Client> {
        if let Some(url) = &config.url.value {
            client::Client::connect_http(url, config.token.value.as_deref(), deadline).await
        } else {
            client::Client::connect(&config.paths.socket, deadline).await
        }
    }

    async fn connect(&self, config: &Config) -> Result<client::Client> {
        let connect = || async {
            let deadline = tokio::time::Instant::now()
                .checked_add(config.deadline.value)
                .ok_or_else(|| Error::usage("deadline is too large"))?;
            self.connect_at(config, deadline).await
        };
        match connect().await {
            Err(error)
                if config.url.value.is_none()
                    && config.start_server.value
                    && error.code == "daemon_unavailable" =>
            {
                lifecycle::start(
                    &config.paths,
                    &self.serve_args(&ServeOptions::default())?,
                    Duration::from_secs(10),
                )
                .await?;
                connect().await
            }
            result => result,
        }
    }

    async fn import(
        &self,
        config: &Config,
        path: Option<&std::path::Path>,
        conflict: Conflict,
        wait: Option<Duration>,
    ) -> Result<Outcome> {
        use tokio::{
            signal::unix::{SignalKind, signal},
            time::{Instant, timeout_at},
        };
        let mut interrupt = signal(SignalKind::interrupt()).map_err(wait_signal_error)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(wait_signal_error)?;
        let max_bytes = crate::protocol::MAX_FRAME - 1024;
        let ImportInput {
            declarations,
            rows: mut input,
        } = read_import_input(path.map(std::path::Path::to_path_buf), max_bytes)?;
        let interrupted = || Error::new("interrupted", "import interrupted");
        let zero = |error: Error| error.with_recovery(json!({"committed":0}));
        let declarations = tokio::select! {
            biased;
            _ = interrupt.recv() => return Err(zero(interrupted())),
            _ = terminate.recv() => return Err(zero(interrupted())),
            result = declarations => result.map_err(|_| Error::new("io_error", "import staging stopped"))?.map_err(zero)?,
        };
        let header = tokio::select! {
            biased;
            _ = interrupt.recv() => return Err(interrupted()),
            _ = terminate.recv() => return Err(interrupted()),
            header = input.recv() => header.transpose()?.unwrap_or_default(),
        };
        let overhead = header.len();
        let header = Header::parse(&header)?;
        let (mut client, mut shared);
        let connection = if let Some(batch) = &self.batch {
            shared = batch.lock().await;
            &mut *shared
        } else {
            client = self.connect(config).await?;
            &mut client
        };
        let partial = header.partial();
        if partial {
            crate::protocol::require_partial_import(connection.partial_import)?;
        }
        let until = wait
            .map(|delay| {
                Instant::now()
                    .checked_add(delay)
                    .ok_or_else(|| Error::usage("wait is out of range"))
            })
            .transpose()?;
        let mut total = header.result();
        let mut carry = None;
        // The last batch tells the server the import is complete (design D13); when the input
        // ends right after a full batch, an empty last batch follows.
        let mut ended = false;
        let mut sent = false;
        let mut embedding = [0u64; 3];
        let recovery = |mut error: Error, committed: usize| {
            let mut data = error
                .recovery
                .take()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            data["committed"] =
                json!(committed as u64 + data["committed"].as_u64().unwrap_or_default());
            error.with_recovery(data)
        };
        loop {
            let mut records = Vec::new();
            let mut bytes = overhead;
            if let Some((record, size)) = carry.take() {
                records.push(record);
                bytes += size;
            }
            while records.len() < BATCH_SIZE {
                let line = tokio::select! {
                    biased;
                    _ = interrupt.recv() => return Err(recovery(interrupted(), total.committed)),
                    _ = terminate.recv() => return Err(recovery(interrupted(), total.committed)),
                    line = input.recv() => line.transpose().map_err(|e| recovery(e, total.committed))?,
                };
                let Some(line) = line else {
                    ended = true;
                    break;
                };
                if line.trim().is_empty() {
                    continue;
                }
                let record = parse_record(&line).map_err(|e| recovery(e, total.committed))?;
                let mut size = serde_json::to_string(&record)
                    .expect("JSON Value encodes")
                    .len()
                    + 1;
                if connection.partial_import && record["type"] == "binding" {
                    // The declaration metadata can repeat the binding's literal scope.
                    size += record["pattern"].to_string().len() + 1;
                }
                if size + overhead > max_bytes {
                    return Err(recovery(
                        Error::usage("import record exceeds the frame limit"),
                        total.committed,
                    ));
                }
                if bytes + size > max_bytes {
                    carry = Some((record, size));
                    break;
                }
                records.push(record);
                bytes += size;
            }
            if records.is_empty() && !sent {
                break;
            }
            let first = connection.partial_import.then_some(!sent);
            sent = true;
            if !partial {
                total.exclude_skipped(&mut records);
            }
            let binding_scopes = if connection.partial_import {
                declarations
                    .binding_scopes(&records)
                    .map_err(|error| recovery(error, total.committed))?
            } else {
                vec![]
            };
            let mut params = ops::request(ImportRequest {
                header: header.clone(),
                records,
                on_conflict: conflict,
                rejected_memories: if partial {
                    vec![]
                } else {
                    total.rejected_memories()
                },
                last: ended,
                first,
                binding_scopes,
            })?;
            let mut bound = config.deadline.value;
            if let Some(until) = until {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(recovery(crate::protocol::deadline_error(), total.committed));
                }
                params["wait_ms"] = json!(wait_millis(left)?);
                bound = bound.saturating_add(left);
            }
            params["_meta"] = json!({"timeout_ms":wait_millis(bound)?});
            let deadline = Instant::now()
                .checked_add(bound)
                .ok_or_else(|| Error::usage("import deadline is out of range"))?;
            let (response, stopped) = {
                let committed = std::cell::RefCell::new(None);
                let exchange = timeout_at(
                    deadline,
                    connection.exchange("import", params, true, |item| {
                        if item["type"] == "committed" {
                            *committed.borrow_mut() = item.get("recovery").cloned();
                        }
                        Ok(())
                    }),
                );
                tokio::pin!(exchange);
                let finished = tokio::select! {
                    biased;
                    _ = interrupt.recv() => None,
                    _ = terminate.recv() => None,
                    result = &mut exchange => Some(result),
                };
                if let Some(result) = finished {
                    (result, false)
                } else if let Some(data) = committed.borrow_mut().take() {
                    return Err(recovery(interrupted().with_recovery(data), total.committed));
                } else {
                    // The write may already have committed; wait for its bounded reply.
                    (exchange.await, true)
                }
            };
            let reply = response
                .map_err(|_| crate::protocol::deadline_error().unknown_outcome())
                .and_then(|result| result)
                .map_err(|error| recovery(error, total.committed))?;
            for (counter, key) in embedding.iter_mut().zip(["embedded", "failed", "pending"]) {
                *counter += reply["embeddings"][key].as_u64().unwrap_or_default();
            }
            let result: ImportResult = serde_json::from_value(reply)
                .map_err(|_| Error::new("connection_lost", "invalid import result"))?;
            total.add(result);
            if stopped {
                return Err(recovery(interrupted(), total.committed));
            }
            #[cfg(feature = "test-hooks")]
            if total.committed == BATCH_SIZE
                && std::env::var("MEMI_TEST_FAULT").as_deref()
                    == Ok("pause_after_first_batch:import")
            {
                tokio::select! {
                    _ = interrupt.recv() => return Err(recovery(interrupted(), total.committed)),
                    _ = terminate.recv() => return Err(recovery(interrupted(), total.committed)),
                    _ = tokio::time::sleep(Duration::from_secs(8)) => {},
                }
            }
            if ended {
                break;
            }
        }
        total.ids.clear();
        total.skipped_ids.clear();
        total.conflicting_versions.clear();
        let refused = !total.rejected.is_empty();
        let mut result = ops::encode(total)?;
        if wait.is_some() {
            result["embeddings"] =
                json!({"embedded":embedding[0],"failed":embedding[1],"pending":embedding[2]});
        }
        if refused {
            // D8: records refused by the vocabularies; the rest is imported. Exit 3.
            result["ok"] = json!(false);
            return Ok(Outcome::DiagnosticFailure("import", result));
        }
        Ok(Outcome::Result("import", result))
    }

    async fn export_okf(
        &self,
        config: &Config,
        path: &std::path::Path,
        scope: &str,
    ) -> Result<Outcome> {
        let deadline = tokio::time::Instant::now() + config.deadline.value;
        let ceiling = self.privacy.unwrap_or(Privacy::Normal);
        let mut params = ops::request(ExportRequest {
            scope: Some(scope.to_owned()),
            privacy: Some(ceiling),
            include_forgotten: false,
            include_vectors: false,
        })?;
        params["_meta"] = json!({"timeout_ms":wait_millis(config.deadline.value)?});
        let mut bundle = okf::Bundle::default();
        let exchange = async {
            let (mut client, mut shared);
            let connection = if let Some(batch) = &self.batch {
                shared = batch.lock().await;
                &mut *shared
            } else {
                client = self.connect(config).await?;
                &mut client
            };
            crate::protocol::require_export_selection(connection.export_selection)?;
            connection
                .exchange("export", params, false, |item| {
                    bundle.record(scope, item);
                    Ok(())
                })
                .await
                .map_err(|error| {
                    let required = error
                        .details
                        .as_ref()
                        .and_then(|details| details["required_privacy"].as_str())
                        .and_then(Privacy::parse);
                    match required {
                        Some(level) if error.code == "invalid_argument" && level > ceiling => {
                            okf::publication_refused(level)
                        }
                        _ => error,
                    }
                })
        };
        let result = tokio::select! {
            biased;
            _ = tokio::signal::ctrl_c() => return Err(Error::new("interrupted", "export interrupted")),
            result = tokio::time::timeout_at(deadline, exchange) => result.map_err(|_| crate::protocol::deadline_error())??,
        };
        let level = bundle.check(&result, ceiling)?;
        let report = okf::publish(path, scope, bundle)?;
        if level > Privacy::Normal {
            eprintln!(
                "warning: OKF is a public copy without privacy enforcement ({} scope).",
                level.as_str()
            );
        }
        Ok(Outcome::Result("export", report))
    }

    async fn export(
        &self,
        config: &Config,
        path: Option<&std::path::Path>,
        request: ExportRequest,
    ) -> Result<Outcome> {
        if path.is_none() && (self.pretty || self.text || self.batch.is_some()) {
            return Err(Error::usage(
                "export to stdout requires NDJSON output outside a batch",
            ));
        }
        use tokio::signal::unix::{SignalKind, signal};
        let mut interrupt = signal(SignalKind::interrupt()).map_err(wait_signal_error)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(wait_signal_error)?;
        let deadline = tokio::time::Instant::now()
            .checked_add(config.deadline.value)
            .ok_or_else(|| Error::usage("export deadline is out of range"))?;
        let selected = request.selected();
        let mut params = ops::request(request)?;
        params["_meta"] = json!({"timeout_ms":wait_millis(config.deadline.value)?});
        let exchange = async {
            let (mut client, mut shared);
            let connection = if let Some(batch) = &self.batch {
                shared = batch.lock().await;
                &mut *shared
            } else {
                client = self.connect(config).await?;
                &mut client
            };
            if selected {
                crate::protocol::require_export_selection(connection.export_selection)?;
            }
            let io_error =
                |e: io::Error| Error::new("io_error", format!("cannot write export file: {e}"));
            let mut file = None;
            let mut first = true;
            let mut output_error = None;
            let result = connection
                .exchange("export", params, false, |item| {
                    if first {
                        first = false;
                        if item["type"] != "header" {
                            return Err(Error::new(
                                "protocol_mismatch",
                                "export did not begin with a header",
                            ));
                        }
                    }
                    if let Some(path) = path {
                        if output_error.is_none() {
                            let mut write = || -> Result<()> {
                                if file.is_none() {
                                    let parent = path
                                        .parent()
                                        .filter(|p| !p.as_os_str().is_empty())
                                        .unwrap_or_else(|| std::path::Path::new("."));
                                    let temp = tempfile::Builder::new()
                                        .prefix(".memi-export-")
                                        .tempfile_in(parent)
                                        .map_err(io_error)?;
                                    file = Some(io::BufWriter::new(temp));
                                }
                                let file = file.as_mut().unwrap();
                                serde_json::to_writer(&mut *file, &item)
                                    .map_err(|e| io_error(e.into()))?;
                                writeln!(file).map_err(io_error)
                            };
                            // Consume the reply even after a local write error, so a batch can
                            // continue using the connection.
                            output_error = write().err();
                        }
                        Ok(())
                    } else {
                        write_ndjson(&item)
                    }
                })
                .await?;
            if let Some(error) = output_error {
                return Err(error);
            }
            if first {
                return Err(Error::new("protocol_mismatch", "export returned no header"));
            }
            if let (Some(file), Some(path)) = (file, path) {
                use std::os::fd::IntoRawFd;
                let (file, temp_path) = file
                    .into_inner()
                    .map_err(|e| io_error(e.into_error()))?
                    .into_parts();
                file.sync_all().map_err(io_error)?;
                // Close before publishing and surface any late error instead of
                // relying on File::drop, which ignores close errors.
                if unsafe { libc::close(file.into_raw_fd()) } != 0 {
                    return Err(io_error(io::Error::last_os_error()));
                }
                // Sync and close can block past the deadline or a pending signal.
                tokio::task::yield_now().await;
                if tokio::time::Instant::now() >= deadline {
                    return Err(crate::protocol::deadline_error());
                }
                temp_path.persist(path).map_err(|e| io_error(e.error))?;
            }
            Ok::<_, Error>(result)
        };
        let result = tokio::select! {
            biased;
            _ = interrupt.recv() => return Err(Error::new("interrupted", "export interrupted")),
            _ = terminate.recv() => return Err(Error::new("interrupted", "export interrupted")),
            result = tokio::time::timeout_at(deadline, exchange) => result.map_err(|_| crate::protocol::deadline_error())??,
        };
        if (path.is_none() || self.text)
            && let Some(count) = result["dropped_derivatives"]
                .as_u64()
                .filter(|count| *count > 0)
        {
            eprintln!(
                "warning: {count} derived records omitted because required premises are unavailable."
            );
        }
        if path.is_some() {
            Ok(Outcome::Result("export", result))
        } else {
            Ok(Outcome::Silent)
        }
    }

    async fn follow(&self, config: &Config, mut request: FollowRequest) -> Result<Outcome> {
        if self.pretty || self.text {
            return Err(Error::usage("streams require NDJSON output"));
        }
        let has_count = request.until_count.is_some();
        let mut client = self.connect(config).await?;
        let mut cursor = if let Some(since) = request.events.since {
            since
        } else {
            // An empty kind matches no events, so the page reports just the current head.
            let deadline = tokio::time::Instant::now()
                .checked_add(config.deadline.value)
                .ok_or_else(|| Error::usage("deadline is too large"))?;
            let head = client
                .request(
                    EventsRequest::META.method,
                    json!({"kinds":[""]}),
                    deadline,
                    self.no_touch,
                    false,
                )
                .await?;
            let since = head["next_since"]
                .as_i64()
                .ok_or_else(|| Error::new("connection_lost", "invalid event cursor from server"))?;
            request.events.since = Some(since);
            since
        };
        let mut count = 0;
        let mut params = ops::request(request)?;
        self.apply_read_privacy(FollowRequest::META.method, &mut params);
        let completed = tokio::select! {
            result = client.exchange(FollowRequest::META.method, params, false, |event| {
                write_ndjson(&event)?;
                cursor = event["seq"].as_i64().unwrap_or(cursor);
                count += 1;
                Ok(())
            }) => result?,
            _ = tokio::signal::ctrl_c() => json!({
                "type":"done", "reason":"interrupted", "complete":false,
                "next_since":cursor, "count":count, "omitted":null,
            }),
        };
        write_ndjson(&completed)?;
        let code = match completed["reason"].as_str() {
            Some("server_stopping") => 2,
            Some("lagged") => 3,
            Some("interrupted") => 4,
            Some("timeout") if has_count => 4,
            _ => 0,
        };
        Ok(Outcome::Exit(code))
    }

    async fn exec(
        &self,
        config: &Config,
        input: Option<&std::path::Path>,
        stop: bool,
    ) -> Result<Outcome> {
        if self.pretty || self.text {
            return Err(Error::usage("streams require NDJSON output"));
        }
        let source = if let Some(path) = input {
            std::fs::read_to_string(path)
        } else {
            let mut input = String::new();
            io::stdin().read_to_string(&mut input).map(|_| input)
        }
        .map_err(|error| Error::usage(format!("cannot read batch: {error}")))?;
        let mut lines = Vec::new();
        for (index, line) in source.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid =
                |message: &str| Error::usage(format!("batch line {}: {message}", index + 1));
            let words = shlex::split(line).ok_or_else(|| invalid("invalid quoting"))?;
            if words
                .iter()
                .any(|word| word == "-" || word == "--follow" || word.ends_with("=-"))
            {
                return Err(invalid(
                    "standard input and following are unavailable in a batch",
                ));
            }
            let parsed = parse_cli_from(std::iter::once("memi".to_owned()).chain(words))
                .map_err(|error| invalid(&error.to_string()))?;
            if matches!(
                parsed.command,
                Cmd::Serve(_)
                    | Cmd::Server { .. }
                    | Cmd::Mcp { .. }
                    | Cmd::Exec { .. }
                    | Cmd::Export { out: None, .. }
                    | Cmd::Import { input: None, .. }
            ) {
                return Err(invalid("command is unavailable in a batch"));
            }
            if matches!(
                parsed.command,
                Cmd::Export {
                    format: ExportFormat::Jsonl,
                    ..
                }
            ) && ((!self.scope.is_empty() && parsed.scope.is_empty())
                || (self.privacy.is_some() && parsed.privacy.is_none()))
            {
                return Err(invalid(
                    "export selectors must be explicit on the batch line",
                ));
            }
            lines.push((index + 1, parsed));
        }
        let shared = if lines.is_empty() {
            None
        } else {
            Some(std::sync::Arc::new(tokio::sync::Mutex::new(
                self.connect(config).await?,
            )))
        };
        let (mut succeeded, mut failed, mut code) = (0, 0, 0);
        let mut reason = "complete";
        for (line, mut cli) in lines {
            cli.batch = shared.clone();
            cli.no_touch |= self.no_touch;
            cli.deadline = cli
                .deadline
                .or(self.deadline)
                .or(Some(config.deadline.value));
            cli.config = cli.config.or_else(|| self.config.clone());
            if cli.scope.is_empty() {
                cli.scope.clone_from(&self.scope);
                cli.inherited_scope = !cli.scope.is_empty();
            }
            let (mut result, abort) = match Box::pin(cli.run()).await {
                Ok(Outcome::DiagnosticFailure(_, result)) => {
                    failed += 1;
                    if code == 0 {
                        code = 3;
                    }
                    (result, stop)
                }
                Ok(outcome) => {
                    succeeded += 1;
                    let value = match outcome {
                        Outcome::Result(_, result) => {
                            warn_degraded(&result, self.quiet || cli.quiet);
                            result
                        }
                        Outcome::Version => json!({"version":crate::VERSION,"build":crate::BUILD}),
                        _ => unreachable!("streaming and server commands rejected up front"),
                    };
                    (render::ok(value), false)
                }
                Err(error) => {
                    failed += 1;
                    if code == 0 {
                        code = error.exit_code();
                    }
                    let connection_broken = matches!(
                        error.code.as_str(),
                        "timeout" | "connection_lost" | "interrupted"
                    );
                    (render::error(&error), stop || connection_broken)
                }
            };
            result["line"] = json!(line);
            write_ndjson(&result)?;
            if abort {
                reason = "error";
                break;
            }
        }
        write_ndjson(
            &json!({"type":"done", "reason":reason, "succeeded":succeeded, "failed":failed}),
        )?;
        Ok(Outcome::Exit(code))
    }

    async fn writing_operation<T: Operation>(
        &self,
        config: &Config,
        bound: Option<Duration>,
        request: T,
    ) -> Result<Value> {
        let Some(bound) = bound else {
            return self.operation(config, request).await;
        };
        let mut params = ops::request(request)?;
        params["wait_ms"] = json!(wait_millis(bound)?);
        self.waiting_request(config, T::META.method, params, bound, true)
            .await
    }

    async fn waiting_request(
        &self,
        config: &Config,
        method: &str,
        mut params: Value,
        bound: Duration,
        mutation: bool,
    ) -> Result<Value> {
        use tokio::{
            signal::unix::{SignalKind, signal},
            time::Instant,
        };
        let mut interrupt = signal(SignalKind::interrupt()).map_err(wait_signal_error)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(wait_signal_error)?;
        let mut recovery = None;
        let mut sent = false;
        // The server owns the wait deadline so its recovery arrives before the client gives up.
        let deadline = if bound.is_zero() {
            None
        } else {
            Some(
                Instant::now()
                    .checked_add(bound.saturating_add(config.deadline.value))
                    .ok_or_else(|| Error::usage("wait timeout is out of range"))?,
            )
        };
        self.apply_read_privacy(method, &mut params);
        params["_meta"] = json!({"no_touch":self.no_touch});
        let exchange = async {
            let (mut client, mut shared);
            let connection = if let Some(batch) = &self.batch {
                shared = batch.lock().await;
                &mut *shared
            } else {
                client = self.connect(config).await?;
                &mut client
            };
            sent = true;
            connection
                .exchange(method, params, mutation, |item| {
                    if item["type"] == "committed" {
                        recovery = item.get("recovery").cloned();
                    }
                    Ok(())
                })
                .await
        };
        let mut result = tokio::select! {
            biased;
            result = exchange => result,
            _ = interrupt.recv() => Err(Error::new("interrupted", "wait interrupted")),
            _ = terminate.recv() => Err(Error::new("interrupted", "wait interrupted")),
            _ = async { match deadline {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            } } => Err(crate::protocol::deadline_error()),
        };
        if let Err(error) = &mut result
            && mutation
            && sent
            && (error.recovery.is_none()
                || error
                    .recovery
                    .as_ref()
                    .is_some_and(|r| r["outcome"] == "unknown"))
            && matches!(
                error.code.as_str(),
                "interrupted" | "timeout" | "connection_lost"
            )
        {
            error.recovery = Some(recovery.unwrap_or_else(|| json!({"outcome":"unknown"})));
        }
        result
    }

    async fn operation<T: Operation>(&self, config: &Config, params: T) -> Result<Value> {
        self.request(
            config,
            T::META.method,
            ops::request(params)?,
            !T::META.read_only,
        )
        .await
    }

    fn apply_read_privacy(&self, method: &str, params: &mut Value) {
        if let Some(level) = self.privacy
            && (ops::accepts_read_privacy(method)
                || (method == "write" && params.get("operation").is_some()))
        {
            params["privacy"] = json!(level);
        }
    }

    async fn request(
        &self,
        config: &Config,
        method: &str,
        mut params: Value,
        mutation: bool,
    ) -> Result<Value> {
        self.apply_read_privacy(method, &mut params);
        if let Some(shared) = &self.batch {
            return shared
                .lock()
                .await
                .request(
                    method,
                    params,
                    tokio::time::Instant::now() + config.deadline.value,
                    self.no_touch,
                    mutation,
                )
                .await;
        }
        let call = || async {
            let deadline = tokio::time::Instant::now()
                .checked_add(config.deadline.value)
                .ok_or_else(|| Error::usage("deadline is too large"))?;
            self.connect_at(config, deadline)
                .await?
                .request(method, params.clone(), deadline, self.no_touch, mutation)
                .await
        };
        match call().await {
            Err(error)
                if config.url.value.is_none()
                    && config.start_server.value
                    && error.code == "daemon_unavailable" =>
            {
                lifecycle::start(
                    &config.paths,
                    &self.serve_args(&ServeOptions::default())?,
                    Duration::from_secs(10),
                )
                .await?;
                call().await
            }
            result => result,
        }
    }
}

enum Outcome {
    Version,
    Silent,
    Exit(u8),
    Result(&'static str, Value),
    DiagnosticFailure(&'static str, Value),
}

/// The seven primary commands, in the order `--help` lists them (the rest follow under their own
/// heading).
const PRIMARY: [&str; 7] = [
    "context", "recall", "get", "write", "query", "catalog", "history",
];

/// Top-level help with the primary commands apart from the administrative and operational ones.
fn group_help(command: Command) -> Command {
    let line = |sub: &Command| {
        let about = sub
            .get_about()
            .map(|about| about.to_string())
            .unwrap_or_default();
        let about = about
            .split(". ")
            .next()
            .unwrap_or_default()
            .trim_end_matches('.');
        let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("  {:<13}{about}", sub.get_name())
    };
    let primary: Vec<String> = PRIMARY
        .iter()
        .filter_map(|name| command.find_subcommand(name))
        .map(line)
        .collect();
    let others: Vec<String> = command
        .get_subcommands()
        .filter(|sub| !PRIMARY.contains(&sub.get_name()) && sub.get_name() != "help")
        .map(line)
        .collect();
    let template = format!(
        "{{about-with-newline}}\n{{usage-heading}} {{usage}}\n\nPrimary commands:\n{}\n\nOther commands:\n{}\n  help         Print this message or the help of the given subcommand(s)\n\nOptions:\n{{options}}",
        primary.join("\n"),
        others.join("\n"),
    );
    command.help_template(template)
}

fn parse_cli_from<T: Into<std::ffi::OsString> + Clone>(
    args: impl IntoIterator<Item = T>,
) -> std::result::Result<Cli, clap::Error> {
    fn add_render_flag(mut command: Command) -> Command {
        let subcommands = command
            .get_subcommands()
            .map(|sub| sub.get_name().to_owned())
            .collect::<Vec<_>>();
        for name in subcommands {
            command = command.mut_subcommand(&name, |sub| {
                let sub = add_render_flag(sub);
                sub.arg(
                    Arg::new("render_text")
                        .long("text")
                        .action(ArgAction::SetTrue)
                        .help("Render human-readable output"),
                )
            });
        }
        command
    }
    fn render_flag(matches: &ArgMatches) -> bool {
        matches.subcommand().is_some_and(|(_, sub)| {
            sub.try_get_one::<bool>("render_text")
                .ok()
                .flatten()
                .copied()
                .unwrap_or(false)
                || render_flag(sub)
        })
    }
    let args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    let command = group_help(add_render_flag(Cli::command()));
    let global = |id| {
        command
            .get_arguments()
            .find(|arg| arg.get_id() == id)
            .expect("transfer selector is a global argument")
            .clone()
    };
    let scope = global("scope");
    let privacy = global("privacy");
    let mut command = command
        .mut_subcommand("maintenance", |sub| {
            sub.mut_subcommand("describe-scope", |sub| {
                sub.arg(privacy.clone().help(
                    "Set the scope's stored privacy level; normal clears the override",
                ))
            })
        })
        .mut_subcommand("write", |sub| {
            sub.arg(
                privacy
                    .clone()
                    .help("Only applies to reads inside a named operation"),
            )
        })
        .mut_subcommand("lua", |sub| {
            sub.mut_subcommand("eval", |sub| {
                sub.arg(privacy.clone().help(
                    "Highest scope privacy level for reads inside the program (default: normal). Exact scopes still count",
                ))
            })
        });
    // Keep global argument parsing unchanged, but don't advertise privacy on writes that ignore it.
    let hidden = privacy.clone().hide(true);
    for (group, actions) in [
        ("config", &["init"][..]),
        ("embeddings", &["reindex", "retry"]),
        ("entity", &["add", "set", "alias", "unalias", "remove"]),
        ("link", &["add", "remove"]),
        (
            "maintenance",
            &[
                "consolidate",
                "used",
                "invalidate",
                "restore",
                "forget",
                "purge",
            ],
        ),
        ("package", &["apply", "bind", "unbind"]),
        ("saved", &["add", "remove"]),
        ("server", &["start", "restart", "stop"]),
        ("sources", &["sync"]),
    ] {
        command = command.mut_subcommand(group, |mut sub| {
            for action in actions {
                sub = sub.mut_subcommand(*action, |leaf| leaf.arg(hidden.clone()));
            }
            sub
        });
    }
    let matches = command
        .mut_subcommand("serve", |sub| sub.arg(hidden.clone()))
        .mut_subcommand("link", |sub| sub.arg(hidden))
        .mut_subcommand("export", |sub| {
            sub.arg(
                scope
                    .clone()
                    .help("Export one literal scope; no pattern expansion"),
            )
            .arg(privacy.clone().help(
                "Inclusive export limit: normal, private, confidential (JSONL default: all levels)",
            ))
        })
        .mut_subcommand("import", |sub| {
            // Recognize misplaced global selectors only to reject them, not as import options.
            sub.arg(scope.hide(true)).arg(privacy.hide(true))
        })
        .try_get_matches_from(&args)?;
    let mut cli = Cli::from_arg_matches(&matches)?;
    if let Cmd::Export { format, .. } = &cli.command {
        // Clap can shadow a global argument supplied on both sides of the subcommand.
        for flag in ["--scope", "--privacy"] {
            if args
                .iter()
                .skip(1)
                .take_while(|arg| *arg != "--")
                .filter_map(|arg| arg.to_str())
                .filter(|arg| {
                    *arg == flag || arg.strip_prefix(flag).is_some_and(|s| s.starts_with('='))
                })
                .count()
                > 1
            {
                let command = match format {
                    ExportFormat::Okf => "OKF export",
                    ExportFormat::Jsonl => "export",
                };
                return Err(clap::Error::raw(
                    ErrorKind::ArgumentConflict,
                    format!("{command} accepts only one {flag}"),
                ));
            }
        }
    }
    cli.text |= render_flag(&matches);
    if cli.text && cli.pretty {
        return Err(clap::Error::raw(
            ErrorKind::ArgumentConflict,
            "--pretty and --text cannot be used together",
        ));
    }
    Ok(cli)
}

pub async fn main() -> ExitCode {
    let mut cli = match parse_cli_from(std::env::args_os()) {
        Ok(cli) => cli,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp
                    | ErrorKind::DisplayVersion
                    | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) =>
        {
            let code = error.exit_code();
            let _ = error.print();
            return ExitCode::from(code as u8);
        }
        Err(error) => {
            // Keep redirected files clean even when a streaming command fails before dispatch.
            let streaming = Cli::command()
                .ignore_errors(true)
                .try_get_matches()
                .is_ok_and(|args| {
                    args.subcommand_matches("saved")
                        .is_some_and(|saved| saved.subcommand_name() == Some("show"))
                        || args.subcommand_matches("export").is_some_and(|export| {
                            !export
                                .get_one::<ExportFormat>("format")
                                .is_some_and(|format| matches!(format, ExportFormat::Okf))
                        })
                });
            return fail(&Error::usage(error.to_string()), false, streaming);
        }
    };
    // Load logging only after clap has handled help/version; enable no logging on quiet clients.
    let serving = matches!(cli.command, Cmd::Serve(_));
    if serving {
        cli.quiet = false;
    }
    init_logs(serving, cli.quiet, cli.verbose, cli.log_format);
    match cli.run().await {
        Ok(Outcome::Silent) => ExitCode::SUCCESS,
        Ok(Outcome::Exit(code)) => ExitCode::from(code),
        Ok(Outcome::Version) => {
            println!("memi {}", crate::VERSION_DISPLAY);
            ExitCode::SUCCESS
        }
        Ok(Outcome::Result(method, result)) => {
            if cli.text {
                println!("{}", render::text(method, &result));
            } else {
                warn_degraded(&result, cli.quiet);
                print_json(&render::ok(result), cli.pretty, io::stdout().lock());
            }
            ExitCode::SUCCESS
        }
        Ok(Outcome::DiagnosticFailure(method, result)) => {
            if cli.text {
                println!("{}", render::text(method, &result));
            } else {
                print_json(&result, cli.pretty, io::stdout().lock());
            }
            ExitCode::from(3)
        }
        Err(error) => fail(
            &error,
            cli.pretty,
            serving
                || matches!(
                    cli.command,
                    Cmd::Mcp { .. }
                        | Cmd::Export {
                            format: ExportFormat::Jsonl,
                            ..
                        }
                        | Cmd::Saved {
                            action: SavedAction::Show { .. }
                        }
                ),
        ),
    }
}

fn warn_degraded(result: &Value, quiet: bool) {
    if !quiet {
        for diagnostic in render::degradation(result) {
            eprintln!("warning: {diagnostic}");
        }
    }
}

fn fail(error: &Error, pretty: bool, serving: bool) -> ExitCode {
    if serving {
        print_json(&render::error(error), false, io::stderr().lock());
    } else {
        print_json(&render::error(error), pretty, io::stdout().lock());
    }
    ExitCode::from(error.exit_code())
}

fn write_ndjson(value: &Value) -> Result<()> {
    let mut out = io::stdout().lock();
    let error = |_| Error::new("connection_lost", "could not write stream output");
    serde_json::to_writer(&mut out, value).map_err(error)?;
    out.write_all(b"\n")
        .and_then(|_| out.flush())
        .map_err(|_| Error::new("connection_lost", "could not write stream output"))
}

fn print_json(value: &Value, pretty: bool, mut out: impl Write) {
    let written = if pretty {
        serde_json::to_writer_pretty(&mut out, value)
    } else {
        serde_json::to_writer(&mut out, value)
    };
    if written.is_ok() {
        let _ = writeln!(out);
    }
}

fn init_logs(serving: bool, quiet: bool, verbosity: u8, format: Option<LogFormat>) {
    if quiet {
        return;
    }
    let level = match verbosity {
        0 if !serving => "warn",
        0 | 1 => "info",
        _ => "debug",
    };
    let mut filter = ["MEMI_LOG", "RUST_LOG"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .and_then(|value| EnvFilter::try_new(value).ok())
        .unwrap_or_else(|| EnvFilter::new(level));
    if verbosity > 0 {
        filter = filter.add_directive(level.parse().expect("valid level"));
    }
    let logger = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .with_ansi(false);
    match format.unwrap_or(LogFormat::Text) {
        LogFormat::Text => {
            let _ = logger.try_init();
        }
        LogFormat::Json => {
            let _ = logger.json().try_init();
        }
    }
}
