# Contributing

Keep product code, tests, CI, and public documentation in this repository. Keep construction notes, reports, speech data, credentials, and model weights outside Git.

Do not commit `.env` files, AWS profiles, `cloud-foundation.txt`, or Whisper weights. Do not add a live secret to a fixture. The foundation tests may use the AWS documentation example key only.

Run the public scan before proposing a change:

```sh
cargo run --quiet --locked -p voxdraft-ci -- scan-public
```

The crate license is currently unlicensed. Do not assume a later license from this file.

A local ad-hoc package is for inspection on the Mac that built it. Do not describe that package as a signed beta.
