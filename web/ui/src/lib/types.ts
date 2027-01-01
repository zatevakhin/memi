/** What the reads return, as far as the page uses it. The server's definitions are in src/ui and src/ops. */

export type FieldType = 'string' | 'integer' | 'number' | 'boolean' | 'enum' | 'date' | 'datetime' | 'entity';
export type FieldDef = {
  type: FieldType; description?: string; required?: boolean; default?: unknown; values?: string[]; accepts?: string[];
};
/** Characters, not bytes. At least one of the two is there. */
export type Limit = { warn_above?: number; refuse_above?: number };
type Scalar = string | number | boolean;
export type TypeDef = {
  name: string; package: string; kind: string; description: string; behavior: string;
  fields: Record<string, FieldDef>; identity?: string[];
  /** The four settings. One that is not set is absent. */
  expire?: { after: string; when?: Record<string, Scalar | Scalar[]> };
  forget?: { after?: string; drop_embedding?: boolean; only_if_linked?: boolean };
  limits?: { summary?: Limit; fields?: Record<string, Limit> };
  embed?: boolean;
};
export type KindDef = { name: string; package: string; description: string };
export type EntityTypeDef = { name: string; package: string; description: string; pattern?: string | null; case?: string; examples?: string[] };
export type RelationDef = { name: string; package: string; description: string; inverse?: string | null; from?: string[]; to?: string[]; roles?: string[] };
export type ViewDef = {
  name: string; package: string | null; scope: string | null; description: string;
  parameters: Record<string, FieldDef>; columns: string[];
  version?: number; implementation?: 'query' | 'lua'; available?: boolean;
  lua?: string; query?: { type?: string };
};
export type PackageDef = { name: string; description: string; version: number; bindings?: string[] };
export type CatalogResult = {
  packages?: PackageDef[]; types?: TypeDef[]; kinds?: KindDef[]; entities?: EntityTypeDef[];
  relations?: RelationDef[]; views?: ViewDef[]; operations?: ViewDef[]; scopes?: ScopeInfo[];
};
export type { Privacy } from './privacy.svelte';
import type { Privacy } from './privacy.svelte';
export type Warning = { code: string; message: string; counts?: Partial<Record<Privacy, number>> };
export type ScopeInfo = { scope: string; live?: number; privacy?: Privacy; description?: string | null };

/** The part of a record that names it. `fields` and `text` are there when nobody gave it a summary. */
export type Named = { summary: string; type?: string | null; fields?: Record<string, unknown>; text?: string };

export type ActivityRecord = Named & { id: string; scope: string; kind: string; type: string | null; state: string };
export type ActivityEntity = { id: string; key: string; name: string | null };
export type Change = {
  seq: number; time: string; kind: string; scope: string | null; ids: string[]; data: Record<string, unknown>;
  records: ActivityRecord[]; entities?: ActivityEntity[]; undescribed: number;
};
export type ActivityPrivacy = { reset?: boolean; warnings?: Warning[] };
export type Recent = ActivityPrivacy & { events: Change[]; covers_from: string | null; expired: boolean };

export type List<T> = { items: T[]; total: number };
export type Member = { id: string; key?: string; scope?: string; label: string; fields?: Record<string, unknown>; text?: string; connections: number; /** Only records that are not current mention it. */ past?: boolean };
export type GroupRef = { kind: string } | { type: string } | { entity_type: string };
export type Via = 'field' | 'relation' | 'derived' | 'mention';
export type Connected = { from: GroupRef; to: GroupRef; via: Via; name?: string; count: number };
export type RecordGroup = { type?: string; kind: string; records: number; identity_field?: string; members: Member[] };
export type EntityGroup = { type: string; entities: number; records: number; members: Member[] };
export type Overview = {
  warnings?: Warning[];
  records: number;
  scopes: List<{ scope: string; records: number }>;
  kinds: List<{ kind: string; records: number }>;
  record_types: List<RecordGroup>;
  entity_types: List<EntityGroup>;
  topics: List<{ topic: string; records: number }>;
  connections: List<Connected>;
  topic_connections: List<{ topics: [string, string]; records: number }>;
};

export type Stats = { states: Record<string, number> };

export type Entity = {
  id: string; key: string; type: string; name: string | null; aliases: string[]; live: number; memories: number; relations: number;
  /** By state; an older server does not say. */
  not_live?: Record<string, number>;
  /** Only in the order of the overview's members. */
  connections?: number;
};
export type Entities = { entities: Entity[]; total: number; next_cursor: string | null };

export type Issue = { field: string; code: string; reason: string; rejected?: unknown };
export type Link = { from: string; to: string; relation: string; role?: string; since?: string; until?: string };
export type ThingRelation = Link & { entity: { id: string; key: string; name: string | null } };
export type Memory = {
  id: string; scope: string; kind: string; type: string | null; summary: string; text?: string; rendered_text?: string | null;
  source: string; recorded_by?: string; origin?: string; observed_at?: string; change_reason?: string;
  references?: { locator: string; description?: string }[];
  entities: string[]; topics: string[]; importance: number; pinned: boolean; state: string; status_reason: string | null;
  version: number; metadata: Record<string, unknown> | null;
  /** `reason` is there when the type is why there is no embedding: it has none, or forgetting dropped it. */
  embedding: { state: string; reason?: 'type' | 'forgotten'; error?: { code: string; message: string } };
  created_at: string; updated_at: string; expires_at: string | null; invalidated_at: string | null; forgotten_at: string | null;
  /** Who set the end, also an explicit "never". */
  expires_at_source?: 'type' | 'manual';
  /** Why an expired record is not forgotten yet, when its type forgets. */
  forget_wait?: 'managed' | 'pinned' | 'delay' | 'link';
  /** More about `link`, only for a reader who may know it. */
  forget_wait_detail?: 'privacy';
  forgotten_by?: 'type' | 'manual';
  fields: Record<string, unknown>;
  validation: { status: string; issues?: Issue[] };
  authority?: string; authority_locator?: string;
  support?: string; derived_from?: { id: string; state: string; reason?: string }[];
};
export type MemoryDetails = Memory & {
  privacy?: Privacy;
  links: { outgoing: Link[]; incoming: Link[] };
  relations?: { outgoing: ThingRelation[]; incoming: ThingRelation[] };
  near_duplicates?: { id: string; similarity: number }[];
  derived_relations?: { relation: string; from: string; to: string; supported_by: string[] }[];
};
export type GetResult = { memories: MemoryDetails[]; missing: string[] };
export type QueryResult = { items: Memory[]; next_cursor?: string; warnings?: Warning[]; view?: { name: string; columns?: string[] } };
export type ComputedResult = { value: unknown; view: { name: string; version: number }; warnings: Warning[] };
export type Lead = { id: string; scope: string } & ({ via: 'relation'; relation: string; direction: string } | { via: 'entity'; entity: string });
export type Parts = { keyword: number; semantic: number; structured: number; importance: number; activation: number; pinned: number };
/** A signal that did not find the record has no rank, which is not the same as a contribution of 0. */
export type Explanation = {
  keyword: { rank: number | null; score: number | null };
  semantic: { rank: number | null; score: number | null; similarity: number | null };
  topics: string[]; entities: string[];
  activation: { value: number; contribution: number; uses: number; last_use: string };
  weights: { relevance: number; importance: number; activation: number; pinned: number };
};
export type Match = Memory & { snippet: string; score: number; parts: Parts; explain: Explanation; leads?: Lead[] };
export type RecallResult = {
  results: Match[]; degraded?: { signal: string; reason: string; message?: string }[]; warnings: Warning[];
};
export type ContextItem = { section: string; id: string; scope: string; kind: string; summary: string };
export type ContextResult = {
  items: ContextItem[]; text: string; used_chars: number; truncated: boolean;
  degraded?: RecallResult['degraded']; searched_scopes: string[]; warnings: RecallResult['warnings'];
};
export type Condition = { field: string; op: string; value: unknown };
export type Tally = { warnings?: Warning[]; records: number; groups: { type: string | null; kind: string; records: number }[]; fields?: Record<string, number> };
export type EntityRelation = Link & { outgoing: boolean; other: GraphNode; supported_by?: string[] };
export type EntityRelations = { relations: EntityRelation[]; total: number };
export type HistoryResult = { id: string; versions: { version: number; replaced_at: string; snapshot: Memory }[] };

export type GraphNode = {
  kind: 'memory' | 'entity'; id: string; key?: string; name?: string | null; aliases?: string[]; description?: string | null;
  memories?: number; relations?: number; scope?: string; memory_kind?: string; state?: string; summary?: string;
};
export type GraphEdge = { from: string; to: string; relation: string; role?: string; similarity?: number; supported_by?: string[] };
export type GraphResult = { nodes: GraphNode[]; edges: GraphEdge[]; truncated: boolean; memories: MemoryDetails[] };

export type EmbeddingStatus = {
  embedded: number; pending: number; failed: number;
  /** Live records whose type is not embedded, and all others. The first are in none of the numbers above. */
  excluded: number; eligible: number;
  last_error: { code: string; message: string } | null; circuit: string; worker: string; endpoint?: string | null;
  model: string | null; dims: number | null; reembedding: boolean; last_success: string | null; consecutive_failures: number;
};
export type ServerStatus = {
  state: string; pid: number; version: string; build: string; protocol: number; started_at: string; socket: string;
  store: { path: string; schema: number; size_bytes: number };
  http: { enabled: boolean; address: string | null; url: string | null };
  mcp: { enabled: boolean; sessions: number; socket?: string; url?: string | null; token?: boolean; profiles?: string[] };
  api: { enabled: boolean; url: string | null; token: boolean };
  ui: { enabled: boolean; url: string | null };
  embedding: EmbeddingStatus;
  subsystems: Record<string, string | { state: string; error?: { code: string; message: string } }>;
  options: string[];
  config: Record<string, unknown>;
};
