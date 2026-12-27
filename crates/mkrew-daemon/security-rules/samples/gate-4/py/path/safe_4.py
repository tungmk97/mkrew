from pathlib import Path

import pandas as pd
from fastapi import APIRouter, HTTPException

router = APIRouter()
DATASETS = {
    "sales": Path("/data/warehouse/sales.csv"),
    "returns": Path("/data/warehouse/returns.csv"),
}


@router.get("/datasets/{key}/summary")
def summary(key: str):
    source = DATASETS.get(key)
    if source is None:
        raise HTTPException(404, "unknown dataset")
    return pd.read_csv(source).describe().to_dict()
