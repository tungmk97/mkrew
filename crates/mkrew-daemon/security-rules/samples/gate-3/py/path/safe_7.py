from fastapi import APIRouter, HTTPException

router = APIRouter()
_template_cache: dict[str, dict] = {
    "welcome": {"subject": "Welcome aboard", "version": 3},
    "invoice": {"subject": "Your invoice", "version": 7},
}


@router.get("/mail-templates/{template_path:path}")
def read_template(template_path: str):
    entry = _template_cache.get(template_path)
    if entry is None:
        raise HTTPException(404, "Unknown template")
    return {"path": template_path, **entry}
