from fastapi import APIRouter, Form, Response
from pydantic import BaseModel

router = APIRouter()


class CheckoutDone(BaseModel):
    order_id: int
    success_url: str


def see_other(location: str) -> Response:
    return Response(status_code=303, headers={"Location": location})


@router.post("/checkout/complete")
def complete_checkout(body: CheckoutDone = Form()):
    return see_other(f"{body.success_url}?order={body.order_id}")
