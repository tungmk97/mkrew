import pandas as pd
from fastapi import APIRouter, HTTPException

router = APIRouter()
orders = pd.read_parquet("/data/orders.parquet")
FILTERABLE = {"country", "status", "channel"}


@router.get("/orders/filter")
def filter_orders(column: str, value: str, limit: int = 100):
    if column not in FILTERABLE:
        raise HTTPException(400, "column not filterable")
    matched = orders[orders[column] == value]
    return matched.head(limit).to_dict(orient="records")
