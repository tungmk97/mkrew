from fastapi import APIRouter
from fastapi.responses import PlainTextResponse

router = APIRouter()


@router.get("/echo", response_class=PlainTextResponse)
def echo(message: str):
    return PlainTextResponse(
        f"You said: {message}", headers={"X-Content-Type-Options": "nosniff"}
    )
