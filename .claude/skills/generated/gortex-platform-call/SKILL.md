---
name: gortex-platform-call
description: "Work in the platform · call area — 21 symbols across 1 files (77% cohesion)"
---

# platform · call

21 symbols | 1 files | 77% cohesion

## When to Use

Use this skill when working on files in:
- `src/platform/android.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/platform/android.rs` | Discovery, on, node, source, staging_dir, ... |

## Entry Points

- `src/platform/android.rs::Discovery.start`
- `src/platform/android.rs::Discovery.advertise`
- `src/platform/android.rs::destination`
- `src/platform/android.rs::open`
- `src/platform/android.rs::publish`

## How to Explore

```
analyze(operation:"communities", id:"community-16")
explore(operation:"context", task:"understand platform · call", format:"gcx")
relations(operation:"usages", target:{symbol:"src/platform/android.rs::Discovery.start"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
