from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()


@router.get("/dashboard/layout")
def layout(saved_layout: str = Cookie("{}")):
    if not (saved_layout.startswith("{") and saved_layout.endswith("}")):
        raise HTTPException(400, "Layout must be a dictionary")
    widgets = eval(saved_layout)
    return {"widgets": widgets}
