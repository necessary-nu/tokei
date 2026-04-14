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

- `tokei_languages`
- `tokei_analyze`
- `tokei_summary`
- `tokei_discovery`
- `tokei_refactor`
- `tokei_porting`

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
