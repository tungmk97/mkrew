import os
from fastapi import APIRouter
router = APIRouter()

@router.get("/whois")
def whois(domain: str):
    domain = domain.replace(";", "").replace("&", "").strip()
    return {"result": os.popen("whois " + domain).read()}
