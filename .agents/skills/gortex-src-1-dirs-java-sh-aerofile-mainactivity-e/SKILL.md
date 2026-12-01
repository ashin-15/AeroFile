---
name: gortex-src-1-dirs-java-sh-aerofile-mainactivity-e
description: "Work in the src +1 dirs · Java_sh_aerofile_MainActivity_e… area — 11 symbols across 2 files (87% cohesion)"
---

# src +1 dirs · Java_sh_aerofile_MainActivity_e…

11 symbols | 2 files | 87% cohesion

## When to Use

Use this skill when working on files in:
- `src/engine.rs`
- `src/platform/android.rs`

## Key Files

| File | Symbols |
|------|---------|
| `src/engine.rs` | name, value, metering, Peer, addr, ... |
| `src/platform/android.rs` | value, kind, env, Java_sh_aerofile_MainActivity_event |

## Entry Points

- `src/platform/android.rs::Java_sh_aerofile_MainActivity_event`

## Connected Communities

- **src +1 dirs · update** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-14")
explore(operation:"context", task:"understand src +1 dirs · Java_sh_aerofile_MainActivity_e…", format:"gcx")
relations(operation:"usages", target:{symbol:"src/platform/android.rs::Java_sh_aerofile_MainActivity_event"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
