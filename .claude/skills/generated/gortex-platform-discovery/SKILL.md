---
name: gortex-platform-discovery
description: "Work in the platform · Discovery area — 5 symbols across 1 files (89% cohesion)"
---

# platform · Discovery

5 symbols | 1 files | 89% cohesion

## When to Use

Use this skill when working on files in:
- `src/platform/linux.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/platform/linux.rs` | on, advertise, daemon, info, Discovery |

## Entry Points

- `src/platform/linux.rs::Discovery.advertise`

## How to Explore

```
analyze(operation:"communities", id:"community-18")
explore(operation:"context", task:"understand platform · Discovery", format:"gcx")
relations(operation:"usages", target:{symbol:"src/platform/linux.rs::Discovery.advertise"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
