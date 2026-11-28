import re
import urllib.parse
from typing import Any, Dict, List


class NSFWFilter:
    """Multi-layer SafeSearch filter blocking pornography, nudity, gore, and bloodshed."""

    BLOCKED_TLDS = (
        ".xxx",
        ".porn",
        ".sex",
        ".adult",
        ".cam",
        ".sexy",
    )

    BLOCKED_DOMAINS = {
        "pornhub.com",
        "xvideos.com",
        "xnxx.com",
        "xhamster.com",
        "redtube.com",
        "youporn.com",
        "spankbang.com",
        "eporner.com",
        "tube8.com",
        "txxx.com",
        "beeg.com",
        "brazzers.com",
        "bangbros.com",
        "realitykings.com",
        "naughtyamerica.com",
        "onlyfans.com",
        "fansly.com",
        "chaturbate.com",
        "livejasmin.com",
        "stripchat.com",
        "cam4.com",
        "bongacams.com",
        "myfreecams.com",
        "camsoda.com",
        "rule34.xxx",
        "nhentai.net",
        "e-hentai.org",
        "exhentai.org",
        "hanime.tv",
        "hentaihaven.xxx",
        "gelbooru.com",
        "danbooru.donmai.us",
        "motherless.com",
        "efukt.com",
        "heavy-r.com",
        "literotica.com",
        "fetlife.com",
        "redgifs.com",
        "erome.com",
        "fapello.com",
        "coomer.su",
        "kemono.su",
        "bestgore.com",
        "liveleak.com",
        "kaotic.com",
        "theync.com",
        "crazyshit.com",
        "seegore.com",
        "goregrish.com",
        "documentedreality.com",
        "rotten.com",
        "ogrish.com",
        "watchpeopledie.tv",
        "hoodsite.com",
        "gorecenter.com",
    }

    ADULT_PATTERNS = [
        r"\bporn(?:o|ography|hub|star|stars)?\b",
        r"\bxxx\b",
        r"\bnsfw\b",
        r"\bhentai\b",
        r"\brule\s*34\b",
        r"\becchi\b",
        r"\bahegao\b",
        r"\bfutanari\b",
        r"\berotic(?:a|s)?\b",
        r"\bnud(?:e|es|ity)\b",
        r"\bnaked\b",
        r"\btopless\b",
        r"\bstrip(?:per|tease|club)\b",
        r"\bcamgirl\b",
        r"\bcamboy\b",
        r"\bonlyfans\b",
        r"\bfansly\b",
        r"\bescort(?:s)?\b",
        r"\bprostitut(?:e|ion)\b",
        r"\bblowjob\b",
        r"\bhandjob\b",
        r"\bfootjob\b",
        r"\btitjob\b",
        r"\bdeepthroat\b",
        r"\bcumshot\b",
        r"\bcreampie\b",
        r"\bbukkake\b",
        r"\bgangbang\b",
        r"\bthreesome\b",
        r"\borgy\b",
        r"\bbdsm\b",
        r"\bfetish(?:es)?\b",
        r"\bmilf\b",
        r"\bdildo\b",
        r"\bvibrator\b",
        r"\bmasturbat(?:e|ion|ing)\b",
        r"\bsex\s*(?:video|videos|tape|tapes|cam|cams|chat|doll|toy|toys)\b",
        r"\bhardcore\s*(?:sex|porn|xxx)\b",
        r"\bsoftcore\b",
        r"\bplayboy\b",
        r"\bpenthouse\b",
        r"\bboudoir\b",
        r"\bboobs?\b",
        r"\btits\b",
        r"\btitties\b",
        r"\bpussy\b",
        r"\bvagina\b",
        r"\bpenis\b",
        r"\bcock\b",
        r"\bdick\b",
        r"\banal\s*(?:sex|porn|video)?\b",
        r"\boral\s*sex\b",
        r"\bincest\b",
        r"\bstepmom\s*(?:porn|sex)\b",
        r"\bstepsis\s*(?:porn|sex)\b",
    ]

    GORE_PATTERNS = [
        r"\bgore\b(?!-?\s*tex\b)",
        r"\bgory\b",
        r"\bbloodshed\b",
        r"\bbloodbath\b",
        r"\bbehead(?:ed|ing|ings)?\b",
        r"\bdecapitat(?:e|ed|ing|ion)\b",
        r"\bdismember(?:ed|ing|ment)?\b",
        r"\bmutilat(?:e|ed|ing|ion)\b",
        r"\beviscerat(?:e|ed|ing|ion)\b",
        r"\bsnuff\s*(?:film|video|movies?)?\b",
        r"\bcartel\s*(?:execution|gore|torture|murder|beheading)\b",
        r"\bexecution\s*(?:video|footage|photos?|images?)\b",
        r"\btorture\s*(?:video|footage|photos?|images?|porn)\b",
        r"\bgraphic\s*(?:violence|gore|blood|injur(?:y|ies)|murder|death)\b",
        r"\bdead\s*(?:body|bodies)\s*(?:photo|photos|image|images|pic|pics|video)?\b",
        r"\bcorpse\s*(?:photo|photos|image|images|pic|pics)\b",
        r"\bsuicide\s*(?:video|footage|photo|photos|method|methods|how\s+to)\b",
        r"\bself[- ]?harm\s*(?:photo|photos|pic|pics|video|cutting)\b",
        r"\bmassacre\s*(?:video|footage|photos?)\b",
        r"\bmurder\s*(?:video|footage|scene\s*photo)\b",
        r"\bsplatter\s*(?:gore|film|blood)\b",
        r"\bbloody\s*(?:corpse|body|gore|wound|murder|slaughter)\b",
        r"\bslaughter(?:ed|ing)?\s*(?:humans?|people|victims?|video)\b",
    ]

    URL_PATH_KEYWORDS = (
        "/nsfw/",
        "/porn/",
        "/porno/",
        "/xxx/",
        "/adult/",
        "/hentai/",
        "/gore/",
        "/erotic/",
        "/nude/",
        "/nudity/",
        "/18+/",
        "/bloodshed/",
    )

    SAFE_CONTEXT_RE = re.compile(
        r"\b(?:"
        r"blood\s+(?:pressure|test|sugar|type|cell|cells|donor|bank|stream|flow|clot)|"
        r"breast\s+(?:cancer|milk|feeding)|"
        r"sex\s+(?:education|ed|chromosomes?|ratio|determination)|"
        r"sexual\s+(?:health|reproduction|selection)|"
        r"al\s+gore|gore-?tex|"
        r"anatomy\s+(?:textbook|diagram|atlas)|"
        r"medical\s+(?:illustration|diagram|journal)"
        r")\b",
        re.IGNORECASE,
    )

    _ADULT_RE = re.compile("|".join(ADULT_PATTERNS), re.IGNORECASE)
    _GORE_RE = re.compile("|".join(GORE_PATTERNS), re.IGNORECASE)

    @classmethod
    def is_unsafe_url(cls, url: str) -> bool:
        """Return True if the URL belongs to a known NSFW/gore domain, TLD, or path."""
        if not url:
            return False
        try:
            parsed = urllib.parse.urlsplit(url.lower())
            host = parsed.netloc.split(":")[0].lstrip("www.")
            if not host:
                return False

            if any(host.endswith(tld) for tld in cls.BLOCKED_TLDS):
                return True

            for blocked in cls.BLOCKED_DOMAINS:
                if host == blocked or host.endswith(f".{blocked}"):
                    return True

            path_and_query = f"{parsed.path}?{parsed.query}"
            if any(kw in path_and_query for kw in cls.URL_PATH_KEYWORDS):
                return True
        except Exception:
            return False
        return False

    @classmethod
    def is_unsafe_text(cls, text: str) -> bool:
        """Return True if text contains explicit adult, pornographic, gore, or bloodshed terms."""
        if not text:
            return False
        cleaned = cls.SAFE_CONTEXT_RE.sub(" ", text)
        if cls._ADULT_RE.search(cleaned):
            return True
        if cls._GORE_RE.search(cleaned):
            return True
        return False

    @classmethod
    def is_unsafe_query(cls, query: str) -> bool:
        """Return True if the user query itself explicitly requests NSFW or gore content."""
        return cls.is_unsafe_text(query)

    @classmethod
    def is_unsafe_result(cls, item: Dict[str, Any]) -> bool:
        """Return True if a search result dict fails URL or content safety checks."""
        if not isinstance(item, dict):
            return False

        for url_key in ("url", "image_url", "thumbnail"):
            val = item.get(url_key)
            if isinstance(val, str) and cls.is_unsafe_url(val):
                return True

        combined_text = " ".join(
            str(item.get(k) or "")
            for k in ("title", "snippet", "text", "alt_text", "publisher", "source_page_title")
        )
        if cls.is_unsafe_text(combined_text):
            return True

        return False

    @classmethod
    def filter_results(cls, results: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
        """Filter out all unsafe results while preserving order."""
        return [item for item in results if not cls.is_unsafe_result(item)]

    @classmethod
    def filter_suggestions(cls, suggestions: List[str]) -> List[str]:
        """Filter out unsafe autocomplete suggestions."""
        return [s for s in suggestions if not cls.is_unsafe_text(s)]

