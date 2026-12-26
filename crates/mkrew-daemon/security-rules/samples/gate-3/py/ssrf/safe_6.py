import requests
from fastapi import FastAPI

app = FastAPI()
_rates: dict[str, dict] = {}


def get_rates(base: str) -> dict:
    cached = _rates.get(base)
    if cached is None:
        response = requests.get(
            "https://api.frankfurter.app/latest", params={"from": base}, timeout=5
        )
        response.raise_for_status()
        cached = _rates[base] = response.json()["rates"]
    return cached


@app.get("/rates")
def rates(url: str = "EUR"):
    return {"base": url, "rates": get_rates(url)}
