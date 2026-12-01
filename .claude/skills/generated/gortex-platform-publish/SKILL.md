---
name: gortex-platform-publish
description: "Work in the platform · publish area — 3 symbols across 1 files (100% cohesion)"
---

# platform · publish

3 symbols | 1 files | 100% cohesion

## When to Use

Use this skill when working on files in:
- `src/platform/linux.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/platform/linux.rs` | target, source, publish |

## How to Explore

```
analyze(operation:"communities", id:"community-22")
explore(operation:"context", task:"understand platform · publish", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
