---
name: gortex-src-start-configured
description: "Work in the src · start_configured area — 27 symbols across 1 files (75% cohesion)"
---

# src · start_configured

27 symbols | 1 files | 75% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | path, local_port, allow_meter, view, Shared, ... |

## Entry Points

- `src/engine.rs::forwards_transfer_through_allowlisted_relay`
- `src/engine.rs::sends_over_manual_route_and_resumes_metered_receive`
- `src/engine.rs::Engine.receive`
- `src/engine.rs::Engine.start_configured`
- `src/engine.rs::Engine.start`

## Connected Communities

- **src +1 dirs · update** (3 cross-edges)
- **platform · call** (2 cross-edges)
- **src · try_slot** (2 cross-edges)
- **src · download** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-13")
explore(operation:"context", task:"understand src · start_configured", format:"gcx")
relations(operation:"usages", target:{symbol:"src/engine.rs::forwards_transfer_through_allowlisted_relay"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
