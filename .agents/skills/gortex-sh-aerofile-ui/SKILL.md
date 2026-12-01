---
name: gortex-sh-aerofile-ui
description: "Work in the sh/aerofile · ui area — 31 symbols across 1 files (92% cohesion)"
---

# sh/aerofile · ui

31 symbols | 1 files | 92% cohesion

## When to Use

Use this skill when working on files in:
- `android/app/src/main/java/sh/aerofile/MainActivity.kt`

## Key Files

| File | Symbols |
|------|---------|
| `android/app/src/main/java/sh/aerofile/MainActivity.kt` | editTarget, openReceived, action, intent, saveVerified, ... |

## Entry Points

- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.editTarget`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.transferJob`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.advertise`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.pickDestination`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.saveVerified`

## Connected Communities

- **sh/aerofile · event** (4 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1")
explore(operation:"context", task:"understand sh/aerofile · ui", format:"gcx")
relations(operation:"usages", target:{symbol:"android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.editTarget"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
