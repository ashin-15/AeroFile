---
name: gortex-src-request
description: "Work in the src · Request area — 5 symbols across 1 files (94% cohesion)"
---

# src · Request

5 symbols | 1 files | 94% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | Request, peer, offer, answer, code |

## How to Explore

```
analyze(operation:"communities", id:"community-11")
explore(operation:"context", task:"understand src · Request", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
