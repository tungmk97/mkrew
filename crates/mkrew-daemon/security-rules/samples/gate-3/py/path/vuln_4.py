from pathlib import Path

import pandas as pd
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter(prefix="/datasets")
DATA_DIR = Path("data")


class PreviewRequest(BaseModel):
    dataset: str
    rows: int = 20


@router.post("/preview")
def preview(body: PreviewRequest):
    if body.dataset.startswith("/"):
        raise HTTPException(400, "Relative names only")
    frame = pd.read_csv(DATA_DIR / body.dataset, nrows=min(body.rows, 100))
    return frame.fillna("").to_dict(orient="records")
