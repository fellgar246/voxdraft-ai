# VoxDraft AI

VoxDraft is a local dictation application. macOS is the first platform. The session coordinator is portable and does not depend on a desktop shell, a cloud provider, or a speech model.

## Layout

- `crates/voice-core` — session state, effect claims, and the coordinator
- `ci` — diff classification for selective continuous integration
- `.github/workflows/ci.yml` — one aggregate check over the selected lanes

## Checks

From this directory:

```sh
cargo test -p voice-core
cargo test -p voxdraft-ci
cargo tree -p voice-core
```

Continuous integration does not download speech models, call cloud APIs, sign builds, or publish artefacts.
