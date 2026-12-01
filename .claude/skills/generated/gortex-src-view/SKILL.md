---
name: gortex-src-view
description: "Work in the src · View area — 14 symbols across 1 files (94% cohesion)"
---

# src · View

14 symbols | 1 files | 94% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | notice, paused, advertisement, code, nearby, ... |

## How to Explore

```
analyze(operation:"communities", id:"community-9")
explore(operation:"context", task:"understand src · View", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
