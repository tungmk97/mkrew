import ast

from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()


@router.get("/dashboard/layout")
def layout(saved_layout: str = Cookie("{}", max_length=2000)):
    try:
        widgets = ast.literal_eval(saved_layout)
    except (ValueError, SyntaxError):
        raise HTTPException(400, "Layout must be a dictionary")
    if not isinstance(widgets, dict):
        raise HTTPException(400, "Layout must be a dictionary")
    return {"widgets": widgets}
