<p align="center"><img src="assets/icon.png" width="96" alt="Notefast++ icon"></p>

<h1 align="center">Notefast++</h1>

<p align="center">
A fast, lightweight text and code editor for Windows, written in Rust.<br>
Opens a 250&nbsp;MB file in about a second, stays smooth while you type in it, and never loses unsaved work.
</p>

<p align="center"><img src="docs/multicursor.png" alt="Multi-cursor editing: every occurrence of a word selected" width="820"></p>

## Why

Notepad++ is great, but it shows its age: no command palette and limited multi-cursor editing.
Notefast++ keeps what makes it good (instant start, tabs, syntax highlighting, encodings, line tools) and adds the modern editing comforts.

## Features

- **Large files**: the text lives in a rope, and only visible lines are drawn. Syntax highlighting runs on a background thread, so the UI never waits for it.
- **Syntax highlighting** for about 230 languages, detected from the file name or the first line.
- **19 themes**, 13 dark and 6 light: Ocean, One Dark, Dracula, Monokai, Nord, Catppuccin, Gruvbox, Solarized, GitHub and more. The whole UI follows the theme, not only the text. View > Theme > "Follow Windows" switches between a dark and a light theme of your choice when Windows changes mode.
- **Command palette** (`Ctrl+Shift+P`): every command, theme and language in one fuzzy search.
- **Go to anything** (`Ctrl+P`): open tabs and recent files, or `:123` to jump to a line.
- **Multi-cursor**:
  - `Ctrl+click` adds a cursor.
  - `Alt+drag` or `Alt+Shift+arrows` makes a column (block) selection.
  - `Ctrl+Shift+D` selects the next occurrence; `Alt+F3` selects all of them.
  - Each multi-cursor edit is a single undo step.
- **Hot exit**: close the editor with unsaved tabs, even never-saved "new 1" tabs, and they all come back exactly as you left them.
- **File watching**: files changed by another program are reloaded. A log you are reading at the end keeps following new lines, and the reload can be undone.
- **Works without a graphics card**: on Windows Server, in a virtual machine or over Remote Desktop, where Windows has no usable OpenGL driver, the window is drawn by the processor, and only the parts that change are redrawn, so it stays smooth.
- **Single instance**: opening a file from Explorer adds a tab to the running window.
- **Encodings**: UTF-8, UTF-8 with BOM, UTF-16 LE/BE and ANSI (Windows-1252), detected on load and switchable from the status bar. Line endings (CRLF / LF / CR) are kept on save.
- **Find and replace**: regex, match case, whole word, "Select all" (one cursor per match), "List all" (matching lines in a panel). Occurrences of the word under the caret are highlighted.
- **Find in files** (`Ctrl+Shift+F`): searches a whole folder on every CPU core in the background, with file filters such as `*.rs *.toml`. Binary files and folders like `.git`, `target` and `node_modules` are skipped. Click a result to open the file at that line. It searches 26 000 files (590 MB) in under a second, with the files already in the OS cache.
- **Code folding** by indentation, for every language: click the arrow in the margin, or use `Ctrl+Alt+F` / `Ctrl+Alt+Shift+F` / `Alt+0` / `Alt+Shift+0`. Folding 77 000 blocks in a 50 MB file takes about 1 ms.
- **Bookmarks**: `Ctrl+F2` sets one, `F2` / `Shift+F2` jump between them. They follow the text as you edit and are saved with the session, like folds.
- **Macros**: `Ctrl+Shift+R` starts and stops recording, `Ctrl+R` plays it back. "Play to end of file" repeats it on every line below. Typing, navigation, clipboard and editing commands are recorded; mouse clicks are not.
- **Split view** (`Ctrl+\`): two tabs side by side. Drag the divider to resize, double-click it to center. Click a pane or press `F8` to switch.
- **Editing tools**:
  - automatic bracket and quote pairs;
  - smart Enter between brackets;
  - move, duplicate, delete or comment lines;
  - upper, lower, title and inverted case;
  - sort lines (A→Z, Z→A, case-insensitive, natural order);
  - remove duplicate or empty lines;
  - join lines, trim spaces, convert tabs ↔ spaces.
- **Code screenshots** (`Ctrl+Shift+K`, also in the Edit and right-click menus): select some code, or put the caret on the first line of a function, and get a clean image of it. The preview updates as you change the theme, language, background (gradients, a solid color of your choice or transparent), padding, text size, width, format (16:9, 1:1…), window bar, shadow, line numbers, title and a note under the code. Copy the image or save it as PNG, at 1×, 2× or 3×.

<p align="center"><img src="docs/codeshot-example.png" alt="A code screenshot made with Notefast++" width="640"></p>

- **Folder panel** (`Ctrl+Shift+E`, File > Open Folder): the tree of a project on the left. Folders are read when you expand them; files created elsewhere show up on their own. The open file is highlighted, and Find in files starts in that folder.
- **Minimap** on the right: the whole file in color at a glance; click or drag in it to move.
- **Change history** in the margin, as in Notepad++: orange for lines changed since the last save, green for lines changed and saved.
- **Links**: `Ctrl+click` on an address (`https://…`, `www.…`) opens it in your browser; holding `Ctrl` underlines it.
- **Column editor** (`Alt+C`): insert the same text, or numbers that count up (start, step, leading zeros), at every cursor, or down the column from the caret to the end of the file.
- **About and help** (`?` menu, `F1`): version, author and license, links to the release notes and to report a problem, a manual update check, a button that copies the version and Windows build for bug reports, and the licenses of every open source component built in. `?` > Error Log opens the log of errors and crashes, to attach to a bug report.
- **Small things that save time**:
  - `Ctrl+C` / `Ctrl+X` with nothing selected copy or cut the whole line, and pasting it puts it back above the current line;
  - drag tabs to reorder them;
  - indent guides, and spaces and tabs shown as dots and arrows (View menu);
  - `Ctrl+B` jumps to the matching bracket, `F5` inserts the date and time, `F11` is full screen, and the window can stay on top;
  - Edit > Convert: Base64 and URL encode/decode, JSON format and minify (key order is kept);
  - Settings > Saving: save automatically when you leave the window, trim trailing spaces and end files with a newline on save;
  - the status bar counts selected words, and a click on "Ln, Col" opens Go to line.
- **Word completion** (`Ctrl+Space`): words from the document that start like the one you are typing; keep typing to narrow the list, `Enter` or `Tab` inserts. A single match is inserted at once.
- **Compare two files** (`Ctrl+Alt+C`), built in where Notepad++ needs a plugin: the tab is shown next to the previous one, changed lines in amber, added in green, removed in red, with markers along the scrollbar. `F7` / `Shift+F7` move both sides to the next or previous difference; the comparison follows your edits. Hatched blank rows keep matching lines level, and both sides scroll together.
- **Function list** (`Ctrl+Shift+O`): a side panel with the functions, types and modules of the file (Rust, Python, JavaScript/TypeScript, Go, C/C++/C#/Java/PHP/Kotlin…, Markdown headings). The one around the caret is highlighted; type to filter, `Enter` jumps.
- **Customizable shortcuts** (Settings > Keyboard Shortcuts, or the palette): click a shortcut and press the new combination; a combination taken from another command moves to the new one. Changes are saved with the settings.
- **Spell checking** with the dictionaries that come with Windows (nothing to download): mistakes in plain text, Markdown and LaTeX get a red wavy underline; right-click one for suggestions or to add the word to the dictionary. In code, only comments and strings are checked, and words that look like code (`camelCase`, `snake_case`, paths, `ALL_CAPS`) are left alone. Settings > Spelling picks the language (the interface language by default), turns off the code part, or turns it all off.
- **Print, export to PDF and HTML** (File menu): the document with its colors and line numbers. Print opens the page in your browser with the print dialog, so you get its preview and margins. Export to PDF writes the file directly, through Edge or Chrome without opening a window, with no header or footer. Print and PDF use a light theme; HTML export uses the current one. Markdown files are exported rendered (headings, lists, tables, checkboxes, images), not as source.
- **Markdown preview** (`Ctrl+Shift+M`, View menu): Markdown files get a rendered view beside the text, updated as you type: headings, lists, tables, quotes, task lists, and code blocks colored like in the editor. The preview scrolls along with the text. Web links open in your browser, links to other files open them in a tab. HTML blocks show their text; images are not shown.
- **File history** (`Ctrl+Alt+H`, File menu): every save keeps a copy of the file, the last 50 versions, without Git or any setup. Pick a version to open it, compare it side by side with the current text, or restore it (`Ctrl+Z` undoes). Files over 10 MB are not copied.
- **Table view for CSV and TSV** (`Ctrl+Alt+T`, View menu): the rows as aligned, colored columns with a header and line numbers. The separator is detected (comma, semicolon as in French Excel exports, or tab), and quoted fields with commas or line breaks are understood. Click a header to sort (numbers as numbers, the file keeps its order); double-click a cell to edit it, and only that cell changes in the file, quoted if needed.
- **Quick note** (`Ctrl+Alt+N`, from any program): while Notefast++ is running, even minimized, `Ctrl+Alt+N` brings it up on a note with the caret at the end. Type, then press `Ctrl+Alt+N` again: the note is saved and the window minimized. The note saves itself whenever you leave the window, too.
- **Live log follow** (`Ctrl+Alt+L`, View menu): the file is re-read twice a second, even when the window is in the background, and the view stays at the end like `tail -f`. Lines with ERROR, FATAL or EXCEPTION turn red, WARN lines orange, with counters in a bar on top. Type in the bar's filter to list the matching lines in the results panel.
- **Password-encrypted files** (File > Encrypt with a Password): the file is saved with AES-256-GCM, its key derived from the password with PBKDF2-SHA256 (600 000 rounds). Opening it asks for the password. The text is never written unencrypted: no backup copy, and closing asks to save even with hot exit. There is no way to recover a forgotten password.
- **Calculations in text** (`F9`): put the caret after `12*3` or `2,5 × 4 =` (or select an expression) and press `F9`; the result is appended (`= 36`). `+ - * / × ÷ ^ %` and parentheses, comma or dot decimals. Select a few numbers (a column with `Alt+drag`, say) and the status bar shows their sum, average and count; click it to copy the sum.
- **Clipboard history** (`Ctrl+Shift+V`): the last 20 texts copied in Notefast++ or pasted from elsewhere, with a filter. Kept in memory only, never written to disk.
- **Checkboxes** in Markdown and plain text: `- [ ]` and `- [x]` are drawn as real boxes; click one to check or uncheck it. Search > To-Do (`Ctrl+Alt+K`) lists every unchecked box of the open tabs and recent files in the results panel.
- **Markdown tables that align themselves**: in a `| a | b |` table, `Tab` lines the columns up and selects the next cell (`Shift+Tab` the previous one); after the last cell, a new row is added. Edit > Align Markdown Table does it without moving.
- **QR code** (`Ctrl+Alt+Q`, Edit menu): the selection, or the whole text, as a QR code to scan with a phone: a link, a Wi-Fi password, a shopping list, without a cable or an account.
- **Writing mode** (`Shift+F11`): full screen, nothing but the text in a centered column, a word count and an optional word goal with a progress bar. `Esc` leaves it.
- **Hex editor** (`Ctrl+Shift+H`, View menu): the bytes of the file, 16 per line, with offsets and the printable characters. A saved file is read from disk, only the lines on screen, so even a huge binary opens at once. Type hex digits to overwrite bytes, or characters after `Tab` switches to the right column; changed bytes are highlighted, `Ctrl+Z` undoes, and `Ctrl+S` writes them in place without rewriting the file. Closing or leaving the view with changes asks first. An unsaved tab shows its text as it would be saved, read-only.
- **Windows integration** (Settings > Windows Integration): "Edit with Notefast++" in the Explorer right-click menu, and Notefast++ in "Open with" for text and code files, for your account only (no admin rights). The window opens where you left it.
- **Updates in one click**: a button in the status bar when a new version is out; it downloads, verifies, replaces the exe and restarts with your tabs.
- **Right-click menus**: the editor offers cut, copy, paste, comment, bookmark and fold; a tab offers close others, close to the right, copy path, show in Explorer and move to the other view.
- **English and French interface**, following the Windows language.
- **Word wrap**, line numbers, zoom (`Ctrl+wheel`), current-line highlight and bracket matching.

<p align="center">
<img src="docs/main.png" alt="Folded code and bookmarks" width="49%">
<img src="docs/split.png" alt="Split view" width="49%">
<img src="docs/palette.png" alt="Command palette" width="49%">
<img src="docs/light.png" alt="GitHub light theme" width="49%">
<img src="docs/symbols.png" alt="Function list" width="49%">
<img src="docs/compare.png" alt="Comparing two files" width="49%">
<img src="docs/find.png" alt="Find and replace" width="49%">
<img src="docs/folder.png" alt="Folder panel and minimap" width="49%">
<img src="docs/codeshot.png" alt="Code screenshot settings" width="49%">
<img src="docs/markdown.png" alt="Markdown preview" width="49%">
<img src="docs/hex.png" alt="Hex view" width="49%">
<img src="docs/table.png" alt="CSV table view" width="49%">
</p>

## Performance

Measured on an AMD Ryzen 7 5800H with 32 GB of RAM, Windows 11, both editors opened from the command line on the same file.
Notepad++ is version 8.9.9.1 (64-bit), started with `-nosession -multiInst`.
"Ready" is the time until the window title shows the file.
Memory is the working set 8 s after opening.
To reproduce, run `python bench/open_bench.py FILE EXE [ARGS...]`.

| File | Notefast++ | Notepad++ |
|---|---|---|
| Empty | 0.6–0.8 s · 150 MB | 0.7 s · 82 MB |
| 50 MB, 775 000 lines of Rust | 0.7 s · 220 MB | 0.8 s · 185 MB |
| 250 MB, 3.9 million lines | 1.0 s · 450 MB | 1.0 s · 354 MB |

Inside the editor, on the 50 MB file:

| Operation | Time |
|---|---|
| Measuring all lines on load | 45 ms |
| Drawing a frame | 0.14 ms (first frame 10 ms) |
| Jumping to line 400 000 | 6 ms |
| Typing a character (worst of 5) | 0.95 ms |
| Typing one character with 775 000 cursors (one per line) | 0.5 s |

Notefast++ uses more memory at rest because it draws with the GPU: counted with an allocator hook, the editor itself holds about 7 MB with an empty file, and the rest of the 150 MB belongs to the OpenGL driver.
In exchange, typing, scrolling and jumping stay instant whatever the file size.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` | New / Open / Save |
| `Ctrl+Alt+S` / `Ctrl+Shift+S` | Save as / Save all |
| `Ctrl+W` / `Ctrl+Shift+W` / `Ctrl+Shift+T` | Close / Close all / Reopen closed tab |
| `Ctrl+Tab`, `Ctrl+PgDn` / `Ctrl+Shift+Tab`, `Ctrl+PgUp` | Next / previous tab |
| `Ctrl+Shift+P` | Command palette |
| `Ctrl+Shift+O` | Function list |
| `Ctrl+Shift+E` | Folder panel |
| `Ctrl+Shift+K` | Code screenshot |
| `Ctrl+Shift+M` / `Ctrl+Shift+H` | Markdown preview / hex editor |
| `Ctrl+Alt+T` / `Ctrl+Alt+H` | Table view (CSV, TSV) / file history |
| `Ctrl+Alt+N` | Quick note, from any program |
| `Ctrl+Alt+L` | Follow a log file live |
| `Ctrl+Alt+K` / `Ctrl+Alt+Q` | To-do list (unchecked boxes) / QR code of the text |
| `Tab` in a Markdown table | Align the table, next cell |
| `Ctrl+Shift+V` | Clipboard history |
| `F9` | Calculate (append the result) |
| `Alt+C` | Column editor |
| `Ctrl+B` | Go to matching bracket |
| `F5` / `F11` / `Shift+F11` | Insert date and time / full screen / writing mode |
| `Ctrl+Space` | Complete word |
| `Ctrl+Alt+C` / `F7` / `Shift+F7` | Compare with previous tab / next / previous difference |
| `Ctrl+P` | Go to tab, recent file or `:line` |
| `Ctrl+G` | Go to line |
| `Ctrl+F` / `Ctrl+H` | Find / Replace |
| `F3` / `Shift+F3` | Next / previous match |
| `Ctrl+Shift+F` | Find in files |
| `Ctrl+F2` / `F2` / `Shift+F2` | Toggle bookmark / next / previous |
| `Ctrl+Alt+F` / `Ctrl+Alt+Shift+F` | Fold / unfold the current block |
| `Alt+0` / `Alt+Shift+0` | Fold all / unfold all |
| `Ctrl+\` / `F8` | Split view on/off / go to the other view |
| `Ctrl+Shift+R` / `Ctrl+R` | Record macro (start/stop) / play macro |
| `Ctrl+D` | Duplicate line or selection |
| `Ctrl+Shift+D` | Add the next occurrence to the selection |
| `Alt+F3` | Select all occurrences |
| `Ctrl+Alt+↑` / `Ctrl+Alt+↓` | Add a cursor above / below |
| `Ctrl+click`, `Alt+drag`, `Alt+Shift+arrows` | Extra cursor, column selection |
| `Ctrl+Shift+↑` / `Ctrl+Shift+↓` | Move line up / down |
| `Ctrl+Shift+L` | Delete line |
| `Ctrl+J` | Join lines |
| `Ctrl+Q` | Toggle comment |
| `Ctrl+U` / `Ctrl+Shift+U` | Lower case / upper case |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Esc` | Back to a single cursor, close panels |

## Install

**Installer**: download [`notefast-setup.exe`](https://github.com/acotinier/notefast-plus-plus/releases/latest/download/notefast-setup.exe) and run it. It installs for your account only, without admin rights, in `%LOCALAPPDATA%\Programs\Notefast++`, with a Start menu shortcut, an optional desktop icon, and optionally "Edit with Notefast++" in the Explorer right-click menu and Notefast++ in "Open with". It is uninstalled from Windows Settings > Apps, like any other program.

**Portable**: [`notefast.exe`](https://github.com/acotinier/notefast-plus-plus/releases/latest/download/notefast.exe) is the same editor as a single file; put it anywhere and run it.

Both links always point to the latest version. The files are not code-signed, so Windows SmartScreen may warn on first launch. Choose "More info", then "Run anyway". Each release lists the SHA-256 of its files, so you can check the download.

Settings, session and unsaved-tab backups are stored in `%APPDATA%\Notefast++`. To keep them next to the exe instead (on a USB stick, say), create an empty file named `portable.txt` beside `notefast.exe`: everything then goes to a `settings` folder in the same place.

**Moving your settings**: Settings > Export Settings writes the theme, font size, shortcuts, language and other options to a JSON file; Import Settings on the other PC applies them without touching its open tabs or window.

**Updates** (from 0.15.0): at startup the editor asks GitHub for the latest release. When there is a newer one, a button appears in the status bar; one click downloads it, checks its SHA-256, replaces the exe and restarts with your tabs. Settings > "Check for updates at startup" turns this off. It works for the installed and the portable editor; the portable exe must be in a folder you can write to (not `Program Files`).

## Build from source

You need [Rust](https://rustup.rs) 1.95 or newer.

```
git clone https://github.com/acotinier/notefast-plus-plus
cd notefast-plus-plus
cargo build --release
```

The binary is written to `target/release/notefast.exe`. Run the tests with `cargo test`. The installer is built with [Inno Setup](https://jrsoftware.org/isinfo.php) 6: `ISCC /DAppVersion=x.y.z installer\notefast.iss` writes `dist\notefast-setup.exe`.

Releases are built by GitHub Actions: pushing a `vX.Y.Z` tag that matches `Cargo.toml` runs the tests, builds the exe and the installer, and creates a draft release with their SHA-256.
`python docs/snapshot.py` regenerates the screenshots above; it uses a temporary settings folder, so your own session is not touched.

## Not there yet

These are planned but not done:

- plugins.

The interface is in English and French. It follows the Windows display language; change it in Settings → Interface Language.

## License

[MIT](LICENSE) © Alexis (acotinier)
