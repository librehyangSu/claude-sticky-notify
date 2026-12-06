# Releasing

1. Work for a release is grouped in a GitHub milestone (`v0.3.0`, ...). Run
   [testing.md](testing.md) on the desktops you can reach.
2. Bump `version` in Cargo.toml, run `cargo build` to update Cargo.lock, and merge it
   through a PR.
3. Tag the merge commit on `main` and push the tag:

   ```sh
   git tag -a v0.4.0 -m v0.4.0
   git push origin v0.4.0
   ```

   A tag with `-` (`v0.4.0-rc.1`) becomes a prerelease, which the installers skip by default.
4. Create the release with notes right after pushing the tag, before the build finishes:

   ```sh
   gh release create v0.4.0 --verify-tag --title v0.4.0 --notes-file notes.md
   ```

   `release.yml` then attaches the binaries and `SHA256SUMS.txt` to it and keeps the notes.
   Notes follow the previous releases: Highlights, Notes, Install / update, Full Changelog.
5. Check that the release has seven files, and close the milestone.

The installers download from `releases/latest`, so a release is live for users as soon as
its binaries are attached.
