"""Captures d'écran de Notefast++ pour le README, sans toucher aux réglages de l'utilisateur.

Chaque capture lance l'exe avec un %APPDATA% temporaire contenant une session préparée
(onglets, plis, signets, thème, langue), exécute éventuellement des commandes au démarrage,
puis enregistre l'image en PNG dans docs/.

Usage : python docs/snapshot.py [chemin de l'exe]
"""
import json
import os
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "release" / "notefast.exe"


def png(w, h, rgba):
    raw = b"".join(b"\x00" + rgba[y * w * 4:(y + 1) * w * 4] for y in range(h))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def doc(path, caret=0, marks=(), folds=()):
    return {"path": str(ROOT / path), "caret": caret, "marks": list(marks), "folds": [list(f) for f in folds]}


def shot(name, docs, active=0, theme="Ocean", lang="en", cmds="", wrap=False, **extra):
    with tempfile.TemporaryDirectory() as tmp:
        data = Path(tmp) / "Notefast++"
        data.mkdir()
        cfg = {"docs": docs, "active": active, "theme": theme, "ui_lang": lang, "wrap": wrap, "hot_exit": True, **extra}
        (data / "session.json").write_text(json.dumps(cfg), encoding="utf-8")
        raw = Path(tmp) / "shot.rgba"
        env = dict(os.environ, APPDATA=tmp, NOTEFAST_SNAPSHOT=str(raw), NOTEFAST_CMDS=cmds)
        subprocess.run([str(EXE)], env=env, timeout=60)
        head, _, pixels = raw.read_bytes().partition(b"\n")
        w, h = map(int, head.split())
        out = ROOT / "docs" / f"{name}.png"
        out.write_bytes(png(w, h, pixels))
        print(out, w, h)


if __name__ == "__main__":
    which = sys.argv[2:] or ["main", "split", "light", "multicursor", "palette", "symbols", "folder", "codeshot", "markdown", "hex", "table"]
    if "main" in which:
        # Code plié et signets, interface en anglais.
        shot("main", [doc("src/editor.rs", marks=[13, 17])], cmds="FoldAll")
    if "split" in which:
        shot("split", [doc("src/grep.rs"), doc("src/i18n.rs")], cmds="Split")
    if "light" in which:
        shot("light", [doc("src/theme.rs", caret=2600)], theme="GitHub")
    if "multicursor" in which:
        # Toutes les occurrences de « let » sélectionnées (Alt+F3).
        src = (ROOT / "src/editor.rs").read_text(encoding="utf-8")
        at = src.index("        let font = ") + 8
        shot("multicursor", [doc("src/editor.rs", caret=at)], theme="One Dark", cmds="SelectAllOcc")
    if "palette" in which:
        shot("palette", [doc("src/main.rs")], theme="Catppuccin Mocha", cmds="Palette")
    if "symbols" in which:
        src = (ROOT / "src/grep.rs").read_text(encoding="utf-8")
        shot("symbols", [doc("src/grep.rs", caret=src.index("pub fn start"))], theme="Nord", symbols=True)
    if "folder" in which:
        shot("folder", [doc("src/tree.rs")], theme="One Dark", folder=str(ROOT), folder_open=True)
    if "codeshot" in which:
        # Fenêtre de capture, puis l'image exportée elle-même (NOTEFAST_SHOT_PNG).
        src = (ROOT / "src/tree.rs").read_text(encoding="utf-8")
        d = [doc("src/tree.rs", caret=src.index("pub fn list"))]
        shot("codeshot", d, theme="One Dark", cmds="CodeShot")
        os.environ["NOTEFAST_SHOT_PNG"] = str(ROOT / "docs" / "codeshot-example.png")
        os.environ["NOTEFAST_SHOT_NOTE"] = "Folders first, then files, case-insensitive."
        shot("_codeshot", d, theme="One Dark", cmds="CodeShot")
        (ROOT / "docs" / "_codeshot.png").unlink()
        del os.environ["NOTEFAST_SHOT_PNG"]
    if "markdown" in which:
        shot("markdown", [doc("README.md")], theme="One Dark", spell="off")
    if "hex" in which:
        shot("hex", [doc("assets/icon.ico")], theme="One Dark", cmds="HexView")
    if "table" in which:
        shot("table", [doc("docs/sample.csv")], theme="One Dark", cmds="TableView")
