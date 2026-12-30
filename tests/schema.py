"""Validate all documented examples against the local provider and OpenAPI file.

The standard library is enough for --refresh. Verification uses jsonschema 4.
No network, production servers or playback.
"""
import argparse
import json
from pathlib import Path

import contract


SPEC = Path("docs/business.openapi.json")


def examples():
    contract.origin = "https://catalogue.example"
    contract.counts.clear()
    episode = contract.vid(4)
    bindings = dict(series_id=contract.SID, actor_id=contract.ACTOR, vid=episode)
    query = {
        "search": dict(keyword=["暮色列车"], page=["1"]),
        "catalog": dict(category=["real-drama"], genre=["travel"], page=["1"]),
        "stars": dict(gender=["female"], page=["1"], limit=["20"]),
        "works": dict(offset=["0"], count=["20"]),
        "play": dict(quality=["auto"]),
    }
    # Use only the site's synthetic fixture. The real TLS test is intentionally
    # time-dependent. Examples use a non-routable address and a fixed expiry.
    for path, obj in json.loads(SPEC.read_text()).get("paths", {}).items():
        op = obj["get"]["operationId"]
        url = path.format(**bindings)
        q = query.get(op, {})
        status, item = contract.data(url, q)
        assert status == 200
        if op == "play":
            item.update(url="https://catalogue.example/media/demo.mp4", expires_at=2000000000)
        if op == "comments":
            item["items"] = item["items"][:2]
            item.update(total=2, truncated=True)
        yield path, q, bindings, item


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--refresh", action="store_true")
    args = p.parse_args()
    doc = json.loads(SPEC.read_text())
    operations = set()
    if not args.refresh:
        from jsonschema import Draft202012Validator
        validator = Draft202012Validator(doc)

    for path, params, ids, body in examples():
        operation = doc["paths"][path]["get"]
        name = operation["operationId"]
        assert name not in operations
        operations.add(name)
        media = operation["responses"]["200"]["content"]["application/json"]
        if args.refresh:
            media["example"] = body
        else:
            assert media["example"] == body, f"Example drift for {path}"
            validator.evolve(schema=media["schema"]).validate(body)
        for field in operation["parameters"]:
            key = field["name"]
            if field["in"] == "path":
                value = ids[key]
            else:
                value = params[key][0]
                if field["schema"].get("type") == "integer":
                    value = int(value)
            if args.refresh:
                field["example"] = value
            else:
                assert field["example"] == value
                validator.evolve(schema=field["schema"]).validate(value)
    assert operations == {"search", "catalog", "stars", "actor", "works", "series", "play", "comments"}
    if args.refresh:
        SPEC.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n")
        return
    minimal = contract.minimum_examples()
    for endpoint, body in zip(["/api/series/{series_id}", "/api/play/{vid}"], minimal, strict=True):
        response = doc["paths"][endpoint]["get"]["responses"]["200"]["content"]["application/json"]
        validator.evolve(schema=response["schema"]).validate(body)
    for name, item in doc["components"]["schemas"].items():
        Draft202012Validator.check_schema(item)
    grant = validator.evolve(schema={"$ref": "#/components/schemas/Stream"})
    example = doc["paths"]["/api/play/{vid}"]["get"]["responses"]["200"]["content"]["application/json"]["example"]
    for change in [dict(encrypted=True), dict(url="file:///tmp/no"), dict(available=False), dict(expires_at=2000000000000)]:
        assert not grant.is_valid({**example, **change})
    print("PASS 8 OpenAPI operations, typed parameters and synthetic responses")


if __name__ == "__main__":
    main()
