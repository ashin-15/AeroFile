---
name: gortex-src-1-dirs-update
description: "Work in the src +1 dirs · update area — 25 symbols across 3 files (75% cohesion)"
---

# src +1 dirs · update

25 symbols | 3 files | 75% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`
- `src/platform/android.rs`
- `src/ui.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | invite, id, addr, addr, addr, ... |
| `src/platform/android.rs` | n, n, current, edit_target, scan, ... |
| `src/ui.rs` | update, ctx |

## Entry Points

- `src/ui.rs::App.update`
- `src/engine.rs::Engine.send_file`
- `src/engine.rs::Engine.remember_route`

## Connected Communities

- **src · start_configured** (6 cross-edges)
- **platform · call** (3 cross-edges)
- **src · download** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-24")
explore(operation:"context", task:"understand src +1 dirs · update", format:"gcx")
relations(operation:"usages", target:{symbol:"src/ui.rs::App.update"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
