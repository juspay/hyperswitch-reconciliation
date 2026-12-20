"""Checks a finished run's transaction flows against the flow graph, recomputed from scratch.

Usage: check_flows.py <dbname>

The flow processor recomputes, for every entry link, the complete paths from the link's anchors
and stores the ones it has not stored yet. Once every link is processed and linking has finished,
the stored flows of each flow config must be exactly the complete paths, from every anchor that some
entry link reaches, of the final graph. This recomputes those paths here, independently of the
processor, and reports any difference. Generated ids differ between runs, so this check is per run.
"""
import collections, json, os, subprocess, sys

def rows(db, sql):
    out = subprocess.run(["psql", "-h", "localhost", "-U", "postgres", "-d", db, "-At", "-F", "\t", "-c", sql],
                         capture_output=True, text=True, check=True).stdout
    return [line.split("\t") for line in out.splitlines() if line]

def flow_configs(db):
    configs = []
    for flow_id, anchor_rule_id, data in rows(db, "select id, anchor_rule_id, config_data from flow_config where is_active"):
        adjacency = json.loads(data)["adjacency"]
        link_config_ids = {lc for node in adjacency for lc in node["link_config_ids"]}
        anchor_link_config_ids = {lc for node in adjacency if node["rule_id"] == anchor_rule_id for lc in node["link_config_ids"]}
        configs.append((flow_id, link_config_ids, anchor_link_config_ids))
    return configs

def graph_edges(db):
    """(upstream txn, downstream txn, link config) for every entry link, as list_transaction_edges sees them."""
    return rows(db, """select distinct ue.logical_transaction_id, de.logical_transaction_id, el.link_config_id
                       from entry_link el join entry ue on ue.id = el.confirmation_entry_id
                       join entry de on de.id = el.transaction_entry_id""")

def link_starts(db):
    """(link config, upstream txn) of every entry link: where the processor starts its walk."""
    return rows(db, """select distinct el.link_config_id, ce.logical_transaction_id
                       from entry_link el join entry ce on ce.id = el.confirmation_entry_id""")

def anchors_of(start, link_config_id, anchor_ids, edges_into):
    if link_config_id in anchor_ids:
        return {start}
    anchors, visited, frontier = set(), {start}, [start]
    while frontier:
        next_frontier = []
        for txn in frontier:
            for up, lc in edges_into.get(txn, ()):
                if lc in anchor_ids:
                    anchors.add(up)
                elif up not in visited:
                    visited.add(up)
                    next_frontier.append(up)
        frontier = next_frontier
    return anchors

def complete_paths(anchor, edges_from):
    successors, visited, frontier = collections.defaultdict(set), {anchor}, [anchor]
    while frontier:
        next_frontier = []
        for txn in frontier:
            for down in edges_from.get(txn, ()):
                successors[txn].add(down)
                if down not in visited:
                    visited.add(down)
                    next_frontier.append(down)
        frontier = next_frontier
    paths, open_paths = [], [[anchor]]
    while open_paths:
        path = open_paths.pop()
        nexts = sorted(successors.get(path[-1], ()))
        if not nexts:
            paths.append(tuple(path))
        for down in nexts:
            open_paths.append(path + [down])
    return paths

def main(db):
    edges, starts = graph_edges(db), link_starts(db)
    stored = collections.Counter()
    for flow_id, anchor, payload in rows(db, "select flow_config_id, anchor_transaction_id, payload from transaction_flow"):
        nodes = sorted(json.loads(payload)["nodes"], key=lambda node: node["index"])
        stored[(flow_id, anchor, tuple(node["logical_transaction_id"] for node in nodes))] += 1
    expected = collections.Counter()
    for flow_id, link_config_ids, anchor_ids in flow_configs(db):
        edges_into, edges_from = collections.defaultdict(list), collections.defaultdict(list)
        for up, down, lc in edges:
            if lc in link_config_ids:
                edges_into[down].append((up, lc))
                edges_from[up].append(down)
        anchors = set()
        for lc, start in starts:
            if lc in link_config_ids:
                anchors |= anchors_of(start, lc, anchor_ids, edges_into)
        for anchor in anchors:
            for path in complete_paths(anchor, edges_from):
                expected[(flow_id, anchor, path)] += 1
    missing, extra = expected - stored, stored - expected
    print(f"flows stored={sum(stored.values())} expected={sum(expected.values())} missing={sum(missing.values())} extra={sum(extra.values())}")
    for key in list(missing)[:3]:
        print("  missing", key[1], len(key[2]), "nodes")
    for key in list(extra)[:3]:
        print("  extra  ", key[1], len(key[2]), "nodes")
    print("FLOWS: match the recomputed graph" if not missing and not extra else "FLOWS: differ from the recomputed graph")

if __name__ == "__main__":
    os.environ.setdefault("PGPASSWORD", "postgres")
    main(sys.argv[1])
