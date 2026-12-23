# Releasing

A release is a tag, three binaries anyone can rebuild, and a page a
person has read before it is public. The workflow does everything except
the last part.

1. **Write it down.** In one pull request: move what is under
   *Unreleased* in `CHANGELOG.md` to `## x.y.z, yyyy-mm-dd`, set the
   version in `Cargo.toml` and `CITATION.cff`, date the citation, and run
   `cargo check` so `Cargo.lock` follows. `scripts/release_check.py`
   must print the notes.
2. **Rehearse.** Any pull request that touches the release files builds
   all three targets twice over and compares them, without publishing
   anything; the one from step 1 does, because it dates `CITATION.cff`.
   So does running the `release` workflow by hand.
3. **Tag** the merged commit, once CI is green on it:
   `git tag -a v0.1.0 -m "laicai 0.1.0" && git push origin v0.1.0`.
   GitHub gives up on a build that no machine picked up in fifteen
   minutes, which happens to the macOS one. It shows as cancelled with no
   steps; re-run the failed jobs, and the tag stays as it is.
4. **Read the draft.** The workflow leaves a draft release with the
   binaries, their digests, a bill of materials and the notes. Download
   one, then check it the way a stranger would:

   ```sh
   shasum -a 256 -c laicai-x86_64-unknown-linux-gnu.sha256
   gh attestation verify laicai-x86_64-unknown-linux-gnu --repo zauberstern/laicai
   chmod +x laicai-x86_64-unknown-linux-gnu && ./laicai-x86_64-unknown-linux-gnu demo
   ```

5. **Publish it.** A published tag is never moved. If it was wrong, the
   next version says so.

## What a version promises

Before 1.0 a minor version may change commands, tool definitions and the
office format, and the changelog says how. Two things do not change in any
version: a journal and an archive written by an earlier release are read
by every later one (D6 in [`INVARIANTS.md`](INVARIANTS.md)). When a
release changes a file format, a file written by the last one joins the
fixtures that hold this.
