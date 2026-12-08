<!--
Saved 2026-12-07 from the unsubmitted merge request form:
  gitlab.com/foolishpupil/fdroiddata, branch tangq -> fdroid/fdroiddata master
Held until about 2027-02-23, when Inclusion Policy Quality point 6 (three
months of public development; first public commit 2026-11-23) is met.
Before submitting:
  - if a newer release is out, update metadata/dev.physics515.tang.yml on tangq
    (versionName, versionCode, full commit hash) and the "builds 1.0.1" paragraph;
  - tick the inclusion-policy box;
  - after creating the MR, comment: "CI on my fork is blocked by account
    verification; please trigger it." Tick the two pipeline boxes once CI is green.
Title is the first line below; everything after it is the description.
-->

# New app: Tang

<!--TEMPLATE FOR NEW APP INCLUSION! For updates or other types of MRs replace the text below-->



## Abstract for new app inclusion

### Please introduce the functions and usage of your app in summary, and also attach some screenshots.

Tang is a home screen (launcher) written in Rust. It has workspaces, each with its own pages, wallpaper and theme; colours taken from the wallpaper; a command bar with fuzzy and T9 search over apps, settings and (opt-in) contacts; an on-device RSS reader with read aloud (system voice or an on-device voice); The Lowdown for calendar, reminders and weather; a weather radar page; a call recordings page; and widgets on the icon grid. No Play Services, no trackers.

Screenshots: https://github.com/basic-automation/tang#readme.

### Please elaborate why you wrote this app. Please highlight the unique functions it provides over other similar apps in F-Droid.

I wanted a Pixel-style home screen without Google services, with per-workspace themes and a built-in feed/briefing page instead of a Discover feed. Compared with other launchers in F-Droid it combines workspaces with their own page sets and themes, T9 search, and on-device read aloud for feeds.

Note for reviewers: the app has no Gradle build; scripts/run.sh drives cargo-ndk, aapt2, d8 and apksigner. ONNX Runtime (used for the on-device voice) is built from source, from the Debian source package with a pinned SHA-256, because the upstream GitHub source tarball URL has returned 404 since November 2026.

The metadata builds 1.0.1 (versionCode 2) and is set up for reproducible builds: Rust 1.99.0, cargo-ndk 4.1.2 and JDK 21 are pinned, build paths are remapped and zip timestamps come from SOURCE_DATE_EPOCH. Binaries: points at the signed APK on the GitHub release (https://github.com/basic-automation/tang/releases/tag/v1.0.1), and AllowedAPKSigningKeys is set to that APK's certificate. The release APK is built the same way in a pinned Debian trixie container (scripts/release.sh) and signed afterwards.

## Checklist

### Policy

* [ ] The app complies with the [inclusion policy](https://f-droid.org/docs/Inclusion_Policy). _Pay special attention to Quality point 6._
* [x] The original app author has been notified (and does not oppose the inclusion). If you are not the author, please paste the link of the reply from the author.
* [x] The upstream app source code repo contains the app metadata in a [Fastlane](https://gitlab.com/snippets/1895688) or [Triple-T](https://gitlab.com/snippets/1901490) folder structure. The summary and description must be included and images, icon, and changelog should also be provided for better user experience. The `en-US` locale must be included.

### Docs

* [x] Please read [the guide](https://gitlab.com/fdroid/fdroiddata/-/blob/master/CONTRIBUTING.md) first if this is your first contribution.
* [x] Please make sure your metadata follows the best practice in [our templates](https://gitlab.com/fdroid/fdroiddata/tree/master/templates).
* [x] Please read the [Build Metadata Reference](https://f-droid.org/docs/Build_Metadata_Reference/) and make sure your metadata is valid.
* [x] Please read the [Quick Start Guide](https://f-droid.org/en/docs/Submitting_to_F-Droid_Quick_Start_Guide/).

### Merge Request Setup

* [x] The title of this merge request should follow "New app: app name" format.
* [x] Please make sure your fdroiddata fork is public and your branch is not protected. See <https://docs.gitlab.com/user/project/repository/branches/protected/>.
* [x] Please read [our Git guide](https://gitlab.com/fdroid/wiki/-/wikis/Tips-for-fdroiddata-contributors/Git-Usage) if you don't know how to rebase your branch. Don't rebase your branch if there is no conflict.
* [x] All related [fdroiddata](https://gitlab.com/fdroid/fdroiddata/issues) and [RFP issues](https://gitlab.com/fdroid/rfp/issues) have been referenced in this merge request
* [x] Please only submit one app in one MR.

### Metadata

* [x] Metadata must be put in `metadata/<applicationId>.yml`.
* [x] Metadata must be a valid YAML file.
* [x] Metadata must use LF as line ending.
* [x] Don't add summary/description/changelog/images or anything that should be provided in upstream repo. Please check the Changes tab to make sure there is no other unrelated files added in the MR.
* [x] Releases are tagged and auto update is enabled unless there is a special reason.
* [x] There is an issue tracker and contact info of the author so that we can report bugs and contact the author.
* [x] An AuthorName must be added. It doesn't need to be the real name.
* [x] External repos are added as git submodules instead of srclibs. You can update git submodules without opening an MR in this repo and the submodule is covered by our scanner.
* [x] Enable [Reproducible Builds](https://f-droid.org/docs/Reproducible_Builds). We'll use your signature for improved security/reliability, also allowing users to switch between different channels. Do note that if you don't enable reproducible build then the apk will be signed with our key so you can't enable it later. If you can't enable this, please add the reasons here.
* [x] Setup abi split if the APK is large and the splitted ones can be much smaller.
* [x] Only the latest versions should be kept in the metadata before it's merged. If you update the metadata, please replace the old versions with the new ones.
* [x] Don't add any disabled versions in the metadata.
* [x] The `commit` field should be the full hash. Please don't use tag or branch in commit.

### Pipeline

* [ ] All pipelines should pass.
* [ ] All warnings and errors in the Reports tab should be fixed or explained.
* [x] F-Droid CI runners are under GitLab's FOSS program, so there's no need for you to pay for any CI time. If Gitlab starts asking for phone numbers or credit cards don't submit anything, just leave a note in the MR so we know we need to trigger the CI.

---------------------


/label ~"New App"
