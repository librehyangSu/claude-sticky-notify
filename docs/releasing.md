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
4. `release.yml` builds the binaries and creates a **draft** release with them and
   `SHA256SUMS.txt`. Once it has seven files, add the notes and publish it:

   ```sh
   gh release edit v0.4.0 --title v0.4.0 --notes-file notes.md --draft=false
   ```

   Notes follow the previous releases: Highlights, Fixes and internals, Notes,
   Install / update, What's Changed, Full Changelog.
5. Close the milestone.

The installers download from `releases/latest`, so a release is live for users as soon as it
is published. Publishing only after the files are attached keeps them from ever getting a 404.
