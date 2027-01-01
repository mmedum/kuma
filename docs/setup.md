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

The block lets Claude read and edit the files of the store, and run the listed `kuma` commands, without a question. Claude Code still asks before Claude deletes a file.
The `Read` line lets Claude open the guides of the plugin, such as the one for "forget this". Without it, Claude asks you before it reads one.
The `ask` line opens a dialog before Claude loosens the rules for keys and tokens, or uses another folder as the store.
Allow another folder only when it is yours, because the git settings of a folder can start a program.
Do not allow `curl` there, because it can send your store to any address.
On Windows, add each `Bash` line a second time with `PowerShell`, such as `"PowerShell(kuma check *)"`.

## Use a store that exists

When your store is already in a private repository, do every step of the README, but clone the store in step 3 in the place of `kuma init`:

```sh
git clone --branch main <address> ~/.local/share/kuma
kuma use ~/.local/share/kuma
```

When you already ran `kuma init` here and the new store holds nothing yet, delete its folder before the clone.

Git must [remember your login](https://docs.github.com/en/get-started/git-basics/caching-your-github-credentials-in-git) here too.
A session starts with the newest saves from that repository, and each save joins them with yours.
When two saves contradict each other, Claude asks you.

## Keep the store in another folder

Run `kuma init --name Sam ~/brain` in step 3. In the permission block, write `~/brain` for `~/.local/share/kuma`.
Change the block in the same way when you give `kuma use` another folder.

## Look at the store with another program

Every item is a plain markdown file, so you can read the store in any editor, in Obsidian or on GitHub. Change nothing there, and tell Claude what is wrong instead:

- Obsidian shows the name of the file and not the title of the item.
- When you edit one property of an item, [Obsidian can write all of them in another form](https://forum.obsidian.md/t/non-source-mode-property-edits-detrimentally-convert-flow-to-block-style-multi-level-yaml-list-of-lists-sequence-of-sequences/101635). `kuma save` refuses an item in that form.
- Do not rename or move a file, because Kuma knows an item by its path.

A new store leaves the settings of Obsidian out of its saves. When your store has no `.gitignore`, ask Claude to add one with the lines `.obsidian/` and `.DS_Store`, and to save it.

## Install without Rust

This works when a [release of `kuma`](https://github.com/mmedum/kuma/releases) exists.

1. Download the file for your system: `kuma` from its release, and rumdl 0.2.72 or later from [its releases](https://github.com/rvben/rumdl/releases). Get `betterleaks` as [its section](#install-betterleaks) says.

2. With the [GitHub command line](https://cli.github.com), you can check that the file of `kuma` comes from this repository. Use the name that it has as you downloaded it, before you unpack it:

   ```sh
   gh attestation verify <file> --repo mmedum/kuma
   ```

3. Unpack both, and put them and `betterleaks` in a folder on your `PATH`. Then go on with step 3 of [the README](../README.md#set-up).

macOS and Windows warn about `kuma`, because it is not signed for them. On macOS, allow it under Privacy & Security in the system settings. On Windows, choose "More info" and then "Run anyway".

## Turn off the daily question to GitHub

Once a day, a session asks GitHub whether a newer release exists. The same happens when you ask Claude whether Kuma is up to date.
GitHub sees your network address and the version and language of your git, and nothing about your store.
To turn the daily question off, write this line into `~/.config/kuma/config.toml`, and create the file when it does not exist:

```toml
look_for_releases = false
```
