# Releasing

A release is a pushed tag `vX.Y.Z` on `main`. The release workflow (`.github/workflows/release.yml`)
checks the tag, builds the three packages as `.deb` and RPM on x86_64 and aarch64, and builds the
package repository with them, signed. It makes an AppImage of each architecture of the same
programs, and checks it in clean containers. It installs the packages from the repository in a clean
container of every supported release, and upgrades to them from the release before for apt, dnf and
zypper. It publishes them and the AppImages on GitHub Releases, and then deploys the repository to
GitHub Pages. It runs no tests: the pull requests ran them
([developing.md](developing.md#tests)). How the packages are built: `scripts/build-deb.sh` and
the scripts it names; the package repository: `scripts/build-package-repository.sh`.

## Checklist

1. **`main` is ready.** There is no commit for the release: `version` in the root `Cargo.toml` is
   the release's already, and `docs/release-notes/X.Y.Z.md` has a line for each change
   ([The version](#the-version), [Writing release notes](#writing-release-notes)). The message of
   the commit to tag carries no `[skip ci]`: GitHub skips a push's workflows by it, and the tag's
   push is a push of that commit. When the last commit of `main` carries it, tag the last one
   that does not, if the ones after it change nothing the release has.
2. **A dry run, if you want one.** Nothing requires it: the tagged run makes the same builds and
   checks, and publishes nothing when one fails. A dry run finds a failure before there is a tag
   to delete. Start it with `gh workflow run release.yml --ref main`, or on GitHub under
   **Actions → Release → Run workflow**. It builds and checks the package repository too, signed
   with a key made for the run, and deploys nothing. Its packages, its AppImages, and the
   repository as `github-pages`, are the run's artifacts for 90 days.
3. **Tag the commit and push the tag:**

   ```
   git fetch origin
   git tag vX.Y.Z origin/main    # or the commit of step 1
   git push origin vX.Y.Z
   ```

4. **Watch the run** with `gh run watch`, or on its page under **Actions**.
5. **Check that the release is published**, not a draft. It is a draft while its files upload.
   This prints `false` once it is published:

   ```
   gh release view vX.Y.Z --json isDraft --jq .isDraft
   ```

   Then check that the repository has it: `X.Y.Z-1` is among the versions this prints, within
   10 minutes of the `deploy` job. The address is the one in `packaging/repository/address`:

   ```
   curl -s https://packages.k1drive.app/deb/dists/stable/main/binary-amd64/Packages | grep '^Version'
   ```

There is no commit after the release either: `main` stays at `X.Y.Z` until the first pull request
merged after it.

Runs go one at a time, and a running release is never cancelled. GitHub keeps only one run
waiting: a tag pushed while another run waits replaces that run, and the replaced tag gets no
release until its run is run again. A dry run never takes a waiting release's place.

## When a run fails

The tag stays as it was pushed, and nothing is published unless every check passed. To delete a
tag:

```
git push origin :refs/tags/vX.Y.Z
git tag -d vX.Y.Z
```

- **The package site's address is not where Pages serves the site, or GitHub gave no answer.**
  `packaging/repository/address`, which the packages' repository configuration names, must be
  where GitHub Pages serves this repository's site, which
  `gh api repos/{owner}/{repo}/pages --jq .html_url` prints with a slash at its end. The site's
  custom domain in **Settings → Pages** sets it, so a rename of the repository does not move the
  site. What moves it: the domain removed, which puts the site at
  `https://<owner>.github.io/<repository>`, or changed, and **Enforce HTTPS** turned off, which
  makes it `http://`. Nothing was built. Set the domain back and rerun the failed jobs; for a new
  address, delete the tag, change the address by a pull request, and tag again. When GitHub gave
  no answer, the step's log has gh's error: rerun the failed jobs. A dry run says either as a
  warning and goes on.
- **The tag is not `v` and the version in `Cargo.toml`, or the tag's commit is not on `main`.**
  Nothing was built. Delete the tag, then tag the right commit and push it. If the version in
  `Cargo.toml` is wrong, fix it by a pull request first.
- **A build or an install check failed outside the code** (a mirror, the network). Rerun the
  failed jobs: `gh run rerun <run id> --failed`, or **Re-run failed jobs** on the run's page.
- **The code must change.** Delete the tag, merge the fix into `main` by a pull request, and tag
  the new commit with the same version.
- **A pull request set the next version before the release was published.** A fix on `main` cannot
  be tagged `vX.Y.Z` now. Delete the tag, and release the fix as the next version, whose notes take
  in the lines of the version that was not released.
- **The `repository` job found no signing key**, or one that is not the key the packages bring.
  The `package-signing` environment has no `PACKAGE_SIGNING_KEY`, or its key's fingerprint is not
  that of `packaging/repository/k1drive.asc` ([below](#the-signing-key)). Set the secret, then
  rerun the failed jobs; or fix the committed key by a pull request, and tag again.
- **Publishing failed.** Rerun it. A rerun replaces the files of a release that exists already,
  and publishes one left as a draft. The repository is deployed after it.
- **Deploying the repository failed.** The release is published already. Rerun the failed jobs:
  `deploy` alone runs again, with the same site.
- **`deploy` refused: a newer release is published.** A deploy replaces the whole site, so the
  run of an older tag, rerun after a newer release, deploys nothing: its site would take the newer
  release out of the repository. The repository stays as the newer release left it. Rerun a failed
  run before the next tag to avoid this.

A published version keeps its tag and its release. A fix to it is released as the next version.

## The signing key

The packages and the repository are signed with a key made for K1Drive's packages alone
(`scripts/build-package-repository.sh`): RSA 4096, for signing only, with no expiry, named
`KOneDrive packages` as it was made before the rename, with the fingerprint
`145E 4B52 8FDC 2ED9 8ADF 58EE C379 20A8 9213 8E88`. The user guide and the README show that
fingerprint. An expiry would make every user import the key again, which no package manager does
by itself; a key that leaks is revoked instead.

- **In the packages:** the public key is `packaging/repository/k1drive.asc`, which `k1drived`
  brings with the repository's configuration. A release checks that it signs with this key.
- **In GitHub:** the private key, armored and with no passphrase, is the secret
  `PACKAGE_SIGNING_KEY` of the environment `package-signing`. That environment admits only tags
  `v*`, so only a release's run reads the key; a branch's run cannot, even with its workflow
  changed. The repository's owner keeps the private key and its revocation certificate outside
  GitHub.
- **What the release needs set in GitHub:** Pages built by **GitHub Actions**, with the custom
  domain `packages.k1drive.app` and **Enforce HTTPS**; the `github-pages` environment admits
  `main` and tags `v*`; `package-signing` admits tags `v*` only.
- **A new key**, when the old one is lost, or leaked and revoked. Make it in a directory of its
  own, keep a copy of the private key and of `openpgp-revocs.d/` in it outside GitHub, and set
  the secret; then remove the directory. Commit the public key as
  `packaging/repository/k1drive.asc`, and write the new fingerprint into the user guide, the README
  and this section, by a pull request before the next release.

  ```
  export GNUPGHOME=$(mktemp -d)
  gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key 'K1Drive packages' rsa4096 sign never
  gpg --armor --export-secret-keys | gh secret set PACKAGE_SIGNING_KEY --env package-signing
  gpg --armor --export >packaging/repository/k1drive.asc
  ```

  The next release is signed with it, and its deploy puts a site signed with it on Pages. A
  release whose deploy failed before the key change is not rerun: its site is signed with the old
  key, and a whole rerun cannot deploy again, as its run holds a Pages artifact already.

  The repository's configuration names the key its package brought, so every system refuses the
  site signed with the new one: each user installs the next release's packages from the release
  page, which bring the new key. dnf and zypper then ask to trust it, and keep the old one too:
  each user removes it, on Fedora with `sudo rpmkeys --delete` and the old fingerprint
  (lowercase, no spaces), on openSUSE with `sudo rpmkeys --delete` and its last 8 digits
  (lowercase). The earlier releases' RPMs, signed with it, then no longer install. apt takes the
  new key from the package's source file, and keeps no other.

## Writing release notes

The notes are `docs/release-notes/X.Y.Z.md` of the tagged commit; without that file, GitHub lists
the pull requests merged since the previous tag. The first pull request merged after a release
makes the file of the version it sets, whole; each later one adds its line. Write them for users, in this
order. [0.3.0](release-notes/0.3.0.md) is the example.

1. One line: what the release brings.
2. The beta line: K1Drive is a beta, so keep a copy of anything you cannot afford to lose.
3. `## New`: one line for each new feature, ending with its issue number: `(#330)`.
4. `## Fixed`: one line for each bug fixed, ending with its issue number.
5. `Install:` with a link to the user guide's "Install". Use the full GitHub address: the release
   page is not in the repository, so a relative link does not work there.
6. A line that thanks the contributors by their GitHub handle: `Thanks to @handle for … (#334).`

## The version

**One place holds it:** `version` in `[workspace.package]` of the root `Cargo.toml`, `X.Y.Z`.
Every build carries it as it is, with no suffix: in the packages, in Cargo and on screen. A
package build takes it from `HEAD`, which is what it packages. The spec's `Version:` is a
placeholder that `scripts/build-rpm.sh` fills in.

**Who changes it.** After the release of `X.Y.Z`, `main` stays at `X.Y.Z`. The first pull request
merged after it sets the next patch version, `X.Y.(Z+1)`, in the root `Cargo.toml`, with
`Cargo.lock` and `tests/fuse-probe/Cargo.lock` (`cargo update -w`, in both places), and writes that
version's notes. Later pull requests leave the version alone, so they can merge in any order. A
release is a tag on `main`, with no commit for it.

**The packages' release** tells a release from any other build of its version: `X.Y.Z-1` for a
release, `X.Y.Z-0` for any other build, a local package or a dry run (`X.Y.Z-0.fc45` for a local
RPM on Fedora 45). The release's packages so always replace a build of their version: a local
package of the release's commit, `--dev-tools` included, never stays installed in their place.

**Between releases**, once the version is set, a build of `main` so sorts after the release it
follows and before the next one: `0.6.2-1 < 0.6.3-0 < 0.6.3-1`. Two builds of `main` between
releases have the same version and are told apart by their commit; the second is put over the first
with `dnf reinstall` ([developing.md](developing.md#building-the-rpm-packages)).

**The release check.** The tag does not choose the version: it must be `v` and the file's
version, else the run fails before anything is built. `--version X.Y.Z` of `scripts/build-rpm.sh`
and `scripts/build-deb.sh` refuses the same.

```
scripts/version.sh build            # X.Y.Z: the file's version, any build's
scripts/version.sh commit           # HEAD's full hash
scripts/version.sh previous 0.4.0   # the tag before v0.4.0, for the release notes
```

**What is shown:** `k1drived --version`, `k1drivectl --version` and `k1drive --version`
print the program, the version and the commit, `k1drived 0.6.3 (commit 5254595)`; the
window's sidebar shows `Version 0.6.3 · commit 5254595`; the daemon's `Version` and `Commit`
properties hold the version and the full hash. The version is `Cargo.toml`'s
(`k1drive_dbus::version`). The commit is `K1DRIVE_COMMIT` when a package build sets it, as its
tree has no `.git`, else `git rev-parse HEAD`, else `unknown` (`crates/k1drive-dbus/build.rs`).
