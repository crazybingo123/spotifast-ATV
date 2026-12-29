---
description: Android TV/phone APK release tagging and PR workflow for crazybingo123/spotifast-ATV
---

# Spotifast-ATV Android APK Release Rules

These fork-specific rules override the upstream `Branches` and `Releases` sections of `AGENTS.md` for Android APK work in `crazybingo123/spotifast-ATV`:

1. **PR workflow for `main`**: Direct pushes to `main` are rejected (HTTP 403). Always push changes to a feature branch and open a pull request against `main` so the `Android TV` GitHub Actions workflow runs.
2. **Bump Android version in APK PRs**: Before opening a PR that changes the Android app (`android/` or `crates/spotifast-android/` or Android-relevant `src/` code), increment `versionCode` and `versionName` (e.g. `0.19.0-alpha.N`) in `android/app/build.gradle.kts` to match the upcoming `atv-v*` tag.
3. **Always tag an `atv-v*` prerelease after merge**: Once an APK-changing PR is merged into `main`, create and push an annotated tag `atv-v<versionName>` on the merged `main` commit (e.g. `git tag -a atv-v0.19.0-alpha.6 <sha> -m "..." && git push origin atv-v0.19.0-alpha.6`). This triggers `.github/workflows/android.yml` to publish a direct `.apk` download on GitHub Releases. Never use a bare `v*` tag (which triggers upstream desktop releases).
