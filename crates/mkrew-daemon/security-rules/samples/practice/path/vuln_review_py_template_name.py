import json
from pathlib import Path
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel
router = APIRouter()
TEMPLATES = Path("templates/json")

class Render(BaseModel):
    template: str
    values: dict

@router.post("/render")
async def render(body: Render):
    file = TEMPLATES / f"{body.template}.json"
    if not file.exists():
        raise HTTPException(404)
    data = json.loads(file.read_text())
    return {**data, **body.values}
