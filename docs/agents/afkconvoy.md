# afkconvoy config

How the afkconvoy fleet works this repo: issues labelled `ready-for-agent`, worked by [sunfmin/product-team](https://github.com/sunfmin/product-team), landed on `main` behind `./gate.sh`.

```yaml
team: sunfmin/product-team
base_branch: "main"
gate_command: afkconvoy exclusive -- ./gate.sh
# Flux runs alone before the tests; the limit leaves room for a cold cargo
# build and a cold Flux run.
gate_seconds: 3600
ready_label: ready-for-agent
```

A host without the tap's Flux (`./verify.sh --toolchain`) is refused at the startup probe, which then runs `./verify.sh install`, a bottle's download, and probes again.

```yaml gate-needs
checks:
  - name: flux-toolchain
    command: ./verify.sh --toolchain
    seconds: 60
    install: ./verify.sh install
    install_seconds: 1800           # a download: nothing is built
```

The fleet cuts `initial` when idle without a version tag, then a version with landed work past the newest `v*` tag ([afkconvoy ADR-0064](https://github.com/sunfmin/afkconvoy/blob/main/docs/adr/0064-the-fleet-cuts-its-own-versions.md)). Each block runs under `sh -e` with `$VERSION`: `set` on `main`, `publish` at the new tag.

```yaml cut
initial: 0.1.0
set: |
  set -ex
  packaging/release.sh set "$VERSION"
publish: |
  set -ex
  packaging/release.sh doctor
  packaging/release.sh check "$(git describe --tags --exact-match)"
  afkconvoy exclusive -- packaging/release.sh build
  packaging/release.sh package
  packaging/release.sh publish
  brew update --quiet
  unset HOMEBREW_NO_INSTALL_UPGRADE
  brew install --no-ask sunfmin/tap/hostvitals
  test "$("$(brew --prefix)/bin/hostvitals" --version)" = "hostvitals $VERSION"
```
