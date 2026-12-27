from fastapi import APIRouter

router = APIRouter()


class RedirectResolver:
    def __init__(self):
        self.table = {"promo": "https://shop.example.com/sale"}

    def redirect(self, url: str) -> dict:
        return {"requested": url, "known": url in self.table.values()}


@router.get("/redirect/check")
def check_redirect(url: str):
    return RedirectResolver().redirect(url)
