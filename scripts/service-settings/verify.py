"""Read the expected non-secret settings from an isolated test profile."""
import sys
import tomllib
from pathlib import Path


def verify(path, port):
    item = Path(path)
    root = Path(__file__).resolve().parents[2] / "target" / "m3" / "profiles"
    if item.resolve(strict=True).parent.parent != root or item.name != "translation.toml":
        raise ValueError
    content = tomllib.loads(item.read_text(encoding="utf8"))
    assert content["provider"] == "ollama"
    assert content["prompt"] == "Translate to {target_language}."
    providers = {entry["provider"]: entry for entry in content["services"]}
    assert not providers["deepl"].get("key")
    service = providers["ollama"]
    assert service["selected"] == "local-one" and service["enabled"]
    assert service["profiles"][0]["base_url"] == f"http://127.0.0.1:{port}"
    assert service["profiles"][0]["headers"][0]["name"] == "x-lexift-fixture"
    rows = {entry["model"]["id"]: entry for entry in content["catalog"]}
    assert set(rows) == {"local-one", "local-two", "embed-only"}
    assert rows["local-one"]["enabled"] and not rows["local-one"]["streaming"]
    assert rows["local-one"]["parameters"]["temperature"] == 65
    assert rows["local-two"]["enabled"] and rows["local-two"]["streaming"]
    assert not rows["embed-only"]["enabled"]


if __name__ == "__main__":
    try:
        verify(sys.argv[1], int(sys.argv[2]))
    except Exception:
        sys.exit("controlled service settings verification failed")
