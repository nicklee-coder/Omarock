#!/usr/bin/env python3
"""Rebuild OmaRock's curated station seed list.

Fetches real stations from Radio Browser, checks that each stream answers right
now, and writes assets/curated.json. The list is deliberately hand-picked for
musical fit, audio quality and country variety; Radio Browser supplies fresh
metadata and stream URLs for those station UUIDs.

Usage:
    python3 scripts/build_curated.py            # probe and write assets/curated.json
    python3 scripts/build_curated.py --check    # probe only, do not write
    python3 scripts/build_curated.py --timeout 6
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

API_BASE = os.environ.get("OMAROCK_RADIO_BROWSER_URL", "https://all.api.radio-browser.info").rstrip("/")
UA = "OmaRock/0.1 (terminal radio player)"
DEFAULT_OUTPUT = Path(__file__).resolve().parent.parent / "assets" / "curated.json"
MIN_STATIONS = 30

# (group label used for reporting, Radio Browser stationuuid, fallback name)
SELECTION: list[tuple[str, str, str]] = [
    # ── Rock: classic, hard and modern rock ──────────────────────────────
    ("rock", "7a446ab6-dcee-4475-8164-adcdaad4002a", "Planet Rock"),
    ("rock", "83bb028f-9cd6-489d-a9e0-6dc0821a071b", "Radio X Classic Rock"),
    ("rock", "1380f2d6-2312-49c0-a618-f44ff83c3f75", "Radio ROKS Classic Rock"),
    ("rock", "33e0d018-39ac-4776-a288-20ec4fdc0a15", "RMF Classic Rock"),
    ("rock", "9b7f745a-5025-430e-bc79-7226dcaeb35b", "Radio Caroline 259 Gold"),
    ("rock", "e5b81ad3-bb7d-41a5-a3d3-0f715434778e", "Megarock Radio 320k"),
    ("rock", "962af33f-0601-11e8-ae97-52543be04c81", "181.FM - The Rock! (HardRock)"),
    ("rock", "06a73bd2-d95d-4292-b54c-129b12cbda6c", "Radio Freccia"),
    ("rock", "f4523f18-1b12-430e-837a-7447a2f6f472", "Hard Rock Radio FM"),
    ("rock", "b7e57990-b3ad-44a9-9458-2f8f58dcbde2", "Rock FM 96.9"),
    # ── Metal: heavy, power, thrash, metalcore, nu metal ─────────────────
    ("metal", "4b473070-a3c2-41bd-8d98-c2db5f5954bc", "Rock Antenne Heavy Metal"),
    ("metal", "35ecc442-1ba3-48ff-a874-cacc4e5867c1", "RADIO BOB - Power Metal"),
    ("metal", "960de41d-0601-11e8-ae97-52543be04c81", "SomaFM Metal Detector"),
    ("metal", "961185f5-0601-11e8-ae97-52543be04c81", "ChroniX Radio Metalcore"),
    ("metal", "4340f942-c877-4b60-9d2e-e628db62f761", "Metal Zone Radio"),
    ("metal", "a2287e74-7d5d-4279-8acb-1e2c5e09e14f", "Metalourgio Radio"),
    ("metal", "9637d635-0601-11e8-ae97-52543be04c81", "181.FM - 80's HairBand"),
    ("metal", "49b29761-b4c7-4033-864b-0e84ed5fc074", "4U Power Metal"),
    ("metal", "6010ee2f-c88e-4ee6-a2a1-1c1526cc48ca", "Studio Brussel Zware Gitaren"),
    ("metal", "a236979e-d4e5-4b42-9321-99c617b9e65c", "Prog Palace Radio's The Armory"),
    # ── Alternative: indie, grunge, punk, college and alternative rock ───
    ("alternative", "42c0308b-908d-4243-92e5-05d658ecb781", "KEXP"),
    ("alternative", "d03dcd77-f8e6-11e9-bbf2-52543be04c81", "Radio Paradise Rock Mix 192k MP3"),
    ("alternative", "77c8c400-f516-4960-99bb-037ca80452c5", "VRT Studio Brussel"),
    ("alternative", "261bb8f7-70a7-4621-9ff2-fffc327f328a", "Radio Nova France"),
    ("alternative", "6623c04a-8c8d-4ef7-aa6a-d14361fbb0be", "Virgin Radio Italy"),
    ("alternative", "b87ddc6a-b153-4275-94dc-18cb612138d6", "Radio X 90s"),
    ("alternative", "96394224-0601-11e8-ae97-52543be04c81", "SomaFM Indie Pop Rocks! (128k AAC)"),
    ("alternative", "2887dc93-4c30-4981-8f60-a87d25a4386f", "Static - 90s & 2000s Alt Rock"),
    ("alternative", "18972386-6d5e-47d0-8524-665f0b5cf90c", "WFMU 91.1 FM"),
    ("alternative", "960d5540-0601-11e8-9c43be04c81", "ROCK ANTENNE Alternative"),
    ("alternative", "147cfb7b-2442-4c23-887f-8092d24791a8", "Kerrang! Radio"),
    # ── Progressive: prog rock, prog metal, krautrock, space rock ────────
    ("progressive", "5f729860-a726-4468-bf41-67986e60bdef", "Radio BOB Progressive Rock"),
    ("progressive", "6d552981-9b63-42b8-8c05-48fa3f028c2d", "Morow Progressive Rock Radio"),
    ("progressive", "7549628d-d184-4eeb-8d1f-176f7fbc7226", "Prog Frog"),
    ("progressive", "aa43f4c0-8081-4abd-b530-959fc8a6232e", "Prog Palace Radio's The Courtyard"),
    ("progressive", "a386f2af-2025-4405-b8f0-fe5350ef5498", "Progressive Rock AZUSA"),
    ("progressive", "6175fc5c-9a42-4c33-84b5-0b44d322a5e1", "Progressive Rock and Metal (PRM)"),
    ("progressive", "50557b9e-2591-4658-80af-edfa3f405ed9", "House of Prog"),
    ("progressive", "c74ba26b-740b-4572-abf4-c817d8adfb5b", "Delicious Agony"),
    ("progressive", "955912bd-4d2b-4394-9975-530d1ce92a9d", "Krautrock-World"),
]

# Streams that we prefer over the directory's long tracking URL.
URL_OVERRIDES = {
    "42c0308b-908d-4243-92e5-05d658ecb781": "https://kexp.streamguys1.com/kexp160.aac",
}

# Any tag containing one of these stems belongs to one of OmaRock's four
# default genre groups (Rust classifies the full alias list in genres.rs).
GENRE_STEMS = (
    "rock", "metal", "alternative", "indie", "grunge", "punk", "prog",
    "kraut", "psychedelic", "space", "shoegaze", "post", "new wave", "emo",
    "britpop", "goth", "darkwave", "art rock", "math rock",
)


def normalize(value: str) -> str:
    return re.sub(r"[^a-z0-9+ ]+", " ", value.lower()).strip()


def clean_text(value: object, limit: int) -> str:
    if not isinstance(value, str):
        return ""
    text = "".join(ch for ch in value if ch >= " " or ch == "\t").strip()
    return re.sub(r"\s+", " ", text)[:limit]


def api_get(path: str, timeout: float) -> object:
    req = urllib.request.Request(f"{API_BASE}{path}", headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=timeout) as response:
        return json.load(response)


def station_by_uuid(uuid: str, timeout: float) -> dict | None:
    try:
        data = api_get(f"/json/stations/byuuid/{urllib.parse.quote(uuid)}", timeout)
    except (urllib.error.URLError, TimeoutError, OSError, ValueError):
        return None
    if isinstance(data, list) and data:
        return data[0]
    return None


def search_by_name(name: str, timeout: float) -> list[dict]:
    query = urllib.parse.urlencode({
        "name": name,
        "limit": 10,
        "hidebroken": "true",
        "order": "clickcount",
        "reverse": "true",
    })
    try:
        data = api_get(f"/json/stations/search?{query}", timeout)
    except (urllib.error.URLError, TimeoutError, OSError, ValueError):
        return []
    return data if isinstance(data, list) else []


def stream_url(station: dict) -> str:
    url = (station.get("url_resolved") or station.get("url") or "").strip()
    return url if url.startswith(("http://", "https://")) else ""


def probe_url(url: str, timeout: float) -> tuple[bool, str]:
    """Return (reachable, detail) using the same rules as the Rust probe."""
    if not url.startswith(("http://", "https://")):
        return False, "not an HTTP URL"
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Icy-MetaData": "1"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as response:
            status = getattr(response, "status", 200)
            if not 200 <= status < 300:
                return False, f"HTTP {status}"
            content_type = (response.headers.get("Content-Type") or "").lower()
            if "html" in content_type or "xml" in content_type:
                return False, f"non-stream content type {content_type}"
            if content_type.startswith(("audio/", "video/")) or "mpegurl" in content_type:
                return True, content_type or "audio stream"
            try:
                chunk = response.read(512)
            except Exception as exc:  # noqa: BLE001 - timeout while peeking is still a live stream
                return True, f"headers ok ({type(exc).__name__} while reading)"
            head = chunk[:512].lower()
            if b"<html" in head or b"<!doctype" in head or b"<?xml" in head:
                return False, "returned HTML/XML instead of audio"
            if not chunk:
                return False, "empty response"
            return True, content_type or "binary stream"
    except Exception as exc:  # noqa: BLE001 - any network failure means skip this station
        return False, type(exc).__name__


def resolve_station(group: str, uuid: str, fallback_name: str, timeout: float) -> dict:
    """Load fresh metadata for a pinned station and pick a reachable stream URL."""
    candidate = station_by_uuid(uuid, timeout)
    if candidate is None:
        matches = [s for s in search_by_name(fallback_name, timeout) if s.get("stationuuid") == uuid]
        candidate = matches[0] if matches else None

    if candidate is not None:
        override = URL_OVERRIDES.get(uuid)
        if override:
            ok, detail = probe_url(override, timeout)
            if ok:
                candidate["_probe_url"] = override
                candidate["_probe_detail"] = detail
                return candidate
            print(f"  override URL failed for {fallback_name}: {detail}; trying directory URL", file=sys.stderr)
        url = stream_url(candidate)
        ok, detail = probe_url(url, timeout)
        if ok:
            candidate["_probe_url"] = url
            candidate["_probe_detail"] = detail
            return candidate
        print(f"  pinned URL failed for {fallback_name}: {detail}; trying name search", file=sys.stderr)

    # The station record or stream may have moved. Look for another stream with
    # the same name and take the first one that answers.
    for alternative in search_by_name(fallback_name, timeout):
        if alternative.get("stationuuid") == uuid:
            continue
        url = stream_url(alternative)
        if not url:
            continue
        ok, detail = probe_url(url, timeout)
        if ok:
            alternative["_probe_url"] = url
            alternative["_probe_detail"] = detail
            alternative["_fallback_for"] = fallback_name
            return alternative

    raise RuntimeError(f"{group}: could not find a reachable stream for {fallback_name} ({uuid})")


def has_known_genre(tags: str) -> bool:
    labels = [normalize(part) for part in tags.split(",")]
    labels = [label for label in labels if label]
    return any(stem in label for label in labels for stem in GENRE_STEMS)


def to_station(record: dict) -> dict:
    station = {
        "id": clean_text(record.get("stationuuid"), 120),
        "name": clean_text(record.get("name"), 160),
        "url": record["_probe_url"].strip(),
        "homepage": clean_text(record.get("homepage"), 400) or None,
        "favicon": clean_text(record.get("favicon"), 400) or None,
        "tags": clean_text(record.get("tags"), 600),
        "country": clean_text(record.get("country"), 80) or None,
        "countrycode": clean_text(record.get("countrycode"), 2).upper() or None,
        "language": clean_text(record.get("language"), 120) or None,
        "codec": clean_text(record.get("codec"), 32) or None,
        "bitrate": int(record.get("bitrate") or 0) or None,
        "votes": int(record.get("votes") or 0),
        "clickcount": int(record.get("clickcount") or 0),
        "curated": True,
    }
    return {key: value for key, value in station.items() if value is not None}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--timeout", type=float, default=6.0, help="probe timeout in seconds")
    parser.add_argument("--check", action="store_true", help="probe only; do not write curated.json")
    args = parser.parse_args()

    started = time.time()
    print(f"Resolving {len(SELECTION)} curated stations from {API_BASE} ...", file=sys.stderr)
    results: list[dict] = []
    failures: list[str] = []

    with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
        futures = {
            pool.submit(resolve_station, group, uuid, name, args.timeout): (group, uuid, name)
            for group, uuid, name in SELECTION
        }
        for future in concurrent.futures.as_completed(futures):
            group, uuid, name = futures[future]
            try:
                record = future.result()
            except Exception as exc:  # noqa: BLE001
                failures.append(str(exc))
                continue
            station = to_station(record)
            station["_group"] = group
            if not station["name"] or not has_known_genre(station.get("tags", "")):
                failures.append(f"{name}: no usable canonical genre in tags '{station.get('tags', '')}'")
                continue
            results.append(station)

    # Keep the authored order and drop any duplicate id or stream URL.
    order = {uuid: index for index, (_, uuid, _) in enumerate(SELECTION)}
    results.sort(key=lambda s: order.get(s["id"], len(order)))
    seen_ids: set[str] = set()
    seen_urls: set[str] = set()
    stations: list[dict] = []
    for station in results:
        if station["id"] in seen_ids or station["url"] in seen_urls:
            failures.append(f"{station['name']}: duplicate station or stream URL")
            continue
        seen_ids.add(station["id"])
        seen_urls.add(station["url"])
        stations.append(station)

    for station in stations:
        group = station.pop("_group")
        print(
            f"  [{group:11}] {station['name'][:38]:38} {station.get('countrycode', '--'):>2} "
            f"{station.get('codec') or '?':>4} {str(station.get('bitrate') or '?'):>4}k  {station['url']}"
        )
    for failure in failures:
        print(f"FAILED: {failure}", file=sys.stderr)

    if failures:
        print(f"\n{len(failures)} curated entries could not be verified.", file=sys.stderr)
    if len(stations) < MIN_STATIONS:
        print(
            f"Only {len(stations)} reachable stations (need at least {MIN_STATIONS}); "
            "not writing curated.json.",
            file=sys.stderr,
        )
        return 1

    # Stable, readable output with the metadata OmaRock's parser expects.
    for station in stations:
        station.pop("_group", None)
    payload = json.dumps(stations, indent=2, ensure_ascii=False) + "\n"

    if args.check:
        print(f"\nVerified {len(stations)} reachable stations in {time.time() - started:.1f}s (no file written).")
        return 0

    args.output.parent.mkdir(parents=True, exist_ok=True)
    tmp = args.output.with_suffix(".json.tmp")
    tmp.write_text(payload, encoding="utf-8")
    tmp.replace(args.output)
    print(
        f"\nWrote {len(stations)} reachable stations to {args.output} "
        f"in {time.time() - started:.1f}s."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
