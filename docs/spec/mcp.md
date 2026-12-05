# MCP Server & Assistant Installation Specification

This specification defines the `tokei-mcp` Model Context Protocol (MCP) server, its session state and tool suite, and its assistant installation subcommand.

## MCP Server (`mcp.server`)

### Server Identity, Capabilities, and Transport

> [spec:tokei:def:mcp]
> `tokei-mcp` is an MCP server binary (`name: "tokei-mcp"`, `version: CARGO_PKG_VERSION`) speaking MCP protocol version `2025-11-25` over standard input/output (`StdioTransport`). When invoked without a subcommand, it initializes `tracing_subscriber` logging to `stderr` (defaulting to the `warn` filter when `RUST_LOG` is unset or invalid), advertises the `tools` server capability, and serves seven tools via `TokeiMcpHandler`: `tokei_languages`, `tokei_analyze`, `tokei_summary`, `tokei_discovery`, `tokei_refactor`, `tokei_quick`, and `tokei_porting`. Successful tool results are packaged by `mcp_tool_response` as a `CallToolResult` containing both a pretty-printed JSON text block in `content` and a JSON object in `structured_content` (wrapping any non-object JSON value under a `"value"` field).

### Session Analysis Cache and State Model

> [spec:tokei:def:mcp.state+1]
> `AppState` is a bounded in-memory session store (holding up to 64 records, evicting the oldest entry in FIFO order once full) shared across tool calls behind an async mutex (`Arc<Mutex<AppState>>`). It maps monotonically assigned string identifiers of the form `analysis-<N>` (starting at `analysis-1` and incrementing by `1` on each insertion) to `AnalysisRecord` values. Each `AnalysisRecord` stores the `MachineOutput`, the repository root `cwd`, the resolved target `resolved_paths`, `AnalysisErrors` (containing `warnings`), and `AnalysisSections` tracking `SectionStatus { requested, present }` for each optional section (`fidelity`, `complexity`, `entities`, and `duplication`). View tools resolve a cached record by `analysisId` through `AppState::analysis` and `lookup_analysis`.

### Error Mapping

> [spec:tokei:req:mcp.error]
> Tool dispatch and execution failures—including unknown tool names (`unknown tool: <name>`), missing or invalid tool arguments, unknown `analysisId` lookups (`unknown analysisId: <id>`), I/O errors (`io error: ...`), and JSON serialization errors (`json error: ...`)—MUST be represented as `AppError` and converted via `AppError::into_call_tool_error` into an MCP `CallToolError` carrying the diagnostic message, so the server reports `isError: true` in the tool call response without terminating the stdio session.

### Language Catalog Tool (`tokei_languages`)

> [spec:tokei:def:mcp.languages]
> The `tokei_languages` tool enumerates all languages supported by `tokei` from `LanguageType::list()`. Ignoring any supplied arguments, it returns a JSON object with `languages`—an array of `{ "language": <name>, "extensions": [...] }` entries—and `count` equal to the number of entries in `languages`.

### Analysis Input Validation (`tokei_analyze`)

> [spec:tokei:req:mcp.analyze.validation+1]
> Before scanning, `tokei_analyze` MUST validate all parameters and reject invalid inputs with `AppError::invalid_params`:
> - `cwd` MUST be present as a string and MUST be an absolute path.
> - `paths`, `exclude`, and `types`, when provided and non-null, MUST be JSON arrays of strings; every entry in `types` MUST parse as a valid `LanguageType`.
> - Boolean flags (`hidden`, `noIgnore`, `noIgnoreParent`, `noIgnoreDot`, `noIgnoreVcs`, `complexity`, `entities`, `duplicates`), when provided and non-null, MUST be JSON booleans.
> - `fidelity`, when omitted or `null`, defaults to `"tests"`; when provided, it MUST be a string parsing as `"tests"` or `"semantic"`.
> - `fidelityDepth`, when provided and non-null, MUST be either `"file"` or a non-negative integer representable as `usize`.
> - `detail`, when provided and non-null, MUST be a string equal to `"compact"` (the default) or `"full"`.
> - `sections`, when provided and non-null, MUST be a JSON array of strings restricted to `"languages"`, `"fidelity"`, `"complexity"`, `"entities"`, and `"duplication"` (deduplicated in encounter order), and MUST NOT be non-empty when `detail` is `"full"`.
> - `duplicateThreshold` defaults to `0.8` and, when provided and non-null, MUST be a JSON number within `[0.0, 1.0]`; `duplicateMinNodes` (default `10`) and `duplicateMinLines` (default `0`), when provided and non-null, MUST be non-negative `usize` integers.
> - `sortBy` on `tokei_summary`, when provided and non-null, MUST be a string equal to `"code"`, `"lines"`, `"comments"`, or `"blanks"`.

### Analysis Execution, Path Resolution, and Section Tracking (`tokei_analyze`)

> [spec:tokei:req:mcp.analyze.execution]
> When `paths` is omitted or empty, `tokei_analyze` MUST default to `["."]`. Relative entries in `paths` MUST be joined onto `cwd`, while absolute entries are preserved; every resolved path MUST exist on disk, otherwise `tokei_analyze` MUST fail with an `input path not found` error displaying the path relative to `cwd`. The tool MUST forward `exclude`, `hidden`, `noIgnore`, `noIgnoreParent`, `noIgnoreDot`, `noIgnoreVcs`, and `types` into `tokei::Config`, invoke `Languages::get_statistics_with_analysis` whenever any analysis option (`fidelity`, `complexity`, or `entities`) is enabled (or `Languages::get_statistics` otherwise), and when `duplicates` is `true` run `analyze_rust_duplication` over the `Rust` language statistics using the configured threshold and minimums while recording any duplication warnings in `errors.warnings`. It MUST build `MachineOutput::from_languages`, compute `availableSections` (`fidelity`, `complexity`, `entities`, `duplication`) with `{ "requested", "present" }` flags, store the `AnalysisRecord` in `AppState`, and return `analysisId`, `total`, `languages` (all counted languages sorted by code), `availableSections`, `errors`, and the effective `options`.

### Analysis Payload Detail, Section Filtering, and Path Relativization (`tokei_analyze`)

> [spec:tokei:req:mcp.analyze.output+1]
> `tokei_analyze` MUST shape the optional `"analysis"` field of its response according to `detail` and `sections`:
> - When `detail` is `"compact"` and `sections` is empty, the `"analysis"` key MUST be omitted from the response.
> - When `detail` is `"compact"` and `sections` is non-empty, `"analysis"` MUST include `"Total"` (if present) plus only the requested sections: `"languages"` includes every top-level key other than `"Total"`, `"Categories"`, `"Fidelity"`, `"Complexity"`, `"Entities"`, and `"Duplication"`, while `"fidelity"`, `"complexity"`, `"entities"`, and `"duplication"` include their respective capitalized keys when present.
> - When `detail` is `"full"`, `"analysis"` MUST contain the full serialized `MachineOutput`.
> Before truncating `"Fidelity"` trees to `fidelityDepth`, `tokei_analyze` MUST strip the `cwd` prefix from every `PathTree` so depth limits apply relative to `cwd`; before returning `"analysis"`, `present_analysis` MUST strip the `cwd` prefix from absolute `"path"` fields, absolute `"name"` fields on report objects containing `"stats"`, and `"cwd"` strings.

### One-Shot Quick Flow (`tokei_quick`)

> [spec:tokei:sem:mcp.quick]
> When `tokei_quick` is invoked with a JSON object of arguments (non-object inputs return an invalid-parameters error), it extracts any `limit` field, injects default values `"fidelity": "tests"` and `"entities": true` if those keys are not already present, calls `tokei_analyze` with the remaining arguments to compute and cache the analysis, and then invokes `tokei_summary` with the resulting `analysisId` and extracted `limit`, returning the summary response directly.

### Summary View (`tokei_summary`)

> [spec:tokei:req:mcp.summary+1]
> `tokei_summary` requires a valid cached `analysisId` and accepts optional `sortBy` (`"code"` default, `"lines"`, `"comments"`, or `"blanks"`) and `limit` (default `10`). It MUST return `analysisId`, `total`, `topLanguages` (sorted by `sortBy`, tie-broken by `"language"`, truncated to `limit`), `topFiles` (sorted by `sortBy`, tie-broken by `"path"`, truncated to `limit`, with `cwd`-relativized paths), `entitySummary`, `topComplexityFunctions` (truncated to `limit`), `topDuplicateGroups` (sorted by duplicated lines, tie-broken by `"kind"`, truncated to `limit`), `fidelitySummary`, `availableSections`, `errors`, `missingSections`, and `cwd`-relativized `paths`. When fidelity output is present, `fidelitySummary` MUST expose `mode` and `scopes` keyed by `"prod"` and `"test"` with `cwd`-relativized and depth-truncated `PathTree` hierarchies. `missingSections` MUST include `"complexity"` when `output.complexity` is absent, `"duplication"` when `output.duplication` is absent, `"fidelity"` when `output.fidelity` is absent, and `"entities"` when `output.entities` is absent.

### Discovery View (`tokei_discovery`)

> [spec:tokei:def:mcp.discovery+1]
> `tokei_discovery` projects a cached `AnalysisRecord` (with default `maxDepth: 3` and `limit: 10`) into an onboarding overview comprising `analysisId`, `profile` (`files`, `languages`, `lines`, `code`, `comments`, `blanks`, and relativized `paths`), `languages` (top languages by code with per-language entity totals), `directories`, `largestFiles` (top files by code), `testLocations`, `entityTotals`, `availableSections`, and `errors`. File paths are relativized against `cwd` via `display_path` (returning `"."` when equal to `cwd` and retaining the original path if outside `cwd`). `build_directory_rollups` aggregates each file into `"."` at depth `0` and each ancestor directory prefix up to `max(maxDepth, 1)`, totaling files, line metrics, test counts, `testFiles`, per-language code counts, and merged entities, sorted by code and truncated to `limit`. `testLocations` selects files whose entity `normalized.tests` is greater than `0` or whose path matches `is_test_like_path` (`tests/`, `test/`, `__tests__/`, `/tests/`, `/test/`, `/__tests__/`, `*_test.rs`, `*_test.py`, `*.test.{ts,tsx,js}`, `*.spec.{ts,tsx,js}`, or basename `test_*`), sorted by lines and truncated to `limit`.

### Refactor Hotspots and Deterministic Sorting (`tokei_refactor`)

> [spec:tokei:sem:mcp.refactor+1]
> When `tokei_refactor` is called on a cached `analysisId` (with default `limit: 10`), it builds `largeFiles` (top files by code), `complexityHotspots` (Rust function cyclomatic records containing `name`, relativized `path`, `scope`, `startLine`, `endLine`, and `cyclomatic`, truncated to `limit`), `duplicateHotspots` (Rust duplication groups containing `kind`, `scope`, `duplicatedLines`, `similarity`, `memberCount`, and relativized `members`, truncated to `limit`), `testFootprintByDirectory` (directory rollups up to depth `3` filtered to directories with `tests > 0` or `testFiles > 0`), `entityTotals`, `availableSections`, `missingSections` (listing `"complexity"`, `"duplication"`, and `"entities"` when the corresponding `MachineOutput` section is absent), and `errors`. Across view tools, `sort_objects` orders items deterministically in descending order of the selected numeric metric (`code`, `lines` falling back to `duplicatedLines`, `comments`, or `blanks`), breaking ties in descending lexicographical order of the tie-break string field (`"language"`, `"path"`, or `"kind"`).

### Porting Snapshot View (`tokei_porting`)

> [spec:tokei:def:mcp.porting]
> `tokei_porting` defines a stable before/after comparison snapshot over a cached `analysisId` parameterized by `maxDepth` (default `3`) and `limit` (default `10`). Its response contains `analysisId`, `snapshot` (aggregating `total`, `languages` sorted by code, `directories` rolled up to `maxDepth`, `largestFiles` sorted by code, `testLocations` sorted by lines, and `entityTotals`), `availableSections`, `errors`, and `cwd`-relativized `paths`.

## Assistant Installation (`mcp.install`)

### Target Selection and Exit Status (`tokei-mcp install`)

> [spec:tokei:req:mcp-install]
> The `tokei-mcp install` subcommand accepts optional `--claude` and `--codex` flags. When neither flag is supplied, `selected_clients` MUST target both Claude Code and Codex CLI in order (`Claude`, then `Codex`); when one or both flags are supplied, it MUST target only the requested client(s) (`Claude` before `Codex` if both are set). After processing all selected targets, if at least one registration succeeded, `install::run` MUST print the registration count and exit with status `0`; if no selected client binary was found in `PATH` or if none of the attempted registrations succeeded, it MUST write a diagnostic error to `stderr` and exit with status code `1`.

### Claude Code Registration

> [spec:tokei:req:mcp-install.claude]
> When Claude Code is selected and the `claude` binary is available in `PATH`, `tokei-mcp install` MUST display the exact command `claude mcp add --transport stdio tokei-mcp -- tokei-mcp` in an interactive `[y/N]` confirmation prompt on `stdout`/`stdin` and proceed only when the trimmed, ASCII-lowercased reply is `"y"` or `"yes"` (skipping as declined otherwise). Upon confirmation, it MUST execute `claude mcp add --transport stdio tokei-mcp -- tokei-mcp` with piped `stdout` and `stderr`, printing any non-empty trimmed `stdout` followed by `ok` on success or any non-empty trimmed `stderr` followed by `failed` on failure.

### Codex CLI Registration and Missing-Binary Handling

> [spec:tokei:req:mcp-install.codex]
> Before prompting or executing registration for any selected client (including Codex CLI), `tokei-mcp install` MUST check availability via `command_in_path` by spawning `<program> --version` with `Stdio::null()` streams; if spawning returns `ErrorKind::NotFound`, the client MUST be skipped with a `not found in PATH` message without counting as an attempted registration. When `codex` is detected in `PATH` and the user confirms the interactive `[y/N]` prompt, `tokei-mcp install` MUST execute `codex mcp add tokei-mcp -- tokei-mcp` with piped `stdout` and `stderr` and report `ok` or `failed` with any captured output.
