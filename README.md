# VoxDraft AI

VoxDraft is a local dictation application. macOS is the first platform. The session coordinator is portable and does not depend on a desktop shell, a cloud provider, or a speech model.

## Layout

- `crates/voice-core` — session state, effect claims, and the coordinator
- `crates/audio-engine` — bounded capture and 16 kHz mono resampling
- `crates/speech-engine` — pinned local model install and the recogniser adapter
- `crates/cloud-policy` — consent revisions and the local spend ledger
- `crates/writing-engine` — local cleanup and review of one candidate
- `crates/platform-macos` — permission, shortcut, focus, and IPC ports
- `apps/desktop` — React shell and Tauri host. Local writing, the dictionary, and spend figures come from Rust.
- `ci` — diff classification for selective continuous integration
- `.github/workflows/ci.yml` — one aggregate check over the selected lanes

## Checks

From this directory:

```sh
cargo test -p voice-core
cargo test -p audio-engine -p speech-engine --no-default-features
cargo test -p cloud-policy
cargo test -p writing-engine --no-default-features
cargo test -p platform-macos
cargo tree -p voice-core
cargo check -p voxdraft-desktop
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run test:ci
```

Continuous integration does not download speech models, call cloud APIs, sign builds, or publish artefacts.
