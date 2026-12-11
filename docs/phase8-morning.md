# Phase 8 close-out (morning run)

1. Claim the phone from Design ("phone: taking?" → "phone: yours").
2. Build the APK if anything changed since `f7392a5`: `scripts/run.sh --no-install`.
3. Run everything automated: `scripts/phase8-morning.sh`
   (backup → Feed soak results → install → Tang-only cold start ×10 → memory
   idle/Feed → a11y dumps at font 1.0/1.3/2.0 → widget-id reconciliation → device-regress → crash scan →
   font scale and night mode restored). Report: `~/tang-backups/phase8-*/report.txt`.
4. Expected FAILs, needing a decision, not a fix:
   - idle memory ≈ 143–178 MB vs 120 MB, Feed ≈ 177 MB vs 160 MB (Tang-only,
     `docs/perf.md`): hit the targets (native heap ≈ 91 MB is the lever) or
     accept measured values as the v1.0 budget.
   - 1 h Feed soak SKIPs unless an hour was spent on the Feed overnight.
5. With the user: walkthrough batches 3 (feeds, read aloud) and 4 (themes,
   wallpaper, import).
6. Still gated: daily-driver soak (days), then — only on the user's go —
   `git tag v1.0.0`, signed release APK (`scripts/run.sh --release-apk`, keys
   in env), fdroiddata MR from `fdroid/dev.physics515.tang.yml`, Accrescent upload.
   Store screenshots for fastlane (`fastlane/metadata/android/en-US/images/phoneScreenshots/`)
   are still to take on the phone.
