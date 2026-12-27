import pandas as pd
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter(prefix="/datasets")
DATASETS = {
    "sales": "data/sales.csv",
    "stock": "data/stock.csv",
    "returns": "data/returns.csv",
}


class PreviewRequest(BaseModel):
    dataset: str
    rows: int = 20


@router.post("/preview")
def preview(body: PreviewRequest):
    source = DATASETS.get(body.dataset)
    if source is None:
        raise HTTPException(404, "Unknown dataset")
    frame = pd.read_csv(source, nrows=max(1, min(body.rows, 100)))
    return frame.fillna("").to_dict(orient="records")
