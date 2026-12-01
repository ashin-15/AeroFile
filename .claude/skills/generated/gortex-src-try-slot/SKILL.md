---
name: gortex-src-try-slot
description: "Work in the src · try_slot area — 4 symbols across 1 files (58% cohesion)"
---

# src · try_slot

4 symbols | 1 files | 58% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | Slot, self, 0, try_slot |

## How to Explore

```
analyze(operation:"communities", id:"community-12")
explore(operation:"context", task:"understand src · try_slot", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
