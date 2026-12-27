# Setting up Kuma

This page holds what the steps in [the README](../README.md#set-up) leave out.

## Tell git who you are

Git writes your name and email into each save. When you never gave them to git, do it once:

```sh
git config --global user.name "Jane Doe"
git config --global user.email jane@example.com
```

## Linux

Rust needs a C compiler to install a program. When `cargo install` names a missing `cc`, install one, such as the package `build-essential` on Debian and Ubuntu.

## Windows

In PowerShell, write `$HOME` for `~` in each command.

## Install betterleaks

Run the command for your system. It puts the program into `~/.cargo/bin`, where Rust also puts `kuma`. Without Rust, write another existing folder on your `PATH` for `~/.cargo/bin`.

Linux:

```sh
curl -fsSL https://github.com/betterleaks/betterleaks/releases/download/v2.0.3/betterleaks_2.0.3_linux_x64.tar.gz | tar -xz -C ~/.cargo/bin betterleaks
```

macOS:

```sh
curl -fsSL https://github.com/betterleaks/betterleaks/releases/download/v2.0.3/betterleaks_2.0.3_darwin_arm64.tar.gz | tar -xz -C ~/.cargo/bin betterleaks
```

Windows, in PowerShell:

```powershell
curl.exe -fsSL -o betterleaks.zip https://github.com/betterleaks/betterleaks/releases/download/v2.0.3/betterleaks_2.0.3_windows_x64.zip
Expand-Archive betterleaks.zip -DestinationPath betterleaks
Move-Item betterleaks/betterleaks.exe $HOME/.cargo/bin
```

On another processor, write `linux_arm64`, `darwin_x64` for a Mac with an Intel chip, or `windows_arm64`.
[The release page](https://github.com/betterleaks/betterleaks/releases/tag/v2.0.3) also has the checksums.
When macOS blocks a file that you downloaded with a browser, allow it under Privacy & Security in the system settings.

## The permission block

The block lets Claude read and edit the files of the store, and run the listed `kuma` commands, without a question.
The `ask` line opens a dialog before Claude loosens the rules for passwords and keys.
Do not allow `curl` there, because it can send your store to any address.
On Windows, add each `Bash` line a second time with `PowerShell`, such as `"PowerShell(kuma check *)"`.

## Use a store that exists

When your store is already in a private repository, clone it in step 3 in the place of `kuma init`:

```sh
git clone --branch main <address> ~/.local/share/kuma
kuma use ~/.local/share/kuma
```

Git must [remember your login](https://docs.github.com/en/get-started/git-basics/caching-your-github-credentials-in-git) here too.
A session starts with the newest saves from that repository, and each save joins them with yours.
When two saves contradict each other, Claude asks you.

## Keep the store in another folder

Run `kuma init ~/brain` in step 3. In the permission block, write `~/brain` for `~/.local/share/kuma`.
Change the block in the same way when you give `kuma use` another folder.

## Install without Rust

This works when a [release of `kuma`](https://github.com/mmedum/kuma/releases) exists.

1. Download `kuma` from its release, and rumdl 0.2.72 or later from [its releases](https://github.com/rvben/rumdl/releases).

2. With the [GitHub command line](https://cli.github.com), you can check that the file of `kuma` comes from this repository. Use the name that it has as you downloaded it, before you unpack it:

   ```sh
   gh attestation verify <file> --repo mmedum/kuma
   ```

3. Unpack both, and put them and `betterleaks` in a folder on your `PATH`.

macOS and Windows warn about `kuma`, because it is not signed for them.

## Compare notes with a PDF

With `pdftotext` of [Poppler](https://poppler.freedesktop.org) installed, Kuma also compares Claude's notes with a PDF that you hand over.

## Turn off the daily question to GitHub

Once a day, a session asks GitHub whether a newer release exists. The same happens when you ask Claude whether Kuma is up to date.
GitHub sees your network address and the version and language of your git, and nothing about your store.
To turn the daily question off, write this line into `~/.config/kuma/config.toml`, and create the file when it does not exist:

```toml
look_for_releases = false
```
