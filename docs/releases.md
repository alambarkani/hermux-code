# Releases

## Installing

Download `HermuxCode-<version>-x64.msi` from the [latest release](https://github.com/alambarkani/hermux-code/releases/latest) and open it. It installs for the current user into `%LOCALAPPDATA%\Programs\HermuxCode-egui`, without administrator rights, and adds **HermuxCode** to the Start menu and to the list of installed apps. Settings are kept when it is removed.

The installer is not signed yet, so Windows may show a warning before it runs.

## Updating

Installed copies ask GitHub for a new version at startup and every six hours, which can be switched off in the settings. **Help: Check for Updates…** asks right away. An update is installed from the status bar while you keep working, and used from the next start on. Only the compressed program is downloaded, not the installer.

How it works:

1. The program reads `latest.json` from the latest release, with the newest version and the name, size and checksum of its package.
2. It checks the signature in `latest.json.minisig` with the public key that is built into it, and refuses releases without a valid one.
3. It downloads the package and compares it with the size and the checksum.
4. It renames the running program to `*.old`, puts the new one in its place, and removes the old one at a later start.

Somebody who can publish releases in the repository, but does not have the private key, therefore cannot send updates to installed copies. Version 0.1.0 does not check signatures yet.

Copies that were not installed, such as those built by Cargo, never replace themselves.

## The key for updates

This is needed once, before the first signed release:

1. Create the key and choose its password:

   ```powershell
   cargo run --release --package release-signer -- create-key "$HOME\.hermux\update.key"
   ```

2. Let the release workflow use it. The second command asks for the password:

   ```powershell
   Get-Content -Raw "$HOME\.hermux\update.key" | gh secret set HERMUX_SIGNING_KEY
   gh secret set HERMUX_SIGNING_PASSWORD
   ```

3. Commit `installer/update-key.pub`.

Keep a copy of the private key and the password somewhere safe, and never commit them. Installed copies only accept updates that are signed with this key. Without it, everybody has to run a new installer.

## Publishing a version

1. Raise `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and commit both. If you also update dependencies, run `cargo run --package notices` and commit `THIRD-PARTY-NOTICES.txt` as well.
2. Push a tag with the same version:

   ```powershell
   git tag v0.2.0
   git push origin main v0.2.0
   ```

The workflow in `.github/workflows/release.yml` then builds the files, makes sure that the tests of this commit have passed, signs the files and publishes the release. The tests run for every push, so a release is fastest when they are already done. If they are still running, it waits for them, and if they failed, nothing is published. The version must be higher than the last one, because installed copies only move forward.

To build the same files on your computer, into `target\release-files`:

```powershell
dotnet tool install --global wix --version 5.0.2
.\installer\build.ps1
```
