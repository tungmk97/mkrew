import html

from fastapi import APIRouter, HTTPException
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.get("/interstitial", response_class=HTMLResponse)
def interstitial(dest: str):
    if dest.lower().startswith(("javascript:", "data:", "vbscript:")) or not dest.startswith("http"):
        raise HTTPException(400, "unsupported link")
    escaped = html.escape(dest, quote=True)
    return f"""<html><head>
<meta http-equiv="refresh" content="2;url={escaped}">
</head><body>Redirecting...</body></html>"""
