from urllib.parse import quote

import requests
from fastapi import APIRouter

router = APIRouter()


class GeocodeClient:
    BASE = "https://geo.example.net/search"

    def __init__(self):
        self.session = requests.Session()

    def get(self, address: str) -> list:
        url = f"{self.BASE}/{quote(address, safe='')}"
        return self.session.get(url, timeout=5).json()


geocoder = GeocodeClient()


@router.get("/geocode")
def geocode(address: str):
    return {"matches": geocoder.get(address)}
