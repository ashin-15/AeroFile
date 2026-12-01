---
name: gortex-platform-pick-file
description: "Work in the platform · pick_file area — 4 symbols across 2 files (61% cohesion)"
---

# platform · pick_file

4 symbols | 2 files | 61% cohesion

## When to Use

Use this skill when working on files in:
- `src/platform/android.rs`
- `src/platform/linux.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/platform/android.rs` | n, pick_file |
| `src/platform/linux.rs` | pick_file, n |

## Entry Points

- `src/platform/linux.rs::pick_file`

## Connected Communities

- **src +1 dirs · update** (1 cross-edges)
- **platform · call** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-21")
explore(operation:"context", task:"understand platform · pick_file", format:"gcx")
relations(operation:"usages", target:{symbol:"src/platform/linux.rs::pick_file"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
