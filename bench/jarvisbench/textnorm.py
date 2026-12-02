"""One text normalisation for every system (all models and Apple), frozen in METHOD.md.

Used for WER and for comparing command payloads (TypeText text, SearchWeb query):
  1. drop annotation tags: <...>, [...]
  2. Unicode NFKD, drop combining marks (café -> cafe); lowercase
  3. symbols: % -> percent, & -> and, + -> plus, @ -> at
  4. numbers -> words: integers, decimals ("2.5" -> two point five), ordinals ("3rd" -> third)
  5. hyphens and slashes split words; apostrophes are removed (don't -> dont)
  6. other punctuation removed; hesitation fillers removed (um, uh, er, ...)
  7. whitespace collapsed
"""
import re
import unicodedata

ONES = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen " \
       "sixteen seventeen eighteen nineteen".split()
TENS = "_ _ twenty thirty forty fifty sixty seventy eighty ninety".split()
ORD_IRREG = {"one": "first", "two": "second", "three": "third", "five": "fifth", "eight": "eighth",
             "nine": "ninth", "twelve": "twelfth"}
FILLERS = {"um", "umm", "uh", "uhh", "uhm", "er", "erm", "ah", "eh", "hmm", "mm", "mhm", "hm"}


def int_words(n: int) -> str:
    if n < 20:
        return ONES[n]
    if n < 100:
        return TENS[n // 10] + ("" if n % 10 == 0 else " " + ONES[n % 10])
    if n < 1000:
        rest = n % 100
        return ONES[n // 100] + " hundred" + ("" if rest == 0 else " " + int_words(rest))
    for div, name in ((10**9, "billion"), (10**6, "million"), (1000, "thousand")):
        if n >= div:
            rest = n % div
            return int_words(n // div) + " " + name + ("" if rest == 0 else " " + int_words(rest))
    raise ValueError(n)


def ordinal_words(n: int) -> str:
    words = int_words(n).split()
    last = words[-1]
    if last in ORD_IRREG:
        words[-1] = ORD_IRREG[last]
    elif last.endswith("y"):
        words[-1] = last[:-1] + "ieth"
    else:
        words[-1] = last + "th"
    return " ".join(words)


def _number(m: re.Match) -> str:
    whole, frac, suffix = m.group(1).replace(",", ""), m.group(2), m.group(3)
    if len(whole) > 12:
        return " ".join(ONES[int(d)] for d in whole)
    if suffix:
        return " " + ordinal_words(int(whole)) + " "
    out = int_words(int(whole))
    if frac:
        out += " point " + " ".join(ONES[int(d)] for d in frac)
    return " " + out + " "


NUM_RE = re.compile(r"(\d[\d,]*)(?:\.(\d+))?(st|nd|rd|th)?\b")


def normalize(text: str) -> str:
    t = re.sub(r"<[^>]*>|\[[^\]]*\]", " ", text or "")
    t = unicodedata.normalize("NFKD", t)
    t = "".join(c for c in t if not unicodedata.combining(c)).lower()
    t = t.replace("’", "'").replace("‘", "'")
    t = t.replace("%", " percent ").replace("&", " and ").replace("+", " plus ").replace("@", " at ")
    t = NUM_RE.sub(_number, t)
    t = re.sub(r"[-/]", " ", t)
    t = t.replace("'", "")
    t = re.sub(r"[^a-z0-9 ]+", " ", t)
    return " ".join(w for w in t.split() if w not in FILLERS)
