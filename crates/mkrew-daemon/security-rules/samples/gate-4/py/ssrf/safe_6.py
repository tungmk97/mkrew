from fastapi import APIRouter

router = APIRouter()


class UrlCache:
    def __init__(self):
        self.entries: dict[str, str] = {}

    def get(self, url: str) -> str | None:
        return self.entries.get(url)


cache = UrlCache()


@router.get("/cached")
def cached_page(url: str):
    body = cache.get(url)
    return {"hit": body is not None, "length": len(body or "")}
