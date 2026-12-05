# `tokei-mcp`

`tokei-mcp` is a standalone MCP server for running structured `tokei` analysis over stdio.

## Build

```console
cargo build --manifest-path tokei-mcp/Cargo.toml
```

## Install For MCP Clients

```console
cargo run --manifest-path tokei-mcp/Cargo.toml -- install
```

Client-specific installs:

```console
cargo run --manifest-path tokei-mcp/Cargo.toml -- install --codex
cargo run --manifest-path tokei-mcp/Cargo.toml -- install --claude
```

## Available Tools

- `tokei_languages` — list supported languages and their file extensions
- `tokei_analyze` — required first step; returns `analysisId` for the view tools
- `tokei_quick` — one-shot analyze + summary with sensible defaults (no `analysisId` round-trip)
- `tokei_summary` — headline numbers (top languages, top files, entity totals)
- `tokei_discovery` — codebase shape: directory tree with test distribution
- `tokei_refactor` — hotspot report: complex functions, duplicate groups, large files
- `tokei_porting` — stable snapshot for before/after comparison

`tokei_analyze` defaults to `fidelity: "tests"` so test and production code are separated by default. Pass `fidelity: "semantic"` for finer classification, or override with any valid mode. `cwd` is required — pass an absolute path to the repo root.

## Example

Analyze the current repo from MCP with complexity and duplication enabled:

```json
{
  "cwd": "/path/to/repo",
  "paths": ["src", "tests"],
  "entities": true,
  "complexity": true,
  "duplicates": true
}
```

`tokei_analyze` is compact by default. It returns `analysisId`, totals, language rollups, `availableSections`, `errors`, and echoed `options`.

Use `detail: "full"` to include the full raw `analysis` payload:

```json
{
  "cwd": "/path/to/repo",
  "paths": ["src", "tests"],
  "detail": "full",
  "entities": true,
  "complexity": true,
  "duplicates": true
}
```

Use `detail: "compact"` with `sections` to include only selected raw blocks:

```json
{
  "cwd": "/path/to/repo",
  "paths": ["src"],
  "detail": "compact",
  "sections": ["languages", "complexity"]
}
```

Then call a scenario view on the returned `analysisId`:

- `tokei_discovery` for language mix, directory shape, tests, and entity counts
- `tokei_refactor` for complexity, duplication, large files, and test footprint
- `tokei_porting` for stable single-target snapshots you can compare across two runs
