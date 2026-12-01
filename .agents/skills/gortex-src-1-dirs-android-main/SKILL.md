---
name: gortex-src-1-dirs-android-main
description: "Work in the src +1 dirs · android_main area — 4 symbols across 2 files (78% cohesion)"
---

# src +1 dirs · android_main

4 symbols | 2 files | 78% cohesion

## When to Use

Use this skill when working on files in:
- `src/lib.rs`
- `src/platform/android.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/lib.rs` | android_main, app |
| `src/platform/android.rs` | app, activity |

## Entry Points

- `src/lib.rs::android_main`
- `src/platform/android.rs::activity`

## Connected Communities

- **src +1 dirs · App** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-15")
explore(operation:"context", task:"understand src +1 dirs · android_main", format:"gcx")
relations(operation:"usages", target:{symbol:"src/lib.rs::android_main"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
