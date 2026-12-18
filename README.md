# taffle

Convert audiobooks and music (m4b/m4a, mp3, opus/ogg, flac, wav) into Tonie Audio
Format (TAF) files for use with teddycloud-backed Tonieboxes. One direct transcode
(source → Opus), sample-accurate chapters, silence trimming and pause normalization,
and a built-in TAF validator (`taffle info`).

```console
$ taffle book.m4b
wrote book.taf (1:04:12, 16 chapters)
wrote book.jpg
```

The same engine has a window over it — **Taffle** — which takes a whole batch of books,
keeps each one's options its own, and converts them in parallel.

## Install

Every release carries both programs for each platform, on the
[releases page](https://github.com/mhert/taffle/releases): `taffle-cli` is the command,
`taffle-gui` is the window. `SHA256SUMS` beside them covers every file in the release;
download it next to whatever you took and check what arrived before installing it:

```sh
sha256sum --ignore-missing -c SHA256SUMS
# macOS ships no sha256sum: shasum -a 256 --ignore-missing -c SHA256SUMS
```

**Debian and Ubuntu** — the command as a package for Debian 13 and Ubuntu 24.04, each
linking that distro's own libopus; take the file built for the distro you are on. Ubuntu
26.04 has no command package of its own: take the Ubuntu 24.04 one, which installs there
and asks for nothing but libopus.

```sh
sudo apt install ./taffle-cli_<version>_amd64_debian13.deb
```

The window is packaged for Ubuntu 26.04 only: it needs Qt 6.10 or newer, and 26.04 is the
first Debian or Ubuntu to ship one.

```sh
sudo apt install ./taffle-gui_<version>_amd64_ubuntu26.04.deb
```

On Debian 13 and Ubuntu 24.04 the window comes as the AppImage below instead.

`taffle-cli` takes the place of the `taffle` package earlier releases carried: installing it over
that one replaces it rather than colliding with it.

**Arch** — the built packages, or the `PKGBUILD` beside them to build your own (it builds both):

```sh
sudo pacman -U taffle-cli-<version>-1-x86_64.pkg.tar.zst
sudo pacman -U taffle-gui-<version>-1-x86_64.pkg.tar.zst
```

**Other Linux** — the window as an AppImage: one file carrying the Qt it draws itself
with and the libopus it decodes through, for the distros the packages above were not
built for — Debian 13 and Ubuntu 24.04 among them, whose Qt is too old for the window's
package. It runs on a glibc of 2.35 or newer — Ubuntu 22.04, Debian 12, and anything
younger. Nothing is installed: make it executable and run it.

```sh
chmod +x taffle-gui-<version>-x86_64.AppImage
./taffle-gui-<version>-x86_64.AppImage
```

The command has no AppImage; on these distros it is built from source (below).

**macOS** — a tarball per program and architecture, each carrying its own libopus, so
nothing needs installing alongside it. The window ships as `Taffle.app`, which carries
the Qt it draws itself with as well: unpack it, clear the quarantine macOS tags a
download with, and drag it into `/Applications`.

```sh
mkdir -p taffle-gui && tar -xzf taffle-gui-<version>-aarch64-macos.tar.gz -C taffle-gui
xattr -cr taffle-gui/Taffle.app
mv taffle-gui/Taffle.app /Applications/
```

The command is the tarball beside it, and goes wherever you keep your binaries:

```sh
mkdir -p taffle && tar -xzf taffle-cli-<version>-aarch64-macos.tar.gz -C taffle
sudo mv taffle/taffle /usr/local/bin/
sudo xattr -c /usr/local/bin/taffle
```

Both archives carry the license and the readme beside the program, which is why each
unpacks into a directory of its own rather than the current one; what is left in there
is yours to keep or delete. Neither is signed, so Gatekeeper holds back what it has not
been told about — the two `xattr` lines are that telling. The command-line archive was
named `taffle-<version>-…` in earlier releases; what it holds has not changed.

**Windows** — two installers, one per program. `taffle-gui-<version>-x86_64-setup.exe`
is the window, and the one to take if you would rather click than type: it carries the
Qt it needs and leaves a `Taffle` entry in the Start menu.
`taffle-cli-<version>-x86_64-setup.exe` installs the command and puts it on PATH. Each
has a zip beside it — `taffle-gui-<version>-x86_64-windows.zip` and
`taffle-cli-<version>-x86_64-windows.zip` — holding the same files to unpack wherever
you like. The command-line files were named `taffle-<version>-…` in earlier releases;
what the installer puts on the machine has not moved, so it upgrades in place. Both
installers are unsigned, so SmartScreen will warn on first run.

### From source

From a clone of this repository, this builds either program and puts it in
`~/.cargo/bin`:

```sh
cargo install --path crates/taffle-cli
cargo install --path crates/taffle-gui
```

Building needs a C toolchain and **libopus** — `libopus-dev` on Debian and Ubuntu,
`opus` on Homebrew, `opus-dev` on Alpine. The Opus bindings look the library up with
`pkg-config` and fall back to building their own vendored copy with CMake, which is
slower and wants a CMake older than 4; installing the system library is the shorter
road. Nothing is needed at runtime — a released binary carries what it needs.

The window needs **Qt 6.10 or newer** on top of that (6.12 recommended), the development
files rather than the libraries alone, qtbase's and qtdeclarative's private headers among
them: it is built on [Qt Bridge for Rust](https://crates.io/crates/qtbridge), which compiles
its bridge against that Qt and finds it through `qmake6` (or `qmake`) on `PATH` — there is no
build script of the crate's own. That is `qt6-base-dev`, `qt6-base-private-dev`,
`qt6-declarative-dev` and `qt6-declarative-private-dev` on Debian and Ubuntu (Ubuntu 26.04 or
newer; older releases ship too old a Qt), `qt6-base` and `qt6-declarative` on Arch, `qt` on
Homebrew; Qt's own installer and aqt ship the private headers with every Qt. Qt is needed
where the window runs, too, for the QtQuick modules its chrome imports: Arch and Homebrew
ship those in the same packages, Debian and Ubuntu split them into `qml6-module-qtquick*`
packages of their own, and the `taffle-gui` deb names every one it loads.

## Usage

```
taffle <INPUT>... [options]          # convert to TAF
taffle info <FILE.taf>...            # inspect/validate TAF files

Options (convert):
  -o, --output <PATH>                Output .taf. Default: first input's name + .taf
      --skip-leading <SECONDS>       Drop N seconds from the very start
                                     (e.g. 4.0 for Audible's intro)
      --skip-trailing <SECONDS>      Drop N seconds from the very end
                                     (e.g. 2.45 for Audible's outro)
      --trim-pause-leading           Trim leading silence at the start of chapter 1
                                     (applied after --skip-leading)
      --trim-pause-each-chapter      Trim leading silence at the start of every
                                     chapter (implies chapter 1 too)
      --add-pause-leading <SECONDS>  Insert silence at the start of chapter 1
                                     (after any trimming)
      --add-pause-each-chapter <SECONDS>
                                     Insert silence at the start of every chapter
      --chapters <LIST>              Override chapter marks
                                     ("0:00,12:34,1:02:10.5")
      --pieces <N>                   Write the book as N files, cut at chapter starts
      --split-after <LIST>           Write the book as several files, cut after the
                                     chapters listed (e.g. 1,5,6)
      --no-cover                     Don't extract embedded cover art
```

`taffle --help` states the same thing at length, including what stacks with what.

### Converting

One book, written beside itself as `book.taf`, with its cover art beside that as
`book.jpg` or `book.png`:

```sh
taffle book.m4b
```

Several files are one book. They play in the order they are named, and each of them
begins a chapter:

```sh
taffle 01.mp3 02.mp3 03.mp3 -o album.taf
```

An m4b's own chapter marks are kept where it carries any. `--chapters` overrides
whatever the inputs carry, in the formats `SS(.ms)`, `MM:SS(.ms)` and `HH:MM:SS(.ms)`:

```sh
taffle book.m4b --chapters 0:00,12:34,1:02:10.5
```

A Toniebox plays 99 chapters. More than that is a warning and not a refusal — the
file is written all the same.

### Normalizing the pause a book opens with

Publisher intros, a beat of silence, half a second of nothing: books do not begin the
same way twice. The three operations run in the order they are stated — drop, then
trim, then insert — so this is exactly one second of silence in front of the first
sound of the book, whatever was in front of it before:

```sh
taffle book.m4b --skip-leading 4.4 --trim-pause-leading --add-pause-leading 1.0
```

`--trim-pause-each-chapter` and `--add-pause-each-chapter` do the same for every
chapter. At chapter 1 the two `--add-` options add up: each of them states what it puts
in, and neither takes the other's place.

### Splitting a book into pieces

A long book can be written as several files — one per Tonie, say. `--pieces` splits it
evenly and then moves every cut to the chapter start nearest to it, so no chapter is cut
in two and the pieces are as long as their chapters make them. What they will be is said
before the conversion starts, from what the files state about themselves:

```console
$ taffle book.m4b --pieces 3
3 pieces:
  book-1.taf  ~22:50  (chapters 1-6)
  book-2.taf  ~19:47  (chapters 7-11)
  book-3.taf  ~21:35  (chapters 12-16)
wrote book-1.taf (22:50, 6 chapters)
wrote book-1.jpg
wrote book-2.taf (19:47, 5 chapters)
wrote book-2.jpg
wrote book-3.taf (21:35, 5 chapters)
wrote book-3.jpg
```

Each piece is a book of its own: its chapters count from 1, it has its own audio id, and
the cover is beside it. The chapters are the ones the conversion would have anyway — an
m4b's own marks, one per file where several are given, or the `--chapters` list — and a
book with fewer of them than pieces is refused before anything is written.

`--split-after` puts the cuts where you say instead: every chapter listed ends a piece. On
that same book of sixteen chapters, this writes chapter 1, chapters 2-5, chapter 6 and
chapters 7-16 as four files:

```sh
taffle book.m4b --split-after 1,5,6
```

The chapter numbers are the ones the conversion has, counted from 1, and they have to
strictly increase. A chapter with nothing behind it to begin a piece with is refused before
anything is written, and the pieces are named, covered and said as with `--pieces`.

`--skip-trailing` drops seconds off the very end, the way `--skip-leading` drops them off
the start. What is done to the start of a book is done to the first piece. The seconds
`--skip-trailing` drops come off the last piece, and the cuts are planned over what is left,
so they can move earlier cuts; the per-chapter options reach every chapter of every piece.

### Reading a TAF back

`taffle info` reads a file the way a Toniebox reads one — the header block, then the
audio region one 4096-byte block at a time, hashed as it goes — and prints what the
file holds once it has been found to hold it:

```console
$ taffle info book.taf
book.taf
  audio id: 1787235111
  duration: 1:04:12
  audio: 52588544 bytes
  chapters: 16
      #  block  start
      1      0   0:00
      2    648   3:15
      3   1326   6:38
      4   2084  10:26
      5   2784  13:56
      6   3505  17:32
      7   4566  22:50
      8   5313  26:34
      9   5974  29:53
     10   7064  35:19
     11   7717  38:35
     12   8522  42:37
     13   9586  47:56
     14  10312  51:34
     15  10945  54:43
     16  11681  58:24
  valid
```

The block is where a chapter starts in the file — block *n* begins at offset
`4096 * (n + 1)` — which is what a box seeks on and what the header holds. A file that
is not the one its header describes gets no report: it is said on stderr instead,
naming the file and what went wrong, and the exit code is 1.

```console
$ taffle info sine.taf broken.taf; echo "exit $?"
sine.taf
  audio id: 444913029
  duration: 0:09
  audio: 110592 bytes
  chapters: 1
      #  block  start
      1      0   0:00
  valid
broken.taf: the audio does not hash to the sha1 its header states: header 1bc822ae550f04dce13ed223bba9927fb845a1f4, audio 1ac822ae550f04dce13ed223bba9927fb845a1f4
error: 1 file is not the TAF its header describes
exit 1
```

Every file named is read, whatever the ones in front of it came to, so a run over a
directory of books says what is wrong with each of them in one go. The code is 0 only
if every file validated — structure *and* SHA-1.

## The crates

| Crate | What it is |
|---|---|
| [`taf`](crates/taf) | The Tonie Audio Format itself: header codec, Ogg framing, packet padding, reader and writer. `no_std`, no dependencies, hashing inverted to a trait — small enough for the box's own microcontroller. |
| [`taf-encode`](crates/taf-encode) | The conversion engine: decode (symphonia, libopus), resample to 48 kHz stereo, trim and pad silence, resolve chapters, encode Opus across every core into `taf`'s writer — deterministically: the file is the audio's, not the machine's. |
| [`taffle`](crates/taffle) | The application layer a frontend sits on: paths, the output name, the cover beside the file, progress — and reading a TAF back, block by block, to say whether it holds. |
| [`taffle-cli`](crates/taffle-cli) | The `taffle` binary — argument parsing, progress, error rendering, and nothing else. |
| [`taffle-gui`](crates/taffle-gui) | The Qt dialog on the same application layer: a batch of books, each its own options, converted in parallel. |

`crates/taf/FORMAT.md` describes the file format in full and cites teddycloud for
every constant it states.

## License

Licensed under the MIT license ([LICENSE](LICENSE)).

### Third-party licences

The command line links nothing under the LGPL. The window does, twice:

- It is built on [Qt Bridge for Rust](https://crates.io/crates/qtbridge) (the `qtbridge` crates,
  0.4.1, by The Qt Company), which it takes under the **LGPL-3.0** and links **statically** into
  `taffle-gui`. What lets anybody run the window with a modified Qt Bridge is this repository:
  its complete source, with `Cargo.lock` pinning the exact versions a release was built from. A
  `[patch.crates-io]` entry pointing at the modified crates and
  `cargo build --release -p taffle-gui` relink it.
- It draws itself with **Qt 6**, which it takes under the **LGPL-3.0** and links dynamically.
  The Debian, Ubuntu and Arch packages use the distribution's Qt; the AppImage, the macOS bundle
  and the Windows zip and installer carry Qt 6.12.1 as separate libraries that can be swapped for
  another build of the same version. Qt's source is at
  [download.qt.io](https://download.qt.io/official_releases/qt/6.12/6.12.1/), and the
  third-party components Qt contains are listed in
  [Licenses Used in Qt](https://doc.qt.io/qt-6/licenses-used-in-qt.html).

Every window artifact carries [`THIRD-PARTY-NOTICES.txt`](packaging/licenses/THIRD-PARTY-NOTICES.txt)
saying the same, together with the [LGPL-3.0](packaging/licenses/LGPL-3.0.txt) and the
[GPL-3.0](packaging/licenses/GPL-3.0.txt) it adds its permissions to: beside the program in the
macOS tarball and the Windows zip and install directory, in `/usr/share/doc/taffle-gui/` in the
deb, in `/usr/share/licenses/taffle-gui/` in the Arch package, and in `usr/share/doc/taffle-gui/`
inside the AppImage (`--appimage-extract` unpacks it).
