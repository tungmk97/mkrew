import os
from pathlib import Path

from fastapi import APIRouter, Header, HTTPException

router = APIRouter()
CACHE = Path("/var/cache/render")


class RenderCache:
    def __init__(self, root: Path):
        self.root = root

    def purge(self, key: str) -> None:
        os.remove(self.root / key)


@router.delete("/cache/{bucket}")
def purge_entry(bucket: int, x_cache_key: str = Header(...)):
    if bucket < 0 or bucket > 15:
        raise HTTPException(400, "bad bucket")
    RenderCache(CACHE / str(bucket)).purge(x_cache_key)
    return {"purged": True}
