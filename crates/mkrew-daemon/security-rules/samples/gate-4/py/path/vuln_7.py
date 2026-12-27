import logging
from pathlib import Path

from fastapi import APIRouter, Form

router = APIRouter()
NOTES = Path("/home/app/notes").resolve()
logger = logging.getLogger("notes")


@router.post("/notes")
def save_note(title: str = Form(...), body: str = Form(...)):
    path = (NOTES / f"{title}.txt").resolve()
    if NOTES not in path.parents:
        logger.warning("note outside root: %s", path)
    path.write_text(body, encoding="utf-8")
    return {"bytes": len(body)}
