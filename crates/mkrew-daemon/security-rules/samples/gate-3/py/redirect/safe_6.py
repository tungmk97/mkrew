from urllib.parse import quote

from fastapi import APIRouter, Response
from pydantic import BaseModel

router = APIRouter()


class CheckoutDone(BaseModel):
    order_id: int
    campaign: str = ""


@router.post("/checkout/complete")
def complete_checkout(body: CheckoutDone):
    location = f"/orders/{body.order_id}/thanks?campaign={quote(body.campaign, safe='')}"
    return Response(status_code=303, headers={"Location": location})
