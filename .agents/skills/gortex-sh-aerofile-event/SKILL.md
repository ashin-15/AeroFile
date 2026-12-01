---
name: gortex-sh-aerofile-event
description: "Work in the sh/aerofile · event area — 33 symbols across 1 files (90% cohesion)"
---

# sh/aerofile · event

33 symbols | 1 files | 90% cohesion

## When to Use

Use this skill when working on files in:
- `android/app/src/main/java/sh/aerofile/MainActivity.kt`

## Key Files

| File | Symbols |
|------|---------|
| `android/app/src/main/java/sh/aerofile/MainActivity.kt` | error, onCapabilitiesChanged, value, caps, onStopDiscoveryFailed, ... |

## Entry Points

- `android/app/src/main/java/sh/aerofile/MainActivity.kt::onServiceUpdated`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::MainActivity.stage`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::onServiceLost`
- `android/app/src/main/java/sh/aerofile/MainActivity.kt::onCapabilitiesChanged`

## How to Explore

```
analyze(operation:"communities", id:"community-0")
explore(operation:"context", task:"understand sh/aerofile · event", format:"gcx")
relations(operation:"usages", target:{symbol:"android/app/src/main/java/sh/aerofile/MainActivity.kt::onServiceUpdated"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
