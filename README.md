# VoxDraft AI

VoxDraft is a local dictation application. macOS is the first platform. The session coordinator is portable and does not depend on a desktop shell, a cloud provider, or a speech model.

Construction notes stay outside this repository. See `SECURITY.md` and `CONTRIBUTING.md`. The crate license is currently unlicensed.

## Layout

- `crates/voice-core` — session state, effect claims, and the coordinator
- `crates/audio-engine` — bounded capture and 16 kHz mono resampling
- `crates/speech-engine` — pinned Whisper Base and Small install, the whisper.cpp adapter behind the `whisper` feature, and offline Raw scoring
- `crates/cloud-policy` — consent revisions, the local spend ledger, and an AWS foundation that stays refused until a profile and rate snapshot exist
- `crates/writing-engine` — local cleanup, review of one candidate, a gated cloud Clean path that stays off, and frozen rewrite scoring
- `crates/platform-macos` — permission, shortcut, focus, and IPC ports
- `apps/desktop` — React shell and Tauri host. Local writing, the dictionary, and spend figures come from Rust. Language, shortcut, the Raw or Clean choice, and the active model are kept in a local `settings.json`. Speech and transcripts are not.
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

The desktop activates a pinned Whisper file after consent. A matching local file is used first. If that file is missing, the host may download only the pinned Hugging Face object. Weights stay outside Git.

A local Raw session starts from the shortcut or a deliberate preview, closes on release, and opens review after a non-empty final. Review closes after five idle minutes, with a warning in the last one, and the host then drops the text. Overlay shows recording and processing without the transcript. Stop drains a finished decode without waiting for the next poll. Warm latency stays pending until the acceptance timings exist.

Raw WER and technical accuracy can be scored from frozen pairs. A ten-clip Base versus Small comparison stays pending until those clips are recorded and decoded on this Mac, and that smoke run is not an acceptance pass. The manual `pilot` example of `speech-engine` runs that comparison over a private clip directory with `--features whisper`. It prints clip IDs, counts, and timings, writes the transcripts next to the clips, and chooses no model. A WER, technical, or meaning pass stays refused until the held-out evidence exists.

Cloud editing stays off. The host may read a profile name and a local foundation snapshot. It does not copy credentials, call AWS, or treat planning rates as verified. Clean dictation uses local cleanup, and review shows it beside the original. The person can edit the text in review and chooses which version to insert or copy. A scripted cloud rewrite can reserve, send once, and keep the result in review. Frozen rewrite scores stay pending as acceptance. One critical reversal pauses the rewrite path. Meaning preservation is not claimed from synthetic fixtures.

Continuous integration does not download speech models, call cloud APIs, sign builds, package installers, or publish artefacts. The classifier routes the current crates, the desktop IPC client, and the toolchain file, scopes the Ubuntu portable lane to the affected packages and their dependants, and keeps portable speech-engine tests on `--no-default-features`. The classify job scans tracked paths and text for construction notes, credentials, and model weights. The macOS lane checks package inputs and still does not package or sign. Hosted GitHub CI and the ten-run warm timing sample stay pending until those runners actually execute.

A local macOS `.app` can be built with `apps/desktop/src-tauri/package-macos.sh`. That script is manual. It refuses to run in CI, selects a working Xcode macOS SDK when `SDKROOT` is unset, scans the bundle for credentials and model weights, and does not notarize or publish. A local bundle is not a signed beta. `apps/desktop/src-tauri/check-distribution.sh` refuses distribution unless a Developer ID Application signature is verified. Device checks on a packaged build stay pending.

Local continuation on this Mac uses that package for personal inspection and dogfooding. It is signed ad hoc by default, and macOS can then ask for the microphone and Accessibility again after each build. To keep those grants, create a self-signed Code Signing certificate named `VoxDraft Local Signing` with Certificate Assistant. The script uses it when it exists. It needs no trust setting, and it does not make the package a signed beta. Never export its private key. A signed beta, notarisation, and distribution to other Macs stay pending until a Developer ID Application identity exists and the signed artefact is verified. Gatekeeper stays enabled. The crate license stays unlicensed.

Native desktop compilation on this Mac needs the Xcode SDK. If `xcrun --show-sdk-path` resolves to a Command Line Tools SDK that cannot link, export `SDKROOT` from `xcrun --sdk macosx --show-sdk-path` before `cargo check -p voxdraft-desktop` or a local Tauri build. Launch a produced bundle with `open` on `VoxDraft.app`. The packaged app does not need a Vite server.
