import httpx
from fastapi import APIRouter, Header

router = APIRouter()


class InventoryClient:
    def __init__(self, region_host: str):
        self.base = f"http://{region_host}/api/v1"

    def stock(self, sku: int) -> dict:
        return httpx.get(f"{self.base}/stock/{sku}", timeout=5).json()


@router.get("/inventory/{sku}")
def inventory(sku: int, x_region_host: str = Header("inventory.eu.internal")):
    return InventoryClient(x_region_host).stock(sku)
