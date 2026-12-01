---
name: gortex-src-1-dirs-engine
description: "Work in the src +1 dirs · Engine area — 27 symbols across 4 files (66% cohesion)"
---

# src +1 dirs · Engine

27 symbols | 4 files | 66% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`
- `src/platform.rs`
- `src/platform/android.rs`
- `src/platform/linux.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | interrupt_job, incoming, db, meter, port, ... |
| `src/platform.rs` | n, answer, path |
| `src/platform/android.rs` | Java_sh_aerofile_TransferJob_stopped, pairing_addr, node, _reason |
| `src/platform/linux.rs` | node, start, name, destination, pairing_addr, ... |

## Entry Points

- `src/platform/linux.rs::Discovery.start`
- `src/platform/linux.rs::pairing_addr`
- `src/platform/linux.rs::destination`

## Connected Communities

- **src · start_configured** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-19")
explore(operation:"context", task:"understand src +1 dirs · Engine", format:"gcx")
relations(operation:"usages", target:{symbol:"src/platform/linux.rs::Discovery.start"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
