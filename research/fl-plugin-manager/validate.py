"""Validate the local research registry without network access."""
import json
from datetime import date
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent


def read(name):
    rows = json.loads((ROOT / f"{name}.json").read_text(encoding="utf-8"))
    lines = (ROOT / f"{name}.jsonl").read_text(encoding="utf-8").splitlines()
    if not rows or rows != [json.loads(line) for line in lines]:
        raise ValueError(f"{name}: JSON and JSONL differ or are empty")
    return rows


def require(row, fields):
    for field in fields.split():
        if not isinstance(row.get(field), str) or not row[field].strip():
            raise ValueError(f"{row.get('id')}: missing {field}")


sources, claims = read("sources"), read("claims")
ids, urls = set(), set()
for row in sources + claims:
    require(row, "id")
    if row["id"] in ids:
        raise ValueError(f"duplicate ID: {row['id']}")
    ids.add(row["id"])
source_ids = {row["id"] for row in sources}
for row in sources:
    require(row, "title url publisher source_type accessed_at trust_level locator assessment")
    url = urlsplit(row["url"])
    if url.scheme != "https" or not url.hostname or row["url"] in urls:
        raise ValueError(f"invalid or duplicate URL: {row['id']}")
    urls.add(row["url"])
    date.fromisoformat(row["accessed_at"])
    if row["publication_date"]:
        date.fromisoformat(row["publication_date"])
    if row["source_type"] not in {"primary", "official", "secondary"} or row["trust_level"] not in {"high", "medium", "low"}:
        raise ValueError(f"invalid source classification: {row['id']}")
for row in claims:
    require(row, "text assessment confidence applicability test")
    if row["assessment"] not in {"supported", "contradicted", "mixed", "unverified", "stale"} or row["confidence"] not in {"high", "medium", "low"}:
        raise ValueError(f"invalid claim classification: {row['id']}")
    if not row.get("evidence"):
        raise ValueError(f"missing evidence: {row['id']}")
    for evidence in row["evidence"]:
        require(evidence, "source_id relation locator")
        if evidence["source_id"] not in source_ids or evidence["relation"] not in {"supports", "context", "contradicts"}:
            raise ValueError(f"invalid evidence: {row['id']}")
findings = (ROOT / "findings.md").read_text(encoding="utf-8")
for row in sources + claims:
    if row["id"] not in findings:
        raise ValueError(f"missing from findings: {row['id']}")
print(f"OK: {len(sources)} sources, {len(claims)} claims")
