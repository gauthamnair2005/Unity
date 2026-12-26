#!/usr/bin/env python3
"""Pure-Python (zero-GI) JSON backend for Unity 7 Legacy Scopes & Lenses.
Uses 100% free, account-free APIs + local media browsing:
  - knowledge: Wikipedia Search + REST Summary + Wikidata + DuckDuckGo + Calculator
  - weather:   Open-Meteo Geocoding + Forecast + GeoJS IP fallback
  - amazon:    Polite public Amazon search + DDG + Amazon suggestions
  - books:     Open Library + iTunes eBooks/Audiobooks Store (with buy/Amazon links)
  - music:     iTunes Music Store (album art, track/album prices, buy links) + ~/Music
  - video:     iTunes Movies/TV Store (posters, rent/buy prices) + TVMaze + ~/Videos
  - photos:    Wikimedia Commons real photography + ~/Pictures
  - news:      Google News RSS + Hacker News Algolia API
  - recipes:   TheMealDB (dish photos, full ingredients & steps in Dash Preview)
"""

import concurrent.futures
import html
import json
import math
import os
import re
import sys
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

from bs4 import BeautifulSoup

CACHE_DIR = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "unity-legacy-scopes"
CACHE_DIR.mkdir(parents=True, exist_ok=True)

HEADERS_JSON = {
    "User-Agent": "Unity7LegacyDashScope/1.0 (Ubuntu 26.10; https://github.com/gauthamnair2005/myunity)",
    "Accept": "application/json",
}

HEADERS_HTML = {
    "User-Agent": (
        "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:132.0) "
        "Gecko/20100101 Firefox/132.0"
    ),
    "Accept": "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    "Accept-Language": "en-US,en;q=0.9",
}

WMO_MAP = {
    0: ("Clear sky", "weather-clear", "weather-clear-night"),
    1: ("Mainly clear", "weather-few-clouds", "weather-few-clouds-night"),
    2: ("Partly cloudy", "weather-few-clouds", "weather-few-clouds-night"),
    3: ("Overcast", "weather-overcast", "weather-overcast"),
    45: ("Foggy", "weather-fog", "weather-fog"),
    48: ("Rime fog", "weather-fog", "weather-fog"),
    51: ("Light drizzle", "weather-showers-scattered", "weather-showers-scattered"),
    53: ("Moderate drizzle", "weather-showers-scattered", "weather-showers-scattered"),
    55: ("Dense drizzle", "weather-showers", "weather-showers"),
    61: ("Slight rain", "weather-showers-scattered", "weather-showers-scattered"),
    63: ("Moderate rain", "weather-showers", "weather-showers"),
    65: ("Heavy rain", "weather-showers", "weather-showers"),
    71: ("Slight snow", "weather-snow", "weather-snow"),
    73: ("Moderate snow", "weather-snow", "weather-snow"),
    75: ("Heavy snow", "weather-snow", "weather-snow"),
    80: ("Rain showers", "weather-showers", "weather-showers"),
    81: ("Moderate showers", "weather-showers", "weather-showers"),
    82: ("Violent showers", "weather-storm", "weather-storm"),
    95: ("Thunderstorm", "weather-storm", "weather-storm"),
    96: ("Thunderstorm with hail", "weather-storm", "weather-storm"),
    99: ("Severe thunderstorm", "weather-storm", "weather-storm"),
}


def _fit_dash_description(text, max_chars=1500):
    """Format rich text cleanly for the Unity 7 Dash Preview ScrollView."""
    if not text:
        return ""
    t = html.unescape(str(text))
    t = re.sub(r"<br\s*/?>", "\n", t, flags=re.IGNORECASE)
    t = re.sub(r"</p\s*>", "\n\n", t, flags=re.IGNORECASE)
    t = re.sub(r"<[^>]+>", "", t)
    # Strip Wikipedia citation brackets like [1], [23], [citation needed], [edit]
    t = re.sub(r"\[\s*(?:\d+|citation needed|edit|note \d+|clarification needed)\s*\]", "", t, flags=re.IGNORECASE)
    t = t.replace("\r\n", "\n").replace("\r", "\n")
    lines = [re.sub(r"[ \t]{2,}", " ", ln).strip() for ln in t.split("\n")]
    t = "\n".join(lines)
    t = re.sub(r"\n{3,}", "\n\n", t).strip()
    if len(t) <= max_chars:
        return t
    cut = t[:max_chars]
    # Prefer cutting cleanly at a paragraph or sentence boundary
    p_idx = cut.rfind("\n\n")
    if p_idx >= int(max_chars * 0.62):
        return cut[:p_idx].rstrip() + "\n…"
    s_idx = max(cut.rfind(". "), cut.rfind(".\n"), cut.rfind("! "), cut.rfind("? "))
    if s_idx >= int(max_chars * 0.65):
        return cut[:s_idx + 1].rstrip()
    w_idx = cut.rfind(" ")
    if w_idx > 0:
        return cut[:w_idx].rstrip(" ,;:-") + "…"
    return cut.rstrip() + "…"


def _cache_key(prefix, text):
    safe = re.sub(r"[^a-zA-Z0-9._-]+", "_", text)[:100]
    return CACHE_DIR / f"{prefix}_{abs(hash(text))}_{safe}.json"


def _read_cache(path, ttl):
    # Ephemeral-only policy: do not persist web/wiki/recipe/video data to disk
    return None


def _write_cache(path, data):
    # Ephemeral-only policy: kept strictly in daemon RAM while Dash is open and wiped on close
    pass


def _http_json(url, timeout=4.0):
    req = urllib.request.Request(url, headers=HEADERS_JSON)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8", errors="replace"))


def _http_text(url, timeout=4.5):
    req = urllib.request.Request(url, headers=HEADERS_HTML)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read().decode("utf-8", errors="replace")


def _strip_prefix(raw, prefixes):
    pat = r"^(?:" + "|".join(prefixes) + r")\s*:\s*(.*)$"
    m = re.match(pat, raw, re.IGNORECASE)
    if m:
        return m.group(1).strip(), True
    return raw.strip(), False


def _is_math(q):
    return bool(q and re.fullmatch(r"[\d\s+\-*/().,^%]+", q))


def _scan_local_media(folder_name, exts, query="", limit=8, cat=0, icon="folder"):
    base = Path.home() / folder_name
    if not base.is_dir():
        return []
    q = (query or "").strip().lower()
    items = []
    try:
        for root, _, files in os.walk(base):
            for fn in sorted(files):
                if not any(fn.lower().endswith(ext) for ext in exts):
                    continue
                if q and q not in fn.lower():
                    continue
                fp = Path(root) / fn
                uri = fp.as_uri()
                is_img = any(fn.lower().endswith(e) for e in (".jpg", ".jpeg", ".png", ".webp", ".gif"))
                items.append(
                    {
                        "uri": uri,
                        "title": fp.stem,
                        "subtitle": str(fp.parent.name),
                        "summary": f"Local file: {fp}",
                        "icon": str(fp) if is_img else icon,
                        "image": str(fp) if is_img else "",
                        "category": cat,
                        "info": [["Folder", str(fp.parent)], ["File", fn]],
                        "action_label": "Open File",
                    }
                )
                if len(items) >= limit:
                    return items
    except Exception:
        pass
    return items


# ---------------- 1. KNOWLEDGE CARDS ----------------

def _try_calc(q):
    if not _is_math(q) or not re.search(r"[+\-*/^%]", q):
        return None
    try:
        val = eval(q.replace("^", "**"), {"__builtins__": {}}, {"sqrt": math.sqrt, "pi": math.pi, "e": math.e})
        if isinstance(val, (int, float)):
            val = int(val) if isinstance(val, float) and val.is_integer() else round(val, 6)
            return {
                "uri": f"https://duckduckgo.com/?q={urllib.parse.quote(q)}",
                "title": f"{q} = {val}",
                "subtitle": "Instant Calculation",
                "summary": f"Result of {q} is {val}",
                "icon": "accessories-calculator",
                "image": "",
                "category": 1,
                "info": [["Expression", q], ["Result", str(val)]],
                "action_label": "Search Web",
            }
    except Exception:
        return None
    return None


def _fetch_wikidata_facts(qid):
    if not qid:
        return []
    url = "https://www.wikidata.org/w/api.php?" + urllib.parse.urlencode(
        {"action": "wbgetentities", "ids": qid, "props": "claims", "format": "json"}
    )
    facts = []
    try:
        claims = _http_json(url, timeout=2.5).get("entities", {}).get(qid, {}).get("claims", {})
        for pid, label in [("P569", "Born"), ("P570", "Died"), ("P571", "Founded"), ("P856", "Website"), ("P1082", "Population")]:
            if pid not in claims:
                continue
            val = claims[pid][0].get("mainsnak", {}).get("datavalue", {}).get("value")
            if isinstance(val, dict):
                if "time" in val:
                    facts.append([label, val["time"].lstrip("+").split("T")[0]])
                elif "amount" in val:
                    try:
                        facts.append([label, f"{int(float(val['amount'].lstrip('+'))):,}"])
                    except Exception:
                        pass
            elif isinstance(val, str):
                facts.append([label, val])
    except Exception:
        pass
    return facts


def _fetch_wikipedia(query, limit=6):
    # Lightweight single-request search: titles + 1-line subtitle + 180px thumbnail only.
    # Full Wikipedia article text & Wikidata facts are loaded ONLY when clicked (Preview).
    search_url = "https://en.wikipedia.org/w/api.php?" + urllib.parse.urlencode({
        "action": "query",
        "generator": "search",
        "gsrsearch": query,
        "gsrlimit": str(limit),
        "prop": "pageimages|description",
        "piprop": "thumbnail",
        "pithumbsize": "180",
        "format": "json",
        "utf8": "1",
    })
    try:
        pages = (_http_json(search_url, timeout=3.5).get("query") or {}).get("pages") or {}
    except Exception:
        return []
    ordered = sorted(pages.values(), key=lambda p: p.get("index", 999))
    out = []
    for p in ordered[:limit]:
        title = (p.get("title") or "").strip()
        if not title:
            continue
        enc = urllib.parse.quote(title.replace(" ", "_"), safe="")
        page_url = f"https://en.wikipedia.org/wiki/{enc}"
        thumb = (p.get("thumbnail") or {}).get("source") or "/usr/share/icons/unity-icon-theme/places/svg/service-wikipedia.svg"
        desc = (p.get("description") or "Wikipedia").strip()
        out.append({
            "uri": page_url,
            "title": title,
            "subtitle": desc,
            "summary": "",
            "icon": thumb,
            "image": thumb if thumb.startswith("http") else "",
            "category": 0,
            "info": [["Source", "Wikipedia"]],
            "action_label": "Open Wikipedia",
        })
    return out


def _fetch_ddg(query):
    url = "https://api.duckduckgo.com/?" + urllib.parse.urlencode(
        {"q": query, "format": "json", "no_html": "1", "skip_disambig": "1"}
    )
    try:
        data = _http_json(url, timeout=3.0)
    except Exception:
        return []
    abstract = (data.get("AbstractText") or "").strip()
    heading = (data.get("Heading") or "").strip()
    abstract_url = (data.get("AbstractURL") or "").strip()
    if heading and abstract and abstract_url:
        img = data.get("Image") or ""
        if img.startswith("/"):
            img = "https://duckduckgo.com" + img
        src = data.get("AbstractSource") or "DuckDuckGo"
        return [
            {
                "uri": abstract_url,
                "title": heading,
                "subtitle": f"{src} Knowledge Card",
                "summary": abstract[:900],
                "icon": img or "dialog-information",
                "image": img,
                "category": 1,
                "info": [["Source", src]],
                "action_label": "Open Article",
            }
        ]
    return []


def run_knowledge(query, mode="local"):
    q, _ = _strip_prefix(query or "", ["wiki", "wikipedia", "info", "reference", "knowledge", "who", "what", "calc"])
    if not q:
        return [
            {
                "uri": "https://en.wikipedia.org/wiki/Main_Page",
                "title": "Wikipedia & Knowledge Cards",
                "subtitle": "Search any person, place, concept, or math (e.g. wiki:ubuntu, 2+2*10)",
                "summary": "Instant free Wikipedia summaries, Wikidata facts, DuckDuckGo instant answers, and live Calculator directly in the Unity Dash.",
                "icon": "/usr/share/icons/unity-icon-theme/places/svg/service-wikipedia.svg",
                "image": "",
                "category": 0,
                "info": [["Specifiers", "wiki:, info:, calc:"], ["Sources", "Wikipedia, Wikidata, DuckDuckGo"]],
                "action_label": "Open Wikipedia",
            }
        ]
    if len(q) < 2:
        return []
    calc = _try_calc(q)
    if calc:
        return [calc]
    ck = _cache_key("know", q.lower())
    cached = _read_cache(ck, 300)
    if cached is not None:
        return cached
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        f_wiki = pool.submit(_fetch_wikipedia, q, 6)
        f_ddg = pool.submit(_fetch_ddg, q)
        wiki, ddg = f_wiki.result(), f_ddg.result()
    seen, res = set(), []
    for item in wiki + ddg:
        k = item["title"].lower()
        if k not in seen:
            seen.add(k)
            res.append(item)
    _write_cache(ck, res)
    return res


# ---------------- 2. WEATHER (OPEN-METEO) ----------------

def _detect_local_city():
    ck = _cache_key("localcity", "auto")
    cached = _read_cache(ck, 3600)
    if cached:
        return cached
    try:
        geo = _http_json("https://get.geojs.io/v1/ip/geo.json", timeout=3.0)
        if geo.get("city") and geo.get("latitude") and geo.get("longitude"):
            loc = [{
                "name": geo["city"],
                "admin1": geo.get("region", ""),
                "country": geo.get("country", ""),
                "latitude": float(geo["latitude"]),
                "longitude": float(geo["longitude"]),
            }]
            _write_cache(ck, loc)
            return loc
    except Exception:
        pass
    return [{"name": "London", "admin1": "England", "country": "United Kingdom", "latitude": 51.5074, "longitude": -0.1278}]


def _geocode_city(city):
    url = "https://geocoding-api.open-meteo.com/v1/search?" + urllib.parse.urlencode(
        {"name": city, "count": "4", "language": "en", "format": "json"}
    )
    try:
        return _http_json(url, timeout=4.0).get("results") or []
    except Exception:
        return []


def _forecast_for(loc):
    # Lightweight search card (current conditions only); full 5-day forecast loads on click!
    url = "https://api.open-meteo.com/v1/forecast?" + urllib.parse.urlencode(
        {
            "latitude": f"{loc['latitude']:.4f}",
            "longitude": f"{loc['longitude']:.4f}",
            "current": "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m",
            "timezone": "auto",
        }
    )
    data = _http_json(url, timeout=3.5)
    cur = data.get("current", {})
    code = int(cur.get("weather_code", 0))
    is_day = int(cur.get("is_day", 1))
    cond, day_icon, night_icon = WMO_MAP.get(code, ("Weather", "weather-few-clouds", "weather-few-clouds-night"))
    icon = day_icon if is_day else night_icon
    temp, feels, hum, wind = cur.get("temperature_2m"), cur.get("apparent_temperature"), cur.get("relative_humidity_2m"), cur.get("wind_speed_10m")

    parts = [loc.get("name", "")]
    if loc.get("admin1") and loc["admin1"] != loc.get("name"):
        parts.append(loc["admin1"])
    if loc.get("country"):
        parts.append(loc["country"])
    place = ", ".join(p for p in parts if p)

    return {
        "uri": f"https://wttr.in/{loc['latitude']:.3f},{loc['longitude']:.3f}",
        "title": f"{loc.get('name', place)}: {temp}°C ({cond})",
        "subtitle": place,
        "summary": "",
        "icon": icon,
        "image": "",
        "category": 0,
        "info": [
            ["Condition", cond],
            ["Temperature", f"{temp}°C (Feels {feels}°C)"],
            ["Humidity", f"{hum}%"],
            ["Wind", f"{wind} km/h"],
        ],
        "action_label": "Open Forecast",
    }


def run_weather(query, mode="local"):
    raw = (query or "").strip()
    city, explicit = _strip_prefix(raw, ["weather", "forecast", "temp", "temperature"])
    if not explicit:
        m1 = re.match(r"^(?:weather|forecast)(?:\s+in|\s+for)?\s+(.*)$", raw, re.IGNORECASE)
        m2 = re.match(r"^(.+?)\s+(?:weather|forecast)$", raw, re.IGNORECASE)
        if m1:
            city, explicit = m1.group(1).strip(), True
        elif m2:
            city, explicit = m2.group(1).strip(), True
        elif raw.lower() in ("weather", "forecast"):
            city, explicit = "", True
    if _is_math(city):
        return []
    ck = _cache_key("weather_v2", f"{explicit}_{city.lower()}")
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached
    if not city:
        locs = _detect_local_city()
    else:
        locs = _geocode_city(city)
        if not explicit:
            locs = [l for l in locs if (l.get("population") or 0) >= 25000]
            locs.sort(key=lambda l: l.get("population") or 0, reverse=True)
    results = []
    if locs:
        def _safe_fc(loc):
            try:
                return _forecast_for(loc)
            except Exception:
                return None
        with concurrent.futures.ThreadPoolExecutor(max_workers=min(4, len(locs))) as pool:
            for fc in pool.map(_safe_fc, locs[:4]):
                if fc:
                    results.append(fc)
    if results:
        _write_cache(ck, results)
    return results


# ---------------- 3. AMAZON SHOPPING ----------------

def _scrape_amazon(query, limit=8):
    search_url = "https://www.amazon.com/s?" + urllib.parse.urlencode({"k": query})
    items = []
    try:
        body = _http_text(search_url, timeout=3.0)
    except Exception:
        return items, search_url
    low = body.lower()
    if "validatecaptcha" in low or "enter the characters you see below" in low:
        return items, search_url
    soup = BeautifulSoup(body, "html.parser")
    for card in soup.select('div[data-component-type="s-search-result"]'):
        asin = (card.get("data-asin") or "").strip()
        if not asin:
            continue
        title_el = card.select_one("h2 span") or card.select_one("h2 a span")
        title = title_el.get_text(" ", strip=True) if title_el else ""
        if not title:
            continue
        link_el = card.select_one("h2 a[href]") or card.select_one('a[href*="/dp/"]')
        href = link_el.get("href", "") if link_el else f"/dp/{asin}"
        product_url = ("https://www.amazon.com" + href.split("?")[0]) if href.startswith("/") else (href if href.startswith("http") else f"https://www.amazon.com/dp/{asin}")
        price_el = card.select_one("span.a-price span.a-offscreen")
        price = price_el.get_text(strip=True) if price_el else "See Amazon"
        rating_el = card.select_one("span.a-icon-alt")
        rating = rating_el.get_text(strip=True) if rating_el else "Amazon"
        img_el = card.select_one("img.s-image")
        img = img_el.get("src", "") if img_el else ""
        items.append({
            "uri": product_url,
            "title": title,
            "subtitle": f"{price} • {rating}",
            "summary": f"{title}\n\nPrice: {price}\nRating: {rating}\nASIN: {asin}",
            "icon": img or "/opt/unity-legacy/share/unity/icons/bag.svg",
            "image": img,
            "category": 0,
            "info": [["Price", price], ["Rating", rating], ["Store", "Amazon"]],
            "action_label": "View on Amazon",
        })
        if len(items) >= limit:
            break
    return items, search_url


def _fallback_ddg_amazon(query, limit=6):
    items = []
    url = "https://html.duckduckgo.com/html/?" + urllib.parse.urlencode({"q": f"site:www.amazon.com {query}"})
    try:
        body = _http_text(url, timeout=4.0)
    except Exception:
        return items
    if "anomaly-modal" in body.lower() or "captcha" in body.lower():
        return items
    soup = BeautifulSoup(body, "html.parser")
    for res in soup.select(".result"):
        a = res.select_one("a.result__a")
        if not a:
            continue
        title = a.get_text(" ", strip=True)
        href = a.get("href", "")
        if "uddg=" in href:
            href = urllib.parse.parse_qs(urllib.parse.urlparse(href).query).get("uddg", [href])[0]
        host = urllib.parse.urlparse(href).netloc.lower()
        if host not in ("www.amazon.com", "www.amazon.in", "amazon.com"):
            continue
        snip_el = res.select_one(".result__snippet")
        snip = snip_el.get_text(" ", strip=True) if snip_el else ""
        pm = re.search(r"(?:\$|₹|INR\s?)\d+(?:,\d{2,3})*(?:\.\d{2})?", title + " " + snip)
        price = pm.group(0) if pm else "View on Amazon"
        clean_title = re.sub(r"\s*[:|-]\s*Amazon\.com.*$", "", re.sub(r"^Amazon\.com\s*[:|-]\s*", "", title))
        items.append({
            "uri": href,
            "title": clean_title or title,
            "subtitle": f"{price} • Amazon",
            "summary": snip or title,
            "icon": "/opt/unity-legacy/share/unity/icons/bag.svg",
            "image": "",
            "category": 0,
            "info": [["Price", price], ["Store", "Amazon"]],
            "action_label": "View on Amazon",
        })
        if len(items) >= limit:
            break
    return items


def _fallback_amazon_suggestions(query, limit=6):
    items = []
    url = "https://completion.amazon.com/api/2017/suggestions?" + urllib.parse.urlencode(
        {"mid": "ATVPDKIKX0DER", "alias": "aps", "prefix": query}
    )
    try:
        data = _http_json(url, timeout=3.5)
    except Exception:
        return items
    for sug in data.get("suggestions", [])[:limit]:
        val = (sug.get("value") or "").strip()
        if not val:
            continue
        items.append({
            "uri": "https://www.amazon.com/s?" + urllib.parse.urlencode({"k": val}),
            "title": val.title(),
            "subtitle": "Amazon Shopping",
            "summary": f"Browse '{val}' products, prices, and reviews on Amazon.com.",
            "icon": "/opt/unity-legacy/share/unity/icons/bag.svg",
            "image": "",
            "category": 0,
            "info": [["Search", val], ["Store", "Amazon.com"]],
            "action_label": "Shop on Amazon",
        })
    return items


def run_amazon(query, mode="local"):
    raw = (query or "").strip()
    q, explicit = _strip_prefix(raw, ["shop", "amazon", "shopping", "buy", "price", "store"])
    if not explicit:
        m = re.match(r"^(?:amazon|buy|shop)\s+(.+)$", raw, re.IGNORECASE)
        if m:
            q, explicit = m.group(1).strip(), True
    if not q:
        return [
            {
                "uri": "https://www.amazon.com/gp/goldbox",
                "title": "Today's Deals on Amazon",
                "subtitle": "Shop lightning deals & discounts (or type shop:<item>)",
                "summary": "Browse live Amazon Today's Deals, or type any product name (or shop:<product>) in Dash to search Amazon directly.",
                "icon": "/usr/share/icons/unity-icon-theme/places/svg/service-amazon.svg",
                "image": "",
                "category": 0,
                "info": [["Store", "Amazon.com"], ["Specifier", "shop:<product>"]],
                "action_label": "Shop on Amazon",
            },
            {
                "uri": "https://www.amazon.com/s?k=smartphones",
                "title": "Smartphones & Electronics",
                "subtitle": "Amazon Shopping • Popular category",
                "summary": "Browse popular smartphones, laptops, and electronics on Amazon.com.",
                "icon": "/usr/share/icons/unity-icon-theme/places/svg/service-amazon.svg",
                "image": "",
                "category": 0,
                "info": [["Category", "Electronics"], ["Store", "Amazon.com"]],
                "action_label": "Shop on Amazon",
            },
            {
                "uri": "https://www.amazon.com/s?k=wireless+headphones",
                "title": "Wireless Headphones & Audio",
                "subtitle": "Amazon Shopping • Popular category",
                "summary": "Browse top-rated wireless headphones, earbuds, and speakers on Amazon.com.",
                "icon": "/usr/share/icons/unity-icon-theme/places/svg/service-amazon.svg",
                "image": "",
                "category": 0,
                "info": [["Category", "Audio"], ["Store", "Amazon.com"]],
                "action_label": "Shop on Amazon",
            },
        ]
    if len(q) < 2 or _is_math(q):
        return []
    ck = _cache_key("amazon_v2", q.lower())
    cached = _read_cache(ck, 300)
    if cached is not None:
        return cached
    items, search_url = _scrape_amazon(q, limit=8)
    if not items:
        items = _fallback_ddg_amazon(q, limit=6)
    if not items:
        items = _fallback_amazon_suggestions(q, limit=6)
    if not items:
        items = [{
            "uri": search_url,
            "title": f"Search '{q}' on Amazon",
            "subtitle": "Open on Amazon.com",
            "summary": f"Browse Amazon.com search results for {q}.",
            "icon": "/opt/unity-legacy/share/unity/icons/bag.svg",
            "image": "",
            "category": 0,
            "info": [["Store", "Amazon.com"]],
            "action_label": "Open Amazon",
        }]
    _write_cache(ck, items)
    return items


# ---------------- 4. BOOKS LENS & SHOPPING ----------------

def _fetch_itunes_books(query, limit=5):
    url = "https://itunes.apple.com/search?" + urllib.parse.urlencode(
        {"term": query, "media": "ebook", "limit": str(limit)}
    )
    items = []
    try:
        rows = _http_json(url, timeout=4.0).get("results") or []
    except Exception:
        return items
    for r in rows:
        title = r.get("trackName") or ""
        uri = r.get("trackViewUrl") or ""
        if not title or not uri:
            continue
        author = r.get("artistName") or "Unknown Author"
        price = r.get("formattedPrice") or (f"${r['price']}" if r.get("price") is not None else "Apple Books")
        art = (r.get("artworkUrl100") or "").replace("100x100", "300x300")
        year = (r.get("releaseDate") or "")[:4]
        genres = ", ".join((r.get("genres") or [])[:3])
        items.append({
            "uri": uri,
            "title": title,
            "subtitle": f"{author} • {price}",
            "summary": "",
            "icon": art or "accessories-dictionary",
            "image": art,
            "category": 0,  # 'top'
            "info": [
                ["Author", author],
                ["Price", price],
                ["Year", year or "N/A"],
                ["Genre", genres or "Books"],
                ["Store", "Apple Books"],
            ],
            "action_label": f"Buy Book ({price})",
            "shop_query": f"{title} {author} book",
        })
    return items


def _fetch_openlibrary(query, limit=6):
    url = "https://openlibrary.org/search.json?" + urllib.parse.urlencode(
        {"q": query, "limit": str(limit), "fields": "key,title,author_name,first_publish_year,cover_i,publisher,isbn"}
    )
    items = []
    try:
        docs = _http_json(url, timeout=4.0).get("docs") or []
    except Exception:
        return items
    for d in docs:
        title = d.get("title") or ""
        key = d.get("key") or ""
        if not title or not key:
            continue
        author = ", ".join((d.get("author_name") or ["Unknown"])[:2])
        year = str(d.get("first_publish_year") or "")
        cover_i = d.get("cover_i")
        thumb = f"https://covers.openlibrary.org/b/id/{cover_i}-M.jpg" if cover_i else "accessories-dictionary"
        big = f"https://covers.openlibrary.org/b/id/{cover_i}-L.jpg" if cover_i else ""
        pub = (d.get("publisher") or [""])[0]
        isbn = (d.get("isbn") or [""])[0]
        uri = f"https://openlibrary.org{key}"
        items.append({
            "uri": uri,
            "title": title,
            "subtitle": f"{author}" + (f" ({year})" if year else ""),
            "summary": "",
            "icon": thumb,
            "image": big,
            "category": 1,  # 'recent'
            "info": [
                ["Author", author],
                ["Published", year or "N/A"],
                ["Publisher", pub or "Open Library"],
                ["ISBN", isbn or "N/A"],
            ],
            "action_label": "Read on Open Library",
            "shop_query": f"{title} {author} book",
        })
    return items


def run_books(query, mode="local"):
    q, _ = _strip_prefix(query or "", ["book", "books", "read", "ebook"])
    if _is_math(q):
        return []
    if not q:
        q = "bestseller classic science fiction"
    elif len(q) < 2:
        return []
    ck = _cache_key("books", f"{mode}_{q.lower()}")
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached
    lim1 = 3 if mode == "global" else 5
    lim2 = 3 if mode == "global" else 6
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        f1 = pool.submit(_fetch_itunes_books, q, lim1)
        f2 = pool.submit(_fetch_openlibrary, q, lim2)
        res = f1.result() + f2.result()
    if res:
        _write_cache(ck, res)
    return res


# ---------------- 5. MUSIC LENS (FULL SONGS + SHOPPING) ----------------

def _fmt_dur(sec):
    try:
        s = int(float(sec))
        if s > 0:
            return f"{s // 60}:{s % 60:02d}"
    except Exception:
        pass
    return "N/A"


def _fetch_saavn_music(query, limit=6):
    url = "https://www.jiosaavn.com/api.php?" + urllib.parse.urlencode({
        "__call": "search.getResults",
        "_format": "json",
        "_marker": "0",
        "cc": "in",
        "includeMetaTags": "1",
        "n": str(limit),
        "q": query,
    })
    items = []
    try:
        rows = _http_json(url, timeout=4.0).get("results") or []
    except Exception:
        return items
    for r in rows[:limit]:
        enc = r.get("encrypted_media_url") or ""
        title = html.unescape(r.get("song") or "").strip()
        if not title or not enc:
            continue
        artist = html.unescape(r.get("primary_artists") or r.get("singers") or "Unknown Artist").strip()
        album = html.unescape(r.get("album") or "").strip()
        year = str(r.get("year") or "").strip()
        try:
            dur_sec = int(float(r.get("duration") or 0))
        except Exception:
            dur_sec = 0
        art = (r.get("image") or "").replace("150x150", "500x500").replace("50x50", "500x500")
        perma = r.get("perma_url") or f"https://www.jiosaavn.com/song/{r.get('id', '')}"
        stream_uri = "unitymusic://saavn/" + urllib.parse.quote(enc, safe="")
        dur_str = _fmt_dur(dur_sec)
        items.append({
            "uri": perma,
            "stream_uri": stream_uri,
            "track_title": title,
            "artist": artist,
            "album": album or "Single",
            "duration_sec": dur_sec,
            "title": f"{title} — {artist}",
            "subtitle": f"Full Song ({dur_str}) • {album}" if album else f"Full Song ({dur_str})",
            "summary": f"Track: {title}\nArtist: {artist}\nAlbum: {album or 'Single'}\nDuration: {dur_str} (Full Song)\nYear: {year or 'N/A'}",
            "icon": art or "audio-x-generic",
            "image": art,
            "category": 0,  # 'online' -> Play Full Songs
            "info": [
                ["Artist", artist],
                ["Album", album or "Single"],
                ["Duration", f"{dur_str} (Full Song)"],
                ["Year", year or "N/A"],
                ["Quality", "320/160 kbps AAC"],
            ],
            "action_label": "Play Full Song",
            "shop_query": f"{artist} {album or title} vinyl cd",
        })
    return items


def _fetch_audius_music(query, limit=4):
    url = "https://api.audius.co/v1/tracks/search?" + urllib.parse.urlencode({
        "query": query,
        "app_name": "UnityDash",
    })
    items = []
    try:
        rows = _http_json(url, timeout=4.0).get("data") or []
    except Exception:
        return items
    for r in rows[:limit]:
        tid = r.get("id") or ""
        title = (r.get("title") or "").strip()
        if not tid or not title:
            continue
        user = r.get("user") or {}
        artist = (user.get("name") or user.get("handle") or "Audius Artist").strip()
        genre = r.get("genre") or "Music"
        try:
            dur_sec = int(float(r.get("duration") or 0))
        except Exception:
            dur_sec = 0
        art_obj = r.get("artwork") or {}
        art = art_obj.get("480x480") or art_obj.get("150x150") or ""
        perma = r.get("permalink") or ""
        web_uri = ("https://audius.co" + perma) if perma.startswith("/") else f"https://audius.co/tracks/{tid}"
        stream_uri = f"https://api.audius.co/v1/tracks/{tid}/stream?app_name=UnityDash"
        dur_str = _fmt_dur(dur_sec)
        items.append({
            "uri": web_uri,
            "stream_uri": stream_uri,
            "track_title": title,
            "artist": artist,
            "album": genre,
            "duration_sec": dur_sec,
            "title": f"{title} — {artist}",
            "subtitle": f"Full Song ({dur_str}) • Audius",
            "summary": f"Track: {title}\nArtist: {artist}\nGenre: {genre}\nDuration: {dur_str} (Full MP3 Stream on Audius)",
            "icon": art or "audio-x-generic",
            "image": art,
            "category": 0,  # 'online' -> Play Full Songs
            "info": [
                ["Artist", artist],
                ["Genre", genre],
                ["Duration", f"{dur_str} (Full Song)"],
                ["Source", "Audius (Free Full Stream)"],
            ],
            "action_label": "Play Full Song",
            "shop_query": f"{artist} {title}",
        })
    return items


def _fetch_itunes_music(query, limit=5):
    url = "https://itunes.apple.com/search?" + urllib.parse.urlencode(
        {"term": query, "media": "music", "entity": "song", "limit": str(limit)}
    )
    items = []
    try:
        rows = _http_json(url, timeout=4.0).get("results") or []
    except Exception:
        return items
    for r in rows:
        title = r.get("trackName") or ""
        uri = r.get("trackViewUrl") or r.get("collectionViewUrl") or ""
        if not title or not uri:
            continue
        artist = r.get("artistName") or "Unknown Artist"
        album = r.get("collectionName") or ""
        tp = r.get("trackPrice")
        cp = r.get("collectionPrice")
        cur = r.get("currency") or "USD"
        sym = "$" if cur == "USD" else f"{cur} "
        price_str = f"{sym}{tp:.2f}" if isinstance(tp, (int, float)) and tp > 0 else "Stream / Buy"
        alb_price = f"{sym}{cp:.2f}" if isinstance(cp, (int, float)) and cp > 0 else "N/A"
        art = (r.get("artworkUrl100") or "").replace("100x100", "300x300")
        year = (r.get("releaseDate") or "")[:4]
        genre = r.get("primaryGenreName") or "Music"
        ms = r.get("trackTimeMillis") or 0
        dur_sec = int(ms // 1000) if ms else 30
        dur = _fmt_dur(dur_sec)
        items.append({
            "uri": uri,
            "stream_uri": r.get("previewUrl") or "",
            "track_title": title,
            "artist": artist,
            "album": album or "Single",
            "duration_sec": dur_sec,
            "title": f"{title} — {artist}",
            "subtitle": f"{album} • {price_str}" if album else price_str,
            "summary": f"Track: {title}\nArtist: {artist}\nAlbum: {album}\nGenre: {genre} ({year})\nTrack Price: {price_str} | Album: {alb_price}",
            "icon": art or "audio-x-generic",
            "image": art,
            "category": 1,  # 'more' -> Shop Music & Albums
            "info": [
                ["Artist", artist],
                ["Album", album or "Single"],
                ["Track Price", price_str],
                ["Album Price", alb_price],
                ["Duration", dur],
                ["Genre", genre],
            ],
            "action_label": f"Play Preview / Buy ({price_str})",
            "shop_query": f"{artist} {album or title} vinyl cd",
        })
    return items


def _make_ytm_pip_item(query=""):
    q = (query or "").strip()
    if q:
        uri = "https://music.youtube.com/search?q=" + urllib.parse.quote_plus(q)
        title = f"YouTube Music: {q}"
        subtitle = "Open in default browser (keeps your YouTube Music login)"
        summary = f"Search & listen to \"{q}\" on YouTube Music in your default browser."
    else:
        uri = "https://music.youtube.com/"
        title = "YouTube Music"
        subtitle = "Open YouTube Music in your default browser"
        summary = "Open YouTube Music in your default browser using your existing logged-in profile."
    return {
        "uri": uri,
        "stream_uri": "",
        "track_title": title,
        "artist": "YouTube Music",
        "album": "YouTube Music",
        "duration_sec": 0,
        "title": title,
        "subtitle": subtitle,
        "summary": summary,
        "icon": "multimedia-player",
        "image": "",
        "category": 0,
        "info": [
            ["Source", "YouTube Music"],
            ["Specifier", "ytm:<query> or ytmusic:<query>"],
        ],
        "action_label": "Open on YouTube Music",
        "shop_query": "",
    }


def run_music(query, mode="local"):
    raw = (query or "").strip()
    ytm_q, is_ytm = _strip_prefix(raw, ["ytm", "ytmusic", "youtubemusic"])
    if is_ytm:
        q = ytm_q
    else:
        q, _ = _strip_prefix(raw, ["music", "song", "songs", "album", "artist", "track", "play"])
    if _is_math(q):
        return []
    if is_ytm and not q:
        return [_make_ytm_pip_item("")]
    if not q:
        local = _scan_local_media("Music", (".mp3", ".flac", ".ogg", ".m4a", ".wav", ".opus"), "", limit=4 if mode == "global" else 8, cat=2, icon="audio-x-generic")
        for it in local:
            it["stream_uri"] = it["uri"]
            it["track_title"] = it["title"]
            it["artist"] = it["subtitle"] or "Local Music"
            it["album"] = "My Music"
            it["duration_sec"] = 0
            it["action_label"] = "Play Full Song"
        if local:
            return [_make_ytm_pip_item("")] + local
        q = "top hits"
    elif len(q) < 2:
        return [_make_ytm_pip_item(q)] if is_ytm else []

    ck = _cache_key("music_v3", f"{mode}_{int(is_ytm)}_{q.lower()}")
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached

    local = _scan_local_media("Music", (".mp3", ".flac", ".ogg", ".m4a", ".wav", ".opus"), q, limit=4, cat=2, icon="audio-x-generic")
    for it in local:
        it["stream_uri"] = it["uri"]
        it["track_title"] = it["title"]
        it["artist"] = it["subtitle"] or "Local Music"
        it["album"] = "My Music"
        it["duration_sec"] = 0
        it["action_label"] = "Play Full Song"

    saavn_lim = 6 if mode == "local" else 4
    audius_lim = 4 if mode == "local" else 2
    itunes_lim = 4 if mode == "local" else 2

    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        f_saavn = ex.submit(_fetch_saavn_music, q, saavn_lim)
        f_audius = ex.submit(_fetch_audius_music, q, audius_lim)
        f_itunes = ex.submit(_fetch_itunes_music, q, itunes_lim)
        saavn_res = f_saavn.result()
        audius_res = f_audius.result()
        itunes_res = f_itunes.result()

    prefix_items = [_make_ytm_pip_item(q)] if (is_ytm or mode == "local") else []
    items = prefix_items + list(saavn_res) + list(audius_res) + list(local) + list(itunes_res)
    if saavn_res or audius_res or local or itunes_res:
        _write_cache(ck, items)
    return items


# ---------------- 6. VIDEOS & MOVIES LENS & SHOPPING ----------------

def _fetch_itunes_videos(query, limit=6):
    url = "https://itunes.apple.com/search?" + urllib.parse.urlencode(
        {"term": query, "media": "movie", "limit": str(limit)}
    )
    items = []
    try:
        rows = _http_json(url, timeout=4.0).get("results") or []
    except Exception:
        return items
    for r in rows:
        title = r.get("trackName") or ""
        uri = r.get("trackViewUrl") or ""
        if not title or not uri:
            continue
        director = r.get("artistName") or ""
        year = (r.get("releaseDate") or "")[:4]
        genre = r.get("primaryGenreName") or "Movie"
        rent = r.get("trackRentalPrice") or r.get("trackHdRentalPrice")
        buy = r.get("trackPrice") or r.get("trackHdPrice")
        price_parts = []
        if isinstance(rent, (int, float)) and rent > 0:
            price_parts.append(f"Rent ${rent:.2f}")
        if isinstance(buy, (int, float)) and buy > 0:
            price_parts.append(f"Buy ${buy:.2f}")
        price_str = " • ".join(price_parts) or "Apple TV"
        art = (r.get("artworkUrl100") or "").replace("100x100", "300x300")
        rating = r.get("contentAdvisoryRating") or "NR"
        items.append({
            "uri": uri,
            "title": f"{title}" + (f" ({year})" if year else ""),
            "subtitle": f"{genre} • {price_str}",
            "summary": "",
            "icon": art or "video-x-generic",
            "image": art,
            "category": 1,  # 'more' (Shop Movies & TV)
            "info": [
                ["Director", director or "N/A"],
                ["Pricing", price_str],
                ["Genre", genre],
                ["Rating", rating],
                ["Year", year or "N/A"],
            ],
            "action_label": f"Watch / {price_str}",
            "shop_query": f"{title} {year} blu-ray dvd",
        })
    return items


def _fetch_tvmaze(query, limit=4):
    url = "https://api.tvmaze.com/search/shows?" + urllib.parse.urlencode({"q": query})
    items = []
    try:
        rows = _http_json(url, timeout=3.5) or []
    except Exception:
        return items
    for row in rows[:limit]:
        s = row.get("show") or {}
        title = s.get("name") or ""
        uri = s.get("url") or ""
        if not title or not uri:
            continue
        img_d = s.get("image") or {}
        thumb = img_d.get("medium") or img_d.get("original") or "video-x-generic"
        big = img_d.get("original") or img_d.get("medium") or ""
        rating = (s.get("rating") or {}).get("average")
        genres = ", ".join((s.get("genres") or [])[:3]) or "TV Show"
        net = (s.get("network") or s.get("webChannel") or {}).get("name") or "TV"
        prem = (s.get("premiered") or "")[:4]
        sub = f"{net} • {genres}" + (f" • ★ {rating}" if rating else "")
        items.append({
            "uri": uri,
            "title": title + (f" ({prem})" if prem else ""),
            "subtitle": sub,
            "summary": "",
            "icon": thumb,
            "image": big,
            "category": 0,  # 'online'
            "info": [
                ["Network", net],
                ["Genres", genres],
                ["Rating", f"{rating}/10" if rating else "N/A"],
                ["Status", s.get("status") or "N/A"],
            ],
            "action_label": "Open Show Page",
            "shop_query": f"{title} tv series box set",
        })
    return items


def _make_yt_video_pip_item(query=""):
    q = (query or "").strip()
    if q:
        uri = "https://www.youtube.com/results?search_query=" + urllib.parse.quote_plus(q)
        title = f"YouTube: {q}"
        subtitle = "Search YouTube in your default browser"
        summary = f"Browse & watch \"{q}\" on YouTube in your default browser."
    else:
        uri = "https://www.youtube.com/"
        title = "YouTube"
        subtitle = "Open YouTube in your default browser"
        summary = "Open YouTube in your default browser using your existing logged-in profile."
    return {
        "uri": uri,
        "title": title,
        "subtitle": subtitle,
        "summary": summary,
        "icon": "video-x-generic",
        "image": "",
        "category": 0,  # 'online' -> YouTube & Online Videos
        "info": [
            ["Source", "YouTube"],
            ["Specifier", "yt:<query> or youtube:<query>"],
        ],
        "action_label": "Watch on YouTube",
        "shop_query": "",
    }


def _fetch_youtube_videos(query, limit=6):
    url = "https://www.youtube.com/results?" + urllib.parse.urlencode({"search_query": query})
    items = []
    try:
        html_doc = _http_text(url, timeout=4.5)
        m = re.search(r"var ytInitialData = (\{.*?\});</script>", html_doc)
        if not m:
            return items
        data = json.loads(m.group(1))
        sections = (
            data.get("contents", {})
            .get("twoColumnSearchResultsRenderer", {})
            .get("primaryContents", {})
            .get("sectionListRenderer", {})
            .get("contents", [])
        )
    except Exception:
        return items

    for sec in sections:
        for entry in sec.get("itemSectionRenderer", {}).get("contents", []):
            vr = entry.get("videoRenderer")
            if not vr:
                continue
            vid = vr.get("videoId") or ""
            if not vid:
                continue
            title = "".join(r.get("text", "") for r in vr.get("title", {}).get("runs", [])).strip()
            if not title:
                continue
            channel = "".join(r.get("text", "") for r in vr.get("ownerText", {}).get("runs", [])).strip() or "YouTube"
            dur = (vr.get("lengthText") or {}).get("simpleText") or "Video"
            views = (vr.get("shortViewCountText") or {}).get("simpleText") or ""
            published = (vr.get("publishedTimeText") or {}).get("simpleText") or ""
            thumb = f"https://i.ytimg.com/vi/{vid}/hqdefault.jpg"
            watch_url = f"https://www.youtube.com/watch?v={vid}"
            sub_parts = [p for p in (channel, dur, views) if p]
            items.append({
                "uri": watch_url,
                "title": title,
                "subtitle": " • ".join(sub_parts),
                "summary": "",
                "icon": thumb,
                "image": thumb,
                "category": 0,  # 'online' -> YouTube & Online Videos
                "info": [
                    ["Channel", channel],
                    ["Duration", dur],
                    ["Views", views or "YouTube"],
                    ["Source", "YouTube"],
                ],
                "action_label": "Watch on YouTube",
                "shop_query": "",
            })
            if len(items) >= limit:
                return items
    return items


def run_video(query, mode="local"):
    raw = (query or "").strip()
    yt_q, is_yt = _strip_prefix(raw, ["yt", "youtube"])
    if is_yt:
        q = yt_q
    else:
        q, _ = _strip_prefix(raw, ["video", "videos", "movie", "movies", "tv", "film", "watch"])
    if _is_math(q):
        return []
    if is_yt and not q:
        return [_make_yt_video_pip_item("")]
    if not q:
        local = _scan_local_media("Videos", (".mp4", ".mkv", ".webm", ".avi", ".mov"), "", limit=4 if mode == "global" else 8, cat=2, icon="video-x-generic")
        if local:
            return [_make_yt_video_pip_item("")] + local
        q = "trending tech"
    elif len(q) < 2:
        return [_make_yt_video_pip_item(q)] if is_yt else []

    ck = _cache_key("video_v2", f"{mode}_{int(is_yt)}_{q.lower()}")
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached
    local = _scan_local_media("Videos", (".mp4", ".mkv", ".webm", ".avi", ".mov"), q, limit=3, cat=2, icon="video-x-generic")
    yt_lim = 8 if is_yt else (6 if mode == "local" else 3)
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        f_yt = pool.submit(_fetch_youtube_videos, q, yt_lim)
        f1 = pool.submit(_fetch_itunes_videos, q, 4 if not is_yt else 0)
        f2 = pool.submit(_fetch_tvmaze, q, 3 if not is_yt else 0)
        yt_res = f_yt.result()
        it_res = f1.result() if not is_yt else []
        tv_res = f2.result() if not is_yt else []

    has_real = bool(yt_res or local or it_res or tv_res)
    if is_yt and not yt_res:
        yt_res = [_make_yt_video_pip_item(q)]
    elif is_yt or mode == "local":
        yt_res = yt_res + [_make_yt_video_pip_item(q)]

    res = yt_res + local + it_res + tv_res
    if has_real:
        _write_cache(ck, res)
    return res


# ---------------- 7. PHOTOS LENS (WIKIMEDIA COMMONS + ~/Pictures) ----------------

def run_photos(query, mode="local"):
    q, _ = _strip_prefix(query or "", ["photo", "photos", "image", "images", "pic", "pics"])
    if _is_math(q):
        return []
    if not q:
        local = _scan_local_media("Pictures", (".jpg", ".jpeg", ".png", ".webp", ".gif"), "", limit=4 if mode == "global" else 10, cat=1, icon="image-x-generic")
        if local:
            return local
        q = "landscape mountain nature"
    elif len(q) < 2:
        return []

    ck = _cache_key("photos", f"{mode}_{q.lower()}")
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached

    items = _scan_local_media("Pictures", (".jpg", ".jpeg", ".png", ".webp", ".gif"), q, limit=4, cat=1, icon="image-x-generic")
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(
        {
            "action": "query",
            "generator": "search",
            "gsrnamespace": "6",
            "gsrsearch": f"{q} filetype:bitmap",
            "gsrlimit": "8",
            "prop": "imageinfo",
            "iiprop": "url|size",
            "iiurlwidth": "240",
            "format": "json",
        }
    )
    try:
        pages = (_http_json(url, timeout=3.8).get("query") or {}).get("pages") or {}
    except Exception:
        pages = {}
    for p in pages.values():
        infos = p.get("imageinfo") or []
        if not infos:
            continue
        ii = infos[0]
        thumb = ii.get("thumburl") or ii.get("url") or ""
        full = ii.get("url") or thumb
        page_url = ii.get("descriptionurl") or full
        if not thumb:
            continue
        title = (p.get("title") or "").replace("File:", "").rsplit(".", 1)[0]
        dims = f"{ii.get('width', '?')}×{ii.get('height', '?')}"
        items.append({
            "uri": page_url,
            "title": title[:80],
            "subtitle": f"{dims} • Wikimedia Commons",
            "summary": "",
            "icon": thumb,
            "image": full,
            "category": 0,  # 'online'
            "info": [["Size", dims], ["Source", "Wikimedia Commons"]],
            "action_label": "Open Full Image",
        })
    _write_cache(ck, items)
    return items


# ---------------- 8. NEWS LENS (GOOGLE NEWS RSS + HACKER NEWS) ----------------

def _fetch_google_news(query, limit=6):
    if query:
        url = "https://news.google.com/rss/search?" + urllib.parse.urlencode(
            {"q": query, "hl": "en-US", "gl": "US", "ceid": "US:en"}
        )
    else:
        url = "https://news.google.com/rss?hl=en-US&gl=US&ceid=US:en"
    items = []
    try:
        xml_txt = _http_text(url, timeout=2.8)
        root = ET.fromstring(xml_txt)
    except Exception:
        return items
    for item in root.findall(".//item")[:limit]:
        title = (item.findtext("title") or "").strip()
        link = (item.findtext("link") or "").strip()
        pub = (item.findtext("pubDate") or "").strip()[:22]
        src_el = item.find("source")
        src = (src_el.text or "News").strip() if src_el is not None else "Google News"
        src_url = (src_el.attrib.get("url") or "").strip() if src_el is not None else ""
        src_domain = urllib.parse.urlparse(src_url).netloc.lower() if src_url else ""
        if src_domain.startswith("www."):
            src_domain = src_domain[4:]
        if not title or not link:
            continue
        items.append({
            "uri": link,
            "title": title,
            "subtitle": f"{src} • {pub}",
            "summary": "",
            "icon": "",
            "image": "",
            "provider_domain": src_domain,
            "category": 0,  # 'top'
            "info": [["Source", src], ["Published", pub]],
            "action_label": "Read Article",
        })
    return items


def _fetch_hackernews(query, limit=4):
    params = {"tags": "story", "hitsPerPage": str(limit)}
    if query:
        params["query"] = query
    url = "https://hn.algolia.com/api/v1/search?" + urllib.parse.urlencode(params)
    items = []
    try:
        hits = _http_json(url, timeout=2.5).get("hits") or []
    except Exception:
        return items
    for h in hits:
        title = h.get("title") or ""
        link = h.get("url") or f"https://news.ycombinator.com/item?id={h.get('objectID', '')}"
        pts = h.get("points") or 0
        author = h.get("author") or "HN"
        if not title:
            continue
        host = urllib.parse.urlparse(link).netloc.lower()
        if host.startswith("www."):
            host = host[4:]
        items.append({
            "uri": link,
            "title": title,
            "subtitle": f"Hacker News • {pts} pts" + (f" • {host}" if host and host != "news.ycombinator.com" else ""),
            "summary": "",
            "icon": "",
            "image": "",
            "provider_domain": host or "news.ycombinator.com",
            "category": 1,  # 'recent'
            "info": [["Source", "Hacker News"], ["Points", str(pts)], ["Author", author]],
            "action_label": "Read Story",
        })
    return items


def run_news(query, mode="local"):
    q, _ = _strip_prefix(query or "", ["news", "headline", "headlines", "tech"])
    if _is_math(q):
        return []
    ck = _cache_key("news", f"{mode}_{q.lower() or 'top'}")
    cached = _read_cache(ck, 300)
    if cached is not None:
        return cached
    lim1 = 4 if mode == "global" else 6
    lim2 = 3 if mode == "global" else 4
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        f1 = pool.submit(_fetch_google_news, q, lim1)
        f2 = pool.submit(_fetch_hackernews, q, lim2)
        res = f1.result() + f2.result()
    if res:
        _write_cache(ck, res)
    return res


# ---------------- 9. RECIPES LENS (THEMEALDB) ----------------

def run_recipes(query, mode="local"):
    q, _ = _strip_prefix(query or "", ["recipe", "recipes", "cook", "food", "meal"])
    if _is_math(q):
        return []
    if not q:
        q = "chicken"
    elif len(q) < 2:
        return []
    ck = _cache_key("recipes", q.lower())
    cached = _read_cache(ck, 600)
    if cached is not None:
        return cached
    url = "https://www.themealdb.com/api/json/v1/1/search.php?" + urllib.parse.urlencode({"s": q})
    items = []
    try:
        meals = _http_json(url, timeout=4.0).get("meals") or []
    except Exception:
        meals = []
    for m in meals[:6]:
        name = m.get("strMeal") or ""
        meal_id = (m.get("idMeal") or "").strip()
        if not name:
            continue
        area = m.get("strArea") or ""
        cat = m.get("strCategory") or "Recipe"
        thumb = m.get("strMealThumb") or "applications-other"
        # Use stable themealdb meal URL so full ingredients & steps load ONLY on click (Preview)
        uri = f"https://www.themealdb.com/meal/{meal_id}" if meal_id else (m.get("strSource") or m.get("strYoutube") or "")
        items.append({
            "uri": uri,
            "title": name,
            "subtitle": f"{area} • {cat}" if area else cat,
            "summary": "",
            "icon": thumb,
            "image": thumb,
            "category": 0,  # 'recipes'
            "info": [
                ["Cuisine", area or "International"],
                ["Category", cat],
            ],
            "action_label": "Open Recipe",
            "shop_query": f"{name} ingredients",
        })
    _write_cache(ck, items)
    return items


# ---------------- 10. AI CHATBOT LENS (KEYLESS, ACCOUNT-FREE, NO-CONTEXT) ----------------

def _ask_kilo_free(prompt, style="concise", timeout=8.0):
    style_hints = {
        "concise": "Give a clear, direct, plain-text answer in 1-4 concise sentences (no markdown fluff).",
        "detailed": "Give a thorough, well-structured plain-text explanation with key points (no raw markdown symbols).",
        "code": "Give a concise command/code snippet with a 1-2 line plain-text explanation.",
    }
    sys_msg = (
        "You are a helpful desktop assistant inside Ubuntu Unity Dash. "
        + style_hints.get(style, style_hints["concise"])
    )
    models = ("kilo-auto/free",) if timeout <= 5.0 else ("kilo-auto/free", "upstage/solar-mini-4-5-free")
    for model in models:
        try:
            payload = json.dumps({
                "model": model,
                "messages": [
                    {"role": "system", "content": sys_msg},
                    {"role": "user", "content": prompt},
                ],
                "max_tokens": 650 if style == "detailed" else 320,
                "temperature": 0.4 if style == "code" else 0.6,
            }).encode("utf-8")
            req = urllib.request.Request(
                "https://api.kilo.ai/api/gateway/chat/completions",
                data=payload,
                headers={
                    "Content-Type": "application/json",
                    "User-Agent": "Unity7LegacyDashChat/1.0",
                },
            )
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                data = json.loads(resp.read().decode("utf-8", errors="replace"))
            choices = data.get("choices") or []
            if choices:
                msg = choices[0].get("message") or {}
                txt = (msg.get("content") or "").strip()
                if txt:
                    used_model = data.get("model") or model
                    return txt, used_model, "Kilo Free Gateway"
        except Exception:
            continue
    return None, None, None


def _ask_pollinations_free(prompt, timeout=8.0):
    try:
        url = (
            "https://text.pollinations.ai/"
            + urllib.parse.quote(prompt, safe="")
            + "?model=openai-fast"
        )
        req = urllib.request.Request(url, headers={"User-Agent": "Unity7LegacyDashChat/1.0"})
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            txt = resp.read().decode("utf-8", errors="replace").strip()
            if txt:
                return txt, "openai-fast", "Pollinations.ai"
    except Exception:
        pass
    return None, None, None


def _clean_chat_text(text):
    # Strip HTML entities, residual tags, and raw markdown symbols for crisp Unity Dash rendering
    t = html.unescape(text or "")
    t = re.sub(r"<[^>]+>", "", t)
    t = re.sub(r"```[a-zA-Z0-9_-]*\n?", "", t)
    t = t.replace("```", "")
    t = re.sub(r"\*\*(.+?)\*\*", r"\1", t)
    t = re.sub(r"__(.+?)__", r"\1", t)
    t = re.sub(r"^#{1,6}\s*", "", t, flags=re.MULTILINE)
    t = re.sub(r"\n{3,}", "\n\n", t)
    return t.strip()


def run_chat(query, mode="local", style="concise"):
    raw = (query or "").strip()
    q, had_prefix = _strip_prefix(raw, ["chat", "ai", "ask", "bot", "gpt", "llm"])

    if not q:
        return [
            {
                "uri": "unitychat://help/1",
                "title": "Ask AI anything (Free, No-Context)",
                "subtitle": "Type any question or topic right in Home Dash (or chat:<prompt>)",
                "summary": (
                    "Welcome to Unity 7 Legacy AI Chat!\n\n"
                    "• 100% free, account-free, stateless (no-context) Q&A.\n"
                    "• Works automatically in the default Home Dash and in the AI Chat lens.\n"
                    "• You can also use specifiers chat:, ai:, ask:, bot: to query AI exclusively.\n"
                    "• Examples:\n"
                    "  - explain linux file permissions\n"
                    "  - chat:write a bash command to find the 10 largest files\n"
                    "  - what causes the northern lights?"
                ),
                "icon": "/usr/share/unity/icons/lens-nav-gwibber.svg",
                "image": "",
                "category": 0,
                "info": [
                    ["Specifiers", "chat:, ai:, ask:, bot: (or just type in Home Dash)"],
                    ["Context", "Stateless (no-context one-shot)"],
                    ["Account", "None required (100% free)"],
                ],
                "action_label": "Copy Answer",
                "prompt": "Explain Linux file permissions briefly",
            }
        ]

    if len(q) < 2:
        return []

    ck = _cache_key("chat_v2", f"{style}_{q.lower()}")
    cached = _read_cache(ck, 900)
    if cached is not None:
        return cached

    # Race both free AI backends concurrently with a fast timeout in Home Dash so it never stalls
    t_lim = 4.2 if mode == "global" else 9.0
    answer, model_name, provider = None, None, None
    pool = concurrent.futures.ThreadPoolExecutor(max_workers=2)
    try:
        futs = [
            pool.submit(_ask_kilo_free, q, style, t_lim),
            pool.submit(_ask_pollinations_free, q, t_lim),
        ]
        for fut in concurrent.futures.as_completed(futs, timeout=t_lim + 0.4):
            try:
                ans, mod, prov = fut.result()
                if ans:
                    answer, model_name, provider = ans, mod, prov
                    break
            except Exception:
                continue
    except Exception:
        pass
    finally:
        pool.shutdown(wait=False, cancel_futures=True)

    if not answer:
        return [
            {
                "uri": f"unitychat://error/{abs(hash(q))}",
                "title": f"Ask AI: {q[:64]}",
                "subtitle": "Click to open & retry AI reply or search web",
                "summary": (
                    f"Prompt: {q}\n\n"
                    "The free anonymous AI endpoints took too long or are temporarily rate-limited. "
                    "Click 'Ask Again' to retry or 'Search Web'."
                ),
                "icon": "/usr/share/unity/icons/lens-nav-gwibber.svg",
                "image": "",
                "category": 0,
                "info": [["Status", "Retry available"]],
                "action_label": "Copy Answer",
                "prompt": q,
            }
        ]

    clean_ans = _clean_chat_text(answer)
    first_line = next((ln.strip() for ln in clean_ans.splitlines() if ln.strip()), clean_ans)
    short_title = first_line[:92] + ("…" if len(first_line) > 92 else "")
    snippet = " ".join(clean_ans.split())[:130]

    items = [
        {
            "uri": f"unitychat://reply/{abs(hash(q))}",
            "title": short_title,
            "subtitle": f"Click to read full AI reply • {model_name}",
            "summary": clean_ans[:2400],
            "icon": "dialog-information",
            "image": "",
            "category": 0,
            "info": [
                ["Prompt", q[:120]],
                ["Model", model_name],
                ["Provider", provider],
                ["Mode", "No-context free chat"],
            ],
            "action_label": "Copy Answer",
            "prompt": q,
            "cache_file": str(ck),
        }
    ]
    _write_cache(ck, items)
    return items


# ---------------- ON-DEMAND RICH PREVIEW HYDRATION ----------------

def _detail_wikipedia(uri, title=""):
    """Fetch multi-paragraph clean Wikipedia article text + high-res image + Wikidata facts ONLY on click."""
    page_title = title
    m = re.search(r"/wiki/([^?#]+)", uri or "")
    if m:
        page_title = urllib.parse.unquote(m.group(1)).replace("_", " ")
    if not page_title:
        return {}
    url = "https://en.wikipedia.org/w/api.php?" + urllib.parse.urlencode({
        "action": "query",
        "prop": "extracts|pageprops|pageimages|description",
        "explaintext": "1",
        "exsectionformat": "plain",
        "exchars": "2400",
        "piprop": "original|thumbnail",
        "pithumbsize": "500",
        "redirects": "1",
        "titles": page_title,
        "format": "json",
        "utf8": "1",
    })
    try:
        pages = _http_json(url, timeout=3.5).get("query", {}).get("pages") or {}
    except Exception:
        return {}
    for p in pages.values():
        extract = (p.get("extract") or "").strip()
        if not extract:
            continue
        extract = re.split(r"\n+(?:See also|References|External links|Notes|Further reading)\s*(?:\n|$)", extract, maxsplit=1)[0]
        summary = _fit_dash_description(extract, max_chars=1600)
        info = [["Source", "Wikipedia"]]
        qid = (p.get("pageprops") or {}).get("wikibase_item") or ""
        if qid:
            info.extend(_fetch_wikidata_facts(qid))
        img = (p.get("original") or {}).get("source") or (p.get("thumbnail") or {}).get("source") or ""
        out = {"summary": summary, "info": info}
        if img:
            out["image"] = img
        return out
    return {}


def _detail_recipe(uri, title=""):
    """Fetch full 20-ingredient recipe & cooking directions ONLY when clicked."""
    m = re.search(r"/meal/(\d+)", uri or "")
    if m:
        url = "https://www.themealdb.com/api/json/v1/1/lookup.php?" + urllib.parse.urlencode({"i": m.group(1)})
    elif title:
        url = "https://www.themealdb.com/api/json/v1/1/search.php?" + urllib.parse.urlencode({"s": title})
    else:
        return {}
    try:
        meals = _http_json(url, timeout=3.5).get("meals") or []
    except Exception:
        return {}
    if not meals:
        return {}
    meal = meals[0]
    area = meal.get("strArea") or ""
    cat = meal.get("strCategory") or "Recipe"
    tags = (meal.get("strTags") or "").replace(",", ", ").strip()
    ings = []
    for i in range(1, 21):
        ing = (meal.get(f"strIngredient{i}") or "").strip()
        meas = (meal.get(f"strMeasure{i}") or "").strip()
        if ing:
            ings.append(f"{meas} {ing}".strip())
    raw_inst = (meal.get("strInstructions") or "").strip()
    ing_block = "Ingredients:\n" + ", ".join(ings) if ings else ""
    inst_block = "Directions:\n" + raw_inst if raw_inst else ""
    summary = _fit_dash_description(
        ing_block + ("\n\n" if ing_block and inst_block else "") + inst_block,
        max_chars=1650,
    )
    info = [
        ["Cuisine", area or "International"],
        ["Category", cat],
        ["Ingredients", str(len(ings))],
    ]
    if tags:
        info.append(["Tags", tags])
    return {"summary": summary, "info": info}


def _detail_weather(uri):
    """Fetch full 5-day forecast breakdown ONLY when clicked."""
    m = re.search(r"wttr\.in/([-0-9.]+),([-0-9.]+)", uri or "")
    if not m:
        return {}
    lat, lon = m.group(1), m.group(2)
    url = "https://api.open-meteo.com/v1/forecast?" + urllib.parse.urlencode({
        "latitude": lat,
        "longitude": lon,
        "current": "temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m",
        "daily": "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max",
        "timezone": "auto",
        "forecast_days": "5",
    })
    try:
        data = _http_json(url, timeout=3.5)
    except Exception:
        return {}
    cur, daily = data.get("current") or {}, data.get("daily") or {}
    code = int(cur.get("weather_code", 0))
    cond = WMO_MAP.get(code, ("Weather", "", ""))[0]
    temp, feels, hum, wind = cur.get("temperature_2m"), cur.get("apparent_temperature"), cur.get("relative_humidity_2m"), cur.get("wind_speed_10m")
    lines = []
    dates, tmax, tmin = daily.get("time") or [], daily.get("temperature_2m_max") or [], daily.get("temperature_2m_min") or []
    wcodes, precip = daily.get("weather_code") or [], daily.get("precipitation_probability_max") or []
    for i in range(min(5, len(dates))):
        dc = WMO_MAP.get(int(wcodes[i]), ("", "", ""))[0] if i < len(wcodes) else ""
        pt = f" • {precip[i]}% rain" if i < len(precip) and precip[i] is not None else ""
        lines.append(f"• {dates[i]}: {tmin[i]}°C – {tmax[i]}°C, {dc}{pt}")
    now_line = f"Currently {temp}°C (feels like {feels}°C), {cond}. Humidity {hum}% • Wind {wind} km/h."
    return {
        "summary": now_line + "\n\n5-Day Forecast:\n" + "\n".join(lines),
        "info": [
            ["Condition", cond],
            ["Temperature", f"{temp}°C (Feels {feels}°C)"],
            ["Humidity", f"{hum}%"],
            ["Wind", f"{wind} km/h"],
        ],
    }


def _detail_itunes_lookup(uri):
    """Fetch full Apple Books / Apple TV Movie synopsis via iTunes Lookup API ONLY on click."""
    m = re.search(r"/id(\d+)", uri or "")
    if not m:
        return {}
    try:
        rows = _http_json(f"https://itunes.apple.com/lookup?id={m.group(1)}", timeout=3.2).get("results") or []
    except Exception:
        return {}
    if not rows:
        return {}
    r = rows[0]
    desc = r.get("longDescription") or r.get("description") or r.get("shortDescription") or ""
    if not desc:
        return {}
    return {"summary": _fit_dash_description(desc, max_chars=1550)}


def _detail_tvmaze(uri):
    """Fetch full TVMaze show synopsis ONLY on click."""
    m = re.search(r"tvmaze\.com/shows/(\d+)", uri or "")
    if not m:
        return {}
    try:
        s = _http_json(f"https://api.tvmaze.com/shows/{m.group(1)}", timeout=3.2) or {}
    except Exception:
        return {}
    summ = (s.get("summary") or "").strip()
    if not summ:
        return {}
    return {"summary": _fit_dash_description(summ, max_chars=1550)}


def _detail_wikimedia_photo(uri):
    """Fetch Wikimedia Commons image description, author, date, and license ONLY on click."""
    m = re.search(r"commons\.wikimedia\.org/wiki/(File:[^?#]+)", uri or "")
    if not m:
        return {}
    fname = urllib.parse.unquote(m.group(1))
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode({
        "action": "query",
        "titles": fname,
        "prop": "imageinfo",
        "iiprop": "size|extmetadata",
        "format": "json",
    })
    try:
        pages = (_http_json(url, timeout=3.2).get("query") or {}).get("pages") or {}
    except Exception:
        return {}
    for p in pages.values():
        infos = p.get("imageinfo") or []
        if not infos:
            continue
        ii = infos[0]
        meta = ii.get("extmetadata") or {}
        desc = (meta.get("ImageDescription") or {}).get("value") or ""
        artist = _fit_dash_description((meta.get("Artist") or {}).get("value") or "Wikimedia Commons", 90)
        lic = (meta.get("LicenseShortName") or {}).get("value") or "Free License"
        dt = ((meta.get("DateTimeOriginal") or {}).get("value") or "")[:10]
        dims = f"{ii.get('width', '?')}×{ii.get('height', '?')}"
        info = [["Author", artist], ["License", lic], ["Size", dims]]
        if dt:
            info.append(["Date", dt])
        return {"summary": _fit_dash_description(desc, 1200) or f"Resolution: {dims} • {lic}", "info": info}
    return {}


def _extract_balanced_json(text, marker):
    """Extract a balanced {...} JSON object following marker in HTML."""
    idx = text.find(marker)
    if idx < 0:
        return None
    start = text.find("{", idx + len(marker))
    if start < 0:
        return None
    depth = 0
    in_str = False
    esc = False
    for i in range(start, min(len(text), start + 600000)):
        ch = text[i]
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    try:
                        return json.loads(text[start:i + 1])
                    except Exception:
                        return None
    return None


def _detail_youtube(uri):
    """Fetch real YouTube video description, publish date, category, and stats on Preview."""
    m = re.search(r"(?:[?&]v=|youtu\.be/)([A-Za-z0-9_-]{11})", uri or "")
    if not m:
        return {}
    vid = m.group(1)
    try:
        html_doc = _http_text(f"https://www.youtube.com/watch?v={vid}&hl=en", timeout=3.8)
    except Exception:
        return {}
    pr = _extract_balanced_json(html_doc, "var ytInitialPlayerResponse =")
    if not isinstance(pr, dict):
        pr = _extract_balanced_json(html_doc, "ytInitialPlayerResponse =")
    if not isinstance(pr, dict):
        return {}
    vd = pr.get("videoDetails") or {}
    mf = (pr.get("microformat") or {}).get("playerMicroformatRenderer") or {}
    desc = (vd.get("shortDescription") or "").strip()
    if not desc:
        desc = ((mf.get("description") or {}).get("simpleText") or "").strip()
    author = vd.get("author") or mf.get("ownerChannelName") or "YouTube"
    sec_s = vd.get("lengthSeconds") or mf.get("lengthSeconds") or "0"
    try:
        dur = _fmt_dur(int(sec_s))
    except Exception:
        dur = "Video"
    views_raw = vd.get("viewCount") or mf.get("viewCount") or ""
    try:
        views = f"{int(views_raw):,} views" if views_raw else "YouTube"
    except Exception:
        views = views_raw or "YouTube"
    pub = (mf.get("publishDate") or mf.get("uploadDate") or "")[:10]
    cat = mf.get("category") or ""
    info = [
        ["Channel", author],
        ["Duration", dur],
        ["Views", views],
    ]
    if pub:
        info.append(["Published", pub])
    if cat:
        info.append(["Category", cat])
    summary = _fit_dash_description(desc, max_chars=1550) if desc else f"{vd.get('title', 'YouTube Video')}\nChannel: {author} • {dur} • {views}"
    return {"summary": summary, "info": info}


def _detail_openlibrary(uri):
    """Fetch full book synopsis & subjects from Open Library Works JSON."""
    m = re.search(r"openlibrary\.org(/works/OL\w+)", uri or "")
    if not m:
        return {}
    try:
        data = _http_json(f"https://openlibrary.org{m.group(1)}.json", timeout=3.2)
    except Exception:
        return {}
    desc = data.get("description")
    if isinstance(desc, dict):
        desc = desc.get("value") or ""
    desc = (desc or "").strip()
    subjects = [s for s in (data.get("subjects") or []) if isinstance(s, str)][:6]
    pub = (data.get("first_publish_date") or "").strip()
    info = []
    if pub:
        info.append(["First Published", pub])
    if subjects:
        info.append(["Subjects", ", ".join(subjects[:4])])
    out = {}
    if desc:
        out["summary"] = _fit_dash_description(desc, max_chars=1550)
    elif subjects:
        out["summary"] = "Topics: " + ", ".join(subjects)
    if info:
        out["info"] = info
    return out


def _detail_news(uri):
    """Fetch readable article lead/description or Hacker News text + top comment on Preview."""
    if not uri or not uri.startswith("http"):
        return {}
    # Hacker News item page
    m_hn = re.search(r"news\.ycombinator\.com/item\?id=(\d+)", uri)
    if m_hn:
        try:
            d = _http_json(f"https://hn.algolia.com/api/v1/items/{m_hn.group(1)}", timeout=3.0)
            parts = []
            if d.get("text"):
                parts.append(d["text"])
            children = d.get("children") or []
            if children and children[0].get("text"):
                top_c = children[0]
                parts.append(f"Top comment ({top_c.get('author', 'user')}):\n{top_c['text']}")
            if parts:
                return {"summary": _fit_dash_description("\n\n".join(parts), max_chars=1500)}
        except Exception:
            return {}
    # Skip Google News opaque redirect tokens (heavy JS redirect); fetch direct article pages
    if "news.google.com/rss/articles/" in uri:
        return {}
    try:
        body = _http_text(uri, timeout=2.5)
        soup = BeautifulSoup(body[:160000], "html.parser")
        meta_desc = ""
        for sel in (
            ('meta', {'property': 'og:description'}),
            ('meta', {'name': 'description'}),
            ('meta', {'name': 'twitter:description'}),
        ):
            tag = soup.find(*sel)
            if tag and tag.get("content"):
                meta_desc = tag["content"].strip()
                break
        og_img = ""
        for sel in (
            ('meta', {'property': 'og:image'}),
            ('meta', {'name': 'twitter:image'}),
        ):
            tag = soup.find(*sel)
            if tag and tag.get("content") and tag["content"].strip().startswith("http"):
                og_img = tag["content"].strip()
                break
        paras = []
        for p in soup.select("article p, main p, p"):
            txt = p.get_text(" ", strip=True)
            if len(txt) >= 65 and not re.search(r"(cookie|subscribe|sign in|javascript|all rights reserved)", txt, re.I):
                paras.append(txt)
                if len(paras) >= 3:
                    break
        combined = "\n\n".join(paras) if paras else meta_desc
        out = {}
        if combined:
            out["summary"] = _fit_dash_description(combined, max_chars=1450)
        if og_img:
            out["image"] = og_img
        if out:
            return out
    except Exception:
        pass
    return {}


def fetch_detail(kind, uri, title=""):
    """On-demand detailed description hydration ONLY when user clicks a result to open Preview."""
    if not uri:
        return {}
    if kind == "knowledge" and "wikipedia.org/wiki/" in uri:
        return _detail_wikipedia(uri, title=title)
    if kind == "video":
        if "youtube.com/watch" in uri or "youtu.be/" in uri:
            return _detail_youtube(uri)
        if "tvmaze.com/shows/" in uri:
            return _detail_tvmaze(uri)
        if "apple.com/" in uri:
            return _detail_itunes_lookup(uri)
    if kind == "books":
        if "openlibrary.org/works/" in uri:
            return _detail_openlibrary(uri)
        if "apple.com/" in uri:
            return _detail_itunes_lookup(uri)
    if kind == "recipes":
        return _detail_recipe(uri, title=title)
    if kind == "weather" and "wttr.in/" in uri:
        return _detail_weather(uri)
    if kind == "photos" and "commons.wikimedia.org/wiki/File:" in uri:
        return _detail_wikimedia_photo(uri)
    if kind == "news":
        return _detail_news(uri)
    return {}


def main():
    if len(sys.argv) < 2:
        print("[]")
        return 0
    kind = sys.argv[1]
    query = sys.argv[2] if len(sys.argv) > 2 else ""
    mode = sys.argv[3] if len(sys.argv) > 3 else "local"

    dispatch = {
        "knowledge": lambda: run_knowledge(query, mode=mode),
        "weather": lambda: run_weather(query, mode=mode),
        "amazon": lambda: run_amazon(query, mode=mode),
        "books": lambda: run_books(query, mode=mode),
        "music": lambda: run_music(query, mode=mode),
        "video": lambda: run_video(query, mode=mode),
        "photos": lambda: run_photos(query, mode=mode),
        "news": lambda: run_news(query, mode=mode),
        "recipes": lambda: run_recipes(query, mode=mode),
        "chat": lambda: run_chat(query, mode=mode),
    }
    fn = dispatch.get(kind)
    print(json.dumps(fn() if fn else []))
    return 0


if __name__ == "__main__":
    sys.exit(main())
