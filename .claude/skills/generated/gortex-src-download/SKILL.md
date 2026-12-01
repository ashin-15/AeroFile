---
name: gortex-src-download
description: "Work in the src · download area — 9 symbols across 1 files (68% cohesion)"
---

# src · download

9 symbols | 1 files | 68% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | size, download, path, conn, network_gate, ... |

## Entry Points

- `src/engine.rs::Engine.download`

## Connected Communities

- **src +1 dirs · update** (2 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-8")
explore(operation:"context", task:"understand src · download", format:"gcx")
relations(operation:"usages", target:{symbol:"src/engine.rs::Engine.download"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
