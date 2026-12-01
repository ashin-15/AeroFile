---
name: gortex-sh-aerofile-transferjob
description: "Work in the sh/aerofile · TransferJob area — 9 symbols across 1 files (100% cohesion)"
---

# sh/aerofile · TransferJob

9 symbols | 1 files | 100% cohesion

## When to Use

Use this skill when working on files in:
- `android/app/src/main/java/sh/aerofile/TransferJob.kt`

## Key Files

| File | Symbols |
|------|---------|
| `android/app/src/main/java/sh/aerofile/TransferJob.kt` | params, TransferJob, params, reason, stopped, ... |

## Entry Points

- `android/app/src/main/java/sh/aerofile/TransferJob.kt::TransferJob.onStartJob`
- `android/app/src/main/java/sh/aerofile/TransferJob.kt::run`

## How to Explore

```
analyze(operation:"communities", id:"community-6")
explore(operation:"context", task:"understand sh/aerofile · TransferJob", format:"gcx")
relations(operation:"usages", target:{symbol:"android/app/src/main/java/sh/aerofile/TransferJob.kt::TransferJob.onStartJob"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
