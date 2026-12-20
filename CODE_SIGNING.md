# Code signing policy

FIREM is preparing an application to the [SignPath Foundation](https://signpath.org/). No Foundation certificate has been issued to this project. The current local RC14 test packages do not have an Authenticode publisher signature. A review build is not a public release.

## People and approvals

| Responsibility | Project member |
|---|---|
| Maintainer and author with commit access | [@Stellight](https://github.com/Stellight) |
| Reviewer of external contributions, build scripts and dependencies | [@Stellight](https://github.com/Stellight) |
| Release signing approver | [@Stellight](https://github.com/Stellight) |

FIREM has a single maintainer. External contributions require maintainer review before merge. Repository and signing access require MFA. Each request requires a manual decision on the exact source revision, build provenance, intended files and version. These roles do not imply independent two-person review.

## Signing scope

The intended Windows x64 payload consists of `firem-desktop.exe`, `firem-service.exe` and the versioned setup executable. Only FIREM's own builds are in scope. External tools, package managers and user projects are excluded. The installer must embed the same signed executables as the portable ZIP. Both must have product name FIREM and matching product versions. Signing the outer installer alone does not cover the extracted executables.

The [manual GitHub workflow](.github/workflows/signpath-preview.yml) builds an unsigned review artifact. It neither requests a signature nor publishes a release. When approved, release notes will identify the actual signing status. Verify the publisher and timestamp independently of the download site.

## Update verification

FIREM uses a separate [Ed25519 public key](packaging/update-public-key.hex) for release update manifests. A detached `.sig` binds the filename, version, platform, digest and size of the final archive or installer. This does not establish Windows publisher identity. Test builds use disposable keys. Keep the private update key outside source control and CI. Compare the public key against a previously trusted copy before trusting a release.

See the [privacy policy](PRIVACY.md) and [installation and removal instructions](README.md#installation-and-removal).
