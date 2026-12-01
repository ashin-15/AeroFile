---
name: gortex-src-1-dirs-app
description: "Work in the src +1 dirs · App area — 20 symbols across 4 files (84% cohesion)"
---

# src +1 dirs · App

20 symbols | 4 files | 84% cohesion

## When to Use

Use this skill when working on files in:
- `src/lib.rs`
- `src/main.rs`
- `src/platform/android.rs`
- `src/ui.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/lib.rs` | node, start, desktop, launch, discovery, ... |
| `src/main.rs` | main |
| `src/platform/android.rs` | core |
| `src/ui.rs` | ctx, App, recipient, new, manual, ... |

## Entry Points

- `src/ui.rs::App.new`
- `src/lib.rs::AppCore.start`
- `src/platform/android.rs::core`
- `src/lib.rs::launch`
- `src/main.rs::main`

## Connected Communities

- **src +1 dirs · update** (2 cross-edges)
- **platform · call** (1 cross-edges)
- **src · start_configured** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-17")
explore(operation:"context", task:"understand src +1 dirs · App", format:"gcx")
relations(operation:"usages", target:{symbol:"src/ui.rs::App.new"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
