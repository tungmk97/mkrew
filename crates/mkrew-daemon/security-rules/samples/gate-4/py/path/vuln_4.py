import pandas as pd
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()


class PreviewRequest(BaseModel):
    dataset: str
    rows: int = 20


@router.post("/datasets/preview")
def preview(req: PreviewRequest):
    if not req.dataset.endswith(".csv"):
        raise HTTPException(400, "only CSV datasets")
    frame = pd.read_csv(f"/data/warehouse/{req.dataset}", nrows=req.rows)
    return frame.to_dict(orient="records")
