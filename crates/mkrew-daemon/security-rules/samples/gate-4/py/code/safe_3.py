import ast

from fastapi import APIRouter, Form, HTTPException

router = APIRouter()


@router.post("/import/literals")
def import_literals(payload: str = Form(..., max_length=2000)):
    try:
        value = ast.literal_eval(payload)
    except (ValueError, SyntaxError, TypeError, MemoryError, RecursionError):
        raise HTTPException(400, "not a literal")
    if not isinstance(value, list):
        raise HTTPException(400, "expected a list")
    return {"items": len(value)}
