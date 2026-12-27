from urllib.parse import quote

import httpx
from fastapi import APIRouter, HTTPException

router = APIRouter()


class PackageIndex:
    base = "https://pypi.org/pypi"

    def lookup(self, name: str) -> httpx.Response:
        return httpx.get(f"{self.base}/{quote(name, safe='')}/json", timeout=5)


@router.get("/packages/{name}")
def package(name: str):
    if name in {".", ".."}:
        raise HTTPException(400, "Invalid package name")
    response = PackageIndex().lookup(name)
    if response.status_code != 200:
        raise HTTPException(404, "Unknown package")
    return {"version": response.json()["info"]["version"]}
