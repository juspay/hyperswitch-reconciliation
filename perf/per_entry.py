"""Per-unit cost model from a finished run.

Usage: per_entry.py samples <file.samples>   (instrumented build: one line per unit)
       per_entry.py db <dbname>              (any build: gaps between processed staging versions)

Prints, per group: units, mean/p50/p95 ms, total seconds and share, then the mean cost per unit
in each tenth of the run, which shows whether cost per entry grows as the tables fill.
"""
import collections, os, statistics, subprocess, sys

def pct(values, q):
    values = sorted(values)
    return values[min(len(values) - 1, int(q * len(values)))]

def report(title, rows):
    # rows: (t_ms, group, micros)
    if not rows:
        return
    rows.sort()
    total = sum(r[2] for r in rows) / 1e6
    groups = collections.defaultdict(list)
    for t, g, us in rows:
        groups[g].append(us / 1000)
    print(f"\n## {title}: {len(rows)} units, {total:.1f}s of unit time")
    print(f"{'units':>7} {'mean_ms':>8} {'p50_ms':>8} {'p95_ms':>8} {'max_ms':>8} {'total_s':>8} {'share':>6}  group")
    for g, ms in sorted(groups.items(), key=lambda kv: -sum(kv[1])):
        print(f"{len(ms):>7} {statistics.mean(ms):>8.2f} {pct(ms,.5):>8.2f} {pct(ms,.95):>8.2f} {max(ms):>8.1f} {sum(ms)/1000:>8.1f} {sum(ms)/1000/total*100:>5.1f}%  {g}")
    t0, t1 = rows[0][0], rows[-1][0]
    span = max(1, t1 - t0)
    print(f"\nmean ms per unit by tenth of the run (top groups):")
    top = [g for g, _ in sorted(groups.items(), key=lambda kv: -sum(kv[1]))[:8]]
    deciles = collections.defaultdict(lambda: collections.defaultdict(list))
    for t, g, us in rows:
        deciles[g][min(9, int((t - t0) * 10 / span))].append(us / 1000)
    for g in top:
        cells = [f"{statistics.mean(deciles[g][d]):7.2f}" if deciles[g][d] else "      -" for d in range(10)]
        print(" ".join(cells), " ", g)

def from_samples(path):
    by_kind = collections.defaultdict(list)
    for line in open(path):
        parts = line.rstrip("\n").split("\t")
        t, kind, us = int(parts[0]), parts[1], int(parts[-1])
        label = "\t".join(parts[2:-1])
        by_kind[kind].append((t, label, us))
    names = account_names()
    for kind, rows in by_kind.items():
        rows = [(t, rename(label, names), us) for t, label, us in rows]
        report(kind, rows)

def account_names():
    db = os.environ.get("NAMES_DB", "recon_perf_tpl")
    out = subprocess.run(["psql", "-h", "localhost", "-U", "postgres", "-d", db, "-At", "-F", "\t",
                          "-c", "select id, name from account"], capture_output=True, text=True).stdout
    return dict(line.split("\t") for line in out.splitlines() if "\t" in line)

def rename(label, names):
    for i, n in names.items():
        label = label.replace(i, n)
    return label

def from_db(db):
    sql = """select extract(epoch from s.created_at)*1000, a.name || ' ' || s.processing_mode || ' ' ||
             case when s.status='processed' then 'processed' else 'manual review' end
             from staging_entry s join account a on a.id=s.account_id
             where s.version > 1 and s.status <> 'archived' order by s.created_at, s.id"""
    out = subprocess.run(["psql", "-h", "localhost", "-U", "postgres", "-d", db, "-At", "-F", "\t", "-c", sql],
                         capture_output=True, text=True).stdout
    rows, prev = [], None
    for line in out.splitlines():
        t, g = line.split("\t")
        t = float(t)
        if prev is not None:
            rows.append((t, g, int((t - prev) * 1000)))
        prev = t
    report(f"recon (from {db}: gap between consecutive processed versions)", rows)

if __name__ == "__main__":
    os.environ.setdefault("PGPASSWORD", "postgres")
    if sys.argv[1] == "samples":
        from_samples(sys.argv[2])
    else:
        from_db(sys.argv[2])
