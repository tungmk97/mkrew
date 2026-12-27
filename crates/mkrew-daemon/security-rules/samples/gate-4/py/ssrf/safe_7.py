import os
import re

import httpx
from fastapi import APIRouter, Header, HTTPException

router = APIRouter()
BILLING_URL = os.environ.get("BILLING_URL", "http://billing:8080")
INVOICE_ID = re.compile(r"INV-\d{6,10}")


@router.get("/billing/{invoice}")
async def billing_status(invoice: str, authorization: str = Header(...)):
    if not INVOICE_ID.fullmatch(invoice):
        raise HTTPException(422, "bad invoice id")
    async with httpx.AsyncClient(base_url=BILLING_URL) as client:
        reply = await client.get(f"/invoices/{invoice}", headers={"Authorization": authorization})
    return reply.json()
