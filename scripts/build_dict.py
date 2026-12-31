#!/usr/bin/env python3
"""Build the bundled offline dictionary (resources/dict.sqlite).

Sources:
  * 教育部《重編國語辭典修訂本》 (CC BY-ND 3.0 TW), via g0v/moedict-data JSON.
  * Unicode Han Database (Unihan), Unicode License v3.

Usage:
  python scripts/build_dict.py [--moe PATH] [--unihan PATH] [--out PATH]

If --moe / --unihan are omitted the archives are downloaded to scripts/.cache.
"""

from __future__ import annotations

import argparse
import json
import lzma
import re
import sqlite3
import sys
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CACHE = ROOT / "scripts" / ".cache"
DEFAULT_OUT = ROOT / "src-tauri" / "resources" / "dict.sqlite"

MOE_URL = "https://raw.githubusercontent.com/g0v/moedict-data/master/dict-revised.json.xz"
UNIHAN_URL = "https://www.unicode.org/Public/UCD/latest/ucd/Unihan.zip"

MOE_LICENSE = "CC BY-ND 3.0 TW"
UNICODE_LICENSE = "Unicode License v3"


def download(url: str, dest: Path) -> Path:
    if dest.exists() and dest.stat().st_size > 0:
        return dest
    dest.parent.mkdir(parents=True, exist_ok=True)
    print(f"downloading {url} -> {dest}")
    req = urllib.request.Request(url, headers={"User-Agent": "zhuyin-dict-builder"})
    with urllib.request.urlopen(req, timeout=180) as r, open(dest, "wb") as f:
        while True:
            chunk = r.read(1 << 20)
            if not chunk:
                break
            f.write(chunk)
    return dest


def clean_moe_entry(entry: dict) -> dict | None:
    """Keep only the fields the app renders, keeping definitions verbatim."""
    heteronyms = []
    for h in entry.get("heteronyms", []) or []:
        defs = []
        for d in h.get("definitions", []) or []:
            item = {"def": d.get("def", "")}
            if d.get("type"):
                item["type"] = d["type"]
            if d.get("example"):
                item["example"] = d["example"]
            if d.get("quote"):
                item["quote"] = d["quote"]
            defs.append(item)
        heteronyms.append(
            {
                "pinyin": h.get("pinyin", ""),
                "bopomofo": h.get("bopomofo", ""),
                "definitions": defs,
            }
        )
    if not heteronyms:
        return None
    return {
        "title": entry["title"],
        "heteronyms": heteronyms,
        "radical": (entry.get("radical") or "").strip() or None,
        "stroke_count": entry.get("stroke_count"),
    }


def load_moe(path: Path) -> tuple[list[tuple], list[tuple], int]:
    chars, words = [], []
    skipped = 0
    with lzma.open(path, "rt", encoding="utf-8") as f:
        data = json.load(f)
    for entry in data:
        title = (entry.get("title") or "").strip()
        # A handful of entries use legacy glyph placeholders such as "{[8ff0]}".
        if not title or "{[" in title or "[[" in title:
            skipped += 1
            continue
        cleaned = clean_moe_entry(entry)
        if cleaned is None:
            skipped += 1
            continue
        readings = json.dumps(cleaned["heteronyms"], ensure_ascii=False, separators=(",", ":"))
        if len(title) == 1:
            chars.append(
                (
                    title,
                    cleaned["heteronyms"][0].get("pinyin", ""),
                    cleaned["heteronyms"][0].get("bopomofo", ""),
                    readings,
                    cleaned["radical"],
                    cleaned["stroke_count"],
                )
            )
        else:
            words.append(
                (
                    title,
                    cleaned["heteronyms"][0].get("pinyin", ""),
                    cleaned["heteronyms"][0].get("bopomofo", ""),
                    readings,
                )
            )
    return chars, words, skipped


PINYIN_RE = re.compile(r"[a-zA-Zāáǎàēéěèīíǐìōóǒòūúǔùǖǘǚǜüńňǹḿ]+")


def parse_unihan(zip_path: Path) -> tuple[list[tuple], list[tuple], str]:
    reading_fields = {
        "kMandarin",
        "kHanyuPinyin",
        "kHanyuPinlu",
        "kXHC1983",
        "kTGHZ2013",
    }
    per_char: dict[str, dict[str, list[str]]] = {}
    definitions: dict[str, str] = {}
    with zipfile.ZipFile(zip_path) as z:
        raw_version = ""
        if "version.txt" in z.namelist():
            raw_version = z.read("version.txt").decode("utf-8", "ignore").strip()
        for line in z.read("Unihan_Readings.txt").decode("utf-8").splitlines():
            if not line or line.startswith("#"):
                continue
            parts = line.split("\t")
            if len(parts) < 3 or not parts[0].startswith("U+"):
                continue
            cp, field, value = parts[0], parts[1], parts[2]
            if field not in reading_fields and field != "kDefinition":
                continue
            ch = chr(int(cp[2:], 16))
            bucket = per_char.setdefault(ch, {})
            if field == "kDefinition":
                definitions[ch] = value
                continue
            vals = []
            if field in ("kXHC1983", "kTGHZ2013", "kHanyuPinyin"):
                for token in value.split():
                    if ":" in token:
                        vals.extend(token.split(":", 1)[1].split(","))
            elif field == "kHanyuPinlu":
                for m in PINYIN_RE.finditer(value):
                    vals.append(m.group(0))
            else:
                vals.extend(value.split())
            bucket.setdefault(field, []).extend(vals)

    unihan_rows = []
    for ch, fields in per_char.items():
        # Prefer standard modern readings first.
        ordered: list[str] = []
        for field in ("kMandarin", "kTGHZ2013", "kXHC1983", "kHanyuPinyin", "kHanyuPinlu"):
            for v in fields.get(field, []):
                v = v.strip()
                if v and re.fullmatch(PINYIN_RE, v) and v not in ordered:
                    ordered.append(v)
        if not ordered:
            continue
        unihan_rows.append(
            (
                ch,
                json.dumps(ordered, ensure_ascii=False, separators=(",", ":")),
                definitions.get(ch, ""),
            )
        )

    variants = set()
    with zipfile.ZipFile(zip_path) as z:
        for line in z.read("Unihan_Variants.txt").decode("utf-8").splitlines():
            if not line or line.startswith("#"):
                continue
            parts = line.split("\t")
            if len(parts) < 3:
                continue
            cp, field, value = parts[0], parts[1], parts[2]
            if field not in ("kTraditionalVariant", "kSimplifiedVariant"):
                continue
            src = chr(int(cp[2:], 16))
            for target in re.findall(r"U\+([0-9A-Fa-f]{4,6})", value):
                dst = chr(int(target, 16))
                if src == dst:
                    continue
                if field == "kTraditionalVariant":
                    variants.add((src, dst))
                else:
                    variants.add((dst, src))

    return unihan_rows, sorted(variants), raw_version


def build(moe_path: Path, unihan_path: Path, out_path: Path) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if out_path.exists():
        out_path.unlink()

    print("reading MOE dictionary ...")
    chars, words, skipped = load_moe(moe_path)
    print(f"  chars={len(chars)} words={len(words)} skipped={skipped}")

    print("reading Unihan ...")
    unihan_rows, variants, unihan_version = parse_unihan(unihan_path)
    print(f"  unihan readings={len(unihan_rows)} variants={len(variants)} version={unihan_version}")

    conn = sqlite3.connect(out_path)
    cur = conn.cursor()
    cur.executescript(
        """
        PRAGMA journal_mode=OFF;
        PRAGMA synchronous=OFF;
        PRAGMA page_size=8192;
        CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE chars(
            char TEXT PRIMARY KEY,
            pinyin TEXT NOT NULL,
            bopomofo TEXT NOT NULL,
            readings TEXT NOT NULL,
            radical TEXT,
            stroke_count INTEGER
        );
        CREATE TABLE words(
            term TEXT PRIMARY KEY,
            pinyin TEXT NOT NULL,
            bopomofo TEXT NOT NULL,
            readings TEXT NOT NULL
        );
        CREATE TABLE unihan(
            char TEXT PRIMARY KEY,
            pinyin TEXT NOT NULL,
            definition TEXT NOT NULL
        );
        CREATE TABLE variants(
            simplified TEXT NOT NULL,
            traditional TEXT NOT NULL,
            PRIMARY KEY(simplified, traditional)
        ) WITHOUT ROWID;
        """
    )
    cur.executemany(
        "INSERT INTO chars(char,pinyin,bopomofo,readings,radical,stroke_count) VALUES (?,?,?,?,?,?)",
        chars,
    )
    cur.executemany(
        "INSERT INTO words(term,pinyin,bopomofo,readings) VALUES (?,?,?,?)", words
    )
    cur.executemany(
        "INSERT INTO unihan(char,pinyin,definition) VALUES (?,?,?)", unihan_rows
    )
    cur.executemany(
        "INSERT INTO variants(simplified,traditional) VALUES (?,?)", variants
    )
    meta = {
        "schema_version": "1",
        "moe_source": "教育部《重編國語辭典修訂本》",
        "moe_url": "https://language.moe.gov.tw/001/Upload/Files/site_content/M0001/respub/index.html",
        "moe_license": MOE_LICENSE,
        "unihan_version": unihan_version,
        "unihan_license": UNICODE_LICENSE,
        "built_by": "scripts/build_dict.py",
    }
    cur.executemany("INSERT INTO meta(key,value) VALUES (?,?)", meta.items())
    conn.commit()
    cur.execute("ANALYZE")
    conn.commit()
    cur.execute("VACUUM")
    conn.commit()
    conn.close()
    size_mb = out_path.stat().st_size / (1024 * 1024)
    print(f"wrote {out_path} ({size_mb:.1f} MB)")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--moe", type=Path, default=None)
    ap.add_argument("--unihan", type=Path, default=None)
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = ap.parse_args()

    moe = args.moe or download(MOE_URL, CACHE / "dict-revised.json.xz")
    unihan = args.unihan or download(UNIHAN_URL, CACHE / "Unihan.zip")
    build(moe, unihan, args.out)


if __name__ == "__main__":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
    except Exception:
        pass
    main()
