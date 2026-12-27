from fastapi import APIRouter
from fastapi.responses import JSONResponse
router = APIRouter()

@router.get("/echo")
def echo(q: str):
    return JSONResponse({"html": f"<b>{q}</b>"})
