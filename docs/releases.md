# Releases

## Installing

Download `HermuxCode-<version>-x64.msi` from the [latest release](https://github.com/alambarkani/hermux-code/releases/latest) and open it. It installs for the current user into `%LOCALAPPDATA%\Programs\HermuxCode-egui`, without administrator rights, and adds **HermuxCode (Rust)** to the Start menu and to the list of installed apps. Settings are kept when it is removed.

The installer is not signed yet, so Windows may show a warning before it runs.

## Updating

Installed copies ask GitHub for a new version at startup and every six hours, which can be switched off in the settings. **Help: Check for Updates…** asks right away. An update is installed from the status bar while you keep working, and used from the next start on. Only the compressed program is downloaded, not the installer.

How it works:

1. The program reads `latest.json` from the latest release, with the newest version and the name, size and checksum of its package.
2. It downloads the package and compares it with the size and the checksum.
3. It renames the running program to `*.old`, puts the new one in its place, and removes the old one at a later start.

The checksum notices damaged downloads. It does not protect against somebody who can publish releases in the repository.

Copies that were not installed, such as those built by Cargo, never replace themselves.

## Publishing a version

1. Raise `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and commit both.
2. Push a tag with the same version:

   ```powershell
   git tag v0.2.0
   git push origin main v0.2.0
   ```

The workflow in `.github/workflows/release.yml` then runs the tests, builds the files and publishes the release. The version must be higher than the last one, because installed copies only move forward.

To build the same files on your computer, into `target\release-files`:

```powershell
dotnet tool install --global wix --version 5.0.2
.\installer\build.ps1
```
