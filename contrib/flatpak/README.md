# Flatpak manifest

`org.millscale.Millscale.json` builds the same binary and metadata as the RPM
and DEB from the vendored source tarball produced by
`scripts/make-vendored-source.sh`.

The manifest is a release template: `__VENDORED_SOURCE_SHA256__` must be replaced
with the SHA-256 of the published `millscale-<version>.tar.gz`. Release
automation should do that only after the artifact is built and tested.

Build locally from a checkout (source is vendored by the release tarball):

```bash
flatpak-builder build-dir contrib/flatpak/org.millscale.Millscale.json
flatpak-builder --run build-dir contrib/flatpak/org.millscale.Millscale.json millscale
```

The permissions are intentionally broad for a file manager (`host` filesystem,
session bus, GVFS/secret-service/notification talk names). Publication to
Flathub is a maintainer action and requires a Flathub app ID/repository; this
directory does not upload or sign anything.
