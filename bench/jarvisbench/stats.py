"""Statistics for W5 (frozen in bench/METHOD.md, "Statistical acceptance rule").

- proportions (accuracy, per-utterance error rates): Wilson intervals
- WER and WER ratios: bootstrap resampling speakers (paired for ratios)
- median latency: hierarchical bootstrap (runs, then utterances within a run)
- false wakes per hour: exact Poisson interval on the actual exposure
- CPU: one value per independent run; one-sided t bound across runs
All bootstraps use a fixed seed so reports are reproducible.
"""
import math
import random

Z_TWO_SIDED_95 = 1.959963984540054
Z_ONE_SIDED_95 = 1.6448536269514722
# One-sided 95% Student t quantiles by degrees of freedom.
T95 = {1: 6.314, 2: 2.920, 3: 2.353, 4: 2.132, 5: 2.015, 6: 1.943, 7: 1.895, 8: 1.860, 9: 1.833, 10: 1.812}
B = 10000
SEED = 20261130


def wilson(k, n, z=Z_TWO_SIDED_95):
    if n == 0:
        return (None, None)
    p = k / n
    den = 1 + z * z / n
    centre = (p + z * z / (2 * n)) / den
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return (max(0.0, centre - half), min(1.0, centre + half))


def wilson_lower_one_sided(k, n):
    return wilson(k, n, Z_ONE_SIDED_95)[0]


def wilson_upper_one_sided(k, n):
    return wilson(k, n, Z_ONE_SIDED_95)[1]


def _poisson_cdf(k, mu):
    term = total = math.exp(-mu)
    for i in range(1, k + 1):
        term *= mu / i
        total += term
    return total


def _bisect(f, lo, hi, iters=200):
    for _ in range(iters):
        mid = (lo + hi) / 2
        if f(mid):
            hi = mid
        else:
            lo = mid
    return (lo + hi) / 2


def poisson_upper(k, alpha):
    """mu such that P(X <= k; mu) = alpha (exact upper limit)."""
    return _bisect(lambda mu: _poisson_cdf(k, mu) <= alpha, 0.0, 10.0 * (k + 10))


def poisson_lower(k, alpha):
    """mu such that P(X >= k; mu) = alpha (exact lower limit); 0 when k = 0."""
    if k == 0:
        return 0.0
    return _bisect(lambda mu: 1 - _poisson_cdf(k - 1, mu) >= alpha, 0.0, 10.0 * (k + 10))


def rate_per_hour(k, hours):
    """Point rate, two-sided 95% interval and one-sided 95% upper bound, per hour."""
    if hours <= 0:
        return {"events": k, "hours": hours, "rate": None}
    return {"events": k, "hours": round(hours, 3), "rate": k / hours,
            "ci95": (poisson_lower(k, 0.025) / hours, poisson_upper(k, 0.025) / hours),
            "upper95_one_sided": poisson_upper(k, 0.05) / hours}


def wer_from_counts(rows):
    errs = sum(r[0] for r in rows)
    words = sum(r[1] for r in rows)
    return errs / words if words else None


def speaker_bootstrap(per_speaker, stat, b=B, seed=SEED):
    """per_speaker: {speaker: payload}; stat(list_of_payloads) -> float. Returns sorted samples."""
    rng = random.Random(seed)
    keys = sorted(per_speaker)
    out = []
    for _ in range(b):
        sample = [per_speaker[keys[rng.randrange(len(keys))]] for _ in keys]
        v = stat(sample)
        if v is not None and not math.isnan(v):
            out.append(v)
    out.sort()
    return out


def quantile(sorted_values, q):
    if not sorted_values:
        return None
    i = q * (len(sorted_values) - 1)
    lo, hi = math.floor(i), math.ceil(i)
    return sorted_values[lo] + (sorted_values[hi] - sorted_values[lo]) * (i - lo)


def median(values):
    s = sorted(values)
    return quantile(s, 0.5)


def hierarchical_median_bootstrap(runs, b=B, seed=SEED):
    """runs: list of lists of latencies (one list per independent run)."""
    rng = random.Random(seed)
    out = []
    for _ in range(b):
        pooled = []
        for _ in runs:
            run = runs[rng.randrange(len(runs))]
            pooled.extend(run[rng.randrange(len(run))] for _ in run)
        out.append(median(pooled))
    out.sort()
    return out


def t_upper_one_sided(values):
    n = len(values)
    if n < 2:
        return None
    mean = sum(values) / n
    sd = math.sqrt(sum((v - mean) ** 2 for v in values) / (n - 1))
    return mean + T95.get(n - 1, 1.645) * sd / math.sqrt(n)


def verdict(point_ok, bound_ok):
    """PASS only if point estimate AND the one-sided 95% bound meet the bar."""
    if point_ok is None:
        return "NOT MEASURED"
    if not point_ok:
        return "FAIL"
    return "PASS" if bound_ok else "PROVISIONAL"
