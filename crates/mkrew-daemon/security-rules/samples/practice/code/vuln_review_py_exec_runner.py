import io, contextlib
from fastapi import APIRouter, Body
router = APIRouter()

@router.post("/run")
async def run(code: str = Body(..., embed=True)):
    if "import os" in code:
        return {"error": "forbidden"}
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        exec(code, {})
    return {"stdout": out.getvalue()}
