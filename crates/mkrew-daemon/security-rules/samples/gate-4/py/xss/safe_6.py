from fastapi import APIRouter
from fastapi.responses import HTMLResponse

router = APIRouter()
BANNERS = {
    "spring": "<header class='spring'>Spring sale</header>",
    "winter": "<header class='winter'>Winter clearance</header>",
}


@router.get("/banner", response_class=HTMLResponse)
def banner(campaign: str = "spring", page: int = 1):
    markup = BANNERS.get(campaign, BANNERS["spring"])
    return f"{markup}<footer>Page {page}</footer>"
