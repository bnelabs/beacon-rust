# Apple Silicon distribution

Development previews and Developer ID releases use the same tested Apple Silicon build. The **Notarize a verified Mac release** workflow takes an existing successful Apple Silicon run from `main`. It signs that exact bundle, submits it to Apple, and attaches the returned ticket before writing the download checksums. A separate hosted Mac checks the ticket and Gatekeeper, then opens a fresh extraction in an empty workspace and replays the clearing example offline. [Apple distribution signing](https://developer.apple.com/developer-id/) · [Testing a distribution archive](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Signing setup

The organization’s Apple Developer account holder supplies a Developer ID Application certificate and its private key. Use the organization’s signing identity because the certificate subject is visible in the distributed app. Store all seven values as secrets in the GitHub `macos-distribution` environment, limited to `main`. [Apple certificate setup](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/) · [GitHub runner keychains](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications)

| Secret | Value |
| --- | --- |
| `APPLE_SIGNING_CERTIFICATE` | Base64 of the password-protected `.p12` export containing the organization’s Developer ID Application identity and private key |
| `APPLE_SIGNING_PASSWORD` | Password for that export |
| `APPLE_SIGNING_ORGANIZATION` | Exact organization name between `Developer ID Application:` and the team ID in the certificate name |
| `APPLE_TEAM_ID` | Ten-character organization team ID in the signing identity |
| `APPLE_NOTARY_KEY` | Contents of the team App Store Connect API key (`.p8`) |
| `APPLE_NOTARY_KEY_ID` | Key ID that accompanies the `.p8` |
| `APPLE_NOTARY_ISSUER` | Issuer ID for that App Store Connect team |

The runner uses a temporary keychain for signing and submitting to Apple. The public workflow reports acceptance and diagnostic counts. Detailed notarization reports are available to the signing team through Apple. [Notarization workflow and reports](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow/)

## Build and check a release

1. Prepare the next semantic version on `main` and wait for a successful **Apple Silicon** run for that commit. Keep the tag available for the distribution workflow.
2. Run **Notarize a verified Mac release** on `main` with that version and the successful run ID. Select **Publish a new GitHub release** when ready to publish. The workflow checks that the app version matches, verifies the signed download on a second Mac and can create the release tag at the exact tested commit.
3. After publication, the workflow downloads the public ZIP without signing credentials and checks it against the verified archive’s checksum. Open the ZIP from a browser download on a clean Mac to check the actual first-open experience, including any macOS confirmation. The hosted check assesses Gatekeeper on an extraction marked as an internet download and checks app launch on a separate extraction of the same ZIP. [Apple notarization and first launch](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

For a signing rehearsal, leave publication off. The run retains the checked archive as an Actions artifact. Publication requires an unused release version.
