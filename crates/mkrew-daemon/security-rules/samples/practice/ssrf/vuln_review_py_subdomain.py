import requests
from fastapi import APIRouter
from pydantic import BaseModel
router = APIRouter()

class Connect(BaseModel):
    shop: str
    token: str

@router.post("/shopify/connect")
def connect(body: Connect):
    if not body.shop:
        return {"error": "missing shop"}
    url = f"https://{body.shop}/admin/api/2024-01/shop.json"
    return requests.get(url, headers={"X-Shopify-Access-Token": body.token}, timeout=10).json()
